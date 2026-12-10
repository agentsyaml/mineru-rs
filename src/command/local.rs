use super::{Environment, env, service};

pub(crate) fn local_vlm_environment_name(name: &str) -> bool {
    matches!(
        name,
        "MINERU_VL_SERVER"
            | "MINERU_VL_MODEL_NAME"
            | "MINERU_VL_API_KEY"
            | "MINERU_VL_DEBUG_ENABLE"
            | "MINERU_VLM_END_TOKEN"
            | "MINERU_VLM_TEXT_BEFORE_IMAGE"
            | "MINERU_VLM_ALLOW_TRUNCATED_CONTENT"
            | "MINERU_VLM_ALLOW_REMOTE_IMAGES"
            | "MINERU_VLM_ALLOW_PRIVATE_REMOTE_IMAGES"
            | "MINERU_VLM_HTTP_CONCURRENCY"
            | "MINERU_VLM_HTTP_TIMEOUT"
            | "MINERU_VLM_CONNECT_TIMEOUT"
            | "MINERU_VLM_HTTP_MAX_KEEPALIVE_CONNECTIONS"
            | "MINERU_VLM_HTTP_KEEPALIVE_EXPIRY"
            | "MINERU_VLM_HTTP_MAX_RETRIES"
            | "MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR"
            | "MINERU_VLM_TEMPERATURE_RETRY"
            | "MINERU_VLM_MAX_IMAGE_BYTES"
            | "MINERU_VLM_MAX_DECODED_PIXELS"
            | "MINERU_VLM_MAX_IMAGES_PER_REQUEST"
            | "MINERU_VLM_MAX_REDIRECTS"
            | "MINERU_VLM_HTTP_MAX_RESPONSE_BYTES"
    )
}

pub(crate) fn local_core_overrides(overrides: &env::CoreOverrides) -> env::CoreOverrides {
    let mut filtered = overrides.clone();
    filtered.vlm_debug = None;
    filtered.http_max_concurrency = None;
    filtered.http_timeout = None;
    filtered.connect_timeout = None;
    filtered.http_max_keepalive_connections = None;
    filtered.http_keepalive_expiry = None;
    filtered.http_max_retries = None;
    filtered.http_retry_backoff_factor = None;
    filtered.temperature_retry = None;
    filtered.max_remote_image_bytes = None;
    filtered.max_decoded_pixels = None;
    filtered.max_images_per_request = None;
    filtered.max_redirects = None;
    filtered.http_max_response_bytes = None;
    filtered
}

pub(super) fn local_service_overrides(
    overrides: &service::ServiceOverrides,
) -> service::ServiceOverrides {
    let mut filtered = overrides.clone();
    filtered.vlm_text_before_image = None;
    filtered.vlm_allow_truncated_content = None;
    filtered.vlm_allow_remote_images = None;
    filtered.vlm_allow_private_remote_images = None;
    filtered
}

/// Local legacy and native-PDF conversion uses the bundled helper's bounded default policy. Reject
/// explicit helper-only controls that this route does not support instead of silently ignoring them.
pub(super) fn local_helper_isolation_error(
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
        "--office-stderr-bytes",
        service::OFFICE_STDERR_ENV,
        service.office_stderr_bytes.is_some(),
    );
    push(
        "--office-wall-seconds",
        service::OFFICE_WALL_ENV,
        service.office_wall_seconds.is_some(),
    );
    push(
        "--office-cpu-seconds",
        service::OFFICE_CPU_ENV,
        service.office_cpu_seconds.is_some(),
    );
    push(
        "--office-nofile",
        service::OFFICE_NOFILE_ENV,
        service.office_nofile.is_some(),
    );
    push(
        "--office-address-space-bytes",
        service::OFFICE_ADDRESS_SPACE_ENV,
        service.office_address_space_bytes.is_some(),
    );
    push(
        "--office-active-process-limit",
        service::OFFICE_ACTIVE_PROCESS_ENV,
        service.office_active_process_limit.is_some(),
    );
    push(
        "--office-process-memory-bytes",
        service::OFFICE_PROCESS_MEMORY_ENV,
        service.office_process_memory_bytes.is_some(),
    );
    push(
        "--office-job-memory-bytes",
        service::OFFICE_JOB_MEMORY_ENV,
        service.office_job_memory_bytes.is_some(),
    );
    push(
        "--office-process-time-seconds",
        service::OFFICE_PROCESS_TIME_ENV,
        service.office_process_time_seconds.is_some(),
    );
    push(
        "--office-job-time-seconds",
        service::OFFICE_JOB_TIME_ENV,
        service.office_job_time_seconds.is_some(),
    );
    (!controls.is_empty()).then(|| {
        format!(
            "backend=local rejects unsupported helper-only Office isolation limits: {}; only --office-input-bytes and --office-output-bytes are supported",
            controls.join(", ")
        )
    })
}
