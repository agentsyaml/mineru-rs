use super::*;

#[doc(hidden)]
#[derive(Clone)]
pub struct ServiceConfig {
    pub concurrency: usize,
    pub output_root: PathBuf,
    pub route: OfficialPdfOptions,
    pub formula: Option<bool>,
    pub table: Option<bool>,
    pub(crate) image_analysis: Option<bool>,
    pub(crate) official_page_concurrency: usize,
    pub(crate) concurrency_model: ConcurrencyModel,
    pub(crate) public_bind_exposed: bool,
    pub(crate) allow_public_http_client: bool,
    pub(crate) retention: Duration,
    pub(crate) cleanup_interval: Duration,
    pub(crate) record_cap: usize,
    pub(crate) limits: RequestLimits,
    pub(crate) office_limits: Option<crate::command::service::OfficeLimits>,
    pub(crate) ooxml: crate::command::service::OoxmlLimits,
    pub(crate) vlm_text_before_image: bool,
    pub(crate) vlm_allow_truncated_content: bool,
    pub(crate) vlm_allow_remote_images: bool,
    pub(crate) vlm_allow_private_remote_images: bool,
    pub(crate) document_limits: Option<crate::DocumentLimitPolicy>,
    /// Frozen VLM transport base config resolved once at startup; workers must not re-read the
    /// ambient environment per task.
    pub(crate) http_config: VlmHttpConfig,
    pub(crate) temperature_retry: bool,
    #[doc(hidden)]
    pub(crate) progress_callback: Option<ProgressCallback>,
    #[cfg(test)]
    pub(crate) test_http: Option<VlmHttpConfig>,
    #[cfg(test)]
    pub(crate) test_office: Option<OfficeWorkers>,
    #[cfg(test)]
    pub(crate) shutdown_probe: Option<tokio::sync::mpsc::UnboundedSender<&'static str>>,
}
impl ServiceConfig {
    pub fn new(
        concurrency: usize,
        output_root: PathBuf,
        route: OfficialPdfOptions,
        formula: Option<bool>,
        table: Option<bool>,
    ) -> Result<Self, String> {
        if concurrency == 0 || concurrency > Semaphore::MAX_PERMITS {
            Err("MINERU_API_MAX_CONCURRENT_REQUESTS must be positive".into())
        } else {
            let server = crate::command::service::ServerLimits::default_resolved();
            Ok(Self {
                concurrency,
                output_root,
                route,
                formula,
                table,
                image_analysis: None,
                official_page_concurrency: 64,
                concurrency_model: ConcurrencyModel::Classic,
                public_bind_exposed: false,
                allow_public_http_client: false,
                retention: Duration::from_secs(24 * 60 * 60),
                cleanup_interval: Duration::from_secs(300),
                record_cap: server.record_cap,
                limits: RequestLimits {
                    body: server.body_bytes,
                    file: server.file_bytes,
                    text: server.text_bytes,
                    text_total: server.text_total_bytes,
                    fields: server.form_fields,
                },
                office_limits: None,
                ooxml: crate::command::service::OoxmlLimits::default_resolved(),
                vlm_text_before_image: false,
                vlm_allow_truncated_content: false,
                vlm_allow_remote_images: false,
                vlm_allow_private_remote_images: false,
                document_limits: None,
                progress_callback: None,
                http_config: VlmHttpConfig::default(),
                temperature_retry: false,
                #[cfg(test)]
                test_http: None,
                #[cfg(test)]
                test_office: None,
                #[cfg(test)]
                shutdown_probe: None,
            })
        }
    }
    #[doc(hidden)]
    pub fn official_page_concurrency(mut self, concurrency: usize) -> Result<Self, String> {
        if concurrency == 0 || concurrency > Semaphore::MAX_PERMITS {
            return Err(
                "MINERU_OFFICIAL_PAGE_CONCURRENCY must be positive and at most the tokio semaphore capacity"
                    .into(),
            );
        }
        self.official_page_concurrency = concurrency;
        Ok(self)
    }
    #[doc(hidden)]
    pub fn concurrency_model(mut self, model: ConcurrencyModel) -> Self {
        self.concurrency_model = model;
        self
    }
    #[doc(hidden)]
    pub fn public_policy(mut self, exposed: bool, allow_http_client: bool) -> Self {
        self.public_bind_exposed = exposed;
        self.allow_public_http_client = allow_http_client;
        self
    }
    #[doc(hidden)]
    pub fn document_limits(mut self, limits: crate::DocumentLimitPolicy) -> Self {
        self.document_limits = Some(limits);
        self
    }
    /// Replaces the default base `VlmHttpConfig` with the operator-frozen snapshot resolved at
    /// startup. The task worker clones this single config instead of re-reading the environment.
    #[doc(hidden)]
    pub fn http_config(mut self, config: VlmHttpConfig) -> Self {
        self.http_config = config;
        self
    }
    #[doc(hidden)]
    pub fn temperature_retry(mut self, enabled: bool) -> Self {
        self.temperature_retry = enabled;
        self
    }
    /// Operator pin for image analysis, mirroring the `formula`/`table` pins: when `Some`, the
    /// value overrides the per-request form field.
    #[doc(hidden)]
    pub fn image_analysis(mut self, value: Option<bool>) -> Self {
        self.image_analysis = value;
        self
    }
    /// Applies the frozen Phase-1B service snapshot resolved by the owning CLI at startup.
    #[doc(hidden)]
    pub fn service_policy(mut self, service: crate::command::service::ResolvedService) -> Self {
        self.record_cap = service.server.record_cap;
        self.limits = RequestLimits {
            body: service.server.body_bytes,
            file: service.server.file_bytes,
            text: service.server.text_bytes,
            text_total: service.server.text_total_bytes,
            fields: service.server.form_fields,
        };
        self.office_limits = Some(service.office);
        self.ooxml = service.ooxml;
        self.vlm_text_before_image = service.vlm_text_before_image;
        self.vlm_allow_truncated_content = service.vlm_allow_truncated_content;
        self.vlm_allow_remote_images = service.vlm_allow_remote_images;
        self.vlm_allow_private_remote_images = service.vlm_allow_private_remote_images;
        self
    }
    #[doc(hidden)]
    pub fn progress_callback(mut self, callback: ProgressCallback) -> Self {
        self.progress_callback = Some(callback);
        self
    }
    #[doc(hidden)]
    pub fn task_lifecycle(
        mut self,
        retention: Duration,
        cleanup_interval: Duration,
    ) -> Result<Self, String> {
        if cleanup_interval.is_zero() {
            return Err("MINERU_API_TASK_CLEANUP_INTERVAL_SECONDS must be positive".into());
        }
        self.retention = retention;
        self.cleanup_interval = cleanup_interval;
        Ok(self)
    }
    #[cfg(test)]
    pub(crate) fn test_limits(
        mut self,
        limits: RequestLimits,
        record_cap: usize,
        retention: Duration,
        cleanup_interval: Duration,
    ) -> Self {
        self.limits = limits;
        self.record_cap = record_cap;
        self.retention = retention;
        self.cleanup_interval = cleanup_interval;
        self
    }
    #[cfg(test)]
    pub(crate) fn test_http(mut self, config: VlmHttpConfig) -> Self {
        self.test_http = Some(config);
        self
    }
    #[cfg(test)]
    pub(crate) fn test_office(mut self, workers: OfficeWorkers) -> Self {
        self.test_office = Some(workers);
        self
    }
    #[cfg(test)]
    pub(crate) fn test_shutdown_probe(
        mut self,
        probe: tokio::sync::mpsc::UnboundedSender<&'static str>,
    ) -> Self {
        self.shutdown_probe = Some(probe);
        self
    }
}
