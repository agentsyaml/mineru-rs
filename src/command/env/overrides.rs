use crate::{ConcurrencyModel, OfficialPdfOptions, VlmHttpConfig};
use std::time::Duration;

/// Typed, crate-private CLI/environment override set for core operational policy.
///
/// Every field is `None` when the source did not configure the knob. Fields are applied with
/// strict validation: malformed, non-finite, zero-where-invalid, overflow, or platform
/// unrepresentable values fail resolution before any network or output work.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CoreOverrides {
    pub processing_window_size: Option<usize>,
    pub page_concurrency: Option<usize>,
    pub concurrency_model: Option<ConcurrencyModel>,
    pub render_workers: Option<usize>,
    pub render_timeout: Option<Duration>,
    pub max_pdf_bytes: Option<usize>,
    pub max_pages: Option<usize>,
    pub max_page_pixels: Option<u64>,
    pub max_rendered_image_bytes: Option<usize>,
    pub max_in_flight_image_bytes: Option<usize>,
    pub max_raw_output_bytes: Option<usize>,
    pub max_layout_blocks_per_page: Option<usize>,
    pub max_semantic_requests_per_page: Option<usize>,
    pub batch_size: Option<usize>,
    pub max_encoded_request_bytes: Option<usize>,
    pub max_encoded_batch_bytes: Option<usize>,
    pub max_total_asset_bytes: Option<usize>,
    pub max_staged_text_bytes: Option<usize>,
    pub total_deadline: Option<Duration>,
    pub formula: Option<bool>,
    pub table: Option<bool>,
    pub image_analysis: Option<bool>,
    pub vlm_debug: Option<bool>,
    pub http_max_concurrency: Option<usize>,
    pub http_timeout: Option<Duration>,
    pub connect_timeout: Option<Duration>,
    pub http_max_keepalive_connections: Option<usize>,
    pub http_keepalive_expiry: Option<Duration>,
    pub http_max_retries: Option<usize>,
    pub http_retry_backoff_factor: Option<f32>,
    pub temperature_retry: Option<bool>,
    pub max_remote_image_bytes: Option<usize>,
    pub max_decoded_pixels: Option<u64>,
    pub max_images_per_request: Option<usize>,
    pub max_redirects: Option<usize>,
    pub http_max_response_bytes: Option<usize>,
}

/// Resolved core policy: route options, official page concurrency, and HTTP transport config.
#[derive(Clone, Debug)]
pub struct ResolvedCore {
    pub route: OfficialPdfOptions,
    pub page_concurrency: usize,
    pub concurrency_model: ConcurrencyModel,
    pub http: VlmHttpConfig,
}
