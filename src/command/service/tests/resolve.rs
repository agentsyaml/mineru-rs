use super::lookup_map;
use crate::command::service::*;
use crate::mineru_api::zip_scan::ScanLimits;
use std::time::Duration;

fn render(resolved: &ResolvedService, name: &str) -> String {
    match name {
        "MINERU_API_MAX_CONCURRENT_REQUESTS" => resolved.remote_concurrency.to_string(),
        "MINERU_TASK_RESULT_TIMEOUT_SECONDS" => resolved.task_result_timeout.as_secs().to_string(),
        "MINERU_TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS" => {
            resolved.task_download_timeout.as_secs().to_string()
        }
        "MINERU_API_CONNECT_TIMEOUT_SECONDS" => resolved.api_connect_timeout.as_secs().to_string(),
        "MINERU_API_ACQUISITION_TIMEOUT_SECONDS" => {
            resolved.api_acquisition_timeout.as_secs().to_string()
        }
        "MINERU_API_SEND_TIMEOUT_SECONDS" => resolved.api_send_timeout.as_secs().to_string(),
        "MINERU_API_POLL_INTERVAL_SECONDS" => resolved.api_poll_interval.as_secs().to_string(),
        "MINERU_API_TASK_RETENTION_SECONDS" => resolved.task_retention.as_secs().to_string(),
        "MINERU_API_TASK_CLEANUP_INTERVAL_SECONDS" => {
            resolved.task_cleanup_interval.as_secs().to_string()
        }
        "MINERU_ARCHIVE_MAX_ENTRIES" => resolved.archive.max_entries.to_string(),
        "MINERU_ARCHIVE_MAX_RATIO" => resolved.archive.max_ratio.to_string(),
        "MINERU_ZIP_SCAN_CENTRAL_CAP" => resolved.scan.central_cap.to_string(),
        "MINERU_ZIP_SCAN_NAME_CAP" => resolved.scan.name_cap.to_string(),
        "MINERU_ZIP_SCAN_DEPTH_CAP" => resolved.scan.depth_cap.to_string(),
        "MINERU_ZIP_SCAN_TOTAL_NAME_CAP" => resolved.scan.total_name_cap.to_string(),
        "MINERU_ZIP_SCAN_TOTAL_COMPONENT_CAP" => resolved.scan.total_component_cap.to_string(),
        "MINERU_OOXML_ARCHIVE_BYTES" => resolved.ooxml.archive_bytes.to_string(),
        "MINERU_OOXML_EXPANDED_BYTES" => resolved.ooxml.expanded_bytes.to_string(),
        "MINERU_OOXML_XML_ENTRY_BYTES" => resolved.ooxml.xml_entry_bytes.to_string(),
        "MINERU_OOXML_XML_TOTAL_BYTES" => resolved.ooxml.xml_total_bytes.to_string(),
        "MINERU_OOXML_RATIO" => resolved.ooxml.ratio.to_string(),
        "MINERU_OOXML_XML_DEPTH" => resolved.ooxml.xml_depth.to_string(),
        "MINERU_OOXML_XML_EVENTS" => resolved.ooxml.xml_events.to_string(),
        "MINERU_OOXML_XML_ATTRIBUTES" => resolved.ooxml.xml_attributes.to_string(),
        "MINERU_OOXML_XML_NAMESPACES" => resolved.ooxml.xml_namespaces.to_string(),
        OFFICE_INPUT_ENV => resolved.office.input_bytes.to_string(),
        OFFICE_OUTPUT_ENV => resolved.office.output_bytes.to_string(),
        OFFICE_STDERR_ENV => resolved.office.stderr_bytes.to_string(),
        OFFICE_WALL_ENV => resolved.office.wall.as_secs().to_string(),
        OFFICE_CPU_ENV => resolved.office.cpu_seconds.to_string(),
        OFFICE_NOFILE_ENV => resolved.office.nofile.to_string(),
        OFFICE_ADDRESS_SPACE_ENV => resolved.office.address_space_bytes.to_string(),
        OFFICE_ACTIVE_PROCESS_ENV => resolved.office.active_process_limit.to_string(),
        OFFICE_PROCESS_MEMORY_ENV => resolved.office.process_memory_bytes.to_string(),
        OFFICE_JOB_MEMORY_ENV => resolved.office.job_memory_bytes.to_string(),
        OFFICE_PROCESS_TIME_ENV => resolved.office.process_time_seconds.to_string(),
        OFFICE_JOB_TIME_ENV => resolved.office.job_time_seconds.to_string(),
        _ => unreachable!("unexpected knob {name}"),
    }
}

/// Table-driven precedence proof: compiled default -> frozen environment -> explicit CLI,
/// with strict malformed-env rejection for every Phase-1B knob. The expected default string
/// is rendered from the resolved no-config policy so the table cannot drift from the
/// compiled defaults.
#[test]
fn every_service_knob_obeys_default_env_cli_precedence_and_strictness() {
    const TABLE: &[(&str, &str, &str)] = &[
        ("MINERU_API_MAX_CONCURRENT_REQUESTS", "5", "7"),
        ("MINERU_TASK_RESULT_TIMEOUT_SECONDS", "3601", "3602"),
        ("MINERU_TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS", "601", "602"),
        ("MINERU_API_CONNECT_TIMEOUT_SECONDS", "11", "12"),
        ("MINERU_API_ACQUISITION_TIMEOUT_SECONDS", "61", "62"),
        ("MINERU_API_SEND_TIMEOUT_SECONDS", "301", "302"),
        ("MINERU_API_POLL_INTERVAL_SECONDS", "2", "3"),
        ("MINERU_API_TASK_RETENTION_SECONDS", "86401", "86402"),
        ("MINERU_API_TASK_CLEANUP_INTERVAL_SECONDS", "301", "302"),
        ("MINERU_ARCHIVE_MAX_ENTRIES", "200", "300"),
        ("MINERU_ARCHIVE_MAX_RATIO", "1001", "1002"),
        ("MINERU_ZIP_SCAN_CENTRAL_CAP", "401", "402"),
        ("MINERU_ZIP_SCAN_NAME_CAP", "500", "600"),
        ("MINERU_ZIP_SCAN_DEPTH_CAP", "65", "66"),
        ("MINERU_ZIP_SCAN_TOTAL_NAME_CAP", "701", "702"),
        ("MINERU_ZIP_SCAN_TOTAL_COMPONENT_CAP", "801", "802"),
        ("MINERU_OOXML_ARCHIVE_BYTES", "901", "902"),
        ("MINERU_OOXML_EXPANDED_BYTES", "1001", "1002"),
        ("MINERU_OOXML_XML_ENTRY_BYTES", "1101", "1102"),
        ("MINERU_OOXML_XML_TOTAL_BYTES", "1201", "1202"),
        ("MINERU_OOXML_RATIO", "501", "502"),
        ("MINERU_OOXML_XML_DEPTH", "129", "130"),
        ("MINERU_OOXML_XML_EVENTS", "131", "132"),
        ("MINERU_OOXML_XML_ATTRIBUTES", "133", "134"),
        ("MINERU_OOXML_XML_NAMESPACES", "135", "136"),
        (OFFICE_INPUT_ENV, "137", "138"),
        (OFFICE_OUTPUT_ENV, "139", "140"),
        (OFFICE_STDERR_ENV, "4097", "4098"),
        (OFFICE_WALL_ENV, "181", "182"),
        (OFFICE_CPU_ENV, "121", "122"),
        (OFFICE_NOFILE_ENV, "257", "258"),
        (OFFICE_ADDRESS_SPACE_ENV, "259", "260"),
        (OFFICE_ACTIVE_PROCESS_ENV, "9", "10"),
        (OFFICE_PROCESS_MEMORY_ENV, "261", "262"),
        (OFFICE_JOB_MEMORY_ENV, "263", "264"),
        (OFFICE_PROCESS_TIME_ENV, "265", "266"),
        (OFFICE_JOB_TIME_ENV, "267", "268"),
    ];
    let policy = crate::DocumentLimitPolicy::defaults();
    let defaults = resolve_service(&|_| None, &ServiceOverrides::default(), policy).unwrap();
    for (name, env_value, cli_value) in TABLE {
        let env_entry = [(*name, *env_value)];
        let cli_entry = [(*name, *cli_value)];
        let bad_entry = [(*name, "bad")];
        let env_only = lookup_map(&env_entry);
        let cli_only = lookup_map(&cli_entry);
        let cli = parse_service_overrides(&cli_only).unwrap();
        // Compiled default wins when nothing is configured.
        assert_eq!(
            render(
                &resolve_service(&|_| None, &ServiceOverrides::default(), policy).unwrap(),
                name
            ),
            render(&defaults, name),
            "{name} default"
        );
        // Frozen environment wins over the compiled default.
        assert_eq!(
            render(
                &resolve_service(&env_only, &ServiceOverrides::default(), policy).unwrap(),
                name
            ),
            *env_value,
            "{name} environment"
        );
        // Explicit CLI wins over the frozen environment.
        assert_eq!(
            render(&resolve_service(&env_only, &cli, policy).unwrap(), name),
            *cli_value,
            "{name} CLI over environment"
        );
        // Malformed environment values fail before any work.
        let malformed = lookup_map(&bad_entry);
        let error = resolve_service(&malformed, &ServiceOverrides::default(), policy).unwrap_err();
        assert!(error.contains(name), "{name}: {error}");
    }
}

#[test]
fn office_limits_resolve_default_env_cli_and_child_env_round_trip() {
    let defaults = OfficeLimits::default();
    let env = lookup_map(&[(OFFICE_INPUT_ENV, "5"), (OFFICE_WALL_ENV, "7")]);
    let overrides = parse_service_overrides(&lookup_map(&[(OFFICE_OUTPUT_ENV, "9")])).unwrap();
    let resolved = OfficeLimits::resolve(&env, &overrides).unwrap();
    assert_eq!(resolved.input_bytes, 5);
    assert_eq!(resolved.wall, Duration::from_secs(7));
    assert_eq!(resolved.output_bytes, 9);
    assert_eq!(resolved.stderr_bytes, defaults.stderr_bytes);

    let mut command = tokio::process::Command::new("true");
    resolved.apply_to_child_env(&mut command);
    let encoded = resolved.child_env();
    assert!(
        encoded
            .iter()
            .any(|(name, value)| name == OFFICE_INPUT_ENV && value.to_str() == Some("5"))
    );
    assert!(
        encoded
            .iter()
            .any(|(name, value)| name == OFFICE_WALL_ENV && value.to_str() == Some("7"))
    );
    assert!(
        encoded
            .iter()
            .any(|(name, value)| name == OFFICE_OUTPUT_ENV && value.to_str() == Some("9"))
    );

    // The OOXML policy including the operator ZIP-scan caps round-trips through the child env.
    let scan = ScanLimits::from_resolved(5, 6, 7, 8, 9, 10).unwrap();
    let ooxml = OoxmlLimits {
        archive_bytes: 11,
        expanded_bytes: 12,
        xml_entry_bytes: 13,
        xml_total_bytes: 14,
        ratio: 15,
        xml_depth: 16,
        xml_events: 17,
        xml_attributes: 18,
        xml_namespaces: 19,
        scan,
    };
    // `from_child_env` reads the live process env, so serialize the round-trip and restore.
    static ENV_LOCK: std::sync::LazyLock<std::sync::Mutex<()>> =
        std::sync::LazyLock::new(|| std::sync::Mutex::new(()));
    let _guard = ENV_LOCK.lock().unwrap();
    let names = [
        OOXML_ARCHIVE_ENV,
        OOXML_EXPANDED_ENV,
        OOXML_XML_ENTRY_ENV,
        OOXML_XML_TOTAL_ENV,
        OOXML_RATIO_ENV,
        OOXML_XML_DEPTH_ENV,
        OOXML_XML_EVENTS_ENV,
        OOXML_XML_ATTRIBUTES_ENV,
        OOXML_XML_NAMESPACES_ENV,
        "MINERU_ARCHIVE_MAX_ENTRIES",
        "MINERU_ZIP_SCAN_CENTRAL_CAP",
        "MINERU_ZIP_SCAN_NAME_CAP",
        "MINERU_ZIP_SCAN_DEPTH_CAP",
        "MINERU_ZIP_SCAN_TOTAL_NAME_CAP",
        "MINERU_ZIP_SCAN_TOTAL_COMPONENT_CAP",
    ];
    let saved: Vec<_> = names
        .iter()
        .map(|name| (*name, std::env::var_os(name)))
        .collect();
    for (name, value) in ooxml.child_env() {
        // SAFETY: the test environment is serialized by ENV_LOCK in this single-threaded section.
        unsafe { std::env::set_var(name, value) };
    }
    let read = OoxmlLimits::from_child_env();
    for (name, value) in saved {
        match value {
            Some(value) => unsafe { std::env::set_var(name, value) },
            None => unsafe { std::env::remove_var(name) },
        }
    }
    assert_eq!(read, ooxml);
    assert_eq!(read.scan, scan);
    assert_eq!(read.scan.zip64_cap, scan.zip64_cap);
    assert_eq!(read.scan.component_cap, scan.component_cap);
}

#[test]
fn server_limits_resolve_defaults_and_strictness() {
    let resolved = ServerLimits::resolve(&|_| None, &ServiceOverrides::default()).unwrap();
    assert_eq!(resolved.record_cap, 32);
    assert_eq!(resolved.file_bytes, 1024 * 1024 * 1024);
    assert!(
        ServerLimits::resolve(
            &lookup_map(&[("MINERU_API_RECORD_CAP", "0")]),
            &ServiceOverrides::default()
        )
        .is_err()
    );
}

#[test]
fn archive_and_scan_accept_values_above_old_clamps() {
    let policy = crate::DocumentLimitPolicy::defaults();
    // Entries and scan caps above the old 100_000/4096/64 defaults are accepted. The ratio
    // stays representable so the checked `compressed * ratio` computation cannot overflow.
    let cli = parse_service_overrides(&lookup_map(&[
        ("MINERU_ARCHIVE_MAX_ENTRIES", "4294967296"),
        ("MINERU_ARCHIVE_MAX_RATIO", "500000000"),
        ("MINERU_ZIP_SCAN_CENTRAL_CAP", "18446744073709551615"),
        ("MINERU_ZIP_SCAN_NAME_CAP", "18446744073709551615"),
        ("MINERU_ZIP_SCAN_DEPTH_CAP", "18446744073709551615"),
    ]))
    .unwrap();
    let resolved = resolve_service(&|_| None, &cli, policy).unwrap();
    assert_eq!(resolved.archive.max_entries, 4_294_967_296);
    assert_eq!(resolved.archive.max_ratio, 500_000_000);
    assert_eq!(resolved.scan.central_cap, u64::MAX);
    assert_eq!(resolved.scan.name_cap, usize::MAX);
    assert_eq!(resolved.scan.depth_cap, usize::MAX);
    // A ratio that overflows the checked arithmetic is a representability error, not a clamp.
    let overflowing = parse_service_overrides(&lookup_map(&[(
        "MINERU_ARCHIVE_MAX_RATIO",
        "18446744073709551615",
    )]))
    .unwrap();
    assert!(resolve_service(&|_| None, &overflowing, policy).is_err());
}
