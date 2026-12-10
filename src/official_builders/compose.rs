use super::*;

use crate::Asset;
use crate::{VlmError, VlmResult};
use image::RgbImage;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

pub(crate) fn check_builder_deadline(deadline: Option<std::time::Instant>) -> VlmResult<()> {
    if deadline.is_some_and(|deadline| std::time::Instant::now() >= deadline) {
        Err(VlmError::Timeout {
            operation: "official PDF",
        })
    } else {
        Ok(())
    }
}

pub(crate) fn compose_page(
    page: &OfficialBuildPage,
    assets: &mut BTreeMap<String, Asset>,
    max_asset_bytes: usize,
) -> VlmResult<(Vec<Node>, Vec<Block>)> {
    let page_rgb_md5 = page
        .snapshot
        .iter()
        .any(|raw| {
            matches!(
                raw.block_type.as_str(),
                "table" | "image" | "image_block" | "chart" | "equation"
            )
        })
        .then(|| md5::compute(page.rgb.as_raw()));
    let mut blocks: Vec<Block> = page
        .snapshot
        .iter()
        .enumerate()
        .map(|(index, raw)| {
            raw_block(
                page,
                page_rgb_md5.as_ref(),
                raw,
                index,
                assets,
                max_asset_bytes,
            )
        })
        .collect::<VlmResult<_>>()?;
    caption_fallbacks(&mut blocks);
    let discarded = blocks
        .iter()
        .filter(|block| is_chrome(&block.kind))
        .cloned()
        .collect::<Vec<_>>();

    let mut consumed = HashSet::new();
    let mut nodes = Vec::new();
    let mut list_markers: Vec<_> = blocks
        .iter()
        .filter(|block| block.kind == "list")
        .cloned()
        .collect();
    let candidates: Vec<_> = blocks
        .iter()
        .filter(|block| matches!(block.kind.as_str(), "text" | "ref_text"))
        .cloned()
        .collect();
    for marker in &mut list_markers {
        let mut items = Vec::new();
        for candidate in &candidates {
            if consumed.contains(&candidate.index)
                || overlap_ratio(candidate.bbox, marker.bbox) < 0.8
            {
                continue;
            }
            consumed.insert(candidate.index);
            items.push(candidate.clone());
        }
        if !items.is_empty() {
            consumed.insert(marker.index); // A nonempty marker becomes the list root.
            let mut counts = BTreeMap::new();
            for item in &items {
                *counts.entry(item.kind.clone()).or_insert(0usize) += 1;
            }
            marker.sub_type = counts
                .into_iter()
                .max_by_key(|(_, count)| *count)
                .map(|(kind, _)| kind);
            nodes.push(Node::List {
                marker: marker.clone(),
                items,
            });
        } else {
            // Pinned `fix_list_blocks` drops only the structural null marker.
            consumed.insert(marker.index);
        }
    }

    let mut parents: Vec<_> = blocks
        .iter()
        .filter(|block| is_visual_body(&block.kind))
        .cloned()
        .collect();
    let mut sub_images: BTreeMap<usize, Vec<Value>> = BTreeMap::new();
    let containers: Vec<_> = parents
        .iter()
        .filter(|block| block.kind == "image_block_body")
        .collect();
    let mut absorbed_members = HashSet::new();
    for member in parents
        .iter()
        .filter(|member| matches!(member.kind.as_str(), "image_body" | "chart_body"))
    {
        let Some(container) = containers
            .iter()
            .filter(|container| overlap_ratio(member.bbox, container.bbox) >= 0.9)
            .min_by(|left, right| {
                let left_area = (left.bbox[2] - left.bbox[0]) * (left.bbox[3] - left.bbox[1]);
                let right_area = (right.bbox[2] - right.bbox[0]) * (right.bbox[3] - right.bbox[1]);
                (-overlap_ratio(member.bbox, left.bbox))
                    .total_cmp(&-overlap_ratio(member.bbox, right.bbox))
                    .then_with(|| left_area.cmp(&right_area))
                    .then_with(|| left.index.cmp(&right.index))
            })
        else {
            continue;
        };
        absorbed_members.insert(member.index);
        consumed.insert(member.index);
        let width = (container.bbox[2] - container.bbox[0]) as f64;
        let height = (container.bbox[3] - container.bbox[1]) as f64;
        sub_images.entry(container.index).or_default().push(json!({
            "type":if member.kind == "chart_body" { "chart" } else { "image" },
            "bbox":[
                (((member.bbox[0] - container.bbox[0]) as f64 / width).clamp(0.0, 1.0) * 1000.0).round() as i32 as f64 / 1000.0,
                (((member.bbox[1] - container.bbox[1]) as f64 / height).clamp(0.0, 1.0) * 1000.0).round() as i32 as f64 / 1000.0,
                (((member.bbox[2] - container.bbox[0]) as f64 / width).clamp(0.0, 1.0) * 1000.0).round() as i32 as f64 / 1000.0,
                (((member.bbox[3] - container.bbox[1]) as f64 / height).clamp(0.0, 1.0) * 1000.0).round() as i32 as f64 / 1000.0,
            ],
        }));
    }
    parents.retain(|parent| !consumed.contains(&parent.index));
    let relation_blocks: Vec<_> = blocks
        .iter()
        .filter(|block| {
            !absorbed_members.contains(&block.index) && !consumed.contains(&block.index)
        })
        .cloned()
        .collect();
    let children: Vec<_> = blocks
        .iter()
        .filter(|block| matches!(block.kind.as_str(), "caption" | "footnote"))
        .cloned()
        .collect();
    let mut grouped: BTreeMap<usize, (Vec<Block>, Vec<Block>)> = BTreeMap::new();
    for child in &children {
        let Some(parent) = best_visual_parent(child, &parents, &relation_blocks) else {
            continue;
        };
        let entry = grouped.entry(parent.index).or_default();
        if child.kind == "caption" {
            entry.0.push(child.clone());
        } else {
            entry.1.push(child.clone());
        }
        consumed.insert(child.index);
    }
    for parent in &parents {
        consumed.insert(parent.index);
        let (mut captions, mut footnotes) = grouped.remove(&parent.index).unwrap_or_default();
        captions.sort_by_key(|caption| caption.index);
        footnotes.sort_by_key(|footnote| footnote.index);
        nodes.push(Node::Visual {
            kind: visual_kind(&parent.kind).into(),
            body: parent.clone(),
            captions,
            footnotes,
            sub_type: parent.sub_type.clone(),
            cell_merge: parent.cell_merge.clone(),
            sub_images: sub_images.remove(&parent.index).unwrap_or_default(),
        });
    }

    for block in &blocks {
        if consumed.contains(&block.index) || is_chrome(&block.kind) {
            continue;
        }
        let mut leaf = block.clone();
        if matches!(leaf.kind.as_str(), "caption" | "footnote") {
            leaf.kind = "text".into();
            leaf.merge_prev = None;
        }
        nodes.push(Node::Leaf(leaf));
    }
    nodes.sort_by_key(node_index);
    Ok((nodes, discarded))
}

pub(crate) fn prepare_official_page_until(
    page: OfficialBuildPage,
    max_asset_bytes: usize,
    max_text_bytes: usize,
    deadline: Option<std::time::Instant>,
) -> VlmResult<OfficialPreparedArtifacts> {
    check_builder_deadline(deadline)?;
    validate_page(&page, None)?;
    let text_bytes = page.snapshot.iter().try_fold(0usize, |total, block| {
        total
            .checked_add(block.block_type.len())
            .and_then(|total| total.checked_add(block.content.as_deref().map_or(0, str::len)))
            .and_then(|total| total.checked_add(block.sub_type.as_deref().map_or(0, str::len)))
            .and_then(|total| total.checked_add(map_text_bytes(&block.extra)?))
            .ok_or_else(|| VlmError::LimitExceeded {
                resource: "staged text/JSON bytes",
                limit: max_text_bytes as u64,
                actual: u64::MAX,
            })
    })?;
    if text_bytes > max_text_bytes {
        return Err(VlmError::LimitExceeded {
            resource: "staged text/JSON bytes",
            limit: max_text_bytes as u64,
            actual: text_bytes as u64,
        });
    }
    let mut assets = BTreeMap::new();
    let (preproc, discarded) = compose_page(&page, &mut assets, max_asset_bytes)?;
    check_builder_deadline(deadline)?;
    Ok(OfficialPreparedArtifacts {
        page: OfficialPreparedPage {
            slice_page_idx: page.slice_page_idx,
            page_size_points: page.page_size_points,
            snapshot: page.snapshot,
            preproc,
            discarded,
        },
        assets: assets.into_values().collect(),
    })
}

pub(crate) fn value_text_bytes(value: &Value) -> Option<usize> {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => Some(0),
        Value::String(value) => Some(value.len()),
        Value::Array(values) => values.iter().try_fold(0usize, |total, value| {
            total.checked_add(value_text_bytes(value)?)
        }),
        Value::Object(values) => map_text_bytes(values),
    }
}

pub(crate) fn map_text_bytes(values: &serde_json::Map<String, Value>) -> Option<usize> {
    values.iter().try_fold(0usize, |total, (key, value)| {
        total
            .checked_add(key.len())?
            .checked_add(value_text_bytes(value)?)
    })
}

pub(crate) fn finalize_official_document_until(
    mut pages: Vec<OfficialPreparedPage>,
    formula_enable: bool,
    table_enable: bool,
    deadline: Option<std::time::Instant>,
) -> VlmResult<Vec<OfficialBuildArtifacts>> {
    let mut previous = None;
    for page in &pages {
        check_builder_deadline(deadline)?;
        if previous.is_some_and(|index| page.slice_page_idx <= index) {
            return err("official pages must have increasing source indexes");
        }
        previous = Some(page.slice_page_idx);
    }
    let mut paras: Vec<Vec<Node>> = pages.iter().map(|page| page.preproc.clone()).collect();
    merge_document_paras(&mut paras, table_enable, deadline)?;
    pages
        .iter_mut()
        .zip(paras)
        .map(|(page, para)| {
            check_builder_deadline(deadline)?;
            let page_info = OfficialBuildPage {
                slice_page_idx: page.slice_page_idx,
                page_size_points: page.page_size_points,
                // Serialization only needs coordinate scaling; RGB is never revisited here.
                render_scale: 1.0,
                rgb: RgbImage::new(1, 1),
                snapshot: Vec::new(),
            };
            let middle = json!({
                "preproc_blocks": page.preproc.iter().map(node_value).collect::<Vec<_>>(),
                "discarded_blocks": page.discarded.iter().map(|block| block_value(block, None)).collect::<Vec<_>>(),
                "page_size": page.page_size_points,
                "page_idx": page.slice_page_idx,
                "para_blocks": para.iter().map(node_value).collect::<Vec<_>>(),
            });
            let mut page_v2: Vec<_> = para.iter().map(|node| v2_node(node, &page_info)).collect();
            page_v2.extend(
                page.discarded
                    .iter()
                    .map(|block| v2_node(&Node::Leaf(block.clone()), &page_info)),
            );
            let mut flat: Vec<_> = para.iter().map(|node| flat_node(node, &page_info)).collect();
            flat.extend(
                page.discarded
                    .iter()
                    .map(|block| flat_node(&Node::Leaf(block.clone()), &page_info)),
            );
            let markdown = para
                .iter()
                .map(|node| markdown_node(node, formula_enable, table_enable))
                .filter(|content| !content.trim().is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
            Ok(OfficialBuildArtifacts {
                model_output: vec![page.snapshot.clone()],
                middle_json: json!({"pdf_info":[middle],"_backend":"vlm","_version_name":"3.4.5"}),
                content_list: Value::Array(flat),
                content_list_v2: Value::Array(vec![Value::Array(page_v2)]),
                markdown,
                assets: Vec::new(),
            })
        })
        .collect()
}
