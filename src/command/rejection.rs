use super::{Environment, env, service};

/// Local VLM transport controls accepted alongside a remote `--api-url` would silently do
/// nothing, because the remote server performs parsing and the client-side preview does not
/// consume these knobs. Reject them before any network or output work. `MINERU_VL_SERVER` is
/// exempt because `run_api` maps it to the submitted `server_url`, and the model/key credentials
/// are inert transport identity rather than behavior-loss configuration.
pub(super) fn remote_local_transport_error(
    core: &env::CoreOverrides,
    environment: &Environment,
) -> Option<String> {
    let mut controls = Vec::new();
    let mut push = |flag: &str, env_name: &str, cli_set: bool| {
        if cli_set || environment.os(env_name).is_some() {
            controls.push(format!("{flag}/{env_name}"));
        }
    };
    push(
        "--page-concurrency",
        "MINERU_OFFICIAL_PAGE_CONCURRENCY",
        core.page_concurrency.is_some(),
    );
    push(
        "--concurrency-model",
        "MINERU_OFFICIAL_CONCURRENCY_MODEL",
        core.concurrency_model.is_some(),
    );
    push(
        "--processing-window-size",
        "MINERU_PROCESSING_WINDOW_SIZE",
        core.processing_window_size.is_some(),
    );
    push(
        "--render-workers",
        "MINERU_PDF_RENDER_THREADS",
        core.render_workers.is_some(),
    );
    push(
        "--render-timeout-seconds",
        "MINERU_PDF_RENDER_TIMEOUT",
        core.render_timeout.is_some(),
    );
    push(
        "--batch-size",
        "MINERU_BATCH_SIZE",
        core.batch_size.is_some(),
    );
    push(
        "--http-max-concurrency",
        "MINERU_VLM_HTTP_CONCURRENCY",
        core.http_max_concurrency.is_some(),
    );
    push(
        "--http-timeout-seconds",
        "MINERU_VLM_HTTP_TIMEOUT",
        core.http_timeout.is_some(),
    );
    push(
        "--connect-timeout-seconds",
        "MINERU_VLM_CONNECT_TIMEOUT",
        core.connect_timeout.is_some(),
    );
    push(
        "--http-max-keepalive-connections",
        "MINERU_VLM_HTTP_MAX_KEEPALIVE_CONNECTIONS",
        core.http_max_keepalive_connections.is_some(),
    );
    push(
        "--http-keepalive-expiry-seconds",
        "MINERU_VLM_HTTP_KEEPALIVE_EXPIRY",
        core.http_keepalive_expiry.is_some(),
    );
    push(
        "--http-max-retries",
        "MINERU_VLM_HTTP_MAX_RETRIES",
        core.http_max_retries.is_some(),
    );
    push(
        "--http-retry-backoff-factor",
        "MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR",
        core.http_retry_backoff_factor.is_some(),
    );
    push(
        "--max-remote-image-bytes",
        "MINERU_VLM_MAX_IMAGE_BYTES",
        core.max_remote_image_bytes.is_some(),
    );
    push(
        "--max-decoded-pixels",
        "MINERU_VLM_MAX_DECODED_PIXELS",
        core.max_decoded_pixels.is_some(),
    );
    push(
        "--max-images-per-request",
        "MINERU_VLM_MAX_IMAGES_PER_REQUEST",
        core.max_images_per_request.is_some(),
    );
    push(
        "--max-redirects",
        "MINERU_VLM_MAX_REDIRECTS",
        core.max_redirects.is_some(),
    );
    push(
        "--http-max-response-bytes",
        "MINERU_VLM_HTTP_MAX_RESPONSE_BYTES",
        core.http_max_response_bytes.is_some(),
    );
    push(
        "--vlm-debug",
        "MINERU_VL_DEBUG_ENABLE",
        core.vlm_debug.is_some(),
    );
    push(
        "--temperature-retry",
        "MINERU_VLM_TEMPERATURE_RETRY",
        core.temperature_retry.is_some(),
    );
    (!controls.is_empty()).then(|| {
        format!(
            "local VLM transport controls cannot configure a remote API server: {}",
            controls.join(", ")
        )
    })
}

/// Local VLM transport booleans resolved through `ServiceOverrides` share the same
/// remote-mode rejection as the core transport controls.
pub(super) fn remote_local_service_transport_error(
    service: &service::ServiceOverrides,
    environment: &Environment,
) -> Option<String> {
    let mut controls = Vec::new();
    let mut push = |flag: &str, env_name: &str, cli_set: bool| {
        if cli_set || environment.os(env_name).is_some() {
            controls.push(format!("{flag}/{env_name}"));
        }
    };
    push(
        "--vlm-text-before-image",
        "MINERU_VLM_TEXT_BEFORE_IMAGE",
        service.vlm_text_before_image.is_some(),
    );
    push(
        "--vlm-allow-truncated-content",
        "MINERU_VLM_ALLOW_TRUNCATED_CONTENT",
        service.vlm_allow_truncated_content.is_some(),
    );
    push(
        "--vlm-allow-remote-images",
        "MINERU_VLM_ALLOW_REMOTE_IMAGES",
        service.vlm_allow_remote_images.is_some(),
    );
    push(
        "--vlm-allow-private-remote-images",
        "MINERU_VLM_ALLOW_PRIVATE_REMOTE_IMAGES",
        service.vlm_allow_private_remote_images.is_some(),
    );
    (!controls.is_empty()).then(|| {
        format!(
            "local VLM transport controls cannot configure a remote API server: {}",
            controls.join(", ")
        )
    })
}

pub(super) fn hybrid_direct_transport_error(
    core: &env::CoreOverrides,
    service: &service::ServiceOverrides,
    environment: &Environment,
) -> Option<String> {
    let mut controls = Vec::new();
    if let Some(message) = remote_local_transport_error(core, environment) {
        if let Some(values) = message
            .strip_prefix("local VLM transport controls cannot configure a remote API server: ")
        {
            controls.push(values.to_owned());
        } else {
            controls.push(message);
        }
    }
    if let Some(message) = remote_local_service_transport_error(service, environment) {
        if let Some(values) = message
            .strip_prefix("local VLM transport controls cannot configure a remote API server: ")
        {
            controls.push(values.to_owned());
        } else {
            controls.push(message);
        }
    }
    if environment.os("MINERU_VLM_END_TOKEN").is_some() {
        controls.push("MINERU_VLM_END_TOKEN".into());
    }
    (!controls.is_empty()).then(|| {
        format!(
            "direct Hybrid rejects v3-only transport controls: {}",
            controls.join(", ")
        )
    })
}

/// Remote-only Phase-1B controls accepted alongside a direct run would silently do nothing,
/// because no remote API client, result archive, or task poller exists in direct mode. Reject
/// explicit/env remote-only controls before any output work; no behaviorless configuration.
pub(crate) fn remote_only_service_error(
    service: &service::ServiceOverrides,
    environment: &Environment,
) -> Option<String> {
    let mut controls = Vec::new();
    let mut push = |flag: &str, env_name: &str, cli_set: bool| {
        if cli_set || environment.os(env_name).is_some() {
            controls.push(format!("{flag}/{env_name}"));
        }
    };
    push(
        "--api-max-concurrent-requests",
        "MINERU_API_MAX_CONCURRENT_REQUESTS",
        service.api_max_concurrent_requests.is_some(),
    );
    push(
        "--task-result-timeout-seconds",
        "MINERU_TASK_RESULT_TIMEOUT_SECONDS",
        service.task_result_timeout.is_some(),
    );
    push(
        "--task-result-download-timeout-seconds",
        "MINERU_TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS",
        service.task_download_timeout.is_some(),
    );
    push(
        "--api-connect-timeout-seconds",
        "MINERU_API_CONNECT_TIMEOUT_SECONDS",
        service.api_connect_timeout.is_some(),
    );
    push(
        "--api-acquisition-timeout-seconds",
        "MINERU_API_ACQUISITION_TIMEOUT_SECONDS",
        service.api_acquisition_timeout.is_some(),
    );
    push(
        "--api-send-timeout-seconds",
        "MINERU_API_SEND_TIMEOUT_SECONDS",
        service.api_send_timeout.is_some(),
    );
    push(
        "--api-poll-interval-seconds",
        "MINERU_API_POLL_INTERVAL_SECONDS",
        service.api_poll_interval.is_some(),
    );
    push(
        "--archive-max-entries",
        "MINERU_ARCHIVE_MAX_ENTRIES",
        service.archive_max_entries.is_some(),
    );
    push(
        "--archive-max-ratio",
        "MINERU_ARCHIVE_MAX_RATIO",
        service.archive_max_ratio.is_some(),
    );
    push(
        "--zip-scan-central-cap",
        "MINERU_ZIP_SCAN_CENTRAL_CAP",
        service.zip_central_cap.is_some(),
    );
    push(
        "--zip-scan-name-cap",
        "MINERU_ZIP_SCAN_NAME_CAP",
        service.zip_name_cap.is_some(),
    );
    push(
        "--zip-scan-depth-cap",
        "MINERU_ZIP_SCAN_DEPTH_CAP",
        service.zip_depth_cap.is_some(),
    );
    push(
        "--zip-scan-total-name-cap",
        "MINERU_ZIP_SCAN_TOTAL_NAME_CAP",
        service.zip_total_name_cap.is_some(),
    );
    push(
        "--zip-scan-total-component-cap",
        "MINERU_ZIP_SCAN_TOTAL_COMPONENT_CAP",
        service.zip_total_component_cap.is_some(),
    );
    (!controls.is_empty()).then(|| {
        format!(
            "remote API service controls cannot configure a direct run: {}",
            controls.join(", ")
        )
    })
}

/// Task-service request caps are owned by the `mineru-api` CLI. Explicit values reaching
/// this client could never act, so they are rejected before work.
pub(crate) fn server_owned_error(
    service: &service::ServiceOverrides,
    environment: &Environment,
) -> Option<String> {
    let mut controls = Vec::new();
    let mut push = |env_name: &str, cli_set: bool| {
        if cli_set || environment.os(env_name).is_some() {
            controls.push(env_name.to_owned());
        }
    };
    push("MINERU_API_RECORD_CAP", service.server_record_cap.is_some());
    push("MINERU_API_FILE_CAP", service.server_file_cap.is_some());
    push("MINERU_API_BODY_CAP", service.server_body_cap.is_some());
    push("MINERU_API_TEXT_CAP", service.server_text_cap.is_some());
    push(
        "MINERU_API_TEXT_TOTAL_CAP",
        service.server_text_total_cap.is_some(),
    );
    push(
        "MINERU_API_FORM_FIELDS_CAP",
        service.server_form_fields_cap.is_some(),
    );
    push(
        "MINERU_API_TASK_RETENTION_SECONDS",
        service.task_retention.is_some(),
    );
    push(
        "MINERU_API_TASK_CLEANUP_INTERVAL_SECONDS",
        service.task_cleanup_interval.is_some(),
    );
    (!controls.is_empty()).then(|| {
        format!(
            "task-service request caps cannot configure this client; configure the server: {}",
            controls.join(", ")
        )
    })
}
