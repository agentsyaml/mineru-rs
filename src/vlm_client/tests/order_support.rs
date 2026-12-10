use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};

use super::fixtures::gradient_page;

// Deterministic two-phase mock: semantic replies are keyed by the decoded crop's top-left
// pixel, so reply content identifies the candidate regardless of request arrival order.
#[derive(Clone)]
pub(super) struct OrderState {
    pub(super) semantic: Arc<AtomicUsize>,
}

pub(super) async fn order_chat(
    State(state): State<OrderState>,
    Json(request): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    let layout = request.to_string().contains("Layout Detection");
    let content = if layout {
        "<|box_start|>0 0 300 1000<|box_end|><|ref_start|>text<|ref_end|><|rotate_up|><|box_start|>300 0 600 1000<|box_end|><|ref_start|>text<|ref_end|><|rotate_up|><|box_start|>600 0 1000 1000<|box_end|><|ref_start|>text<|ref_end|><|rotate_up|>".into()
    } else {
        state.semantic.fetch_add(1, Ordering::SeqCst);
        let data_url = request["messages"][1]["content"][0]["image_url"]["url"]
            .as_str()
            .unwrap();
        let bytes = STANDARD
            .decode(data_url.rsplit(',').next().unwrap())
            .unwrap();
        let page = image::load_from_memory(&bytes).unwrap().to_rgb8();
        format!("reply-{}", page.get_pixel(0, 0)[0])
    };
    Json(json!({"choices":[{"finish_reason":"stop","message":{"content":content}}]}))
}

pub(super) async fn order_client_with_model(
    concurrency_model: ConcurrencyModel,
) -> (MinerUVlmClient, Arc<AtomicUsize>) {
    let state = OrderState {
        semantic: Arc::new(AtomicUsize::new(0)),
    };
    let app = Router::new()
        .route("/v1/chat/completions", post(order_chat))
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
    (client, state.semantic)
}

pub(super) async fn order_page(
    client: MinerUVlmClient,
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
            3,
            3,
            1 << 20,
            1 << 20,
            1 << 20,
            1 << 20,
            Instant::now() + Duration::from_secs(10),
        )
        .await
        .map(|mut pages| pages.remove(0))
}
