use crate::Args;
use crate::StartupEnv;
use crate::overrides::{server_core_overrides, server_service_overrides};
use mineru::command::service;
use mineru::{DocumentLimitOverrides, DocumentLimitPolicy};
use std::ffi::OsString;
use std::path::PathBuf;

/// Environment names the task service consumes. Client-only controls (task result/download
/// timing, API transport timing, result-archive entries/ratio) are not read here; no worker may
/// re-read a drifting process environment after startup. The VLM transport identity names are
/// consumed as the frozen base `VlmHttpConfig` resolved at startup.
const CONSUMED_NAMES: [&str; 86] = [
    "MINERU_API_OUTPUT_ROOT",
    "MINERU_API_MAX_CONCURRENT_REQUESTS",
    "MINERU_API_PUBLIC_BIND_EXPOSED",
    "MINERU_API_ALLOW_PUBLIC_HTTP_CLIENT",
    "MINERU_API_SHUTDOWN_ON_STDIN_EOF",
    "MINERU_OFFICIAL_PAGE_CONCURRENCY",
    "MINERU_OFFICIAL_CONCURRENCY_MODEL",
    "MINERU_PROCESSING_WINDOW_SIZE",
    "MINERU_PDF_RENDER_THREADS",
    "MINERU_PDF_RENDER_TIMEOUT",
    "MINERU_FORMULA_ENABLE",
    "MINERU_TABLE_ENABLE",
    "MINERU_IMAGE_ANALYSIS_ENABLE",
    "MINERU_VL_DEBUG_ENABLE",
    "MINERU_VL_SERVER",
    "MINERU_VL_MODEL_NAME",
    "MINERU_VL_API_KEY",
    "MINERU_VLM_END_TOKEN",
    "MINERU_VLM_TEXT_BEFORE_IMAGE",
    "MINERU_VLM_ALLOW_TRUNCATED_CONTENT",
    "MINERU_VLM_ALLOW_REMOTE_IMAGES",
    "MINERU_VLM_ALLOW_PRIVATE_REMOTE_IMAGES",
    // Core route knobs resolved at startup and carried into every task's inference.
    "MINERU_MAX_PDF_BYTES",
    "MINERU_MAX_PAGES",
    "MINERU_MAX_PAGE_PIXELS",
    "MINERU_MAX_RENDERED_IMAGE_BYTES",
    "MINERU_MAX_IN_FLIGHT_IMAGE_BYTES",
    "MINERU_MAX_RAW_OUTPUT_BYTES",
    "MINERU_MAX_LAYOUT_BLOCKS_PER_PAGE",
    "MINERU_MAX_SEMANTIC_REQUESTS_PER_PAGE",
    "MINERU_BATCH_SIZE",
    "MINERU_MAX_ENCODED_REQUEST_BYTES",
    "MINERU_MAX_ENCODED_BATCH_BYTES",
    "MINERU_MAX_TOTAL_ASSET_BYTES",
    "MINERU_MAX_STAGED_TEXT_BYTES",
    "MINERU_TOTAL_DEADLINE_SECONDS",
    // VLM transport knobs resolved into the frozen base `VlmHttpConfig` at startup.
    "MINERU_VLM_HTTP_CONCURRENCY",
    "MINERU_VLM_HTTP_TIMEOUT",
    "MINERU_VLM_CONNECT_TIMEOUT",
    "MINERU_VLM_HTTP_MAX_KEEPALIVE_CONNECTIONS",
    "MINERU_VLM_HTTP_KEEPALIVE_EXPIRY",
    "MINERU_VLM_HTTP_MAX_RETRIES",
    "MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR",
    "MINERU_VLM_MAX_IMAGE_BYTES",
    "MINERU_VLM_MAX_DECODED_PIXELS",
    "MINERU_VLM_MAX_IMAGES_PER_REQUEST",
    "MINERU_VLM_MAX_REDIRECTS",
    "MINERU_VLM_HTTP_MAX_RESPONSE_BYTES",
    "MINERU_VLM_TEMPERATURE_RETRY",
    "MINERU_MAX_INPUT_BYTES",
    "MINERU_MAX_ENCODED_DOCUMENT_BYTES",
    "MINERU_MAX_OUTPUT_BYTES",
    "MINERU_API_TASK_RETENTION_SECONDS",
    "MINERU_API_TASK_CLEANUP_INTERVAL_SECONDS",
    "MINERU_API_RECORD_CAP",
    "MINERU_API_FILE_CAP",
    "MINERU_API_BODY_CAP",
    "MINERU_API_TEXT_CAP",
    "MINERU_API_TEXT_TOTAL_CAP",
    "MINERU_API_FORM_FIELDS_CAP",
    "MINERU_ZIP_SCAN_CENTRAL_CAP",
    "MINERU_ZIP_SCAN_NAME_CAP",
    "MINERU_ZIP_SCAN_DEPTH_CAP",
    "MINERU_ZIP_SCAN_TOTAL_NAME_CAP",
    "MINERU_ZIP_SCAN_TOTAL_COMPONENT_CAP",
    "MINERU_OFFICE_INPUT_BYTES",
    "MINERU_OFFICE_OUTPUT_BYTES",
    "MINERU_OFFICE_STDERR_BYTES",
    "MINERU_OFFICE_WALL_SECONDS",
    "MINERU_OFFICE_CPU_SECONDS",
    "MINERU_OFFICE_NOFILE",
    "MINERU_OFFICE_ADDRESS_SPACE_BYTES",
    "MINERU_OFFICE_ACTIVE_PROCESS_LIMIT",
    "MINERU_OFFICE_PROCESS_MEMORY_BYTES",
    "MINERU_OFFICE_JOB_MEMORY_BYTES",
    "MINERU_OFFICE_PROCESS_TIME_SECONDS",
    "MINERU_OFFICE_JOB_TIME_SECONDS",
    "MINERU_OOXML_ARCHIVE_BYTES",
    "MINERU_OOXML_EXPANDED_BYTES",
    "MINERU_OOXML_XML_ENTRY_BYTES",
    "MINERU_OOXML_XML_TOTAL_BYTES",
    "MINERU_OOXML_RATIO",
    "MINERU_OOXML_XML_DEPTH",
    "MINERU_OOXML_XML_EVENTS",
    "MINERU_OOXML_XML_ATTRIBUTES",
    "MINERU_OOXML_XML_NAMESPACES",
];

fn api_flag(value: Option<&OsString>) -> bool {
    value
        .and_then(|v| v.to_str())
        .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
}

/// Frozen process environment snapshot: read exactly once, then every resolution reads the map.
fn snapshot_process_env() -> std::collections::HashMap<OsString, OsString> {
    std::env::vars_os().collect()
}

/// Resolves the frozen core + service policy with the owning CLI's explicit overrides.
pub(super) fn startup_config(args: &Args) -> Result<StartupEnv, String> {
    let frozen = snapshot_process_env();
    let (service_cli, service_masked) = server_service_overrides(args)?;
    let (core_cli, core_masked) = server_core_overrides(args)?;
    let overridden = {
        let mut names = std::collections::HashSet::new();
        names.extend(service_masked.iter().copied());
        names.extend(core_masked.iter().copied());
        names
    };
    let lookup = |name: &str| {
        if overridden.contains(name) || !CONSUMED_NAMES.contains(&name) {
            None
        } else {
            frozen.get(std::ffi::OsStr::new(name)).cloned()
        }
    };
    let document_limits = DocumentLimitPolicy::resolve(
        &DocumentLimitOverrides {
            max_input_bytes: args.max_input_bytes.clone(),
            max_encoded_document_bytes: args.max_encoded_document_bytes.clone(),
            max_output_bytes: args.max_output_bytes.clone(),
        },
        &lookup,
    )?;
    let core = mineru::command::env::resolve_core(&lookup, &core_cli)?;
    let temperature_retry = mineru::command::env::resolve_temperature_retry(&lookup, &core_cli)?;
    let service = service::resolve_service(&lookup, &service_cli, document_limits)?;
    Ok(StartupEnv {
        output_root: args
            .output_root
            .clone()
            .or_else(|| {
                frozen
                    .get(&OsString::from("MINERU_API_OUTPUT_ROOT"))
                    .cloned()
                    .map(Into::into)
            })
            .unwrap_or_else(|| PathBuf::from("./output")),
        concurrency: service.remote_concurrency,
        official_page_concurrency: core.page_concurrency,
        concurrency_model: core.concurrency_model,
        public_bind_exposed: args
            .public_bind_exposed
            .or_else(|| {
                frozen
                    .get(&OsString::from("MINERU_API_PUBLIC_BIND_EXPOSED"))
                    .map(|value| api_flag(Some(value)))
            })
            .unwrap_or(false),
        allow_public_http_client: args
            .allow_public_http_client
            .or_else(|| {
                frozen
                    .get(&OsString::from("MINERU_API_ALLOW_PUBLIC_HTTP_CLIENT"))
                    .map(|value| api_flag(Some(value)))
            })
            .unwrap_or(false),
        shutdown_on_stdin_eof: api_flag(
            frozen.get(&OsString::from("MINERU_API_SHUTDOWN_ON_STDIN_EOF")),
        ) || args.shutdown_on_stdin_eof,
        route: core.route,
        http: core.http,
        temperature_retry,
        formula: env_or_cli_bool(&frozen, core_cli.formula, "MINERU_FORMULA_ENABLE")?,
        table: env_or_cli_bool(&frozen, core_cli.table, "MINERU_TABLE_ENABLE")?,
        image_analysis: env_or_cli_bool(
            &frozen,
            core_cli.image_analysis,
            "MINERU_IMAGE_ANALYSIS_ENABLE",
        )?,
        document_limits,
        service,
    })
}

/// Strict boolean resolution for the operator pins: an explicit CLI value wins; otherwise the
/// frozen environment must be exactly `true` or `false` (mirroring `env::strict_bool`). A
/// malformed or non-boolean value fails before work instead of silently dropping the pin.
fn env_or_cli_bool(
    frozen: &std::collections::HashMap<OsString, OsString>,
    cli: Option<bool>,
    name: &'static str,
) -> Result<Option<bool>, String> {
    match cli {
        Some(value) => Ok(Some(value)),
        None => match frozen.get(&OsString::from(name)) {
            Some(value) => strict_flag(value, name).map(Some),
            None => Ok(None),
        },
    }
}

fn strict_flag(value: &OsString, name: &str) -> Result<bool, String> {
    let text = value
        .to_str()
        .ok_or_else(|| format!("{name} must be true or false"))?
        .trim();
    match text.to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(format!("{name} must be true or false")),
    }
}
