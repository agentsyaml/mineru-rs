use super::lookup_map;
use crate::command::service::*;
use std::{ffi::OsString, time::Duration};

fn all_names() -> Vec<&'static str> {
    vec![
        "MINERU_VLM_TEXT_BEFORE_IMAGE",
        "MINERU_VLM_ALLOW_TRUNCATED_CONTENT",
        "MINERU_VLM_ALLOW_REMOTE_IMAGES",
        "MINERU_VLM_ALLOW_PRIVATE_REMOTE_IMAGES",
        "MINERU_API_MAX_CONCURRENT_REQUESTS",
        "MINERU_TASK_RESULT_TIMEOUT_SECONDS",
        "MINERU_TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS",
        "MINERU_API_CONNECT_TIMEOUT_SECONDS",
        "MINERU_API_ACQUISITION_TIMEOUT_SECONDS",
        "MINERU_API_SEND_TIMEOUT_SECONDS",
        "MINERU_API_POLL_INTERVAL_SECONDS",
        "MINERU_API_TASK_RETENTION_SECONDS",
        "MINERU_API_TASK_CLEANUP_INTERVAL_SECONDS",
        "MINERU_ARCHIVE_MAX_ENTRIES",
        "MINERU_ARCHIVE_MAX_RATIO",
        "MINERU_ZIP_SCAN_CENTRAL_CAP",
        "MINERU_ZIP_SCAN_NAME_CAP",
        "MINERU_ZIP_SCAN_DEPTH_CAP",
        "MINERU_ZIP_SCAN_TOTAL_NAME_CAP",
        "MINERU_ZIP_SCAN_TOTAL_COMPONENT_CAP",
        "MINERU_OOXML_ARCHIVE_BYTES",
        "MINERU_OOXML_EXPANDED_BYTES",
        "MINERU_OOXML_XML_ENTRY_BYTES",
        "MINERU_OOXML_XML_TOTAL_BYTES",
        "MINERU_OOXML_RATIO",
        "MINERU_OOXML_XML_DEPTH",
        "MINERU_OOXML_XML_EVENTS",
        "MINERU_OOXML_XML_ATTRIBUTES",
        "MINERU_OOXML_XML_NAMESPACES",
        OFFICE_INPUT_ENV,
        OFFICE_OUTPUT_ENV,
        OFFICE_STDERR_ENV,
        OFFICE_WALL_ENV,
        OFFICE_CPU_ENV,
        OFFICE_NOFILE_ENV,
        OFFICE_ADDRESS_SPACE_ENV,
        OFFICE_ACTIVE_PROCESS_ENV,
        OFFICE_PROCESS_MEMORY_ENV,
        OFFICE_JOB_MEMORY_ENV,
        OFFICE_PROCESS_TIME_ENV,
        OFFICE_JOB_TIME_ENV,
        "MINERU_API_RECORD_CAP",
        "MINERU_API_FILE_CAP",
        "MINERU_API_BODY_CAP",
        "MINERU_API_TEXT_CAP",
        "MINERU_API_TEXT_TOTAL_CAP",
        "MINERU_API_FORM_FIELDS_CAP",
    ]
}

#[test]
fn parse_service_overrides_is_strict_about_boundaries() {
    let values = [
        ("MINERU_API_MAX_CONCURRENT_REQUESTS", "17"),
        ("MINERU_TASK_RESULT_TIMEOUT_SECONDS", "1800"),
        ("MINERU_TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS", "300"),
        ("MINERU_API_CONNECT_TIMEOUT_SECONDS", "5"),
        ("MINERU_API_ACQUISITION_TIMEOUT_SECONDS", "30"),
        ("MINERU_API_SEND_TIMEOUT_SECONDS", "120"),
        ("MINERU_API_POLL_INTERVAL_SECONDS", "2"),
        ("MINERU_API_TASK_RETENTION_SECONDS", "100"),
        ("MINERU_API_TASK_CLEANUP_INTERVAL_SECONDS", "200"),
        ("MINERU_ARCHIVE_MAX_ENTRIES", "7"),
        ("MINERU_ARCHIVE_MAX_RATIO", "11"),
        ("MINERU_ZIP_SCAN_CENTRAL_CAP", "13"),
        ("MINERU_ZIP_SCAN_NAME_CAP", "17"),
        ("MINERU_ZIP_SCAN_DEPTH_CAP", "19"),
        ("MINERU_ZIP_SCAN_TOTAL_NAME_CAP", "23"),
        ("MINERU_ZIP_SCAN_TOTAL_COMPONENT_CAP", "29"),
        ("MINERU_OOXML_ARCHIVE_BYTES", "31"),
        ("MINERU_OOXML_EXPANDED_BYTES", "37"),
        ("MINERU_OOXML_XML_ENTRY_BYTES", "41"),
        ("MINERU_OOXML_XML_TOTAL_BYTES", "43"),
        ("MINERU_OOXML_RATIO", "47"),
        ("MINERU_OOXML_XML_DEPTH", "53"),
        ("MINERU_OOXML_XML_EVENTS", "59"),
        ("MINERU_OOXML_XML_ATTRIBUTES", "61"),
        ("MINERU_OOXML_XML_NAMESPACES", "67"),
        (OFFICE_INPUT_ENV, "71"),
        (OFFICE_OUTPUT_ENV, "73"),
        (OFFICE_STDERR_ENV, "79"),
        (OFFICE_WALL_ENV, "83"),
        (OFFICE_CPU_ENV, "89"),
        (OFFICE_NOFILE_ENV, "97"),
        (OFFICE_ADDRESS_SPACE_ENV, "101"),
        (OFFICE_ACTIVE_PROCESS_ENV, "103"),
        (OFFICE_PROCESS_MEMORY_ENV, "107"),
        (OFFICE_JOB_MEMORY_ENV, "109"),
        (OFFICE_PROCESS_TIME_ENV, "113"),
        (OFFICE_JOB_TIME_ENV, "127"),
        ("MINERU_API_RECORD_CAP", "131"),
        ("MINERU_API_FILE_CAP", "137"),
        ("MINERU_API_BODY_CAP", "139"),
        ("MINERU_API_TEXT_CAP", "149"),
        ("MINERU_API_TEXT_TOTAL_CAP", "151"),
        ("MINERU_API_FORM_FIELDS_CAP", "157"),
    ];
    let overrides = parse_service_overrides(&lookup_map(&values)).unwrap();
    assert_eq!(overrides.api_max_concurrent_requests, Some(17));
    assert_eq!(
        overrides.task_result_timeout,
        Some(Duration::from_secs(1800))
    );
    assert_eq!(
        overrides.task_download_timeout,
        Some(Duration::from_secs(300))
    );
    assert_eq!(overrides.archive_max_entries, Some(7));
    assert_eq!(overrides.zip_depth_cap, Some(19));
    assert_eq!(overrides.ooxml_xml_namespaces, Some(67));
    assert_eq!(overrides.office_wall_seconds, Some(83));
    assert_eq!(overrides.office_active_process_limit, Some(103));
    assert_eq!(overrides.server_record_cap, Some(131));
    assert_eq!(overrides.server_form_fields_cap, Some(157));
}

#[test]
fn parse_service_overrides_rejects_malformed_and_non_finite_values() {
    for (name, value) in [
        ("MINERU_API_MAX_CONCURRENT_REQUESTS", "0"),
        ("MINERU_TASK_RESULT_TIMEOUT_SECONDS", "0"),
        ("MINERU_TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS", "-1"),
        ("MINERU_API_CONNECT_TIMEOUT_SECONDS", "bad"),
        ("MINERU_API_ACQUISITION_TIMEOUT_SECONDS", "1.5"),
        ("MINERU_API_SEND_TIMEOUT_SECONDS", "1e3"),
        ("MINERU_API_POLL_INTERVAL_SECONDS", ""),
        ("MINERU_API_TASK_RETENTION_SECONDS", "0"),
        ("MINERU_API_TASK_CLEANUP_INTERVAL_SECONDS", "0"),
        ("MINERU_ARCHIVE_MAX_ENTRIES", "0"),
        ("MINERU_ARCHIVE_MAX_RATIO", "-0"),
        ("MINERU_ZIP_SCAN_CENTRAL_CAP", "+5"),
        ("MINERU_ZIP_SCAN_NAME_CAP", "1__0"),
        ("MINERU_ZIP_SCAN_DEPTH_CAP", "text"),
        ("MINERU_ZIP_SCAN_TOTAL_NAME_CAP", "0"),
        (
            "MINERU_ZIP_SCAN_TOTAL_COMPONENT_CAP",
            "18446744073709551616",
        ),
        ("MINERU_OOXML_ARCHIVE_BYTES", "0"),
        ("MINERU_OOXML_EXPANDED_BYTES", "  "),
        ("MINERU_OOXML_XML_ENTRY_BYTES", "0"),
        ("MINERU_OOXML_XML_TOTAL_BYTES", "0"),
        ("MINERU_OOXML_RATIO", "0"),
        ("MINERU_OOXML_XML_DEPTH", "0"),
        ("MINERU_OOXML_XML_EVENTS", "0"),
        ("MINERU_OOXML_XML_ATTRIBUTES", "0"),
        ("MINERU_OOXML_XML_NAMESPACES", "0"),
        (OFFICE_INPUT_ENV, "0"),
        (OFFICE_OUTPUT_ENV, "0"),
        (OFFICE_STDERR_ENV, "0"),
        (OFFICE_WALL_ENV, "0"),
        (OFFICE_CPU_ENV, "0"),
        (OFFICE_NOFILE_ENV, "0"),
        (OFFICE_ADDRESS_SPACE_ENV, "0"),
        (OFFICE_ACTIVE_PROCESS_ENV, "0"),
        (OFFICE_ACTIVE_PROCESS_ENV, "4294967296"),
        (OFFICE_PROCESS_MEMORY_ENV, "0"),
        (OFFICE_JOB_MEMORY_ENV, "0"),
        (OFFICE_PROCESS_TIME_ENV, "0"),
        (OFFICE_JOB_TIME_ENV, "0"),
        ("MINERU_API_RECORD_CAP", "0"),
        ("MINERU_API_FILE_CAP", "0"),
        ("MINERU_API_BODY_CAP", "0"),
        ("MINERU_API_TEXT_CAP", "0"),
        ("MINERU_API_TEXT_TOTAL_CAP", "0"),
        ("MINERU_API_FORM_FIELDS_CAP", "0"),
    ] {
        let entry = [(name, value)];
        assert!(
            parse_service_overrides(&lookup_map(&entry)).is_err(),
            "{name}={value} must be rejected"
        );
    }
}

#[cfg(unix)]
#[test]
fn parse_service_overrides_rejects_non_utf8() {
    use std::os::unix::ffi::OsStringExt;
    for name in [
        "MINERU_ARCHIVE_MAX_ENTRIES",
        OFFICE_CPU_ENV,
        "MINERU_API_RECORD_CAP",
    ] {
        let lookup = |candidate: &str| (candidate == name).then(|| OsString::from_vec(vec![0xff]));
        assert!(parse_service_overrides(&lookup).is_err(), "{name}");
    }
}
#[test]
fn parse_only_reads_known_names() {
    let names = std::cell::RefCell::new(HashSet::new());
    parse_service_overrides(&|name| {
        assert!(all_names().contains(&name), "unexpected env name {name}");
        names.borrow_mut().insert(name.to_owned());
        None
    })
    .unwrap();
    assert_eq!(names.borrow().len(), all_names().len());
}

use std::collections::HashSet;
