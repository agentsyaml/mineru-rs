use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};

#[derive(Clone)]
pub(super) struct WindowState {
    pub(super) first_two: Arc<Barrier>,
    pub(super) release: Arc<Notify>,
    pub(super) third_layout: Arc<Notify>,
    pub(super) active: Arc<AtomicUsize>,
    pub(super) peak: Arc<AtomicUsize>,
    pub(super) layouts: Arc<AtomicUsize>,
    pub(super) admission_limit: usize,
    pub(super) ignored: usize,
}

pub(super) async fn window_client(state: WindowState) -> MinerUVlmClient {
    window_client_with_concurrency(state, 2).await
}

pub(super) async fn window_client_incremental(state: WindowState) -> MinerUVlmClient {
    window_client_with_concurrency_and_config(
        state,
        2,
        MinerUVlmConfig {
            incremental_priority: true,
            ..Default::default()
        },
    )
    .await
}

pub(super) async fn window_client_with_layout(
    state: WindowState,
    layout: (u32, u32),
) -> MinerUVlmClient {
    let app = Router::new()
        .route("/v1/chat/completions", post(window_chat))
        .with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    MinerUVlmClient::connect(
        VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            max_concurrency: 2,
            ..Default::default()
        },
        MinerUVlmConfig {
            layout_image_size: layout,
            ..Default::default()
        },
    )
    .await
    .unwrap()
}

pub(super) async fn window_client_with_concurrency(
    state: WindowState,
    max_concurrency: usize,
) -> MinerUVlmClient {
    window_client_with_concurrency_and_config(state, max_concurrency, MinerUVlmConfig::default())
        .await
}

pub(super) async fn window_client_with_concurrency_and_config(
    state: WindowState,
    max_concurrency: usize,
    config: MinerUVlmConfig,
) -> MinerUVlmClient {
    let app = Router::new()
        .route("/v1/chat/completions", post(window_chat))
        .with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    MinerUVlmClient::connect(
        VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            max_concurrency,
            ..Default::default()
        },
        config,
    )
    .await
    .unwrap()
}

pub(super) async fn window_chat(
    State(state): State<WindowState>,
    Json(request): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    let active = state.active.fetch_add(1, Ordering::SeqCst) + 1;
    state.peak.fetch_max(active, Ordering::SeqCst);
    let layout = request.to_string().contains("Layout Detection");
    let content = if layout {
        let admission = state.layouts.fetch_add(1, Ordering::SeqCst);
        if admission < state.admission_limit {
            let released = state.release.notified();
            tokio::pin!(released);
            let _ = released.as_mut().enable();
            state.first_two.wait().await;
            released.await;
        } else if admission == state.admission_limit {
            state.third_layout.notify_one();
        }
        let (left, right) =
            if let Some(priority) = request.get("priority").and_then(serde_json::Value::as_i64) {
                (priority, priority + 1)
            } else {
                let data_url = request["messages"][1]["content"][0]["image_url"]["url"]
                    .as_str()
                    .unwrap();
                let bytes = STANDARD
                    .decode(data_url.rsplit(',').next().unwrap())
                    .unwrap();
                let page = image::load_from_memory(&bytes)
                    .unwrap()
                    .to_rgb8()
                    .get_pixel(0, 0)[0] as i64;
                ((page + 1) * 100, (page + 1) * 100 + 50)
            };
        format!(
            "<|box_start|>{left} 0 {right} 1000<|box_end|><|ref_start|>text<|ref_end|><|rotate_up|>"
        )
    } else {
        "  raw semantic  ".into()
    };
    state.active.fetch_sub(1, Ordering::SeqCst);
    Json(
        json!({"ignored":"x".repeat(state.ignored),"choices":[{"finish_reason":"stop","message":{"content":content}}]}),
    )
}

pub(super) fn window_state() -> WindowState {
    WindowState {
        // Two handlers plus the test make admission deterministic.
        first_two: Arc::new(Barrier::new(3)),
        release: Arc::new(Notify::new()),
        third_layout: Arc::new(Notify::new()),
        active: Arc::new(AtomicUsize::new(0)),
        peak: Arc::new(AtomicUsize::new(0)),
        layouts: Arc::new(AtomicUsize::new(0)),
        admission_limit: 2,
        ignored: 0,
    }
}

pub(super) fn window_state_with_admission_limit(limit: usize) -> WindowState {
    WindowState {
        first_two: Arc::new(Barrier::new(limit + 1)),
        release: Arc::new(Notify::new()),
        third_layout: Arc::new(Notify::new()),
        active: Arc::new(AtomicUsize::new(0)),
        peak: Arc::new(AtomicUsize::new(0)),
        layouts: Arc::new(AtomicUsize::new(0)),
        admission_limit: limit,
        ignored: 0,
    }
}

#[derive(Clone)]
pub(super) struct FailWindowState {
    pub(super) entered: Arc<Barrier>,
    pub(super) pending: Arc<Notify>,
    pub(super) later: Arc<Notify>,
    pub(super) failures: Arc<AtomicUsize>,
}

pub(super) async fn fail_window_client(state: FailWindowState) -> MinerUVlmClient {
    fail_window_client_with_concurrency(state, 2).await
}

pub(super) async fn fail_window_client_with_concurrency(
    state: FailWindowState,
    max_concurrency: usize,
) -> MinerUVlmClient {
    let app = Router::new()
        .route("/v1/chat/completions", post(fail_window_chat))
        .with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    MinerUVlmClient::connect(
        VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            max_concurrency,
            ..Default::default()
        },
        MinerUVlmConfig::default(),
    )
    .await
    .unwrap()
}

pub(super) async fn fail_window_chat(
    State(state): State<FailWindowState>,
    Json(_request): Json<serde_json::Value>,
) -> axum::response::Response {
    let admission = state.failures.fetch_add(1, Ordering::SeqCst);
    if admission < 2 {
        state.entered.wait().await;
        if admission == 0 {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        state.pending.notified().await;
    } else {
        state.later.notify_one();
    }
    Json(json!({"choices":[{"finish_reason":"stop","message":{"content":""}}]})).into_response()
}
