use super::*;
#[test]
fn uppercase_http_schemes_are_parsed_and_normalized() {
    for (uppercase, lowercase) in [
        ("HTTP://example.test", "http://example.test"),
        ("HTTPS://example.test", "https://example.test"),
    ] {
        let client = MineruApiClient::new(uppercase).unwrap();
        let lowercase_client = MineruApiClient::new(lowercase).unwrap();
        assert_eq!(client.origin.parsed, lowercase_client.origin.parsed);

        let task_url = format!("{uppercase}/status");
        let parsed_task =
            validate_task_url(&client.origin.parsed, &task_url, "status_url").unwrap();
        assert_eq!(parsed_task.scheme(), client.origin.parsed.scheme());
        assert_eq!(
            canonicalize_submitted_task_url(&client.origin, &task_url, "status_url").unwrap(),
            task_url
        );
    }

    let client = MineruApiClient::new("HTTPS://example.test").unwrap();
    assert_eq!(
        canonicalize_submitted_task_url(&client.origin, "HTTP://example.test/status", "status_url")
            .unwrap(),
        "https://example.test/status"
    );
}

#[test]
fn task_urls_require_absolute_matching_origin_but_allow_other_paths() {
    let base = url::Url::parse("https://Example.test/api").unwrap();
    assert!(validate_task_url(&base, "https://example.test:443/elsewhere", "status_url").is_ok());
    for value in [
        "/relative",
        "not a URL",
        "http://example.test/status",
        "https://example.test:444/status",
        "https://other.test/status",
    ] {
        let error = validate_task_url(&base, value, "status_url").unwrap_err();
        assert_eq!(
            error,
            "invalid submission payload: status_url must be an absolute same-origin URL"
        );
        assert!(error.len() < 128);
    }
}

#[test]
fn submitted_http_task_urls_are_upgraded_for_matching_https_origin() {
    let client = MineruApiClient::new("https://Example.test/api/v1").unwrap();
    let response = canonicalize_submit_response(
        &client.origin,
        submit_response(&json!({
            "task_id":"id",
            "status_url":"http://example.test/tasks/a%2Fb?next=%2Fkeep#status-fragment",
            "result_url":"http://EXAMPLE.test/other/result.zip?download=1#result-fragment"
        }))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        response.status_url,
        "https://example.test/tasks/a%2Fb?next=%2Fkeep#status-fragment"
    );
    assert_eq!(
        response.result_url,
        "https://EXAMPLE.test/other/result.zip?download=1#result-fragment"
    );
    assert!(validate_task_url(&client.origin.parsed, &response.status_url, "status_url").is_ok());
    assert!(
        validate_task_url(
            &client.origin.parsed,
            "http://example.test/tasks/status",
            "status_url"
        )
        .is_err()
    );
}

#[test]
fn submitted_task_url_scheme_compatibility_is_https_only() {
    let client = MineruApiClient::new("http://example.test/api").unwrap();
    let value = "http://EXAMPLE.test:80/arbitrary/path?x=1#fragment";
    assert_eq!(
        canonicalize_submitted_task_url(&client.origin, value, "status_url").unwrap(),
        value
    );
    assert!(
        canonicalize_submitted_task_url(
            &client.origin,
            "https://example.test/status",
            "status_url"
        )
        .is_err()
    );
}

#[test]
fn submitted_https_upgrade_matches_canonical_request_port() {
    for (base, returned) in [
        ("https://example.test", "http://example.test/status"),
        ("https://example.test:443", "http://example.test/status"),
        ("https://example.test:0443", "http://example.test/status"),
        ("https://example.test:", "http://example.test/status"),
        (
            "https://example.test:8443",
            "http://example.test:8443/status",
        ),
        (
            "https://example.test:08443",
            "http://example.test:8443/status",
        ),
        ("https://example.test:80", "http://example.test:80/status"),
        ("https://[2001:db8::1]", "http://[2001:db8::1]/status"),
        ("https://[2001:db8::1]:443", "http://[2001:db8::1]/status"),
        ("https://[2001:db8::1]:0443", "http://[2001:db8::1]/status"),
        ("https://[2001:db8::1]:", "http://[2001:db8::1]/status"),
        (
            "https://[2001:db8::1]:8443",
            "http://[2001:db8::1]:8443/status",
        ),
        (
            "https://[2001:db8::1]:08443",
            "http://[2001:db8::1]:8443/status",
        ),
    ] {
        let client = MineruApiClient::new(base).unwrap();
        let upgraded =
            canonicalize_submitted_task_url(&client.origin, returned, "status_url").unwrap();
        assert_eq!(upgraded, returned.replacen("http://", "https://", 1));
        assert!(same_origin(
            &client.origin.parsed,
            &url::Url::parse(&upgraded).unwrap()
        ));
        assert!(validate_task_url(&client.origin.parsed, &upgraded, "status_url").is_ok());
        assert!(
            validate_task_url(&client.origin.parsed, returned, "status_url").is_err(),
            "direct validation unexpectedly accepted {base} -> {returned}"
        );
    }

    for base in [
        "https://example.test",
        "https://example.test:443",
        "https://example.test:0443",
        "https://example.test:",
    ] {
        let client = MineruApiClient::new(base).unwrap();
        for returned in [
            "http://example.test:443/status",
            "http://example.test:0443/status",
            "http://example.test:80/status",
            "http://example.test:/status",
        ] {
            assert!(
                canonicalize_submitted_task_url(&client.origin, returned, "status_url").is_err(),
                "unexpectedly accepted {base} -> {returned}"
            );
        }
    }
    for (base, returned) in [
        ("https://example.test:8443", "http://example.test/status"),
        (
            "https://example.test:8443",
            "http://example.test:08443/status",
        ),
        (
            "https://example.test:8443",
            "http://example.test:8444/status",
        ),
        ("https://example.test:8443", "http://example.test:/status"),
        ("https://example.test", "http://example.test:8443/status"),
        ("https://[2001:db8::1]:8443", "http://[2001:db8::1]/status"),
        (
            "https://[2001:db8::1]:8443",
            "http://[2001:db8::1]:08443/status",
        ),
    ] {
        let client = MineruApiClient::new(base).unwrap();
        assert!(
            canonicalize_submitted_task_url(&client.origin, returned, "status_url").is_err(),
            "unexpectedly accepted {base} -> {returned}"
        );
    }
}

#[test]
fn task_and_configured_urls_reject_userinfo_query_and_fragment() {
    let client = MineruApiClient::new("https://example.test/api/prefix").unwrap();
    for value in [
        "https://@example.test/status",
        "http://@example.test/status",
        "http://user@example.test/status",
        "http://user:password@example.test/status",
    ] {
        let error =
            canonicalize_submitted_task_url(&client.origin, value, "status_url").unwrap_err();
        assert_eq!(error, invalid_task_url("status_url"));
        assert!(!error.contains(value));
    }
    for base in [
        "https://@example.test/api",
        "https://user@example.test/api",
        "https://user:password@example.test/api",
        "https://example.test/api?query=1",
        "https://example.test/api#fragment",
    ] {
        assert_eq!(
            MineruApiClient::new(base).err(),
            Some("invalid API URL".into()),
            "unexpectedly accepted {base}"
        );
    }
}

#[test]
fn submitted_cross_host_http_and_https_urls_are_rejected() {
    let client = MineruApiClient::new("https://example.test/api").unwrap();
    for value in ["http://other.test/status", "https://other.test/status"] {
        assert_eq!(
            canonicalize_submitted_task_url(&client.origin, value, "status_url"),
            Err(invalid_task_url("status_url"))
        );
    }
}

#[tokio::test]
async fn rejected_task_urls_never_receive_follow_up_credentials_or_requests() {
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let attacker = server(
        Router::new()
            .route(
                "/status",
                get(move || {
                    observed.fetch_add(1, Ordering::SeqCst);
                    async { Json(json!({"status":"completed"})) }
                }),
            )
            .route(
                "/result",
                get({
                    let calls = calls.clone();
                    move || {
                        calls.fetch_add(1, Ordering::SeqCst);
                        async { ([("content-type", "application/zip")], "PK") }
                    }
                }),
            ),
    )
    .await;
    let payload_attacker = attacker.clone();
    let submissions = Arc::new(AtomicUsize::new(0));
    let base = server(Router::new().route(
        "/tasks",
        post(move |headers: HeaderMap, body: Bytes| {
            assert!(!body.is_empty());
            let attacker = payload_attacker.clone();
            let call = submissions.fetch_add(1, Ordering::SeqCst);
            async move {
                let base = format!("http://{}", headers["host"].to_str().unwrap());
                let attacker_url = if matches!(call, 1 | 3) {
                    attacker.replacen("http://", "https://", 1)
                } else {
                    attacker
                };
                (
                    StatusCode::ACCEPTED,
                    Json(json!({
                        "task_id":"id",
                        "status_url":if call < 2 { format!("{attacker_url}/status") } else { format!("{base}/another-status-path") },
                        "result_url":format!("{attacker_url}/result")
                    })),
                )
            }
        }),
    ))
    .await;
    let mut client = MineruApiClient::new(&base).unwrap();
    // Ambient system-proxy environment on Windows can route loopback requests through a
    // proxy and return 502 instead of reaching the mock; loopback must never be proxied.
    client.client = Client::builder().no_proxy().build().unwrap();
    assert_eq!(
        client.submit(&RemoteOptions::default(), &[]).await,
        Err("invalid submission payload: status_url must be an absolute same-origin URL".into())
    );
    assert_eq!(
        client.submit(&RemoteOptions::default(), &[]).await,
        Err("invalid submission payload: status_url must be an absolute same-origin URL".into())
    );
    assert_eq!(
        client.submit(&RemoteOptions::default(), &[]).await,
        Err("invalid submission payload: result_url must be an absolute same-origin URL".into())
    );
    assert_eq!(
        client.submit(&RemoteOptions::default(), &[]).await,
        Err("invalid submission payload: result_url must be an absolute same-origin URL".into())
    );
    let env = RemoteEnv {
        max_concurrent_requests: 1,
        result_timeout_seconds: 1.,
        download_timeout_seconds: 1.,
    };
    assert!(
        client
            .poll(&format!("{attacker}/status"), env, None)
            .await
            .is_err()
    );
    assert!(
        client
            .download_result_zip(
                &format!("{attacker}/result"),
                "task",
                env,
                ArchiveLimits::default()
            )
            .await
            .is_err()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}
