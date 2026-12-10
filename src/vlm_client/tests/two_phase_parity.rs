use super::*;

use super::order_support::{order_client_with_model, order_page};
use super::support::{PipelineState, pipeline_chat};

#[tokio::test]
async fn two_phase_holds_all_requests_until_every_encode_finishes_and_backfills_by_order() {
    let (mut client, semantic) = order_client_with_model(ConcurrencyModel::TwoPhase).await;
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
    let task = tokio::spawn(order_page(client));
    assert_eq!(
        timeout(Duration::from_secs(2), started_rx.recv())
            .await
            .unwrap(),
        Some(1)
    );
    // The two-phase pipeline sends no semantic request while any encode is still running
    // (the classic pipeline would already have sent candidate 0's request here).
    sleep(Duration::from_millis(200)).await;
    assert_eq!(semantic.load(Ordering::SeqCst), 0);
    release_encoder_tx.send(()).unwrap();
    let (snapshot, _, _, _, warnings) = timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(semantic.load(Ordering::SeqCst), 3);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        snapshot
            .into_iter()
            .map(|block| block.content.unwrap())
            .collect::<Vec<_>>(),
        ["reply-0", "reply-9", "reply-19"]
    );
}

#[tokio::test]
async fn two_phase_and_classic_produce_identical_snapshots() {
    let (classic, _) = order_client_with_model(ConcurrencyModel::Classic).await;
    let (two_phase, _) = order_client_with_model(ConcurrencyModel::TwoPhase).await;
    let classic = order_page(classic).await.unwrap();
    let two_phase = order_page(two_phase).await.unwrap();
    assert_eq!(
        classic
            .0
            .iter()
            .map(|block| (block.block_type.clone(), block.content.clone()))
            .collect::<Vec<_>>(),
        two_phase
            .0
            .iter()
            .map(|block| (block.block_type.clone(), block.content.clone()))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        classic
            .1
            .iter()
            .map(|block| (block.block_type.clone(), block.content.clone()))
            .collect::<Vec<_>>(),
        two_phase
            .1
            .iter()
            .map(|block| (block.block_type.clone(), block.content.clone()))
            .collect::<Vec<_>>()
    );
    assert_eq!(classic.2, two_phase.2);
    assert_eq!(classic.3, two_phase.3);
    assert_eq!(classic.4, two_phase.4);
}

#[tokio::test]
async fn two_phase_degrades_candidates_over_the_batch_cap_like_classic() {
    // The pipeline mock served by a tiny-layout client: layout bytes stay negligible while
    // the noisy full-size crops encode far more, so the batch cap is the binding constraint.
    let (arrivals, _receiver) = mpsc::unbounded_channel();
    let state = PipelineState {
        arrivals,
        semantic: Arc::new(AtomicUsize::new(0)),
        release: (0..16).map(|_| Arc::new(Notify::new())).collect(),
        hold: vec![false; 16],
        fail: None,
        active: Arc::new(AtomicUsize::new(0)),
        peak: Arc::new(AtomicUsize::new(0)),
    };
    let app = Router::new()
        .route("/v1/chat/completions", post(pipeline_chat))
        .with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = MinerUVlmClient::connect(
        VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            max_concurrency: 2,
            ..Default::default()
        },
        MinerUVlmConfig {
            concurrency_model: ConcurrencyModel::TwoPhase,
            layout_image_size: (11, 10),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let image = Arc::new(RgbImage::from_fn(600, 600, |x, y| {
        image::Rgb([
            ((x * 31 + y * 17) % 4) as u8,
            ((x * 17 + y * 31) % 4) as u8,
            ((x + y) % 4) as u8,
        ])
    }));
    // Deterministic mock crops let us derive each candidate's encoded size from probe runs,
    // then set a batch cap that admits exactly the first candidate.
    let page = |semantic_cap: usize, batch: usize| {
        let client = client.clone();
        let image = Arc::clone(&image);
        async move {
            client
                .official_two_step_snapshot_window(
                    vec![image],
                    false,
                    true,
                    true,
                    8,
                    semantic_cap,
                    3,
                    batch,
                    batch,
                    1 << 20,
                    1 << 20,
                    Instant::now() + Duration::from_secs(10),
                )
                .await
                .map(|mut pages| pages.remove(0))
        }
    };
    let layout_only = page(0, 1 << 20).await.unwrap();
    let one = page(1, 1 << 20).await.unwrap();
    let two = page(2, 1 << 20).await.unwrap();
    let first = one.3 - layout_only.3;
    let second = two.3 - one.3;
    // Both caps equal `first + second - 1`: the first candidate fits, the second pushes the
    // resident ledger over the batch cap and degrades to empty content, exactly like classic.
    let (snapshot, _, _, _, warnings) = page(2, first + second - 1).await.unwrap();
    // Only candidate 0's request is ever sent (its reply text is probe-count dependent, but
    // non-empty); candidate 1 degrades to empty content; the third layout block has no
    // candidate at the cap of two and stays content-less.
    assert!(
        snapshot[0]
            .content
            .as_deref()
            .is_some_and(|content| !content.is_empty())
    );
    assert_eq!(snapshot[1].content.as_deref(), Some(""));
    assert_eq!(snapshot[2].content.as_deref(), None);
    assert_eq!(
        warnings
            .iter()
            .filter(|w| w.contains("exceed the batch cap"))
            .count(),
        1,
        "{warnings:?}"
    );
}
