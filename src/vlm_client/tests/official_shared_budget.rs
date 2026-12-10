use super::*;

use super::window_support::*;

#[tokio::test]
#[ignore = "full VLM snapshot-window resource integration e2e"]
async fn snapshot_window_shares_encoded_budget_and_keeps_exact_local_caps() {
    let state = window_state();
    state.layouts.store(2, Ordering::SeqCst); // no admission hold in this limit test
    let client = window_client(state.clone()).await;
    let image = Arc::new(RgbImage::from_pixel(8, 8, image::Rgb([7, 0, 0])));
    let layout_bytes = client
        .preprocessor
        .prepare_rgb_for_layout_capped(&image, u64::MAX)
        .unwrap()
        .image
        .data
        .len();
    let pages = vec![Arc::clone(&image), Arc::clone(&image)];
    // 1. A page whose layout image alone exceeds the encoded-request cap degrades to an empty
    //    layout with a warning, never failing the document.
    let degraded = client
        .official_two_step_snapshot_window(
            pages.iter().map(Arc::clone).collect(),
            false,
            true,
            true,
            4,
            2,
            2,
            layout_bytes - 1,
            layout_bytes - 1,
            1 << 20,
            1 << 20,
            Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap();
    let (snapshot, _, _, _, warnings) = &degraded[0];
    assert!(snapshot.is_empty());
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("continuing with an empty layout")),
        "{warnings:?}"
    );
    // 2. An encoded semantic candidate exceeding the per-request cap degrades to empty content
    //    for that block with a warning. Low-amplitude noise keeps the layout bytes small while
    //    the full-size page crops encode above the per-request cap.
    let tiny = window_client_with_layout(state.clone(), (11, 10)).await;
    let noisy = Arc::new(RgbImage::from_fn(600, 600, |x, y| {
        image::Rgb([
            ((x * 31 + y * 17) % 4) as u8,
            ((x * 17 + y * 31) % 4) as u8,
            ((x + y) % 4) as u8,
        ])
    }));
    let tiny_layout = tiny
        .preprocessor
        .prepare_rgb_for_layout_capped(&noisy, u64::MAX)
        .unwrap()
        .image
        .data
        .len();
    let degraded = tiny
        .official_two_step_snapshot_window(
            vec![noisy],
            false,
            true,
            true,
            4,
            2,
            2,
            tiny_layout,
            1 << 20,
            1 << 20,
            1 << 20,
            Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap();
    let (snapshot, _, _, _, warnings) = &degraded[0];
    assert_eq!(snapshot.len(), 1);
    assert_eq!(snapshot[0].content.as_deref(), Some(""));
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("exceed the per-request cap")),
        "{warnings:?}"
    );
    // 3. A batch cap below the request cap is a configuration error (guard), never silently
    //    accepted: admission is gated on `batch - request` and candidate bytes never exceed
    //    the request cap, so the guard is the batch policy's only reachable rejection.
    assert!(matches!(
        client
            .official_two_step_snapshot_window(
                pages.iter().map(Arc::clone).collect(),
                false,
                true,
                true,
                4,
                2,
                2,
                1 << 20,
                layout_bytes - 1,
                1 << 20,
                1 << 20,
                Instant::now() + Duration::from_secs(2)
            )
            .await,
        Err(VlmError::InvalidConfig { .. })
    ));
    // 4. The shared encoded document budget is charged across the window.
    assert!(matches!(
        client
            .official_two_step_snapshot_window(
                pages.iter().map(Arc::clone).collect(),
                false,
                true,
                true,
                4,
                2,
                2,
                1 << 20,
                1 << 20,
                layout_bytes * 2 - 1,
                1 << 20,
                Instant::now() + Duration::from_secs(2)
            )
            .await,
        Err(VlmError::LimitExceeded {
            resource: "encoded document bytes",
            ..
        })
    ));
    assert_eq!(Arc::strong_count(&image), 3);
}

#[tokio::test]
async fn snapshot_window_counts_complete_ignored_json_against_shared_raw_budget() {
    let mut state = window_state();
    state.ignored = 4096;
    let body = serde_json::to_vec(&json!({"ignored":"x".repeat(state.ignored),"choices":[{"finish_reason":"stop","message":{"content":"<|box_start|>0 0 1 1<|box_end|><|ref_start|>text<|ref_end|><|rotate_up|>"}}]})).unwrap();
    let client = window_client(state.clone()).await;
    let owners = vec![Arc::new(RgbImage::new(8, 8)), Arc::new(RgbImage::new(8, 8))];
    let pages = owners.iter().map(Arc::clone).collect::<Vec<_>>();
    let task = tokio::spawn({
        let client = client.clone();
        async move {
            client
                .official_two_step_snapshot_window(
                    pages,
                    false,
                    true,
                    true,
                    4,
                    2,
                    2,
                    1 << 20,
                    1 << 20,
                    1 << 20,
                    body.len() * 2 - 1,
                    Instant::now() + Duration::from_secs(10),
                )
                .await
        }
    });
    timeout(Duration::from_secs(5), state.first_two.wait())
        .await
        .unwrap();
    state.release.notify_waiters();
    assert!(matches!(
        timeout(Duration::from_secs(10), task)
            .await
            .unwrap()
            .unwrap(),
        Err(VlmError::LimitExceeded { .. })
    ));
    assert!(owners.iter().all(|image| Arc::strong_count(image) == 1));
}
