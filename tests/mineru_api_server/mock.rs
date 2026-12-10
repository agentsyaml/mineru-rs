use axum::{Json, extract::State};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use tokio::sync::{Mutex as TokioMutex, oneshot};

#[derive(Clone)]
pub(crate) struct Mock {
    pub(crate) entered: Arc<Mutex<Option<oneshot::Sender<()>>>>,
    pub(crate) release: Arc<TokioMutex<Option<oneshot::Receiver<()>>>>,
    pub(crate) chats: Arc<AtomicUsize>,
}
pub(crate) async fn models(State(mock): State<Mock>) -> Json<Value> {
    if let Some(tx) = mock.entered.lock().unwrap().take() {
        let _ = tx.send(());
    }
    if let Some(rx) = mock.release.lock().await.take() {
        let _ = rx.await;
    }
    Json(json!({"data":[{"id":"mock"}]}))
}
pub(crate) async fn chat(State(mock): State<Mock>, Json(request): Json<Value>) -> Json<Value> {
    mock.chats.fetch_add(1, Ordering::SeqCst);
    let text = if request.to_string().to_ascii_lowercase().contains("layout") {
        "<|box_start|>0 0 1000 1000<|box_end|><|ref_start|>text<|ref_end|><|rotate_up|>"
    } else {
        "recognized"
    };
    Json(json!({"choices":[{"finish_reason":"stop","message":{"content":text}}]}))
}
