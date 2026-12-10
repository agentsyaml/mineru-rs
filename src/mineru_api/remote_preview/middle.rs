use crate::{BlockKind, ContentBlock, NormalizedBbox, OfficialPdfOptions, PageResult};
use serde_json::Value;

pub(super) fn parse_middle(
    bytes: &[u8],
    route: &OfficialPdfOptions,
) -> Result<Vec<PageResult>, String> {
    let pages = serde_json::from_slice::<Value>(bytes)
        .ok()
        .and_then(|v| v.get("pdf_info").and_then(Value::as_array).cloned())
        .filter(|v| !v.is_empty() && v.len() <= route.max_pages)
        .ok_or("invalid preview middle JSON")?;
    let mut out = Vec::new();
    let mut previous = None;
    let mut total_blocks = 0usize;
    let max_total = route
        .max_pages
        .checked_mul(route.max_layout_blocks_per_page)
        .ok_or("invalid preview limits")?;
    for page in pages {
        let object = page.as_object().ok_or("invalid preview middle JSON")?;
        let index = object
            .get("page_idx")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .ok_or("invalid preview middle JSON")?;
        if previous.is_some_and(|last| index <= last) {
            return Err("invalid preview middle JSON".into());
        }
        previous = Some(index);
        let size = object
            .get("page_size")
            .and_then(Value::as_array)
            .filter(|v| v.len() == 2)
            .ok_or("invalid preview middle JSON")?;
        let number = |v: &Value| {
            v.as_f64()
                .filter(|v| v.is_finite() && *v > 0. && *v <= f32::MAX as f64)
                .map(|v| v as f32)
                .filter(|v| v.is_finite() && *v > 0.)
                .ok_or("invalid preview middle JSON")
        };
        let page_size = [number(&size[0])?, number(&size[1])?];
        let preproc = object
            .get("preproc_blocks")
            .and_then(Value::as_array)
            .ok_or("invalid preview middle JSON")?;
        let discarded = object
            .get("discarded_blocks")
            .and_then(Value::as_array)
            .ok_or("invalid preview middle JSON")?;
        let count = preproc
            .len()
            .checked_add(discarded.len())
            .ok_or("invalid preview middle JSON")?;
        if count > route.max_layout_blocks_per_page {
            return Err("invalid preview middle JSON".into());
        }
        total_blocks = total_blocks
            .checked_add(count)
            .filter(|n| *n <= max_total)
            .ok_or("invalid preview middle JSON")?;
        let mut blocks = Vec::with_capacity(count);
        for block in preproc.iter().chain(discarded) {
            blocks.push(parse_block(block, page_size)?);
        }
        out.push(PageResult {
            page_index: index,
            page_size,
            blocks,
        });
    }
    Ok(out)
}
fn parse_block(value: &Value, page_size: [f32; 2]) -> Result<ContentBlock, String> {
    let object = value.as_object().ok_or("invalid preview middle JSON")?;
    let kind = object
        .get("type")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty() && v.len() <= 128)
        .ok_or("invalid preview middle JSON")?;
    let bbox = object
        .get("bbox")
        .and_then(Value::as_array)
        .filter(|v| v.len() == 4)
        .ok_or("invalid preview middle JSON")?;
    let n = |v: &Value| {
        v.as_f64()
            .filter(|v| v.is_finite())
            .ok_or("invalid preview middle JSON")
    };
    let [x0, y0, x1, y1] = [n(&bbox[0])?, n(&bbox[1])?, n(&bbox[2])?, n(&bbox[3])?];
    if !(0. <= x0
        && x0 <= x1
        && x1 <= page_size[0] as f64
        && 0. <= y0
        && y0 <= y1
        && y1 <= page_size[1] as f64)
    {
        return Err("invalid preview middle JSON".into());
    }
    let normalized = [
        (x0 / page_size[0] as f64) as f32,
        (y0 / page_size[1] as f64) as f32,
        (x1 / page_size[0] as f64) as f32,
        (y1 / page_size[1] as f64) as f32,
    ];
    if normalized.iter().any(|v| !v.is_finite()) {
        return Err("invalid preview middle JSON".into());
    }
    Ok(ContentBlock {
        kind: BlockKind::new(kind),
        bbox: NormalizedBbox::new(normalized[0], normalized[1], normalized[2], normalized[3])
            .map_err(|_| "invalid preview middle JSON")?,
        angle: None,
        content: None,
        merge_previous: false,
        metadata: Default::default(),
    })
}
