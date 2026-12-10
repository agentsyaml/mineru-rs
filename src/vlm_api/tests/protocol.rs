use super::support::assert_invalid;
use super::support::canonical_fields;
use super::support::canonical_form;
use super::support::form;
use super::support::limits;
use super::support::mock;
use super::support::pdf_form;
use super::support::pdf_limits;
use super::support::post;
use super::support::test_service;
use super::support::test_service_route;
use super::support::wait_status;
use super::*;

#[tokio::test]
pub(crate) async fn protocol2_loopback_health_submission_and_async_failure() {
    let service = test_service(limits(), 1).await;
    let health: serde_json::Value = reqwest::get(format!("{}/health", service.base))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        health,
        json!({"status":"healthy","protocol_version":2,"max_concurrent_requests":3,"processing_window_size":64,"task_count":0})
    );
    assert_eq!(
        reqwest::get(format!("{}/tasks/nope", service.base))
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        reqwest::get(format!("{}/tasks/nope/result", service.base))
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    let accepted: serde_json::Value = post(&service, canonical_form()).await.json().await.unwrap();
    assert!(
        accepted["status_url"]
            .as_str()
            .unwrap()
            .starts_with(&service.base)
    );
    assert!(
        accepted["result_url"]
            .as_str()
            .unwrap()
            .starts_with(&service.base)
    );
    let status_url = accepted["status_url"].as_str().unwrap().to_owned();
    let result_url = accepted["result_url"].as_str().unwrap().to_owned();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let value: serde_json::Value = reqwest::get(&status_url)
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            if value["status"] == "failed" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        reqwest::get(result_url).await.unwrap().status(),
        StatusCode::CONFLICT
    );
    service.stop().await;
}

#[tokio::test]
pub(crate) async fn protocol2_invalid_forms_are_bounded_and_release_admission() {
    let service = test_service(limits(), 1).await;
    let mut duplicate = canonical_fields();
    duplicate.push(("backend".into(), "vlm-http-client".into()));
    assert_invalid(
        &service,
        form(duplicate, vec![("files", "input.pdf", b"%PDF-x".to_vec())]),
        StatusCode::BAD_REQUEST,
    )
    .await;
    assert_invalid(
        &service,
        form(canonical_fields(), vec![]),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    assert_invalid(
        &service,
        form(
            canonical_fields(),
            vec![
                ("files", "a.pdf", b"%PDF-x".to_vec()),
                ("files", "b.pdf", b"%PDF-x".to_vec()),
            ],
        ),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    assert_invalid(
        &service,
        form(
            canonical_fields(),
            vec![("files", "a.txt", b"%PDF-x".to_vec())],
        ),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    for (field, value) in [
        ("backend", "other"),
        ("formula_enable", "TRUE"),
        ("table_enable", "yes"),
        ("start_page_id", "01"),
        ("start_page_id", "01x"),
        ("end_page_id", "18446744073709551616"),
        ("lang_list", "not-a-language"),
    ] {
        let mut fields = canonical_fields();
        fields.iter_mut().find(|(key, _)| key == field).unwrap().1 = value.into();
        assert_invalid(
            &service,
            form(fields, vec![("files", "input.pdf", b"%PDF-x".to_vec())]),
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
    let mut hybrid = canonical_fields();
    hybrid
        .iter_mut()
        .find(|(key, _)| key == "backend")
        .unwrap()
        .1 = "hybrid-http-client".into();
    let response = post(
        &service,
        form(hybrid, vec![("files", "input.pdf", b"%PDF-x".to_vec())]),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    assert_eq!(
        response.json::<serde_json::Value>().await.unwrap(),
        json!({"detail": crate::command::HYBRID_HTTP_CLIENT_UNSUPPORTED})
    );
    let health: serde_json::Value = reqwest::get(format!("{}/health", service.base))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["task_count"], 0);
    assert_eq!(std::fs::read_dir(&service.output).unwrap().count(), 0);
    let mut alias = canonical_fields();
    alias
        .iter_mut()
        .find(|(key, _)| key == "lang_list")
        .unwrap()
        .1 = "japan".into();
    assert_eq!(
        post(
            &service,
            form(alias, vec![("files", "input.pdf", b"%PDF-x".to_vec())])
        )
        .await
        .status(),
        StatusCode::ACCEPTED
    );
    service.stop().await;
}

#[tokio::test]
pub(crate) async fn multipart_deadline_returns_408_and_releases_tempdir_and_slot() {
    let mut route = OfficialPdfOptions::default();
    route.total_deadline = Duration::from_millis(50);
    let service = test_service_route(
        limits(),
        1,
        1,
        route,
        VlmHttpConfig {
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            ..Default::default()
        },
    )
    .await;
    let body = stream::once(async {
        Ok::<_, std::io::Error>(Bytes::from_static(
            b"--stall\r\nContent-Disposition: form-data; name=\"files\"; filename=\"input.pdf\"\r\n\r\npartial",
        ))
    })
    .chain(stream::pending());
    let response = tokio::time::timeout(
        Duration::from_secs(2),
        reqwest::Client::new()
            .post(format!("{}/tasks", service.base))
            .header("content-type", "multipart/form-data; boundary=stall")
            .body(reqwest::Body::wrap_stream(body))
            .send(),
    )
    .await
    .expect("stalled multipart exceeded route deadline")
    .unwrap();
    assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT);
    assert_eq!(
        response.text().await.unwrap(),
        r#"{"detail":"request deadline expired"}"#
    );
    assert_eq!(std::fs::read_dir(&service.output).unwrap().count(), 0);

    let response = post(&service, Form::new().text("backend", "vlm-http-client")).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(std::fs::read_dir(&service.output).unwrap().count(), 0);
    service.stop().await;
}

#[tokio::test]
pub(crate) async fn sync_queue_uses_job_deadline_and_releases_input() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().to_owned();
    let slots = Arc::new(Semaphore::new(1));
    let input = Arc::new(JobInput {
        root,
        _slot: slots.clone().acquire_owned().await.unwrap(),
        deadline: Instant::now() + Duration::from_millis(20),
        stem: "input".into(),
        canonical_filename: "input.pdf".into(),
        kind: DocumentKind::Pdf,
        upload: path.join("upload.pdf"),
        options: Submit::default(),
    });
    let context = WorkerContext {
        gate: Arc::new(Semaphore::new(0)),
        route: OfficialPdfOptions::default(),
        env_formula: None,
        env_table: None,
        env_image_analysis: None,
        official_page_concurrency: 4,
        concurrency_model: ConcurrencyModel::Classic,
        office_workers: OfficeWorkers::new().unwrap(),
        raster_workers: RasterWorkers::default(),
        events: None,
        server_zip_cap: crate::DocumentLimitPolicy::defaults().server_zip_bytes,
        totals: crate::document_limits::OfficialDocumentTotals::from_options(
            &OfficialPdfOptions::default(),
        ),
        ooxml: crate::command::service::OoxmlLimits::default_resolved(),
        vlm_text_before_image: false,
        vlm_allow_truncated_content: false,
        vlm_allow_remote_images: false,
        vlm_allow_private_remote_images: false,
        http_config: VlmHttpConfig::default(),
        temperature_retry: false,
        test_http: None,
    };
    let (sender, receiver) = oneshot::channel();
    sync_worker(
        context,
        SyncWorkerGuard::new(input, SyncCompletion::new(sender)),
    )
    .await;
    assert!(matches!(
        receiver.await.unwrap(),
        Err((StatusCode::REQUEST_TIMEOUT, message)) if message == REQUEST_DEADLINE_EXPIRED
    ));
    assert!(!path.exists());
    assert!(slots.try_acquire().is_ok());
}

#[tokio::test]
pub(crate) async fn malformed_pdf_fails_asynchronously_before_model_or_publication() {
    let model = mock(false, false).await;
    let service = test_service(pdf_limits(), 1).await;
    let mut fields = canonical_fields();
    fields
        .iter_mut()
        .find(|(name, _)| name == "server_url")
        .unwrap()
        .1 = model.url.clone();
    let response = post(
        &service,
        form(fields, vec![("files", "input.pdf", b"not-pdf".to_vec())]),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let task: serde_json::Value = response.json().await.unwrap();
    wait_status(task["status_url"].as_str().unwrap(), "failed").await;
    assert_eq!(
        reqwest::get(task["result_url"].as_str().unwrap())
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(model.state.entered.load(Ordering::SeqCst), 0);
    let task_root = std::fs::read_dir(&service.output)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(task_root.join("upload.pdf").exists());
    assert!(!task_root.join("result.json").exists());
    assert!(!task_root.join("result.json.partial").exists());
    assert!(!task_root.join("input").exists());
    assert!(!task_root.join("selected.pdf.partial").exists());
    service.stop().await;
    let _ = model.stop.send(());
    model.task.await.unwrap();
}

#[tokio::test]
pub(crate) async fn protocol2_unknown_and_size_limits_have_expected_statuses() {
    let service = test_service(limits(), 2).await;
    let mut unknown = canonical_fields();
    unknown.push(("ignored".into(), "x".repeat(400)));
    assert_eq!(
        post(
            &service,
            form(unknown, vec![("files", "input.pdf", b"%PDF-x".to_vec())])
        )
        .await
        .status(),
        StatusCode::ACCEPTED
    );
    service.stop().await;
    let service = test_service(limits(), 1).await;
    let mut many = canonical_fields();
    many.extend((0..15).map(|n| (format!("unknown{n}"), "x".into())));
    assert_invalid(
        &service,
        form(many, vec![("files", "input.pdf", b"%PDF-x".to_vec())]),
        StatusCode::BAD_REQUEST,
    )
    .await;
    service.stop().await;

    let mut file_limits = limits();
    file_limits.file = 5;
    let service = test_service(file_limits, 1).await;
    assert_invalid(&service, canonical_form(), StatusCode::PAYLOAD_TOO_LARGE).await;
    service.stop().await;
    let mut text_limits = limits();
    text_limits.text = 1;
    let service = test_service(text_limits, 1).await;
    assert_invalid(&service, canonical_form(), StatusCode::PAYLOAD_TOO_LARGE).await;
    service.stop().await;
    let mut total_limits = limits();
    total_limits.text_total = 1;
    let service = test_service(total_limits, 1).await;
    assert_invalid(&service, canonical_form(), StatusCode::PAYLOAD_TOO_LARGE).await;
    service.stop().await;
    let mut body_limits = limits();
    body_limits.body = 100;
    let service = test_service(body_limits, 1).await;
    assert_eq!(
        post(&service, canonical_form()).await.status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    service.stop().await;
}

#[tokio::test]
#[ignore = "full VLM API lifecycle integration e2e"]
pub(crate) async fn protocol2_successful_range_download_is_repeatable_and_complete() {
    let model = mock(false, false).await;
    let service = test_service(pdf_limits(), 3).await;
    let accepted: serde_json::Value = post(&service, pdf_form(&model.url, "1", "2"))
        .await
        .json()
        .await
        .unwrap();
    let status = accepted["status_url"].as_str().unwrap();
    let result = accepted["result_url"].as_str().unwrap();
    let initial: serde_json::Value = reqwest::get(status).await.unwrap().json().await.unwrap();
    assert!(matches!(
        initial["status"].as_str(),
        Some("pending" | "processing")
    ));
    let processing = reqwest::get(result).await.unwrap();
    assert_eq!(processing.status(), StatusCode::ACCEPTED);
    wait_status(status, "completed").await;
    let first = reqwest::get(result).await.unwrap();
    assert_eq!(first.headers()[header::CONTENT_TYPE], "application/zip");
    let first = first.bytes().await.unwrap();
    let second = reqwest::get(result).await.unwrap().bytes().await.unwrap();
    assert_eq!(first, second);
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(first)).unwrap();
    let mut names = (0..zip.len())
        .map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned())
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(
        names,
        [
            "input/vlm/input.md",
            "input/vlm/input_content_list.json",
            "input/vlm/input_content_list_v2.json",
            "input/vlm/input_middle.json",
            "input/vlm/input_model.json",
            "input/vlm/input_origin.pdf"
        ]
    );
    let mut origin = Vec::new();
    zip.by_name("input/vlm/input_origin.pdf")
        .unwrap()
        .read_to_end(&mut origin)
        .unwrap();
    assert_eq!(
        lopdf::Document::load_mem(&origin)
            .unwrap()
            .get_pages()
            .len(),
        2
    );
    let mut middle = String::new();
    zip.by_name("input/vlm/input_middle.json")
        .unwrap()
        .read_to_string(&mut middle)
        .unwrap();
    let middle: serde_json::Value = serde_json::from_str(&middle).unwrap();
    assert_eq!(
        middle["pdf_info"]
            .as_array()
            .unwrap()
            .iter()
            .map(|page| page["page_idx"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [0, 1]
    );
    service.stop().await;
    let _ = model.stop.send(());
    model.task.await.unwrap();
}
