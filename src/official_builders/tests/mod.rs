use super::*;
use crate::Asset;
use crate::ModelBlock;
use crate::NormalizedBbox;
use crate::Rotation;
use crate::VlmResult;
use image::RgbImage;
use serde_json::{Value, json};
use std::collections::BTreeMap;

mod document;
mod fixtures;
mod media;
mod rendering;
mod tables;

pub(crate) fn block(kind: &str, bbox: [f32; 4], content: Option<&str>) -> ModelBlock {
    ModelBlock {
        block_type: kind.into(),
        bbox: Some(NormalizedBbox {
            left: bbox[0],
            top: bbox[1],
            right: bbox[2],
            bottom: bbox[3],
        }),
        angle: Some(Rotation::Deg0),
        content: content.map(str::to_owned),
        ..Default::default()
    }
}

/// Assembles official artifacts through the deadline-aware production builders (no deadline),
/// the same pipeline `build_official_artifacts` used before it was removed as test-only.
pub(crate) fn build_all(
    pages: Vec<OfficialBuildPage>,
    formula_enable: bool,
    table_enable: bool,
) -> VlmResult<OfficialBuildArtifacts> {
    let mut assets: BTreeMap<String, Asset> = BTreeMap::new();
    let mut prepared = Vec::new();
    for page in pages {
        let built = prepare_official_page_until(page, usize::MAX, usize::MAX, None)?;
        for asset in built.assets {
            let path = asset.relative_path.to_string_lossy().into_owned();
            if let Some(existing) = assets.get(&path) {
                if existing.data != asset.data {
                    return err("asset path collision");
                }
            } else {
                assets.insert(path, asset);
            }
        }
        prepared.push(built.page);
    }
    let built = finalize_official_document_until(prepared, formula_enable, table_enable, None)?;
    let model_output = built
        .iter()
        .flat_map(|page| page.model_output.clone())
        .collect();
    let infos: Vec<Value> = built
        .iter()
        .flat_map(|page| {
            page.middle_json["pdf_info"]
                .as_array()
                .expect("builder created pdf_info")
                .clone()
        })
        .collect();
    let flat: Vec<Value> = built
        .iter()
        .flat_map(|page| {
            page.content_list
                .as_array()
                .expect("builder created array")
                .clone()
        })
        .collect();
    let v2: Vec<Value> = built
        .iter()
        .flat_map(|page| {
            page.content_list_v2
                .as_array()
                .expect("builder created array")
                .clone()
        })
        .collect();
    let markdown = built
        .iter()
        .map(|page| page.markdown.as_str())
        .filter(|markdown| !markdown.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    Ok(OfficialBuildArtifacts {
        model_output,
        middle_json: json!({"pdf_info":infos,"_backend":"vlm","_version_name":"3.4.5"}),
        content_list: Value::Array(flat),
        content_list_v2: Value::Array(v2),
        markdown,
        assets: assets.into_values().collect(),
    })
}

pub(crate) fn page(blocks: Vec<ModelBlock>) -> OfficialBuildPage {
    OfficialBuildPage {
        slice_page_idx: 0,
        page_size_points: [100.0, 100.0],
        render_scale: 1.0,
        rgb: RgbImage::from_pixel(100, 100, image::Rgb([3, 4, 5])),
        snapshot: blocks,
    }
}

pub(crate) fn page_at(index: usize, blocks: Vec<ModelBlock>) -> OfficialBuildPage {
    OfficialBuildPage {
        slice_page_idx: index,
        ..page(blocks)
    }
}

pub(crate) fn table_node(html: &str, width: i32, flags: Option<Value>) -> Node {
    Node::Visual {
        kind: "table".into(),
        body: Block {
            kind: "table_body".into(),
            bbox: [0, 0, width, 10],
            angle: 0,
            lines: vec![Line {
                bbox: [0; 4],
                spans: vec![Span::Table(html.into())],
            }],
            index: 0,
            merge_prev: None,
            sub_type: None,
            guess_lang: None,
            image_path: None,
            cell_merge: None,
            cross_page: false,
            lines_deleted: false,
        },
        captions: vec![],
        footnotes: vec![],
        sub_type: None,
        cell_merge: flags,
        sub_images: vec![],
    }
}
