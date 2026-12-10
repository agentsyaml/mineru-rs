use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{Json, Router, http::StatusCode, routing::post};
use serde_json::{Value, json};

use crate::{VlmError, VlmHttpClient, VlmHttpConfig, VlmRequest, vlm_http::ByteBudget};

use super::{official_reply, official_request, official_sequence_client, official_test_client};

#[tokio::test]
async fn transport_retry_budget_resets_for_each_temperature_request() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let attempts = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route(
        "/v1/chat/completions",
        post({
            let requests = Arc::clone(&requests);
            let attempts = Arc::clone(&attempts);
            move |Json(request): Json<Value>| {
                let requests = Arc::clone(&requests);
                let attempts = Arc::clone(&attempts);
                async move {
                    requests.lock().unwrap().push(request);
                    let attempt = attempts.fetch_add(1, Ordering::SeqCst);
                    let reply = if attempt == 1 {
                        official_reply("")
                    } else {
                        official_reply("usable")
                    };
                    if matches!(attempt, 0 | 2) {
                        (
                            StatusCode::SERVICE_UNAVAILABLE,
                            Json(json!({"error": "retry"})),
                        )
                    } else {
                        (StatusCode::OK, Json(reply))
                    }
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
            max_retries: 1,
            retry_backoff_factor: 0.0,
            ..Default::default()
        },
        true,
    )
    .await
    .unwrap();
    let (_, _, warnings) = client
        .predict_official_budgeted_with_stage(
            official_request(0.0),
            1024,
            None,
            tokio::time::Instant::now() + Duration::from_secs(5),
            "semantic",
        )
        .await
        .unwrap();
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    assert_eq!(requests[0]["temperature"], 0.0);
    assert_eq!(requests[1]["temperature"], 0.0);
    assert!((requests[2]["temperature"].as_f64().unwrap() - 0.2).abs() < 0.000_001);
    assert!((requests[3]["temperature"].as_f64().unwrap() - 0.2).abs() < 0.000_001);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("stage=semantic"));
}

#[tokio::test]
async fn ordinary_predict_ignores_the_official_temperature_retry() {
    let (client, requests) =
        official_sequence_client(vec![official_reply(""), official_reply("")], true).await;
    assert_eq!(client.predict(official_request(0.0)).await.unwrap(), "");
    assert_eq!(
        client
            .batch_predict(vec![official_request(0.0)])
            .await
            .unwrap(),
        [""]
    );
    assert_eq!(requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn official_temperature_retry_warms_in_fixed_steps_and_stops_on_success() {
    let (client, requests) =
        official_sequence_client(vec![official_reply(""), official_reply("usable")], true).await;
    let (_, _, warnings) = client
        .predict_official_budgeted(
            official_request(0.0),
            1024,
            None,
            tokio::time::Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap();
    let requests = requests.lock().unwrap();
    let temperatures = requests
        .iter()
        .map(|request| request["temperature"].as_f64().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(temperatures.len(), 2);
    assert!((temperatures[0] - 0.0).abs() < 0.000_001);
    assert!((temperatures[1] - 0.2).abs() < 0.000_001);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("stage=official"));
}

#[tokio::test]
async fn official_temperature_retry_covers_quality_failures_and_temperature_boundaries() {
    for bad in [
        "",
        "replacement\u{FFFD}",
        "clean\u{0001}text",
        "abcdefghabcdefghabcdefgh",
    ] {
        let (client, requests) =
            official_sequence_client(vec![official_reply(bad), official_reply("usable")], true)
                .await;
        client
            .predict_official_budgeted(
                official_request(0.9),
                1024,
                None,
                tokio::time::Instant::now() + Duration::from_secs(2),
            )
            .await
            .unwrap();
        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert!((requests[0]["temperature"].as_f64().unwrap() - 0.9).abs() < 0.000_001);
        assert!((requests[1]["temperature"].as_f64().unwrap() - 1.0).abs() < 0.000_001);
    }

    let (client, requests) = official_sequence_client(vec![official_reply("")], true).await;
    client
        .predict_official_budgeted(
            official_request(1.0),
            1024,
            None,
            tokio::time::Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap();
    assert_eq!(requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn official_temperature_retry_stops_at_one_after_all_failures() {
    let (client, requests) =
        official_sequence_client((0..6).map(|_| official_reply("")).collect(), true).await;
    client
        .predict_official_budgeted(
            official_request(0.0),
            1024,
            None,
            tokio::time::Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap();
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 6);
    assert_eq!(requests[5]["temperature"], 1.0);
}

#[tokio::test]
async fn official_temperature_retry_does_not_start_after_deadline() {
    let hits = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route(
        "/v1/chat/completions",
        post({
            let hits = Arc::clone(&hits);
            move || {
                let hits = Arc::clone(&hits);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    Json(official_reply(""))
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
        true,
    )
    .await
    .unwrap();
    assert!(matches!(
        client
            .predict_official_budgeted(
                official_request(0.0),
                1024,
                None,
                tokio::time::Instant::now() + Duration::from_millis(20),
            )
            .await,
        Err(VlmError::Timeout { .. })
    ));
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn official_response_cap_and_shared_raw_budget_are_independent() {
    let body = serde_json::json!({"choices":[{"finish_reason":"stop","message":{"content":"x".repeat(128)}}]}).to_string();
    let oversized = official_test_client(body.clone(), body.len() - 1).await;
    let high_budget = Arc::new(ByteBudget::new(8 * 1024 * 1024 * 1024));
    assert!(matches!(
        oversized
            .predict_official_budgeted(
                VlmRequest::default(),
                oversized.config.max_response_bytes,
                Some(high_budget),
                tokio::time::Instant::now() + Duration::from_secs(2),
            )
            .await,
        Err(VlmError::LimitExceeded { resource: "response", limit, .. }) if limit == body.len() as u64 - 1
    ));

    let client = official_test_client(body.clone(), body.len()).await;
    let raw = Arc::new(ByteBudget::new(body.len() as u64 * 2 - 1));
    client
        .predict_official_budgeted(
            VlmRequest::default(),
            client.config.max_response_bytes,
            Some(Arc::clone(&raw)),
            tokio::time::Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap();
    assert!(matches!(
        client
            .predict_official_budgeted(
                VlmRequest::default(),
                client.config.max_response_bytes,
                Some(raw),
                tokio::time::Instant::now() + Duration::from_secs(2),
            )
            .await,
        Err(VlmError::LimitExceeded { resource: "response", limit, actual })
            if limit == body.len() as u64 * 2 - 1 && actual == body.len() as u64 * 2
    ));
}
