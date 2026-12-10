use axum::{
    Json, Router,
    extract::{Request, State},
    response::IntoResponse,
    routing::{get, post},
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};
#[derive(Clone, Default)]
pub(crate) struct Seen(pub(crate) Arc<Mutex<Vec<(String, Value, Option<String>)>>>);

#[derive(Clone)]
pub(crate) struct Mock {
    seen: Seen,
    layout: bool,
    #[cfg_attr(not(unix), allow(dead_code))]
    mutate_output: Option<std::path::PathBuf>,
    fail_after: Option<usize>,
    active: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
}
pub(crate) const THREE_CANDIDATE_LAYOUT: &str = "<|box_start|>1 1 200 200<|box_end|><|ref_start|>equation<|ref_end|><|rotate_up|><|box_start|>250 1 500 200<|box_end|><|ref_start|>table<|ref_end|><|rotate_up|><|box_start|>1 250 200 500<|box_end|><|ref_start|>image<|ref_end|><|rotate_up|>";

pub(crate) async fn mock_with(
    layout: bool,
    mutate_output: Option<std::path::PathBuf>,
) -> (String, Seen) {
    async fn models(State(mock): State<Mock>) -> Json<Value> {
        mock.seen
            .0
            .lock()
            .unwrap()
            .push(("models".into(), json!({}), None));
        #[cfg(unix)]
        if let Some(output) = &mock.mutate_output {
            use std::os::unix::fs::symlink;
            std::fs::create_dir_all(output).unwrap();
            symlink("/", output.join("document")).unwrap();
        }
        Json(json!({"data":[{"id":"discovered"}]}))
    }
    async fn completion(State(mock): State<Mock>, request: Request) -> axum::response::Response {
        let auth = request
            .headers()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let (_, body) = request.into_parts();
        let body = axum::body::to_bytes(body, 16 * 1024 * 1024).await.unwrap();
        let mut calls = mock.seen.0.lock().unwrap();
        calls.push((
            "completion".into(),
            serde_json::from_slice(&body).unwrap(),
            auth,
        ));
        let completion_count = calls
            .iter()
            .filter(|(kind, _, _)| kind == "completion")
            .count();
        drop(calls);
        if mock.fail_after == Some(completion_count) {
            return (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "mock failure",
            )
                .into_response();
        }
        let content = if mock.layout {
            THREE_CANDIDATE_LAYOUT
        } else {
            ""
        };
        Json(json!({"choices":[{"finish_reason":"stop","message":{"content":content}}]}))
            .into_response()
    }
    let seen = Seen::default();
    let app = Router::new()
        .route("/v1/models", get(models))
        .route("/v1/chat/completions", post(completion))
        .with_state(Mock {
            seen: seen.clone(),
            layout,
            mutate_output,
            fail_after: None,
            active: Arc::new(AtomicUsize::new(0)),
            peak: Arc::new(AtomicUsize::new(0)),
        });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{address}"), seen)
}

pub(crate) async fn failing_mock(after: usize) -> (String, Seen) {
    async fn models(State(mock): State<Mock>) -> Json<Value> {
        mock.seen
            .0
            .lock()
            .unwrap()
            .push(("models".into(), json!({}), None));
        Json(json!({"data":[{"id":"mock"}]}))
    }
    async fn completion(State(mock): State<Mock>, request: Request) -> axum::response::Response {
        let (_, body) = request.into_parts();
        let body = axum::body::to_bytes(body, 16 * 1024 * 1024).await.unwrap();
        let mut calls = mock.seen.0.lock().unwrap();
        calls.push((
            "completion".into(),
            serde_json::from_slice(&body).unwrap(),
            None,
        ));
        let count = calls
            .iter()
            .filter(|(kind, _, _)| kind == "completion")
            .count();
        drop(calls);
        if count >= mock.fail_after.unwrap() {
            return (axum::http::StatusCode::BAD_REQUEST, "mock failure").into_response();
        }
        Json(json!({"choices":[{"finish_reason":"stop","message":{"content":""}}]})).into_response()
    }
    let seen = Seen::default();
    let app = Router::new()
        .route("/v1/models", get(models))
        .route("/v1/chat/completions", post(completion))
        .with_state(Mock {
            seen: seen.clone(),
            layout: false,
            mutate_output: None,
            fail_after: Some(after),
            active: Arc::new(AtomicUsize::new(0)),
            peak: Arc::new(AtomicUsize::new(0)),
        });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{address}"), seen)
}

pub(crate) async fn mock() -> (String, Seen) {
    mock_with(false, None).await
}

/// Deterministic multi-candidate mock: every completion is held briefly while the handler
/// tracks active and peak concurrent requests, so the CLI batch admission is observable.
pub(crate) async fn batch_mock() -> (String, Seen, Arc<AtomicUsize>) {
    async fn models(State(mock): State<Mock>) -> Json<Value> {
        mock.seen
            .0
            .lock()
            .unwrap()
            .push(("models".into(), json!({}), None));
        Json(json!({"data":[{"id":"discovered"}]}))
    }
    async fn completion(State(mock): State<Mock>, request: Request) -> axum::response::Response {
        let (_, body) = request.into_parts();
        let body = axum::body::to_bytes(body, 16 * 1024 * 1024).await.unwrap();
        mock.seen.0.lock().unwrap().push((
            "completion".into(),
            serde_json::from_slice(&body).unwrap(),
            None,
        ));
        let active = mock.active.fetch_add(1, Ordering::SeqCst) + 1;
        mock.peak.fetch_max(active, Ordering::SeqCst);
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        mock.active.fetch_sub(1, Ordering::SeqCst);
        Json(json!({"choices":[{"finish_reason":"stop","message":{"content":THREE_CANDIDATE_LAYOUT}}]}))
            .into_response()
    }
    let seen = Seen::default();
    let peak = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route("/v1/models", get(models))
        .route("/v1/chat/completions", post(completion))
        .with_state(Mock {
            seen: seen.clone(),
            layout: true,
            mutate_output: None,
            fail_after: None,
            active: Arc::new(AtomicUsize::new(0)),
            peak: peak.clone(),
        });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{address}"), seen, peak)
}

#[cfg(feature = "office")]
#[derive(Clone, Debug)]
pub(crate) struct MultipartPart {
    pub(crate) name: String,
    pub(crate) filename: Option<String>,
    pub(crate) content_type: Option<String>,
    pub(crate) bytes: Vec<u8>,
}

#[cfg(feature = "office")]
pub(crate) struct ApiState {
    pub(crate) base: String,
    pub(crate) output: std::path::PathBuf,
    pub(crate) barrier: Arc<tokio::sync::Barrier>,
    pub(crate) archives: Arc<std::collections::BTreeMap<String, Vec<u8>>>,
    pub(crate) health: usize,
    pub(crate) tasks: Vec<(String, Vec<MultipartPart>)>,
    pub(crate) statuses: std::collections::BTreeMap<String, usize>,
    pub(crate) results: usize,
    pub(crate) third_after_layouts: bool,
}

#[cfg(feature = "office")]
pub(crate) fn result_zip(stem: &str, kind: &str, extension: &str, origin: &[u8]) -> Vec<u8> {
    use std::io::Write;
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let root = format!("{stem}/{kind}/{stem}");
    zip.start_file(format!("{root}_middle.json"), options)
        .unwrap();
    zip.write_all(br#"{"pdf_info":[{"page_idx":0,"page_size":[200,100],"preproc_blocks":[{"type":"text","bbox":[20,10,150,80]}],"discarded_blocks":[]}]}"#).unwrap();
    zip.start_file(format!("{root}_origin.{extension}"), options)
        .unwrap();
    zip.write_all(origin).unwrap();
    zip.finish().unwrap().into_inner()
}
