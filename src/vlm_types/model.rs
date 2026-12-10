use crate::{NormalizedBbox, Rotation, VlmError, VlmResult};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::PathBuf;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModelBlock {
    pub block_type: String,
    pub bbox: Option<NormalizedBbox>,
    pub angle: Option<Rotation>,
    pub content: Option<String>,
    pub merge_prev: Option<bool>,
    pub sub_type: Option<String>,
    pub extra: Map<String, Value>,
}
pub type ModelOutput = Vec<Vec<ModelBlock>>;

pub(crate) fn model_output_wire(output: &ModelOutput) -> VlmResult<Value> {
    let mut pages = Vec::with_capacity(output.len());
    for page in output {
        let mut blocks = Vec::with_capacity(page.len());
        for block in page {
            if block.block_type.is_empty() {
                return model_error("model block type is required");
            }
            let bbox = block
                .bbox
                .ok_or_else(|| model_protocol("model block bbox is required"))?;
            let angle = block
                .angle
                .ok_or_else(|| model_protocol("model block angle is required"))?;
            if block.extra.keys().any(|key| {
                matches!(
                    key.as_str(),
                    "type" | "bbox" | "angle" | "content" | "merge_prev" | "sub_type"
                )
            }) {
                return model_error("model block extra collides with reserved key");
            }
            let mut value = block.extra.clone();
            value.insert("type".into(), Value::String(block.block_type.clone()));
            value.insert(
                "bbox".into(),
                serde_json::json!([bbox.left, bbox.top, bbox.right, bbox.bottom]),
            );
            value.insert(
                "angle".into(),
                Value::from(match angle {
                    Rotation::Deg0 => 0,
                    Rotation::Deg90 => 90,
                    Rotation::Deg180 => 180,
                    Rotation::Deg270 => 270,
                }),
            );
            value.insert(
                "content".into(),
                block
                    .content
                    .clone()
                    .map(Value::String)
                    .unwrap_or(Value::Null),
            );
            if let Some(merge_prev) = block.merge_prev {
                value.insert("merge_prev".into(), Value::Bool(merge_prev));
            }
            if let Some(sub_type) = &block.sub_type {
                value.insert("sub_type".into(), Value::String(sub_type.clone()));
            }
            blocks.push(Value::Object(value));
        }
        pages.push(Value::Array(blocks));
    }
    Ok(Value::Array(pages))
}
fn model_error<T>(message: &str) -> VlmResult<T> {
    Err(model_protocol(message))
}
fn model_protocol(message: &str) -> VlmError {
    VlmError::Protocol {
        operation: "official model serialization",
        message: message.into(),
    }
}
#[derive(Debug, Clone)]
pub struct OfficialOutputManifest {
    pub root: PathBuf,
    pub stem: String,
    pub vlm_dir: PathBuf,
}
pub fn sanitize_stem(value: &str) -> String {
    value
        .chars()
        .map(|c| if is_safe_stem_char(c) { c } else { '_' })
        .collect()
}
/// Characters that stay in official output stems because they are valid in
/// filenames on every supported platform, including CJK and Unicode
/// punctuation. Only NUL/control characters, path separators, and the
/// Windows-reserved set `<>:"|?*` are replaced.
pub(crate) fn is_safe_stem_char(c: char) -> bool {
    !(c.is_control() || matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*'))
}
