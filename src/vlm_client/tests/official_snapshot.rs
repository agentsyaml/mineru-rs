use super::*;

use super::fixtures::block;

#[test]
fn official_layout_parse_stops_at_its_block_cap() {
    let pre = MinerUVlmPreprocessor {
        config: MinerUVlmConfig::default(),
    };
    let layout = "<|box_start|>0 0 1 1<|box_end|><|ref_start|>text<|ref_end|><|box_start|>2 2 3 3<|box_end|><|ref_start|>title<|ref_end|>";
    assert!(matches!(
        pre.parse_layout_output_capped(layout, 1),
        Err(VlmError::LimitExceeded {
            resource: "layout blocks",
            limit: 1,
            actual: 2
        })
    ));
}

#[test]
fn official_extraction_stops_before_an_extra_crop() {
    let pre = MinerUVlmPreprocessor {
        config: MinerUVlmConfig::default(),
    };
    assert!(matches!(
        pre.prepare_for_extract_capped(
            &DynamicImage::new_rgb8(32, 32),
            &mut [block(BlockKind::TEXT), block(BlockKind::TEXT)],
            &[],
            Some(false),
            1,
        ),
        Err(VlmError::LimitExceeded {
            resource: "semantic requests per page",
            limit: 1,
            actual: 2
        })
    ));
}

#[test]
fn official_extraction_suppresses_before_selecting_semantic_work() {
    let pre = MinerUVlmPreprocessor {
        config: MinerUVlmConfig::default(),
    };
    let mut blocks = [block(BlockKind::TABLE), block(BlockKind::TEXT)];
    let prepared = pre
        .prepare_for_extract_capped(
            &DynamicImage::new_rgb8(32, 32),
            &mut blocks,
            &[BlockKind::TABLE.into()],
            Some(false),
            1,
        )
        .unwrap();
    assert_eq!(prepared.block_indices, [1]);
}

#[test]
fn semantic_candidates_defer_table_crop_encoding_until_admitted() {
    let pre = MinerUVlmPreprocessor {
        config: MinerUVlmConfig::default(),
    };
    let mut blocks = [block(BlockKind::TABLE), block(BlockKind::IMAGE)];
    let candidates = pre
        .semantic_candidates(&mut blocks, &[], Some(false), 1)
        .unwrap();
    assert_eq!(candidates.len(), 1);
    assert!(!blocks[0].metadata.contains_key("_table_image_token_map"));
    pre.encode_semantic_candidate_capped(
        &RgbImage::new(32, 32),
        &mut blocks,
        &candidates[0],
        u64::MAX,
    )
    .unwrap();
    assert!(blocks[0].metadata.contains_key("_table_image_token_map"));
}

#[tokio::test]
async fn official_rgb_path_applies_flags_batches_and_byte_accounting() {
    let requests = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route(
            "/v1/chat/completions",
            post({
                let requests = requests.clone();
                move |Json(request): Json<serde_json::Value>| {
                    let requests = requests.clone();
                    async move {
                        requests.fetch_add(1, Ordering::SeqCst);
                        let content = if request.to_string().contains("Layout Detection") {
                            "<|box_start|>0 0 1000 1000<|box_end|><|ref_start|>text<|ref_end|><|rotate_up|><|box_start|>1 2 3 4<|box_end|><|ref_start|>table<|ref_end|><|rotate_right|><|box_start|>5 6 7 8<|box_end|><|ref_start|>text<|ref_end|><|rotate_down|>"
                        } else {
                            "recognized"
                        };
                        Json(json!({"choices":[{"finish_reason":"stop","message":{"content":content}}]}))
                    }
                }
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
        MinerUVlmConfig::default(),
    )
    .await
    .unwrap();
    let image = Arc::new(RgbImage::new(32, 32));
    let mut pages = client
        .official_two_step_snapshot_window(
            vec![Arc::clone(&image)],
            false,
            false,
            false,
            8,
            2,
            1,
            1 << 20,
            1 << 20,
            1 << 20,
            1 << 20,
            Instant::now() + Duration::from_secs(5),
        )
        .await
        .unwrap();
    assert_eq!(pages.len(), 1);
    let (snapshot, _, raw, encoded, warnings) = pages.pop().unwrap();
    assert_eq!(requests.load(Ordering::SeqCst), 3);
    assert!(snapshot[1].content.is_none());
    assert!(raw > 0 && encoded > 0);
    assert!(warnings.is_empty());
    assert_eq!(Arc::strong_count(&image), 1);
}
