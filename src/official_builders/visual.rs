use super::*;

pub(crate) fn is_chrome(kind: &str) -> bool {
    matches!(
        kind,
        "header" | "footer" | "page_number" | "aside_text" | "page_footnote"
    )
}

pub(crate) fn is_visual_body(kind: &str) -> bool {
    matches!(
        kind,
        "image_body" | "image_block_body" | "table_body" | "chart_body" | "code_body"
    )
}

pub(crate) fn visual_kind(kind: &str) -> &'static str {
    match kind {
        "table_body" => "table",
        "chart_body" => "chart",
        "code_body" => "code",
        _ => "image",
    }
}

pub(crate) fn overlap_ratio(inner: [i32; 4], outer: [i32; 4]) -> f64 {
    let left = inner[0].max(outer[0]);
    let top = inner[1].max(outer[1]);
    let right = inner[2].min(outer[2]);
    let bottom = inner[3].min(outer[3]);
    let overlap = (right - left).max(0) as f64 * (bottom - top).max(0) as f64;
    let area = (inner[2] - inner[0]) as f64 * (inner[3] - inner[1]) as f64;
    if area == 0.0 { 0.0 } else { overlap / area }
}

pub(crate) fn overlaps(first: [i32; 4], second: [i32; 4]) -> bool {
    first[0] < second[2] && first[2] > second[0] && first[1] < second[3] && first[3] > second[1]
}

pub(crate) fn outside_visual_gap(between: [i32; 4], child: [i32; 4], parent: [i32; 4]) -> bool {
    let gap = if child[3] <= parent[1] {
        Some((child[3], parent[1]))
    } else if parent[3] <= child[1] {
        Some((parent[3], child[1]))
    } else {
        None
    };
    gap.is_some_and(|(top, bottom)| {
        !overlaps(between, child)
            && !overlaps(between, parent)
            && (between[1] >= bottom || between[3] <= top)
    })
}

pub(crate) fn visual_neighbor(child: &Block, parent: &Block, blocks: &[Block]) -> bool {
    if child.kind == "footnote" && child.index < parent.index {
        return false;
    }
    let allowed = if child.kind == "caption" {
        ["caption"].as_slice()
    } else {
        ["caption", "footnote"].as_slice()
    };
    let start = child.index.min(parent.index);
    let end = child.index.max(parent.index);
    for between in blocks
        .iter()
        .filter(|block| block.index > start && block.index < end)
    {
        if allowed.contains(&between.kind.as_str())
            || outside_visual_gap(between.bbox, child.bbox, parent.bbox)
        {
            continue;
        }
        return false;
    }
    true
}

pub(crate) fn bbox_distance(first: [i32; 4], second: [i32; 4]) -> f64 {
    let dx = if first[2] < second[0] {
        (second[0] - first[2]) as f64
    } else if second[2] < first[0] {
        (first[0] - second[2]) as f64
    } else {
        0.0
    };
    let dy = if first[3] < second[1] {
        (second[1] - first[3]) as f64
    } else if second[3] < first[1] {
        (first[1] - second[3]) as f64
    } else {
        0.0
    };
    (dx * dx + dy * dy).sqrt()
}

pub(crate) fn center_distance(first: [i32; 4], second: [i32; 4]) -> f64 {
    let x = (first[0] + first[2] - second[0] - second[2]) as f64;
    let y = (first[1] + first[3] - second[1] - second[3]) as f64;
    (x * x + y * y).sqrt()
}

pub(crate) fn effective_index_distance(child: &Block, parent: &Block, blocks: &[Block]) -> usize {
    let start = child.index.min(parent.index);
    let end = child.index.max(parent.index);
    let matching_children = blocks
        .iter()
        .filter(|block| block.index > start && block.index < end && block.kind == child.kind)
        .count();
    end - start - matching_children
}

pub(crate) fn best_visual_parent<'a>(
    child: &Block,
    parents: &'a [Block],
    blocks: &[Block],
) -> Option<&'a Block> {
    let candidates: Vec<_> = parents
        .iter()
        .filter(|parent| visual_neighbor(child, parent, blocks))
        .collect();
    let minimum = candidates
        .iter()
        .map(|parent| effective_index_distance(child, parent, blocks))
        .min()?;
    let closest: Vec<_> = candidates
        .into_iter()
        .filter(|parent| effective_index_distance(child, parent, blocks) == minimum)
        .collect();
    if closest.len() == 1 {
        return closest.into_iter().next();
    }
    let nearest = closest
        .iter()
        .map(|parent| bbox_distance(child.bbox, parent.bbox))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
            (low.min(value), high.max(value))
        });
    if nearest.1 - nearest.0 > 2.0 {
        return closest.into_iter().min_by(|left, right| {
            bbox_distance(child.bbox, left.bbox)
                .total_cmp(&bbox_distance(child.bbox, right.bbox))
                .then_with(|| left.index.cmp(&right.index))
        });
    }
    if child.kind == "caption"
        && closest
            .iter()
            .all(|parent| visual_kind(&parent.kind) == "table")
    {
        return closest.into_iter().max_by_key(|parent| parent.index);
    }
    if child.kind == "footnote" {
        return closest.into_iter().min_by_key(|parent| parent.index);
    }
    closest.into_iter().min_by(|left, right| {
        center_distance(child.bbox, left.bbox)
            .total_cmp(&center_distance(child.bbox, right.bbox))
            .then_with(|| left.index.cmp(&right.index))
    })
}
