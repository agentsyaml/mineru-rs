use super::support::TestService;
use super::support::canonical_fields;
use super::support::canonical_form;
use super::support::file_post;
use super::support::form;
use super::support::mixed_sync_form;
use super::support::mock;
use super::support::pdf_form;
use super::support::pdf_form_named;
use super::support::pdf_limits;
use super::support::post;
use super::support::test_service_events;
use super::support::test_service_office_events;
use super::support::tiny_docx;
use super::support::wait_status;
use super::*;

#[tokio::test]
pub(crate) async fn serve_is_spawnable_and_drains_shutdown() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let events = Arc::new(Mutex::new(Vec::new()));
    let callback: ProgressCallback = {
        let events = events.clone();
        Arc::new(move |event| events.lock().unwrap().push(event))
    };
    let config = ServiceConfig::new(
        1,
        tempfile::tempdir().unwrap().keep(),
        OfficialPdfOptions::default(),
        None,
        None,
    )
    .unwrap()
    .progress_callback(callback);
    let task = tokio::spawn(serve(listener, config, async move {
        let _ = stopped.await;
    }));
    stop.send(()).unwrap();
    assert!(
        tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .unwrap()
            .unwrap()
            .is_ok()
    );
    assert!(matches!(
        events.lock().unwrap().as_slice(),
        [
            ProgressEvent::ServerStarted { .. },
            ProgressEvent::ServerStopped
        ]
    ));
}

#[tokio::test]
pub(crate) async fn serve_rejects_non_loopback_listener() {
    let listener = tokio::net::TcpListener::bind("0.0.0.0:0").await.unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    assert_eq!(
        serve(
            listener,
            ServiceConfig::new(
                1,
                tempfile::tempdir().unwrap().keep(),
                OfficialPdfOptions::default(),
                None,
                None
            )
            .unwrap()
            .progress_callback({
                let events = events.clone();
                Arc::new(move |event| events.lock().unwrap().push(event))
            }),
            std::future::pending()
        )
        .await
        .unwrap_err()
        .kind(),
        std::io::ErrorKind::PermissionDenied
    );
    assert!(events.lock().unwrap().is_empty());
}

#[tokio::test]
#[ignore = "full VLM API lifecycle integration e2e"]
pub(crate) async fn progress_events_cover_router_rejections_and_acceptance_labels() {
    let model = mock(false, false).await;
    let events = Arc::new(Mutex::new(Vec::new()));
    let service = test_service_events(Some({
        let events = events.clone();
        Arc::new(move |event| events.lock().unwrap().push(event))
    }))
    .await;

    let response = reqwest::Client::new()
        .post(format!("{}/tasks", service.base))
        .body("not multipart")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let mut fields = canonical_fields();
    fields
        .iter_mut()
        .find(|(name, _)| name == "backend")
        .unwrap()
        .1 = "other".into();
    let response = post(&service, form(fields, vec![])).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        response.text().await.unwrap(),
        r#"{"detail":"unsupported backend"}"#
    );

    let async_task: serde_json::Value = post(&service, pdf_form(&model.url, "0", "0"))
        .await
        .json()
        .await
        .unwrap();
    wait_status(async_task["status_url"].as_str().unwrap(), "completed").await;
    assert_eq!(
        file_post(
            &service,
            pdf_form_named(&model.url, "0", "0", "sync-name.pdf")
        )
        .await
        .status(),
        StatusCode::OK
    );
    let request_events: Vec<_> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            ProgressEvent::RequestAccepted { label } => Some((true, label.clone())),
            ProgressEvent::RequestRejected { message } => Some((false, message.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        request_events,
        vec![
            (false, "invalid multipart form".into()),
            (false, "unsupported backend".into()),
            (true, "local-1".into()),
            (true, "sync-name".into()),
        ]
    );
    let document_events: Vec<_> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            ProgressEvent::RequestAccepted { label }
            | ProgressEvent::DocumentStarted { document: label }
            | ProgressEvent::DocumentPrepared { document: label }
            | ProgressEvent::DocumentCompleted { document: label } => Some(label.clone()),
            ProgressEvent::DocumentPageCompleted { document, .. } => Some(document.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        document_events,
        vec![
            "local-1",
            "input",
            "input",
            "input",
            "input",
            "sync-name",
            "sync-name",
            "sync-name",
            "sync-name",
            "sync-name"
        ]
    );
    let completed: Vec<_> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            ProgressEvent::RequestCompleted { label } => Some(label.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(completed, ["local-1", "sync-name"]);
    service.stop().await;
    let _ = model.stop.send(());
    model.task.await.unwrap();
}

#[tokio::test]
#[ignore = "full VLM API lifecycle integration e2e"]
pub(crate) async fn progress_callback_panics_do_not_change_rejection_or_shutdown() {
    let model = mock(false, false).await;
    let service = test_service_events(Some(Arc::new(|_| panic!("callback")))).await;
    let response = file_post(&service, pdf_form(&model.url, "0", "0")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(!response.bytes().await.unwrap().is_empty());
    service.stop().await;
    let _ = model.stop.send(());
    model.task.await.unwrap();
}

#[tokio::test]
pub(crate) async fn office_success_warns_before_document_prepared() {
    let model = mock(false, false).await;
    let events = Arc::new(Mutex::new(Vec::new()));
    let service = test_service_office_events({
        let events = events.clone();
        Arc::new(move |event| events.lock().unwrap().push(event))
    })
    .await;
    assert_eq!(
        file_post(
            &service,
            mixed_sync_form(&model.url, "letter.docx", tiny_docx(), false)
        )
        .await
        .status(),
        StatusCode::OK
    );
    let events = events.lock().unwrap();
    let start = events.iter().position(|event| matches!(event, ProgressEvent::DocumentStarted { document } if document == "letter")).unwrap();
    let warning = events.iter().position(|event| matches!(event, ProgressEvent::OfficeWarning { document, message } if document == "letter" && message == "simultaneous stderr\\n")).unwrap();
    let prepared = events.iter().position(|event| matches!(event, ProgressEvent::DocumentPrepared { document } if document == "letter")).unwrap();
    let completed = events.iter().position(|event| matches!(event, ProgressEvent::DocumentCompleted { document } if document == "letter")).unwrap();
    assert!(start < warning && warning < prepared && prepared < completed);
    drop(events);
    service.stop().await;
    let _ = model.stop.send(());
    model.task.await.unwrap();
}

#[tokio::test]
pub(crate) async fn preparation_error_does_not_complete_document_event() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let service = test_service_events(Some({
        let events = events.clone();
        Arc::new(move |event| events.lock().unwrap().push(event))
    }))
    .await;
    let task: serde_json::Value = post(&service, canonical_form()).await.json().await.unwrap();
    wait_status(task["status_url"].as_str().unwrap(), "failed").await;
    let terminal: Vec<_> = events
        .lock()
        .unwrap()
        .iter()
        .filter(|event| match event {
            ProgressEvent::RequestAccepted { label }
            | ProgressEvent::RequestFailed { label, .. } => label == "local-1",
            ProgressEvent::DocumentStarted { document }
            | ProgressEvent::DocumentFailed { document, .. } => document == "input",
            _ => false,
        })
        .cloned()
        .collect();
    assert!(matches!(terminal.as_slice(), [
        ProgressEvent::RequestAccepted { .. },
        ProgressEvent::DocumentStarted { .. },
        ProgressEvent::DocumentFailed { message: first, .. },
        ProgressEvent::RequestFailed { message: second, .. },
    ] if first == second));
    assert!(!events.lock().unwrap().iter().any(|event| matches!(event, ProgressEvent::DocumentCompleted { document } if document == "input") || matches!(event, ProgressEvent::RequestCompleted { label } if label == "local-1")));
    service.stop().await;
}

#[tokio::test]
pub(crate) async fn default_progress_callback_keeps_router_response() {
    let service = test_service_events(None).await;
    assert_eq!(
        reqwest::get(format!("{}/health", service.base))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    service.stop().await;
}

#[tokio::test]
pub(crate) async fn public_policy_exposure_and_pre_body_posts() {
    async fn raw(addr: std::net::SocketAddr, path: &str, host: &str) -> String {
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream
            .write_all(format!("POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: multipart/form-data; boundary=x\r\nContent-Length: 1\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut response = vec![0; 1024];
        let size = tokio::time::timeout(Duration::from_secs(1), stream.read(&mut response))
            .await
            .unwrap()
            .unwrap();
        String::from_utf8_lossy(&response[..size]).into_owned()
    }
    let root = tempfile::tempdir().unwrap();
    let output = root.path().join("tasks");
    let listener = tokio::net::TcpListener::bind("0.0.0.0:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let client_addr = std::net::SocketAddr::from(([127, 0, 0, 1], addr.port()));
    let (stop, stopped) = oneshot::channel();
    let config = ServiceConfig::new(1, output.clone(), OfficialPdfOptions::default(), None, None)
        .unwrap()
        .public_policy(true, false)
        .test_limits(pdf_limits(), 0, RETENTION, CLEANUP_INTERVAL);
    let server = tokio::spawn(serve(listener, config, async move {
        let _ = stopped.await;
    }));
    let base = format!("http://127.0.0.1:{}", addr.port());
    assert_eq!(
        reqwest::get(format!("{base}/health"))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        reqwest::get(format!("{base}/tasks/nope"))
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    for path in ["/tasks", "/file_parse"] {
        let response = raw(client_addr, path, "localhost").await;
        assert!(response.starts_with("HTTP/1.1 400"));
        assert!(response.contains("public HTTP-client requests are disabled"));
    }
    let response = raw(client_addr, "/tasks", "bad/path").await;
    assert!(response.starts_with("HTTP/1.1 400"));
    assert!(response.contains("public HTTP-client requests are disabled"));
    assert_eq!(std::fs::read_dir(&output).unwrap().count(), 0);
    stop.send(()).unwrap();
    assert!(server.await.unwrap().is_ok());

    let root = tempfile::tempdir().unwrap();
    let output = root.path().join("tasks");
    let listener = tokio::net::TcpListener::bind("0.0.0.0:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let client_addr = std::net::SocketAddr::from(([127, 0, 0, 1], addr.port()));
    let (stop, stopped) = oneshot::channel();
    let config = ServiceConfig::new(1, output.clone(), OfficialPdfOptions::default(), None, None)
        .unwrap()
        .public_policy(true, true)
        .test_limits(pdf_limits(), 0, RETENTION, CLEANUP_INTERVAL);
    let server = tokio::spawn(serve(listener, config, async move {
        let _ = stopped.await;
    }));
    let response = raw(client_addr, "/tasks", "bad/path").await;
    assert!(response.starts_with("HTTP/1.1 400"));
    assert!(response.contains("invalid request authority"));
    assert_eq!(std::fs::read_dir(&output).unwrap().count(), 0);
    stop.send(()).unwrap();
    assert!(server.await.unwrap().is_ok());

    let root = tempfile::tempdir().unwrap();
    let output = root.path().join("tasks");
    let listener = tokio::net::TcpListener::bind("0.0.0.0:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel();
    let config = ServiceConfig::new(1, output.clone(), OfficialPdfOptions::default(), None, None)
        .unwrap()
        .public_policy(true, true)
        .test_limits(pdf_limits(), 1, RETENTION, CLEANUP_INTERVAL);
    let server = tokio::spawn(serve(listener, config, async move {
        let _ = stopped.await;
    }));
    let service = TestService {
        base: format!("http://127.0.0.1:{}", addr.port()),
        output,
        root,
        stop,
        task: server,
    };
    assert_eq!(
        post(&service, form(canonical_fields(), vec![]))
            .await
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        file_post(&service, form(canonical_fields(), vec![]))
            .await
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let no_proxy = reqwest::Client::builder().no_proxy().build().unwrap();
    let invalid_file = no_proxy
        .post(format!("{}/file_parse", service.base))
        .header(header::HOST, "bad/path")
        .multipart(form(canonical_fields(), vec![]))
        .send()
        .await
        .unwrap();
    assert_eq!(invalid_file.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        invalid_file.json::<serde_json::Value>().await.unwrap()["detail"],
        "exactly one document is required"
    );
    let health: serde_json::Value = reqwest::get(format!("{}/health", service.base))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["task_count"], 0);

    let accepted: serde_json::Value = no_proxy
        .post(format!("{}/tasks", service.base))
        .header(header::HOST, "Original.Example:8123")
        .header("forwarded", "host=other.test")
        .header("x-forwarded-host", "other.test")
        .multipart(canonical_form())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = accepted["task_id"].as_str().unwrap();
    let status_url = format!("http://Original.Example:8123/tasks/{id}");
    let result_url = format!("{status_url}/result");
    assert_eq!(accepted["status_url"], status_url);
    assert_eq!(accepted["result_url"], result_url);
    let fetched: serde_json::Value = no_proxy
        .get(format!("{}/tasks/{id}", service.base))
        .header(header::HOST, "Different.Example:9000")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(fetched["status_url"], status_url);
    assert_eq!(fetched["result_url"], result_url);
    service.stop().await;
}

pub(crate) fn package_fixture() -> (TempDir, String, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let stem = "Report".to_owned();
    let vlm = root.path().join(&stem).join("vlm");
    std::fs::create_dir_all(vlm.join("images")).unwrap();
    for (name, bytes) in [
        ("Report.md", b"<md>&\n".as_slice()),
        ("Report_middle.json", b"{\"middle\":1}".as_slice()),
        ("Report_model.json", b"{\"model\":1}".as_slice()),
        ("Report_content_list.json", b"[1]".as_slice()),
        ("Report_content_list_v2.json", b"[2]".as_slice()),
        ("layout.pdf", b"no".as_slice()),
    ] {
        std::fs::write(vlm.join(name), bytes).unwrap();
    }
    std::fs::write(vlm.join("images/z.png"), b"z").unwrap();
    std::fs::write(vlm.join("images/a.jpg"), b"a").unwrap();
    let compact = root.path().join("selected.pdf");
    std::fs::write(&compact, b"pdf").unwrap();
    (root, stem, compact)
}
pub(crate) fn selected(zip: bool) -> Selectors {
    Selectors {
        md: true,
        middle: true,
        model: true,
        content: true,
        images: true,
        origin: false,
        zip,
    }
}
