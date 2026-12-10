use super::constants::{
    OFFICE_ACTIVE_PROCESS_ENV, OFFICE_ADDRESS_SPACE_ENV, OFFICE_CPU_ENV, OFFICE_INPUT_ENV,
    OFFICE_JOB_MEMORY_ENV, OFFICE_JOB_TIME_ENV, OFFICE_NOFILE_ENV, OFFICE_OUTPUT_ENV,
    OFFICE_PROCESS_MEMORY_ENV, OFFICE_PROCESS_TIME_ENV, OFFICE_STDERR_ENV, OFFICE_WALL_ENV,
};
use crate::command::env::{
    positive_seconds, positive_u32, positive_u64, positive_usize, strict_bool,
};
use std::{ffi::OsString, time::Duration};

// ---------------------------------------------------------------------------
// Typed overrides and resolved policy
// ---------------------------------------------------------------------------

/// Typed, crate-private CLI/environment override set for service/ingestion policy.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServiceOverrides {
    // Local VLM transport booleans (strict; rejected in remote mode).
    pub vlm_text_before_image: Option<bool>,
    pub vlm_allow_truncated_content: Option<bool>,
    pub vlm_allow_remote_images: Option<bool>,
    pub vlm_allow_private_remote_images: Option<bool>,
    // Remote API task concurrency and timing.
    pub api_max_concurrent_requests: Option<usize>,
    pub task_result_timeout: Option<Duration>,
    pub task_download_timeout: Option<Duration>,
    pub api_connect_timeout: Option<Duration>,
    pub api_acquisition_timeout: Option<Duration>,
    pub api_send_timeout: Option<Duration>,
    pub api_poll_interval: Option<Duration>,
    // Result archive and ZIP-scan capacity.
    pub archive_max_entries: Option<u64>,
    pub archive_max_ratio: Option<u64>,
    pub zip_central_cap: Option<u64>,
    pub zip_name_cap: Option<usize>,
    pub zip_depth_cap: Option<usize>,
    pub zip_total_name_cap: Option<u64>,
    pub zip_total_component_cap: Option<u64>,
    // OOXML preflight capacity.
    pub ooxml_archive_bytes: Option<u64>,
    pub ooxml_expanded_bytes: Option<u64>,
    pub ooxml_xml_entry_bytes: Option<u64>,
    pub ooxml_xml_total_bytes: Option<u64>,
    pub ooxml_ratio: Option<u64>,
    pub ooxml_xml_depth: Option<usize>,
    pub ooxml_xml_events: Option<usize>,
    pub ooxml_xml_attributes: Option<usize>,
    pub ooxml_xml_namespaces: Option<usize>,
    // Office helper resource policy (parent-enforced and child-environment).
    pub office_input_bytes: Option<usize>,
    pub office_output_bytes: Option<usize>,
    pub office_stderr_bytes: Option<usize>,
    pub office_wall_seconds: Option<u64>,
    pub office_cpu_seconds: Option<u64>,
    pub office_nofile: Option<u64>,
    pub office_address_space_bytes: Option<u64>,
    pub office_active_process_limit: Option<u32>,
    pub office_process_memory_bytes: Option<u64>,
    pub office_job_memory_bytes: Option<u64>,
    pub office_process_time_seconds: Option<u64>,
    pub office_job_time_seconds: Option<u64>,
    // Task-service lifecycle and request caps (owned by the `mineru-api` CLI).
    pub task_retention: Option<Duration>,
    pub task_cleanup_interval: Option<Duration>,
    pub server_record_cap: Option<usize>,
    pub server_file_cap: Option<u64>,
    pub server_body_cap: Option<usize>,
    pub server_text_cap: Option<usize>,
    pub server_text_total_cap: Option<usize>,
    pub server_form_fields_cap: Option<usize>,
}

pub(super) fn merge(base: &ServiceOverrides, cli: &ServiceOverrides) -> ServiceOverrides {
    fn pick<T: Clone>(base: &Option<T>, cli: &Option<T>) -> Option<T> {
        cli.clone().or_else(|| base.clone())
    }
    ServiceOverrides {
        vlm_text_before_image: pick(&base.vlm_text_before_image, &cli.vlm_text_before_image),
        vlm_allow_truncated_content: pick(
            &base.vlm_allow_truncated_content,
            &cli.vlm_allow_truncated_content,
        ),
        vlm_allow_remote_images: pick(&base.vlm_allow_remote_images, &cli.vlm_allow_remote_images),
        vlm_allow_private_remote_images: pick(
            &base.vlm_allow_private_remote_images,
            &cli.vlm_allow_private_remote_images,
        ),
        api_max_concurrent_requests: pick(
            &base.api_max_concurrent_requests,
            &cli.api_max_concurrent_requests,
        ),
        task_result_timeout: pick(&base.task_result_timeout, &cli.task_result_timeout),
        task_download_timeout: pick(&base.task_download_timeout, &cli.task_download_timeout),
        api_connect_timeout: pick(&base.api_connect_timeout, &cli.api_connect_timeout),
        api_acquisition_timeout: pick(&base.api_acquisition_timeout, &cli.api_acquisition_timeout),
        api_send_timeout: pick(&base.api_send_timeout, &cli.api_send_timeout),
        api_poll_interval: pick(&base.api_poll_interval, &cli.api_poll_interval),
        task_retention: pick(&base.task_retention, &cli.task_retention),
        task_cleanup_interval: pick(&base.task_cleanup_interval, &cli.task_cleanup_interval),
        archive_max_entries: pick(&base.archive_max_entries, &cli.archive_max_entries),
        archive_max_ratio: pick(&base.archive_max_ratio, &cli.archive_max_ratio),
        zip_central_cap: pick(&base.zip_central_cap, &cli.zip_central_cap),
        zip_name_cap: pick(&base.zip_name_cap, &cli.zip_name_cap),
        zip_depth_cap: pick(&base.zip_depth_cap, &cli.zip_depth_cap),
        zip_total_name_cap: pick(&base.zip_total_name_cap, &cli.zip_total_name_cap),
        zip_total_component_cap: pick(&base.zip_total_component_cap, &cli.zip_total_component_cap),
        ooxml_archive_bytes: pick(&base.ooxml_archive_bytes, &cli.ooxml_archive_bytes),
        ooxml_expanded_bytes: pick(&base.ooxml_expanded_bytes, &cli.ooxml_expanded_bytes),
        ooxml_xml_entry_bytes: pick(&base.ooxml_xml_entry_bytes, &cli.ooxml_xml_entry_bytes),
        ooxml_xml_total_bytes: pick(&base.ooxml_xml_total_bytes, &cli.ooxml_xml_total_bytes),
        ooxml_ratio: pick(&base.ooxml_ratio, &cli.ooxml_ratio),
        ooxml_xml_depth: pick(&base.ooxml_xml_depth, &cli.ooxml_xml_depth),
        ooxml_xml_events: pick(&base.ooxml_xml_events, &cli.ooxml_xml_events),
        ooxml_xml_attributes: pick(&base.ooxml_xml_attributes, &cli.ooxml_xml_attributes),
        ooxml_xml_namespaces: pick(&base.ooxml_xml_namespaces, &cli.ooxml_xml_namespaces),
        office_input_bytes: pick(&base.office_input_bytes, &cli.office_input_bytes),
        office_output_bytes: pick(&base.office_output_bytes, &cli.office_output_bytes),
        office_stderr_bytes: pick(&base.office_stderr_bytes, &cli.office_stderr_bytes),
        office_wall_seconds: pick(&base.office_wall_seconds, &cli.office_wall_seconds),
        office_cpu_seconds: pick(&base.office_cpu_seconds, &cli.office_cpu_seconds),
        office_nofile: pick(&base.office_nofile, &cli.office_nofile),
        office_address_space_bytes: pick(
            &base.office_address_space_bytes,
            &cli.office_address_space_bytes,
        ),
        office_active_process_limit: pick(
            &base.office_active_process_limit,
            &cli.office_active_process_limit,
        ),
        office_process_memory_bytes: pick(
            &base.office_process_memory_bytes,
            &cli.office_process_memory_bytes,
        ),
        office_job_memory_bytes: pick(&base.office_job_memory_bytes, &cli.office_job_memory_bytes),
        office_process_time_seconds: pick(
            &base.office_process_time_seconds,
            &cli.office_process_time_seconds,
        ),
        office_job_time_seconds: pick(&base.office_job_time_seconds, &cli.office_job_time_seconds),
        server_record_cap: pick(&base.server_record_cap, &cli.server_record_cap),
        server_file_cap: pick(&base.server_file_cap, &cli.server_file_cap),
        server_body_cap: pick(&base.server_body_cap, &cli.server_body_cap),
        server_text_cap: pick(&base.server_text_cap, &cli.server_text_cap),
        server_text_total_cap: pick(&base.server_text_total_cap, &cli.server_text_total_cap),
        server_form_fields_cap: pick(&base.server_form_fields_cap, &cli.server_form_fields_cap),
    }
}

/// Strictly parses the frozen service environment into typed overrides.
pub fn parse_service_overrides(
    lookup: &impl Fn(&str) -> Option<OsString>,
) -> Result<ServiceOverrides, String> {
    Ok(ServiceOverrides {
        vlm_text_before_image: strict_bool(
            lookup("MINERU_VLM_TEXT_BEFORE_IMAGE"),
            "MINERU_VLM_TEXT_BEFORE_IMAGE",
        )?,
        vlm_allow_truncated_content: strict_bool(
            lookup("MINERU_VLM_ALLOW_TRUNCATED_CONTENT"),
            "MINERU_VLM_ALLOW_TRUNCATED_CONTENT",
        )?,
        vlm_allow_remote_images: strict_bool(
            lookup("MINERU_VLM_ALLOW_REMOTE_IMAGES"),
            "MINERU_VLM_ALLOW_REMOTE_IMAGES",
        )?,
        vlm_allow_private_remote_images: strict_bool(
            lookup("MINERU_VLM_ALLOW_PRIVATE_REMOTE_IMAGES"),
            "MINERU_VLM_ALLOW_PRIVATE_REMOTE_IMAGES",
        )?,
        api_max_concurrent_requests: positive_usize(
            lookup("MINERU_API_MAX_CONCURRENT_REQUESTS"),
            "MINERU_API_MAX_CONCURRENT_REQUESTS",
        )?,
        task_result_timeout: positive_seconds(
            lookup("MINERU_TASK_RESULT_TIMEOUT_SECONDS"),
            "MINERU_TASK_RESULT_TIMEOUT_SECONDS",
        )?,
        task_download_timeout: positive_seconds(
            lookup("MINERU_TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS"),
            "MINERU_TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS",
        )?,
        task_retention: positive_seconds(
            lookup("MINERU_API_TASK_RETENTION_SECONDS"),
            "MINERU_API_TASK_RETENTION_SECONDS",
        )?,
        task_cleanup_interval: positive_seconds(
            lookup("MINERU_API_TASK_CLEANUP_INTERVAL_SECONDS"),
            "MINERU_API_TASK_CLEANUP_INTERVAL_SECONDS",
        )?,
        api_connect_timeout: positive_seconds(
            lookup("MINERU_API_CONNECT_TIMEOUT_SECONDS"),
            "MINERU_API_CONNECT_TIMEOUT_SECONDS",
        )?,
        api_acquisition_timeout: positive_seconds(
            lookup("MINERU_API_ACQUISITION_TIMEOUT_SECONDS"),
            "MINERU_API_ACQUISITION_TIMEOUT_SECONDS",
        )?,
        api_send_timeout: positive_seconds(
            lookup("MINERU_API_SEND_TIMEOUT_SECONDS"),
            "MINERU_API_SEND_TIMEOUT_SECONDS",
        )?,
        api_poll_interval: positive_seconds(
            lookup("MINERU_API_POLL_INTERVAL_SECONDS"),
            "MINERU_API_POLL_INTERVAL_SECONDS",
        )?,
        archive_max_entries: positive_u64(
            lookup("MINERU_ARCHIVE_MAX_ENTRIES"),
            "MINERU_ARCHIVE_MAX_ENTRIES",
        )?,
        archive_max_ratio: positive_u64(
            lookup("MINERU_ARCHIVE_MAX_RATIO"),
            "MINERU_ARCHIVE_MAX_RATIO",
        )?,
        zip_central_cap: positive_u64(
            lookup("MINERU_ZIP_SCAN_CENTRAL_CAP"),
            "MINERU_ZIP_SCAN_CENTRAL_CAP",
        )?,
        zip_name_cap: positive_usize(
            lookup("MINERU_ZIP_SCAN_NAME_CAP"),
            "MINERU_ZIP_SCAN_NAME_CAP",
        )?,
        zip_depth_cap: positive_usize(
            lookup("MINERU_ZIP_SCAN_DEPTH_CAP"),
            "MINERU_ZIP_SCAN_DEPTH_CAP",
        )?,
        zip_total_name_cap: positive_u64(
            lookup("MINERU_ZIP_SCAN_TOTAL_NAME_CAP"),
            "MINERU_ZIP_SCAN_TOTAL_NAME_CAP",
        )?,
        zip_total_component_cap: positive_u64(
            lookup("MINERU_ZIP_SCAN_TOTAL_COMPONENT_CAP"),
            "MINERU_ZIP_SCAN_TOTAL_COMPONENT_CAP",
        )?,
        ooxml_archive_bytes: positive_u64(
            lookup("MINERU_OOXML_ARCHIVE_BYTES"),
            "MINERU_OOXML_ARCHIVE_BYTES",
        )?,
        ooxml_expanded_bytes: positive_u64(
            lookup("MINERU_OOXML_EXPANDED_BYTES"),
            "MINERU_OOXML_EXPANDED_BYTES",
        )?,
        ooxml_xml_entry_bytes: positive_u64(
            lookup("MINERU_OOXML_XML_ENTRY_BYTES"),
            "MINERU_OOXML_XML_ENTRY_BYTES",
        )?,
        ooxml_xml_total_bytes: positive_u64(
            lookup("MINERU_OOXML_XML_TOTAL_BYTES"),
            "MINERU_OOXML_XML_TOTAL_BYTES",
        )?,
        ooxml_ratio: positive_u64(lookup("MINERU_OOXML_RATIO"), "MINERU_OOXML_RATIO")?,
        ooxml_xml_depth: positive_usize(
            lookup("MINERU_OOXML_XML_DEPTH"),
            "MINERU_OOXML_XML_DEPTH",
        )?,
        ooxml_xml_events: positive_usize(
            lookup("MINERU_OOXML_XML_EVENTS"),
            "MINERU_OOXML_XML_EVENTS",
        )?,
        ooxml_xml_attributes: positive_usize(
            lookup("MINERU_OOXML_XML_ATTRIBUTES"),
            "MINERU_OOXML_XML_ATTRIBUTES",
        )?,
        ooxml_xml_namespaces: positive_usize(
            lookup("MINERU_OOXML_XML_NAMESPACES"),
            "MINERU_OOXML_XML_NAMESPACES",
        )?,
        office_input_bytes: positive_usize(lookup(OFFICE_INPUT_ENV), OFFICE_INPUT_ENV)?,
        office_output_bytes: positive_usize(lookup(OFFICE_OUTPUT_ENV), OFFICE_OUTPUT_ENV)?,
        office_stderr_bytes: positive_usize(lookup(OFFICE_STDERR_ENV), OFFICE_STDERR_ENV)?,
        office_wall_seconds: positive_u64(lookup(OFFICE_WALL_ENV), OFFICE_WALL_ENV)?,
        office_cpu_seconds: positive_u64(lookup(OFFICE_CPU_ENV), OFFICE_CPU_ENV)?,
        office_nofile: positive_u64(lookup(OFFICE_NOFILE_ENV), OFFICE_NOFILE_ENV)?,
        office_address_space_bytes: positive_u64(
            lookup(OFFICE_ADDRESS_SPACE_ENV),
            OFFICE_ADDRESS_SPACE_ENV,
        )?,
        office_active_process_limit: positive_u32(
            lookup(OFFICE_ACTIVE_PROCESS_ENV),
            OFFICE_ACTIVE_PROCESS_ENV,
        )?,
        office_process_memory_bytes: positive_u64(
            lookup(OFFICE_PROCESS_MEMORY_ENV),
            OFFICE_PROCESS_MEMORY_ENV,
        )?,
        office_job_memory_bytes: positive_u64(
            lookup(OFFICE_JOB_MEMORY_ENV),
            OFFICE_JOB_MEMORY_ENV,
        )?,
        office_process_time_seconds: positive_u64(
            lookup(OFFICE_PROCESS_TIME_ENV),
            OFFICE_PROCESS_TIME_ENV,
        )?,
        office_job_time_seconds: positive_u64(lookup(OFFICE_JOB_TIME_ENV), OFFICE_JOB_TIME_ENV)?,
        server_record_cap: positive_usize(
            lookup("MINERU_API_RECORD_CAP"),
            "MINERU_API_RECORD_CAP",
        )?,
        server_file_cap: positive_u64(lookup("MINERU_API_FILE_CAP"), "MINERU_API_FILE_CAP")?,
        server_body_cap: positive_usize(lookup("MINERU_API_BODY_CAP"), "MINERU_API_BODY_CAP")?,
        server_text_cap: positive_usize(lookup("MINERU_API_TEXT_CAP"), "MINERU_API_TEXT_CAP")?,
        server_text_total_cap: positive_usize(
            lookup("MINERU_API_TEXT_TOTAL_CAP"),
            "MINERU_API_TEXT_TOTAL_CAP",
        )?,
        server_form_fields_cap: positive_usize(
            lookup("MINERU_API_FORM_FIELDS_CAP"),
            "MINERU_API_FORM_FIELDS_CAP",
        )?,
    })
}
