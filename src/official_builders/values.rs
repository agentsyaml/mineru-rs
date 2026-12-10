use super::*;

use serde_json::{Value, json};

pub(crate) fn node_index(node: &Node) -> usize {
    match node {
        Node::Leaf(block) => block.index,
        Node::List { marker, .. } => marker.index,
        Node::Visual { body, .. } => body.index,
        Node::Tombstone { index, .. } => *index,
    }
}

pub(crate) fn span_value(span: &Span, bbox: [i32; 4], image_path: Option<&str>) -> Value {
    let mut value = json!({"bbox":bbox});
    match span {
        Span::Text(content) => {
            value["type"] = json!("text");
            value["content"] = json!(content);
        }
        Span::InlineEquation(content) => {
            value["type"] = json!("inline_equation");
            value["content"] = json!(content);
        }
        Span::InterlineEquation(content) => {
            value["type"] = json!("interline_equation");
            value["content"] = json!(content);
        }
        Span::Table(html) => {
            value["type"] = json!("table");
            value["html"] = json!(html);
        }
        Span::Image(content) => {
            value["type"] = json!("image");
            if let Some(content) = content {
                value["content"] = json!(content);
            }
        }
        Span::Chart(content) => {
            value["type"] = json!("chart");
            if let Some(content) = content {
                value["content"] = json!(content);
            }
        }
    }
    if matches!(
        span,
        Span::InterlineEquation(_) | Span::Table(_) | Span::Image(_) | Span::Chart(_)
    ) && let Some(image_path) = image_path
    {
        value["image_path"] = json!(image_path);
    }
    value
}

pub(crate) fn block_value(block: &Block, kind: Option<&str>) -> Value {
    let lines: Vec<_> = block
        .lines
        .iter()
        .map(|line| {
            json!({
                "bbox":line.bbox,
                "spans":line.spans.iter().map(|span| { let mut value = span_value(span, line.bbox, block.image_path.as_deref()); if block.cross_page { value["cross_page"] = json!(true); } value }).collect::<Vec<_>>(),
            })
        })
        .collect();
    let mut value = json!({
        "bbox":block.bbox,
        "type":kind.unwrap_or(&block.kind),
        "angle":block.angle,
        "lines":lines,
        "index":block.index,
    });
    if block.kind == "text"
        && let Some(merge_prev) = block.merge_prev
    {
        value["merge_prev"] = json!(merge_prev);
    }
    if block.lines_deleted {
        value["lines_deleted"] = json!(true);
    }
    if block.kind == "table_body" && block.cell_merge.as_ref().is_some_and(json_truthy) {
        value["cell_merge"] = block.cell_merge.clone().expect("checked truthy cell merge");
    }
    value
}

pub(crate) fn node_value(node: &Node) -> Value {
    match node {
        Node::Leaf(block) => block_value(block, None),
        Node::List { marker, items } => json!({
            "bbox":marker.bbox,
            "type":"list",
            "angle":marker.angle,
            "index":marker.index,
            "blocks":items.iter().map(|item| block_value(item, None)).collect::<Vec<_>>(),
            "sub_type":marker.sub_type,
        }),
        Node::Visual {
            kind,
            body,
            captions,
            footnotes,
            sub_type,
            cell_merge,
            sub_images,
        } => {
            let mut children = Vec::new();
            let body_kind = format!("{kind}_body");
            children.push(block_value(body, Some(&body_kind)));
            for caption in captions {
                children.push(block_value(caption, Some(&format!("{kind}_caption"))));
            }
            for footnote in footnotes {
                children.push(block_value(footnote, Some(&format!("{kind}_footnote"))));
            }
            children.sort_by_key(|child| child["index"].as_u64());
            let mut value = json!({
                "type":kind,
                "bbox":body.bbox,
                "blocks":children,
                "index":body.index,
            });
            if matches!(kind.as_str(), "image" | "chart")
                && body.kind != "image_block_body"
                && sub_type.as_deref().is_some_and(|value| !value.is_empty())
            {
                value["sub_type"] = json!(sub_type);
            }
            if kind == "table" && cell_merge.is_some() {
                value["cell_merge"] = cell_merge.clone().unwrap_or(Value::Null);
            }
            if kind == "image" && !sub_images.is_empty() {
                value["sub_images"] = json!(sub_images);
            }
            value
        }
        Node::Tombstone {
            kind,
            bbox,
            angle,
            index,
            sub_type,
        } => {
            let mut value = json!({
                "type":kind,
                "bbox":bbox,
                "index":index,
                "blocks":[],
                "lines_deleted":true,
            });
            if kind == "list" {
                value["angle"] = json!(angle);
                value["sub_type"] = json!(sub_type);
            }
            value
        }
    }
}

pub(crate) fn node_bbox(node: &Node) -> [i32; 4] {
    match node {
        Node::Leaf(block) => block.bbox,
        Node::List { marker, .. } => marker.bbox,
        Node::Visual { body, .. } => body.bbox,
        Node::Tombstone { bbox, .. } => *bbox,
    }
}

pub(crate) fn normalized(bbox: [i32; 4], size: [f32; 2]) -> [i32; 4] {
    [
        (bbox[0] as f32 * 1000.0 / size[0]) as i32,
        (bbox[1] as f32 * 1000.0 / size[1]) as i32,
        (bbox[2] as f32 * 1000.0 / size[0]) as i32,
        (bbox[3] as f32 * 1000.0 / size[1]) as i32,
    ]
}
