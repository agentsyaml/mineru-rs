use super::*;
#[tokio::test]
async fn health_follows_twenty_redirects_but_not_twenty_one() {
    // reqwest's limited(20) permits 20 redirect responses total, including /health -> /redirect/19.
    let base = server(
        Router::new()
            .route("/health", get(|| async { Redirect::temporary("/redirect/19") }))
            .route(
                "/redirect/{remaining}",
                get(|AxumPath(remaining): AxumPath<usize>| async move {
                    if remaining == 0 {
                        (StatusCode::OK, Json(json!({"status":"healthy","protocol_version":2,"max_concurrent_requests":1,"processing_window_size":1}))).into_response()
                    } else {
                        Redirect::temporary(&format!("/redirect/{}", remaining - 1)).into_response()
                    }
                }),
            ),
    )
    .await;
    assert!(MineruApiClient::new(&base).unwrap().health().await.is_ok());
    let base = server(
        Router::new()
            .route(
                "/health",
                get(|| async { Redirect::temporary("/redirect/20") }),
            )
            .route(
                "/redirect/{remaining}",
                get(|AxumPath(remaining): AxumPath<usize>| async move {
                    Redirect::temporary(&format!("/redirect/{}", remaining - 1))
                }),
            ),
    )
    .await;
    assert_eq!(
        MineruApiClient::new(&base).unwrap().health().await,
        Err("request connection failed".into())
    );
}

#[tokio::test]
async fn redirects_reject_userinfo_and_https_downgrade_before_target_request() {
    let userinfo_calls = Arc::new(AtomicUsize::new(0));
    let observed = userinfo_calls.clone();
    let base = server(
        Router::new()
            .route(
                "/health",
                get(|headers: HeaderMap| async move {
                    Redirect::temporary(&format!(
                        "http://user@{}/target",
                        headers["host"].to_str().unwrap()
                    ))
                }),
            )
            .route(
                "/target",
                get(move || {
                    observed.fetch_add(1, Ordering::SeqCst);
                    async { StatusCode::NO_CONTENT }
                }),
            ),
    )
    .await;
    assert!(MineruApiClient::new(&base).unwrap().health().await.is_err());
    assert_eq!(userinfo_calls.load(Ordering::SeqCst), 0);

    let downgrade_calls = Arc::new(AtomicUsize::new(0));
    let observed = downgrade_calls.clone();
    let target = server(Router::new().route(
        "/target",
        get(move || {
            observed.fetch_add(1, Ordering::SeqCst);
            async { StatusCode::NO_CONTENT }
        }),
    ))
    .await;
    let redirect_target = target.clone();
    let source = server(Router::new().route(
        "/start",
        get(move || {
            let redirect_target = redirect_target.clone();
            async move { Redirect::temporary(&format!("{redirect_target}/target")) }
        }),
    ))
    .await;
    let https_origin = url::Url::parse(&target.replacen("http://", "https://", 1)).unwrap();
    let client = Client::builder()
        .no_proxy()
        .redirect(redirect_policy(https_origin))
        .build()
        .unwrap();
    assert!(client.get(format!("{source}/start")).send().await.is_err());
    assert_eq!(downgrade_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn shared_redirect_policy_blocks_cross_origin_before_following() {
    async fn count(
        axum::extract::State(calls): axum::extract::State<Arc<AtomicUsize>>,
    ) -> StatusCode {
        calls.fetch_add(1, Ordering::SeqCst);
        StatusCode::NO_CONTENT
    }

    let calls = Arc::new(AtomicUsize::new(0));
    let attacker = server(
        Router::new()
            .route("/health", get(count))
            .route("/status", get(count))
            .route("/result", get(count))
            .with_state(calls.clone()),
    )
    .await;
    let health_target = attacker.clone();
    let status_target = attacker.clone();
    let result_target = attacker.clone();
    let base = server(
        Router::new()
            .route(
                "/health",
                get(move || {
                    let target = format!("{health_target}/health");
                    async move { Redirect::temporary(&target) }
                }),
            )
            .route(
                "/status",
                get(move || {
                    let target = format!("{status_target}/status");
                    async move { Redirect::temporary(&target) }
                }),
            )
            .route(
                "/result",
                get(move || {
                    let target = format!("{result_target}/result");
                    async move { Redirect::temporary(&target) }
                }),
            ),
    )
    .await;
    let client = MineruApiClient::new(&base).unwrap();
    let health_error = client.health().await.unwrap_err();
    assert_eq!(health_error, "request connection failed");
    let env = RemoteEnv {
        max_concurrent_requests: 1,
        result_timeout_seconds: 1.,
        download_timeout_seconds: 1.,
    };
    let status_error = client
        .poll(&format!("{base}/status"), env, None)
        .await
        .unwrap_err();
    assert_eq!(status_error, "task status request failed");
    let result_error = client
        .download_result_zip(
            &format!("{base}/result"),
            "task",
            env,
            ArchiveLimits::default(),
        )
        .await
        .unwrap_err();
    assert_eq!(result_error, r#""task" result download failed"#);
    for error in [health_error, status_error, result_error] {
        assert!(!error.contains(&attacker));
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}
