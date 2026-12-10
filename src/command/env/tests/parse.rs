use super::lookup_map;
use crate::ConcurrencyModel;
use crate::command::env::*;
use std::{ffi::OsString, time::Duration};

#[test]
fn parse_core_overrides_is_strict_about_boundaries() {
    let lookup = lookup_map(&[
        ("MINERU_PROCESSING_WINDOW_SIZE", "1_024"),
        ("MINERU_OFFICIAL_PAGE_CONCURRENCY", "9"),
        ("MINERU_OFFICIAL_CONCURRENCY_MODEL", "two-phase"),
        ("MINERU_PDF_RENDER_THREADS", "16"),
        ("MINERU_PDF_RENDER_TIMEOUT", "600"),
        ("MINERU_MAX_PDF_BYTES", "18446744073709551615"),
        ("MINERU_MAX_PAGES", "999999"),
        ("MINERU_MAX_PAGE_PIXELS", "42"),
        ("MINERU_MAX_RENDERED_IMAGE_BYTES", "64"),
        ("MINERU_MAX_IN_FLIGHT_IMAGE_BYTES", "128"),
        ("MINERU_MAX_RAW_OUTPUT_BYTES", "256"),
        ("MINERU_MAX_LAYOUT_BLOCKS_PER_PAGE", "512"),
        ("MINERU_MAX_SEMANTIC_REQUESTS_PER_PAGE", "1024"),
        ("MINERU_BATCH_SIZE", "32"),
        ("MINERU_MAX_ENCODED_REQUEST_BYTES", "2048"),
        ("MINERU_MAX_ENCODED_BATCH_BYTES", "4096"),
        ("MINERU_MAX_TOTAL_ASSET_BYTES", "8192"),
        ("MINERU_MAX_STAGED_TEXT_BYTES", "16384"),
        ("MINERU_TOTAL_DEADLINE_SECONDS", "86400"),
        ("MINERU_FORMULA_ENABLE", "false"),
        ("MINERU_TABLE_ENABLE", "True"),
        ("MINERU_IMAGE_ANALYSIS_ENABLE", "false"),
        ("MINERU_VL_DEBUG_ENABLE", "TRUE"),
        ("MINERU_VLM_HTTP_CONCURRENCY", "16"),
        ("MINERU_VLM_HTTP_TIMEOUT", "30"),
        ("MINERU_VLM_CONNECT_TIMEOUT", "5"),
        ("MINERU_VLM_HTTP_MAX_KEEPALIVE_CONNECTIONS", "8"),
        ("MINERU_VLM_HTTP_KEEPALIVE_EXPIRY", "15"),
        ("MINERU_VLM_HTTP_MAX_RETRIES", "0"),
        ("MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR", "0.25"),
        ("MINERU_VLM_TEMPERATURE_RETRY", "1"),
        ("MINERU_VLM_MAX_IMAGE_BYTES", "1048576"),
        ("MINERU_VLM_MAX_DECODED_PIXELS", "100000000"),
        ("MINERU_VLM_MAX_IMAGES_PER_REQUEST", "16"),
        ("MINERU_VLM_MAX_REDIRECTS", "0"),
        ("MINERU_VLM_HTTP_MAX_RESPONSE_BYTES", "10485760"),
    ]);
    let overrides = parse_core_overrides(&lookup).unwrap();
    assert_eq!(overrides.processing_window_size, Some(1024));
    assert_eq!(overrides.page_concurrency, Some(9));
    assert_eq!(
        overrides.concurrency_model,
        Some(ConcurrencyModel::TwoPhase)
    );
    assert_eq!(overrides.render_workers, Some(16));
    assert_eq!(overrides.render_timeout, Some(Duration::from_secs(600)));
    assert_eq!(overrides.max_pdf_bytes, Some(usize::MAX));
    assert_eq!(overrides.max_pages, Some(999_999));
    assert_eq!(overrides.max_page_pixels, Some(42));
    assert_eq!(overrides.max_rendered_image_bytes, Some(64));
    assert_eq!(overrides.max_in_flight_image_bytes, Some(128));
    assert_eq!(overrides.max_raw_output_bytes, Some(256));
    assert_eq!(overrides.max_layout_blocks_per_page, Some(512));
    assert_eq!(overrides.max_semantic_requests_per_page, Some(1024));
    assert_eq!(overrides.batch_size, Some(32));
    assert_eq!(overrides.max_encoded_request_bytes, Some(2048));
    assert_eq!(overrides.max_encoded_batch_bytes, Some(4096));
    assert_eq!(overrides.max_total_asset_bytes, Some(8192));
    assert_eq!(overrides.max_staged_text_bytes, Some(16384));
    assert_eq!(overrides.total_deadline, Some(Duration::from_secs(86400)));
    assert_eq!(overrides.formula, Some(false));
    assert_eq!(overrides.table, Some(true));
    assert_eq!(overrides.image_analysis, Some(false));
    assert_eq!(overrides.vlm_debug, Some(true));
    assert_eq!(overrides.http_max_concurrency, Some(16));
    assert_eq!(overrides.http_timeout, Some(Duration::from_secs(30)));
    assert_eq!(overrides.connect_timeout, Some(Duration::from_secs(5)));
    assert_eq!(overrides.http_max_keepalive_connections, Some(8));
    assert_eq!(
        overrides.http_keepalive_expiry,
        Some(Duration::from_secs(15))
    );
    assert_eq!(overrides.http_max_retries, Some(0));
    assert_eq!(overrides.http_retry_backoff_factor, Some(0.25));
    assert_eq!(overrides.temperature_retry, Some(true));
    assert_eq!(overrides.max_remote_image_bytes, Some(1_048_576));
    assert_eq!(overrides.max_decoded_pixels, Some(100_000_000));
    assert_eq!(overrides.max_images_per_request, Some(16));
    assert_eq!(overrides.max_redirects, Some(0));
    assert_eq!(overrides.http_max_response_bytes, Some(10_485_760));
}

#[test]
fn parse_core_overrides_rejects_malformed_and_non_finite_values() {
    for (name, value) in [
        ("MINERU_PROCESSING_WINDOW_SIZE", "0"),
        ("MINERU_OFFICIAL_PAGE_CONCURRENCY", "bad"),
        ("MINERU_OFFICIAL_CONCURRENCY_MODEL", "banana"),
        ("MINERU_OFFICIAL_CONCURRENCY_MODEL", "1"),
        ("MINERU_PDF_RENDER_THREADS", "-1"),
        ("MINERU_PDF_RENDER_TIMEOUT", "1e3"),
        ("MINERU_MAX_PDF_BYTES", "18446744073709551616"),
        ("MINERU_MAX_PAGES", "1__0"),
        ("MINERU_MAX_PAGE_PIXELS", "0"),
        ("MINERU_MAX_RENDERED_IMAGE_BYTES", ""),
        ("MINERU_MAX_IN_FLIGHT_IMAGE_BYTES", "  "),
        ("MINERU_MAX_RAW_OUTPUT_BYTES", "+5"),
        ("MINERU_MAX_LAYOUT_BLOCKS_PER_PAGE", "1.5"),
        ("MINERU_MAX_SEMANTIC_REQUESTS_PER_PAGE", "text"),
        ("MINERU_BATCH_SIZE", "0"),
        ("MINERU_MAX_ENCODED_REQUEST_BYTES", "0"),
        ("MINERU_MAX_ENCODED_BATCH_BYTES", "0"),
        ("MINERU_MAX_TOTAL_ASSET_BYTES", "0"),
        ("MINERU_MAX_STAGED_TEXT_BYTES", "0"),
        ("MINERU_TOTAL_DEADLINE_SECONDS", "0"),
        ("MINERU_FORMULA_ENABLE", "1"),
        ("MINERU_TABLE_ENABLE", "yes"),
        ("MINERU_IMAGE_ANALYSIS_ENABLE", ""),
        ("MINERU_VL_DEBUG_ENABLE", "on"),
        ("MINERU_VLM_HTTP_CONCURRENCY", "0"),
        ("MINERU_VLM_HTTP_TIMEOUT", "0"),
        ("MINERU_VLM_CONNECT_TIMEOUT", "0"),
        ("MINERU_VLM_HTTP_MAX_KEEPALIVE_CONNECTIONS", "0"),
        ("MINERU_VLM_HTTP_KEEPALIVE_EXPIRY", "0"),
        ("MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR", "NaN"),
        ("MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR", "inf"),
        ("MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR", "-0.5"),
        ("MINERU_VLM_TEMPERATURE_RETRY", "maybe"),
        ("MINERU_VLM_MAX_IMAGE_BYTES", "0"),
        ("MINERU_VLM_MAX_DECODED_PIXELS", "0"),
        ("MINERU_VLM_MAX_IMAGES_PER_REQUEST", "0"),
        ("MINERU_VLM_HTTP_MAX_RESPONSE_BYTES", "0"),
    ] {
        let entry = [(name, value)];
        let lookup = lookup_map(&entry);
        assert!(
            parse_core_overrides(&lookup).is_err(),
            "{name}={value} must be rejected"
        );
    }
}

#[cfg(unix)]
#[test]
fn parse_core_overrides_rejects_non_utf8() {
    use std::os::unix::ffi::OsStringExt;
    for name in [
        "MINERU_MAX_PAGES",
        "MINERU_FORMULA_ENABLE",
        "MINERU_VL_DEBUG_ENABLE",
        "MINERU_OFFICIAL_CONCURRENCY_MODEL",
    ] {
        let lookup = |candidate: &str| (candidate == name).then(|| OsString::from_vec(vec![0xff]));
        assert!(parse_core_overrides(&lookup).is_err(), "{name}");
    }
}
