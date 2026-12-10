use std::sync::Arc;

use bytes::Bytes;
use futures_util::{StreamExt, stream};
use tokio::sync::Semaphore;

use crate::{
    VlmBatchCompletionStream, VlmError, VlmHttpClient, VlmRequest, VlmResult, VlmSemaphore,
    VlmSseStream,
};

use super::{
    budget::ByteBudget,
    quality::{
        body_temperature, next_retry_temperature, quality_failure, replace_temperature,
        stage_warning,
    },
    request::official_body,
    response::completion_text,
    worker::{json_body, json_worker},
};

struct FailFastBatch {
    inner: VlmBatchCompletionStream,
    failed: bool,
}
impl futures_core::Stream for FailFastBatch {
    type Item = VlmResult<(usize, String)>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        if self.failed {
            return std::task::Poll::Ready(None);
        }
        match std::pin::Pin::new(&mut self.inner).poll_next(cx) {
            std::task::Poll::Ready(Some(item)) => {
                if item.is_err() {
                    self.failed = true;
                }
                std::task::Poll::Ready(Some(item))
            }
            other => other,
        }
    }
}

impl VlmHttpClient {
    pub async fn predict(&self, request: VlmRequest) -> VlmResult<String> {
        self.complete(request, false).await
    }
    #[cfg(test)]
    pub(crate) async fn predict_official_budgeted(
        &self,
        request: VlmRequest,
        cap: usize,
        budget: Option<Arc<ByteBudget>>,
        deadline: tokio::time::Instant,
    ) -> VlmResult<(String, usize, Vec<String>)> {
        self.predict_official_budgeted_with_stage(request, cap, budget, deadline, "official")
            .await
    }

    pub(crate) async fn predict_official_budgeted_with_stage(
        &self,
        request: VlmRequest,
        cap: usize,
        budget: Option<Arc<ByteBudget>>,
        deadline: tokio::time::Instant,
        quality_stage: &'static str,
    ) -> VlmResult<(String, usize, Vec<String>)> {
        let config = self.config.clone();
        let model = self.model.clone();
        if tokio::time::Instant::now() >= deadline {
            return Err(VlmError::Timeout {
                operation: "official PDF",
            });
        }
        let body = tokio::time::timeout_at(
            deadline,
            tokio::task::spawn_blocking(
                self.task_work_lease
                    .wrap(move || official_body(config, model, request)),
            ),
        )
        .await
        .map_err(|_| VlmError::Timeout {
            operation: "official PDF",
        })?
        .map_err(|_| VlmError::Transport {
            operation: "chat",
            message: "body worker failed".into(),
        })??;
        let body = json_body(body, Some(deadline), &self.task_work_lease).await?;
        tokio::time::timeout_at(
            deadline,
            self.complete_limited(body, cap, budget, Some(deadline), true, Some(quality_stage)),
        )
        .await
        .map_err(|_| VlmError::Timeout {
            operation: "official PDF",
        })?
    }
    pub async fn batch_predict(&self, requests: Vec<VlmRequest>) -> VlmResult<Vec<String>> {
        self.aio_batch_predict(requests, None).await
    }
    pub async fn aio_batch_predict(
        &self,
        requests: Vec<VlmRequest>,
        semaphore: VlmSemaphore,
    ) -> VlmResult<Vec<String>> {
        let limit = semaphore
            .unwrap_or_else(|| Arc::new(Semaphore::new(self.config.max_concurrency.max(1))));
        let n = requests.len().max(1);
        let mut jobs = stream::iter(requests.into_iter().enumerate().map(|(i, r)| {
            let me = self.clone();
            let l = limit.clone();
            async move {
                let _permit = l.acquire_owned().await.map_err(|_| VlmError::Transport {
                    operation: "batch",
                    message: "semaphore closed".into(),
                })?;
                Ok((i, me.predict(r).await?))
            }
        }))
        .buffer_unordered(n);
        let mut out = Vec::new();
        while let Some(item) = jobs.next().await {
            out.push(item?)
        }
        out.sort_by_key(|x| x.0);
        Ok(out.into_iter().map(|x| x.1).collect())
    }
    pub fn stream_predict(&self, request: VlmRequest) -> VlmResult<VlmSseStream> {
        let (tx, s) = VlmSseStream::channel();
        let me = self.clone();
        std::thread::spawn(move || {
            let r = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| VlmError::Transport {
                    operation: "stream",
                    message: "runtime failed".into(),
                })
                .and_then(|rt| rt.block_on(me.sse(request, tx.clone())));
            if let Err(e) = r {
                let _ = tx.send(Err(e));
            }
        });
        Ok(s)
    }
    pub async fn aio_batch_predict_as_iter(
        &self,
        requests: Vec<VlmRequest>,
        semaphore: VlmSemaphore,
    ) -> VlmResult<VlmBatchCompletionStream> {
        let l = semaphore
            .unwrap_or_else(|| Arc::new(Semaphore::new(self.config.max_concurrency.max(1))));
        let width = requests.len().max(1);
        let client = self.clone();
        let producer = stream::iter(requests.into_iter().enumerate().map(move |(i, r)| {
            let me = client.clone();
            let p = l.clone();
            async move {
                let _permit = p.acquire_owned().await.map_err(|_| VlmError::Transport {
                    operation: "batch",
                    message: "semaphore closed".into(),
                })?;
                me.predict(r).await.map(|v| (i, v))
            }
        }))
        .buffer_unordered(width);
        // The semaphore, not a snapshot of its permits, controls active HTTP work.
        Ok(Box::pin(FailFastBatch {
            inner: Box::pin(producer),
            failed: false,
        }))
    }

    async fn complete(&self, r: VlmRequest, streaming: bool) -> VlmResult<String> {
        // Legacy transport path has no warning sink and must stay strict: malformed LLM replies
        // surface as protocol errors instead of silently empty strings. The official route
        // degrades them via `predict_official_budgeted`.
        let body = json_body(self.body(r, streaming).await?, None, &self.task_work_lease).await?;
        self.complete_limited(
            body,
            self.config.max_response_bytes,
            None,
            None,
            false,
            None,
        )
        .await
        .map(|x| x.0)
    }
    async fn complete_limited(
        &self,
        body: Bytes,
        cap: usize,
        budget: Option<Arc<ByteBudget>>,
        deadline: Option<tokio::time::Instant>,
        degrade: bool,
        quality_stage: Option<&'static str>,
    ) -> VlmResult<(String, usize, Vec<String>)> {
        let quality_enabled = degrade && self.temperature_retry && quality_stage.is_some();
        let base_temperature = if quality_enabled {
            let body = body.clone();
            Some(
                json_worker(deadline, "chat", &self.task_work_lease, move || {
                    Ok(body_temperature(&body))
                })
                .await?,
            )
        } else {
            None
        }
        .flatten();
        let mut request_body = body;
        let mut total_bytes: usize = 0;
        let mut quality_retries = 0;
        let mut warnings = Vec::new();
        loop {
            if let Some(deadline) = deadline
                && tokio::time::Instant::now() >= deadline
            {
                return Err(VlmError::Timeout {
                    operation: "official PDF",
                });
            }
            let mut transport_retries_used = 0;
            let (v, bytes) = self
                .send_json_limited(
                    "chat",
                    self.url("chat/completions")?,
                    Some(request_body.clone()),
                    cap,
                    budget.clone(),
                    deadline,
                    &mut transport_retries_used,
                )
                .await?;
            total_bytes = total_bytes.saturating_add(bytes);
            let (text, response_warnings) = if deadline.is_some() {
                let allow_truncated_content = self.config.allow_truncated_content;
                let end_token = self.config.end_token.clone();
                json_worker(deadline, "chat", &self.task_work_lease, move || {
                    let mut response_warnings = Vec::new();
                    let text = completion_text(
                        v,
                        allow_truncated_content,
                        &end_token,
                        &mut response_warnings,
                        degrade,
                    )?;
                    Ok((text, response_warnings))
                })
                .await?
            } else {
                let mut response_warnings = Vec::new();
                let text = completion_text(
                    v,
                    self.config.allow_truncated_content,
                    &self.config.end_token,
                    &mut response_warnings,
                    degrade,
                )?;
                (text, response_warnings)
            };
            warnings.extend(
                response_warnings
                    .into_iter()
                    .map(|warning| stage_warning(quality_stage, warning)),
            );
            let Some(reason) = quality_enabled
                .then(|| quality_failure(&text, quality_stage.expect("quality stage is present")))
                .flatten()
            else {
                return Ok((text, total_bytes, warnings));
            };
            let Some(base_temperature) = base_temperature else {
                return Ok((text, total_bytes, warnings));
            };
            let Some(next_temperature) = next_retry_temperature(base_temperature, quality_retries)
            else {
                return Ok((text, total_bytes, warnings));
            };
            if let Some(deadline) = deadline
                && tokio::time::Instant::now() >= deadline
            {
                return Err(VlmError::Timeout {
                    operation: "official PDF",
                });
            }
            let next_body = self
                .temperature_body(request_body.clone(), next_temperature, deadline)
                .await?;
            warnings.push(stage_warning(
                quality_stage,
                format!("temperature retry: temperature={next_temperature:.1} quality={reason}"),
            ));
            request_body = next_body;
            quality_retries = quality_retries.saturating_add(1);
        }
    }

    async fn temperature_body(
        &self,
        body: Bytes,
        temperature: f32,
        deadline: Option<tokio::time::Instant>,
    ) -> VlmResult<Bytes> {
        json_worker(deadline, "chat", &self.task_work_lease, move || {
            replace_temperature(body, temperature)
        })
        .await
    }
}
