use super::*;
#[test]
fn submission_and_mime_normalization_are_exact() {
    let response = submit_response(&json!({"task_id":"id","status_url":"s","result_url":"r","file_names":["a"],"queued_ahead":-2})).unwrap();
    assert_eq!(
        (response.file_names, response.queued_ahead),
        (vec!["a".into()], Some(-2))
    );
    assert!(submit_response(&json!({"task_id":1,"status_url":"s","result_url":"r"})).is_err());
    let response = submit_response(&json!({"task_id":"id","status_url":"s","result_url":"r","file_names":[1],"queued_ahead":true})).unwrap();
    assert_eq!((response.file_names, response.queued_ahead), (vec![], None));
    for (suffix, mime) in [
        ("pdf", "application/pdf"),
        ("png", "image/png"),
        ("jpeg", "image/jpeg"),
        ("jp2", "image/jp2"),
        ("webp", "image/webp"),
        ("gif", "image/gif"),
        ("bmp", "image/bmp"),
        ("tiff", "image/tiff"),
        (
            "docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        ),
        (
            "pptx",
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        ),
        (
            "xlsx",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ),
        ("unknown", "application/octet-stream"),
    ] {
        assert_eq!(mime_for(Path::new(&format!("a.{suffix}"))), mime);
    }
}
#[test]
fn checked_body_len_rejects_overflow() {
    assert_eq!(
        checked_body_len(usize::MAX, 1),
        Err("response body exceeds limit".into())
    );
}
#[tokio::test]
async fn submit_accepts_normalized_http_payloads() {
    let response = submit_json(json!({
        "task_id":"id", "status_url":"s", "result_url":"r",
        "file_names":["a", "b"], "queued_ahead":-2
    }))
    .await
    .unwrap();
    assert_eq!(response.task_id, "id");
    assert!(response.status_url.starts_with("http://") && response.status_url.ends_with("/status"));
    assert!(response.result_url.starts_with("http://") && response.result_url.ends_with("/result"));
    assert_eq!(response.file_names, vec!["a", "b"]);
    assert_eq!(response.queued_ahead, Some(-2));
    assert!(
        submit_json(json!({"task_id":"", "status_url":"", "result_url":""}))
            .await
            .unwrap_err()
            .contains("status_url")
    );
}
#[tokio::test]
async fn submit_rejects_invalid_http_payloads() {
    for body in [
        json!({"status_url":"s", "result_url":"r"}),
        json!({"task_id":"id", "result_url":"r"}),
        json!({"task_id":"id", "status_url":"s"}),
        json!({"task_id":1, "status_url":"s", "result_url":"r"}),
        json!({"task_id":"id", "status_url":false, "result_url":"r"}),
        json!({"task_id":"id", "status_url":"s", "result_url":null}),
    ] {
        assert!(submit_json(body).await.is_err());
    }
    let base = server(Router::new().route(
        "/tasks",
        post(|| async { (StatusCode::ACCEPTED, "not json") }),
    ))
    .await;
    assert!(
        MineruApiClient::new(&base)
            .unwrap()
            .submit(&RemoteOptions::default(), &[])
            .await
            .unwrap_err()
            .starts_with("invalid JSON payload:")
    );
    let base = server(Router::new().route(
        "/tasks",
        post(|| async { (StatusCode::INTERNAL_SERVER_ERROR, "token=secret") }),
    ))
    .await;
    let error = MineruApiClient::new(&base)
        .unwrap()
        .submit(&RemoteOptions::default(), &[])
        .await
        .unwrap_err();
    assert!(error.contains("task submission HTTP 500") && !error.contains("secret"));
}

#[tokio::test]
async fn submit_normalizes_optional_http_fields() {
    for fields in [
        json!({"file_names":["a", 1]}),
        json!({"file_names":"a"}),
        json!({"file_names":["a"], "queued_ahead":true}),
        json!({"file_names":["a"], "queued_ahead":1.5}),
    ] {
        let mut body = json!({"task_id":"id", "status_url":"s", "result_url":"r"});
        body.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        let response = submit_json(body).await.unwrap();
        assert_eq!(
            response.file_names,
            if fields["file_names"] == json!(["a"]) {
                vec![String::from("a")]
            } else {
                vec![]
            }
        );
        assert_eq!(response.queued_ahead, None);
    }
}
#[tokio::test]
async fn submit_rejects_oversized_response_body() {
    let body = "x".repeat(DIAG_BODY_CAP + 1);
    let base = server(Router::new().route(
        "/tasks",
        post(move || {
            let body = body.clone();
            async move { (StatusCode::ACCEPTED, body) }
        }),
    ))
    .await;
    assert_eq!(
        MineruApiClient::new(&base)
            .unwrap()
            .submit(&RemoteOptions::default(), &[])
            .await,
        Err("response body exceeds limit".into())
    );
}
#[tokio::test]
async fn submit_whole_operation_timeout_covers_response_after_fast_upload() {
    let base = server(Router::new().route(
        "/tasks",
        post(|headers: HeaderMap| async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let base = format!("http://{}", headers["host"].to_str().unwrap());
            (
                StatusCode::ACCEPTED,
                Json(json!({"task_id":"id", "status_url":format!("{base}/status"), "result_url":format!("{base}/result")})),
            )
        }),
    ))
    .await;
    let client = MineruApiClient::with_timing(
        &base,
        Timing {
            acquisition: Duration::from_secs(1),
            send: Duration::from_millis(1),
            interval: Duration::from_secs(1),
        },
    );
    let started = tokio::time::Instant::now();
    assert_eq!(
        client.submit(&RemoteOptions::default(), &[]).await,
        Err("task submission timed out".into())
    );
    assert!(started.elapsed() < Duration::from_millis(40));
}
#[tokio::test]
async fn submit_waits_past_acquisition_for_response_within_whole_operation_deadline() {
    let base = server(Router::new().route(
        "/tasks",
        post(|headers: HeaderMap| async move {
            tokio::time::sleep(Duration::from_millis(15)).await;
            let base = format!("http://{}", headers["host"].to_str().unwrap());
            (
                StatusCode::ACCEPTED,
                Json(json!({"task_id":"id", "status_url":format!("{base}/status"), "result_url":format!("{base}/result")})),
            )
        }),
    ))
    .await;
    let client = MineruApiClient::with_timing(
        &base,
        Timing {
            acquisition: Duration::from_millis(5),
            // Generous for slower Windows loopback connection setup plus the 15 ms server sleep.
            send: Duration::from_millis(200),
            interval: Duration::from_millis(1),
        },
    );
    assert!(client.submit(&RemoteOptions::default(), &[]).await.is_ok());
}
#[tokio::test]
async fn api_key_is_sent_as_bearer_auth_header_only_when_configured() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::<Option<String>>::new()));
    let record = seen.clone();
    let base = server(Router::new().route(
        "/tasks",
        post(move |headers: HeaderMap| {
            let record = record.clone();
            async move {
                record.lock().unwrap().push(
                    headers
                        .get("authorization")
                        .and_then(|value| value.to_str().ok())
                        .map(str::to_owned),
                );
                let base = format!("http://{}", headers["host"].to_str().unwrap());
                (
                    StatusCode::ACCEPTED,
                    Json(json!({"task_id":"id", "status_url":format!("{base}/status"), "result_url":format!("{base}/result")})),
                )
            }
        }),
    ))
    .await;
    let keyed = MineruApiClient::new_with_transport(
        &base,
        Duration::from_secs(10),
        Duration::from_secs(5),
        Duration::from_secs(5),
        Duration::from_secs(1),
        Some("secret".into()),
    )
    .unwrap();
    assert!(keyed.submit(&RemoteOptions::default(), &[]).await.is_ok());
    let plain = MineruApiClient::new(&base).unwrap();
    assert!(plain.submit(&RemoteOptions::default(), &[]).await.is_ok());
    assert_eq!(
        *seen.lock().unwrap(),
        vec![Some("Bearer secret".into()), None]
    );
}
#[tokio::test]
async fn whole_operation_timeout_cancels_progressing_operation_at_its_deadline() {
    let progress = Arc::new(AtomicUsize::new(0));
    let observed = progress.clone();
    assert_eq!(
        whole_operation_timeout(Duration::from_millis(12), async move {
            loop {
                observed.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(3)).await;
            }
            #[allow(unreachable_code)]
            Ok::<(), String>(())
        })
        .await,
        Err("task submission timed out".into())
    );
    assert!(progress.load(Ordering::SeqCst) >= 2);
}
