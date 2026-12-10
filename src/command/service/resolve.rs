use super::ServiceOverrides;
use super::config::{merge, parse_service_overrides};
use super::office::OfficeLimits;
use super::ooxml::OoxmlLimits;
use super::server::ServerLimits;
use crate::mineru_api::archive::ArchiveLimits;
use crate::mineru_api::zip_scan::ScanLimits;
use std::{ffi::OsString, time::Duration};

/// Fully resolved Phase-1B policy snapshot, frozen once per parent CLI startup.
#[derive(Clone, Debug)]
pub struct ResolvedService {
    pub vlm_text_before_image: bool,
    pub vlm_allow_truncated_content: bool,
    pub vlm_allow_remote_images: bool,
    pub vlm_allow_private_remote_images: bool,
    pub remote_concurrency: usize,
    pub task_result_timeout: Duration,
    pub task_download_timeout: Duration,
    pub api_connect_timeout: Duration,
    pub api_acquisition_timeout: Duration,
    pub api_send_timeout: Duration,
    pub api_poll_interval: Duration,
    pub task_retention: Duration,
    pub task_cleanup_interval: Duration,
    pub archive: ArchiveLimits,
    pub scan: ScanLimits,
    pub ooxml: OoxmlLimits,
    pub office: OfficeLimits,
    pub server: ServerLimits,
}

/// Resolves Phase-1B policy with precedence compiled default -> frozen environment -> explicit CLI.
pub fn resolve_service(
    environment: &impl Fn(&str) -> Option<OsString>,
    cli: &ServiceOverrides,
    document_limits: crate::DocumentLimitPolicy,
) -> Result<ResolvedService, String> {
    let env = parse_service_overrides(environment)?;
    let merged = merge(&env, cli);

    let remote_concurrency = merged.api_max_concurrent_requests.unwrap_or(3);
    if remote_concurrency == 0 || remote_concurrency > tokio::sync::Semaphore::MAX_PERMITS {
        return Err(
            "MINERU_API_MAX_CONCURRENT_REQUESTS must be positive and at most the tokio semaphore capacity"
                .into(),
        );
    }
    let task_result_timeout = merged
        .task_result_timeout
        .unwrap_or_else(|| Duration::from_secs(3600));
    let task_download_timeout = merged
        .task_download_timeout
        .unwrap_or_else(|| Duration::from_secs(600));
    let api_connect_timeout = merged
        .api_connect_timeout
        .unwrap_or_else(|| Duration::from_secs(10));
    let api_acquisition_timeout = merged
        .api_acquisition_timeout
        .unwrap_or_else(|| Duration::from_secs(60));
    let api_send_timeout = merged
        .api_send_timeout
        .unwrap_or_else(|| Duration::from_secs(300));
    let api_poll_interval = merged
        .api_poll_interval
        .unwrap_or_else(|| Duration::from_secs(1));
    let task_retention = merged
        .task_retention
        .unwrap_or_else(|| Duration::from_secs(24 * 60 * 60));
    let task_cleanup_interval = merged
        .task_cleanup_interval
        .unwrap_or_else(|| Duration::from_secs(300));
    if task_result_timeout.is_zero() || task_download_timeout.is_zero() {
        return Err("task timing must be positive".into());
    }
    if task_retention.is_zero() || task_cleanup_interval.is_zero() {
        return Err("task lifecycle timing must be positive".into());
    }

    let scan = scan_limits(&merged)?;
    let ooxml_defaults = OoxmlLimits::default_resolved();
    let ooxml = OoxmlLimits {
        archive_bytes: merged
            .ooxml_archive_bytes
            .unwrap_or(ooxml_defaults.archive_bytes),
        expanded_bytes: merged
            .ooxml_expanded_bytes
            .unwrap_or(ooxml_defaults.expanded_bytes),
        xml_entry_bytes: merged
            .ooxml_xml_entry_bytes
            .unwrap_or(ooxml_defaults.xml_entry_bytes),
        xml_total_bytes: merged
            .ooxml_xml_total_bytes
            .unwrap_or(ooxml_defaults.xml_total_bytes),
        ratio: merged.ooxml_ratio.unwrap_or(ooxml_defaults.ratio),
        xml_depth: merged.ooxml_xml_depth.unwrap_or(ooxml_defaults.xml_depth),
        xml_events: merged.ooxml_xml_events.unwrap_or(ooxml_defaults.xml_events),
        xml_attributes: merged
            .ooxml_xml_attributes
            .unwrap_or(ooxml_defaults.xml_attributes),
        xml_namespaces: merged
            .ooxml_xml_namespaces
            .unwrap_or(ooxml_defaults.xml_namespaces),
        scan,
    }
    .validate()?;

    let archive = archive_limits(document_limits, &merged, scan)?;
    let office_defaults = OfficeLimits::default();
    let office = OfficeLimits {
        input_bytes: merged
            .office_input_bytes
            .unwrap_or(office_defaults.input_bytes),
        output_bytes: merged
            .office_output_bytes
            .unwrap_or(office_defaults.output_bytes),
        stderr_bytes: merged
            .office_stderr_bytes
            .unwrap_or(office_defaults.stderr_bytes),
        wall: Duration::from_secs(
            merged
                .office_wall_seconds
                .unwrap_or(office_defaults.wall.as_secs()),
        ),
        cpu_seconds: merged
            .office_cpu_seconds
            .unwrap_or(office_defaults.cpu_seconds),
        nofile: merged.office_nofile.unwrap_or(office_defaults.nofile),
        address_space_bytes: merged
            .office_address_space_bytes
            .unwrap_or(office_defaults.address_space_bytes),
        active_process_limit: merged
            .office_active_process_limit
            .unwrap_or(office_defaults.active_process_limit),
        process_memory_bytes: merged
            .office_process_memory_bytes
            .unwrap_or(office_defaults.process_memory_bytes),
        job_memory_bytes: merged
            .office_job_memory_bytes
            .unwrap_or(office_defaults.job_memory_bytes),
        process_time_seconds: merged
            .office_process_time_seconds
            .unwrap_or(office_defaults.process_time_seconds),
        job_time_seconds: merged
            .office_job_time_seconds
            .unwrap_or(office_defaults.job_time_seconds),
    }
    .validate()?;

    Ok(ResolvedService {
        vlm_text_before_image: merged.vlm_text_before_image.unwrap_or(false),
        vlm_allow_truncated_content: merged.vlm_allow_truncated_content.unwrap_or(false),
        vlm_allow_remote_images: merged.vlm_allow_remote_images.unwrap_or(false),
        vlm_allow_private_remote_images: merged.vlm_allow_private_remote_images.unwrap_or(false),
        remote_concurrency,
        task_result_timeout,
        task_download_timeout,
        api_connect_timeout,
        api_acquisition_timeout,
        api_send_timeout,
        api_poll_interval,
        task_retention,
        task_cleanup_interval,
        archive,
        scan,
        ooxml,
        office,
        server: ServerLimits::resolve(environment, &merged)?,
    })
}

fn archive_limits(
    policy: crate::DocumentLimitPolicy,
    merged: &ServiceOverrides,
    scan: ScanLimits,
) -> Result<ArchiveLimits, String> {
    let defaults = ArchiveLimits::default();
    let entries = merged.archive_max_entries.unwrap_or(defaults.max_entries);
    let ratio = merged.archive_max_ratio.unwrap_or(defaults.max_ratio);
    ArchiveLimits::from_document_limits_with_operator(policy, entries, ratio, scan)
}

fn scan_limits(merged: &ServiceOverrides) -> Result<ScanLimits, String> {
    let defaults = ArchiveLimits::default().scan;
    ScanLimits::from_resolved(
        merged.archive_max_entries.unwrap_or(defaults.max_entries),
        merged.zip_central_cap.unwrap_or(defaults.central_cap),
        merged.zip_name_cap.unwrap_or(defaults.name_cap),
        merged.zip_depth_cap.unwrap_or(defaults.depth_cap),
        merged.zip_total_name_cap.unwrap_or(defaults.total_name_cap),
        merged
            .zip_total_component_cap
            .unwrap_or(defaults.total_component_cap),
    )
}
