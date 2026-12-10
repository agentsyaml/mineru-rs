//! Private, fixture-shaped official VLM artifact construction.

use crate::{Asset, ModelBlock, ModelOutput};
use image::RgbImage;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) struct OfficialBuildPage {
    pub slice_page_idx: usize,
    pub page_size_points: [f32; 2],
    pub render_scale: f32,
    pub rgb: RgbImage,
    pub snapshot: Vec<ModelBlock>,
}

pub(crate) struct OfficialBuildArtifacts {
    pub model_output: ModelOutput,
    pub middle_json: Value,
    pub content_list: Value,
    pub content_list_v2: Value,
    pub markdown: String,
    #[cfg_attr(not(test), allow(dead_code))]
    // aggregated by the test builder; route assets come from prepared pages
    pub assets: Vec<Asset>,
}

/// A page after its pixel-backed assets have been extracted.  These records are
/// serialized by the route, so document canonicalization need not retain RGB pages.
#[derive(Serialize, Deserialize)]
pub(crate) struct OfficialPreparedPage {
    slice_page_idx: usize,
    page_size_points: [f32; 2],
    snapshot: Vec<ModelBlock>,
    preproc: Vec<Node>,
    discarded: Vec<Block>,
}

pub(crate) struct OfficialPreparedArtifacts {
    pub page: OfficialPreparedPage,
    pub assets: Vec<Asset>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) enum Span {
    Text(String),
    InlineEquation(String),
    InterlineEquation(String),
    Table(String),
    Image(Option<String>),
    Chart(Option<String>),
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Line {
    bbox: [i32; 4],
    spans: Vec<Span>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Block {
    kind: String,
    bbox: [i32; 4],
    angle: i32,
    lines: Vec<Line>,
    index: usize,
    merge_prev: Option<bool>,
    sub_type: Option<String>,
    guess_lang: Option<String>,
    image_path: Option<String>,
    cell_merge: Option<Value>,
    cross_page: bool,
    lines_deleted: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) enum Node {
    Leaf(Block),
    List {
        marker: Block,
        items: Vec<Block>,
    },
    Visual {
        kind: String,
        body: Block,
        captions: Vec<Block>,
        footnotes: Vec<Block>,
        sub_type: Option<String>,
        cell_merge: Option<Value>,
        sub_images: Vec<Value>,
    },
    Tombstone {
        kind: String,
        bbox: [i32; 4],
        angle: i32,
        index: usize,
        sub_type: Option<String>,
    },
}

mod common;
mod compose;
mod document;
mod html_entities;
mod markdown;
mod markdown_node;
mod media;
mod raw_block;
mod table_cells;
mod table_html;
mod table_merge;
mod table_state;
mod v2;
mod values;
mod visual;

#[cfg(test)]
mod tests;

pub(crate) use common::*;
pub(crate) use compose::*;
pub(crate) use document::*;
pub(crate) use html_entities::*;
pub(crate) use markdown::*;
pub(crate) use markdown_node::*;
pub(crate) use media::*;
pub(crate) use raw_block::*;
pub(crate) use table_cells::*;
pub(crate) use table_html::*;
pub(crate) use table_merge::*;
pub(crate) use table_state::*;
pub(crate) use v2::*;
pub(crate) use values::*;
pub(crate) use visual::*;
