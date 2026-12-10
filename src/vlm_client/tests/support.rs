use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};

use super::fixtures::gradient_page;

#[derive(Clone)]
pub(super) struct MockState {
    pub(super) phases: Arc<Mutex<Vec<String>>>,
    pub(super) active: Arc<AtomicUsize>,
    pub(super) peak: Arc<AtomicUsize>,
    pub(super) layout_active: Arc<AtomicUsize>,
    pub(super) layout_peak: Arc<AtomicUsize>,
    pub(super) requests: Arc<AtomicUsize>,
}

pub(super) async fn mock_client(state: MockState) -> MinerUVlmClient {
    mock_client_with(state, VlmHttpConfig::default(), MinerUVlmConfig::default()).await
}

pub(super) async fn mock_client_incremental(state: MockState) -> MinerUVlmClient {
    mock_client_with(
        state,
        VlmHttpConfig::default(),
        MinerUVlmConfig {
            incremental_priority: true,
            ..Default::default()
        },
    )
    .await
}

pub(super) async fn mock_client_with(
    state: MockState,
    mut http: VlmHttpConfig,
    config: MinerUVlmConfig,
) -> MinerUVlmClient {
    let app = Router::new()
        .route("/v1/chat/completions", post(mock_chat))
        .with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    http.server_url = Some(format!("http://{address}").parse().unwrap());
    http.model_name = Some("mock".into());
    http.skip_model_name_checking = true;
    http.max_retries = 0;
    http.max_concurrency = 2;
    MinerUVlmClient::connect(http, config).await.unwrap()
}

pub(super) async fn mock_chat(
    State(state): State<MockState>,
    Json(request): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    state.requests.fetch_add(1, Ordering::SeqCst);
    let active = state.active.fetch_add(1, Ordering::SeqCst) + 1;
    state.peak.fetch_max(active, Ordering::SeqCst);
    let layout = request.to_string().contains("Layout Detection");
    if layout {
        let active = state.layout_active.fetch_add(1, Ordering::SeqCst) + 1;
        state.layout_peak.fetch_max(active, Ordering::SeqCst);
    }
    state
        .phases
        .lock()
        .await
        .push(if layout { "layout" } else { "extract" }.into());
    sleep(Duration::from_millis(10)).await;
    if layout {
        state.layout_active.fetch_sub(1, Ordering::SeqCst);
    }
    state.active.fetch_sub(1, Ordering::SeqCst);
    let content = if layout {
        if let Some(priority) = request.get("priority").and_then(serde_json::Value::as_i64) {
            format!(
                "<|box_start|>{priority} 0 {} 1<|box_end|><|ref_start|>text<|ref_end|>",
                priority + 1
            )
        } else {
            include_str!("../../../tests/fixtures/vlm/layout.txt").into()
        }
    } else if let Some(priority) = request.get("priority").and_then(serde_json::Value::as_i64) {
        format!("recognized-{priority}")
    } else {
        "recognized".into()
    };
    Json(json!({"choices":[{"finish_reason":"stop","message":{"content":content}}]}))
}

#[derive(Clone)]
pub(super) struct DeletePaths(pub(super) Arc<Vec<std::path::PathBuf>>);

pub(super) async fn delete_paths_chat(
    State(state): State<DeletePaths>,
    Json(request): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    let layout = request.to_string().contains("Layout Detection");
    if layout {
        for path in state.0.iter() {
            let _ = std::fs::remove_file(path);
        }
    }
    let content = if layout {
        "<|box_start|>0 0 1000 1000<|box_end|><|ref_start|>text<|ref_end|>"
    } else {
        "recognized"
    };
    Json(json!({"choices":[{"finish_reason":"stop","message":{"content":content}}]}))
}

pub(super) async fn delete_paths_client(paths: Vec<std::path::PathBuf>) -> MinerUVlmClient {
    let app = Router::new()
        .route("/v1/chat/completions", post(delete_paths_chat))
        .with_state(DeletePaths(Arc::new(paths)));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    MinerUVlmClient::connect(
        VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            ..Default::default()
        },
        MinerUVlmConfig::default(),
    )
    .await
    .unwrap()
}

pub(super) fn mock_state() -> MockState {
    MockState {
        phases: Arc::new(Mutex::new(vec![])),
        active: Arc::new(AtomicUsize::new(0)),
        peak: Arc::new(AtomicUsize::new(0)),
        layout_active: Arc::new(AtomicUsize::new(0)),
        layout_peak: Arc::new(AtomicUsize::new(0)),
        requests: Arc::new(AtomicUsize::new(0)),
    }
}

#[derive(Clone)]
pub(super) struct PipelineState {
    pub(super) arrivals: mpsc::UnboundedSender<usize>,
    pub(super) semantic: Arc<AtomicUsize>,
    pub(super) release: Vec<Arc<Notify>>,
    pub(super) hold: Vec<bool>,
    pub(super) fail: Option<usize>,
    pub(super) active: Arc<AtomicUsize>,
    pub(super) peak: Arc<AtomicUsize>,
}

pub(super) async fn pipeline_chat(
    State(state): State<PipelineState>,
    Json(request): Json<serde_json::Value>,
) -> axum::response::Response {
    if request.to_string().contains("Layout Detection") {
        return Json(json!({"choices":[{"finish_reason":"stop","message":{"content":"<|box_start|>0 0 300 1000<|box_end|><|ref_start|>text<|ref_end|><|rotate_up|><|box_start|>300 0 600 1000<|box_end|><|ref_start|>text<|ref_end|><|rotate_up|><|box_start|>600 0 1000 1000<|box_end|><|ref_start|>text<|ref_end|><|rotate_up|>"}}]})).into_response();
    }
    let index = state.semantic.fetch_add(1, Ordering::SeqCst);
    let active = state.active.fetch_add(1, Ordering::SeqCst) + 1;
    state.peak.fetch_max(active, Ordering::SeqCst);
    let released = state.release[index].notified();
    tokio::pin!(released);
    let _ = released.as_mut().enable();
    let _ = state.arrivals.send(index);
    if state.hold[index] {
        released.await;
    }
    state.active.fetch_sub(1, Ordering::SeqCst);
    if state.fail == Some(index) {
        // Parse-class malformation (invalid JSON in a 200 reply) degrades to a warning on
        // the official path; a 5xx service failure would stay an error and abort instead.
        ([("content-type", "application/json")], "not-json-body").into_response()
    } else {
        // Key the reply on the candidate crop's top-left pixel (like order_chat), so the
        // content is bound to the candidate, not to the arrival order at this mock.
        let data_url = request["messages"][1]["content"][0]["image_url"]["url"]
            .as_str()
            .unwrap();
        let bytes = STANDARD
            .decode(data_url.rsplit(',').next().unwrap())
            .unwrap();
        let page = image::load_from_memory(&bytes).unwrap().to_rgb8();
        let pixel = page.get_pixel(0, 0)[0];
        Json(json!({"choices":[{"finish_reason":"stop","message":{"content":format!("reply-{pixel}")}}]})).into_response()
    }
}

pub(super) async fn pipeline_client(
    hold: &[usize],
    fail: Option<usize>,
) -> (
    MinerUVlmClient,
    PipelineState,
    mpsc::UnboundedReceiver<usize>,
) {
    pipeline_client_with_model(hold, fail, ConcurrencyModel::Classic).await
}

pub(super) async fn pipeline_client_with_model(
    hold: &[usize],
    fail: Option<usize>,
    concurrency_model: ConcurrencyModel,
) -> (
    MinerUVlmClient,
    PipelineState,
    mpsc::UnboundedReceiver<usize>,
) {
    let (arrivals, receiver) = mpsc::unbounded_channel();
    let state = PipelineState {
        arrivals,
        semantic: Arc::new(AtomicUsize::new(0)),
        release: (0..3).map(|_| Arc::new(Notify::new())).collect(),
        hold: (0..3).map(|index| hold.contains(&index)).collect(),
        fail,
        active: Arc::new(AtomicUsize::new(0)),
        peak: Arc::new(AtomicUsize::new(0)),
    };
    let app = Router::new()
        .route("/v1/chat/completions", post(pipeline_chat))
        .with_state(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = MinerUVlmClient::connect(
        VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            max_concurrency: 2,
            ..Default::default()
        },
        MinerUVlmConfig {
            concurrency_model,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    (client, state, receiver)
}

pub(super) async fn pipeline_page(
    client: MinerUVlmClient,
    count: usize,
    batch_bytes: usize,
) -> VlmResult<(
    Vec<ModelBlock>,
    Vec<VlmLayoutBlock>,
    usize,
    usize,
    Vec<String>,
)> {
    pipeline_page_capped(client, 3, count, batch_bytes).await
}

pub(super) async fn pipeline_page_capped(
    client: MinerUVlmClient,
    semantic_cap: usize,
    count: usize,
    batch_bytes: usize,
) -> VlmResult<(
    Vec<ModelBlock>,
    Vec<VlmLayoutBlock>,
    usize,
    usize,
    Vec<String>,
)> {
    client
        .official_two_step_snapshot_window(
            vec![gradient_page()],
            false,
            true,
            true,
            8,
            semantic_cap,
            count,
            1 << 20,
            batch_bytes,
            1 << 20,
            1 << 20,
            Instant::now() + Duration::from_secs(10),
        )
        .await
        .map(|mut pages| pages.remove(0))
}
