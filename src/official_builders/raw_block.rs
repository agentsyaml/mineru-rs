use super::*;

use crate::Asset;
use crate::ModelBlock;
use crate::{AssetKind, VlmResult};
use serde_json::Value;
use std::collections::BTreeMap;

pub(crate) fn raw_block(
    page: &OfficialBuildPage,
    page_rgb_md5: Option<&md5::Digest>,
    raw: &ModelBlock,
    index: usize,
    assets: &mut BTreeMap<String, Asset>,
    max_asset_bytes: usize,
) -> VlmResult<Block> {
    let bbox = point_bbox(raw, page.page_size_points)?;
    let angle = angle(raw)?;
    let source_type = raw.block_type.as_str();
    let mut block = Block {
        kind: String::new(),
        bbox,
        angle,
        lines: Vec::new(),
        index,
        merge_prev: None,
        sub_type: None,
        guess_lang: None,
        image_path: None,
        cell_merge: None,
        cross_page: false,
        lines_deleted: false,
    };

    match source_type {
        "text" | "title" | "ref_text" | "phonetic" | "header" | "footer" | "page_number"
        | "aside_text" | "page_footnote" | "formula_number" | "index" | "list_item" => {
            block.kind = match source_type {
                "formula_number" | "index" | "list_item" => "text",
                _ => source_type,
            }
            .into();
            block.lines = vec![Line {
                bbox,
                spans: text_spans(raw.content.clone().unwrap_or_default()),
            }];
            if source_type == "title" {
                let content = block
                    .lines
                    .first_mut()
                    .and_then(|line| line.spans.first_mut());
                if let Some(Span::Text(content)) = content {
                    *content = content.split_whitespace().collect::<Vec<_>>().join(" ");
                }
            }
            if source_type == "text" {
                block.merge_prev = raw.merge_prev;
            }
        }
        "list" => {
            if raw
                .content
                .as_deref()
                .is_some_and(|content| !content.is_empty())
            {
                return err("list marker content must be null or empty");
            }
            block.kind = "list".into();
        }
        "table_caption" | "image_caption" | "chart_caption" | "code_caption" | "caption" => {
            block.kind = "caption".into();
            block.lines = vec![Line {
                bbox,
                spans: text_spans(raw.content.clone().unwrap_or_default()),
            }];
        }
        "table_footnote" | "image_footnote" | "chart_footnote" | "code_footnote" | "footnote" => {
            block.kind = "footnote".into();
            block.lines = vec![Line {
                bbox,
                spans: text_spans(raw.content.clone().unwrap_or_default()),
            }];
        }
        "table" => {
            block.kind = "table_body".into();
            let html = inline_images(
                raw.content.as_deref().unwrap_or_default(),
                assets,
                max_asset_bytes,
            )?;
            block.lines = vec![Line {
                bbox,
                spans: vec![Span::Table(html)],
            }];
            block.image_path = Some(crop(
                page,
                page_rgb_md5.expect("visual page has an RGB digest"),
                "table",
                AssetKind::Table,
                bbox,
                assets,
                max_asset_bytes,
            )?);
            block.cell_merge = raw
                .extra
                .get("cell_merge")
                .filter(|value| json_truthy(value))
                .cloned();
        }
        "image" | "image_block" => {
            block.kind = if source_type == "image" {
                "image_body"
            } else {
                "image_block_body"
            }
            .into();
            block.lines = vec![Line {
                bbox,
                spans: vec![Span::Image(raw.content.clone())],
            }];
            block.image_path = Some(crop(
                page,
                page_rgb_md5.expect("visual page has an RGB digest"),
                "image",
                AssetKind::Image,
                bbox,
                assets,
                max_asset_bytes,
            )?);
            if source_type == "image" {
                block.sub_type = raw.sub_type.clone().filter(|value| !value.is_empty());
            }
        }
        "chart" => {
            block.kind = "chart_body".into();
            block.lines = vec![Line {
                bbox,
                spans: vec![Span::Chart(raw.content.clone())],
            }];
            block.image_path = Some(crop(
                page,
                page_rgb_md5.expect("visual page has an RGB digest"),
                "chart",
                AssetKind::Chart,
                bbox,
                assets,
                max_asset_bytes,
            )?);
            block.sub_type = raw.sub_type.clone().filter(|value| !value.is_empty());
        }
        "equation" => {
            block.kind = "interline_equation".into();
            block.lines = vec![Line {
                bbox,
                spans: raw
                    .content
                    .as_deref()
                    .map(equation_content)
                    .map(Span::InterlineEquation)
                    .into_iter()
                    .collect(),
            }];
            block.image_path = Some(crop(
                page,
                page_rgb_md5.expect("visual page has an RGB digest"),
                "interline_equation",
                AssetKind::Equation,
                bbox,
                assets,
                max_asset_bytes,
            )?);
        }
        "equation_block" => {
            // Layout containers carry geometry, not recognition text.
            block.kind = "equation_block".into();
        }
        "code" | "algorithm" => {
            block.kind = "code_body".into();
            let content = code_content(raw.content.as_deref().unwrap_or_default());
            let spans = text_spans(content);
            block.sub_type = Some(
                if source_type == "code"
                    && spans
                        .iter()
                        .any(|span| matches!(span, Span::InlineEquation(_)))
                {
                    "algorithm"
                } else {
                    source_type
                }
                .into(),
            );
            block.guess_lang = raw
                .extra
                .get("guess_lang")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            block.lines = vec![Line { bbox, spans }];
        }
        _ => return err(format!("unknown raw type: {source_type}")),
    }
    Ok(block)
}
