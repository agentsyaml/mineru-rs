use reqwest::header::CONTENT_TYPE;

use crate::{VlmError, VlmHttpClient, VlmRequest, VlmResult, error::sanitize_vlm_error_bytes};

use super::{
    budget::read_limited,
    errors::{limit, protocol, retry_error, retry_status, transport},
    retry::{retry_after, retry_wait},
    sse::{sse_event, sse_line},
    worker::json_body,
};

impl VlmHttpClient {
    pub(super) async fn sse(
        &self,
        r: VlmRequest,
        tx: std::sync::mpsc::Sender<VlmResult<String>>,
    ) -> VlmResult<()> {
        let body = json_body(self.body(r, true).await?, None, &self.task_work_lease).await?;
        let mut attempt = 0;
        let mut response = loop {
            match self
                .headers(
                    self.http
                        .post(self.url("chat/completions")?)
                        .header(CONTENT_TYPE, "application/json")
                        .body(body.clone()),
                )
                .send()
                .await
            {
                Ok(x) if x.status().is_success() => break x,
                Ok(x) => {
                    let retry = retry_status(x.status());
                    let wait = retry_after(&x);
                    if retry && attempt < self.config.max_retries {
                        retry_wait(attempt, self.config.retry_backoff_factor, wait).await;
                        attempt += 1;
                        continue;
                    }
                    return Err(VlmError::Http {
                        operation: "stream",
                        status: x.status().as_u16(),
                        body: sanitize_vlm_error_bytes(
                            &read_limited(x, self.config.max_diagnostic_bytes, "diagnostic")
                                .await
                                .unwrap_or_default(),
                            self.config.max_diagnostic_bytes,
                        ),
                    });
                }
                Err(e) if retry_error(&e) && attempt < self.config.max_retries => {
                    retry_wait(attempt, self.config.retry_backoff_factor, None).await;
                    attempt += 1
                }
                Err(e) => return Err(transport("stream", &e)),
            }
        };
        if response
            .content_length()
            .is_some_and(|n| n > self.config.max_response_bytes as u64)
        {
            return Err(VlmError::LimitExceeded {
                resource: "response",
                limit: self.config.max_response_bytes as u64,
                actual: response.content_length().unwrap_or(0),
            });
        }
        let mut wire = 0;
        let mut assembled = 0;
        let mut pending = Vec::new();
        let mut event = Vec::new();
        let mut done = false;
        let mut terminal = false;
        while let Some(c) = response
            .chunk()
            .await
            .map_err(|e| transport("stream", &e))?
        {
            wire += c.len();
            if wire > self.config.max_response_bytes {
                return Err(limit("response", self.config.max_response_bytes, wire));
            }
            pending.extend_from_slice(&c);
            while let Some(n) = pending.iter().position(|b| *b == b'\n') {
                let mut line = pending.drain(..=n).collect::<Vec<_>>();
                if line.last() == Some(&b'\n') {
                    line.pop();
                }
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                sse_line(
                    &line,
                    &mut event,
                    &tx,
                    &mut assembled,
                    self.config.max_response_bytes,
                    &mut done,
                    &mut terminal,
                    self.config.allow_truncated_content,
                )?;
                if done {
                    return Ok(());
                }
            }
        }
        if !pending.is_empty() {
            sse_line(
                &pending,
                &mut event,
                &tx,
                &mut assembled,
                self.config.max_response_bytes,
                &mut done,
                &mut terminal,
                self.config.allow_truncated_content,
            )?;
        }
        if !event.is_empty() {
            sse_event(
                &mut event,
                &tx,
                &mut assembled,
                self.config.max_response_bytes,
                &mut done,
                &mut terminal,
                self.config.allow_truncated_content,
            )?;
        }
        if done {
            Ok(())
        } else {
            Err(protocol("stream", "SSE stream ended without [DONE]"))
        }
    }
}
