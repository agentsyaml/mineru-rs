use super::*;
#[tokio::test]
async fn poll_reports_active_snapshots_and_rejects_terminal_errors() {
    let calls = Arc::new(AtomicUsize::new(0));
    let state = calls.clone();
    let base = server(Router::new().route(
        "/status",
        get(move || {
            let state = state.clone();
            async move {
                match state.fetch_add(1, Ordering::SeqCst) {
                    0 => Json(json!({"status":"pending","queued_ahead":-1})),
                    1 => Json(json!({"status":"processing","queued_ahead":true})),
                    _ => Json(json!({"status":"completed"})),
                }
            }
        }),
    ))
    .await;
    let client = MineruApiClient::with_timing(
        &base,
        Timing {
            acquisition: Duration::from_millis(100),
            send: Duration::from_millis(100),
            interval: Duration::from_millis(1),
        },
    );
    let mut seen = Vec::new();
    client
        .poll(
            &format!("{base}/status"),
            RemoteEnv {
                max_concurrent_requests: 1,
                result_timeout_seconds: 1.,
                download_timeout_seconds: 1.,
            },
            Some(&mut |snapshot| seen.push(snapshot)),
        )
        .await
        .unwrap();
    assert_eq!(
        seen,
        vec![
            StatusSnapshot {
                status: "pending".into(),
                queued_ahead: Some(-1)
            },
            StatusSnapshot {
                status: "processing".into(),
                queued_ahead: None
            }
        ]
    );
}
#[tokio::test]
async fn poll_deadline_bounds_semaphore_acquisition() {
    let calls = Arc::new(AtomicUsize::new(0));
    let state = calls.clone();
    let semaphore = Arc::new(tokio::sync::Semaphore::new(0));
    let base = server(Router::new().route(
        "/status",
        get(move || {
            let state = state.clone();
            let semaphore = semaphore.clone();
            async move {
                state.fetch_add(1, Ordering::SeqCst);
                let _permit = semaphore.acquire().await.unwrap();
                Json(json!({"status":"completed"}))
            }
        }),
    ))
    .await;
    let client = MineruApiClient::with_timing(
        &base,
        Timing {
            acquisition: Duration::from_secs(60),
            send: Duration::from_secs(1),
            interval: Duration::from_secs(1),
        },
    );
    let result = tokio::time::timeout(
        Duration::from_secs(1),
        client.poll(
            &format!("{base}/status"),
            RemoteEnv {
                max_concurrent_requests: 1,
                result_timeout_seconds: 0.05,
                download_timeout_seconds: 1.,
            },
            None,
        ),
    )
    .await
    .expect("poll exceeded its result deadline");
    assert_eq!(result, Err("task result deadline expired".into()));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
#[tokio::test]
async fn poll_deadline_bounds_retry_sleep() {
    let calls = Arc::new(AtomicUsize::new(0));
    let state = calls.clone();
    let base = server(Router::new().route(
        "/status",
        get(move || {
            state.fetch_add(1, Ordering::SeqCst);
            async { Json(json!({"status":"pending"})) }
        }),
    ))
    .await;
    let client = MineruApiClient::with_timing(
        &base,
        Timing {
            acquisition: Duration::from_secs(1),
            send: Duration::from_secs(1),
            interval: Duration::from_secs(60),
        },
    );
    let result = tokio::time::timeout(
        Duration::from_secs(1),
        client.poll(
            &format!("{base}/status"),
            RemoteEnv {
                max_concurrent_requests: 1,
                result_timeout_seconds: 0.05,
                download_timeout_seconds: 1.,
            },
            None,
        ),
    )
    .await
    .expect("retry sleep exceeded the result deadline");
    assert_eq!(result, Err("task result deadline expired".into()));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
#[tokio::test]
async fn poll_success_before_deadline_is_unchanged() {
    let calls = Arc::new(AtomicUsize::new(0));
    let state = calls.clone();
    let base = server(Router::new().route(
        "/status",
        get(move || {
            state.fetch_add(1, Ordering::SeqCst);
            async { Json(json!({"status":"completed"})) }
        }),
    ))
    .await;
    assert_eq!(
        MineruApiClient::new(&base)
            .unwrap()
            .poll(
                &format!("{base}/status"),
                RemoteEnv {
                    max_concurrent_requests: 1,
                    result_timeout_seconds: 1.,
                    download_timeout_seconds: 1.,
                },
                None,
            )
            .await,
        Ok(())
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
#[tokio::test]
async fn poll_rejects_invalid_and_sanitizes_error_payloads() {
    let cases = [
        (StatusCode::OK, "{}"),
        (StatusCode::OK, r#"{"status":"failed","token":"secret"}"#),
        (StatusCode::OK, r#"{"status":"mystery","token":"secret"}"#),
        (StatusCode::INTERNAL_SERVER_ERROR, "token=secret"),
        (StatusCode::OK, "token=secret not-json"),
    ];
    for (status, body) in cases {
        let base =
            server(Router::new().route("/status", get(move || async move { (status, body) })))
                .await;
        let error = MineruApiClient::new(&base)
            .unwrap()
            .poll(
                &format!("{base}/status"),
                RemoteEnv {
                    max_concurrent_requests: 1,
                    result_timeout_seconds: 1.,
                    download_timeout_seconds: 1.,
                },
                None,
            )
            .await
            .unwrap_err();
        assert!(!error.contains("secret"), "{error}");
    }
    let body = "x".repeat(DIAG_BODY_CAP + 1);
    let base = server(Router::new().route(
        "/status",
        get(move || {
            let body = body.clone();
            async move { (StatusCode::OK, body) }
        }),
    ))
    .await;
    assert_eq!(
        MineruApiClient::new(&base)
            .unwrap()
            .poll(
                &format!("{base}/status"),
                RemoteEnv {
                    max_concurrent_requests: 1,
                    result_timeout_seconds: 1.,
                    download_timeout_seconds: 1.
                },
                None
            )
            .await,
        Err("response body exceeds limit".into())
    );
}
#[tokio::test]
async fn poll_rejects_huge_deadline_and_escapes_untrusted_terminal_status() {
    let base = server(Router::new().route(
        "/status",
        get(|| async { Json(json!({"status":"failed token=secret\n\u{1b}"})) }),
    ))
    .await;
    let client = MineruApiClient::new(&base).unwrap();
    let env = RemoteEnv {
        max_concurrent_requests: 1,
        result_timeout_seconds: 1.,
        download_timeout_seconds: 1.,
    };
    let error = client
        .poll(&format!("{base}/status"), env, None)
        .await
        .unwrap_err();
    assert!(!error.contains("secret") && !error.contains('\n') && !error.contains('\u{1b}'));
    assert!(error.contains("\\n") || error.contains("\\u001b") || error.contains("[REDACTED]"));
    assert_eq!(
        client
            .poll(
                &format!("{base}/status"),
                RemoteEnv {
                    result_timeout_seconds: f64::MAX,
                    ..env
                },
                None,
            )
            .await,
        Err("task result deadline is invalid".into())
    );
    for seconds in [0., f64::MIN_POSITIVE] {
        assert_eq!(
            client
                .poll(
                    &format!("{base}/status"),
                    RemoteEnv {
                        result_timeout_seconds: seconds,
                        ..env
                    },
                    None,
                )
                .await,
            Err("task result deadline expired".into())
        );
    }
}
#[tokio::test]
async fn poll_retries_acquisition_timeout_then_reports_pending_and_completes() {
    let calls = Arc::new(AtomicUsize::new(0));
    let state = calls.clone();
    let base = server(Router::new().route(
        "/status",
        get(move || {
            let state = state.clone();
            async move {
                match state.fetch_add(1, Ordering::SeqCst) {
                    0 => {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        Json(json!({"status":"completed"}))
                    }
                    1 => Json(json!({"status":"pending"})),
                    _ => Json(json!({"status":"completed"})),
                }
            }
        }),
    ))
    .await;
    let client = MineruApiClient::with_timing(
        &base,
        Timing {
            acquisition: Duration::from_millis(50),
            send: Duration::from_millis(50),
            interval: Duration::from_millis(10),
        },
    );
    let mut seen = Vec::new();
    client
        .poll(
            &format!("{base}/status"),
            RemoteEnv {
                max_concurrent_requests: 1,
                result_timeout_seconds: 1.,
                download_timeout_seconds: 1.,
            },
            Some(&mut |snapshot| seen.push(snapshot)),
        )
        .await
        .unwrap();
    // The client may time out before a locally scheduled response is observed;
    // only the timeout -> pending -> completed state sequence is contractual.
    assert!(calls.load(Ordering::SeqCst) >= 3);
    assert_eq!(
        seen,
        vec![StatusSnapshot {
            status: "pending".into(),
            queued_ahead: None
        }]
    );
}
#[tokio::test]
async fn poll_connection_errors_and_deadline_expiration_are_preserved() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let refused = format!("{base}/status");
    drop(listener);
    let mut client = MineruApiClient::with_timing(
        &base,
        Timing {
            acquisition: Duration::from_secs(2),
            send: Duration::from_millis(50),
            interval: Duration::from_millis(20),
        },
    );
    client.client = Client::builder()
        .no_proxy()
        // Windows loopback connect to a closed port can hang instead of returning RST;
        // a short connect timeout surfaces the connection error before the result deadline.
        .connect_timeout(Duration::from_millis(100))
        .build()
        .unwrap();
    let started = tokio::time::Instant::now();
    assert_eq!(
        client
            .poll(
                &refused,
                RemoteEnv {
                    max_concurrent_requests: 1,
                    result_timeout_seconds: 1.,
                    download_timeout_seconds: 1.
                },
                None
            )
            .await,
        Err("request connection failed".into())
    );
    // The connection-refused error must surface quickly on all platforms; a generous bound
    // still proves it beats the 1s result deadline (Windows loopback RST can be slow under load).
    assert!(started.elapsed() < Duration::from_secs(1));
    for timeout in [false, true] {
        let base = server(Router::new().route(
            "/status",
            get(move || async move {
                if timeout {
                    tokio::time::sleep(Duration::from_millis(15)).await;
                }
                Json(json!({"status":"pending"}))
            }),
        ))
        .await;
        let mut client = MineruApiClient::with_timing(
            &base,
            Timing {
                acquisition: Duration::from_millis(5),
                send: Duration::from_millis(50),
                interval: Duration::from_millis(20),
            },
        );
        client.client = Client::builder().no_proxy().build().unwrap();
        assert_eq!(
            client
                .poll(
                    &format!("{base}/status"),
                    RemoteEnv {
                        max_concurrent_requests: 1,
                        result_timeout_seconds: 0.01,
                        download_timeout_seconds: 1.
                    },
                    None
                )
                .await,
            Err("task result deadline expired".into())
        );
    }
}
