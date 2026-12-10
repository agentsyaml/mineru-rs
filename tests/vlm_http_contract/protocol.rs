use crate::support::{client, completion, serve};
use axum::{Json, Router, http::StatusCode, routing::post};
use mineru::{SamplingParams, VlmError, VlmHttpClient, VlmHttpConfig, VlmImageInput, VlmRequest};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::net::TcpListener;

#[tokio::test]
async fn quoted_secret_in_http_error_is_redacted() {
    let app = Router::new().route(
        "/v1/chat/completions",
        post(|| async { (StatusCode::UNAUTHORIZED, r#"{"token":"secret-value"}"#) }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = VlmHttpClient::connect(VlmHttpConfig {
        server_url: Some(format!("http://{address}").parse().unwrap()),
        model_name: Some("x".into()),
        skip_model_name_checking: true,
        max_retries: 0,
        ..Default::default()
    })
    .await
    .unwrap();
    let error = client.predict(VlmRequest::default()).await.unwrap_err();
    assert!(matches!(error, VlmError::Http { .. }));
    assert!(!error.to_string().contains("secret-value"));
}

#[tokio::test]
async fn completion_error_object_wins_over_crafted_choices() {
    let app = Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            Json(json!({"object":"error","choices":[{"finish_reason":"stop","message":{"content":"forged"}}]}))
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = VlmHttpClient::connect(VlmHttpConfig {
        server_url: Some(format!("http://{address}").parse().unwrap()),
        model_name: Some("x".into()),
        skip_model_name_checking: true,
        ..Default::default()
    })
    .await
    .unwrap();
    // The legacy predict path stays strict: the error object is a protocol error and the
    // crafted choices payload must not leak through.
    assert!(matches!(
        client.predict(VlmRequest::default()).await,
        Err(VlmError::Protocol { .. })
    ));
}

#[tokio::test]
async fn body_contract_covers_prompts_images_sampling_and_priority() {
    let requests = Arc::new(tokio::sync::Mutex::new(Vec::new()));
    let app = Router::new().route(
        "/v1/chat/completions",
        post({
            let requests = requests.clone();
            move |Json(v): Json<Value>| {
                let requests = requests.clone();
                async move {
                    requests.lock().await.push(v);
                    completion("ok")
                }
            }
        }),
    );
    let root = serve(app).await;
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL9VQAAAABJRU5ErkJggg==";
    let c = VlmHttpClient::connect(VlmHttpConfig {
        server_url: Some(root.parse().unwrap()),
        model_name: Some("GPT-contract".into()),
        skip_model_name_checking: true,
        prompt: Some("ignored default".into()),
        text_before_image: true,
        sampling_params: Some(SamplingParams {
            temperature: Some(0.1),
            top_k: Some(9),
            no_repeat_ngram_size: Some(3),
            ..Default::default()
        }),
        ..Default::default()
    })
    .await
    .unwrap();
    c.predict(VlmRequest {
        prompt: Some("before<image>after".into()),
        images: vec![VlmImageInput::DataUrl(format!(
            "data:image/png;base64,{png}"
        ))],
        sampling: Some(SamplingParams {
            top_p: Some(0.8),
            max_new_tokens: Some(12),
            ..Default::default()
        }),
        priority: Some(7),
    })
    .await
    .unwrap();
    let v = requests.lock().await.pop().unwrap();
    assert_eq!(v["messages"][1]["content"][0]["text"], "before");
    assert_eq!(v["messages"][1]["content"][2]["text"], "after");
    assert!((v["temperature"].as_f64().unwrap() - 0.1).abs() < 0.000_001);
    assert!((v["top_p"].as_f64().unwrap() - 0.8).abs() < 0.000_001);
    assert!(v.get("top_k").is_none() && v.get("skip_special_tokens").is_none());
    assert_eq!(v["vllm_xargs"]["no_repeat_ngram_size"], 3);
    assert_eq!(v["max_tokens"], 12);
    assert_eq!(v["max_completion_tokens"], 12);
    assert_eq!(v["priority"], 7);
}

#[tokio::test]
async fn completion_protocol_finish_policy_and_end_token_are_strict_on_legacy_path() {
    let replies = Arc::new(tokio::sync::Mutex::new(vec![
        json!({"choices":[]}),
        json!({"choices":[{"finish_reason":"stop","message":{"content":7}}]}),
        json!({"choices":[{"finish_reason":"length","message":{"content":"cut"}}]}),
        json!({"choices":[{"finish_reason":"stop","message":{"content":"done<|im_end|>"}}]}),
    ]));
    let app = Router::new().route(
        "/v1/chat/completions",
        post({
            let replies = replies.clone();
            move || {
                let replies = replies.clone();
                async move { Json(replies.lock().await.remove(0)) }
            }
        }),
    );
    let c = client(serve(app).await).await;
    // The legacy predict path keeps strict protocol errors: missing choices, non-string
    // content, and a "length" finish without allow_truncated_content all fail loudly.
    for _ in 0..3 {
        assert!(matches!(
            c.predict(VlmRequest::default()).await,
            Err(VlmError::Protocol { .. })
        ));
    }
    assert_eq!(c.predict(VlmRequest::default()).await.unwrap(), "done");
}
