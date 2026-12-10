use bytes::Bytes;
use reqwest::{Client, StatusCode, redirect::Policy};
use serde_json::Value;
use url::Url;

use crate::{VlmError, VlmHttpClient, VlmImageInput, VlmRequest, VlmResult};

use super::{
    budget::read_limited, errors::transport, network::remote_addrs, request::build_body,
    worker::json_worker,
};

impl VlmHttpClient {
    pub(super) async fn body(&self, r: VlmRequest, streaming: bool) -> VlmResult<Value> {
        let VlmRequest {
            images: inputs,
            prompt,
            sampling,
            priority,
        } = r;
        if inputs.len() > self.config.max_images_per_request {
            return Err(VlmError::LimitExceeded {
                resource: "images",
                limit: self.config.max_images_per_request as u64,
                actual: inputs.len() as u64,
            });
        }
        let mut images = Vec::new();
        for input in inputs {
            if let Some(image) = self.image(input).await? {
                images.push(image);
            }
        }
        let config = self.config.clone();
        let model = self.model.clone();
        json_worker(None, "chat", &self.task_work_lease, move || {
            Ok(build_body(
                &config, &model, prompt, sampling, priority, streaming, images,
            ))
        })
        .await
    }
    async fn image(&self, input: VlmImageInput) -> VlmResult<Option<(Bytes, String)>> {
        match input {
            VlmImageInput::RemoteUrl(url) => {
                let bytes = self.remote(url).await?;
                crate::vlm_image::admit_bytes_for_task(
                    bytes,
                    None,
                    self.config.clone(),
                    &self.task_work_lease,
                )
                .await
                .map(Some)
            }
            input => {
                crate::vlm_image::admit_local_for_task(
                    input,
                    self.config.clone(),
                    &self.task_work_lease,
                )
                .await
            }
        }
    }

    async fn remote(&self, mut url: Url) -> VlmResult<Vec<u8>> {
        if !self.config.allow_remote_images {
            return Err(VlmError::InvalidImageInput(
                "remote images are disabled".into(),
            ));
        }
        for redirects in 0..=self.config.max_redirects {
            let addrs = remote_addrs(
                &url,
                self.config.allow_private_remote_images,
                self.config.connect_timeout,
            )
            .await?;
            let host = url
                .host_str()
                .ok_or_else(|| VlmError::InvalidImageInput("remote URL missing host".into()))?;
            let client = Client::builder()
                .no_proxy()
                .redirect(Policy::none())
                .resolve_to_addrs(host, &addrs)
                .timeout(self.config.http_timeout)
                .build()
                .map_err(|e| transport("image", &e))?;
            let r = client
                .get(url.clone())
                .send()
                .await
                .map_err(|e| transport("image", &e))?;
            if r.status().is_redirection() {
                if !matches!(
                    r.status(),
                    StatusCode::MOVED_PERMANENTLY
                        | StatusCode::FOUND
                        | StatusCode::SEE_OTHER
                        | StatusCode::TEMPORARY_REDIRECT
                        | StatusCode::PERMANENT_REDIRECT
                ) || redirects == self.config.max_redirects
                {
                    return Err(VlmError::Redirect("image".into()));
                }
                let next = r
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|x| x.to_str().ok())
                    .ok_or_else(|| VlmError::Redirect("image".into()))?;
                url = url
                    .join(next)
                    .map_err(|_| VlmError::Redirect("image".into()))?;
                continue;
            }
            if !r.status().is_success() {
                return Err(VlmError::Http {
                    operation: "image",
                    status: r.status().as_u16(),
                    body: String::new(),
                });
            }
            return read_limited(r, self.config.max_image_bytes, "image bytes").await;
        }
        Err(VlmError::Redirect("image redirects exceeded".into()))
    }
}
