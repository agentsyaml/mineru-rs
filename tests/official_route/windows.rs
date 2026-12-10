use crate::support::{
    configured_client, empty_completion, published_page_indexes, route_options, sized_pdf, tiny_pdf,
};
use axum::{Json, Router, extract::State as AxumState, routing::post};
use mineru::PdfInput;
use serde_json::Value;
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Barrier, Notify};

#[tokio::test]
async fn processing_window_two_does_not_roll_into_the_next_window() {
    #[derive(Clone)]
    struct State {
        layouts: Arc<AtomicUsize>,
        second_entered: Arc<Notify>,
        third_entered: Arc<Notify>,
        fourth_entered: Arc<Notify>,
        fifth_entered: Arc<Notify>,
        release_second: Arc<Notify>,
        release_fourth: Arc<Notify>,
    }
    async fn handler(
        AxumState(state): AxumState<State>,
        Json(request): Json<Value>,
    ) -> Json<Value> {
        if request.to_string().contains("Layout Detection") {
            let layout = state.layouts.fetch_add(1, Ordering::SeqCst) + 1;
            match layout {
                2 => {
                    state.second_entered.notify_one();
                    state.release_second.notified().await;
                }
                3 => state.third_entered.notify_one(),
                4 => {
                    state.fourth_entered.notify_one();
                    state.release_fourth.notified().await;
                }
                5 => state.fifth_entered.notify_one(),
                _ => {}
            }
        }
        empty_completion()
    }

    let state = State {
        layouts: Arc::new(AtomicUsize::new(0)),
        second_entered: Arc::new(Notify::new()),
        third_entered: Arc::new(Notify::new()),
        fourth_entered: Arc::new(Notify::new()),
        fifth_entered: Arc::new(Notify::new()),
        release_second: Arc::new(Notify::new()),
        release_fourth: Arc::new(Notify::new()),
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
    let route = tokio::spawn({
        let input = tiny_pdf(6);
        async move {
            client
                .parse_and_write_official_pdf(
                    PdfInput::Bytes(input),
                    route_options(2),
                    &output_root,
                    "many",
                )
                .await
        }
    });

    tokio::time::timeout(Duration::from_secs(5), state.second_entered.notified())
        .await
        .expect("layout #2 did not enter");
    assert!(
        tokio::time::timeout(Duration::from_millis(100), state.third_entered.notified())
            .await
            .is_err()
    );
    state.release_second.notify_one();
    tokio::time::timeout(Duration::from_secs(5), state.fourth_entered.notified())
        .await
        .expect("layout #4 did not enter");
    assert!(
        tokio::time::timeout(Duration::from_millis(100), state.fifth_entered.notified())
            .await
            .is_err()
    );
    state.release_fourth.notify_one();

    let manifest = tokio::time::timeout(Duration::from_secs(10), route)
        .await
        .expect("route test timed out")
        .unwrap()
        .unwrap();
    assert_eq!(state.layouts.load(Ordering::SeqCst), 6);
    let middle: Value =
        serde_json::from_slice(&std::fs::read(manifest.vlm_dir.join("many_middle.json")).unwrap())
            .unwrap();
    let pages = middle["pdf_info"].as_array().unwrap();
    assert_eq!(pages.len(), 6);
    for (index, page) in pages.iter().enumerate() {
        assert_eq!(page["page_idx"], index);
    }
}

#[tokio::test]
async fn selected_custom_and_rgb_limited_windows_preserve_boundaries() {
    #[derive(Clone)]
    struct State {
        requests: Arc<AtomicUsize>,
        first: Arc<Barrier>,
        release: Arc<Notify>,
    }
    async fn handler(AxumState(state): AxumState<State>) -> Json<Value> {
        let request = state.requests.fetch_add(1, Ordering::SeqCst) + 1;
        if request == 1 {
            state.first.wait().await;
            state.release.notified().await;
        }
        empty_completion()
    }

    let state = State {
        requests: Arc::new(AtomicUsize::new(0)),
        first: Arc::new(Barrier::new(2)),
        release: Arc::new(Notify::new()),
    };
    let client = configured_client(
        Router::new()
            .route("/v1/chat/completions", post(handler))
            .with_state(state.clone()),
        8,
    )
    .await;
    let output = tempfile::tempdir().unwrap();
    let output_root = output.path().to_path_buf();
    let route = tokio::spawn({
        let input = tiny_pdf(6);
        async move {
            let mut options = route_options(3);
            options.start_page = 1;
            options.end_page = Some(4);
            // At the route's 200dpi scale, a 1pt page is 3x3 RGB pixels (27 bytes).
            options.max_in_flight_image_bytes = 27;
            client
                .parse_and_write_official_pdf(
                    PdfInput::Bytes(input),
                    options,
                    &output_root,
                    "selected",
                )
                .await
        }
    });
    state.first.wait().await;
    assert!(
        tokio::time::timeout(Duration::from_millis(100), async {
            while state.requests.load(Ordering::SeqCst) < 2 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .is_err()
    );
    state.release.notify_one();
    let manifest = tokio::time::timeout(Duration::from_secs(10), route)
        .await
        .expect("route timed out")
        .unwrap()
        .unwrap();
    assert_eq!(state.requests.load(Ordering::SeqCst), 4);
    let middle: Value = serde_json::from_slice(
        &std::fs::read(manifest.vlm_dir.join("selected_middle.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        middle["pdf_info"]
            .as_array()
            .unwrap()
            .iter()
            .map(|page| page["page_idx"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        vec![1, 2, 3, 4]
    );
}

#[tokio::test]
async fn size_one_windows_do_not_overlap() {
    #[derive(Clone)]
    struct State {
        requests: Arc<AtomicUsize>,
        entered: Arc<Barrier>,
        release: Arc<Notify>,
    }
    async fn handler(AxumState(state): AxumState<State>) -> Json<Value> {
        let request = state.requests.fetch_add(1, Ordering::SeqCst) + 1;
        if request == 1 {
            state.entered.wait().await;
            state.release.notified().await;
        }
        empty_completion()
    }

    let state = State {
        requests: Arc::new(AtomicUsize::new(0)),
        entered: Arc::new(Barrier::new(2)),
        release: Arc::new(Notify::new()),
    };
    let client = configured_client(
        Router::new()
            .route("/v1/chat/completions", post(handler))
            .with_state(state.clone()),
        8,
    )
    .await;
    let output = tempfile::tempdir().unwrap();
    let output_root = output.path().to_path_buf();
    let route = tokio::spawn({
        let input = tiny_pdf(2);
        async move {
            client
                .parse_and_write_official_pdf(
                    PdfInput::Bytes(input),
                    route_options(1),
                    &output_root,
                    "one",
                )
                .await
        }
    });
    state.entered.wait().await;
    assert!(
        tokio::time::timeout(Duration::from_millis(100), async {
            while state.requests.load(Ordering::SeqCst) < 2 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .is_err()
    );
    state.release.notify_one();
    assert!(
        tokio::time::timeout(Duration::from_secs(10), route)
            .await
            .expect("route timed out")
            .unwrap()
            .is_ok()
    );
    assert_eq!(state.requests.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn route_full_cap_fallback_window_does_not_overlap() {
    // Page sizes: 1x1pt (27 RGB bytes, fits a 40-byte half slot), 1.5x1.5pt (75 bytes, exceeds
    // the half slot but fits the 80-byte full cap -> full-cap fallback), then 1x1pt again.
    let input = sized_pdf(&[(1.0, 1.0), (1.5, 1.5), (1.0, 1.0)]);
    #[derive(Clone)]
    struct State {
        layouts: Arc<AtomicUsize>,
        fallback_entered: Arc<Notify>,
        release_fallback: Arc<Notify>,
        next_window_entered: Arc<Notify>,
    }
    async fn handler(
        AxumState(state): AxumState<State>,
        Json(request): Json<Value>,
    ) -> Json<Value> {
        if request.to_string().contains("Layout Detection") {
            let layout = state.layouts.fetch_add(1, Ordering::SeqCst) + 1;
            match layout {
                2 => {
                    state.fallback_entered.notify_one();
                    state.release_fallback.notified().await;
                }
                3 => state.next_window_entered.notify_one(),
                _ => {}
            }
        }
        empty_completion()
    }

    let state = State {
        layouts: Arc::new(AtomicUsize::new(0)),
        fallback_entered: Arc::new(Notify::new()),
        release_fallback: Arc::new(Notify::new()),
        next_window_entered: Arc::new(Notify::new()),
    };
    let client = configured_client(
        Router::new()
            .route("/v1/chat/completions", post(handler))
            .with_state(state.clone()),
        8,
    )
    .await;
    let mut options = route_options(2);
    options.max_in_flight_image_bytes = 80;
    let output = tempfile::tempdir().unwrap();
    let output_root = output.path().to_path_buf();
    let route = tokio::spawn(async move {
        client
            .parse_and_write_official_pdf(PdfInput::Bytes(input), options, &output_root, "fallback")
            .await
    });

    // The full-cap fallback page's layout (layout #2) is held. No next-window VLM (layout #3)
    // may be admitted while it is in flight: the fallback is a declared memory-bound exception.
    tokio::time::timeout(Duration::from_secs(5), state.fallback_entered.notified())
        .await
        .expect("fallback page VLM did not enter");
    assert!(
        tokio::time::timeout(
            Duration::from_millis(200),
            state.next_window_entered.notified()
        )
        .await
        .is_err(),
        "next-window VLM must not overlap the full-cap fallback page"
    );
    assert!(!route.is_finished());
    state.release_fallback.notify_one();
    tokio::time::timeout(Duration::from_secs(5), state.next_window_entered.notified())
        .await
        .expect("next window VLM did not resume after the fallback");

    let manifest = tokio::time::timeout(Duration::from_secs(10), route)
        .await
        .expect("route timed out")
        .unwrap()
        .expect("fallback route failed");
    assert_eq!(state.layouts.load(Ordering::SeqCst), 3);
    assert_eq!(published_page_indexes(&manifest, "fallback"), vec![0, 1, 2]);
}
