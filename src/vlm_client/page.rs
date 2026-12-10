use crate::vlm_http::ByteBudget;
use crate::*;
use futures_util::{StreamExt, stream::FuturesUnordered};
use image::RgbImage;
use std::sync::Arc;
use std::time::Instant;
use std::{future::Future, pin::Pin};
use tokio::sync::Semaphore;

use super::common::*;

impl MinerUVlmClient {
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn official_two_step_snapshot_page_core(
        &self,
        image: Arc<RgbImage>,
        image_analysis: bool,
        formula_enable: bool,
        table_enable: bool,
        max_layout_blocks: usize,
        max_semantic_requests: usize,
        max_requests_per_batch: usize,
        max_encoded_request_bytes: usize,
        max_encoded_batch_bytes: usize,
        raw_budget: Arc<ByteBudget>,
        encoded_budget: Arc<ByteBudget>,
        // Document-wide resident-encoded-bytes ledger created by the window function. Only the
        // two-phase encode-all stage charges it; the classic path ignores it entirely.
        resident_encoded_budget: Arc<ByteBudget>,
        deadline: Instant,
        page_semaphore: Arc<Semaphore>,
    ) -> VlmResult<(
        Vec<ModelBlock>,
        Vec<VlmLayoutBlock>,
        usize,
        usize,
        Vec<String>,
    )> {
        if max_requests_per_batch == 0 {
            return Err(VlmError::InvalidConfig(
                "semantic requests per batch must be greater than zero".into(),
            ));
        }
        if max_encoded_request_bytes > max_encoded_batch_bytes {
            return Err(VlmError::InvalidConfig(
                "encoded request bytes must not exceed encoded batch bytes".into(),
            ));
        }
        let _page_permit = tokio::time::timeout_at(
            tokio::time::Instant::from_std(deadline),
            page_semaphore.acquire_owned(),
        )
        .await
        .map_err(|_| VlmError::Timeout {
            operation: "official PDF",
        })?
        .map_err(|_| VlmError::Transport {
            operation: "official PDF",
            message: "page semaphore closed".into(),
        })?;
        let preprocessor = self.preprocessor.clone();
        let layout_image = Arc::clone(&image);
        let max_pixels = self.max_decoded_pixels;
        let prepared_layout = self
            .official_blocking(deadline, move || {
                preprocessor.prepare_rgb_for_layout_capped(&layout_image, max_pixels)
            })
            .await?;
        let mut warnings = Vec::new();
        let layout_bytes = prepared_layout.image.data.len();
        // A layout image alone at or over a per-request/batch cap is one page's problem, not the
        // document's: skip the layout request and degrade to an empty layout instead of failing
        // the whole document. The document-level encoded budget charge below stays a hard error.
        let mut skip_layout_request = false;
        if layout_bytes > max_encoded_request_bytes {
            warnings.push(cap_warning(
                "layout",
                layout_bytes,
                max_encoded_request_bytes,
                "per-request",
                "an empty layout",
            ));
            skip_layout_request = true;
        } else if layout_bytes > max_encoded_batch_bytes {
            warnings.push(cap_warning(
                "layout",
                layout_bytes,
                max_encoded_batch_bytes,
                "batch",
                "an empty layout",
            ));
            skip_layout_request = true;
        }
        encoded_budget.charge(layout_bytes as u64, "encoded document bytes")?;
        let mut encoded_bytes = layout_bytes;
        let mut raw_bytes = 0;
        let mut blocks;
        if skip_layout_request {
            blocks = Vec::new();
        } else {
            let layout_request = self.request(
                VlmImageInput::Bytes {
                    data: prepared_layout.image.data,
                    media_type: Some(prepared_layout.image.media_type),
                },
                self.preprocessor.prompt_for("[layout]"),
                self.preprocessor.sampling_for("[layout]"),
                None,
            );
            let _permit = self
                .layout_semaphore
                .clone()
                .acquire_owned()
                .await
                // A closed semaphore is an internal runtime failure, never LLM malformation: it
                // must not be classifiable as Protocol (which the tolerance arms would degrade).
                .map_err(|_| VlmError::Transport {
                    operation: "official PDF",
                    message: "layout semaphore closed".into(),
                })?;
            let (layout_text, layout_raw_bytes, layout_warnings) = self
                .backend
                .predict_official_budgeted(
                    layout_request,
                    self.image_config.max_response_bytes,
                    Some(raw_budget.clone()),
                    tokio::time::Instant::from_std(deadline),
                    "layout",
                )
                .await?;
            drop(_permit);
            raw_bytes = layout_raw_bytes;
            warnings.extend(layout_warnings);
            let preprocessor = self.preprocessor.clone();
            blocks = match self
                .official_blocking(deadline, move || {
                    preprocessor.parse_layout_output_capped(&layout_text, max_layout_blocks)
                })
                .await
            {
                // Parse-class (Protocol) malformation of the LLM layout text and the per-page
                // layout block cap degrade to an empty layout. Service failures
                // (Http/Transport/Timeout) and document-level budget errors stay fatal so a
                // broken server is never masked.
                Err(error @ (VlmError::Protocol { .. } | VlmError::LimitExceeded { .. })) => {
                    warnings.push(format!(
                        "layout parse failed: {error}; continuing with an empty layout"
                    ));
                    Vec::new()
                }
                Err(error) => return Err(error),
                Ok(blocks) => blocks,
            };
        }
        let suppress = [
            (!formula_enable).then_some(BlockKind::EQUATION.into()),
            (!table_enable).then_some(BlockKind::TABLE.into()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        let preprocessor = self.preprocessor.clone();
        let (blocks, candidates, truncated) = self
            .official_blocking(deadline, move || {
                let (candidates, truncated) = preprocessor.semantic_candidates_truncated(
                    &mut blocks,
                    &suppress,
                    Some(image_analysis),
                    max_semantic_requests,
                );
                Ok((blocks, candidates, truncated))
            })
            .await?;
        // A page with more semantic candidates than allowed degrades to the first ones, never
        // fails the whole document; the blocks themselves are still emitted.
        if truncated {
            warnings.push(format!(
                "semantic requests exceed the per-page cap of {max_semantic_requests}; continuing with the first {max_semantic_requests} candidates"
            ));
        }
        let block_count = blocks.len();
        let page = image;
        if self.concurrency_model == ConcurrencyModel::TwoPhase {
            return self
                .official_two_step_semantic_two_phase(
                    blocks,
                    candidates,
                    page,
                    max_encoded_request_bytes,
                    max_encoded_batch_bytes,
                    max_requests_per_batch,
                    raw_budget,
                    encoded_budget,
                    resident_encoded_budget,
                    warnings,
                    raw_bytes,
                    encoded_bytes,
                    deadline,
                )
                .await;
        }
        type Encoder = Pin<
            Box<
                dyn Future<
                        Output = VlmResult<(
                            Vec<VlmLayoutBlock>,
                            VlmEncodedImage,
                            String,
                            Option<SamplingParams>,
                            usize,
                            usize,
                        )>,
                    > + Send,
            >,
        >;
        type Request = Pin<
            Box<
                dyn Future<Output = VlmResult<(usize, usize, String, usize, usize, Vec<String>)>>
                    + Send,
            >,
        >;
        let mut blocks = Some(blocks);
        let mut replies = vec![None; candidates.len()];
        let mut encoder: Option<Encoder> = None;
        let mut requests: FuturesUnordered<Request> = FuturesUnordered::new();
        let mut next_candidate = 0;
        let mut resident_bytes = 0usize;
        let mut encoder_reservation = 0usize;
        while next_candidate < candidates.len() || encoder.is_some() || !requests.is_empty() {
            if encoder.is_none()
                && next_candidate < candidates.len()
                && requests.len() < max_requests_per_batch
                && resident_bytes <= max_encoded_batch_bytes - max_encoded_request_bytes
            {
                let candidate = candidates[next_candidate].clone();
                let order = next_candidate;
                next_candidate += 1;
                encoder_reservation = max_encoded_request_bytes;
                resident_bytes += encoder_reservation;
                let client = self.clone();
                let page = page.clone();
                let cpu_semaphore = self.encode_cpu_semaphore.clone();
                let blocks_for_encode = blocks.take().expect("encoder owns blocks exclusively");
                let max_pixels = self.max_decoded_pixels;
                let preprocessor = client.preprocessor.clone();
                #[cfg(test)]
                let scheduler_hook = self.semantic_scheduler_hook.clone();
                #[cfg(test)]
                if let Some(hook) = &scheduler_hook {
                    (hook.state)(
                        resident_bytes.saturating_sub(encoder_reservation),
                        encoder_reservation,
                        requests.len(),
                    );
                }
                encoder =
                    Some(Box::pin(async move {
                        let _permit = cpu_semaphore.acquire_owned().await.map_err(|_| {
                            VlmError::Transport {
                                operation: "official PDF",
                                message: "encode semaphore closed".into(),
                            }
                        })?;
                        client
                            .official_blocking(deadline, move || {
                                #[cfg(test)]
                                if let Some(hook) = &scheduler_hook {
                                    (hook.before_encode)(order);
                                }
                                let mut blocks = blocks_for_encode;
                                let prepared = preprocessor.encode_semantic_candidate_capped(
                                    &page,
                                    &mut blocks,
                                    &candidate,
                                    max_pixels,
                                )?;
                                #[cfg(test)]
                                if let Some(hook) = &scheduler_hook {
                                    (hook.after_encode)(order);
                                }
                                Ok((
                                    blocks, prepared.0, prepared.1, prepared.2, prepared.3, order,
                                ))
                            })
                            .await
                    }));
            }
            tokio::select! {
                encoded = async {
                    match encoder.as_mut() {
                        Some(encoder) => encoder.as_mut().await,
                        None => std::future::pending().await,
                    }
                } => {
                    let (next_blocks, image, prompt, sampling, block_index, order) = encoded?;
                    blocks = Some(next_blocks);
                    resident_bytes = resident_bytes.checked_sub(encoder_reservation).expect("encoder reservation held");
                    encoder_reservation = 0;
                    let bytes = image.data.len();
                    if order >= replies.len() || block_index >= block_count {
                        return Err(protocol("official PDF", "semantic reply index is invalid"));
                    }
                    if bytes > max_encoded_request_bytes {
                        // A single block that encodes over the per-request cap degrades to empty
                        // content for this block only; sibling blocks and the page continue
                        // (mirrors the Protocol arm below).
                        warnings.push(cap_warning(
                            "semantic",
                            bytes,
                            max_encoded_request_bytes,
                            "per-request",
                            "empty content",
                        ));
                        replies[order] = Some((block_index, String::new()));
                        encoder = None;
                        continue;
                    }
                    // Overflow in the resident-bytes ledger is an internal invariant break, never
                    // degrade: keep it fatal (the tolerance arms only ever see LLM malformation).
                    let resident_after = resident_bytes.checked_add(bytes).ok_or(
                        VlmError::LimitExceeded {
                            resource: "encoded batch bytes",
                            limit: max_encoded_batch_bytes as u64,
                            actual: u64::MAX,
                        },
                    )?;
                    if resident_after > max_encoded_batch_bytes {
                        warnings.push(cap_warning(
                            "semantic",
                            bytes,
                            max_encoded_batch_bytes,
                            "batch",
                            "empty content",
                        ));
                        replies[order] = Some((block_index, String::new()));
                        encoder = None;
                        continue;
                    }
                    resident_bytes = resident_after;
                    // The document-level encoded budget and the returned encoded-bytes accounting
                    // count only the retained candidates: per-request- or batch-degraded
                    // candidates never reach the server, so charging them could only push the
                    // document over its budget (mirrors the two-phase accounting).
                    encoded_budget.charge(bytes as u64, "encoded document bytes")?;
                    encoded_bytes = encoded_bytes.saturating_add(bytes);
                    let request = self.request(VlmImageInput::Bytes { data: image.data, media_type: Some(image.media_type) }, prompt, sampling, None);
                    let backend = self.backend.clone();
                    let max_response_bytes = self.image_config.max_response_bytes;
                    let semaphore = self.layout_semaphore.clone();
                    let raw_budget = raw_budget.clone();
                    requests.push(Box::pin(async move {
                        let _permit = semaphore.acquire_owned().await.map_err(|_| VlmError::Transport {
                            operation: "official PDF",
                            message: "layout semaphore closed".into(),
                        })?;
                        match backend.predict_official_budgeted(request, max_response_bytes, Some(raw_budget), tokio::time::Instant::from_std(deadline), "semantic").await {
                            // Only parse-class (Protocol) malformation of the LLM reply degrades
                            // to empty content for this block. Resource/configuration failures and
                            // service failures (Http/Transport/Timeout) stay fatal so a wrong key
                            // or dead server is never masked as an empty successful document.
                            Ok((reply, raw_bytes, warnings)) => {
                                Ok((order, block_index, reply, raw_bytes, bytes, warnings))
                            }
                            Err(error @ VlmError::Protocol { .. }) => Ok((
                                order,
                                block_index,
                                String::new(),
                                0,
                                bytes,
                                vec![format!(
                                    "semantic request failed: {error}; continuing with empty content"
                                )],
                            )),
                            Err(error) => Err(error),
                        }
                    }));
                    encoder = None;
                    #[cfg(test)]
                    if let Some(hook) = &self.semantic_scheduler_hook {
                        (hook.state)(
                            resident_bytes.saturating_sub(encoder_reservation),
                            encoder_reservation,
                            requests.len(),
                        );
                    }
                }
                completed = requests.next(), if !requests.is_empty() => {
                    let (order, block_index, reply, bytes, lease, request_warnings) =
                        completed.expect("nonempty request queue")?;
                    warnings.extend(request_warnings);
                    resident_bytes = resident_bytes.checked_sub(lease).expect("request lease held");
                    if order >= replies.len() || block_index >= block_count {
                        return Err(protocol("official PDF", "semantic reply index is invalid"));
                    }
                    raw_bytes = raw_bytes.saturating_add(bytes);
                    replies[order] = Some((block_index, reply));
                    #[cfg(test)]
                    if let Some(hook) = &self.semantic_scheduler_hook {
                        (hook.completed)(order);
                        (hook.state)(
                            resident_bytes.saturating_sub(encoder_reservation),
                            encoder_reservation,
                            requests.len(),
                        );
                    }
                }
            }
        }
        self.complete_official_semantic_page(
            blocks.expect("encoder completed before semantic completion"),
            replies,
            warnings,
            raw_bytes,
            encoded_bytes,
            deadline,
        )
        .await
    }
}
