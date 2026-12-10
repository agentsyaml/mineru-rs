use crate::*;
use image::DynamicImage;
use std::sync::Arc;
use tokio::sync::Semaphore;

#[cfg(test)]
use super::SemanticSchedulerHook;
use super::backend::{OFFICIAL_PAGE_CONCURRENCY, VlmBackend};

impl MinerUVlmClient {
    pub async fn connect(http: VlmHttpConfig, config: MinerUVlmConfig) -> VlmResult<Self> {
        Self::connect_with_temperature_retry(http, config, false).await
    }

    pub async fn connect_with_temperature_retry(
        http: VlmHttpConfig,
        config: MinerUVlmConfig,
        temperature_retry: bool,
    ) -> VlmResult<Self> {
        Self::connect_for_task_with_temperature_retry(
            http,
            config,
            temperature_retry,
            TaskWorkLease::default(),
        )
        .await
    }

    #[cfg(test)]
    pub(crate) async fn connect_for_task(
        http: VlmHttpConfig,
        config: MinerUVlmConfig,
        task_work_lease: TaskWorkLease,
    ) -> VlmResult<Self> {
        Self::connect_for_task_with_temperature_retry(http, config, false, task_work_lease).await
    }

    pub(crate) async fn connect_for_task_with_temperature_retry(
        http: VlmHttpConfig,
        config: MinerUVlmConfig,
        temperature_retry: bool,
        task_work_lease: TaskWorkLease,
    ) -> VlmResult<Self> {
        // The tokio semaphore capacity is a legitimate representability bound. An impossible
        // public `max_concurrency` (zero, or above capacity) fails instead of being silently
        // min-clamped or dead-locking on a zero-permit semaphore.
        if http.max_concurrency == 0 || http.max_concurrency > Semaphore::MAX_PERMITS {
            return Err(VlmError::InvalidConfig(
                "max_concurrency must be greater than zero and at most the tokio semaphore capacity"
                    .into(),
            ));
        }
        let official_page_semaphore = Arc::new(Semaphore::new(OFFICIAL_PAGE_CONCURRENCY));
        let layout_semaphore = Arc::new(Semaphore::new(http.max_concurrency));
        let max_decoded_pixels = http.max_decoded_pixels;
        let concurrency_model = config.concurrency_model;
        // Both pipelines serialize CPU-bound encoding behind a global semaphore sized to the
        // machine's real parallelism: classic acquires one permit per encode, two-phase holds
        // one permit per in-flight encoder in its encode-all stage.
        let encode_cpu_parallelism = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        let encode_cpu_semaphore = Arc::new(Semaphore::new(encode_cpu_parallelism));
        let image_config = Arc::new(http.clone());
        Ok(Self {
            backend: VlmBackend::Http(
                VlmHttpClient::connect_for_task_with_temperature_retry(
                    http,
                    temperature_retry,
                    task_work_lease.clone(),
                )
                .await?,
            ),
            image_config,
            max_decoded_pixels,
            task_work_lease,
            preprocessor: MinerUVlmPreprocessor { config },
            layout_semaphore,
            official_page_semaphore,
            concurrency_model,
            encode_cpu_semaphore,
            encode_cpu_parallelism,
            #[cfg(test)]
            semantic_scheduler_hook: None,
        })
    }
    #[cfg(test)]
    pub(super) fn set_semantic_scheduler_hook(&mut self, hook: SemanticSchedulerHook) {
        self.semantic_scheduler_hook = Some(hook);
    }
    #[cfg(test)]
    pub(super) fn set_encode_cpu_parallelism(&mut self, parallelism: usize) {
        self.encode_cpu_parallelism = parallelism.max(1);
    }
    pub(crate) fn task_work_lease(&self) -> TaskWorkLease {
        self.task_work_lease.clone()
    }
    pub(crate) fn official_response_cap(&self) -> usize {
        self.image_config.max_response_bytes
    }
    pub(crate) fn official_page_concurrency(
        &self,
    ) -> crate::official_route::OfficialPageConcurrency {
        crate::official_route::OfficialPageConcurrency::from_semaphore(
            self.official_page_semaphore.clone(),
        )
    }
    pub(super) fn request(
        &self,
        image: VlmImageInput,
        prompt: String,
        sampling: Option<SamplingParams>,
        priority: VlmPriority,
    ) -> VlmRequest {
        VlmRequest {
            images: vec![image],
            prompt: Some(prompt),
            sampling,
            priority,
        }
    }
    pub(super) fn default_batch_semaphore(&self) -> VlmSemaphore {
        Some(self.layout_semaphore.clone())
    }
    pub(super) async fn image_blocking<T: Send + 'static>(
        &self,
        job: impl FnOnce() -> VlmResult<T> + Send + 'static,
    ) -> VlmResult<T> {
        tokio::task::spawn_blocking(self.task_work_lease().wrap(job))
            .await
            .map_err(|_| VlmError::Transport {
                operation: "image",
                message: "image worker failed".into(),
            })?
    }
    pub(super) async fn decode_local_image(
        &self,
        image: VlmImageInput,
    ) -> VlmResult<Option<DynamicImage>> {
        crate::vlm_image::decode_local_for_task(
            image,
            self.image_config.clone(),
            &self.task_work_lease,
        )
        .await
    }
    pub(super) async fn decode_admitted_image(
        &self,
        image: VlmImageInput,
    ) -> VlmResult<Option<DynamicImage>> {
        self.decode_local_image(image).await
    }
    pub(super) async fn admit_semantic_image(
        &self,
        image: VlmImageInput,
    ) -> VlmResult<VlmImageInput> {
        if matches!(image, VlmImageInput::RemoteUrl(_)) {
            return Err(VlmError::InvalidImageInput(
                "semantic operations require a local image".into(),
            ));
        }
        Ok(crate::vlm_image::admit_local_for_task(
            image,
            self.image_config.clone(),
            &self.task_work_lease,
        )
        .await?
        .map(|(data, media_type)| VlmImageInput::Bytes {
            data,
            media_type: Some(media_type),
        })
        .unwrap_or(VlmImageInput::None))
    }
}
