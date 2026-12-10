use super::*;

use super::support::{mock_client, mock_state};
use super::window_support::*;

#[tokio::test]
async fn snapshot_windows_share_document_budgets() {
    let state = window_state();
    state.layouts.store(2, Ordering::SeqCst);
    let client = window_client(state).await;
    let image = Arc::new(RgbImage::new(8, 8));
    let deadline = Instant::now() + Duration::from_secs(5);
    let page_encoded = client
        .official_two_step_snapshot_window_with_budgets(
            vec![Arc::clone(&image)],
            false,
            true,
            true,
            4,
            2,
            2,
            1 << 20,
            1 << 20,
            Arc::new(ByteBudget::new(1 << 20)),
            Arc::new(ByteBudget::new(1 << 20)),
            deadline,
        )
        .await
        .unwrap()[0]
        .3 as u64;
    let encoded = Arc::new(ByteBudget::new(page_encoded * 2 - 1));
    let raw = Arc::new(ByteBudget::new(1 << 20));
    client
        .official_two_step_snapshot_window_with_budgets(
            vec![Arc::clone(&image)],
            false,
            true,
            true,
            4,
            2,
            2,
            1 << 20,
            1 << 20,
            Arc::clone(&encoded),
            Arc::clone(&raw),
            deadline,
        )
        .await
        .unwrap();
    let result = client
        .official_two_step_snapshot_window_with_budgets(
            vec![image],
            false,
            true,
            true,
            4,
            2,
            2,
            1 << 20,
            1 << 20,
            encoded,
            raw,
            deadline,
        )
        .await;
    assert!(
        matches!(
            &result,
            Err(VlmError::LimitExceeded {
                resource: "encoded document bytes",
                limit,
                actual,
            }) if *limit == page_encoded * 2 - 1 && *actual == page_encoded * 2
        ),
        "{result:?}"
    );
}

#[tokio::test]
async fn snapshot_window_caps_page_pipelines_and_keeps_page_order() {
    let state = window_state();
    let client = window_client_with_concurrency(state.clone(), 8).await;
    let owners = (0..5)
        .map(|n| Arc::new(RgbImage::from_pixel(8, 8, image::Rgb([n, 0, 0]))))
        .collect::<Vec<_>>();
    let pages = owners.iter().map(Arc::clone).collect::<Vec<_>>();
    let task = tokio::spawn({
        let client = client.clone();
        async move {
            client
                .official_two_step_snapshot_window_with_budgets_and_page_semaphore(
                    pages,
                    false,
                    true,
                    true,
                    4,
                    2,
                    2,
                    1 << 20,
                    1 << 20,
                    Arc::new(ByteBudget::new(1 << 20)),
                    Arc::new(ByteBudget::new(1 << 20)),
                    Instant::now() + Duration::from_secs(10),
                    Arc::new(Semaphore::new(2)),
                )
                .await
        }
    });
    timeout(Duration::from_secs(5), state.first_two.wait())
        .await
        .unwrap();
    assert_eq!(state.peak.load(Ordering::SeqCst), 2);
    assert_eq!(state.layouts.load(Ordering::SeqCst), 2);
    assert!(
        timeout(Duration::from_millis(100), state.third_layout.notified())
            .await
            .is_err()
    );
    state.release.notify_waiters();
    let pages = timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(state.peak.load(Ordering::SeqCst), 2);
    assert_eq!(state.layouts.load(Ordering::SeqCst), 5);
    assert_eq!(
        pages
            .iter()
            .map(|page| page.0[0].bbox.unwrap().left)
            .collect::<Vec<_>>(),
        vec![0.1, 0.2, 0.3, 0.4, 0.5]
    );
    assert_eq!(pages[0].0[0].content.as_deref(), Some("  raw semantic  "));
    assert_eq!(pages[0].1[0].content.as_deref(), Some("raw semantic"));
    assert!(owners.iter().all(|image| Arc::strong_count(image) == 1));
}

#[tokio::test]
async fn route_page_semaphore_honors_four_permits_and_bounds_the_next_page() {
    let state = window_state_with_admission_limit(4);
    let client = window_client_with_concurrency(state.clone(), 8).await;
    let pages = (0..5)
        .map(|n| Arc::new(RgbImage::from_pixel(8, 8, image::Rgb([n, 0, 0]))))
        .collect();
    let permits = Arc::new(Semaphore::new(4));
    let task = tokio::spawn({
        let client = client.clone();
        async move {
            client
                .official_two_step_snapshot_window_with_budgets_and_page_semaphore(
                    pages,
                    false,
                    true,
                    true,
                    4,
                    2,
                    2,
                    1 << 20,
                    1 << 20,
                    Arc::new(ByteBudget::new(1 << 20)),
                    Arc::new(ByteBudget::new(1 << 20)),
                    Instant::now() + Duration::from_secs(10),
                    permits,
                )
                .await
        }
    });
    timeout(Duration::from_secs(5), state.first_two.wait())
        .await
        .unwrap();
    assert_eq!(state.layouts.load(Ordering::SeqCst), 4);
    assert!(
        timeout(Duration::from_millis(100), state.third_layout.notified())
            .await
            .is_err()
    );
    state.release.notify_waiters();
    timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(state.layouts.load(Ordering::SeqCst), 5);
}

#[tokio::test]
async fn official_page_permit_acquisition_respects_deadline() {
    let state = mock_state();
    let client = mock_client(state.clone()).await;
    let permits = client.official_page_semaphore.available_permits();
    let held = client
        .official_page_semaphore
        .clone()
        .acquire_many_owned(permits as u32)
        .await
        .unwrap();
    assert_eq!(client.official_page_semaphore.available_permits(), 0);

    let result = timeout(
        Duration::from_secs(1),
        client.official_two_step_snapshot_page_core(
            Arc::new(RgbImage::new(8, 8)),
            false,
            true,
            true,
            4,
            2,
            2,
            1 << 20,
            1 << 20,
            Arc::new(ByteBudget::new(1 << 20)),
            Arc::new(ByteBudget::new(1 << 20)),
            Arc::new(ByteBudget::new(1 << 20)),
            Instant::now() + Duration::from_millis(20),
            client.official_page_semaphore.clone(),
        ),
    )
    .await
    .unwrap();
    assert!(matches!(
        result,
        Err(VlmError::Timeout {
            operation: "official PDF"
        })
    ));
    assert_eq!(state.requests.load(Ordering::SeqCst), 0);
    assert_eq!(client.official_page_semaphore.available_permits(), 0);
    drop(held);
    assert_eq!(client.official_page_semaphore.available_permits(), permits);
}
