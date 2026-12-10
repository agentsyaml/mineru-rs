use std::sync::Arc;

use bytes::Bytes;
use reqwest::{Client, header::CONTENT_TYPE, redirect::Policy};
use serde_json::Value;
use url::Url;

use crate::{TaskWorkLease, VlmError, VlmHttpConfig, VlmResult, error::sanitize_vlm_error_bytes};

use super::{
    budget::{ByteBudget, read_limited, read_limited_budgeted},
    errors::{retry_error, retry_status, transport},
    request::{model_candidates, valid_server},
    retry::{retry_after, retry_wait},
    worker::json_response,
};

#[derive(Clone)]
pub struct VlmHttpClient {
    pub(super) config: Arc<VlmHttpConfig>,
    pub(super) temperature_retry: bool,
    pub(super) http: Client,
    pub(super) base: Url,
    pub(super) model: String,
    pub(super) task_work_lease: TaskWorkLease,
}
impl std::fmt::Debug for VlmHttpClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VlmHttpClient")
            .field("configured", &true)
            .finish()
    }
}

impl VlmHttpClient {
    pub async fn connect(config: VlmHttpConfig) -> VlmResult<Self> {
        Self::connect_with_temperature_retry(config, false).await
    }

    pub async fn connect_with_temperature_retry(
        config: VlmHttpConfig,
        temperature_retry: bool,
    ) -> VlmResult<Self> {
        Self::connect_for_task_with_temperature_retry(
            config,
            temperature_retry,
            TaskWorkLease::default(),
        )
        .await
    }

    pub(crate) async fn connect_for_task_with_temperature_retry(
        config: VlmHttpConfig,
        temperature_retry: bool,
        task_work_lease: TaskWorkLease,
    ) -> VlmResult<Self> {
        if config.invalid_server_url {
            return Err(VlmError::InvalidConfig("invalid server URL".into()));
        }
        let base = config.server_url.clone().ok_or_else(|| {
            VlmError::InvalidConfig("MINERU_VL_SERVER or server_url is required".into())
        })?;
        if !valid_server(&base) {
            return Err(VlmError::InvalidConfig(
                "server_url must be a safe HTTP(S) URL".into(),
            ));
        }
        let builder = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(config.http_timeout)
            .connect_timeout(config.connect_timeout)
            .pool_max_idle_per_host(config.max_keepalive_connections)
            .pool_idle_timeout(config.keepalive_expiry);
        let http = builder.build().map_err(|e| transport("connect", &e))?;
        let client = Self {
            config: Arc::new(config),
            temperature_retry,
            http,
            base,
            model: String::new(),
            task_work_lease,
        };
        let requested = client
            .config
            .model_name
            .clone()
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty());
        let model = if let Some(name) = requested {
            if !client.config.skip_model_name_checking
                && !client.models().await?.iter().any(|model| model == &name)
            {
                return Err(VlmError::InvalidConfig(
                    "configured model was not returned by /v1/models".into(),
                ));
            }
            name
        } else {
            let models = client.models().await?;
            if models.len() == 1 && !models[0].trim().is_empty() {
                models[0].clone()
            } else {
                return Err(VlmError::InvalidConfig(format!(
                    "model_name is required unless /v1/models returns exactly one model{}",
                    model_candidates(&models)
                )));
            }
        };
        Ok(Self { model, ..client })
    }

    async fn models(&self) -> VlmResult<Vec<String>> {
        let v = self.send_json("models", self.url("models")?, None).await?;
        let mut models = v
            .get("data")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|x| x.get("id").and_then(Value::as_str))
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        models.sort_unstable();
        models.dedup();
        Ok(models)
    }

    pub(super) fn url(&self, suffix: &str) -> VlmResult<Url> {
        let mut u = self.base.clone();
        let append_v1 = u
            .path_segments()
            .and_then(|segments| segments.filter(|segment| !segment.is_empty()).next_back())
            != Some("v1");
        let trailing_empty_segments = u
            .path_segments()
            .map(|segments| {
                segments
                    .rev()
                    .take_while(|segment| segment.is_empty())
                    .count()
            })
            .unwrap_or(0);
        let mut segments = u
            .path_segments_mut()
            .map_err(|_| VlmError::InvalidConfig("server_url must be a base URL".into()))?;
        for _ in 0..trailing_empty_segments {
            segments.pop_if_empty();
        }
        if append_v1 {
            segments.push("v1");
        }
        segments.extend(suffix.split('/').filter(|segment| !segment.is_empty()));
        drop(segments);
        Ok(u)
    }
    pub(super) fn headers(&self, mut r: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        for h in &self.config.headers {
            if !h.name().eq_ignore_ascii_case("authorization") {
                r = r.header(h.name(), h.value());
            }
        }
        if let Some(a) = self.config.authorization() {
            r = r.header("authorization", a)
        }
        r
    }
    async fn send_json(&self, op: &'static str, url: Url, body: Option<Bytes>) -> VlmResult<Value> {
        let mut retries_used = 0;
        self.send_json_limited(
            op,
            url,
            body,
            self.config.max_response_bytes,
            None,
            None,
            &mut retries_used,
        )
        .await
        .map(|x| x.0)
    }
    pub(super) async fn send_json_limited(
        &self,
        op: &'static str,
        url: Url,
        body: Option<Bytes>,
        cap: usize,
        budget: Option<Arc<ByteBudget>>,
        deadline: Option<tokio::time::Instant>,
        retries_used: &mut usize,
    ) -> VlmResult<(Value, usize)> {
        loop {
            let r = if let Some(b) = &body {
                self.headers(
                    self.http
                        .post(url.clone())
                        .header(CONTENT_TYPE, "application/json")
                        .body(b.clone()),
                )
            } else {
                self.headers(self.http.get(url.clone()))
            }
            .send()
            .await;
            match r {
                Ok(r) => {
                    if r.status().is_redirection() {
                        return Err(VlmError::Redirect(op.into()));
                    }
                    if !r.status().is_success() {
                        let retry = retry_status(r.status());
                        let status = r.status().as_u16();
                        let wait = retry_after(&r);
                        let bytes = read_limited(r, self.config.max_diagnostic_bytes, "diagnostic")
                            .await
                            .unwrap_or_default();
                        if retry && *retries_used < self.config.max_retries {
                            retry_wait(*retries_used, self.config.retry_backoff_factor, wait).await;
                            *retries_used += 1;
                            continue;
                        }
                        return Err(VlmError::Http {
                            operation: op,
                            status,
                            body: sanitize_vlm_error_bytes(
                                &bytes,
                                self.config.max_diagnostic_bytes,
                            ),
                        });
                    }
                    let b = read_limited_budgeted(r, cap, "response", budget.as_deref()).await?;
                    let bytes = b.len();
                    return json_response(b, op, deadline, &self.task_work_lease)
                        .await
                        .map(|value| (value, bytes));
                }
                Err(e) => {
                    if retry_error(&e) && *retries_used < self.config.max_retries {
                        retry_wait(*retries_used, self.config.retry_backoff_factor, None).await;
                        *retries_used += 1
                    } else {
                        return Err(transport(op, &e));
                    }
                }
            }
        }
    }
}
