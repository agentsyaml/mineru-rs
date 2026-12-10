use super::{Cli, env, local::local_vlm_environment_name, service};
use std::ffi::OsString;

/// Maps the canonical Clap surface onto typed core overrides. The flag-to-environment-name
/// correspondence is one-to-one; strict parsing produces errors before any work begins.
pub(super) fn cli_core_overrides(cli: &Cli) -> Result<env::CoreOverrides, String> {
    let local_backend = cli.backend == "local";
    let value = |name: &str| -> Option<OsString> {
        let flag: Option<&str> = match name {
            "MINERU_PROCESSING_WINDOW_SIZE" => cli.processing_window_size.as_deref(),
            "MINERU_OFFICIAL_PAGE_CONCURRENCY" => cli.page_concurrency.as_deref(),
            "MINERU_OFFICIAL_CONCURRENCY_MODEL" => cli.concurrency_model.as_deref(),
            "MINERU_PDF_RENDER_THREADS" => cli.render_workers.as_deref(),
            "MINERU_PDF_RENDER_TIMEOUT" => cli.render_timeout_seconds.as_deref(),
            "MINERU_MAX_PDF_BYTES" => cli.max_pdf_bytes.as_deref(),
            "MINERU_MAX_PAGES" => cli.max_pages.as_deref(),
            "MINERU_MAX_PAGE_PIXELS" => cli.max_page_pixels.as_deref(),
            "MINERU_MAX_RENDERED_IMAGE_BYTES" => cli.max_rendered_image_bytes.as_deref(),
            "MINERU_MAX_IN_FLIGHT_IMAGE_BYTES" => cli.max_in_flight_image_bytes.as_deref(),
            "MINERU_MAX_RAW_OUTPUT_BYTES" => cli.max_raw_output_bytes.as_deref(),
            "MINERU_MAX_LAYOUT_BLOCKS_PER_PAGE" => cli.max_layout_blocks_per_page.as_deref(),
            "MINERU_MAX_SEMANTIC_REQUESTS_PER_PAGE" => {
                cli.max_semantic_requests_per_page.as_deref()
            }
            "MINERU_BATCH_SIZE" => cli.batch_size.as_deref(),
            "MINERU_MAX_ENCODED_REQUEST_BYTES" => cli.max_encoded_request_bytes.as_deref(),
            "MINERU_MAX_ENCODED_BATCH_BYTES" => cli.max_encoded_batch_bytes.as_deref(),
            "MINERU_MAX_TOTAL_ASSET_BYTES" => cli.max_total_asset_bytes.as_deref(),
            "MINERU_MAX_STAGED_TEXT_BYTES" => cli.max_staged_text_bytes.as_deref(),
            "MINERU_TOTAL_DEADLINE_SECONDS" => cli.total_deadline_seconds.as_deref(),
            "MINERU_VLM_HTTP_CONCURRENCY" => cli.http_max_concurrency.as_deref(),
            "MINERU_VLM_HTTP_TIMEOUT" => cli.http_timeout_seconds.as_deref(),
            "MINERU_VLM_CONNECT_TIMEOUT" => cli.connect_timeout_seconds.as_deref(),
            "MINERU_VLM_HTTP_MAX_KEEPALIVE_CONNECTIONS" => {
                cli.http_max_keepalive_connections.as_deref()
            }
            "MINERU_VLM_HTTP_KEEPALIVE_EXPIRY" => cli.http_keepalive_expiry_seconds.as_deref(),
            "MINERU_VLM_HTTP_MAX_RETRIES" => cli.http_max_retries.as_deref(),
            "MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR" => cli.http_retry_backoff_factor.as_deref(),
            "MINERU_VLM_MAX_IMAGE_BYTES" => cli.max_remote_image_bytes.as_deref(),
            "MINERU_VLM_MAX_DECODED_PIXELS" => cli.max_decoded_pixels.as_deref(),
            "MINERU_VLM_MAX_IMAGES_PER_REQUEST" => cli.max_images_per_request.as_deref(),
            "MINERU_VLM_MAX_REDIRECTS" => cli.max_redirects.as_deref(),
            "MINERU_VLM_HTTP_MAX_RESPONSE_BYTES" => cli.http_max_response_bytes.as_deref(),
            _ => return None,
        };
        flag.map(OsString::from)
    };
    let mut core = env::parse_core_overrides(&|name| {
        if local_backend && local_vlm_environment_name(name) {
            None
        } else {
            value(name)
        }
    })?;
    core.formula = cli.formula;
    core.table = cli.table;
    core.image_analysis = cli.image_analysis;
    if !local_backend {
        core.vlm_debug = cli.vlm_debug;
        core.temperature_retry = cli.temperature_retry;
    }
    Ok(core)
}

/// Maps the canonical Clap surface onto typed service overrides. The flag-to-environment-name
/// correspondence is one-to-one; strict parsing produces errors before any work begins.
pub(super) fn cli_service_overrides(cli: &Cli) -> Result<service::ServiceOverrides, String> {
    let local_backend = cli.backend == "local";
    let value = |name: &str| -> Option<OsString> {
        let flag: Option<&str> = match name {
            "MINERU_API_MAX_CONCURRENT_REQUESTS" => cli.api_max_concurrent_requests.as_deref(),
            "MINERU_TASK_RESULT_TIMEOUT_SECONDS" => cli.task_result_timeout_seconds.as_deref(),
            "MINERU_TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS" => {
                cli.task_result_download_timeout_seconds.as_deref()
            }
            "MINERU_API_CONNECT_TIMEOUT_SECONDS" => cli.api_connect_timeout_seconds.as_deref(),
            "MINERU_API_ACQUISITION_TIMEOUT_SECONDS" => {
                cli.api_acquisition_timeout_seconds.as_deref()
            }
            "MINERU_API_SEND_TIMEOUT_SECONDS" => cli.api_send_timeout_seconds.as_deref(),
            "MINERU_API_POLL_INTERVAL_SECONDS" => cli.api_poll_interval_seconds.as_deref(),
            "MINERU_ARCHIVE_MAX_ENTRIES" => cli.archive_max_entries.as_deref(),
            "MINERU_ARCHIVE_MAX_RATIO" => cli.archive_max_ratio.as_deref(),
            "MINERU_ZIP_SCAN_CENTRAL_CAP" => cli.zip_scan_central_cap.as_deref(),
            "MINERU_ZIP_SCAN_NAME_CAP" => cli.zip_scan_name_cap.as_deref(),
            "MINERU_ZIP_SCAN_DEPTH_CAP" => cli.zip_scan_depth_cap.as_deref(),
            "MINERU_ZIP_SCAN_TOTAL_NAME_CAP" => cli.zip_scan_total_name_cap.as_deref(),
            "MINERU_ZIP_SCAN_TOTAL_COMPONENT_CAP" => cli.zip_scan_total_component_cap.as_deref(),
            "MINERU_OOXML_ARCHIVE_BYTES" => cli.ooxml_archive_bytes.as_deref(),
            "MINERU_OOXML_EXPANDED_BYTES" => cli.ooxml_expanded_bytes.as_deref(),
            "MINERU_OOXML_XML_ENTRY_BYTES" => cli.ooxml_xml_entry_bytes.as_deref(),
            "MINERU_OOXML_XML_TOTAL_BYTES" => cli.ooxml_xml_total_bytes.as_deref(),
            "MINERU_OOXML_RATIO" => cli.ooxml_ratio.as_deref(),
            "MINERU_OOXML_XML_DEPTH" => cli.ooxml_xml_depth.as_deref(),
            "MINERU_OOXML_XML_EVENTS" => cli.ooxml_xml_events.as_deref(),
            "MINERU_OOXML_XML_ATTRIBUTES" => cli.ooxml_xml_attributes.as_deref(),
            "MINERU_OOXML_XML_NAMESPACES" => cli.ooxml_xml_namespaces.as_deref(),
            "MINERU_OFFICE_INPUT_BYTES" => cli.office_input_bytes.as_deref(),
            "MINERU_OFFICE_OUTPUT_BYTES" => cli.office_output_bytes.as_deref(),
            "MINERU_OFFICE_STDERR_BYTES" => cli.office_stderr_bytes.as_deref(),
            "MINERU_OFFICE_WALL_SECONDS" => cli.office_wall_seconds.as_deref(),
            "MINERU_OFFICE_CPU_SECONDS" => cli.office_cpu_seconds.as_deref(),
            "MINERU_OFFICE_NOFILE" => cli.office_nofile.as_deref(),
            "MINERU_OFFICE_ADDRESS_SPACE_BYTES" => cli.office_address_space_bytes.as_deref(),
            "MINERU_OFFICE_ACTIVE_PROCESS_LIMIT" => cli.office_active_process_limit.as_deref(),
            "MINERU_OFFICE_PROCESS_MEMORY_BYTES" => cli.office_process_memory_bytes.as_deref(),
            "MINERU_OFFICE_JOB_MEMORY_BYTES" => cli.office_job_memory_bytes.as_deref(),
            "MINERU_OFFICE_PROCESS_TIME_SECONDS" => cli.office_process_time_seconds.as_deref(),
            "MINERU_OFFICE_JOB_TIME_SECONDS" => cli.office_job_time_seconds.as_deref(),
            "MINERU_API_RECORD_CAP" => None,
            "MINERU_API_FILE_CAP" => None,
            "MINERU_API_BODY_CAP" => None,
            "MINERU_API_TEXT_CAP" => None,
            "MINERU_API_TEXT_TOTAL_CAP" => None,
            "MINERU_API_FORM_FIELDS_CAP" => None,
            _ => return None,
        };
        flag.map(OsString::from)
    };
    let mut service = service::parse_service_overrides(&|name| {
        if local_backend && local_vlm_environment_name(name) {
            None
        } else {
            value(name)
        }
    })?;
    if !local_backend {
        service.vlm_text_before_image = cli.vlm_text_before_image;
        service.vlm_allow_truncated_content = cli.vlm_allow_truncated_content;
        service.vlm_allow_remote_images = cli.vlm_allow_remote_images;
        service.vlm_allow_private_remote_images = cli.vlm_allow_private_remote_images;
    }
    Ok(service)
}
