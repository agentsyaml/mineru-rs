use crate::{BlockKind, ContentBlock};
use regex::Regex;
use serde_json::Value;

use super::equations::outer_equation_delimiter;

#[derive(Default)]
pub(super) struct VlmClassOutput {
    class_name: String,
    sub_class: Option<String>,
    caption: Option<String>,
    content: Option<String>,
}

pub(super) fn parse_vlm_class_output(value: &str) -> Option<VlmClassOutput> {
    let class_name = tagged_field(value, "class")?;
    let class_name = compact_whitespace(&class_name);
    if class_name.is_empty() {
        return None;
    }
    Some(VlmClassOutput {
        class_name,
        sub_class: field(value, "sub_class"),
        caption: field(value, "caption"),
        content: field(value, "content"),
    })
}

fn field(value: &str, name: &str) -> Option<String> {
    tagged_field(value, name).or_else(|| line_field(value, name))
}

fn tagged_field(value: &str, name: &str) -> Option<String> {
    let name = if name == "sub_class" {
        r"sub[\s_-]*class"
    } else {
        name
    };
    let start = Regex::new(&format!(r"(?i)<\|\s*{name}\s*_(?:start|begin)\s*\|>"))
        .expect("fixed VLM field regex is valid");
    let end = Regex::new(&format!(r"(?i)<\|\s*{name}\s*_(?:end|stop)\s*\|>"))
        .expect("fixed VLM field regex is valid");
    if let Some(start) = start.find(value) {
        let body = &value[start.end()..];
        if let Some(end) = end.find(body) {
            return Some(body[..end.start()].trim().to_owned());
        }
        // A truncated response can still provide the last content field safely.
        if name == "content" {
            return Some(body.trim().to_owned());
        }
    }

    let xml = Regex::new(&format!(r"(?is)<\s*{name}\s*>\s*(.*?)\s*</\s*{name}\s*>"))
        .expect("fixed VLM XML field regex is valid");
    xml.captures(value)
        .and_then(|captures| captures.get(1))
        .map(|body| body.as_str().trim().to_owned())
}

fn line_field(value: &str, name: &str) -> Option<String> {
    let name = if name == "sub_class" {
        r"sub[\s_-]*class"
    } else {
        name
    };
    let line = Regex::new(&format!(
        r"(?im)^[ \t]*(?:[-*][ \t]+)?{name}[ \t]*(?::|=)[ \t]*(.+?)[ \t]*$"
    ))
    .expect("fixed VLM line field regex is valid");
    line.captures(value)
        .and_then(|captures| captures.get(1))
        .map(|body| body.as_str().trim().to_owned())
}

fn compact_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalized_class(value: &str) -> String {
    compact_whitespace(value)
        .to_ascii_lowercase()
        .replace([' ', '-'], "_")
}

pub(super) fn apply_vlm_class_output(block: &mut ContentBlock, output: VlmClassOutput) -> String {
    if let Some(caption) = output
        .caption
        .as_ref()
        .filter(|caption| !caption.is_empty())
    {
        block
            .metadata
            .insert("caption".into(), Value::String(caption.clone()));
    }

    let class_name = normalized_class(&output.class_name);
    match class_name.as_str() {
        "pure_table" | "table" => block.kind = BlockKind::new(BlockKind::TABLE),
        "pure_formula" | "formula" | "equation" => block.kind = BlockKind::new(BlockKind::EQUATION),
        "chart" => {
            block.kind = BlockKind::new(BlockKind::CHART);
            if let Some(sub_class) = output.sub_class.filter(|sub_class| !sub_class.is_empty()) {
                block.metadata.insert(
                    "sub_type".into(),
                    Value::String(compact_whitespace(&sub_class)),
                );
            }
        }
        _ => block.kind = BlockKind::new(BlockKind::IMAGE),
    }

    output
        .content
        .filter(|content| !content.is_empty())
        .or(output.caption)
        .unwrap_or_default()
}

pub(super) fn is_pure_table(value: &str) -> bool {
    let value = value.trim();
    value.to_ascii_lowercase().starts_with("<table")
        && value.to_ascii_lowercase().ends_with("</table>")
}

pub(super) fn is_pure_formula(value: &str) -> bool {
    outer_equation_delimiter(value.trim()).is_some()
}
