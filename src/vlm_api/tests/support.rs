use super::fixtures::nested_fixture;
use super::*;

pub(crate) struct TestService {
    pub(crate) base: String,
    pub(crate) output: PathBuf,
    pub(crate) root: TempDir,
    pub(crate) stop: oneshot::Sender<()>,
    pub(crate) task: tokio::task::JoinHandle<Result<(), std::io::Error>>,
}
impl TestService {
    pub(crate) async fn stop(self) {
        let _ = self.stop.send(());
        assert!(
            tokio::time::timeout(Duration::from_secs(2), self.task)
                .await
                .unwrap()
                .unwrap()
                .is_ok()
        );
        drop(self.root);
    }
}
pub(crate) async fn test_service_with(
    limits: RequestLimits,
    record_cap: usize,
    concurrency: usize,
    http: VlmHttpConfig,
    retention: Duration,
    cleanup_interval: Duration,
) -> TestService {
    let root = tempfile::tempdir().unwrap();
    let output = root.path().join("tasks");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = oneshot::channel();
    let config = ServiceConfig::new(
        concurrency,
        output.clone(),
        OfficialPdfOptions::default(),
        None,
        None,
    )
    .unwrap()
    .test_limits(limits, record_cap, retention, cleanup_interval)
    .test_http(http);
    let task = tokio::spawn(serve(listener, config, async move {
        let _ = stopped.await;
    }));
    TestService {
        base,
        output,
        root,
        stop,
        task,
    }
}
pub(crate) async fn test_service(limits: RequestLimits, record_cap: usize) -> TestService {
    test_service_with(
        limits,
        record_cap,
        3,
        VlmHttpConfig {
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            http_timeout: Duration::from_secs(10),
            connect_timeout: Duration::from_secs(1),
            ..Default::default()
        },
        RETENTION,
        CLEANUP_INTERVAL,
    )
    .await
}
pub(crate) async fn test_service_events(events: Option<ProgressCallback>) -> TestService {
    let root = tempfile::tempdir().unwrap();
    let output = root.path().join("tasks");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = oneshot::channel();
    let mut config =
        ServiceConfig::new(1, output.clone(), OfficialPdfOptions::default(), None, None)
            .unwrap()
            .test_limits(pdf_limits(), 3, RETENTION, CLEANUP_INTERVAL)
            .test_http(VlmHttpConfig {
                model_name: Some("mock".into()),
                skip_model_name_checking: true,
                max_retries: 0,
                http_timeout: Duration::from_secs(10),
                connect_timeout: Duration::from_secs(1),
                ..Default::default()
            });
    if let Some(events) = events {
        config = config.progress_callback(events);
    }
    let task = tokio::spawn(serve(listener, config, async move {
        let _ = stopped.await;
    }));
    TestService {
        base,
        output,
        root,
        stop,
        task,
    }
}
pub(crate) async fn test_service_one(limits: RequestLimits, record_cap: usize) -> TestService {
    test_service_with(
        limits,
        record_cap,
        1,
        VlmHttpConfig {
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            http_timeout: Duration::from_secs(10),
            connect_timeout: Duration::from_secs(1),
            ..Default::default()
        },
        RETENTION,
        CLEANUP_INTERVAL,
    )
    .await
}
pub(crate) async fn test_service_office(
    limits: RequestLimits,
    workers: OfficeWorkers,
) -> TestService {
    let root = tempfile::tempdir().unwrap();
    let output = root.path().join("tasks");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = oneshot::channel();
    let config = ServiceConfig::new(3, output.clone(), OfficialPdfOptions::default(), None, None)
        .unwrap()
        .test_limits(limits, 3, RETENTION, CLEANUP_INTERVAL)
        .test_http(VlmHttpConfig {
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            http_timeout: Duration::from_secs(10),
            connect_timeout: Duration::from_secs(1),
            ..Default::default()
        })
        .test_office(workers);
    let task = tokio::spawn(serve(listener, config, async move {
        let _ = stopped.await;
    }));
    TestService {
        base,
        output,
        root,
        stop,
        task,
    }
}
pub(crate) async fn test_service_office_events(events: ProgressCallback) -> TestService {
    let root = tempfile::tempdir().unwrap();
    let output = root.path().join("tasks");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = oneshot::channel();
    let config = ServiceConfig::new(1, output.clone(), OfficialPdfOptions::default(), None, None)
        .unwrap()
        .test_limits(pdf_limits(), 3, RETENTION, CLEANUP_INTERVAL)
        .test_http(VlmHttpConfig {
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            http_timeout: Duration::from_secs(10),
            connect_timeout: Duration::from_secs(1),
            ..Default::default()
        })
        .test_office(OfficeWorkers::with_test_executable(
            std::env::current_exe().unwrap(),
        ))
        .progress_callback(events);
    let task = tokio::spawn(serve(listener, config, async move {
        let _ = stopped.await;
    }));
    TestService {
        base,
        output,
        root,
        stop,
        task,
    }
}
pub(crate) async fn test_service_route(
    limits: RequestLimits,
    record_cap: usize,
    concurrency: usize,
    route: OfficialPdfOptions,
    http: VlmHttpConfig,
) -> TestService {
    let root = tempfile::tempdir().unwrap();
    let output = root.path().join("tasks");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = oneshot::channel();
    let config = ServiceConfig::new(concurrency, output.clone(), route, None, None)
        .unwrap()
        .test_limits(limits, record_cap, RETENTION, CLEANUP_INTERVAL)
        .test_http(http);
    let task = tokio::spawn(serve(listener, config, async move {
        let _ = stopped.await;
    }));
    TestService {
        base,
        output,
        root,
        stop,
        task,
    }
}
pub(crate) fn limits() -> RequestLimits {
    RequestLimits {
        body: 16 * 1024,
        file: 1024,
        text: 512,
        text_total: 2048,
        fields: 32,
    }
}
pub(crate) fn pdf_limits() -> RequestLimits {
    RequestLimits {
        body: 128 * 1024,
        file: 64 * 1024,
        ..limits()
    }
}
pub(crate) fn canonical_fields() -> Vec<(String, String)> {
    [
        ("lang_list", "en"),
        ("backend", "vlm-http-client"),
        ("effort", "medium"),
        ("parse_method", "auto"),
        ("formula_enable", "true"),
        ("table_enable", "true"),
        ("image_analysis", "true"),
        ("return_md", "true"),
        ("return_middle_json", "true"),
        ("return_model_output", "true"),
        ("return_content_list", "true"),
        ("return_images", "true"),
        ("response_format_zip", "true"),
        ("return_original_file", "true"),
        ("client_side_output_generation", "false"),
        ("start_page_id", "0"),
        ("end_page_id", "0"),
        ("server_url", "http://127.0.0.1:9"),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), v.into()))
    .collect()
}
pub(crate) fn canonical_form() -> Form {
    form(
        canonical_fields(),
        vec![("files", "input.pdf", b"%PDF-x".to_vec())],
    )
}
pub(crate) fn pdf_form(server_url: &str, start: &str, end: &str) -> Form {
    pdf_form_named(server_url, start, end, "input.pdf")
}
pub(crate) fn pdf_form_named(server_url: &str, start: &str, end: &str, filename: &str) -> Form {
    let mut fields = canonical_fields();
    for (key, value) in &mut fields {
        if key == "server_url" {
            *value = server_url.into();
        }
        if key == "start_page_id" {
            *value = start.into();
        }
        if key == "end_page_id" {
            *value = end.into();
        }
    }
    form(fields, vec![("files", filename, nested_fixture())])
}
pub(crate) fn tiny_png() -> Vec<u8> {
    base64::Engine::decode(
        &base64::engine::general_purpose::STANDARD,
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=",
    )
    .unwrap()
}
pub(crate) fn tiny_docx() -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, value) in [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#,
        ),
        (
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#,
        ),
        (
            "word/document.xml",
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body/></w:document>"#,
        ),
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(value.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}
pub(crate) fn mixed_form(server_url: &str, filename: &str, bytes: Vec<u8>) -> Form {
    let mut fields = canonical_fields();
    fields
        .iter_mut()
        .find(|(name, _)| name == "server_url")
        .unwrap()
        .1 = server_url.into();
    form(fields, vec![("files", filename, bytes)])
}
#[derive(Clone)]
pub(crate) struct MockState {
    pub(crate) block: Arc<AtomicBool>,
    pub(crate) entered: Arc<AtomicUsize>,
    pub(crate) release: Arc<tokio::sync::Notify>,
    pub(crate) fail: bool,
}
pub(crate) struct Mock {
    pub(crate) url: String,
    pub(crate) state: MockState,
    pub(crate) stop: oneshot::Sender<()>,
    pub(crate) task: tokio::task::JoinHandle<()>,
}
pub(crate) async fn mock(fail: bool, block: bool) -> Mock {
    async fn chat(
        axum::extract::State(state): axum::extract::State<MockState>,
        Json(request): Json<serde_json::Value>,
    ) -> Response {
        state.entered.fetch_add(1, Ordering::SeqCst);
        if state.block.load(Ordering::SeqCst) {
            state.release.notified().await;
        }
        if state.fail {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        let content = if request.to_string().contains("Layout Detection") {
            "<|box_start|>0 0 1000 1000<|box_end|><|ref_start|>text<|ref_end|><|rotate_up|>"
        } else {
            "recognized"
        };
        Json(json!({"choices":[{"finish_reason":"stop","message":{"content":content}}]}))
            .into_response()
    }
    let state = MockState {
        block: Arc::new(AtomicBool::new(block)),
        entered: Arc::new(AtomicUsize::new(0)),
        release: Arc::new(tokio::sync::Notify::new()),
        fail,
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = oneshot::channel();
    let server_state = state.clone();
    let task = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route("/v1/chat/completions", axum::routing::post(chat))
                .with_state(server_state),
        )
        .with_graceful_shutdown(async move {
            let _ = stopped.await;
        })
        .await
        .unwrap();
    });
    Mock {
        url,
        state,
        stop,
        task,
    }
}
pub(crate) async fn wait_status(url: &str, wanted: &str) -> serde_json::Value {
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let value: serde_json::Value = reqwest::get(url).await.unwrap().json().await.unwrap();
            if value["status"] == wanted {
                return value;
            }
            if matches!(value["status"].as_str(), Some("completed" | "failed")) {
                panic!("unexpected terminal task state while waiting for {wanted}: {value}");
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap()
}
pub(crate) fn form(fields: Vec<(String, String)>, files: Vec<(&str, &str, Vec<u8>)>) -> Form {
    let form = fields
        .into_iter()
        .fold(Form::new(), |form, (name, value)| form.text(name, value));
    files.into_iter().fold(form, |form, (name, file, bytes)| {
        form.part(
            name.to_owned(),
            Part::bytes(bytes).file_name(file.to_owned()),
        )
    })
}
pub(crate) async fn post(service: &TestService, form: Form) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{}/tasks", service.base))
        .multipart(form)
        .send()
        .await
        .unwrap()
}
pub(crate) async fn file_post(service: &TestService, form: Form) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{}/file_parse", service.base))
        .multipart(form)
        .send()
        .await
        .unwrap()
}
pub(crate) fn mixed_sync_form(server_url: &str, filename: &str, bytes: Vec<u8>, zip: bool) -> Form {
    let mut fields = canonical_fields();
    fields
        .iter_mut()
        .find(|(name, _)| name == "server_url")
        .unwrap()
        .1 = server_url.into();
    fields
        .iter_mut()
        .find(|(name, _)| name == "response_format_zip")
        .unwrap()
        .1 = zip.to_string();
    form(fields, vec![("files", filename, bytes)])
}
pub(crate) async fn assert_invalid(service: &TestService, form: Form, expected: StatusCode) {
    assert_eq!(post(service, form).await.status(), expected);
    let health: serde_json::Value = reqwest::get(format!("{}/health", service.base))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["task_count"], 0);
    assert_eq!(std::fs::read_dir(&service.output).unwrap().count(), 0);
}
