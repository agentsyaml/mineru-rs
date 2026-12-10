use crate::support::{completion, serve};
use axum::{Json, Router, http::StatusCode, response::IntoResponse, routing::post};
use mineru::{VlmError, VlmHttpClient, VlmHttpConfig, VlmRequest};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[tokio::test]
async fn retries_once_without_sleep_and_caps_response() {
    let hits = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route(
        "/v1/chat/completions",
        post({
            let hits = hits.clone();
            move || {
                let hits = hits.clone();
                async move {
                    if hits.fetch_add(1, Ordering::Relaxed) == 0 {
                        (
                            StatusCode::TOO_MANY_REQUESTS,
                            [("retry-after", "0")],
                            "busy",
                        )
                            .into_response()
                    } else {
                        completion("ok").into_response()
                    }
                }
            }
        }),
    );
    let root = serve(app).await;
    let c = VlmHttpClient::connect(VlmHttpConfig {
        server_url: Some(root.parse().unwrap()),
        model_name: Some("x".into()),
        skip_model_name_checking: true,
        max_retries: 1,
        ..Default::default()
    })
    .await
    .unwrap();
    assert_eq!(c.predict(VlmRequest::default()).await.unwrap(), "ok");
    assert_eq!(hits.load(Ordering::Relaxed), 2);
    let app = Router::new().route(
        "/v1/chat/completions",
        post(|| async { completion("long") }),
    );
    let c = VlmHttpClient::connect(VlmHttpConfig {
        server_url: Some(serve(app).await.parse().unwrap()),
        model_name: Some("x".into()),
        skip_model_name_checking: true,
        max_response_bytes: 3,
        ..Default::default()
    })
    .await
    .unwrap();
    assert!(matches!(
        c.predict(VlmRequest::default()).await,
        Err(VlmError::LimitExceeded {
            resource: "response",
            ..
        })
    ));
}

#[tokio::test]
async fn unexpected_finish_reason_is_strict_without_retry() {
    let hits = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route(
        "/v1/chat/completions",
        post({
            let hits = hits.clone();
            move || {
                let hits = hits.clone();
                async move {
                    if hits.fetch_add(1, Ordering::Relaxed) == 0 {
                        Json(json!({"choices":[{"finish_reason":"content_filter","message":{"content":""}}]})).into_response()
                    } else {
                        completion("ok").into_response()
                    }
                }
            }
        }),
    );
    let c = VlmHttpClient::connect(VlmHttpConfig {
        server_url: Some(serve(app).await.parse().unwrap()),
        model_name: Some("x".into()),
        skip_model_name_checking: true,
        max_retries: 1,
        retry_backoff_factor: 0.0,
        ..Default::default()
    })
    .await
    .unwrap();
    // The legacy path is strict: an unexpected finish reason is a protocol error and is no
    // longer retried (the retry branch was removed), so no second request is sent.
    assert!(matches!(
        c.predict(VlmRequest::default()).await,
        Err(VlmError::Protocol { .. })
    ));
    assert_eq!(hits.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn transport_retry_budget_applies_without_finish_reason_retries() {
    let hits = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route(
        "/v1/chat/completions",
        post({
            let hits = hits.clone();
            move || {
                let hits = hits.clone();
                async move {
                    match hits.fetch_add(1, Ordering::Relaxed) {
                        0 => (
                            StatusCode::TOO_MANY_REQUESTS,
                            [("retry-after", "0")],
                            "busy",
                        )
                            .into_response(),
                        1 => Json(json!({"choices":[{"finish_reason":"content_filter","message":{"content":""}}]})).into_response(),
                        _ => completion("unexpected third request").into_response(),
                    }
                }
            }
        }),
    );
    let c = VlmHttpClient::connect(VlmHttpConfig {
        server_url: Some(serve(app).await.parse().unwrap()),
        model_name: Some("x".into()),
        skip_model_name_checking: true,
        max_retries: 1,
        retry_backoff_factor: 0.0,
        ..Default::default()
    })
    .await
    .unwrap();
    // The single transport retry is consumed by the 429; the strict content_filter reply is a
    // protocol error (no retry), so the budget is not exhausted on finish-reason retries.
    assert!(matches!(
        c.predict(VlmRequest::default()).await,
        Err(VlmError::Protocol { .. })
    ));
    assert_eq!(hits.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn unexpected_finish_reason_does_not_retry() {
    let hits = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route(
        "/v1/chat/completions",
        post({
            let hits = hits.clone();
            move || {
                let hits = hits.clone();
                async move {
                    hits.fetch_add(1, Ordering::Relaxed);
                    Json(json!({"choices":[{"finish_reason":"content_filter","message":{"content":""}}]}))
                }
            }
        }),
    );
    let c = VlmHttpClient::connect(VlmHttpConfig {
        server_url: Some(serve(app).await.parse().unwrap()),
        model_name: Some("x".into()),
        skip_model_name_checking: true,
        max_retries: 1,
        retry_backoff_factor: 0.0,
        ..Default::default()
    })
    .await
    .unwrap();
    assert!(matches!(
        c.predict(VlmRequest::default()).await,
        Err(VlmError::Protocol { .. })
    ));
    assert_eq!(hits.load(Ordering::Relaxed), 1);
}
