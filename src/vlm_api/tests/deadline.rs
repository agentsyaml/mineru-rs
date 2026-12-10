use super::fixtures::far_deadline;
use super::support::mock;
use super::support::pdf_form;
use super::support::pdf_limits;
use super::support::post;
use super::support::test_service_route;
use super::support::wait_status;
use super::*;

#[tokio::test]
#[ignore = "full VLM API lifecycle integration e2e"]
pub(crate) async fn deadline_includes_queue_wait_and_bounds_connect() {
    let deadline = Duration::from_secs(4);
    let mut route = OfficialPdfOptions::default();
    route.total_deadline = deadline;
    let http = VlmHttpConfig {
        model_name: Some("mock".into()),
        skip_model_name_checking: true,
        max_retries: 0,
        http_timeout: Duration::from_secs(5),
        connect_timeout: Duration::from_secs(5),
        ..Default::default()
    };
    let model = mock(false, true).await;
    let service = test_service_route(pdf_limits(), 2, 1, route.clone(), http).await;
    let first: serde_json::Value = post(&service, pdf_form(&model.url, "0", "0"))
        .await
        .json()
        .await
        .unwrap();
    wait_status(first["status_url"].as_str().unwrap(), "processing").await;
    let second_at = Instant::now();
    let second: serde_json::Value = post(&service, pdf_form(&model.url, "0", "0"))
        .await
        .json()
        .await
        .unwrap();
    let queued: serde_json::Value = reqwest::get(second["status_url"].as_str().unwrap())
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(queued["status"], "pending");
    assert!(queued["started_at"].is_null());
    tokio::time::timeout(Duration::from_secs(5), async {
        while model.state.entered.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    wait_status(first["status_url"].as_str().unwrap(), "failed").await;
    assert!(second_at.elapsed() >= deadline.saturating_sub(Duration::from_millis(400)));
    wait_status(second["status_url"].as_str().unwrap(), "failed").await;
    assert!(second_at.elapsed() < deadline + Duration::from_secs(2));
    model.state.block.store(false, Ordering::SeqCst);
    model.state.release.notify_waiters();
    assert!(std::fs::read_dir(&service.output).unwrap().any(|entry| {
        let path = entry.unwrap().path();
        !path.join("result.zip").exists()
            && !path.join("result.json").exists()
            && !path.join("input").exists()
    }));
    service.stop().await;
    let _ = model.stop.send(());
    model.task.await.unwrap();

    #[derive(Clone)]
    struct ModelsState {
        entered: Arc<tokio::sync::Notify>,
        release: Arc<tokio::sync::Notify>,
    }
    async fn models(State(state): State<ModelsState>) -> Response {
        state.entered.notify_one();
        state.release.notified().await;
        Json(json!({"data":[]})).into_response()
    }
    let state = ModelsState {
        entered: Arc::new(tokio::sync::Notify::new()),
        release: Arc::new(tokio::sync::Notify::new()),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = oneshot::channel();
    let server_state = state.clone();
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route("/v1/models", get(models))
                .with_state(server_state),
        )
        .with_graceful_shutdown(async move {
            let _ = stopped.await;
        })
        .await
        .unwrap();
    });
    let api = test_service_route(
        pdf_limits(),
        1,
        1,
        route,
        VlmHttpConfig {
            model_name: None,
            skip_model_name_checking: false,
            max_retries: 0,
            http_timeout: Duration::from_secs(15),
            connect_timeout: Duration::from_secs(15),
            ..Default::default()
        },
    )
    .await;
    let started = Instant::now();
    let task: serde_json::Value = post(&api, pdf_form(&url, "0", "0"))
        .await
        .json()
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), state.entered.notified())
        .await
        .unwrap();
    let failed = wait_status(task["status_url"].as_str().unwrap(), "failed").await;
    assert!(started.elapsed() < deadline + Duration::from_secs(2));
    assert!(
        failed["error"]
            .as_str()
            .is_some_and(|error| !error.is_empty())
    );
    let root = std::fs::read_dir(&api.output)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(
        !root.join("result.zip").exists()
            && !root.join("result.json").exists()
            && !root.join("input").exists()
    );
    api.stop().await;
    state.release.notify_waiters();
    let _ = stop.send(());
    server.await.unwrap();
}

#[test]
pub(crate) fn packaging_origin_path_is_committed_manifest_origin() {
    let root = tempfile::tempdir().unwrap();
    let manifest = OfficialOutputManifest {
        root: root.path().to_owned(),
        stem: "report".into(),
        vlm_dir: root.path().join("nested/office"),
    };
    std::fs::create_dir_all(&manifest.vlm_dir).unwrap();
    std::fs::write(root.path().join("upload.docx"), b"wrong").unwrap();
    let origin = committed_origin(&manifest, DocumentKind::Docx);
    assert_eq!(origin, manifest.vlm_dir.join("report_origin.docx"));
    assert!(origin.starts_with(&manifest.vlm_dir));
}

#[test]
pub(crate) fn failed_cleanup_removes_published_artifacts() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("result.zip"), b"x").unwrap();
    std::fs::write(root.path().join("result.zip.partial"), b"x").unwrap();
    std::fs::create_dir(root.path().join("out")).unwrap();
    cleanup_failure(root.path(), "out");
    assert!(!root.path().join("result.zip").exists());
    assert!(!root.path().join("result.zip.partial").exists());
    assert!(!root.path().join("out").exists());
}

#[test]
pub(crate) fn page_numbers_are_ascii_decimal_only() {
    for value in ["", "+1", " 1", "1 ", "1_0", "١", "-1"] {
        assert!(number(value).is_err(), "{value:?}");
    }
    assert_eq!(number("12"), Ok(12));
    assert!(number("0012").is_err());
}

#[test]
pub(crate) fn selected_end_only_treats_exact_sentinel_as_last_page() {
    assert_eq!(selected_end(99_999, 4), 4);
    assert_eq!(selected_end(100_000, 100_001), 100_000);
    assert_eq!(selected_end(u64::MAX, 4), 4);
    assert_eq!(selected_end(2, 4), 2);
}

#[test]
pub(crate) fn service_config_rejects_invalid_semaphore_capacity() {
    let config = |concurrency| {
        ServiceConfig::new(
            concurrency,
            PathBuf::new(),
            OfficialPdfOptions::default(),
            None,
            None,
        )
    };
    assert!(config(0).is_err());
    assert!(config(Semaphore::MAX_PERMITS).is_ok());
    if let Some(too_many) = Semaphore::MAX_PERMITS.checked_add(1) {
        assert!(config(too_many).is_err());
    }
    let config = config(1).unwrap();
    assert!(!config.public_bind_exposed && !config.allow_public_http_client);
    let config = config.public_policy(true, true);
    assert!(config.public_bind_exposed && config.allow_public_http_client);
    let lifecycle = config
        .clone()
        .task_lifecycle(Duration::ZERO, Duration::from_secs(1))
        .unwrap();
    assert_eq!(lifecycle.retention, Duration::ZERO);
    assert_eq!(lifecycle.cleanup_interval, Duration::from_secs(1));
    assert!(matches!(
        config.task_lifecycle(Duration::ZERO, Duration::ZERO),
        Err(message) if message == "MINERU_API_TASK_CLEANUP_INTERVAL_SECONDS must be positive"
    ));
}

#[test]
pub(crate) fn service_config_page_concurrency_reaches_task_effective_permits() {
    let mut route = OfficialPdfOptions::default();
    route.processing_window_size = 8;
    let configured = ServiceConfig::new(1, PathBuf::new(), route, None, None)
        .unwrap()
        .official_page_concurrency(7)
        .unwrap();
    assert_eq!(configured.official_page_concurrency, 7);
    assert_eq!(
        crate::official_route::effective_page_concurrency(
            configured.official_page_concurrency,
            configured.route.processing_window_size,
        ),
        7
    );
    assert_eq!(
        ServiceConfig::new(1, PathBuf::new(), OfficialPdfOptions::default(), None, None)
            .unwrap()
            .official_page_concurrency,
        64
    );
    // Zero and values above the tokio semaphore capacity are rejected; the removed 1..=8
    // ceiling no longer clamps explicit values.
    for value in [0, tokio::sync::Semaphore::MAX_PERMITS + 1] {
        assert!(configured.clone().official_page_concurrency(value).is_err());
    }
    assert_eq!(
        configured
            .clone()
            .official_page_concurrency(9)
            .unwrap()
            .official_page_concurrency,
        9
    );
}

#[test]
pub(crate) fn request_authority_policy_table() {
    for value in ["127.0.0.1", "ExAmPlE.test:080", "[::1]:80"] {
        assert!(parse_request_authority(value).is_some(), "{value}");
    }
    for value in [
        "",
        "bad host",
        "host,other",
        "@host",
        "host/path",
        "host?x",
        "host#x",
        "[::1",
        "::1",
        "host:",
        "host:no",
        "host:65536",
        ":80",
        "[nope]",
    ] {
        assert!(parse_request_authority(value).is_none(), "{value}");
    }
    assert_eq!(parse_request_authority("host:080").unwrap().1, Some(80));

    let authority = |uri: &str, hosts: &[&[u8]]| {
        let mut request = axum::http::Request::builder().uri(uri).body(()).unwrap();
        for host in hosts {
            request.headers_mut().append(
                header::HOST,
                axum::http::HeaderValue::from_bytes(host).unwrap(),
            );
        }
        request_authority(&request.into_parts().0)
    };
    for (uri, host, expected) in [
        ("/tasks", b"127.0.0.1".as_slice(), "127.0.0.1"),
        ("/tasks", b"ExAmPlE.test:080".as_slice(), "ExAmPlE.test:080"),
        ("/tasks", b"[::1]:80".as_slice(), "[::1]:80"),
        (
            "http://Original.Example:080/tasks",
            b"".as_slice(),
            "Original.Example:080",
        ),
        (
            "http://Original.Example:080/tasks",
            b"original.example:80".as_slice(),
            "Original.Example:080",
        ),
    ] {
        let hosts = (!host.is_empty())
            .then_some(host)
            .into_iter()
            .collect::<Vec<_>>();
        assert_eq!(authority(uri, &hosts).as_deref(), Some(expected));
    }
    for (uri, hosts) in [
        ("/tasks", vec![]),
        ("/tasks", vec![b"one".as_slice(), b"two".as_slice()]),
        ("/tasks", vec![b"\xff".as_slice()]),
        ("/tasks", vec![b"bad/path".as_slice()]),
        ("http://example.test/tasks", vec![b"other.test".as_slice()]),
        (
            "http://example.test:80/tasks",
            vec![b"example.test".as_slice()],
        ),
        (
            "http://example.test/tasks",
            vec![b"example.test:80".as_slice()],
        ),
        ("https://example.test/tasks", vec![]),
        ("ftp://example.test/tasks", vec![]),
        (
            "http://example.test/tasks",
            vec![b"example.test".as_slice(), b"example.test".as_slice()],
        ),
    ] {
        assert!(authority(uri, &hosts).is_none(), "{uri:?} {hosts:?}");
    }
    let mut request = axum::http::Request::builder()
        .uri("/tasks")
        .body(())
        .unwrap();
    request
        .headers_mut()
        .insert("forwarded", "host=other.test".parse().unwrap());
    request
        .headers_mut()
        .insert("x-forwarded-host", "other.test".parse().unwrap());
    request
        .headers_mut()
        .insert(header::HOST, "example.test".parse().unwrap());
    assert_eq!(
        request_authority(&request.into_parts().0).as_deref(),
        Some("example.test")
    );
}

#[test]
pub(crate) fn compact_pdf_rejects_cyclic_parent_references() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("cycle.pdf");
    let output = dir.path().join("out.pdf");
    let mut doc = lopdf::Document::with_version("1.5");
    let root = doc.new_object_id();
    let page = doc.new_object_id();
    doc.objects.insert(
        page,
        dictionary! { "Type" => "Page", "Parent" => page }.into(),
    );
    doc.objects.insert(
        root,
        dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }.into(),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    doc.trailer.set("Root", catalog);
    doc.save(&input).unwrap();
    assert!(compact_pdf(&input, &output, 0, 0, 64 * 1024, far_deadline()).is_err());
}

#[test]
pub(crate) fn task_server_url_overrides_invalid_default_without_inherited_headers() {
    let config = VlmHttpConfig {
        invalid_server_url: true,
        api_key: Some("api-key-secret".into()),
        headers: vec![
            crate::VlmHeader::new("Authorization", "Bearer header-secret").unwrap(),
            crate::VlmHeader::new("X-Trace", "kept").unwrap(),
            crate::VlmHeader::new("AUTHORIZATION", "Basic second-secret").unwrap(),
            crate::VlmHeader::new("X-Api-Key", "header-api-secret").unwrap(),
            crate::VlmHeader::new("Cookie", "session-secret").unwrap(),
        ],
        ..Default::default()
    };
    let config = task_vlm_config(config, Some("http://127.0.0.1:8000")).unwrap();
    assert!(!config.invalid_server_url);
    assert_eq!(config.authorization(), None);
    assert_eq!(config.api_key, None);
    assert!(config.headers.is_empty());
    assert_eq!(
        config.server_url.unwrap().as_str(),
        "http://127.0.0.1:8000/"
    );
}

#[test]
pub(crate) fn task_vlm_config_preserves_headers_without_server_override() {
    let config = VlmHttpConfig {
        headers: vec![crate::VlmHeader::new("X-Trace", "kept").unwrap()],
        ..Default::default()
    };
    let config = task_vlm_config(config, None).unwrap();
    assert_eq!(config.headers.len(), 1);
    assert_eq!(config.headers[0].name(), "X-Trace");
    assert_eq!(config.headers[0].value(), "kept");
}

#[tokio::test]
pub(crate) async fn task_server_override_sends_no_inherited_headers() {
    let seen = Arc::new(Mutex::new(None));
    let captured = seen.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(
        axum::serve(
            listener,
            Router::new().route(
                "/v1/models",
                get(move |headers: axum::http::HeaderMap| {
                    *captured.lock().unwrap() = Some(headers);
                    async { Json(json!({"data":[{"id":"mock"}]})) }
                }),
            ),
        )
        .into_future(),
    );
    let config = task_vlm_config(
        VlmHttpConfig {
            api_key: Some("api-key-secret".into()),
            headers: vec![
                crate::VlmHeader::new("Authorization", "Bearer header-secret").unwrap(),
                crate::VlmHeader::new("X-Trace", "kept").unwrap(),
                crate::VlmHeader::new("AUTHORIZATION", "Basic second-secret").unwrap(),
                crate::VlmHeader::new("X-Api-Key", "header-api-secret").unwrap(),
                crate::VlmHeader::new("Cookie", "session-secret").unwrap(),
            ],
            ..Default::default()
        },
        Some(&url),
    )
    .unwrap();
    MinerUVlmClient::connect_for_task(
        config,
        MinerUVlmConfig::default(),
        crate::TaskWorkLease::default(),
    )
    .await
    .unwrap();
    let headers = seen.lock().unwrap().take().unwrap();
    assert!(headers.get(header::AUTHORIZATION).is_none());
    assert!(headers.get("x-trace").is_none());
    assert!(headers.get("x-api-key").is_none());
    assert!(headers.get(header::COOKIE).is_none());
    server.abort();
}
