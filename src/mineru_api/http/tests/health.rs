use super::*;
#[tokio::test]
async fn health_validates_http_and_payloads() {
    let good = server(Router::new().route("/health", get(|| async { Json(json!({"status":"healthy","protocol_version":2,"max_concurrent_requests":2,"processing_window_size":-1})) }))).await;
    assert_eq!(
        MineruApiClient::new(&format!("{good}///"))
            .unwrap()
            .health()
            .await
            .unwrap()
            .processing_window_size,
        1
    );
    for body in [
        json!({"status":"bad"}),
        json!({"status":"healthy","protocol_version":1,"max_concurrent_requests":1,"processing_window_size":1}),
        json!({"status":"healthy","protocol_version":2,"max_concurrent_requests":true,"processing_window_size":1}),
    ] {
        let base = server(Router::new().route(
            "/health",
            get(move || {
                let body = body.clone();
                async move { Json(body) }
            }),
        ))
        .await;
        assert!(MineruApiClient::new(&base).unwrap().health().await.is_err());
    }
    let bad = server(Router::new().route(
        "/health",
        get(|| async { (StatusCode::INTERNAL_SERVER_ERROR, "token=secret") }),
    ))
    .await;
    let error = MineruApiClient::new(&bad)
        .unwrap()
        .health()
        .await
        .unwrap_err();
    assert!(error.len() <= DIAG_BODY_CAP + 64 && !error.contains("secret"));
}
#[tokio::test]
async fn health_rejects_malformed_oversized_and_sanitized_bodies_and_times_out() {
    for body in [
        "token=secret not-json".to_owned(),
        "x".repeat(DIAG_BODY_CAP + 1),
    ] {
        let base = server(Router::new().route(
            "/health",
            get(move || {
                let body = body.clone();
                async move { (StatusCode::OK, body) }
            }),
        ))
        .await;
        let error = MineruApiClient::new(&base)
            .unwrap()
            .health()
            .await
            .unwrap_err();
        assert!(!error.contains("secret"));
    }
    let base = server(Router::new().route(
        "/health",
        get(|| async {
            tokio::time::sleep(Duration::from_millis(30)).await;
            (StatusCode::OK, "{}")
        }),
    ))
    .await;
    assert_eq!(
        MineruApiClient::with_timing(
            &base,
            Timing {
                acquisition: Duration::from_millis(5),
                send: Duration::from_millis(50),
                interval: Duration::from_millis(1)
            }
        )
        .health()
        .await,
        Err("response acquisition timed out".into())
    );
}
