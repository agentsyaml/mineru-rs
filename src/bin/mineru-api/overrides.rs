use crate::Args;
use mineru::command::env::CoreOverrides;
use mineru::command::service::{self, ServiceOverrides};
use std::ffi::OsString;

/// Explicit CLI overrides for the service policy (server-owned knobs only).
pub(super) fn server_service_overrides(
    args: &Args,
) -> Result<(ServiceOverrides, Vec<&'static str>), String> {
    let mut cli = ServiceOverrides::default();
    let set = |name: &'static str, value: Option<&String>| value.map(|v| (name, v.clone()));
    let mut values = Vec::new();
    for value in [
        set(
            "MINERU_API_MAX_CONCURRENT_REQUESTS",
            args.concurrency.as_ref(),
        ),
        set(
            "MINERU_API_TASK_RETENTION_SECONDS",
            args.task_retention_seconds.as_ref(),
        ),
        set(
            "MINERU_API_TASK_CLEANUP_INTERVAL_SECONDS",
            args.task_cleanup_interval_seconds.as_ref(),
        ),
        set("MINERU_API_RECORD_CAP", args.record_cap.as_ref()),
        set("MINERU_API_FILE_CAP", args.file_cap.as_ref()),
        set("MINERU_API_BODY_CAP", args.body_cap.as_ref()),
        set("MINERU_API_TEXT_CAP", args.text_cap.as_ref()),
        set("MINERU_API_TEXT_TOTAL_CAP", args.text_total_cap.as_ref()),
        set("MINERU_API_FORM_FIELDS_CAP", args.form_fields_cap.as_ref()),
        set(
            "MINERU_OFFICE_INPUT_BYTES",
            args.office_input_bytes.as_ref(),
        ),
        set(
            "MINERU_OFFICE_OUTPUT_BYTES",
            args.office_output_bytes.as_ref(),
        ),
        set(
            "MINERU_OFFICE_STDERR_BYTES",
            args.office_stderr_bytes.as_ref(),
        ),
        set(
            "MINERU_OFFICE_WALL_SECONDS",
            args.office_wall_seconds.as_ref(),
        ),
        set(
            "MINERU_OFFICE_CPU_SECONDS",
            args.office_cpu_seconds.as_ref(),
        ),
        set("MINERU_OFFICE_NOFILE", args.office_nofile.as_ref()),
        set(
            "MINERU_OFFICE_ADDRESS_SPACE_BYTES",
            args.office_address_space_bytes.as_ref(),
        ),
        set(
            "MINERU_OFFICE_ACTIVE_PROCESS_LIMIT",
            args.office_active_process_limit.as_ref(),
        ),
        set(
            "MINERU_OFFICE_PROCESS_MEMORY_BYTES",
            args.office_process_memory_bytes.as_ref(),
        ),
        set(
            "MINERU_OFFICE_JOB_MEMORY_BYTES",
            args.office_job_memory_bytes.as_ref(),
        ),
        set(
            "MINERU_OFFICE_PROCESS_TIME_SECONDS",
            args.office_process_time_seconds.as_ref(),
        ),
        set(
            "MINERU_OFFICE_JOB_TIME_SECONDS",
            args.office_job_time_seconds.as_ref(),
        ),
        set(
            "MINERU_OOXML_ARCHIVE_BYTES",
            args.ooxml_archive_bytes.as_ref(),
        ),
        set(
            "MINERU_OOXML_EXPANDED_BYTES",
            args.ooxml_expanded_bytes.as_ref(),
        ),
        set(
            "MINERU_OOXML_XML_ENTRY_BYTES",
            args.ooxml_xml_entry_bytes.as_ref(),
        ),
        set(
            "MINERU_OOXML_XML_TOTAL_BYTES",
            args.ooxml_xml_total_bytes.as_ref(),
        ),
        set("MINERU_OOXML_RATIO", args.ooxml_ratio.as_ref()),
        set("MINERU_OOXML_XML_DEPTH", args.ooxml_xml_depth.as_ref()),
        set("MINERU_OOXML_XML_EVENTS", args.ooxml_xml_events.as_ref()),
        set(
            "MINERU_OOXML_XML_ATTRIBUTES",
            args.ooxml_xml_attributes.as_ref(),
        ),
        set(
            "MINERU_OOXML_XML_NAMESPACES",
            args.ooxml_xml_namespaces.as_ref(),
        ),
    ] {
        if let Some((name, value)) = value {
            values.push((name, OsString::from(value)));
        }
    }
    // Strict boolean transport knobs: an explicit flag wins over the frozen environment with the
    // same precedence as every other server knob. The names are masked when set so the
    // environment cannot leak through the frozen snapshot.
    for (name, value) in [
        ("MINERU_VLM_TEXT_BEFORE_IMAGE", args.vlm_text_before_image),
        (
            "MINERU_VLM_ALLOW_TRUNCATED_CONTENT",
            args.vlm_allow_truncated_content,
        ),
        (
            "MINERU_VLM_ALLOW_REMOTE_IMAGES",
            args.vlm_allow_remote_images,
        ),
        (
            "MINERU_VLM_ALLOW_PRIVATE_REMOTE_IMAGES",
            args.vlm_allow_private_remote_images,
        ),
    ] {
        if let Some(value) = value {
            values.push((name, OsString::from(value.to_string())));
        }
    }
    let parsed = service::parse_service_overrides(&|name| {
        values
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.clone())
    })?;
    cli.vlm_text_before_image = parsed.vlm_text_before_image;
    cli.vlm_allow_truncated_content = parsed.vlm_allow_truncated_content;
    cli.vlm_allow_remote_images = parsed.vlm_allow_remote_images;
    cli.vlm_allow_private_remote_images = parsed.vlm_allow_private_remote_images;
    cli.api_max_concurrent_requests = parsed.api_max_concurrent_requests;
    cli.task_retention = parsed.task_retention;
    cli.task_cleanup_interval = parsed.task_cleanup_interval;
    cli.server_record_cap = parsed.server_record_cap;
    cli.server_file_cap = parsed.server_file_cap;
    cli.server_body_cap = parsed.server_body_cap;
    cli.server_text_cap = parsed.server_text_cap;
    cli.server_text_total_cap = parsed.server_text_total_cap;
    cli.server_form_fields_cap = parsed.server_form_fields_cap;
    cli.office_input_bytes = parsed.office_input_bytes;
    cli.office_output_bytes = parsed.office_output_bytes;
    cli.office_stderr_bytes = parsed.office_stderr_bytes;
    cli.office_wall_seconds = parsed.office_wall_seconds;
    cli.office_cpu_seconds = parsed.office_cpu_seconds;
    cli.office_nofile = parsed.office_nofile;
    cli.office_address_space_bytes = parsed.office_address_space_bytes;
    cli.office_active_process_limit = parsed.office_active_process_limit;
    cli.office_process_memory_bytes = parsed.office_process_memory_bytes;
    cli.office_job_memory_bytes = parsed.office_job_memory_bytes;
    cli.office_process_time_seconds = parsed.office_process_time_seconds;
    cli.office_job_time_seconds = parsed.office_job_time_seconds;
    cli.ooxml_archive_bytes = parsed.ooxml_archive_bytes;
    cli.ooxml_expanded_bytes = parsed.ooxml_expanded_bytes;
    cli.ooxml_xml_entry_bytes = parsed.ooxml_xml_entry_bytes;
    cli.ooxml_xml_total_bytes = parsed.ooxml_xml_total_bytes;
    cli.ooxml_ratio = parsed.ooxml_ratio;
    cli.ooxml_xml_depth = parsed.ooxml_xml_depth;
    cli.ooxml_xml_events = parsed.ooxml_xml_events;
    cli.ooxml_xml_attributes = parsed.ooxml_xml_attributes;
    cli.ooxml_xml_namespaces = parsed.ooxml_xml_namespaces;
    let masked = values.iter().map(|(name, _)| *name).collect();
    Ok((cli, masked))
}

/// Explicit CLI overrides for the core route policy (server-consumed knobs only).
pub(super) fn server_core_overrides(
    args: &Args,
) -> Result<(CoreOverrides, Vec<&'static str>), String> {
    let mut values = Vec::new();
    let set = |name: &'static str, value: Option<&String>| value.map(|v| (name, v.clone()));
    for value in [
        set(
            "MINERU_OFFICIAL_PAGE_CONCURRENCY",
            args.official_page_concurrency.as_ref(),
        ),
        set(
            "MINERU_PROCESSING_WINDOW_SIZE",
            args.processing_window_size.as_ref(),
        ),
        set("MINERU_PDF_RENDER_THREADS", args.render_workers.as_ref()),
        set(
            "MINERU_PDF_RENDER_TIMEOUT",
            args.render_timeout_seconds.as_ref(),
        ),
    ] {
        if let Some((name, value)) = value {
            values.push((name, OsString::from(value)));
        }
    }
    let mut cli = mineru::command::env::parse_core_overrides(&|name| {
        values
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.clone())
    })?;
    cli.formula = args.formula;
    cli.table = args.table;
    cli.image_analysis = args.image_analysis;
    cli.vlm_debug = args.vlm_debug;
    if args.formula.is_some() {
        values.push(("MINERU_FORMULA_ENABLE", OsString::new()));
    }
    if args.table.is_some() {
        values.push(("MINERU_TABLE_ENABLE", OsString::new()));
    }
    if args.image_analysis.is_some() {
        values.push(("MINERU_IMAGE_ANALYSIS_ENABLE", OsString::new()));
    }
    if args.vlm_debug.is_some() {
        values.push(("MINERU_VL_DEBUG_ENABLE", OsString::new()));
    }
    let masked = values.iter().map(|(name, _)| *name).collect();
    Ok((cli, masked))
}
