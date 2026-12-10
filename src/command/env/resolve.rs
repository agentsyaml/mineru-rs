use super::lex::temperature_retry_bool;
use super::parse::parse_core_overrides;
use super::{CoreOverrides, ResolvedCore};
use crate::{ConcurrencyModel, OfficialPdfOptions, VlmHttpConfig};
use std::ffi::OsString;

/// Canonical default for the official page-admission semaphore. The page semaphore bounds only
/// how many page pipelines run at once; HTTP admission is the request-level `layout_semaphore`'s
/// job, so this no longer needs to stay near the HTTP concurrency.
const DEFAULT_PAGE_CONCURRENCY: usize = 64;

/// Resolves core policy with precedence compiled default -> frozen environment -> explicit CLI.
///
/// Environment values are parsed strictly (errors on malformed, non-finite, zero-where-invalid,
/// overflow, and platform-unrepresentable values). CLI overrides are applied last.
pub fn resolve_core(
    lookup: impl Fn(&str) -> Option<OsString>,
    cli: &CoreOverrides,
) -> Result<ResolvedCore, String> {
    let environment = parse_core_overrides(&lookup)?;
    let mut route = OfficialPdfOptions::default();
    let mut page_concurrency = DEFAULT_PAGE_CONCURRENCY;
    let mut concurrency_model = ConcurrencyModel::default();
    let mut http =
        VlmHttpConfig::from_env(|name| lookup(name).and_then(|value| value.into_string().ok()));
    apply_core(
        &environment,
        &mut route,
        &mut page_concurrency,
        &mut concurrency_model,
        &mut http,
    )?;
    apply_core(
        cli,
        &mut route,
        &mut page_concurrency,
        &mut concurrency_model,
        &mut http,
    )?;
    Ok(ResolvedCore {
        route,
        page_concurrency,
        concurrency_model,
        http,
    })
}

fn apply_core(
    overrides: &CoreOverrides,
    route: &mut OfficialPdfOptions,
    page_concurrency: &mut usize,
    concurrency_model: &mut ConcurrencyModel,
    http: &mut VlmHttpConfig,
) -> Result<(), String> {
    if let Some(value) = overrides.processing_window_size {
        route.processing_window_size = value;
    }
    if let Some(value) = overrides.page_concurrency {
        if value > tokio::sync::Semaphore::MAX_PERMITS {
            return Err("page concurrency exceeds the tokio semaphore capacity".into());
        }
        *page_concurrency = value;
    }
    if let Some(value) = overrides.concurrency_model {
        *concurrency_model = value;
    }
    if let Some(value) = overrides.render_workers {
        route.render_workers = value;
    }
    if let Some(value) = overrides.render_timeout {
        route.render_timeout = value;
    }
    if let Some(value) = overrides.max_pdf_bytes {
        route.max_pdf_bytes = value;
    }
    if let Some(value) = overrides.max_pages {
        route.max_pages = value;
    }
    if let Some(value) = overrides.max_page_pixels {
        route.max_page_pixels = value;
    }
    if let Some(value) = overrides.max_rendered_image_bytes {
        route.max_rendered_image_bytes = value;
    }
    if let Some(value) = overrides.max_in_flight_image_bytes {
        route.max_in_flight_image_bytes = value;
    }
    if let Some(value) = overrides.max_raw_output_bytes {
        route.max_raw_output_bytes = value;
    }
    if let Some(value) = overrides.max_layout_blocks_per_page {
        route.max_layout_blocks_per_page = value;
    }
    if let Some(value) = overrides.max_semantic_requests_per_page {
        route.max_semantic_requests_per_page = value;
    }
    if let Some(value) = overrides.batch_size {
        if value == 0 {
            return Err("batch size must be greater than zero".into());
        }
        route.max_requests_per_batch = value;
    }
    if let Some(value) = overrides.max_encoded_request_bytes {
        route.max_encoded_request_bytes = value;
    }
    if let Some(value) = overrides.max_encoded_batch_bytes {
        route.max_encoded_batch_bytes = value;
    }
    if let Some(value) = overrides.max_total_asset_bytes {
        route.max_total_asset_bytes = value;
    }
    if let Some(value) = overrides.max_staged_text_bytes {
        route.max_staged_text_bytes = value;
    }
    if let Some(value) = overrides.total_deadline {
        route.total_deadline = value;
    }
    if let Some(value) = overrides.formula {
        route.formula_enable = value;
    }
    if let Some(value) = overrides.table {
        route.table_enable = value;
    }
    if let Some(value) = overrides.image_analysis {
        route.image_analysis = value;
    }
    if let Some(value) = overrides.vlm_debug {
        http.debug = value;
    }
    if let Some(value) = overrides.http_max_concurrency {
        http.max_concurrency = value;
    }
    if let Some(value) = overrides.http_timeout {
        http.http_timeout = value;
    }
    if let Some(value) = overrides.connect_timeout {
        http.connect_timeout = value;
    }
    if let Some(value) = overrides.http_max_keepalive_connections {
        http.max_keepalive_connections = value;
    }
    if let Some(value) = overrides.http_keepalive_expiry {
        http.keepalive_expiry = value;
    }
    if let Some(value) = overrides.http_max_retries {
        http.max_retries = value;
    }
    if let Some(value) = overrides.http_retry_backoff_factor {
        http.retry_backoff_factor = value;
    }
    if let Some(value) = overrides.max_remote_image_bytes {
        http.max_image_bytes = value;
    }
    if let Some(value) = overrides.max_decoded_pixels {
        http.max_decoded_pixels = value;
    }
    if let Some(value) = overrides.max_images_per_request {
        http.max_images_per_request = value;
    }
    if let Some(value) = overrides.max_redirects {
        http.max_redirects = value;
    }
    if let Some(value) = overrides.http_max_response_bytes {
        http.max_response_bytes = value;
    }
    route
        .validate()
        .map_err(|_| "invalid official PDF options after configuration".to_owned())?;
    validate_http(http)?;
    Ok(())
}

pub fn resolve_temperature_retry(
    lookup: &impl Fn(&str) -> Option<OsString>,
    cli: &CoreOverrides,
) -> Result<bool, String> {
    let environment = temperature_retry_bool(
        lookup("MINERU_VLM_TEMPERATURE_RETRY"),
        "MINERU_VLM_TEMPERATURE_RETRY",
    )?;
    Ok(cli.temperature_retry.or(environment).unwrap_or(false))
}

fn validate_http(http: &VlmHttpConfig) -> Result<(), String> {
    if http.max_concurrency == 0 || http.max_concurrency > tokio::sync::Semaphore::MAX_PERMITS {
        return Err(
            "http max concurrency must be greater than zero and at most the tokio semaphore capacity"
                .into(),
        );
    }
    if http.http_timeout.is_zero() {
        return Err("http timeout must be greater than zero".into());
    }
    if http.connect_timeout.is_zero() {
        return Err("connect timeout must be greater than zero".into());
    }
    if http.max_keepalive_connections == 0 {
        return Err("http max keepalive connections must be greater than zero".into());
    }
    if http.keepalive_expiry.is_zero() {
        return Err("http keepalive expiry must be greater than zero".into());
    }
    if http.max_image_bytes == 0 {
        return Err("max remote image bytes must be greater than zero".into());
    }
    if http.max_decoded_pixels == 0 {
        return Err("max decoded pixels must be greater than zero".into());
    }
    if http.max_images_per_request == 0 {
        return Err("max images per request must be greater than zero".into());
    }
    if http.max_response_bytes == 0 {
        return Err("http max response bytes must be greater than zero".into());
    }
    Ok(())
}
