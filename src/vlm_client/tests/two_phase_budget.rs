use super::*;

use super::support::*;

#[tokio::test]
async fn two_phase_batch_degraded_candidates_do_not_charge_document_encoded_budget() {
    // Same tiny-layout client as the degrade test: layout bytes stay negligible while the
    // noisy full-size crops encode far more.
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
    let image = Arc::new(RgbImage::from_fn(600, 600, |x, y| {
        image::Rgb([
            ((x * 31 + y * 17) % 4) as u8,
            ((x * 17 + y * 31) % 4) as u8,
            ((x + y) % 4) as u8,
        ])
    }));
    let run = |semantic_cap: usize, batch: usize, encoded_budget: u64| {
        let client = client.clone();
        let image = Arc::clone(&image);
        async move {
            client
                .official_two_step_snapshot_window_with_budgets(
                    vec![image],
                    false,
                    true,
                    true,
                    8,
                    semantic_cap,
                    3,
                    batch,
                    batch,
                    Arc::new(ByteBudget::new(encoded_budget)),
                    Arc::new(ByteBudget::new(1 << 20)),
                    Instant::now() + Duration::from_secs(10),
                )
                .await
                .map(|mut pages| pages.remove(0))
        }
    };
    let layout_only = run(0, 1 << 20, 1 << 20).await.unwrap();
    let one = run(1, 1 << 20, 1 << 20).await.unwrap();
    let two = run(2, 1 << 20, 1 << 20).await.unwrap();
    let layout = layout_only.3;
    let first = one.3 - layout_only.3;
    let second = two.3 - one.3;
    assert!(first > 0 && second > 0, "probe sizes must be nonzero");
    // A batch cap admitting exactly the first candidate batch-degrades the second. The
    // document encoded budget fits the retained bytes (layout + first) but not the bytes of
    // the encoded-then-degraded second candidate: degraded candidates never reach the
    // server, so they must not count against the document budget or fail the page.
    let batch = first + second - 1;
    let (snapshot, _, _, _, warnings) = run(2, batch, (layout + first) as u64)
        .await
        .expect("batch-degraded candidates must not fail the document encoded budget");
    assert!(
        snapshot[0]
            .content
            .as_deref()
            .is_some_and(|content| !content.is_empty())
    );
    assert_eq!(snapshot[1].content.as_deref(), Some(""));
    assert_eq!(
        warnings
            .iter()
            .filter(|w| w.contains("exceed the batch cap"))
            .count(),
        1,
        "{warnings:?}"
    );
    // The counter-case: retained candidates over the document budget still fail hard.
    let result = run(2, batch, (layout + first - 1) as u64).await;
    assert!(
        matches!(
            &result,
            Err(VlmError::LimitExceeded {
                resource: "encoded document bytes",
                ..
            })
        ),
        "{result:?}"
    );
}

#[tokio::test]
async fn classic_degraded_candidates_do_not_charge_document_encoded_budget() {
    // Mirror of the two-phase budget test on the classic path: per-request-degraded
    // candidates never charge the document encoded budget, and retained candidates over
    // that budget still fail the page hard.
    //
    // Classic has no permanent batch elimination. The pre-admission gate
    // (resident_bytes <= batch - request_cap) only holds a candidate back while the single
    // in-flight request occupies its slot; once that request completes, the slot's lease is
    // released (resident_bytes -= lease) and the gate re-admits the candidate. A post-encode
    // batch overflow is also unreachable in classic: the gate keeps resident_before <=
    // batch - request_cap and the per-request check keeps bytes <= request_cap, so
    // resident_after <= batch always holds. Batch-capped candidates are therefore neither
    // charged nor permanently dropped — they are simply re-queued behind the slot.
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
            max_concurrency: 8,
            ..Default::default()
        },
        MinerUVlmConfig {
            concurrency_model: ConcurrencyModel::Classic,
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
    let run = |semantic_cap: usize, request_cap: usize, batch_cap: usize, encoded_budget: u64| {
        let client = client.clone();
        let image = Arc::clone(&image);
        async move {
            client
                .official_two_step_snapshot_window_with_budgets(
                    vec![image],
                    false,
                    true,
                    true,
                    8,
                    semantic_cap,
                    3,
                    request_cap,
                    batch_cap,
                    Arc::new(ByteBudget::new(encoded_budget)),
                    Arc::new(ByteBudget::new(1 << 20)),
                    Instant::now() + Duration::from_secs(10),
                )
                .await
                .map(|mut pages| pages.remove(0))
        }
    };
    let layout_only = run(0, 1 << 20, 1 << 20, 1 << 20).await.unwrap();
    let one = run(1, 1 << 20, 1 << 20, 1 << 20).await.unwrap();
    let two = run(2, 1 << 20, 1 << 20, 1 << 20).await.unwrap();
    let layout = layout_only.3;
    let first = one.3 - layout_only.3;
    let second = two.3 - one.3;
    assert!(first > 0 && second > 0, "probe sizes must be nonzero");
    // Per-request-degraded candidate: encoded over the per-request cap degrades to empty
    // content; a budget below candidate 0's own bytes still succeeds, proving the degraded
    // candidate was not charged.
    let (snapshot, _, _, _, warnings) = run(1, first / 2, 1 << 20, (layout + first - 1) as u64)
        .await
        .expect("per-request-degraded candidates must not fail the document encoded budget");
    assert_eq!(snapshot[0].content.as_deref(), Some(""));
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("exceed the per-request cap")),
        "{warnings:?}"
    );
    // A retained candidate over the document budget still fails hard.
    let result = run(1, 1 << 20, 1 << 20, (layout + first - 1) as u64).await;
    assert!(
        matches!(
            &result,
            Err(VlmError::LimitExceeded {
                resource: "encoded document bytes",
                ..
            })
        ),
        "{result:?}"
    );
    // Classic single-slot re-admission: with request == batch == max(first, second),
    // candidate 0 fits exactly, and while its request is in flight the gate holds candidate
    // 1 back. When the request completes, the slot's lease is released and the gate
    // re-admits candidate 1; it encodes within the per-request cap, is retained, and is
    // charged — so a budget holding only candidate 0 (layout + first) fails. This pins the
    // correct classic semantics: the batch cap delays rather than eliminates, and the
    // re-admitted candidate is charged like any retained candidate.
    let result = run(
        2,
        first.max(second),
        first.max(second),
        (layout + first) as u64,
    )
    .await;
    assert!(
        matches!(
            &result,
            Err(VlmError::LimitExceeded {
                resource: "encoded document bytes",
                ..
            })
        ),
        "{result:?}"
    );
}

#[tokio::test]
async fn two_phase_document_resident_budget_fails_hard() {
    let (client, _state, _arrivals) =
        pipeline_client_with_model(&[], None, ConcurrencyModel::TwoPhase).await;
    let layout_only = pipeline_page_capped(client.clone(), 0, 3, 1 << 20)
        .await
        .unwrap();
    let one = pipeline_page_capped(client.clone(), 1, 3, 1 << 20)
        .await
        .unwrap();
    let first = one.3 - layout_only.3;
    // A document-resident budget that holds a single candidate: the second retained candidate
    // trips the ledger and fails the whole page — a hard error like the encoded budget.
    let result = client
        .official_two_step_snapshot_page_core(
            Arc::new(RgbImage::new(32, 32)),
            false,
            true,
            true,
            8,
            3,
            3,
            1 << 20,
            1 << 20,
            Arc::new(ByteBudget::new(1 << 20)),
            Arc::new(ByteBudget::new(1 << 20)),
            Arc::new(ByteBudget::new(first as u64)),
            Instant::now() + Duration::from_secs(10),
            client.official_page_semaphore.clone(),
        )
        .await;
    assert!(
        matches!(
            &result,
            Err(VlmError::LimitExceeded {
                resource: "encoded resident bytes",
                ..
            })
        ),
        "{result:?}"
    );
}

#[tokio::test]
async fn two_phase_window_resident_budget_scales_with_window_pages_not_page_concurrency() {
    // A tiny-layout client keeps the layout image negligible so the per-page batch cap can be
    // tightened down to the retained candidate bytes without skipping the layout request.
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
    let image = Arc::new(RgbImage::from_fn(600, 600, |x, y| {
        image::Rgb([
            ((x * 31 + y * 17) % 4) as u8,
            ((x * 17 + y * 31) % 4) as u8,
            ((x + y) % 4) as u8,
        ])
    }));
    let probe = |semantic_cap: usize| {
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
    let layout_only = probe(0).await.unwrap();
    let all = probe(3).await.unwrap();
    // Each page's retained encoded bytes; charged once per page against the window's
    // document-wide resident ledger.
    let page_charge = all.3 - layout_only.3;
    assert!(page_charge > 0, "probe pages must retain encoded bytes");
    assert!(
        layout_only.3 <= page_charge,
        "layout bytes ({}) must fit under the per-page batch cap so the layout request survives",
        layout_only.3
    );
    // A two-permit page semaphore with a four-page window: the resident cap must cover the
    // window's four cumulative page charges, not just the two pages running at once. A batch
    // cap of one page's charge leaves the old (permit-scaled) formula at 2x the window total.
    let permits = Arc::new(Semaphore::new(2));
    let result = client
        .official_two_step_snapshot_window_with_budgets_and_page_semaphore(
            (0..4).map(|_| Arc::clone(&image)).collect(),
            false,
            true,
            true,
            8,
            3,
            3,
            page_charge,
            page_charge,
            Arc::new(ByteBudget::new(1 << 22)),
            Arc::new(ByteBudget::new(1 << 22)),
            Instant::now() + Duration::from_secs(10),
            permits,
        )
        .await;
    let pages = result.expect("a four-page window must not trip the resident ledger");
    assert_eq!(pages.len(), 4);
    // The semantic phase really ran on every page (three blocks with content each).
    assert!(
        pages
            .iter()
            .all(|page| page.0.len() == 3 && page.0.iter().all(|block| block.content.is_some())),
        "{pages:?}"
    );
}
