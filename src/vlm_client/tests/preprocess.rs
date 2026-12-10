use super::*;

use super::fixtures::{block, sized_image_input};
use super::support::{mock_client, mock_client_with, mock_state};

#[tokio::test]
async fn semantic_remote_url_is_rejected_before_request() {
    let state = mock_state();
    let client = mock_client(state.clone()).await;
    let result = client
        .layout_detect(
            VlmImageInput::RemoteUrl("https://example.com/image.png".parse().unwrap()),
            None,
        )
        .await;
    assert!(matches!(result, Err(VlmError::InvalidImageInput(_))));
    assert_eq!(state.requests.load(Ordering::SeqCst), 0);
}

#[test]
fn layout_type_round_trip_preserves_metadata_and_merge_state() {
    let original = block(BlockKind::TEXT);
    let round_trip = to_vlm(from_vlm(original.clone()));
    assert_eq!(round_trip.block_type, original.block_type);
    assert_eq!(round_trip.merge_prev, original.merge_prev);
    assert_eq!(round_trip.metadata, original.metadata);
}

#[test]
fn official_snapshot_preserves_raw_reply_and_caller_metadata() {
    let mut raw = block(BlockKind::TEXT);
    raw.angle = Some(Rotation::Deg0);
    raw.content = Some("  raw text  ".into());
    raw.merge_prev = None;
    raw.metadata.extend(Map::from_iter([
        ("sub_type".into(), json!("paragraph")),
        ("_caller_key".into(), json!("kept")),
        ("type".into(), json!("reserved")),
        ("_skip_asset".into(), json!(true)),
        ("_table_image_token_map".into(), json!({})),
        ("_absorbed_by_table".into(), json!(0)),
        (COVERED_IMAGE_CAPTION.into(), json!(true)),
    ]));
    let (snapshot, _) = official_snapshot_block(raw.clone()).unwrap();
    assert_eq!(snapshot.content.as_deref(), Some("  raw text  "));
    assert_eq!(snapshot.merge_prev, Some(false));
    assert_eq!(snapshot.sub_type.as_deref(), Some("paragraph"));
    assert_eq!(snapshot.extra["_caller_key"], "kept");
    assert!(!snapshot.extra.contains_key("type"));
    assert!(!snapshot.extra.contains_key("_skip_asset"));
    assert!(!snapshot.extra.contains_key("_table_image_token_map"));
    assert!(!snapshot.extra.contains_key("_absorbed_by_table"));
    assert!(!snapshot.extra.contains_key(COVERED_IMAGE_CAPTION));

    let mut cleaned = from_vlm(raw);
    vlm_postprocess::clean_block(&mut cleaned, "  raw text  ".into());
    assert_ne!(snapshot.content, cleaned.content);

    let mut nontext = block(BlockKind::TABLE);
    nontext.angle = Some(Rotation::Deg0);
    assert_eq!(official_snapshot_block(nontext).unwrap().0.merge_prev, None);
}

#[test]
fn official_snapshot_missing_angle_defaults_to_unrotated() {
    let (snapshot, warning) = official_snapshot_block(block(BlockKind::TEXT)).unwrap();
    assert_eq!(snapshot.angle, Some(Rotation::Deg0));
    assert!(warning.is_some());
}

#[test]
fn prepares_layout_and_parses_fixture() {
    let pre = MinerUVlmPreprocessor {
        config: MinerUVlmConfig::default(),
    };
    let prepared = pre
        .prepare_for_layout(DynamicImage::new_rgb8(10, 20))
        .unwrap();
    assert_eq!(prepared.image.media_type, "image/png");
    assert!(!prepared.image.data.is_empty());
    let parsed = pre
        .parse_layout_output(include_str!("../../../tests/fixtures/vlm/layout.txt"))
        .unwrap();
    assert_eq!(parsed.len(), 4);
    assert_eq!(parsed[1].block_type, BlockKind::TABLE);
}

#[test]
fn capped_preprocessing_rejects_derived_allocations() {
    let pre = MinerUVlmPreprocessor {
        config: MinerUVlmConfig::default(),
    };
    let resized = pre.resize_by_need(DynamicImage::new_rgb8(13, 13)).unwrap();
    assert_eq!((resized.width(), resized.height()), (29, 29));
    assert!(matches!(
        pre.resize_by_need_capped(DynamicImage::new_rgb8(13, 13), 800),
        Err(VlmError::LimitExceeded {
            resource: "image pixels",
            limit: 800,
            actual: 841,
        })
    ));
    let mut blocks = vec![block(BlockKind::TABLE)];
    let candidate = SemanticCandidate {
        original_index: 0,
        block: from_vlm(blocks[0].clone()),
        absorbed: vec![],
    };
    assert!(matches!(
        pre.encode_semantic_candidate_capped(&RgbImage::new(13, 13), &mut blocks, &candidate, 800,),
        Err(VlmError::LimitExceeded {
            resource: "image pixels",
            limit: 800,
            actual: 841,
        })
    ));
    assert!(matches!(
        pre.resize_by_need_capped(DynamicImage::new_rgb8(10_000, 1), 10_000),
        Err(VlmError::LimitExceeded {
            resource: "image pixels",
            limit: 10_000,
            actual: 2_000_000,
        })
    ));

    let pre = MinerUVlmPreprocessor {
        config: MinerUVlmConfig {
            layout_image_size: (u32::MAX, u32::MAX),
            ..Default::default()
        },
    };
    assert!(matches!(
        pre.prepare_for_layout_capped(DynamicImage::new_rgb8(1, 1), 100),
        Err(VlmError::LimitExceeded {
            resource: "image pixels",
            limit: 100,
            ..
        })
    ));
}

#[tokio::test]
async fn semantic_layout_route_enforces_preprocessing_pixel_cap_before_request() {
    let state = mock_state();
    let client = mock_client_with(
        state.clone(),
        VlmHttpConfig {
            max_decoded_pixels: 100,
            ..Default::default()
        },
        MinerUVlmConfig {
            layout_image_size: (11, 10),
            ..Default::default()
        },
    )
    .await;
    assert!(matches!(
        client.layout_detect(sized_image_input(1, 1), None).await,
        Err(VlmError::LimitExceeded {
            resource: "image pixels",
            limit: 100,
            actual: 110,
        })
    ));
    assert_eq!(state.requests.load(Ordering::SeqCst), 0);
}

#[test]
fn layout_parse_rejects_nonempty_garbage_but_keeps_valid_blocks() {
    let pre = MinerUVlmPreprocessor {
        config: MinerUVlmConfig::default(),
    };
    assert!(matches!(
        pre.parse_layout_output("garbage"),
        Err(VlmError::Protocol { .. })
    ));
    let parsed = pre
            .parse_layout_output("<|box_start|>0 0 0 1<|box_end|><|ref_start|>text<|ref_end|><|box_start|>1 1 2 2<|box_end|><|ref_start|>title<|ref_end|>")
            .unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].block_type, BlockKind::TITLE);
}

#[test]
fn prepare_extract_filters_images_and_keeps_table() {
    let pre = MinerUVlmPreprocessor {
        config: MinerUVlmConfig::default(),
    };
    let mut blocks = vec![
        block(BlockKind::TABLE),
        block(BlockKind::IMAGE),
        block(BlockKind::LIST),
    ];
    let prepared = pre
        .prepare_for_extract(&DynamicImage::new_rgb8(32, 32), &mut blocks, &[], None)
        .unwrap();
    assert_eq!(prepared.block_indices, vec![0]);
    assert_eq!(prepared.prompts, vec!["\nTable Recognition:"]);
}

#[test]
fn partial_prompt_and_sampling_maps_resolve_independently() {
    let exact = SamplingParams {
        temperature: Some(0.7),
        ..Default::default()
    };
    let fallback = SamplingParams {
        temperature: Some(0.2),
        ..Default::default()
    };
    let pre = MinerUVlmPreprocessor {
        config: MinerUVlmConfig {
            prompts: std::collections::BTreeMap::from([
                (BlockKind::TEXT.into(), "text prompt".into()),
                ("[default]".into(), "fallback prompt".into()),
            ]),
            sampling_params: std::collections::BTreeMap::from([
                (BlockKind::EQUATION.into(), exact.clone()),
                ("[default]".into(), fallback.clone()),
            ]),
            ..Default::default()
        },
    };
    assert_eq!(pre.prompt_for(BlockKind::EQUATION), "fallback prompt");
    assert_eq!(pre.sampling_for(BlockKind::EQUATION), Some(exact));
    assert_eq!(pre.prompt_for(BlockKind::TEXT), "text prompt");
    assert_eq!(pre.sampling_for(BlockKind::TEXT), Some(fallback.clone()));
    assert_eq!(pre.prompt_for("missing"), "fallback prompt");
    assert_eq!(pre.sampling_for("missing"), Some(fallback.clone()));
    assert_eq!(pre.prompt_for("[layout]"), "fallback prompt");
    assert_eq!(pre.sampling_for("[layout]"), Some(fallback));
}

#[test]
fn empty_exact_prompt_falls_back_to_default() {
    let pre = MinerUVlmPreprocessor {
        config: MinerUVlmConfig {
            prompts: std::collections::BTreeMap::from([
                (BlockKind::TEXT.into(), " \n ".into()),
                ("[default]".into(), "fallback prompt".into()),
            ]),
            ..Default::default()
        },
    };
    assert_eq!(pre.prompt_for(BlockKind::TEXT), "fallback prompt");
}

#[test]
fn semantic_crop_rotates_90_counter_clockwise_and_270_clockwise() {
    let mut image = RgbImage::new(2, 3);
    image.put_pixel(0, 0, image::Rgb([1, 0, 0]));
    image.put_pixel(1, 0, image::Rgb([2, 0, 0]));
    image.put_pixel(0, 2, image::Rgb([3, 0, 0]));
    image.put_pixel(1, 2, image::Rgb([4, 0, 0]));
    let bbox = NormalizedBbox::new(0., 0., 1., 1.).unwrap();
    let ccw = semantic_crop(&image, bbox, Some(Rotation::Deg90), u64::MAX).unwrap();
    let cw = semantic_crop(&image, bbox, Some(Rotation::Deg270), u64::MAX).unwrap();
    assert_eq!((ccw.width(), ccw.height()), (3, 2));
    assert_eq!(ccw.get_pixel(0, 1), &image::Rgb([1, 0, 0]));
    assert_eq!(ccw.get_pixel(2, 1), &image::Rgb([3, 0, 0]));
    assert_eq!(ccw.get_pixel(0, 0), &image::Rgb([2, 0, 0]));
    assert_eq!(ccw.get_pixel(2, 0), &image::Rgb([4, 0, 0]));
    assert_eq!(cw.get_pixel(2, 0), &image::Rgb([1, 0, 0]));
    assert_eq!(cw.get_pixel(2, 1), &image::Rgb([2, 0, 0]));
    assert_eq!(cw.get_pixel(0, 0), &image::Rgb([3, 0, 0]));
    assert_eq!(cw.get_pixel(0, 1), &image::Rgb([4, 0, 0]));
}

#[test]
fn expands_incremental_priorities() {
    assert_eq!(
        priority_for(3, VlmBatchPriority::All(None), true).unwrap(),
        vec![Some(0), Some(1), Some(2)]
    );
}
