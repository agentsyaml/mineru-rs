use axum::{Json, Router};
use mineru::{VlmHttpClient, VlmHttpConfig};
use serde_json::{Value, json};
use tokio::net::TcpListener;

pub(crate) async fn serve(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{address}")
}

pub(crate) async fn client(base: String) -> VlmHttpClient {
    VlmHttpClient::connect(VlmHttpConfig {
        server_url: Some(base.parse().unwrap()),
        model_name: Some("model".into()),
        skip_model_name_checking: true,
        max_retries: 0,
        ..Default::default()
    })
    .await
    .unwrap()
}

pub(crate) fn completion(text: impl Into<Value>) -> Json<Value> {
    Json(json!({"choices":[{"finish_reason":"stop","message":{"content":text.into()}}]}))
}
