use crate::*;
use image::RgbImage;
use serde_json::Map;

pub(super) const COVERED_IMAGE_CAPTION: &str = "_covered_image_caption";
pub(super) const POST_PROCESS_ORDER: &str = "mineru_post_process_order";

#[derive(Clone)]
pub(super) struct SemanticCandidate {
    pub(super) original_index: usize,
    pub(super) block: ContentBlock,
    pub(super) absorbed: Vec<ContentBlock>,
}

/// An encoded semantic candidate plus its table token map, as produced by the two-phase encoder.
pub(super) type EncodedCandidateWithTokens = (
    VlmEncodedImage,
    String,
    Option<SamplingParams>,
    usize,
    Map<String, serde_json::Value>,
);

pub(super) fn official_snapshot_block(
    block: VlmLayoutBlock,
) -> VlmResult<(ModelBlock, Option<String>)> {
    if block.block_type.is_empty() {
        return Err(protocol(
            "official model snapshot",
            "layout block type is required",
        ));
    }
    // A missing angle is one block's quirk, not a page-killing defect: treat it as unrotated
    // and warn. This mirrors the direct pipeline, where angle=None is a rotate no-op.
    let (angle, warning) = match block.angle {
        Some(angle) => (angle, None),
        None => (
            Rotation::Deg0,
            Some("layout block angle is missing; assuming rotation 0".into()),
        ),
    };
    let mut extra = block.metadata;
    let sub_type = extra
        .remove("sub_type")
        .and_then(|value| value.as_str().map(str::to_owned));
    for key in [
        "type",
        "bbox",
        "angle",
        "content",
        "merge_prev",
        COVERED_IMAGE_CAPTION,
        "_table_image_token_map",
        "_absorbed_by_table",
        "_skip_asset",
    ] {
        extra.remove(key);
    }
    Ok((
        ModelBlock {
            block_type: block.block_type.clone(),
            bbox: Some(block.bbox),
            angle: Some(angle),
            content: block.content,
            merge_prev: (block.block_type == BlockKind::TEXT)
                .then_some(block.merge_prev.unwrap_or(false)),
            sub_type,
            extra,
        },
        warning,
    ))
}

pub(super) fn protocol(operation: &'static str, message: impl Into<String>) -> VlmError {
    VlmError::Protocol {
        operation,
        message: message.into(),
    }
}
pub(super) fn check_lengths(
    images: usize,
    others: usize,
    operation: &'static str,
    message: &str,
) -> Result<(), VlmError> {
    if images != others {
        return Err(protocol(operation, message));
    }
    Ok(())
}
pub(super) fn cap_warning(
    resource: &str,
    bytes: usize,
    cap: usize,
    cap_kind: &str,
    continuation: &str,
) -> String {
    format!(
        "encoded {resource} request bytes ({bytes}) exceed the {cap_kind} cap {cap}; continuing with {continuation}"
    )
}
pub(super) fn to_vlm(block: ContentBlock) -> VlmLayoutBlock {
    VlmLayoutBlock {
        block_type: block.kind.as_str().into(),
        bbox: block.bbox,
        angle: block.angle,
        content: block.content,
        merge_prev: Some(block.merge_previous),
        metadata: block.metadata,
    }
}
pub(super) fn from_vlm(block: VlmLayoutBlock) -> ContentBlock {
    ContentBlock {
        kind: BlockKind::new(block.block_type),
        bbox: block.bbox,
        angle: block.angle,
        content: block.content,
        merge_previous: block.merge_prev.unwrap_or(false),
        metadata: block.metadata,
    }
}
pub(super) fn area(b: NormalizedBbox) -> f32 {
    (b.right - b.left) * (b.bottom - b.top)
}
pub(super) fn covered_by(inner: NormalizedBbox, outer: NormalizedBbox) -> bool {
    area(inner) > 0.0
        && (inner.right.min(outer.right) - inner.left.max(outer.left)).max(0.0)
            * (inner.bottom.min(outer.bottom) - inner.top.max(outer.top)).max(0.0)
            / area(inner)
            >= 0.9
}
pub(super) fn is_known_kind(kind: &str) -> bool {
    matches!(
        kind,
        BlockKind::TEXT
            | BlockKind::TITLE
            | BlockKind::TABLE
            | BlockKind::EQUATION
            | BlockKind::FORMULA_NUMBER
            | BlockKind::CODE
            | BlockKind::ALGORITHM
            | BlockKind::ASIDE_TEXT
            | BlockKind::REF_TEXT
            | BlockKind::INDEX
            | BlockKind::PHONETIC
            | BlockKind::LIST_ITEM
            | BlockKind::TABLE_CAPTION
            | BlockKind::IMAGE_CAPTION
            | BlockKind::CODE_CAPTION
            | BlockKind::TABLE_FOOTNOTE
            | BlockKind::IMAGE_FOOTNOTE
            | BlockKind::HEADER
            | BlockKind::FOOTER
            | BlockKind::PAGE_NUMBER
            | BlockKind::PAGE_FOOTNOTE
            | BlockKind::IMAGE
            | BlockKind::CHART
            | BlockKind::LIST
            | BlockKind::IMAGE_BLOCK
            | BlockKind::EQUATION_BLOCK
            | BlockKind::UNKNOWN
    )
}
pub(super) fn is_paratext(kind: &str) -> bool {
    matches!(
        kind,
        BlockKind::HEADER
            | BlockKind::FOOTER
            | BlockKind::PAGE_NUMBER
            | BlockKind::ASIDE_TEXT
            | BlockKind::PAGE_FOOTNOTE
            | BlockKind::UNKNOWN
    )
}
pub(super) fn image_pixel_limit(width: u32, height: u32, limit: u64) -> VlmResult<()> {
    let actual = u64::from(width)
        .checked_mul(u64::from(height))
        .unwrap_or(u64::MAX);
    if actual > limit {
        return Err(VlmError::LimitExceeded {
            resource: "image pixels",
            limit,
            actual,
        });
    }
    Ok(())
}

pub(super) fn crop_rect(image: &RgbImage, bbox: NormalizedBbox) -> (u32, u32, u32, u32) {
    let x = (bbox.left * image.width() as f32)
        .floor()
        .clamp(0., image.width().saturating_sub(1) as f32) as u32;
    let y = (bbox.top * image.height() as f32)
        .floor()
        .clamp(0., image.height().saturating_sub(1) as f32) as u32;
    let right = (bbox.right * image.width() as f32)
        .ceil()
        .clamp((x + 1) as f32, image.width() as f32) as u32;
    let bottom = (bbox.bottom * image.height() as f32)
        .ceil()
        .clamp((y + 1) as f32, image.height() as f32) as u32;
    (x, y, right - x, bottom - y)
}

pub(super) fn semantic_crop(
    image: &RgbImage,
    bbox: NormalizedBbox,
    angle: Option<Rotation>,
    max_pixels: u64,
) -> VlmResult<RgbImage> {
    let (x, y, width, height) = crop_rect(image, bbox);
    image_pixel_limit(width, height, max_pixels)?;
    let out = image::imageops::crop_imm(image, x, y, width, height).to_image();
    Ok(match angle {
        Some(Rotation::Deg90) => image::imageops::rotate270(&out),
        Some(Rotation::Deg180) => image::imageops::rotate180(&out),
        Some(Rotation::Deg270) => image::imageops::rotate90(&out),
        _ => out,
    })
}
pub(super) fn priority_for(
    n: usize,
    priority: VlmBatchPriority,
    incremental: bool,
) -> VlmResult<Vec<VlmPriority>> {
    match priority {
        VlmBatchPriority::All(None) if incremental => Ok((0..n).map(|i| Some(i as i32)).collect()),
        VlmBatchPriority::All(p) => Ok(vec![p; n]),
    }
}
