use super::super::api::format_remote_failures;
use super::super::checks::resolve_official_worker_mode;
use super::super::{
    FAILURE_CAP, OFFICIAL_WORKER_MODE_DIRECT_ONLY, OfficialWorkerMode, RunOptions, service,
};
use std::time::Duration;

#[test]
fn official_worker_mode_requires_direct_hybrid() {
    let options = RunOptions {
        official_worker_mode: Some(OfficialWorkerMode::Persistent),
        ..RunOptions::new("input", "output")
    };
    let error =
        resolve_official_worker_mode(&options, false).expect_err("API mode must reject the flag");
    assert_eq!(error, OFFICIAL_WORKER_MODE_DIRECT_ONLY);
    assert_eq!(
        resolve_official_worker_mode(&options, true).unwrap(),
        Some(OfficialWorkerMode::Persistent)
    );
    assert_eq!(
        resolve_official_worker_mode(&RunOptions::new("input", "output"), true).unwrap(),
        None
    );
}

#[test]
fn remote_failure_detail_is_bounded_and_sanitized() {
    let text = format_remote_failures(&[crate::RemoteApiFailure {
        task_index: 7,
        document_stems: vec!["doc".into()],
        message: "Bearer secret https://example.test/a\nfailed\n".repeat(1000),
    }]);
    assert!(text.contains("task#7 [doc]"));
    assert!(
        !text.contains("secret") && !text.contains("example.test"),
        "{text}"
    );
    assert!(text.len() <= FAILURE_CAP);
}

#[test]
fn service_snapshot_reaches_office_workers_and_remote_runner() {
    // Resolve the service snapshot and confirm the office limits survive the child env.
    let service = service::resolve_service(
        &(|_| None),
        &service::ServiceOverrides::default(),
        crate::DocumentLimitPolicy::defaults(),
    )
    .unwrap();
    assert_eq!(service.office.input_bytes, 32 * 1024 * 1024);
    assert_eq!(service.ooxml.xml_events, 100_000);
    assert_eq!(service.task_result_timeout, Duration::from_secs(3600));
    let env = service.office.child_env();
    assert!(env.iter().any(
        |(name, value)| name == service::OFFICE_INPUT_ENV && value.to_str() == Some("33554432")
    ));
}
