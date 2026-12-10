use crate::overlap_support::{OverlapMock, overlap_route};
use crate::support::{
    configured_client, empty_completion, published_page_indexes, route_options, tiny_pdf,
};
use axum::{Json, Router, extract::State as AxumState, routing::post};
use mineru::{
    OfficialPdfOptions, PdfInput, ProgressCallback, ProgressEvent,
    input_prepare::{DocumentKind, PreparedPdf},
};
use serde_json::Value;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::Notify;

#[tokio::test]
async fn route_overlap_keeps_raw_encoded_budget_high_water() {
    let mock = OverlapMock::new(7, 12);
    let client = configured_client(
        Router::new().route("/v1/chat/completions", overlap_route(mock.clone())),
        8,
    )
    .await;

    // The budget high water is about cumulative charges, not holding: leave the natural overlap
    // (window N+1 VLM admitted while window N stages) but do not park requests on the server.
    mock.hold_next_window.store(false, Ordering::SeqCst);
    let run = |options: OfficialPdfOptions, stem: &str| {
        let output = tempfile::tempdir().unwrap();
        let output_root = output.path().to_path_buf();
        let bytes = tiny_pdf(12);
        let stem = stem.to_string();
        let client = client.clone();
        Box::pin(async move {
            client
                .parse_and_write_official_pdf(PdfInput::Bytes(bytes), options, &output_root, &stem)
                .await
        })
    };

    // Probe run with generous budgets measures the document's exact raw/request high water.
    let manifest = tokio::time::timeout(Duration::from_secs(10), run(route_options(6), "probe"))
        .await
        .expect("probe timed out")
        .expect("probe failed");
    assert_eq!(
        published_page_indexes(&manifest, "probe"),
        (0..12u64).collect::<Vec<_>>()
    );
    let raw = mock.raw_response_bytes.load(Ordering::SeqCst);
    let request_bytes = mock.request_body_bytes.load(Ordering::SeqCst);
    let peak = mock.peak.load(Ordering::SeqCst);
    let layout_peak = mock.layout_peak.load(Ordering::SeqCst);
    assert!(peak <= 8, "HTTP concurrency high water");
    assert!(layout_peak <= 8, "layout HTTP concurrency high water");
    assert!(raw > 0 && request_bytes > raw, "measured budgets are sane");

    // The exact raw allowance still succeeds and one byte below it fails: the raw document
    // budget is enforced unchanged under the overlap.
    let mut tight = route_options(6);
    tight.max_raw_output_bytes = raw;
    tokio::time::timeout(Duration::from_secs(10), run(tight, "tight-raw"))
        .await
        .expect("exact raw budget timed out")
        .expect("exact raw budget must fit");
    let mut below = route_options(6);
    below.max_raw_output_bytes = raw - 1;
    let error = tokio::time::timeout(Duration::from_secs(10), run(below, "below-raw"))
        .await
        .expect("below-raw timed out")
        .expect_err("one byte below the raw allowance must fail");
    assert!(
        matches!(
            error,
            mineru::VlmError::LimitExceeded {
                resource: "response",
                ..
            }
        ),
        "unexpected raw budget error: {error}"
    );

    // The encoded document budget is charged only from the encoded image payloads embedded in
    // the request bodies, so the measured request-body total is an upper bound on the encoded
    // high water: an allowance of exactly that many bytes must still succeed under overlap.
    let mut encoded = route_options(6);
    encoded.max_encoded_document_bytes = request_bytes;
    tokio::time::timeout(Duration::from_secs(10), run(encoded, "tight-encoded"))
        .await
        .expect("encoded budget timed out")
        .expect("encoded budget upper bound must fit");
}

#[tokio::test]
async fn route_overlap_preserves_source_order_with_uneven_latencies() {
    #[derive(Clone)]
    struct State {
        layouts: Arc<AtomicUsize>,
        page_six_entered: Arc<Notify>,
        release_first_window: Arc<Notify>,
        release_second_window: Arc<Notify>,
    }
    async fn handler(
        AxumState(state): AxumState<State>,
        Json(request): Json<Value>,
    ) -> Json<Value> {
        if request.to_string().contains("Layout Detection") {
            let layout = state.layouts.fetch_add(1, Ordering::SeqCst) + 1;
            // Reverse completion within each window: the first page of a window is held until
            // its siblings have been admitted, forcing out-of-order VLM completion.
            match layout {
                1 => state.release_first_window.notified().await,
                7 => {
                    state.page_six_entered.notify_one();
                    state.release_second_window.notified().await;
                }
                _ => {}
            }
        }
        empty_completion()
    }

    let state = State {
        layouts: Arc::new(AtomicUsize::new(0)),
        page_six_entered: Arc::new(Notify::new()),
        release_first_window: Arc::new(Notify::new()),
        release_second_window: Arc::new(Notify::new()),
    };
    let client = configured_client(
        Router::new()
            .route("/v1/chat/completions", post(handler))
            .with_state(state.clone()),
        8,
    )
    .await;

    let events = Arc::new(Mutex::new(Vec::new()));
    let callback: ProgressCallback = {
        let events = Arc::clone(&events);
        Arc::new(move |event| {
            if let ProgressEvent::DocumentPageCompleted { page_index, .. } = event {
                events.lock().unwrap().push(page_index);
            }
        })
    };
    let output = tempfile::tempdir().unwrap();
    let output_root = output.path().to_path_buf();
    let route = tokio::spawn(async move {
        client
            .parse_and_write_prepared_pdf_with_events(
                PreparedPdf {
                    bytes: tiny_pdf(12),
                    kind: DocumentKind::Pdf,
                    original: tiny_pdf(12),
                },
                route_options(6),
                &output_root,
                "ordered",
                Some(callback),
            )
            .await
    });

    // Window N's page 0 is held; pages 1-5 are admitted and complete. Then release page 0 so
    // window N's VLM finishes out of order while staging of window N overlaps window N+1.
    tokio::time::timeout(Duration::from_secs(5), async {
        while state.layouts.load(Ordering::SeqCst) < 2 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("window N did not admit its siblings");
    assert!(!route.is_finished());
    state.release_first_window.notify_one();

    // Window N+1's first page (layout 7) is held; its siblings are admitted during the overlap.
    tokio::time::timeout(Duration::from_secs(5), state.page_six_entered.notified())
        .await
        .expect("window N+1 VLM did not start during staging");
    tokio::time::timeout(Duration::from_secs(5), async {
        while state.layouts.load(Ordering::SeqCst) < 8 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("window N+1 did not admit its siblings");
    assert!(!route.is_finished());
    state.release_second_window.notify_one();

    let manifest = tokio::time::timeout(Duration::from_secs(10), route)
        .await
        .expect("route timed out")
        .unwrap()
        .expect("ordered route failed");

    assert_eq!(
        published_page_indexes(&manifest, "ordered"),
        (0..12u64).collect::<Vec<_>>()
    );
    assert_eq!(
        *events.lock().unwrap(),
        (0..12).collect::<Vec<_>>(),
        "staged publication stays source ordered despite reverse VLM completion"
    );
}
