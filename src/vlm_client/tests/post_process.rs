use super::*;

use super::fixtures::block;

#[test]
fn post_process_keeps_caller_metadata_and_drops_containers() {
    let config = MinerUVlmConfig {
        abandon_list: true,
        abandon_paratext: false,
        handle_equation_block: false,
        ..Default::default()
    };
    let pre = MinerUVlmPreprocessor { config };
    let mut text = block(BlockKind::TEXT);
    text.metadata.insert("_caller_key".into(), json!("kept"));
    let paratext = block(BlockKind::HEADER);
    let equation_block = block(BlockKind::EQUATION_BLOCK);
    let list = block(BlockKind::LIST);
    let output = pre
        .post_process(vec![text, paratext, equation_block, list])
        .unwrap();
    assert_eq!(output.len(), 2);
    assert_eq!(output[0].metadata["_caller_key"], "kept");
    assert_eq!(output[1].block_type, BlockKind::HEADER);
}

#[test]
fn full_post_process_without_equation_handler_still_normalizes() {
    let pre = MinerUVlmPreprocessor {
        config: MinerUVlmConfig {
            handle_equation_block: false,
            ..Default::default()
        },
    };
    let mut text = block(BlockKind::TEXT);
    text.content = Some("  text  ".into());
    let mut item = block(BlockKind::LIST_ITEM);
    item.content = Some("- item".into());
    let mut equation = block(BlockKind::EQUATION);
    equation.content = Some(r"\[x\]".into());
    let output = pre
        .post_process(vec![text, item, equation, block(BlockKind::EQUATION_BLOCK)])
        .unwrap();
    assert_eq!(
        output
            .iter()
            .map(|block| block.block_type.as_str())
            .collect::<Vec<_>>(),
        vec![BlockKind::TEXT, BlockKind::TEXT, BlockKind::EQUATION]
    );
    assert_eq!(output[0].content.as_deref(), Some("text"));
    assert_eq!(output[1].content.as_deref(), Some("item"));
    assert_eq!(output[2].content.as_deref(), Some("x"));
}

#[test]
fn full_post_process_preserves_or_drops_lists_by_config() {
    let blocks = || {
        let mut list = block(BlockKind::LIST);
        list.metadata.insert("list_metadata".into(), json!("kept"));
        let mut item = block(BlockKind::LIST_ITEM);
        item.content = Some("- item".into());
        vec![block(BlockKind::TEXT), list, item]
    };
    let keep = MinerUVlmPreprocessor {
        config: MinerUVlmConfig {
            abandon_list: false,
            ..Default::default()
        },
    }
    .post_process(blocks())
    .unwrap();
    assert_eq!(
        keep.iter()
            .map(|block| block.block_type.as_str())
            .collect::<Vec<_>>(),
        vec![BlockKind::TEXT, BlockKind::LIST, BlockKind::TEXT]
    );
    assert_eq!(keep[1].metadata["list_metadata"], "kept");

    let drop = MinerUVlmPreprocessor {
        config: MinerUVlmConfig {
            abandon_list: true,
            ..Default::default()
        },
    }
    .post_process(blocks())
    .unwrap();
    assert_eq!(
        drop.iter()
            .map(|block| block.block_type.as_str())
            .collect::<Vec<_>>(),
        vec![BlockKind::TEXT, BlockKind::TEXT]
    );
}

#[test]
fn prepare_extract_suppresses_known_titles_and_removes_covered_captions() {
    let pre = MinerUVlmPreprocessor {
        config: MinerUVlmConfig::default(),
    };
    let mut blocks = vec![
        block(BlockKind::TITLE),
        block(BlockKind::IMAGE),
        block(BlockKind::IMAGE_CAPTION),
    ];
    let prepared = pre
        .prepare_for_extract(
            &DynamicImage::new_rgb8(32, 32),
            &mut blocks,
            &[BlockKind::TITLE.into()],
            Some(true),
        )
        .unwrap();
    assert_eq!(prepared.block_indices, vec![1]);
    assert!(!prepared.block_indices.contains(&2));
    assert_eq!(blocks[2].metadata[COVERED_IMAGE_CAPTION], true);
    let output = pre.post_process(blocks).unwrap();
    assert!(
        !output
            .iter()
            .any(|block| block.block_type == BlockKind::IMAGE_CAPTION)
    );
}

#[test]
fn simple_post_process_retains_equation_containers_lists_and_paratext() {
    let pre = MinerUVlmPreprocessor {
        config: MinerUVlmConfig {
            simple_post_process: true,
            abandon_paratext: true,
            abandon_list: true,
            ..Default::default()
        },
    };
    let output = pre
        .post_process(vec![
            block(BlockKind::EQUATION_BLOCK),
            block(BlockKind::HEADER),
            block(BlockKind::LIST),
        ])
        .unwrap();
    assert_eq!(
        output
            .iter()
            .map(|block| block.block_type.as_str())
            .collect::<Vec<_>>(),
        vec![
            BlockKind::EQUATION_BLOCK,
            BlockKind::HEADER,
            BlockKind::LIST
        ]
    );
}

#[test]
fn simple_post_process_converts_list_items_to_text() {
    let pre = MinerUVlmPreprocessor {
        config: MinerUVlmConfig {
            simple_post_process: true,
            ..Default::default()
        },
    };
    let mut item = block(BlockKind::LIST_ITEM);
    item.content = Some("- item".into());
    let output = pre.post_process(vec![item]).unwrap();
    assert_eq!(output[0].block_type, BlockKind::TEXT);
    assert_eq!(output[0].content.as_deref(), Some("item"));
}

#[test]
fn equation_handler_sees_container_before_full_mode_removes_it() {
    let pre = MinerUVlmPreprocessor {
        config: MinerUVlmConfig {
            handle_equation_block: true,
            ..Default::default()
        },
    };
    let mut first = block(BlockKind::EQUATION);
    first.content = Some(r"\(x\)".into());
    let mut second = block(BlockKind::EQUATION);
    second.content = Some(r"\(y\)".into());
    let output = pre
        .post_process(vec![block(BlockKind::EQUATION_BLOCK), first, second])
        .unwrap();
    assert_eq!(output.len(), 1);
    assert_eq!(output[0].block_type, BlockKind::EQUATION);
    assert_eq!(
        output[0].content.as_deref(),
        Some(r"\begin{array}{l} x \\ y \end{array}")
    );
}
