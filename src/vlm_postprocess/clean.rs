use crate::{BlockKind, ContentBlock};

use super::classify::{
    apply_vlm_class_output, is_pure_formula, is_pure_table, parse_vlm_class_output,
};
use super::equations::{clean_text, formulas, normalize_equation};
use super::tables::{otsl_html, replace_table_images};

pub(crate) fn clean_block(block: &mut ContentBlock, response: String) {
    let mut text = response.replace("<|im_end|>", "");
    if matches!(
        block.kind.as_str(),
        BlockKind::IMAGE | BlockKind::CHART | BlockKind::IMAGE_BLOCK
    ) && let Some(output) = parse_vlm_class_output(&text)
    {
        text = apply_vlm_class_output(block, output);
    }

    let marker = text.trim();
    if matches!(
        block.kind.as_str(),
        BlockKind::IMAGE | BlockKind::CHART | BlockKind::IMAGE_BLOCK
    ) {
        if is_pure_table(marker) {
            block.kind = BlockKind::new(BlockKind::TABLE);
        } else if is_pure_formula(marker) {
            block.kind = BlockKind::new(BlockKind::EQUATION);
        } else if block.kind.as_str() == BlockKind::IMAGE_BLOCK && !marker.is_empty() {
            block.kind = BlockKind::new(BlockKind::IMAGE);
        }
    }
    if block.kind.as_str() == BlockKind::EQUATION_BLOCK && is_pure_formula(marker) {
        block.kind = BlockKind::new(BlockKind::EQUATION);
    }

    // Tokens are data, not display text: resolve them before table escaping and OTSL conversion.
    if block.kind.as_str() == BlockKind::TABLE {
        text = replace_table_images(block, text);
        text = otsl_html(&text);
        text = formulas(&text);
    } else if block.kind.as_str() == BlockKind::EQUATION {
        text = normalize_equation(&text);
    }

    text = text.trim().to_owned();
    if block.kind.as_str() == BlockKind::LIST_ITEM {
        block.kind = BlockKind::new(BlockKind::TEXT);
        text = text.trim_start_matches(['-', '*', '•', ' ']).to_owned();
    }
    if block.kind.as_str() == BlockKind::TEXT {
        text = clean_text(&text);
    }
    if text == "[Non-Text]" {
        text.clear();
    }
    block.content = (!text.is_empty()).then_some(text);
}
