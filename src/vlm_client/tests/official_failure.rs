use super::*;

use super::support::{mock_client, mock_state};
use super::window_support::*;

#[tokio::test]
async fn failed_page_releases_pipeline_permit_for_later_page() {
    let state = FailWindowState {
        // Both initial handlers and the test cross together before one handler fails.
        entered: Arc::new(Barrier::new(3)),
        pending: Arc::new(Notify::new()),
        later: Arc::new(Notify::new()),
        failures: Arc::new(AtomicUsize::new(0)),
    };
    let client = fail_window_client_with_concurrency(state.clone(), 8).await;
    let owners = (0..3)
        .map(|n| Arc::new(RgbImage::from_pixel(8, 8, image::Rgb([n, 0, 0]))))
        .collect::<Vec<_>>();
    let pages = owners.iter().map(Arc::clone).collect::<Vec<_>>();
    let task = tokio::spawn(async move {
        let raw = Arc::new(ByteBudget::new(1 << 20));
        let encoded = Arc::new(ByteBudget::new(1 << 20));
        futures_util::future::join_all(pages.into_iter().map(|image| {
            client.official_two_step_snapshot_page_core(
                image,
                false,
                true,
                true,
                4,
                2,
                2,
                1 << 20,
                1 << 20,
                raw.clone(),
                encoded.clone(),
                Arc::new(ByteBudget::new(1 << 20)),
                Instant::now() + Duration::from_secs(10),
                client.official_page_semaphore.clone(),
            )
        }))
        .await
    });
    timeout(Duration::from_secs(5), state.entered.wait())
        .await
        .unwrap();
    timeout(Duration::from_secs(5), state.later.notified())
        .await
        .unwrap();
    state.pending.notify_one();
    let results = timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        results
            .iter()
            .filter(|result| matches!(result, Err(VlmError::Http { status: 500, .. })))
            .count(),
        1
    );
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 2);
    assert!(owners.iter().all(|image| Arc::strong_count(image) == 1));
}

#[tokio::test]
async fn snapshot_window_drops_pending_sibling_after_http_failure() {
    let state = FailWindowState {
        // Both handlers and the test cross together before one handler fails.
        entered: Arc::new(Barrier::new(3)),
        pending: Arc::new(Notify::new()),
        later: Arc::new(Notify::new()),
        failures: Arc::new(AtomicUsize::new(0)),
    };
    let client = fail_window_client(state.clone()).await;
    let owners = vec![
        Arc::new(RgbImage::from_pixel(8, 8, image::Rgb([255, 0, 0]))),
        Arc::new(RgbImage::from_pixel(8, 8, image::Rgb([0, 0, 0]))),
    ];
    let pages = owners.iter().map(Arc::clone).collect::<Vec<_>>();
    let task = tokio::spawn(async move {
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
                1 << 20,
                Instant::now() + Duration::from_secs(10),
            )
            .await
    });
    timeout(Duration::from_secs(5), state.entered.wait())
        .await
        .unwrap();
    assert!(matches!(
        timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap(),
        Err(VlmError::Http { status: 500, .. })
    ));
    assert!(owners.iter().all(|image| Arc::strong_count(image) == 1));
    state.pending.notify_one();
}

#[tokio::test]
async fn official_semantic_batch_rejects_invalid_caps() {
    let client = mock_client(mock_state()).await;
    let image = Arc::new(RgbImage::new(32, 32));
    let deadline = Instant::now() + Duration::from_secs(2);
    let zero = client
        .official_two_step_snapshot_page_core(
            image.clone(),
            false,
            true,
            true,
            4,
            1,
            0,
            1,
            1,
            Arc::new(ByteBudget::new(1 << 20)),
            Arc::new(ByteBudget::new(1 << 20)),
            Arc::new(ByteBudget::new(1 << 20)),
            deadline,
            client.official_page_semaphore.clone(),
        )
        .await;
    assert!(matches!(zero, Err(VlmError::InvalidConfig(_))));
    let invalid = client
        .official_two_step_snapshot_page_core(
            image.clone(),
            false,
            true,
            true,
            4,
            1,
            1,
            2,
            1,
            Arc::new(ByteBudget::new(1 << 20)),
            Arc::new(ByteBudget::new(1 << 20)),
            Arc::new(ByteBudget::new(1 << 20)),
            deadline,
            client.official_page_semaphore.clone(),
        )
        .await;
    assert!(matches!(invalid, Err(VlmError::InvalidConfig(_))));
}
