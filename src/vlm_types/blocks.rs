use crate::{NormalizedBbox, Rotation, SamplingParams};
use serde_json::{Map, Value};

use super::request::{VlmCompletion, VlmEncodedImage};

#[derive(Debug, Clone)]
pub struct VlmLayoutBlock {
    pub block_type: String,
    pub bbox: NormalizedBbox,
    pub angle: Option<Rotation>,
    pub content: Option<String>,
    pub merge_prev: Option<bool>,
    pub metadata: Map<String, Value>,
}
#[derive(Debug, Clone)]
pub struct VlmExtractResult {
    pub blocks: Vec<VlmLayoutBlock>,
    pub layout_completion: Option<VlmCompletion>,
}
#[derive(Debug, Clone)]
pub struct VlmPreparedLayout {
    pub image: VlmEncodedImage,
}
#[derive(Debug, Clone)]
pub struct VlmPreparedExtraction {
    pub images: Vec<VlmEncodedImage>,
    pub prompts: Vec<String>,
    pub sampling: Vec<Option<SamplingParams>>,
    pub block_indices: Vec<usize>,
}
