use super::*;

use super::support::{PipelineState, pipeline_chat};

#[tokio::test]
async fn two_phase_backfills_table_token_map_after_all_encodes() {
    let app = Router::new().route(
            "/v1/chat/completions",
            post(|Json(request): Json<serde_json::Value>| async move {
                let content = if request.to_string().contains("Layout Detection") {
                    "<|box_start|>0 0 1000 1000<|box_end|><|ref_start|>table<|ref_end|><|box_start|>100 100 200 200<|box_end|><|ref_start|>image<|ref_end|>"
                } else {
                    // [AAAA] is the token `mask_and_encode_table_image` inserts for the first
                    // absorbed image; the cleaner only resolves it when the map was backfilled.
                    "[AAAA]"
                };
                Json(json!({"choices":[{"finish_reason":"stop","message":{"content":content}}]}))
            }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = MinerUVlmClient::connect(
        VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            ..Default::default()
        },
        MinerUVlmConfig {
            concurrency_model: ConcurrencyModel::TwoPhase,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let (_, cleaned, _, _, _) = client
        .official_two_step_snapshot_window(
            vec![Arc::new(RgbImage::new(32, 32))],
            false,
            true,
            true,
            8,
            2,
            2,
            1 << 20,
            1 << 20,
            1 << 20,
            1 << 20,
            Instant::now() + Duration::from_secs(5),
        )
        .await
        .unwrap()
        .pop()
        .unwrap();
    // post_process strips the map key itself after cleaning, so the map's effect is observed
    // through the resolved data URL in the table content.
    assert_eq!(cleaned[0].block_type, BlockKind::TABLE);
    assert!(
        cleaned[0]
            .content
            .as_deref()
            .is_some_and(|content| content.contains("data:image/jpeg")),
        "{:?}",
        cleaned[0].content
    );
}

#[tokio::test]
async fn two_phase_limits_per_page_in_flight_semantic_requests_to_batch_cap() {
    // HTTP concurrency 8, batch cap 2, three retained candidates: without the per-page batch
    // semaphore all three requests would be dispatched at once; with it the third stays
    // parked until one of the first two completes.
    let (arrivals, mut receiver) = mpsc::unbounded_channel();
    let state = PipelineState {
        arrivals,
        semantic: Arc::new(AtomicUsize::new(0)),
        release: (0..3).map(|_| Arc::new(Notify::new())).collect(),
        hold: vec![true, true, true],
        fail: None,
        active: Arc::new(AtomicUsize::new(0)),
        peak: Arc::new(AtomicUsize::new(0)),
    };
    let app = Router::new()
        .route("/v1/chat/completions", post(pipeline_chat))
        .with_state(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = MinerUVlmClient::connect(
        VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            max_concurrency: 8,
            ..Default::default()
        },
        MinerUVlmConfig {
            concurrency_model: ConcurrencyModel::TwoPhase,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let image = Arc::new(RgbImage::new(32, 32));
    let task = tokio::spawn({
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
                    3,
                    2,
                    1 << 20,
                    1 << 20,
                    1 << 20,
                    1 << 20,
                    Instant::now() + Duration::from_secs(10),
                )
                .await
                .map(|mut pages| pages.remove(0))
        }
    });
    // The two batch permits are taken: the first two semantic requests arrive and park at
    // the server; the third stays parked on the per-page batch semaphore.
    assert_eq!(
        timeout(Duration::from_secs(2), receiver.recv())
            .await
            .unwrap(),
        Some(0)
    );
    assert_eq!(
        timeout(Duration::from_secs(2), receiver.recv())
            .await
            .unwrap(),
        Some(1)
    );
    assert!(
        timeout(Duration::from_millis(300), receiver.recv())
            .await
            .is_err(),
        "third semantic request dispatched while two are in flight"
    );
    assert!(state.peak.load(Ordering::SeqCst) <= 2);
    // Release the first request; the third acquires the freed batch permit and arrives.
    state.release[0].notify_waiters();
    assert_eq!(
        timeout(Duration::from_secs(2), receiver.recv())
            .await
            .unwrap(),
        Some(2)
    );
    state.release[1].notify_waiters();
    state.release[2].notify_waiters();
    timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(
        state.peak.load(Ordering::SeqCst) <= 2,
        "per-page batch cap of 2 exceeded"
    );
}

/// Tiny-layout two-phase client whose chunk size is fixed by the test. The tiny layout
/// keeps layout bytes negligible so the per-page batch cap binds on candidate bytes only.
async fn chunked_two_phase_client(chunk: usize) -> MinerUVlmClient {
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
    let mut client = MinerUVlmClient::connect(
        VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            max_concurrency: 8,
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
    client.set_encode_cpu_parallelism(chunk);
    client
}

#[tokio::test]
async fn two_phase_chunked_encoding_holds_residency_at_the_batch_cap() {
    // Chunk size 1 with three candidates spans three chunks. A batch cap admitting only the
    // first candidate must still degrade the later chunks' candidates to empty content with
    // one batch-cap warning each — the chunked retain/degrade is the unchunked drain split
    // across chunk boundaries, so the resident ledger never accumulates past the cap.
    let client = chunked_two_phase_client(1).await;
    let image = Arc::new(RgbImage::from_fn(600, 600, |x, y| {
        image::Rgb([
            ((x * 31 + y * 17) % 4) as u8,
            ((x * 17 + y * 31) % 4) as u8,
            ((x + y) % 4) as u8,
        ])
    }));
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
    let three = page(3, 1 << 20).await.unwrap();
    let first = one.3 - layout_only.3;
    let second = two.3 - one.3;
    let third = three.3 - two.3;
    assert!(
        first > 0 && second > 0 && third > 0,
        "probe sizes must be nonzero"
    );
    // Batch cap admits exactly the first candidate (>= every single candidate's bytes, so
    // the per-request check passes) but not the first two combined: the second and third
    // candidates (later chunks) degrade to empty content via the batch cap, one
    // "exceed the batch cap" warning each.
    let (snapshot, _, _, _, warnings) = page(3, second.max(third)).await.unwrap();
    assert!(
        snapshot[0]
            .content
            .as_deref()
            .is_some_and(|content| !content.is_empty())
    );
    assert_eq!(snapshot[1].content.as_deref(), Some(""));
    assert_eq!(snapshot[2].content.as_deref(), Some(""));
    assert_eq!(
        warnings
            .iter()
            .filter(|w| w.contains("exceed the batch cap"))
            .count(),
        2,
        "{warnings:?}"
    );
}

#[tokio::test]
async fn two_phase_chunk_boundary_accumulates_resident_bytes_identically() {
    // Same three candidates and a batch cap admitting all of them: chunk size 1 (three
    // chunks, resident_bytes carries across chunk boundaries) must yield results identical
    // to a single unchunked run (chunk size 3). This pins the cross-chunk resident_bytes
    // accumulation — no double-counting, no missed count, identical degradation.
    let run = |chunk: usize, semantic_cap: usize| {
        let client = chunked_two_phase_client(chunk);
        let image = Arc::new(RgbImage::from_fn(600, 600, |x, y| {
            image::Rgb([
                ((x * 31 + y * 17) % 4) as u8,
                ((x * 17 + y * 31) % 4) as u8,
                ((x + y) % 4) as u8,
            ])
        }));
        async move {
            let client = client.await;
            client
                .official_two_step_snapshot_window(
                    vec![image],
                    false,
                    true,
                    true,
                    8,
                    semantic_cap,
                    3,
                    1 << 20,
                    1 << 20,
                    1 << 20,
                    1 << 20,
                    Instant::now() + Duration::from_secs(10),
                )
                .await
                .map(|mut pages| pages.remove(0))
        }
    };
    let chunked = run(1, 3).await.unwrap();
    let unchunked = run(3, 3).await.unwrap();
    assert_eq!(
        chunked
            .0
            .iter()
            .map(|block| (block.block_type.clone(), block.content.clone()))
            .collect::<Vec<_>>(),
        unchunked
            .0
            .iter()
            .map(|block| (block.block_type.clone(), block.content.clone()))
            .collect::<Vec<_>>()
    );
    assert_eq!(chunked.2, unchunked.2, "raw bytes must match");
    assert_eq!(chunked.3, unchunked.3, "encoded bytes must match");
    assert_eq!(chunked.4, unchunked.4, "warnings must match");
}
