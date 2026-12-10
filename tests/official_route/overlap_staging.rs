use crate::overlap_support::{
    OverlapMock, assert_clean_stem, assert_permits_reacquirable, overlap_route,
    staging_failure_budget,
};
use crate::support::{configured_client, published_page_indexes, route_options, tiny_pdf};
use axum::Router;
use mineru::{
    ProgressCallback, ProgressEvent,
    input_prepare::{DocumentKind, PreparedPdf},
};
use std::{
    sync::{Arc, Mutex, atomic::Ordering},
    time::Duration,
};

#[tokio::test]
async fn route_staging_overlaps_next_window_vlm() {
    // 12 pages in two 6-page windows: the first layout of window N+1 (layout #7) must arrive
    // before the final staged DocumentPageCompleted of window N (page 5), while window N+1's
    // VLM is held on the server so the route provably cannot continue past phase B.
    let mock = OverlapMock::new(7, 12);
    let client = configured_client(
        Router::new().route("/v1/chat/completions", overlap_route(mock.clone())),
        8,
    )
    .await;

    let events = Arc::new(Mutex::new(Vec::new()));
    let callback: ProgressCallback = {
        let mock = mock.clone();
        let events = Arc::clone(&events);
        Arc::new(move |event| {
            if let ProgressEvent::DocumentPageCompleted {
                page_index,
                completed,
                total,
                ..
            } = event
            {
                let seq = mock.seq.fetch_add(1, Ordering::SeqCst);
                mock.log
                    .lock()
                    .unwrap()
                    .push((seq, format!("completed-{page_index}")));
                if page_index == 0 {
                    mock.page_zero_completed.notify_one();
                }
                events.lock().unwrap().push((page_index, completed, total));
            }
        })
    };

    let output = tempfile::tempdir().unwrap();
    let output_root = output.path().to_path_buf();
    let prepared = PreparedPdf {
        bytes: tiny_pdf(12),
        kind: DocumentKind::Pdf,
        original: tiny_pdf(12),
    };
    let route = tokio::spawn(async move {
        client
            .parse_and_write_prepared_pdf_with_events(
                prepared,
                route_options(6),
                &output_root,
                "overlap",
                Some(callback),
            )
            .await
    });

    tokio::time::timeout(
        Duration::from_secs(5),
        mock.second_window_entered.notified(),
    )
    .await
    .expect("window N+1 first layout did not enter");
    // Wait for the final staged event of window N (page 5) while window N+1 VLM is held.
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if mock.log_seq("completed-5").is_some() {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("window N staging did not complete");
    assert!(
        !route.is_finished(),
        "route must still wait for held window N+1 VLM"
    );

    let layout_seq = mock
        .log_seq("layout-7")
        .expect("window N+1 first layout recorded");
    let final_stage_seq = mock
        .log_seq("completed-5")
        .expect("window N final event recorded");
    assert!(
        layout_seq < final_stage_seq,
        "window N+1 VLM must start before window N staging finishes (layout {layout_seq} vs staged {final_stage_seq})"
    );

    let _ = mock.release.send(true);
    let manifest = tokio::time::timeout(Duration::from_secs(10), route)
        .await
        .expect("route timed out")
        .unwrap()
        .expect("overlapping route failed");

    mock.assert_no_lingering_layout("overlap").await;
    assert_eq!(mock.layouts.load(Ordering::SeqCst), 12);
    assert_eq!(mock.requests.load(Ordering::SeqCst), 12);
    assert!(mock.peak.load(Ordering::SeqCst) <= 8, "HTTP high water");
    assert!(
        mock.layout_peak.load(Ordering::SeqCst) <= 8,
        "layout HTTP high water"
    );
    assert!(
        mock.raw_response_bytes.load(Ordering::SeqCst) as u64
            <= route_options(6).max_raw_output_bytes as u64
    );
    assert_eq!(
        published_page_indexes(&manifest, "overlap"),
        (0..12u64).collect::<Vec<_>>()
    );
    let events = events.lock().unwrap();
    assert_eq!(
        events
            .iter()
            .map(|(index, _, _)| *index)
            .collect::<Vec<_>>(),
        (0..12).collect::<Vec<_>>()
    );
    assert!(
        events
            .iter()
            .all(|(_, completed, total)| { *completed <= *total && *total == 12 }),
        "completion counters stay bounded and document-total accurate"
    );
}

#[tokio::test]
async fn route_next_window_vlm_failure_disposes_partially_staged_window() {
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
                route_options(6),
                &route_output,
                "failed-vlm",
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
        .expect("window N was not partially staged");
    assert!(!route.is_finished());
    mock.fail_next_window.store(true, Ordering::SeqCst);
    let _ = mock.release.send(true);

    let error = tokio::time::timeout(Duration::from_secs(10), route)
        .await
        .expect("route timed out after next-window VLM failure")
        .unwrap()
        .expect_err("route must fail");
    assert!(
        matches!(error, mineru::VlmError::Http { status: 500, .. }),
        "unexpected error: {error}"
    );
    mock.assert_no_lingering_layout("next-window VLM failure")
        .await;
    assert!(
        (7..=12).contains(&mock.layouts.load(Ordering::SeqCst)),
        "window N's six layouts plus at least one next-window layout were admitted"
    );
    assert!(!output_root.join("failed-vlm/vlm").exists());
    assert_clean_stem(output.path(), "failed-vlm").await;
    // The failed route's next-window requests may keep the layout counter inside the hold range;
    // the re-acquirability probe must not inherit the failure mode.
    mock.fail_next_window.store(false, Ordering::SeqCst);
    let _ = mock.release.send(true);
    assert_permits_reacquirable(&client, output.path()).await;
}

#[tokio::test]
async fn route_staging_failure_drops_next_window_vlm() {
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

    // Staging budget calibrated so page 0 of window N stages fully and the next page's first
    // preview write exceeds the cumulative staged-text allowance (see staging_failure_budget()).
    let mut options = route_options(6);
    options.max_staged_text_bytes = staging_failure_budget().await;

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
                "failed-stage",
                Some(callback),
            )
            .await
    });

    tokio::time::timeout(
        Duration::from_secs(5),
        mock.second_window_entered.notified(),
    )
    .await
    .expect("window N+1 VLM did not start before staging failure");
    tokio::time::timeout(Duration::from_secs(5), mock.page_zero_completed.notified())
        .await
        .expect("window N did not stage its first page");

    let error = tokio::time::timeout(Duration::from_secs(10), route)
        .await
        .expect("route timed out after staging failure")
        .unwrap()
        .expect_err("route must fail");
    assert!(
        matches!(
            error,
            mineru::VlmError::LimitExceeded {
                resource: "staged text/JSON bytes",
                ..
            }
        ),
        "unexpected staging error: {error}"
    );
    // Release the in-flight window N+1 handlers so the observation seam drains.
    let _ = mock.release.send(true);
    mock.assert_no_lingering_layout("staging failure").await;
    assert!(!output_root.join("failed-stage/vlm").exists());
    assert_clean_stem(output.path(), "failed-stage").await;
    assert_permits_reacquirable(&client, output.path()).await;
}
