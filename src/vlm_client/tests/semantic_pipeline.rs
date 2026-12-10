use super::*;

use super::support::{pipeline_client, pipeline_page};

#[tokio::test]
async fn semantic_pipeline_http_completes_while_encoder_owns_blocks() {
    let (mut client, state, mut arrivals) = pipeline_client(&[0], None).await;
    let (started_tx, mut started_rx) = mpsc::unbounded_channel();
    let (completed_tx, mut completed_rx) = mpsc::unbounded_channel();
    let (release_encoder_tx, release_encoder_rx) = std_mpsc::channel();
    let release_encoder_rx = Arc::new(std::sync::Mutex::new(Some(release_encoder_rx)));
    client.set_semantic_scheduler_hook(SemanticSchedulerHook {
        before_encode: Arc::new(move |order| {
            if order == 1 {
                let _ = started_tx.send(order);
                release_encoder_rx
                    .lock()
                    .unwrap()
                    .take()
                    .unwrap()
                    .recv()
                    .unwrap();
            }
        }),
        after_encode: Arc::new(|_| {}),
        state: Arc::new(|_, _, _| {}),
        completed: Arc::new(move |order| {
            let _ = completed_tx.send(order);
        }),
    });
    let task = tokio::spawn(pipeline_page(client, 2, 2 << 20));
    assert_eq!(
        timeout(Duration::from_secs(2), arrivals.recv())
            .await
            .unwrap(),
        Some(0)
    );
    assert_eq!(
        timeout(Duration::from_secs(2), started_rx.recv())
            .await
            .unwrap(),
        Some(1)
    );
    state.release[0].notify_one();
    assert_eq!(
        timeout(Duration::from_secs(2), completed_rx.recv())
            .await
            .unwrap(),
        Some(0)
    );
    release_encoder_tx.send(()).unwrap();
    let result = timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap();
    assert!(result.is_ok(), "{result:?}");
}

#[tokio::test]
async fn semantic_pipeline_replenishes_before_slow_sibling() {
    let (mut client, state, mut arrivals) = pipeline_client(&[0], None).await;
    let (started_tx, mut started_rx) = mpsc::unbounded_channel();
    let (release_encoder_tx, release_encoder_rx) = std_mpsc::channel();
    let release_encoder_rx = Arc::new(std::sync::Mutex::new(Some(release_encoder_rx)));
    client.set_semantic_scheduler_hook(SemanticSchedulerHook {
        before_encode: Arc::new(move |order| {
            if order == 1 {
                let _ = started_tx.send(order);
                release_encoder_rx
                    .lock()
                    .unwrap()
                    .take()
                    .unwrap()
                    .recv()
                    .unwrap();
            }
        }),
        after_encode: Arc::new(|_| {}),
        state: Arc::new(|_, _, _| {}),
        completed: Arc::new(|_| {}),
    });
    let task = tokio::spawn(pipeline_page(client, 2, 2 << 20));
    assert_eq!(
        timeout(Duration::from_secs(2), arrivals.recv())
            .await
            .unwrap(),
        Some(0)
    );
    assert_eq!(
        timeout(Duration::from_secs(2), started_rx.recv())
            .await
            .unwrap(),
        Some(1)
    );
    release_encoder_tx.send(()).unwrap();
    assert_eq!(
        timeout(Duration::from_secs(2), arrivals.recv())
            .await
            .unwrap(),
        Some(1)
    );
    assert_eq!(
        timeout(Duration::from_secs(2), arrivals.recv())
            .await
            .unwrap(),
        Some(2)
    );
    assert!(state.active.load(Ordering::SeqCst) >= 1);
    state.release[0].notify_one();
    assert!(
        timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap()
            .is_ok()
    );
}

#[tokio::test]
async fn semantic_pipeline_bounds_count_and_encoded_bytes() {
    let (mut client, state, mut arrivals) = pipeline_client(&[0, 1], None).await;
    let observations = Arc::new(std::sync::Mutex::new(vec![]));
    let observed = observations.clone();
    client.set_semantic_scheduler_hook(SemanticSchedulerHook {
        before_encode: Arc::new(|_| {}),
        after_encode: Arc::new(|_| {}),
        state: Arc::new(move |resident, reservation, requests| {
            observed
                .lock()
                .unwrap()
                .push((resident, reservation, requests));
        }),
        completed: Arc::new(|_| {}),
    });
    let batch_cap = 2 << 20;
    let task = tokio::spawn(pipeline_page(client, 2, batch_cap));
    assert_eq!(
        timeout(Duration::from_secs(5), arrivals.recv())
            .await
            .unwrap(),
        Some(0)
    );
    assert_eq!(
        timeout(Duration::from_secs(5), arrivals.recv())
            .await
            .unwrap(),
        Some(1)
    );
    state.release[1].notify_one();
    assert_eq!(
        timeout(Duration::from_secs(5), arrivals.recv())
            .await
            .unwrap(),
        Some(2)
    );
    state.release[0].notify_one();
    assert!(
        timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap()
            .is_ok()
    );
    let observations = observations.lock().unwrap();
    assert!(
        observations
            .iter()
            .all(
                |(resident, reservation, requests)| resident.saturating_add(*reservation)
                    <= batch_cap
                    && *requests <= 2
            )
    );
    assert!(state.peak.load(Ordering::SeqCst) <= 2);
}

#[tokio::test]
async fn semantic_pipeline_preserves_order() {
    let (mut client, state, mut arrivals) = pipeline_client(&[0], None).await;
    let (started_tx, mut started_rx) = mpsc::unbounded_channel();
    let (release_encoder_tx, release_encoder_rx) = std_mpsc::channel();
    let release_encoder_rx = Arc::new(std::sync::Mutex::new(Some(release_encoder_rx)));
    client.set_semantic_scheduler_hook(SemanticSchedulerHook {
        before_encode: Arc::new(move |order| {
            if order == 1 {
                let _ = started_tx.send(order);
                release_encoder_rx
                    .lock()
                    .unwrap()
                    .take()
                    .unwrap()
                    .recv()
                    .unwrap();
            }
        }),
        after_encode: Arc::new(|_| {}),
        state: Arc::new(|_, _, _| {}),
        completed: Arc::new(|_| {}),
    });
    let task = tokio::spawn(pipeline_page(client, 2, 2 << 20));
    assert_eq!(
        timeout(Duration::from_secs(2), arrivals.recv())
            .await
            .unwrap(),
        Some(0)
    );
    assert_eq!(
        timeout(Duration::from_secs(2), started_rx.recv())
            .await
            .unwrap(),
        Some(1)
    );
    release_encoder_tx.send(()).unwrap();
    assert_eq!(
        timeout(Duration::from_secs(2), arrivals.recv())
            .await
            .unwrap(),
        Some(1)
    );
    assert_eq!(
        timeout(Duration::from_secs(2), arrivals.recv())
            .await
            .unwrap(),
        Some(2)
    );
    state.release[0].notify_one();
    let (snapshot, _, _, _, _) = timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        snapshot
            .into_iter()
            .map(|block| block.content.unwrap())
            .collect::<Vec<_>>(),
        ["reply-0", "reply-9", "reply-19"]
    );
}

#[tokio::test]
async fn semantic_pipeline_recovers_failed_requests_and_continues() {
    let (mut client, state, mut arrivals) = pipeline_client(&[0], Some(0)).await;
    let (started_tx, mut started_rx) = mpsc::unbounded_channel();
    let (release_encoder_tx, release_encoder_rx) = std_mpsc::channel();
    let release_encoder_rx = Arc::new(std::sync::Mutex::new(Some(release_encoder_rx)));
    let (encoded_tx, mut encoded_rx) = mpsc::unbounded_channel();
    client.set_semantic_scheduler_hook(SemanticSchedulerHook {
        before_encode: Arc::new(move |order| {
            let _ = started_tx.send(order);
            if order == 1 {
                release_encoder_rx
                    .lock()
                    .unwrap()
                    .take()
                    .unwrap()
                    .recv()
                    .unwrap();
            }
        }),
        after_encode: Arc::new(move |order| {
            let _ = encoded_tx.send(order);
        }),
        state: Arc::new(|_, _, _| {}),
        completed: Arc::new(|_| {}),
    });
    let task = tokio::spawn(pipeline_page(client, 2, 2 << 20));
    assert_eq!(
        timeout(Duration::from_secs(2), arrivals.recv())
            .await
            .unwrap(),
        Some(0)
    );
    assert_eq!(
        timeout(Duration::from_secs(2), started_rx.recv())
            .await
            .unwrap(),
        Some(0)
    );
    assert_eq!(
        timeout(Duration::from_secs(2), started_rx.recv())
            .await
            .unwrap(),
        Some(1)
    );
    // Unblock the encoder before the failing reply arrives: the failed request must degrade
    // to a warning with empty content, not abort the pipeline.
    release_encoder_tx.send(()).unwrap();
    state.release[0].notify_one();
    let (snapshot, _, _, _, warnings) = timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("semantic request failed"))
    );
    assert_eq!(
        snapshot
            .into_iter()
            .map(|block| block.content.unwrap())
            .collect::<Vec<_>>(),
        ["", "reply-9", "reply-19"]
    );
    assert_eq!(
        timeout(Duration::from_secs(2), encoded_rx.recv())
            .await
            .unwrap(),
        Some(0)
    );
    assert_eq!(
        timeout(Duration::from_secs(2), encoded_rx.recv())
            .await
            .unwrap(),
        Some(1)
    );
    assert_eq!(state.active.load(Ordering::SeqCst), 0);
}
