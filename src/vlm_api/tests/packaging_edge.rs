use super::compact::terminal;
use super::fixtures::far_deadline;
use super::fixtures::nested_fixture;
use super::serving::package_fixture;
use super::serving::selected;
use super::support::form;
use super::support::mock;
use super::support::pdf_limits;
use super::support::post;
use super::support::test_service;
use super::support::wait_status;
use super::*;

#[tokio::test]
#[ignore = "full VLM API lifecycle integration e2e"]
pub(crate) async fn official_defaults_and_client_selector_mutation_are_order_independent() {
    let default = Submit::default();
    assert_eq!(default.language.as_deref(), Some("ch"));
    assert_eq!(default.backend.as_deref(), Some("vlm-http-client"));
    assert_eq!(default.effort.as_deref(), Some("medium"));
    assert_eq!(default.parse_method.as_deref(), Some("auto"));
    assert!(default.formula && default.table && default.image && default.md);
    let mut before = Submit {
        backend: Some("vlm-http-client".into()),
        client_side: true,
        md: true,
        middle: false,
        model: false,
        content: true,
        images: false,
        ..Default::default()
    };
    let mut after = Submit {
        backend: Some("vlm-http-client".into()),
        client_side: true,
        md: false,
        middle: true,
        model: true,
        content: false,
        images: true,
        ..Default::default()
    };
    apply_client_side(&mut before);
    apply_client_side(&mut after);
    let a = before.clone_selectors();
    let b = after.clone_selectors();
    assert_eq!(
        (a.md, a.middle, a.model, a.content, a.images),
        (false, true, true, false, true)
    );
    assert_eq!(
        (a.md, a.middle, a.model, a.content, a.images),
        (b.md, b.middle, b.model, b.content, b.images)
    );

    let model = mock(false, false).await;
    let service = test_service(pdf_limits(), 4).await;
    // An omitted `backend` field keeps the Submit default (vlm-http-client), so
    // the form is accepted rather than rejected as an unsupported backend.
    assert_eq!(
        post(
            &service,
            form(vec![], vec![("files", "input.pdf", nested_fixture())]),
        )
        .await
        .status(),
        StatusCode::ACCEPTED
    );

    let default_response = post(
        &service,
        form(
            vec![
                ("backend".into(), "vlm-http-client".into()),
                ("server_url".into(), model.url.clone()),
            ],
            vec![("files", "input.pdf", nested_fixture())],
        ),
    )
    .await;
    assert_eq!(default_response.status(), StatusCode::ACCEPTED);
    let default_task: serde_json::Value = default_response.json().await.unwrap();
    wait_status(default_task["status_url"].as_str().unwrap(), "completed").await;
    let default_result: serde_json::Value =
        reqwest::get(default_task["result_url"].as_str().unwrap())
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
    let default_result = &default_result["results"]["input"];
    assert!(default_result.get("md_content").is_some());
    assert!(default_result.get("middle_json").is_none());
    assert!(default_result.get("model_output").is_none());
    assert!(default_result.get("content_list").is_none());
    assert!(default_result.get("images").is_none());

    let client_fields = |client_first| {
        let mut fields = vec![
            ("backend".into(), "vlm-http-client".into()),
            ("server_url".into(), model.url.clone()),
            ("start_page_id".into(), "0".into()),
            ("end_page_id".into(), "0".into()),
        ];
        let client = ("client_side_output_generation".into(), "true".into());
        let selectors = vec![
            ("return_md".into(), "true".into()),
            ("return_middle_json".into(), "false".into()),
            ("return_model_output".into(), "false".into()),
            ("return_content_list".into(), "true".into()),
            ("return_images".into(), "false".into()),
        ];
        if client_first {
            fields.push(client);
            fields.extend(selectors);
        } else {
            fields.extend(selectors);
            fields.push(client);
        }
        form(fields, vec![("files", "input.pdf", nested_fixture())])
    };
    let before_response = post(&service, client_fields(true)).await;
    let after_response = post(&service, client_fields(false)).await;
    assert_eq!(before_response.status(), StatusCode::ACCEPTED);
    assert_eq!(after_response.status(), StatusCode::ACCEPTED);
    let before: serde_json::Value = before_response.json().await.unwrap();
    let after: serde_json::Value = after_response.json().await.unwrap();
    let before_status = wait_status(before["status_url"].as_str().unwrap(), "completed").await;
    let after_status = wait_status(after["status_url"].as_str().unwrap(), "completed").await;
    let before: serde_json::Value = reqwest::get(before["result_url"].as_str().unwrap())
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let after: serde_json::Value = reqwest::get(after["result_url"].as_str().unwrap())
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(before_status["status"], after_status["status"]);
    let selector_effects = |result: &serde_json::Value| {
        (
            result.get("md_content").is_some(),
            result.get("content_list").is_some(),
            result.get("middle_json").is_some(),
            result.get("model_output").is_some(),
        )
    };
    assert_eq!(
        selector_effects(&before["results"]["input"]),
        selector_effects(&after["results"]["input"])
    );
    for result in [&before["results"]["input"], &after["results"]["input"]] {
        assert!(result.get("md_content").is_none());
        assert!(result.get("content_list").is_none());
        assert!(result.get("middle_json").is_some());
        assert!(result.get("model_output").is_some());
    }
    service.stop().await;
    let _ = model.stop.send(());
    model.task.await.unwrap();
}

#[test]
pub(crate) fn zip_empty_failure_cleanup_and_capped_boundary() {
    let (root, stem, compact) = package_fixture();
    let output = root.path().join("result.zip");
    let none = Selectors {
        md: false,
        middle: false,
        model: false,
        content: false,
        images: false,
        origin: false,
        zip: true,
    };
    zip_result(
        root.path(),
        &stem,
        DocumentKind::Pdf,
        &compact,
        &output,
        &none,
        &OfficialPdfOptions::default(),
        far_deadline(),
    )
    .unwrap();
    assert_eq!(
        zip::ZipArchive::new(std::fs::File::open(&output).unwrap())
            .unwrap()
            .len(),
        0
    );
    std::fs::remove_file(&output).unwrap();
    std::fs::remove_file(root.path().join(&stem).join("vlm/Report_model.json")).unwrap();
    assert!(
        zip_result(
            root.path(),
            &stem,
            DocumentKind::Pdf,
            &compact,
            &output,
            &selected(true),
            &OfficialPdfOptions::default(),
            far_deadline()
        )
        .is_err()
    );
    assert!(!output.exists() && !root.path().join("result.zip.partial").exists());
    let path = root.path().join("cap");
    let mut exact = CappedFile::new(&path, 2, far_deadline()).unwrap();
    assert_eq!(exact.write(b"ok").unwrap(), 2);
    exact.finish().unwrap();
    let mut short = CappedFile::new(&path, 1, far_deadline()).unwrap();
    assert!(short.write(b"ok").is_err());
}

#[test]
pub(crate) fn snapshots_are_exact_and_reject_growth_or_shrink() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("file");
    std::fs::write(&path, b"abc").unwrap();
    let dir = task_dir(root.path()).unwrap();
    let mut exact = open_regular(&dir, std::ffi::OsStr::new("file")).unwrap();
    assert_eq!(
        read_snapshot(&mut exact, 3, far_deadline()).unwrap(),
        b"abc"
    );
    let mut exact = open_regular(&dir, std::ffi::OsStr::new("file")).unwrap();
    let mut copied = Vec::new();
    copy_snapshot(&mut exact, 3, &mut copied, far_deadline()).unwrap();
    assert_eq!(copied, b"abc");
    let mut file = open_regular(&dir, std::ffi::OsStr::new("file")).unwrap();
    std::fs::write(&path, b"abcd").unwrap();
    assert!(read_snapshot(&mut file, 3, far_deadline()).is_err());
    let mut file = open_regular(&dir, std::ffi::OsStr::new("file")).unwrap();
    let mut copied = Vec::new();
    assert!(copy_snapshot(&mut file, 3, &mut copied, far_deadline()).is_err());
    std::fs::write(&path, b"abc").unwrap();
    let mut file = open_regular(&dir, std::ffi::OsStr::new("file")).unwrap();
    std::fs::write(&path, b"ab").unwrap();
    assert!(read_snapshot(&mut file, 3, far_deadline()).is_err());
    let mut file = open_regular(&dir, std::ffi::OsStr::new("file")).unwrap();
    let mut copied = Vec::new();
    assert!(copy_snapshot(&mut file, 3, &mut copied, far_deadline()).is_err());
}

#[tokio::test]
pub(crate) async fn expired_packaging_is_atomic_and_cleans_partials() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("cap");
    let deadline = Instant::now() + Duration::from_millis(25);
    let mut capped = CappedFile::new(&path, 8, deadline).unwrap();
    capped.write_all(b"ok").unwrap();
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(
        capped.write(b"x").unwrap_err().kind(),
        std::io::ErrorKind::TimedOut
    );

    let (root, stem, origin) = package_fixture();
    let zip = root.path().join("result.zip");
    let json = root.path().join("result.json");
    std::fs::write(&zip, b"sentinel").unwrap();
    let expired = Instant::now();
    assert!(
        zip_result(
            root.path(),
            &stem,
            DocumentKind::Pdf,
            &origin,
            &zip,
            &selected(true),
            &OfficialPdfOptions::default(),
            expired
        )
        .is_err()
    );
    assert_eq!(std::fs::read(&zip).unwrap(), b"sentinel");
    assert!(!root.path().join("result.zip.partial").exists());
    assert!(
        json_result(
            root.path(),
            &stem,
            DocumentKind::Pdf,
            &json,
            &selected(false),
            &OfficialPdfOptions::default(),
            expired
        )
        .is_err()
    );
    assert!(!json.exists() && !root.path().join("result.json.partial").exists());

    let slots = Arc::new(Semaphore::new(1));
    let record = terminal(slots, Duration::ZERO).await;
    *record_state(&record) = TaskState::Processing {
        started_at: timestamp(),
    };
    std::fs::write(record.input.root.path().join("result.zip.partial"), b"x").unwrap();
    std::fs::create_dir(record.input.root.path().join("out")).unwrap();
    fail_record(&record, "expired packaging").await;
    assert!(matches!(state_snapshot(&record), TaskState::Failed { .. }));
    assert!(!record.input.root.path().join("result.zip").exists());
    assert!(!record.input.root.path().join("result.zip.partial").exists());
    assert!(!record.input.root.path().join("out").exists());
}
