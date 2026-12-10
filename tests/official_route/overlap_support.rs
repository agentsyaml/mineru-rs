use crate::support::{client, empty_completion, route_options, tiny_pdf};
use axum::{Json, http::StatusCode};
use mineru::{MinerUVlmClient, PdfInput};
use serde_json::Value;
use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::Notify;

/// Server-side observation of VLM requests for the two-window overlap tests. Layout request
/// numbers are 1-based admission order, so window N+1's first layout is `first_extra`.
#[derive(Clone)]
pub(crate) struct OverlapMock {
    pub(crate) requests: Arc<AtomicUsize>,
    pub(crate) active: Arc<AtomicUsize>,
    pub(crate) peak: Arc<AtomicUsize>,
    pub(crate) layouts: Arc<AtomicUsize>,
    pub(crate) layout_active: Arc<AtomicUsize>,
    pub(crate) layout_peak: Arc<AtomicUsize>,
    pub(crate) raw_response_bytes: Arc<AtomicUsize>,
    pub(crate) request_body_bytes: Arc<AtomicUsize>,
    pub(crate) seq: Arc<AtomicUsize>,
    pub(crate) log: Arc<Mutex<Vec<(usize, String)>>>,
    pub(crate) first_extra: usize,
    pub(crate) last_extra: usize,
    pub(crate) second_window_entered: Arc<Notify>,
    pub(crate) release: Arc<tokio::sync::watch::Sender<bool>>,
    pub(crate) hold_next_window: Arc<AtomicBool>,
    pub(crate) fail_next_window: Arc<AtomicBool>,
    pub(crate) page_zero_completed: Arc<Notify>,
}

/// Decrements the server-side activity counters even when a dropped client connection cancels
/// the handler task, so `layout_active` genuinely reflects only live VLM work.
struct ActiveGuard {
    active: Arc<AtomicUsize>,
    layout: Option<Arc<AtomicUsize>>,
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        if let Some(layout) = &self.layout {
            layout.fetch_sub(1, Ordering::SeqCst);
        }
        self.active.fetch_sub(1, Ordering::SeqCst);
    }
}

impl OverlapMock {
    pub(crate) fn new(first_extra: usize, last_extra: usize) -> Self {
        Self {
            requests: Arc::new(AtomicUsize::new(0)),
            active: Arc::new(AtomicUsize::new(0)),
            peak: Arc::new(AtomicUsize::new(0)),
            layouts: Arc::new(AtomicUsize::new(0)),
            layout_active: Arc::new(AtomicUsize::new(0)),
            layout_peak: Arc::new(AtomicUsize::new(0)),
            raw_response_bytes: Arc::new(AtomicUsize::new(0)),
            request_body_bytes: Arc::new(AtomicUsize::new(0)),
            seq: Arc::new(AtomicUsize::new(0)),
            log: Arc::new(Mutex::new(Vec::new())),
            first_extra,
            last_extra,
            second_window_entered: Arc::new(Notify::new()),
            release: Arc::new(tokio::sync::watch::channel(false).0),
            hold_next_window: Arc::new(AtomicBool::new(true)),
            fail_next_window: Arc::new(AtomicBool::new(false)),
            page_zero_completed: Arc::new(Notify::new()),
        }
    }

    pub(crate) fn log_seq(&self, label: &str) -> Option<usize> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .find(|(_, entry)| entry == label)
            .map(|(seq, _)| *seq)
    }

    pub(crate) async fn assert_no_lingering_layout(&self, context: &str) {
        let deadline = Instant::now() + Duration::from_secs(5);
        // Async sleep: a blocking sleep would stall every runtime worker the handlers run on.
        while self.layout_active.load(Ordering::SeqCst) != 0 {
            assert!(
                Instant::now() < deadline,
                "lingering VLM work for {context}: layout_active={}",
                self.layout_active.load(Ordering::SeqCst)
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

pub(crate) fn overlap_route(mock: OverlapMock) -> axum::routing::MethodRouter {
    axum::routing::post(move |Json(request): Json<Value>| {
        let state = mock.clone();
        async move { overlap_handler_inner(state, axum::Json(request)).await }
    })
}

async fn overlap_handler_inner(
    state: OverlapMock,
    Json(request): Json<Value>,
) -> Result<Json<Value>, StatusCode> {
    let body = request.to_string();
    state
        .request_body_bytes
        .fetch_add(body.len(), Ordering::SeqCst);
    state.requests.fetch_add(1, Ordering::SeqCst);
    let is_layout = body.contains("Layout Detection");
    let active = state.active.fetch_add(1, Ordering::SeqCst) + 1;
    state.peak.fetch_max(active, Ordering::SeqCst);
    let layout_counter = if is_layout {
        let active = state.layout_active.fetch_add(1, Ordering::SeqCst) + 1;
        state.layout_peak.fetch_max(active, Ordering::SeqCst);
        Some(Arc::clone(&state.layout_active))
    } else {
        None
    };
    let _guard = ActiveGuard {
        active: Arc::clone(&state.active),
        layout: layout_counter,
    };
    let layout_number = if is_layout {
        Some(state.layouts.fetch_add(1, Ordering::SeqCst) + 1)
    } else {
        None
    };
    if layout_number == Some(state.first_extra) {
        let seq = state.seq.fetch_add(1, Ordering::SeqCst);
        state
            .log
            .lock()
            .unwrap()
            .push((seq, format!("layout-{}", state.first_extra)));
        state.second_window_entered.notify_one();
    }
    let held = layout_number.is_some_and(|number| {
        state.hold_next_window.load(Ordering::SeqCst)
            && (state.first_extra..=state.last_extra).contains(&number)
    });
    let result = if held {
        if state.fail_next_window.load(Ordering::SeqCst) {
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        } else {
            let release = state.release.subscribe();
            // Timer-driven polling: axum/hyper handler tasks can be parked in a way that
            // skips the internal watch wake-up after a client disconnect, so re-observe the
            // released value on the tokio timer instead of relying on the change notification.
            while !*release.borrow() {
                tokio::time::sleep(Duration::from_millis(10)).await;
                if state.fail_next_window.load(Ordering::SeqCst) {
                    break;
                }
            }
            if state.fail_next_window.load(Ordering::SeqCst) {
                Err(StatusCode::INTERNAL_SERVER_ERROR)
            } else {
                Ok(empty_completion())
            }
        }
    } else {
        Ok(empty_completion())
    };
    if let Ok(reply) = &result {
        state
            .raw_response_bytes
            .fetch_add(reply.to_string().len(), Ordering::SeqCst);
    }
    result
}

/// Polls until no private staging directory remains under `output/stem`. Dropped staging
/// futures schedule capability cleanup on a dedicated thread, so residue removal is async.
pub(crate) async fn assert_clean_stem(output: &Path, stem: &str) {
    let root = output.join(stem);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let any = match std::fs::read_dir(&root) {
            Ok(entries) => entries
                .flatten()
                .any(|entry| entry.file_name().to_string_lossy().starts_with(".vlm-")),
            Err(_) => false,
        };
        if !any {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "staging residue was not cleaned under {stem}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Runs a fresh single-page document through the same client after a failed route: the page
/// semaphore, layout semaphore, and budgets must all still be usable.
pub(crate) async fn assert_permits_reacquirable(client: &MinerUVlmClient, output: &Path) {
    let manifest = tokio::time::timeout(
        Duration::from_secs(10),
        client.parse_and_write_official_pdf(
            PdfInput::Bytes(tiny_pdf(1)),
            route_options(1),
            output,
            "again",
        ),
    )
    .await
    .expect("second parse hung: admission permits were not released")
    .expect("second parse failed: admission permits leaked");
    assert!(manifest.vlm_dir.join("again_middle.json").is_file());
}

/// One page's total staged text allowance: page 0 of the overlap document stages fully, the
/// next page's preview write then exceeds the allowance and fails the route mid-staging.
pub(crate) async fn staging_failure_budget() -> usize {
    // Uses a plain non-holding client: only the route's own staging limits matter here.
    let client = client().await;
    // Probe the smallest budget that lets a single page stage completely.
    let mut low = 0usize;
    let mut high = 4096usize;
    let output = tempfile::tempdir().unwrap();
    while low < high {
        let probe = (low + high) / 2;
        let mut options = route_options(1);
        options.max_staged_text_bytes = probe;
        let succeeded = tokio::time::timeout(
            Duration::from_secs(10),
            client.parse_and_write_official_pdf(
                PdfInput::Bytes(tiny_pdf(1)),
                options,
                output.path(),
                "probe",
            ),
        )
        .await
        .expect("probe hung")
        .is_ok();
        if succeeded {
            high = probe;
        } else {
            low = probe + 1;
        }
    }
    // low is now the smallest per-page allowance that succeeds. Add one byte: page 0 fits, the
    // next page's first preview write pushes the cumulative total over.
    low + 1
}
