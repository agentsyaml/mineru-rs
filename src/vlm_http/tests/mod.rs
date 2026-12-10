use std::sync::{Arc, Mutex};

use axum::{Json, Router, routing::post};
use serde_json::{Value, json};

use crate::{SamplingParams, VlmHttpClient, VlmHttpConfig, VlmRequest};

mod client;
mod images;
mod official_retry;
mod official_temperature;
mod quality;
mod request;
mod response;
mod retry;
mod worker;

async fn official_test_client(body: String, max_response_bytes: usize) -> VlmHttpClient {
    let app = Router::new().route(
        "/v1/chat/completions",
        post(move || {
            let body = body.clone();
            async move { ([("content-type", "application/json")], body) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    VlmHttpClient::connect(VlmHttpConfig {
        server_url: Some(format!("http://{address}").parse().unwrap()),
        model_name: Some("mock".into()),
        skip_model_name_checking: true,
        max_retries: 0,
        max_response_bytes,
        ..Default::default()
    })
    .await
    .unwrap()
}

async fn official_sequence_client(
    replies: Vec<Value>,
    temperature_retry: bool,
) -> (VlmHttpClient, Arc<Mutex<Vec<Value>>>) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let remaining = Arc::new(Mutex::new(replies));
    let app = Router::new().route(
        "/v1/chat/completions",
        post({
            let requests = Arc::clone(&requests);
            let remaining = Arc::clone(&remaining);
            move |Json(request): Json<Value>| {
                let requests = Arc::clone(&requests);
                let remaining = Arc::clone(&remaining);
                async move {
                    requests.lock().unwrap().push(request);
                    Json(remaining.lock().unwrap().remove(0))
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = VlmHttpClient::connect_with_temperature_retry(
        VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            ..Default::default()
        },
        temperature_retry,
    )
    .await
    .unwrap();
    (client, requests)
}

fn official_request(temperature: f32) -> VlmRequest {
    official_request_with_sampling(SamplingParams {
        temperature: Some(temperature),
        top_p: Some(0.01),
        top_k: Some(1),
        presence_penalty: Some(0.0),
        frequency_penalty: Some(0.0),
        repetition_penalty: Some(1.0),
        no_repeat_ngram_size: Some(100),
        ..Default::default()
    })
}

fn official_request_with_sampling(sampling: SamplingParams) -> VlmRequest {
    VlmRequest {
        sampling: Some(sampling),
        ..Default::default()
    }
}

fn official_reply(text: &str) -> Value {
    json!({
        "choices": [{"finish_reason": "stop", "message": {"content": text}}]
    })
}
