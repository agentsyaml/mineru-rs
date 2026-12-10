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
    /// Shared tail of the classic and two-phase semantic pipelines: fill reply content into the
    /// layout blocks in source order, snapshot them, and run the shared cleaner.
    pub(super) async fn complete_official_semantic_page(
        &self,
        mut blocks: Vec<VlmLayoutBlock>,
        replies: Vec<Option<(usize, String)>>,
        mut warnings: Vec<String>,
        raw_bytes: usize,
        encoded_bytes: usize,
        deadline: Instant,
    ) -> VlmResult<(
        Vec<ModelBlock>,
        Vec<VlmLayoutBlock>,
        usize,
        usize,
        Vec<String>,
    )> {
        for reply in replies {
            let (index, reply) =
                reply.ok_or_else(|| protocol("official PDF", "semantic reply missing"))?;
            blocks[index].content = Some(reply);
        }
        let preprocessor = self.preprocessor.clone();
        let (snapshot, cleaned, snapshot_warnings) = self
            .official_blocking(deadline, move || {
                let mut snapshot = Vec::with_capacity(blocks.len());
                let mut snapshot_warnings = Vec::new();
                for block in &blocks {
                    let (snapshot_block, warning) = official_snapshot_block(block.clone())?;
                    snapshot_warnings.extend(warning);
                    snapshot.push(snapshot_block);
                }
                for block in &mut blocks {
                    if let Some(content) = block.content.clone() {
                        let mut native = from_vlm(block.clone());
                        vlm_postprocess::clean_block(&mut native, content);
                        *block = to_vlm(native);
                    }
                }
                Ok((
                    snapshot,
                    preprocessor.post_process(blocks)?,
                    snapshot_warnings,
                ))
            })
            .await?;
        warnings.extend(snapshot_warnings);
        Ok((snapshot, cleaned, raw_bytes, encoded_bytes, warnings))
    }

    /// Two-phase semantic pipeline (encode-all, then request-all) used when
    /// `MINERU_OFFICIAL_CONCURRENCY_MODEL=two-phase`. The branch gate in
    /// `official_two_step_snapshot_page_core` sends the page here instead of the classic
    /// single-slot pipeline; degradation, deadline, budget, order, and FailFast semantics match
    /// the classic path, only the concurrency shape differs.
    ///
    /// Memory characteristic: encode-all stages candidates in chunks of `encode_cpu_parallelism`
    /// (the encode CPU semaphore's capacity), retaining or degrading each chunk's results before
    /// the next chunk encodes, so a single page's encoded peak stays at `max_encoded_batch_bytes`
    /// plus one chunk. The document-wide resident-bytes ledger (`resident_encoded_budget`) is a
    /// defensive invariant sentinel that bounds cumulative retained bytes across the window
    /// (batch cap times window page count), not a page-residency cap.
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn official_two_step_semantic_two_phase(
        &self,
        mut blocks: Vec<VlmLayoutBlock>,
        candidates: Vec<SemanticCandidate>,
        page: Arc<RgbImage>,
        max_encoded_request_bytes: usize,
        max_encoded_batch_bytes: usize,
        max_requests_per_batch: usize,
        raw_budget: Arc<ByteBudget>,
        encoded_budget: Arc<ByteBudget>,
        resident_encoded_budget: Arc<ByteBudget>,
        mut warnings: Vec<String>,
        mut raw_bytes: usize,
        mut encoded_bytes: usize,
        deadline: Instant,
    ) -> VlmResult<(
        Vec<ModelBlock>,
        Vec<VlmLayoutBlock>,
        usize,
        usize,
        Vec<String>,
    )> {
        let block_count = blocks.len();
        let max_pixels = self.max_decoded_pixels;
        let mut replies = vec![None; candidates.len()];
        // Phase 1, encode-all in chunks: candidates encode in chunks of the encode CPU
        // semaphore's capacity so one chunk runs fully in parallel, then each chunk's results
        // are immediately retained or degraded (classic rules) before the next chunk encodes.
        // Peak residency is therefore <= max_encoded_batch_bytes plus one chunk. The encoders
        // never touch `blocks`; each returns its table token map so the map is backfilled
        // between chunks (no encoder runs concurrently with a backfill).
        //
        // Note: accounting timing differs slightly from classic — chunks before a later encode
        // failure may already have been charged to the document budgets, but the page returns
        // Err and the whole document aborts, so those charges are unobservable. Deliberately
        // accepted.
        type TwoPhaseEncoder =
            Pin<Box<dyn Future<Output = VlmResult<(EncodedCandidateWithTokens, usize)>> + Send>>;
        let chunk = self.encode_cpu_parallelism.max(1);
        let mut resident_bytes = 0usize;
        // Retained candidates in source order, drained by the request-all stage.
        let mut retained: Vec<(
            usize,
            VlmEncodedImage,
            String,
            Option<SamplingParams>,
            usize,
        )> = Vec::new();
        {
            let cpu_semaphore = self.encode_cpu_semaphore.clone();
            let mut chunk_start = 0;
            while chunk_start < candidates.len() {
                let chunk_end = (chunk_start + chunk).min(candidates.len());
                let mut encoders: FuturesUnordered<TwoPhaseEncoder> = FuturesUnordered::new();
                for (local_idx, candidate) in candidates[chunk_start..chunk_end].iter().enumerate()
                {
                    let order = chunk_start + local_idx;
                    let candidate = candidate.clone();
                    let page = page.clone();
                    let client = self.clone();
                    let preprocessor = client.preprocessor.clone();
                    let semaphore = cpu_semaphore.clone();
                    #[cfg(test)]
                    let scheduler_hook = self.semantic_scheduler_hook.clone();
                    encoders.push(Box::pin(async move {
                        let _permit =
                            semaphore
                                .acquire_owned()
                                .await
                                .map_err(|_| VlmError::Transport {
                                    operation: "official PDF",
                                    message: "encode semaphore closed".into(),
                                })?;
                        client
                            .official_blocking(deadline, move || {
                                #[cfg(test)]
                                if let Some(hook) = &scheduler_hook {
                                    (hook.before_encode)(order);
                                }
                                let prepared = preprocessor
                                    .encode_semantic_candidate_capped_with_tokens(
                                        &page, &candidate, max_pixels,
                                    )?;
                                #[cfg(test)]
                                if let Some(hook) = &scheduler_hook {
                                    (hook.after_encode)(order);
                                }
                                Ok((
                                    (prepared.0, prepared.1, prepared.2, prepared.3, prepared.4),
                                    order,
                                ))
                            })
                            .await
                    }));
                }
                let mut chunk_results: Vec<Option<EncodedCandidateWithTokens>> =
                    (0..(chunk_end - chunk_start)).map(|_| None).collect();
                while let Some(result) = encoders.next().await {
                    // FailFast: an encode failure is internal (never LLM malformation), so the
                    // first error aborts the page exactly like the classic single-slot encoder.
                    let (encoded, order) = result?;
                    chunk_results[order - chunk_start] = Some(encoded);
                }
                // Retain or degrade this chunk in source order with the classic page-local
                // accounting rules (order, token-map backfill, and warning text unchanged).
                for (local_idx, chunk_result) in chunk_results.into_iter().enumerate() {
                    let order = chunk_start + local_idx;
                    let (image, prompt, sampling, original_index, tokens) =
                        chunk_result.expect("two-phase chunk encode result present");
                    let bytes = image.data.len();
                    if order >= replies.len() || original_index >= block_count {
                        return Err(protocol("official PDF", "semantic reply index is invalid"));
                    }
                    if !tokens.is_empty() {
                        blocks[original_index].metadata.insert(
                            "_table_image_token_map".into(),
                            serde_json::Value::Object(tokens),
                        );
                    }
                    if bytes > max_encoded_request_bytes {
                        // A single block that encodes over the per-request cap degrades to empty
                        // content for this block only; sibling blocks and the page continue
                        // (mirrors the classic Protocol arm).
                        warnings.push(cap_warning(
                            "semantic",
                            bytes,
                            max_encoded_request_bytes,
                            "per-request",
                            "empty content",
                        ));
                        replies[order] = Some((original_index, String::new()));
                        continue;
                    }
                    // Overflow in the resident-bytes ledger is an internal invariant break, never
                    // degrade: keep it fatal (the tolerance arms only ever see LLM malformation).
                    let resident_after =
                        resident_bytes
                            .checked_add(bytes)
                            .ok_or(VlmError::LimitExceeded {
                                resource: "encoded batch bytes",
                                limit: max_encoded_batch_bytes as u64,
                                actual: u64::MAX,
                            })?;
                    if resident_after > max_encoded_batch_bytes {
                        warnings.push(cap_warning(
                            "semantic",
                            bytes,
                            max_encoded_batch_bytes,
                            "batch",
                            "empty content",
                        ));
                        replies[order] = Some((original_index, String::new()));
                        continue;
                    }
                    resident_bytes = resident_after;
                    // The document-level encoded budget and the returned encoded-bytes accounting
                    // count only the retained candidates: the bytes of per-request- or
                    // batch-degraded candidates never reach the server, so charging them could
                    // only push the document over its budget and fail the whole page — the
                    // failure mode classic avoids by never encoding admission-gated candidates.
                    // (Both pipelines count only retained candidates.)
                    encoded_budget.charge(bytes as u64, "encoded document bytes")?;
                    encoded_bytes = encoded_bytes.saturating_add(bytes);
                    // Document-wide resident-encoded-bytes ledger created by the window function.
                    // It is a defensive invariant sentinel, not a binding control: per-page
                    // retained bytes stay <= the batch cap and every page in the window charges
                    // once, so the cumulative bound is batch x window pages and it can only trip
                    // on broken accounting — when it does, it fails the document exactly like the
                    // encoded budget.
                    resident_encoded_budget.charge(bytes as u64, "encoded resident bytes")?;
                    retained.push((order, image, prompt, sampling, original_index));
                }
                chunk_start = chunk_end;
            }
        }
        type TwoPhaseRequest = Pin<
            Box<
                dyn Future<Output = VlmResult<(usize, usize, String, usize, usize, Vec<String>)>>
                    + Send,
            >,
        >;
        let mut requests: FuturesUnordered<TwoPhaseRequest> = FuturesUnordered::new();
        let backend = self.backend.clone();
        let semaphore = self.layout_semaphore.clone();
        // Per-page request admission: `max_requests_per_batch` bounds how many of this page's
        // semantic requests may be in flight at once (the `--batch-size` knob's two-phase
        // semantics), nested under the global request-level `layout_semaphore`. Zero is rejected
        // by the page core before we get here; `.max(1)` guards the semaphore constructor.
        let batch_semaphore = Arc::new(Semaphore::new(max_requests_per_batch.max(1)));
        let max_response_bytes = self.image_config.max_response_bytes;
        for (order, image, prompt, sampling, original_index) in retained {
            let bytes = image.data.len();
            let request = self.request(
                VlmImageInput::Bytes {
                    data: image.data,
                    media_type: Some(image.media_type),
                },
                prompt,
                sampling,
                None,
            );
            let backend = backend.clone();
            let semaphore = semaphore.clone();
            let batch_semaphore = batch_semaphore.clone();
            let raw_budget = raw_budget.clone();
            requests.push(Box::pin(async move {
                let _batch_permit =
                    batch_semaphore
                        .acquire_owned()
                        .await
                        .map_err(|_| VlmError::Transport {
                            operation: "official PDF",
                            message: "semantic batch semaphore closed".into(),
                        })?;
                let _permit = semaphore
                    .acquire_owned()
                    .await
                    .map_err(|_| VlmError::Transport {
                        operation: "official PDF",
                        message: "layout semaphore closed".into(),
                    })?;
                match backend
                    .predict_official_budgeted(
                        request,
                        max_response_bytes,
                        Some(raw_budget),
                        tokio::time::Instant::from_std(deadline),
                        "semantic",
                    )
                    .await
                {
                    // Only parse-class (Protocol) malformation of the LLM reply degrades to empty
                    // content for this block. Resource/configuration failures and service
                    // failures (Http/Transport/Timeout) stay fatal so a wrong key or dead server
                    // is never masked as an empty successful document — same as classic.
                    Ok((reply, raw_bytes, warnings)) => {
                        Ok((order, original_index, reply, raw_bytes, bytes, warnings))
                    }
                    Err(error @ VlmError::Protocol { .. }) => Ok((
                        order,
                        original_index,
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
        }
        // Phase 2, request-all: every retained candidate's HTTP request runs concurrently under
        // the request-level semaphore; replies are backfilled by order.
        while !requests.is_empty() {
            let (order, block_index, reply, bytes, lease, request_warnings) =
                requests.next().await.expect("nonempty request queue")?;
            warnings.extend(request_warnings);
            resident_bytes = resident_bytes
                .checked_sub(lease)
                .expect("request lease held");
            if order >= replies.len() || block_index >= block_count {
                return Err(protocol("official PDF", "semantic reply index is invalid"));
            }
            raw_bytes = raw_bytes.saturating_add(bytes);
            replies[order] = Some((block_index, reply));
            #[cfg(test)]
            if let Some(hook) = &self.semantic_scheduler_hook {
                (hook.completed)(order);
                (hook.state)(resident_bytes, 0, requests.len());
            }
        }
        self.complete_official_semantic_page(
            blocks,
            replies,
            warnings,
            raw_bytes,
            encoded_bytes,
            deadline,
        )
        .await
    }
}
