use super::super::rejection::{remote_local_service_transport_error, remote_local_transport_error};
use super::super::{Environment, env, remote_only_service_error, server_owned_error, service};
use std::{collections::HashMap, ffi::OsString, time::Duration};

#[test]
fn remote_only_service_controls_are_rejected_in_direct_mode() {
    let environment = Environment::from_values(
        [("MINERU_TASK_RESULT_TIMEOUT_SECONDS", OsString::from("900"))]
            .into_iter()
            .collect(),
    );
    let message =
        remote_only_service_error(&service::ServiceOverrides::default(), &environment).unwrap();
    assert!(
        message.contains("MINERU_TASK_RESULT_TIMEOUT_SECONDS"),
        "{message}"
    );
    // CLI-set controls are rejected too.
    let message = remote_only_service_error(
        &service::ServiceOverrides {
            archive_max_entries: Some(5),
            ..Default::default()
        },
        &Environment::from_values(HashMap::new()),
    )
    .unwrap();
    assert!(message.contains("--archive-max-entries"), "{message}");
    // Remote-only controls are fine when the API URL is present (the caller checks first).
    assert!(
        remote_only_service_error(
            &service::ServiceOverrides {
                api_send_timeout: Some(Duration::from_secs(1)),
                ..Default::default()
            },
            &Environment::from_values(HashMap::new()),
        )
        .is_some()
    );
}

#[test]
fn server_owned_caps_are_rejected_on_the_canonical_client() {
    let environment = Environment::from_values(
        [("MINERU_API_RECORD_CAP", OsString::from("40"))]
            .into_iter()
            .collect(),
    );
    let message = server_owned_error(&service::ServiceOverrides::default(), &environment).unwrap();
    assert!(message.contains("MINERU_API_RECORD_CAP"), "{message}");
    assert!(message.contains("configure the server"), "{message}");
}

#[test]
fn local_transport_booleans_are_rejected_in_remote_mode() {
    let environment = Environment::from_values(
        [("MINERU_VLM_ALLOW_REMOTE_IMAGES", OsString::from("true"))]
            .into_iter()
            .collect(),
    );
    let message =
        remote_local_service_transport_error(&service::ServiceOverrides::default(), &environment)
            .unwrap();
    assert!(
        message.contains("MINERU_VLM_ALLOW_REMOTE_IMAGES"),
        "{message}"
    );
}

/// Every flag/env in each of the four mode-applicability surfaces must be rejected, both when
/// CLI-set and when present in the frozen environment. The same tables drive the exact-count
/// assertion on the all-set message, so a knob added to a rejection function without a row
/// here (or vice versa) fails the test instead of drifting.
#[test]
fn mode_rejection_covers_every_knob_in_each_surface() {
    let no_env = Environment::from_values(HashMap::new());

    let core_rows: &[(&str, &str, fn(&mut env::CoreOverrides))] = &[
        (
            "--page-concurrency",
            "MINERU_OFFICIAL_PAGE_CONCURRENCY",
            |c| c.page_concurrency = Some(4),
        ),
        (
            "--concurrency-model",
            "MINERU_OFFICIAL_CONCURRENCY_MODEL",
            |c| c.concurrency_model = Some(crate::ConcurrencyModel::Classic),
        ),
        (
            "--processing-window-size",
            "MINERU_PROCESSING_WINDOW_SIZE",
            |c| c.processing_window_size = Some(2),
        ),
        ("--render-workers", "MINERU_PDF_RENDER_THREADS", |c| {
            c.render_workers = Some(2)
        }),
        (
            "--render-timeout-seconds",
            "MINERU_PDF_RENDER_TIMEOUT",
            |c| c.render_timeout = Some(Duration::from_secs(2)),
        ),
        ("--batch-size", "MINERU_BATCH_SIZE", |c| {
            c.batch_size = Some(2)
        }),
        (
            "--http-max-concurrency",
            "MINERU_VLM_HTTP_CONCURRENCY",
            |c| c.http_max_concurrency = Some(2),
        ),
        ("--http-timeout-seconds", "MINERU_VLM_HTTP_TIMEOUT", |c| {
            c.http_timeout = Some(Duration::from_secs(2))
        }),
        (
            "--connect-timeout-seconds",
            "MINERU_VLM_CONNECT_TIMEOUT",
            |c| c.connect_timeout = Some(Duration::from_secs(2)),
        ),
        (
            "--http-max-keepalive-connections",
            "MINERU_VLM_HTTP_MAX_KEEPALIVE_CONNECTIONS",
            |c| c.http_max_keepalive_connections = Some(2),
        ),
        (
            "--http-keepalive-expiry-seconds",
            "MINERU_VLM_HTTP_KEEPALIVE_EXPIRY",
            |c| c.http_keepalive_expiry = Some(Duration::from_secs(2)),
        ),
        ("--http-max-retries", "MINERU_VLM_HTTP_MAX_RETRIES", |c| {
            c.http_max_retries = Some(2)
        }),
        (
            "--http-retry-backoff-factor",
            "MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR",
            |c| c.http_retry_backoff_factor = Some(0.5),
        ),
        (
            "--max-remote-image-bytes",
            "MINERU_VLM_MAX_IMAGE_BYTES",
            |c| c.max_remote_image_bytes = Some(1024),
        ),
        (
            "--max-decoded-pixels",
            "MINERU_VLM_MAX_DECODED_PIXELS",
            |c| c.max_decoded_pixels = Some(1024),
        ),
        (
            "--max-images-per-request",
            "MINERU_VLM_MAX_IMAGES_PER_REQUEST",
            |c| c.max_images_per_request = Some(2),
        ),
        ("--max-redirects", "MINERU_VLM_MAX_REDIRECTS", |c| {
            c.max_redirects = Some(2)
        }),
        (
            "--http-max-response-bytes",
            "MINERU_VLM_HTTP_MAX_RESPONSE_BYTES",
            |c| c.http_max_response_bytes = Some(1024),
        ),
        ("--temperature-retry", "MINERU_VLM_TEMPERATURE_RETRY", |c| {
            c.temperature_retry = Some(false)
        }),
        ("--vlm-debug", "MINERU_VL_DEBUG_ENABLE", |c| {
            c.vlm_debug = Some(true)
        }),
    ];
    assert_knob_rejection(core_rows, remote_local_transport_error);

    let service_transport_rows: &[(&str, &str, fn(&mut service::ServiceOverrides))] = &[
        (
            "--vlm-text-before-image",
            "MINERU_VLM_TEXT_BEFORE_IMAGE",
            |s| s.vlm_text_before_image = Some(true),
        ),
        (
            "--vlm-allow-truncated-content",
            "MINERU_VLM_ALLOW_TRUNCATED_CONTENT",
            |s| s.vlm_allow_truncated_content = Some(true),
        ),
        (
            "--vlm-allow-remote-images",
            "MINERU_VLM_ALLOW_REMOTE_IMAGES",
            |s| s.vlm_allow_remote_images = Some(true),
        ),
        (
            "--vlm-allow-private-remote-images",
            "MINERU_VLM_ALLOW_PRIVATE_REMOTE_IMAGES",
            |s| s.vlm_allow_private_remote_images = Some(true),
        ),
    ];
    assert_knob_rejection(service_transport_rows, remote_local_service_transport_error);

    let remote_only_rows: &[(&str, &str, fn(&mut service::ServiceOverrides))] = &[
        (
            "--api-max-concurrent-requests",
            "MINERU_API_MAX_CONCURRENT_REQUESTS",
            |s| s.api_max_concurrent_requests = Some(2),
        ),
        (
            "--task-result-timeout-seconds",
            "MINERU_TASK_RESULT_TIMEOUT_SECONDS",
            |s| s.task_result_timeout = Some(Duration::from_secs(2)),
        ),
        (
            "--task-result-download-timeout-seconds",
            "MINERU_TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS",
            |s| s.task_download_timeout = Some(Duration::from_secs(2)),
        ),
        (
            "--api-connect-timeout-seconds",
            "MINERU_API_CONNECT_TIMEOUT_SECONDS",
            |s| s.api_connect_timeout = Some(Duration::from_secs(2)),
        ),
        (
            "--api-acquisition-timeout-seconds",
            "MINERU_API_ACQUISITION_TIMEOUT_SECONDS",
            |s| s.api_acquisition_timeout = Some(Duration::from_secs(2)),
        ),
        (
            "--api-send-timeout-seconds",
            "MINERU_API_SEND_TIMEOUT_SECONDS",
            |s| s.api_send_timeout = Some(Duration::from_secs(2)),
        ),
        (
            "--api-poll-interval-seconds",
            "MINERU_API_POLL_INTERVAL_SECONDS",
            |s| s.api_poll_interval = Some(Duration::from_secs(2)),
        ),
        ("--archive-max-entries", "MINERU_ARCHIVE_MAX_ENTRIES", |s| {
            s.archive_max_entries = Some(2)
        }),
        ("--archive-max-ratio", "MINERU_ARCHIVE_MAX_RATIO", |s| {
            s.archive_max_ratio = Some(2)
        }),
        (
            "--zip-scan-central-cap",
            "MINERU_ZIP_SCAN_CENTRAL_CAP",
            |s| s.zip_central_cap = Some(2),
        ),
        ("--zip-scan-name-cap", "MINERU_ZIP_SCAN_NAME_CAP", |s| {
            s.zip_name_cap = Some(2)
        }),
        ("--zip-scan-depth-cap", "MINERU_ZIP_SCAN_DEPTH_CAP", |s| {
            s.zip_depth_cap = Some(2)
        }),
        (
            "--zip-scan-total-name-cap",
            "MINERU_ZIP_SCAN_TOTAL_NAME_CAP",
            |s| s.zip_total_name_cap = Some(2),
        ),
        (
            "--zip-scan-total-component-cap",
            "MINERU_ZIP_SCAN_TOTAL_COMPONENT_CAP",
            |s| s.zip_total_component_cap = Some(2),
        ),
    ];
    assert_knob_rejection(remote_only_rows, remote_only_service_error);

    let server_owned_rows: &[(&str, fn(&mut service::ServiceOverrides))] = &[
        ("MINERU_API_RECORD_CAP", |s| s.server_record_cap = Some(2)),
        ("MINERU_API_FILE_CAP", |s| s.server_file_cap = Some(2)),
        ("MINERU_API_BODY_CAP", |s| s.server_body_cap = Some(2)),
        ("MINERU_API_TEXT_CAP", |s| s.server_text_cap = Some(2)),
        ("MINERU_API_TEXT_TOTAL_CAP", |s| {
            s.server_text_total_cap = Some(2)
        }),
        ("MINERU_API_FORM_FIELDS_CAP", |s| {
            s.server_form_fields_cap = Some(2)
        }),
        ("MINERU_API_TASK_RETENTION_SECONDS", |s| {
            s.task_retention = Some(Duration::from_secs(2))
        }),
        ("MINERU_API_TASK_CLEANUP_INTERVAL_SECONDS", |s| {
            s.task_cleanup_interval = Some(Duration::from_secs(2))
        }),
    ];
    for (env_name, set) in server_owned_rows {
        let mut service = service::ServiceOverrides::default();
        set(&mut service);
        let message = server_owned_error(&service, &no_env)
            .unwrap_or_else(|| panic!("CLI-set {env_name} must be rejected"));
        assert!(message.contains(env_name), "{env_name}: {message}");
        let environment =
            Environment::from_values(HashMap::from([(*env_name, OsString::from("2"))]));
        let message = server_owned_error(&service::ServiceOverrides::default(), &environment)
            .unwrap_or_else(|| panic!("env {env_name} must be rejected"));
        assert!(message.contains(env_name), "{env_name}: {message}");
    }
    // Every server-owned knob at once lists the exact full set.
    let all_server = {
        let mut service = service::ServiceOverrides::default();
        for (_, set) in server_owned_rows {
            set(&mut service);
        }
        service
    };
    let message = server_owned_error(&all_server, &no_env).unwrap();
    assert_eq!(
        message.matches("MINERU_").count(),
        server_owned_rows.len(),
        "{message}"
    );
}

/// Runs the CLI-set and frozen-environment rejection checks for every (flag, env) row in a
/// table, then verifies the all-set message reports the exact number of knobs so a knob added
/// to a rejection function without a row here (or vice versa) fails the test.
fn assert_knob_rejection<T, F>(rows: &[(&'static str, &'static str, fn(&mut T))], reject: F)
where
    T: Default,
    F: Fn(&T, &Environment) -> Option<String>,
{
    let no_env = Environment::from_values(HashMap::new());
    for (flag, env_name, set) in rows {
        let mut overrides = T::default();
        set(&mut overrides);
        let message =
            reject(&overrides, &no_env).unwrap_or_else(|| panic!("CLI {flag} must be rejected"));
        assert!(message.contains(flag), "CLI {flag}: {message}");
        let environment =
            Environment::from_values(HashMap::from([(*env_name, OsString::from("2"))]));
        let message = reject(&T::default(), &environment)
            .unwrap_or_else(|| panic!("env {env_name} must be rejected"));
        assert!(message.contains(env_name), "env {env_name}: {message}");
    }
    let all = {
        let mut overrides = T::default();
        for (_, _, set) in rows {
            set(&mut overrides);
        }
        overrides
    };
    let message = reject(&all, &no_env).unwrap();
    assert_eq!(message.matches("MINERU_").count(), rows.len(), "{message}");
    let all_env = Environment::from_values(
        rows.iter()
            .map(|(_, env_name, _)| (*env_name, OsString::from("2")))
            .collect(),
    );
    let message = reject(&T::default(), &all_env).unwrap();
    assert_eq!(message.matches("MINERU_").count(), rows.len(), "{message}");
}
