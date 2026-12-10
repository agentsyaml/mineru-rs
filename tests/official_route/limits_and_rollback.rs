use crate::overlap_support::{
    OverlapMock, assert_clean_stem, assert_permits_reacquirable, overlap_route,
};
use crate::support::{
    client, client_with_reply, configured_client, empty_completion, malformed_local_contents,
    route_options, tiny_pdf,
};
use axum::{Json, Router, extract::State as AxumState, http::StatusCode, routing::post};
use mineru::{
    MinerUVlmClient, MinerUVlmConfig, OfficialPdfOptions, PdfInput, ProgressCallback,
    ProgressEvent, VlmHttpConfig,
    input_prepare::{DocumentKind, PreparedPdf},
};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{Barrier, Notify};

#[tokio::test]
async fn failed_office_route_preserves_existing_office_output_without_leaks() {
    let output = tempfile::tempdir().unwrap();
    let existing = output.path().join("minimal/office");
    std::fs::create_dir_all(&existing).unwrap();
    std::fs::write(existing.join("preserved"), b"old").unwrap();

    client()
        .await
        .parse_and_write_official_office_pdf(
            PdfInput::Bytes(malformed_local_contents()),
            OfficialPdfOptions::default(),
            output.path(),
            "minimal",
        )
        .await
        .unwrap_err();

    assert_eq!(std::fs::read(existing.join("preserved")).unwrap(), b"old");
    assert!(
        !std::fs::read_dir(output.path().join("minimal"))
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".vlm-"))
    );
}

#[tokio::test]
async fn staged_text_limit_cleans_failed_product_output() {
    let output = tempfile::tempdir().unwrap();
    let error = client()
        .await
        .parse_and_write_official_pdf(
            PdfInput::Path("tests/fixtures/pdf/minimal.pdf".into()),
            OfficialPdfOptions {
                max_staged_text_bytes: 1,
                ..Default::default()
            },
            output.path(),
            "minimal",
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("staged text/JSON bytes"));
    assert!(!output.path().join("minimal/vlm").exists());
    assert!(
        !std::fs::read_dir(output.path().join("minimal"))
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".vlm-staging-parent-"))
    );
}

#[tokio::test]
async fn image_limit_after_stage_preserves_existing_target_and_cleans() {
    let output = tempfile::tempdir().unwrap();
    let existing = output.path().join("minimal/vlm");
    std::fs::create_dir_all(&existing).unwrap();
    std::fs::write(existing.join("preserved"), b"old").unwrap();
    let error = client()
        .await
        .parse_and_write_official_pdf(
            PdfInput::Path("tests/fixtures/pdf/minimal.pdf".into()),
            OfficialPdfOptions {
                max_in_flight_image_bytes: 1,
                ..Default::default()
            },
            output.path(),
            "minimal",
        )
        .await
        .unwrap_err();
    assert!(matches!(error, mineru::VlmError::LimitExceeded { .. }));
    assert_eq!(std::fs::read(existing.join("preserved")).unwrap(), b"old");
    assert!(
        !std::fs::read_dir(output.path().join("minimal"))
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".vlm-staging-parent-"))
    );
}

#[tokio::test]
async fn malformed_preview_contents_rolls_back_and_preserves_existing_output() {
    let output = tempfile::tempdir().unwrap();
    let existing = output.path().join("minimal/vlm");
    std::fs::create_dir_all(&existing).unwrap();
    std::fs::write(existing.join("preserved"), b"old").unwrap();

    let error = client()
        .await
        .parse_and_write_official_pdf(
            PdfInput::Bytes(malformed_local_contents()),
            OfficialPdfOptions::default(),
            output.path(),
            "minimal",
        )
        .await
        .unwrap_err();

    assert!(matches!(error, mineru::VlmError::Pdf(_)));
    assert_eq!(std::fs::read(existing.join("preserved")).unwrap(), b"old");
    assert!(
        !std::fs::read_dir(output.path().join("minimal"))
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".vlm-staging-parent-"))
    );
}

#[tokio::test]
async fn raw_reply_allowance_caps_the_http_body_before_accepting_it() {
    let output = tempfile::tempdir().unwrap();
    let error = client_with_reply("x".repeat(16 * 1024))
        .await
        .parse_and_write_official_pdf(
            PdfInput::Path("tests/fixtures/pdf/minimal.pdf".into()),
            OfficialPdfOptions {
                max_raw_output_bytes: 64,
                ..Default::default()
            },
            output.path(),
            "minimal",
        )
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        mineru::VlmError::LimitExceeded {
            resource: "response",
            limit: 64,
            ..
        }
    ));
}

#[tokio::test]
async fn raw_reply_allowance_counts_ignored_json_fields() {
    let app = Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            Json(json!({"choices":[{"finish_reason":"stop","message":{"content":""}}], "ignored":"x".repeat(16 * 1024)}))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = MinerUVlmClient::connect(
        VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 3, // production default; retries absorb transient Windows connection resets
            ..Default::default()
        },
        MinerUVlmConfig::default(),
    )
    .await
    .unwrap();
    let error = client
        .parse_and_write_official_pdf(
            PdfInput::Path("tests/fixtures/pdf/minimal.pdf".into()),
            OfficialPdfOptions {
                max_raw_output_bytes: 128,
                ..Default::default()
            },
            tempfile::tempdir().unwrap().path(),
            "minimal",
        )
        .await
        .unwrap_err();
    match error {
        mineru::VlmError::LimitExceeded {
            resource: "response",
            limit: 128,
            ..
        } => {}
        other => panic!("raw reply allowance: unexpected error: {other:?}"),
    }
}

#[tokio::test]
async fn window_failure_rolls_back_before_the_next_window() {
    #[derive(Clone)]
    struct State {
        requests: Arc<AtomicUsize>,
        second: Arc<Barrier>,
        fifth: Arc<Notify>,
    }
    async fn handler(AxumState(state): AxumState<State>) -> Result<Json<Value>, StatusCode> {
        let request = state.requests.fetch_add(1, Ordering::SeqCst) + 1;
        if request == 5 {
            state.fifth.notify_one();
        }
        if (3..=4).contains(&request) {
            state.second.wait().await;
            return Err(StatusCode::INTERNAL_SERVER_ERROR);
        }
        Ok(empty_completion())
    }

    let state = State {
        requests: Arc::new(AtomicUsize::new(0)),
        second: Arc::new(Barrier::new(3)),
        fifth: Arc::new(Notify::new()),
    };
    let client = configured_client(
        Router::new()
            .route("/v1/chat/completions", post(handler))
            .with_state(state.clone()),
        2,
    )
    .await;
    let output = tempfile::tempdir().unwrap();
    let output_root = output.path().to_path_buf();
    let existing = output.path().join("five/vlm");
    std::fs::create_dir_all(&existing).unwrap();
    std::fs::write(existing.join("preserved"), b"old").unwrap();
    let route = tokio::spawn({
        let input = tiny_pdf(5);
        async move {
            client
                .parse_and_write_official_pdf(
                    PdfInput::Bytes(input),
                    route_options(2),
                    &output_root,
                    "five",
                )
                .await
        }
    });
    state.second.wait().await;
    let error = tokio::time::timeout(Duration::from_secs(10), route)
        .await
        .expect("route timed out")
        .unwrap()
        .unwrap_err();
    assert!(matches!(error, mineru::VlmError::Http { .. }));
    assert!(
        tokio::time::timeout(Duration::from_millis(100), state.fifth.notified())
            .await
            .is_err()
    );
    assert_eq!(state.requests.load(Ordering::SeqCst), 4);
    assert_eq!(std::fs::read(existing.join("preserved")).unwrap(), b"old");
    assert_eq!(std::fs::read_dir(&existing).unwrap().count(), 1);
    assert!(
        !std::fs::read_dir(output.path().join("five"))
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".vlm-staging-parent-"))
    );
}

#[tokio::test]
async fn route_overlap_deadline_timeout_maps_and_drops_stage() {
    let mock = OverlapMock::new(7, 12);
    let client = configured_client(
        Router::new().route("/v1/chat/completions", overlap_route(mock.clone())),
        8,
    )
    .await;
    let callback: ProgressCallback = {
        let mock = mock.clone();
        Arc::new(move |event| {
            if let ProgressEvent::DocumentPageCompleted { page_index: 0, .. } = event {
                mock.page_zero_completed.notify_one();
            }
        })
    };

    let mut options = route_options(6);
    options.total_deadline = Duration::from_secs(2);
    let output = tempfile::tempdir().unwrap();
    let output_root = output.path().to_path_buf();
    let client_for_route = client.clone();
    let route_output = output_root.clone();
    let route = tokio::spawn(async move {
        client_for_route
            .parse_and_write_prepared_pdf_with_events(
                PreparedPdf {
                    bytes: tiny_pdf(12),
                    kind: DocumentKind::Pdf,
                    original: tiny_pdf(12),
                },
                options,
                &route_output,
                "deadline",
                Some(callback),
            )
            .await
    });

    tokio::time::timeout(
        Duration::from_secs(5),
        mock.second_window_entered.notified(),
    )
    .await
    .expect("window N+1 VLM did not start");
    tokio::time::timeout(Duration::from_secs(5), mock.page_zero_completed.notified())
        .await
        .expect("staging did not start before the deadline");

    let started = Instant::now();
    let error = tokio::time::timeout(Duration::from_secs(10), route)
        .await
        .expect("route did not stop at the deadline")
        .unwrap()
        .expect_err("deadline must fail the route");
    assert!(
        matches!(
            error,
            mineru::VlmError::Timeout {
                operation: "official PDF"
            }
        ),
        "unexpected deadline error: {error}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "route must stop promptly after the deadline, not hang"
    );

    // Release the held window N+1 handlers so the observation seam drains.
    let _ = mock.release.send(true);
    mock.assert_no_lingering_layout("deadline timeout").await;
    assert!(!output_root.join("deadline/vlm").exists());
    assert_clean_stem(output.path(), "deadline").await;
    assert_permits_reacquirable(&client, output.path()).await;
}
