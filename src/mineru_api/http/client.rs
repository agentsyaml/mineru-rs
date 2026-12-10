use super::super::archive::{self, ArchiveLimits, DownloadedZip};
use super::super::{
    InputDocument, RemoteEnv, RemoteOptions, ServerHealth, StatusSnapshot, SubmitResponse,
    normalize_api_url, request_form, validate_health,
};
use super::origin::{
    OriginFingerprint, canonicalize_submit_response, raw_authority, redirect_policy,
    validate_task_url,
};
use super::payload::{DIAG_BODY_CAP, checked_body_len, safe_json, submit_response};
use super::upload::{mime_for, upload_part};
use crate::error::sanitize_vlm_error_bytes;
use futures_util::StreamExt;
use reqwest::{Client, Response, multipart::Form};
use serde_json::Value;
use std::{future::Future, time::Duration};

pub async fn whole_operation_timeout<T>(
    duration: Duration,
    operation: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    tokio::time::timeout(duration, operation)
        .await
        .map_err(|_| "task submission timed out".to_string())?
}

#[derive(Clone, Copy)]
pub struct Timing {
    pub(super) acquisition: Duration,
    pub(super) send: Duration,
    pub(super) interval: Duration,
}
impl Default for Timing {
    fn default() -> Self {
        Self {
            acquisition: Duration::from_secs(60),
            send: Duration::from_secs(300),
            interval: Duration::from_secs(1),
        }
    }
}

pub(crate) struct MineruApiClient {
    base: String,
    pub(super) origin: OriginFingerprint,
    pub(super) client: Client,
    timing: Timing,
}
impl MineruApiClient {
    #[cfg(test)]
    pub(crate) fn new(base_url: &str) -> Result<Self, String> {
        Self::with_connect_timeout(base_url, Duration::from_secs(10), None)
    }

    /// Crate-private construction carrying the frozen Phase-1B transport timing.
    pub(crate) fn new_with_transport(
        base_url: &str,
        connect_timeout: Duration,
        acquisition: Duration,
        send: Duration,
        interval: Duration,
        api_key: Option<String>,
    ) -> Result<Self, String> {
        let mut client = Self::with_connect_timeout(base_url, connect_timeout, api_key)?;
        client.timing = Timing {
            acquisition,
            send,
            interval,
        };
        Ok(client)
    }

    fn with_connect_timeout(
        base_url: &str,
        connect_timeout: Duration,
        api_key: Option<String>,
    ) -> Result<Self, String> {
        let base = normalize_api_url(base_url);
        if base.is_empty() {
            return Err("API URL is empty".into());
        }
        let authority = raw_authority(&base).ok_or_else(|| "invalid API URL".to_string())?;
        if authority.has_userinfo {
            return Err("invalid API URL".into());
        }
        let parsed = url::Url::parse(&base).map_err(|_| "invalid API URL".to_string())?;
        if !matches!(parsed.scheme(), "http" | "https")
            || parsed.host().is_none()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return Err("invalid API URL".into());
        }
        let request_port = parsed.port().map(|port| port.to_string());
        let redirect_origin = parsed.clone();
        let mut builder = Client::builder()
            .redirect(redirect_policy(redirect_origin))
            .connect_timeout(connect_timeout)
            // Ambient system proxies (common on Windows) hijack loopback/127.0.0.1 API traffic
            // and answer 502/504, breaking local MinerU servers. API requests must go direct.
            .no_proxy();
        // Trim before both the emptiness check and the header build (a trailing newline from a
        // key file must not silently disable auth). An unrepresentable header value fails loud
        // instead of sending an unauthenticated request, mirroring the direct route's validation.
        if let Some(key) = api_key
            .map(|key| key.trim().to_owned())
            .filter(|key| !key.is_empty())
        {
            let value =
                reqwest::header::HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| {
                    "invalid API key: must be nonempty and contain no control characters"
                        .to_string()
                })?;
            let mut headers = reqwest::header::HeaderMap::new();
            headers.insert(reqwest::header::AUTHORIZATION, value);
            builder = builder.default_headers(headers);
        }
        let client = builder
            .build()
            .map_err(|_| "unable to construct API client".to_string())?;
        Ok(Self {
            base,
            origin: OriginFingerprint {
                parsed,
                request_port,
            },
            client,
            timing: Timing::default(),
        })
    }
    #[cfg(test)]
    pub(super) fn with_timing(base: &str, timing: Timing) -> Self {
        let mut client = Self::new(base).unwrap();
        client.timing = timing;
        client
    }

    pub(crate) async fn health(&self) -> Result<ServerHealth, String> {
        tokio::time::timeout(self.timing.acquisition, async {
            let response = self
                .client
                .get(format!("{}/health", self.base))
                .send()
                .await
                .map_err(|_| "request connection failed".to_string())?;
            if response.status() != reqwest::StatusCode::OK {
                return Err(self.http_error("health", response).await);
            }
            validate_health(&self.base, &self.json(response).await?)
        })
        .await
        .map_err(|_| "response acquisition timed out".to_string())?
    }

    pub(crate) async fn submit(
        &self,
        options: &RemoteOptions,
        documents: &[InputDocument],
    ) -> Result<SubmitResponse, String> {
        let mut form = Form::new();
        for (key, value) in request_form(options) {
            form = form.text(key, value);
        }
        for document in documents {
            let extension = document
                .path
                .extension()
                .and_then(|v| v.to_str())
                .unwrap_or("");
            let filename = format!(
                "{}{}",
                document.stem,
                if extension.is_empty() {
                    String::new()
                } else {
                    format!(".{extension}")
                }
            );
            let part = upload_part(document, options.max_input_bytes)
                .await?
                .file_name(filename)
                .mime_str(mime_for(&document.path))
                .map_err(|_| "invalid upload MIME type".to_string())?;
            form = form.part("files", part);
        }
        // One deadline covers upload and response acquisition; reqwest exposes no separate phase here.
        whole_operation_timeout(self.timing.send, async {
            let response = self
                .client
                .post(format!("{}/tasks", self.base))
                .multipart(form)
                .send()
                .await
                .map_err(|_| "task submission failed".to_string())?;
            if response.status() != reqwest::StatusCode::ACCEPTED {
                return Err(self.http_error("task submission", response).await);
            }
            let body = self.body(response).await?;
            let value = serde_json::from_slice(&body).map_err(|_| {
                format!(
                    "invalid JSON payload: {}",
                    sanitize_vlm_error_bytes(&body, DIAG_BODY_CAP)
                )
            })?;
            canonicalize_submit_response(&self.origin, submit_response(&value)?)
        })
        .await
    }

    pub(crate) async fn poll(
        &self,
        status_url: &str,
        env: RemoteEnv,
        mut callback: Option<&mut (dyn FnMut(StatusSnapshot) + Send)>,
    ) -> Result<(), String> {
        let status_url = validate_task_url(&self.origin.parsed, status_url, "status_url")?;
        let timeout = Duration::try_from_secs_f64(env.result_timeout_seconds)
            .map_err(|_| "task result deadline is invalid".to_string())?;
        let deadline = tokio::time::Instant::now()
            .checked_add(timeout)
            .ok_or_else(|| "task result deadline is invalid".to_string())?;
        if timeout.is_zero() {
            return Err("task result deadline expired".into());
        }
        tokio::time::timeout_at(deadline, async {
            loop {
                let value = match self.poll_attempt(status_url.as_str()).await {
                    Ok(value) => value,
                    Err(e) if e == "response acquisition timed out" => {
                        self.sleep().await;
                        continue;
                    }
                    Err(e) => return Err(e),
                };
                let status = value
                    .get("status")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("invalid task status payload: {}", safe_json(&value)))?;
                let snapshot = StatusSnapshot {
                    status: status.into(),
                    queued_ahead: value.get("queued_ahead").and_then(Value::as_i64),
                };
                match status {
                    "pending" | "processing" => {
                        if let Some(callback) = callback.as_mut() {
                            // Synchronous callback work cannot be preempted if it runs past the deadline.
                            callback(snapshot);
                        }
                        self.sleep().await;
                    }
                    "completed" => return Ok(()),
                    _ => return Err(format!("task failed: {}", safe_json(&value))),
                }
            }
        })
        .await
        .map_err(|_| "task result deadline expired".to_string())?
    }

    pub(crate) async fn download_result_zip(
        &self,
        result_url: &str,
        task: &str,
        env: RemoteEnv,
        limits: ArchiveLimits,
    ) -> Result<DownloadedZip, String> {
        let result_url = validate_task_url(&self.origin.parsed, result_url, "result_url")?;
        let timeout = Duration::try_from_secs_f64(env.download_timeout_seconds)
            .map_err(|_| "result download timeout is invalid".to_string())?;
        archive::download(&self.client, result_url.as_str(), task, timeout, limits).await
    }

    async fn sleep(&self) {
        tokio::time::sleep(self.timing.interval).await;
    }
    async fn poll_attempt(&self, status_url: &str) -> Result<Value, String> {
        tokio::time::timeout(self.timing.acquisition, async {
            let response = self.client.get(status_url).send().await.map_err(|error| {
                if error.is_connect() {
                    "request connection failed".to_string()
                } else {
                    "task status request failed".to_string()
                }
            })?;
            if response.status() != reqwest::StatusCode::OK {
                return Err(self.http_error("task status", response).await);
            }
            self.json(response).await
        })
        .await
        .map_err(|_| "response acquisition timed out".to_string())?
    }
    async fn json(&self, response: Response) -> Result<Value, String> {
        let body = self.body(response).await?;
        serde_json::from_slice(&body).map_err(|_| {
            format!(
                "invalid JSON payload: {}",
                sanitize_vlm_error_bytes(&body, DIAG_BODY_CAP)
            )
        })
    }
    async fn http_error(&self, context: &str, response: Response) -> String {
        let status = response.status();
        match self.body(response).await {
            Ok(body) => format!(
                "{context} HTTP {status}: {}",
                sanitize_vlm_error_bytes(&body, DIAG_BODY_CAP)
            ),
            Err(_) => format!("{context} HTTP {status}"),
        }
    }
    async fn body(&self, response: Response) -> Result<Vec<u8>, String> {
        let mut stream = response.bytes_stream();
        let mut body = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|_| "response body failed".to_string())?;
            if checked_body_len(body.len(), chunk.len())? > DIAG_BODY_CAP {
                return Err("response body exceeds limit".into());
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }
}
