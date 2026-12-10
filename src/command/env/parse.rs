use super::CoreOverrides;
use super::lex::{
    finite_nonnegative_f32, nonnegative_usize, parse_model, positive_seconds, positive_u64,
    positive_usize, strict_bool, temperature_retry_bool,
};
use std::ffi::OsString;

/// Strictly parses the frozen core environment into typed overrides.
pub fn parse_core_overrides(
    lookup: &impl Fn(&str) -> Option<OsString>,
) -> Result<CoreOverrides, String> {
    Ok(CoreOverrides {
        processing_window_size: positive_usize(
            lookup("MINERU_PROCESSING_WINDOW_SIZE"),
            "MINERU_PROCESSING_WINDOW_SIZE",
        )?,
        page_concurrency: positive_usize(
            lookup("MINERU_OFFICIAL_PAGE_CONCURRENCY"),
            "MINERU_OFFICIAL_PAGE_CONCURRENCY",
        )?,
        concurrency_model: parse_model(
            lookup("MINERU_OFFICIAL_CONCURRENCY_MODEL"),
            "MINERU_OFFICIAL_CONCURRENCY_MODEL",
        )?,
        render_workers: positive_usize(
            lookup("MINERU_PDF_RENDER_THREADS"),
            "MINERU_PDF_RENDER_THREADS",
        )?,
        render_timeout: positive_seconds(
            lookup("MINERU_PDF_RENDER_TIMEOUT"),
            "MINERU_PDF_RENDER_TIMEOUT",
        )?,
        max_pdf_bytes: positive_usize(lookup("MINERU_MAX_PDF_BYTES"), "MINERU_MAX_PDF_BYTES")?,
        max_pages: positive_usize(lookup("MINERU_MAX_PAGES"), "MINERU_MAX_PAGES")?,
        max_page_pixels: positive_u64(lookup("MINERU_MAX_PAGE_PIXELS"), "MINERU_MAX_PAGE_PIXELS")?,
        max_rendered_image_bytes: positive_usize(
            lookup("MINERU_MAX_RENDERED_IMAGE_BYTES"),
            "MINERU_MAX_RENDERED_IMAGE_BYTES",
        )?,
        max_in_flight_image_bytes: positive_usize(
            lookup("MINERU_MAX_IN_FLIGHT_IMAGE_BYTES"),
            "MINERU_MAX_IN_FLIGHT_IMAGE_BYTES",
        )?,
        max_raw_output_bytes: positive_usize(
            lookup("MINERU_MAX_RAW_OUTPUT_BYTES"),
            "MINERU_MAX_RAW_OUTPUT_BYTES",
        )?,
        max_layout_blocks_per_page: positive_usize(
            lookup("MINERU_MAX_LAYOUT_BLOCKS_PER_PAGE"),
            "MINERU_MAX_LAYOUT_BLOCKS_PER_PAGE",
        )?,
        max_semantic_requests_per_page: positive_usize(
            lookup("MINERU_MAX_SEMANTIC_REQUESTS_PER_PAGE"),
            "MINERU_MAX_SEMANTIC_REQUESTS_PER_PAGE",
        )?,
        batch_size: positive_usize(lookup("MINERU_BATCH_SIZE"), "MINERU_BATCH_SIZE")?,
        max_encoded_request_bytes: positive_usize(
            lookup("MINERU_MAX_ENCODED_REQUEST_BYTES"),
            "MINERU_MAX_ENCODED_REQUEST_BYTES",
        )?,
        max_encoded_batch_bytes: positive_usize(
            lookup("MINERU_MAX_ENCODED_BATCH_BYTES"),
            "MINERU_MAX_ENCODED_BATCH_BYTES",
        )?,
        max_total_asset_bytes: positive_usize(
            lookup("MINERU_MAX_TOTAL_ASSET_BYTES"),
            "MINERU_MAX_TOTAL_ASSET_BYTES",
        )?,
        max_staged_text_bytes: positive_usize(
            lookup("MINERU_MAX_STAGED_TEXT_BYTES"),
            "MINERU_MAX_STAGED_TEXT_BYTES",
        )?,
        total_deadline: positive_seconds(
            lookup("MINERU_TOTAL_DEADLINE_SECONDS"),
            "MINERU_TOTAL_DEADLINE_SECONDS",
        )?,
        formula: strict_bool(lookup("MINERU_FORMULA_ENABLE"), "MINERU_FORMULA_ENABLE")?,
        table: strict_bool(lookup("MINERU_TABLE_ENABLE"), "MINERU_TABLE_ENABLE")?,
        image_analysis: strict_bool(
            lookup("MINERU_IMAGE_ANALYSIS_ENABLE"),
            "MINERU_IMAGE_ANALYSIS_ENABLE",
        )?,
        vlm_debug: strict_bool(lookup("MINERU_VL_DEBUG_ENABLE"), "MINERU_VL_DEBUG_ENABLE")?,
        http_max_concurrency: positive_usize(
            lookup("MINERU_VLM_HTTP_CONCURRENCY"),
            "MINERU_VLM_HTTP_CONCURRENCY",
        )?,
        http_timeout: positive_seconds(
            lookup("MINERU_VLM_HTTP_TIMEOUT"),
            "MINERU_VLM_HTTP_TIMEOUT",
        )?,
        connect_timeout: positive_seconds(
            lookup("MINERU_VLM_CONNECT_TIMEOUT"),
            "MINERU_VLM_CONNECT_TIMEOUT",
        )?,
        http_max_keepalive_connections: positive_usize(
            lookup("MINERU_VLM_HTTP_MAX_KEEPALIVE_CONNECTIONS"),
            "MINERU_VLM_HTTP_MAX_KEEPALIVE_CONNECTIONS",
        )?,
        http_keepalive_expiry: positive_seconds(
            lookup("MINERU_VLM_HTTP_KEEPALIVE_EXPIRY"),
            "MINERU_VLM_HTTP_KEEPALIVE_EXPIRY",
        )?,
        http_max_retries: nonnegative_usize(
            lookup("MINERU_VLM_HTTP_MAX_RETRIES"),
            "MINERU_VLM_HTTP_MAX_RETRIES",
        )?,
        http_retry_backoff_factor: finite_nonnegative_f32(
            lookup("MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR"),
            "MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR",
        )?,
        temperature_retry: temperature_retry_bool(
            lookup("MINERU_VLM_TEMPERATURE_RETRY"),
            "MINERU_VLM_TEMPERATURE_RETRY",
        )?,
        max_remote_image_bytes: positive_usize(
            lookup("MINERU_VLM_MAX_IMAGE_BYTES"),
            "MINERU_VLM_MAX_IMAGE_BYTES",
        )?,
        max_decoded_pixels: positive_u64(
            lookup("MINERU_VLM_MAX_DECODED_PIXELS"),
            "MINERU_VLM_MAX_DECODED_PIXELS",
        )?,
        max_images_per_request: positive_usize(
            lookup("MINERU_VLM_MAX_IMAGES_PER_REQUEST"),
            "MINERU_VLM_MAX_IMAGES_PER_REQUEST",
        )?,
        max_redirects: nonnegative_usize(
            lookup("MINERU_VLM_MAX_REDIRECTS"),
            "MINERU_VLM_MAX_REDIRECTS",
        )?,
        http_max_response_bytes: positive_usize(
            lookup("MINERU_VLM_HTTP_MAX_RESPONSE_BYTES"),
            "MINERU_VLM_HTTP_MAX_RESPONSE_BYTES",
        )?,
    })
}
