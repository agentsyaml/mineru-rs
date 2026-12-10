use super::*;

use serde_json::{Value, json};

pub(crate) fn v2_spans(block: &Block) -> Vec<Value> {
    let mut output: Vec<Value> = Vec::new();
    let mut usable = Vec::new();
    for line in &block.lines {
        for span in &line.spans {
            match span {
                Span::Text(content) if !content.trim().is_empty() => {
                    usable.push(("text", content.clone()))
                }
                Span::InlineEquation(content) if !content.trim().is_empty() => {
                    usable.push(("equation_inline", content.clone()))
                }
                _ => {}
            }
        }
    }
    for (index, (kind, mut content)) in usable.into_iter().enumerate() {
        if kind == "text" && index + 1 < usable_len(block) {
            content.push(' ');
        }
        if block.kind == "phonetic" && kind == "text" {
            output.push(json!({"type":"phonetic","content":content}));
        } else if let Some(previous) = output
            .last_mut()
            .filter(|previous| previous["type"] == kind && kind == "text")
        {
            let previous_content = previous["content"].as_str().unwrap_or_default().to_owned();
            previous["content"] = json!(format!("{previous_content}{content}"));
        } else {
            output.push(json!({"type":kind,"content":content}));
        }
    }
    output
}

pub(crate) fn usable_len(block: &Block) -> usize {
    block
        .lines
        .iter()
        .flat_map(|line| &line.spans)
        .filter(|span| match span {
            Span::Text(content) | Span::InlineEquation(content) => !content.trim().is_empty(),
            _ => false,
        })
        .count()
}

pub(crate) fn body_data(node: &Node) -> (&Block, Option<&str>, Option<&str>) {
    let Node::Visual { body, .. } = node else {
        unreachable!("visual body requested for a non-visual node")
    };
    let mut content = None;
    let mut html = None;
    for line in &body.lines {
        for span in &line.spans {
            match span {
                Span::Table(value) => html = Some(value.as_str()),
                Span::Image(Some(value)) | Span::Chart(Some(value)) => {
                    content = Some(value.as_str())
                }
                Span::Text(value) => content = Some(value.as_str()),
                _ => {}
            }
        }
    }
    (body, content, html)
}

pub(crate) fn visual_children(node: &Node) -> (&[Block], &[Block]) {
    match node {
        Node::Visual {
            captions,
            footnotes,
            ..
        } => (captions, footnotes),
        _ => unreachable!("visual children requested for a non-visual node"),
    }
}

pub(crate) fn flat_node(node: &Node, page: &OfficialBuildPage) -> Value {
    let bbox = normalized(node_bbox(node), page.page_size_points);
    let mut value = match node {
        Node::Leaf(block) if block.kind == "title" => {
            json!({"type":"text","text":render_block(block, true),"text_level":1})
        }
        Node::Leaf(block) if block.kind == "interline_equation" => {
            json!({"type":"equation","text":render_block(block, true),"text_format":"latex"})
        }
        Node::Leaf(block) => json!({"type":block.kind,"text":render_block(block, true)}),
        Node::List { marker, items } => json!({
            "type":"list",
            "sub_type":marker.sub_type.clone().unwrap_or_default(),
            "list_items":items.iter().map(render_list_item).collect::<Vec<_>>(),
        }),
        Node::Visual { kind, .. } if kind == "table" => {
            let (body, _, html) = body_data(node);
            let (captions, footnotes) = visual_children(node);
            let mut table = json!({
                "type":"table",
                "img_path":body.image_path.as_ref().map(|path| format!("images/{path}")).unwrap_or_default(),
                "table_caption":captions.iter().map(|caption| render_block(caption, true)).collect::<Vec<_>>(),
                "table_footnote":footnotes.iter().map(|footnote| render_block(footnote, true)).collect::<Vec<_>>(),
            });
            if let Some(html) = html.filter(|html| !html.is_empty()) {
                table["table_body"] = json!(output_html(html));
            }
            table
        }
        Node::Visual { kind, sub_type, .. } if kind == "image" || kind == "chart" => {
            let (body, content, _) = body_data(node);
            let (captions, footnotes) = visual_children(node);
            let caption_key = format!("{kind}_caption");
            let footnote_key = format!("{kind}_footnote");
            let mut visual = json!({
                "type":kind,
                "img_path":body.image_path.as_ref().map(|path| format!("images/{path}")).unwrap_or_default(),
                "content":content.unwrap_or_default(),
            });
            visual[caption_key] = json!(
                captions
                    .iter()
                    .map(|caption| render_block(caption, true))
                    .collect::<Vec<_>>()
            );
            visual[footnote_key] = json!(
                footnotes
                    .iter()
                    .map(|footnote| render_block(footnote, true))
                    .collect::<Vec<_>>()
            );
            if sub_type.as_deref().is_some_and(|value| !value.is_empty()) {
                visual["sub_type"] = json!(sub_type);
            }
            visual
        }
        Node::Visual { sub_type, .. } => {
            let (body, _, _) = body_data(node);
            let (captions, _) = visual_children(node);
            json!({
                "type":"code",
                "sub_type":sub_type.clone().unwrap_or_else(|| "code".into()),
                "code_body":code_markdown(body, sub_type.as_deref()),
                "code_caption":captions.iter().map(|caption| render_block(caption, true)).collect::<Vec<_>>(),
            })
        }
        Node::Tombstone { kind, sub_type, .. } if kind == "list" => json!({
            "type":"list",
            "sub_type":sub_type.clone().unwrap_or_default(),
            "list_items":[],
        }),
        Node::Tombstone { kind, .. } => json!({
            "type":kind,
            "img_path":"",
            "table_caption":[],
            "table_footnote":[],
        }),
    };
    value["bbox"] = json!(bbox);
    value["page_idx"] = json!(page.slice_page_idx);
    value
}

pub(crate) fn code_markdown(body: &Block, sub_type: Option<&str>) -> String {
    if sub_type == Some("algorithm") {
        render_algorithm_html_from_lines(body)
    } else {
        let content = merge_para_with_text(body, true, true, false);
        format!(
            "```{}\n{content}\n```",
            body.guess_lang.as_deref().unwrap_or("txt")
        )
    }
}

pub(crate) fn render_algorithm_html_from_lines(body: &Block) -> String {
    let mut inner = String::new();
    let mut previous_was_inline_equation = false;
    for line in &body.lines {
        for span in &line.spans {
            match span {
                Span::Text(content) => inner.push_str(&html_escape(&normalize_full_width(content))),
                Span::InlineEquation(content) => {
                    if previous_was_inline_equation {
                        inner.push(' ');
                    }
                    inner.push('$');
                    inner.push_str(&html_escape(content));
                    inner.push('$');
                }
                _ => {}
            }
            previous_was_inline_equation = matches!(span, Span::InlineEquation(_));
        }
    }
    if inner.trim().is_empty() {
        String::new()
    } else {
        format!(
            "<div class=\"mineru-algorithm\" style=\"white-space: pre-wrap; font-family:monospace;\">\n{inner}\n</div>"
        )
    }
}

pub(crate) fn html_escape(content: &str) -> String {
    content
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(crate) fn v2_node(node: &Node, page: &OfficialBuildPage) -> Value {
    let mut value = match node {
        Node::Leaf(block) if block.kind == "title" => json!({
            "type":"title",
            "content":{"title_content":v2_spans(block),"level":1},
        }),
        Node::Leaf(block) if block.kind == "interline_equation" => json!({
            "type":"equation_interline",
            "content":{
                "math_content":equation_math(block),
                "math_type":"latex",
                "image_source":{"path":block.image_path.as_ref().map(|path| format!("images/{path}")).unwrap_or_default()},
            },
        }),
        Node::Leaf(block) if block.kind == "ref_text" => json!({
            "type":"list",
            "content":{"list_type":"reference_list","list_items":[{"item_type":"text","item_content":v2_spans(block)}]},
        }),
        Node::Leaf(block) if is_chrome(&block.kind) => {
            let output_type = match block.kind.as_str() {
                "header" => "page_header",
                "footer" => "page_footer",
                "aside_text" => "page_aside_text",
                "page_number" => "page_number",
                "page_footnote" => "page_footnote",
                _ => unreachable!(),
            };
            let mut content = json!({});
            content[format!("{output_type}_content")] = json!(v2_spans(block));
            json!({"type":output_type,"content":content})
        }
        Node::Leaf(block) => json!({
            "type":"paragraph",
            "content":{"paragraph_content":v2_spans(block)},
        }),
        Node::List { marker, items } => json!({
            "type":"list",
            "content":{
                "list_type":if marker.sub_type.as_deref() == Some("ref_text") { "reference_list" } else { "text_list" },
                "list_items":items.iter().map(|item| json!({"item_type":"text","item_content":v2_spans(item)})).collect::<Vec<_>>(),
            },
        }),
        Node::Visual { kind, .. } if kind == "table" => {
            let (body, _, html) = body_data(node);
            let (captions, footnotes) = visual_children(node);
            let html = output_html(html.unwrap_or_default());
            let nest = if html.matches("<table").count() > 1 {
                2
            } else {
                1
            };
            json!({
                "type":"table",
                "content":{
                    "image_source":{"path":body.image_path.as_ref().map(|path| format!("images/{path}")).unwrap_or_default()},
                    "table_caption":captions.iter().flat_map(v2_spans).collect::<Vec<_>>(),
                    "table_footnote":footnotes.iter().flat_map(v2_spans).collect::<Vec<_>>(),
                    "html":html,
                    "table_type":if html.contains("colspan") || html.contains("rowspan") || nest > 1 { "complex_table" } else { "simple_table" },
                    "table_nest_level":nest,
                },
            })
        }
        Node::Visual { kind, sub_type, .. } if kind == "image" || kind == "chart" => {
            let (body, content, _) = body_data(node);
            let (captions, footnotes) = visual_children(node);
            let caption_key = format!("{kind}_caption");
            let footnote_key = format!("{kind}_footnote");
            let mut content_map = json!({
                "image_source":{"path":body.image_path.as_ref().map(|path| format!("images/{path}")).unwrap_or_default()},
                "content":content.unwrap_or_default(),
            });
            content_map[caption_key] =
                json!(captions.iter().flat_map(v2_spans).collect::<Vec<_>>());
            content_map[footnote_key] =
                json!(footnotes.iter().flat_map(v2_spans).collect::<Vec<_>>());
            let mut visual = json!({
                "type":kind,
                "content":content_map,
            });
            if sub_type.as_deref().is_some_and(|value| !value.is_empty()) {
                visual["sub_type"] = json!(sub_type);
            }
            visual
        }
        Node::Visual { sub_type, .. } => {
            let (body, _, _) = body_data(node);
            let (captions, _) = visual_children(node);
            if sub_type.as_deref() == Some("algorithm") {
                json!({"type":"algorithm","content":{"algorithm_caption":captions.iter().flat_map(v2_spans).collect::<Vec<_>>(),"algorithm_content":v2_spans(body)}})
            } else {
                json!({"type":"code","content":{"code_caption":captions.iter().flat_map(v2_spans).collect::<Vec<_>>(),"code_content":v2_spans(body),"code_language":"txt"}})
            }
        }
        Node::Tombstone { kind, sub_type, .. } if kind == "list" => {
            json!({"type":"list","content":{"list_type":if sub_type.as_deref() == Some("ref_text") { "reference_list" } else { "text_list" },"list_items":[]}})
        }
        Node::Tombstone { kind, .. } => json!({
            "type":kind,
            "content":{
                "image_source":{"path":""},
                "table_caption":[],
                "table_footnote":[],
                "html":"",
                "table_type":"simple_table",
                "table_nest_level":1,
            },
        }),
    };
    value["bbox"] = json!(normalized(node_bbox(node), page.page_size_points));
    value
}

pub(crate) fn equation_math(block: &Block) -> &str {
    block
        .lines
        .iter()
        .flat_map(|line| &line.spans)
        .find_map(|span| match span {
            Span::InterlineEquation(content) => Some(content.as_str()),
            _ => None,
        })
        .unwrap_or_default()
}
