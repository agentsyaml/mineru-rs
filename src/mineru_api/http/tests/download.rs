use super::*;
#[tokio::test]
async fn download_streams_chunks_and_removes_the_archive_on_drop() {
    let bytes = b"PK\x03\x04first-second".to_vec();
    let base = server(Router::new().route(
        "/result",
        get(|| async {
            (
                [("content-type", "application/zip")],
                Body::from_stream(stream::iter(vec![
                    Ok::<_, std::convert::Infallible>(Bytes::from_static(b"PK\x03\x04first-")),
                    Ok(Bytes::from_static(b"second")),
                ])),
            )
        }),
    ))
    .await;
    let archive = MineruApiClient::new(&base)
        .unwrap()
        .download_result_zip(
            &format!("{base}/result"),
            "task id",
            download_env(1.),
            ArchiveLimits::default(),
        )
        .await
        .unwrap();
    let path = archive.path().to_owned();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(path.exists());
    drop(archive);
    assert!(!path.exists());
}

#[tokio::test]
async fn download_rejects_bad_status_and_content_type() {
    let secret = format!("token=secret{}", "x".repeat(DIAG_BODY_CAP));
    let base = server(
        Router::new()
            .route(
                "/bad",
                get(move || {
                    let secret = secret.clone();
                    async move { (StatusCode::INTERNAL_SERVER_ERROR, secret) }
                }),
            )
            .route("/type", get(|| async { "not a zip" })),
    )
    .await;
    let client = MineruApiClient::new(&base).unwrap();
    let error = client
        .download_result_zip(
            &format!("{base}/bad"),
            "task",
            download_env(1.),
            ArchiveLimits::default(),
        )
        .await
        .unwrap_err();
    assert!(error.len() <= DIAG_BODY_CAP + 64 && !error.contains("secret"));
    assert!(
        client
            .download_result_zip(
                &format!("{base}/type"),
                "task",
                download_env(1.),
                ArchiveLimits::default()
            )
            .await
            .unwrap_err()
            .contains("Content-Type")
    );
}

#[tokio::test]
async fn non_ok_download_stops_after_diagnostic_cap_without_draining_stream() {
    let base = server(Router::new().route(
        "/result",
        get(|| async {
            let body = Body::from_stream(
                stream::once(async {
                    Ok::<_, std::convert::Infallible>(Bytes::from(vec![b'x'; DIAG_BODY_CAP]))
                })
                .chain(stream::pending::<Result<Bytes, std::convert::Infallible>>()),
            );
            (StatusCode::INTERNAL_SERVER_ERROR, body)
        }),
    ))
    .await;
    let result = tokio::time::timeout(
        Duration::from_secs(1),
        MineruApiClient::new(&base).unwrap().download_result_zip(
            &format!("{base}/result"),
            "task",
            download_env(5.),
            ArchiveLimits::default(),
        ),
    )
    .await
    .expect("diagnostic body drain did not stop at its cap");
    assert!(result.unwrap_err().contains("HTTP 500"));
}

#[tokio::test]
async fn download_times_out_for_acquisition_and_each_chunk() {
    let base = server(
        Router::new()
            .route(
                "/late",
                get(|| async {
                    std::future::pending::<()>().await;
                    ([("content-type", "application/zip")], "x")
                }),
            )
            .route(
                "/stream",
                get(|| async {
                    let body = Body::from_stream(
                        stream::once(async {
                            Ok::<_, std::convert::Infallible>(Bytes::from_static(b"a"))
                        })
                        .chain(stream::once(std::future::pending::<
                            Result<Bytes, std::convert::Infallible>,
                        >())),
                    );
                    ([("content-type", "application/zip")], body)
                }),
            ),
    )
    .await;
    let client = MineruApiClient::new(&base).unwrap();
    for path in ["late", "stream"] {
        assert!(
            client
                .download_result_zip(
                    &format!("{base}/{path}"),
                    "task",
                    download_env(0.1),
                    ArchiveLimits::default()
                )
                .await
                .unwrap_err()
                .contains("timed out")
        );
    }
}

#[tokio::test]
async fn download_enforces_actual_streamed_byte_limits_and_validates_timeout() {
    let base = server(Router::new().route(
        "/result",
        get(|| async {
            (
                [("content-type", "application/zip")],
                Body::from_stream(stream::iter(vec![
                    Ok::<_, std::convert::Infallible>(Bytes::from_static(b"abc")),
                    Ok(Bytes::from_static(b"de")),
                ])),
            )
        }),
    ))
    .await;
    let client = MineruApiClient::new(&base).unwrap();
    let mut limits = ArchiveLimits::default();
    limits.max_compressed_bytes = 5;
    assert!(
        client
            .download_result_zip(&format!("{base}/result"), "task", download_env(1.), limits)
            .await
            .is_ok()
    );
    limits.max_compressed_bytes = 4;
    assert!(
        client
            .download_result_zip(&format!("{base}/result"), "task", download_env(1.), limits)
            .await
            .unwrap_err()
            .contains("compressed size")
    );
    for seconds in [f64::MAX, f64::NAN] {
        assert_eq!(
            client
                .download_result_zip(
                    &format!("{base}/result"),
                    "task",
                    download_env(seconds),
                    ArchiveLimits::default()
                )
                .await
                .unwrap_err(),
            "result download timeout is invalid"
        );
    }
    assert_eq!(
        client
            .download_result_zip(
                &format!("{base}/result"),
                "task",
                download_env(0.),
                ArchiveLimits::default(),
            )
            .await
            .unwrap_err(),
        "\"task\" result download timed out"
    );
}

#[tokio::test]
async fn download_rejects_a_body_stream_error() {
    let base = server(Router::new().route(
        "/result",
        get(|| async {
            (
                [("content-type", "application/zip")],
                Body::from_stream(
                    stream::once(async { Ok::<_, std::io::Error>(Bytes::from_static(b"partial")) })
                        .chain(stream::once(async {
                            tokio::time::sleep(Duration::from_millis(10)).await;
                            Err(std::io::Error::other("broken stream"))
                        })),
                ),
            )
        }),
    ))
    .await;
    assert_eq!(
        MineruApiClient::new(&base)
            .unwrap()
            .download_result_zip(
                &format!("{base}/result"),
                "task",
                download_env(1.),
                ArchiveLimits::default()
            )
            .await
            .unwrap_err(),
        "\"task\" result download body failed"
    );
}

#[tokio::test]
async fn non_ok_download_delayed_body_times_out() {
    let base = server(Router::new().route(
        "/result",
        get(|| async {
            let body = Body::from_stream(stream::once(std::future::pending::<
                Result<Bytes, std::convert::Infallible>,
            >()));
            (StatusCode::INTERNAL_SERVER_ERROR, body)
        }),
    ))
    .await;
    assert_eq!(
        MineruApiClient::new(&base)
            .unwrap()
            .download_result_zip(
                &format!("{base}/result"),
                "task",
                download_env(0.1),
                ArchiveLimits::default()
            )
            .await
            .unwrap_err(),
        "\"task\" result download timed out"
    );
}

#[tokio::test]
async fn non_ok_download_body_stream_error_is_sanitized() {
    let base = server(Router::new().route(
        "/result",
        get(|| async {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Body::from_stream(
                    stream::once(async {
                        Ok::<_, std::io::Error>(Bytes::from_static(b"partial diagnostic"))
                    })
                    .chain(stream::once(async {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                        Err(std::io::Error::other("broken diagnostic"))
                    })),
                ),
            )
        }),
    ))
    .await;
    let error = MineruApiClient::new(&base)
        .unwrap()
        .download_result_zip(
            &format!("{base}/result"),
            "token=secret\n\u{1b}",
            download_env(1.),
            ArchiveLimits::default(),
        )
        .await
        .unwrap_err();
    assert!(error.contains("result download body failed") && !error.contains("HTTP 500"));
    assert!(error.len() <= DIAG_BODY_CAP + 96);
    assert!(!error.contains("secret") && !error.contains('\n') && !error.contains('\u{1b}'));
}

#[tokio::test]
async fn download_sanitizes_malicious_task_labels_on_all_error_branches() {
    let task = "token=secret\n\u{1b}";
    let delayed = server(Router::new().route(
        "/result",
        get(|| async {
            std::future::pending::<()>().await;
            ([("content-type", "application/zip")], "x")
        }),
    ))
    .await;
    let non_ok = server(Router::new().route(
        "/result",
        get(|| async { (StatusCode::INTERNAL_SERVER_ERROR, "diagnostic") }),
    ))
    .await;
    let broken = server(Router::new().route(
        "/result",
        get(|| async {
            (
                [("content-type", "application/zip")],
                Body::from_stream(
                    stream::once(async { Ok::<_, std::io::Error>(Bytes::from_static(b"partial")) })
                        .chain(stream::once(async {
                            tokio::time::sleep(Duration::from_millis(10)).await;
                            Err(std::io::Error::other("broken"))
                        })),
                ),
            )
        }),
    ))
    .await;
    for (base, timeout) in [(delayed, 0.1), (non_ok, 1.), (broken, 1.)] {
        let error = MineruApiClient::new(&base)
            .unwrap()
            .download_result_zip(
                &format!("{base}/result"),
                task,
                download_env(timeout),
                ArchiveLimits::default(),
            )
            .await
            .unwrap_err();
        assert!(error.len() <= DIAG_BODY_CAP + 96, "{error}");
        assert!(!error.contains("secret") && !error.contains('\n') && !error.contains('\u{1b}'));
    }
}
