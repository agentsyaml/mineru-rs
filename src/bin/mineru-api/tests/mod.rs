mod flags;

use super::*;
use crate::startup::startup_config;
use std::ffi::OsString;
use std::time::Duration;

fn args(values: &[&str]) -> Args {
    Args::try_parse_from(std::iter::once("mineru-api").chain(values.iter().copied())).unwrap()
}

/// Runs startup_config in a scrubbed child-free test by mutating the process environment
/// under a mutex; every test in this module uses the lock.
fn configured(values: &[(&str, &str)], cli: &Args) -> Result<StartupEnv, String> {
    use std::sync::{LazyLock, Mutex};
    static LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
    let _guard = LOCK.lock().unwrap();
    let mut saved = Vec::new();
    for (name, value) in values {
        let key = OsString::from(*name);
        saved.push((key.clone(), std::env::var_os(name)));
        // SAFETY: serialized by the mutex in this single-threaded test process.
        unsafe { std::env::set_var(key, value) };
    }
    let result = startup_config(cli);
    for (key, value) in saved {
        // SAFETY: restoring under the same mutex.
        match value {
            Some(value) => unsafe { std::env::set_var(key, value) },
            None => unsafe { std::env::remove_var(key) },
        }
    }
    result
}

#[test]
fn cli_service_values_override_env_and_omissions_preserve_it() {
    let cli = args(&[
        "--output-root",
        "cli-output",
        "--concurrency",
        "7",
        "--shutdown-on-stdin-eof",
        "--record-cap",
        "40",
    ]);
    let env = configured(
        &[
            ("MINERU_API_OUTPUT_ROOT", "env-output"),
            (
                "MINERU_API_MAX_CONCURRENT_REQUESTS",
                "invalid-but-overridden",
            ),
        ],
        &cli,
    )
    .unwrap();
    assert_eq!(env.output_root, PathBuf::from("cli-output"));
    assert_eq!(env.concurrency, 7);
    assert!(env.shutdown_on_stdin_eof);
    assert_eq!(env.service.server.record_cap, 40);

    let cli = args(&[]);
    let env = configured(
        &[
            ("MINERU_API_OUTPUT_ROOT", "env-output"),
            ("MINERU_API_MAX_CONCURRENT_REQUESTS", "5"),
            ("MINERU_API_SHUTDOWN_ON_STDIN_EOF", "true"),
        ],
        &cli,
    )
    .unwrap();
    assert_eq!(env.output_root, PathBuf::from("env-output"));
    assert_eq!(env.concurrency, 5);
    assert!(env.shutdown_on_stdin_eof);
}

#[test]
fn concurrency_zero_rejected_at_startup_config() {
    let cli = args(&["--concurrency", "0"]);
    assert!(configured(&[], &cli).is_err());
    let cli = args(&["--concurrency", "7"]);
    assert_eq!(configured(&[], &cli).unwrap().concurrency, 7);
}

#[test]
fn document_limit_controls_are_accepted_and_override_environment() {
    let cli = args(&[
        "--max-input-bytes",
        "11",
        "--max-encoded-document-bytes",
        "12",
        "--max-output-bytes",
        "13",
    ]);
    let env = configured(
        &[
            ("MINERU_MAX_INPUT_BYTES", "bad"),
            ("MINERU_MAX_ENCODED_DOCUMENT_BYTES", "bad"),
            ("MINERU_MAX_OUTPUT_BYTES", "bad"),
        ],
        &cli,
    )
    .unwrap();
    assert_eq!(
        (
            env.document_limits.max_input_bytes,
            env.document_limits.max_encoded_document_bytes,
            env.document_limits.max_output_bytes
        ),
        (11, 12, 13)
    );
}

#[test]
fn defaults_and_parsers() {
    let env = configured(&[], &args(&[])).unwrap();
    assert_eq!(env.output_root, PathBuf::from("./output"));
    assert_eq!(env.concurrency, 3);
    assert_eq!(env.official_page_concurrency, 64);
    assert_eq!(env.concurrency_model, mineru::ConcurrencyModel::Classic);
    assert_eq!(env.service.task_retention, Duration::from_secs(86400));
    assert_eq!(env.service.task_cleanup_interval, Duration::from_secs(300));
    assert_eq!(env.service.server.record_cap, 32);
    assert!(
        !env.public_bind_exposed && !env.allow_public_http_client && !env.shutdown_on_stdin_eof
    );
    let env = configured(
        &[
            ("MINERU_API_OUTPUT_ROOT", ""),
            ("MINERU_API_MAX_CONCURRENT_REQUESTS", "1_024"),
            ("MINERU_API_PUBLIC_BIND_EXPOSED", "YES"),
            ("MINERU_API_ALLOW_PUBLIC_HTTP_CLIENT", "on"),
            ("MINERU_API_SHUTDOWN_ON_STDIN_EOF", "1"),
            ("MINERU_OFFICIAL_PAGE_CONCURRENCY", "9"),
            ("MINERU_OFFICIAL_CONCURRENCY_MODEL", "classic"),
            ("MINERU_PROCESSING_WINDOW_SIZE", "7"),
            ("MINERU_PDF_RENDER_THREADS", "8"),
            ("MINERU_PDF_RENDER_TIMEOUT", "9"),
            ("MINERU_FORMULA_ENABLE", "TRUE"),
            ("MINERU_TABLE_ENABLE", "false"),
            ("MINERU_API_RECORD_CAP", "40"),
        ],
        &args(&[]),
    )
    .unwrap();
    assert_eq!(env.output_root, PathBuf::new());
    assert_eq!(env.concurrency, 1024);
    // Explicit page concurrency above the removed 1..=8 ceiling is accepted.
    assert_eq!(env.official_page_concurrency, 9);
    assert_eq!(env.concurrency_model, mineru::ConcurrencyModel::Classic);
    assert_eq!(env.service.server.record_cap, 40);
    assert!(env.public_bind_exposed && env.allow_public_http_client && env.shutdown_on_stdin_eof);
    assert_eq!(env.route.processing_window_size, 7);
    assert_eq!(env.route.render_workers, 8);
    assert_eq!(env.route.render_timeout, Duration::from_secs(9));
    assert_eq!(env.route.formula_enable, true);
    assert_eq!(env.route.table_enable, false);
}

#[test]
fn newly_consumed_core_and_transport_env_knobs_reach_startup_config() {
    let env = configured(
        &[
            ("MINERU_MAX_PDF_BYTES", "1000"),
            ("MINERU_MAX_PAGES", "11"),
            ("MINERU_MAX_PAGE_PIXELS", "12"),
            ("MINERU_MAX_RENDERED_IMAGE_BYTES", "13"),
            ("MINERU_MAX_IN_FLIGHT_IMAGE_BYTES", "14"),
            ("MINERU_MAX_RAW_OUTPUT_BYTES", "15"),
            ("MINERU_MAX_LAYOUT_BLOCKS_PER_PAGE", "16"),
            ("MINERU_MAX_SEMANTIC_REQUESTS_PER_PAGE", "17"),
            ("MINERU_BATCH_SIZE", "18"),
            ("MINERU_MAX_ENCODED_REQUEST_BYTES", "19"),
            ("MINERU_MAX_ENCODED_BATCH_BYTES", "20"),
            ("MINERU_MAX_TOTAL_ASSET_BYTES", "21"),
            ("MINERU_MAX_STAGED_TEXT_BYTES", "22"),
            ("MINERU_TOTAL_DEADLINE_SECONDS", "23"),
            ("MINERU_VLM_HTTP_CONCURRENCY", "24"),
            ("MINERU_VLM_HTTP_TIMEOUT", "25"),
            ("MINERU_VLM_CONNECT_TIMEOUT", "26"),
            ("MINERU_VLM_HTTP_MAX_KEEPALIVE_CONNECTIONS", "27"),
            ("MINERU_VLM_HTTP_KEEPALIVE_EXPIRY", "28"),
            ("MINERU_VLM_HTTP_MAX_RETRIES", "29"),
            ("MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR", "0.5"),
            ("MINERU_VLM_MAX_IMAGE_BYTES", "30"),
            ("MINERU_VLM_MAX_DECODED_PIXELS", "31"),
            ("MINERU_VLM_MAX_IMAGES_PER_REQUEST", "32"),
            ("MINERU_VLM_MAX_REDIRECTS", "33"),
            ("MINERU_VLM_HTTP_MAX_RESPONSE_BYTES", "34"),
        ],
        &args(&[]),
    )
    .unwrap();
    assert_eq!(env.route.max_pdf_bytes, 1000);
    assert_eq!(env.route.max_pages, 11);
    assert_eq!(env.route.max_page_pixels, 12);
    assert_eq!(env.route.max_rendered_image_bytes, 13);
    assert_eq!(env.route.max_in_flight_image_bytes, 14);
    assert_eq!(env.route.max_raw_output_bytes, 15);
    assert_eq!(env.route.max_layout_blocks_per_page, 16);
    assert_eq!(env.route.max_semantic_requests_per_page, 17);
    assert_eq!(env.route.max_requests_per_batch, 18);
    assert_eq!(env.route.max_encoded_request_bytes, 19);
    assert_eq!(env.route.max_encoded_batch_bytes, 20);
    assert_eq!(env.route.max_total_asset_bytes, 21);
    assert_eq!(env.route.max_staged_text_bytes, 22);
    assert_eq!(env.route.total_deadline, Duration::from_secs(23));
    assert_eq!(env.http.max_concurrency, 24);
    assert_eq!(env.http.http_timeout, Duration::from_secs(25));
    assert_eq!(env.http.connect_timeout, Duration::from_secs(26));
    assert_eq!(env.http.max_keepalive_connections, 27);
    assert_eq!(env.http.keepalive_expiry, Duration::from_secs(28));
    assert_eq!(env.http.max_retries, 29);
    assert_eq!(env.http.retry_backoff_factor, 0.5);
    assert_eq!(env.http.max_image_bytes, 30);
    assert_eq!(env.http.max_decoded_pixels, 31);
    assert_eq!(env.http.max_images_per_request, 32);
    assert_eq!(env.http.max_redirects, 33);
    assert_eq!(env.http.max_response_bytes, 34);
}

#[test]
fn official_concurrency_model_env_reaches_startup_config() {
    // Explicit classic restores the single-encoder pipeline on the API-server path too,
    // mirroring the direct CLI's `parse_model` semantics (case-insensitive classic|two-phase).
    let env = configured(
        &[("MINERU_OFFICIAL_CONCURRENCY_MODEL", "classic")],
        &args(&[]),
    )
    .unwrap();
    assert_eq!(env.concurrency_model, mineru::ConcurrencyModel::Classic);
    let env = configured(
        &[("MINERU_OFFICIAL_CONCURRENCY_MODEL", "Two-Phase")],
        &args(&[]),
    )
    .unwrap();
    assert_eq!(env.concurrency_model, mineru::ConcurrencyModel::TwoPhase);
}

#[test]
fn malformed_startup_values_fail_strictly() {
    for (name, value) in [
        ("MINERU_API_MAX_CONCURRENT_REQUESTS", "bad"),
        ("MINERU_PDF_RENDER_TIMEOUT", "1e3"),
        ("MINERU_API_RECORD_CAP", "0"),
        ("MINERU_OFFICE_WALL_SECONDS", "0"),
        ("MINERU_OOXML_XML_DEPTH", "0"),
        ("MINERU_FORMULA_ENABLE", "yes"),
        ("MINERU_OFFICIAL_CONCURRENCY_MODEL", "banana"),
        ("MINERU_OFFICIAL_CONCURRENCY_MODEL", "1"),
    ] {
        let result = configured(&[(name, value)], &args(&[]));
        assert!(result.is_err(), "{name}={value}");
    }
}

#[test]
fn formula_table_pins_are_symmetric_for_true_and_false() {
    // `false` must pin just like `true`: the operator-resolved value wins over the
    // per-request form fields. Malformed env values fail before work.
    let env = configured(
        &[
            ("MINERU_FORMULA_ENABLE", "false"),
            ("MINERU_TABLE_ENABLE", "FALSE"),
            ("MINERU_IMAGE_ANALYSIS_ENABLE", "true"),
        ],
        &args(&[]),
    )
    .unwrap();
    assert_eq!(env.formula, Some(false));
    assert_eq!(env.table, Some(false));
    assert_eq!(env.image_analysis, Some(true));
    for (name, value) in [
        ("MINERU_FORMULA_ENABLE", "yes"),
        ("MINERU_TABLE_ENABLE", "1"),
        ("MINERU_IMAGE_ANALYSIS_ENABLE", ""),
    ] {
        let result = configured(&[(name, value)], &args(&[]));
        assert!(result.is_err(), "{name}={value}");
    }
}
