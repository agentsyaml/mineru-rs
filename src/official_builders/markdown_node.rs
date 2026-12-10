use super::*;

pub(crate) fn markdown_node(node: &Node, formula_enable: bool, table_enable: bool) -> String {
    match node {
        Node::Leaf(block) if block.kind == "title" => format!("# {}", render_block(block, true)),
        Node::Leaf(block)
            if matches!(
                block.kind.as_str(),
                "text" | "ref_text" | "phonetic" | "interline_equation"
            ) =>
        {
            render_block(block, formula_enable)
        }
        Node::List { items, .. } => items
            .iter()
            .map(render_list_item)
            .filter(|item| !item.is_empty())
            .collect::<Vec<_>>()
            .join("  \n"),
        Node::Visual { kind, .. } => {
            let (body, _, html) = body_data(node);
            let (captions, footnotes) = visual_children(node);
            let mut parts: Vec<(usize, String, bool)> = captions
                .iter()
                .map(|caption| (caption.index, render_block(caption, true), false))
                .filter(|(_, content, _)| !content.is_empty())
                .collect();
            let body_content = match kind.as_str() {
                "table" if table_enable => html.map(output_html).unwrap_or_default(),
                "table" => body
                    .image_path
                    .as_ref()
                    .map(|path| format!("![](images/{path})"))
                    .unwrap_or_default(),
                "image" | "chart" => {
                    let image = body
                        .image_path
                        .as_ref()
                        .map(|path| format!("![](images/{path})"));
                    let text = body_data(node).1.unwrap_or_default();
                    let summary = match node {
                        Node::Visual {
                            sub_type: Some(sub_type),
                            ..
                        } => sub_type.as_str(),
                        _ if kind == "chart" => "chart content",
                        _ => "image content",
                    };
                    let details = (!text.trim().is_empty()).then(|| {
                        format!("<details>\n<summary>{summary}</summary>\n\n{text}\n</details>")
                    });
                    [image, details]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join("\n\n")
                }
                _ => code_markdown(
                    body,
                    match node {
                        Node::Visual { sub_type, .. } => sub_type.as_deref(),
                        _ => None,
                    },
                ),
            };
            if !body_content.is_empty() {
                parts.push((body.index, body_content, kind == "table" && table_enable));
            }
            parts.extend(
                footnotes
                    .iter()
                    .map(|footnote| (footnote.index, render_block(footnote, true), false))
                    .filter(|(_, content, _)| !content.is_empty()),
            );
            parts.sort_by_key(|(index, _, _)| *index);
            let mut output = String::new();
            let mut prior_html = false;
            for (_, content, is_html) in parts {
                if !output.is_empty() {
                    output.push_str(if prior_html || is_html {
                        "\n\n"
                    } else {
                        "  \n"
                    });
                }
                output.push_str(&content);
                prior_html = is_html;
            }
            output
        }
        Node::Tombstone { .. } => String::new(),
        _ => String::new(),
    }
}

pub(crate) fn can_merge_text(current: &Block, previous: &Block) -> bool {
    let Some(first) = current.lines.first() else {
        return false;
    };
    let Some(last) = previous.lines.last() else {
        return false;
    };
    let first_content = render_block(current, true);
    let last_content = render_block(previous, true);
    let current_width = current.bbox[2] - current.bbox[0];
    let previous_width = previous.bbox[2] - previous.bbox[0];
    !first.spans.is_empty()
        && !last.spans.is_empty()
        && !first_content.is_empty()
        && !last_content.is_empty()
        && !last_content.ends_with([
            '.', '!', '?', '。', '！', '？', ')', '）', '"', '”', ':', '：', ';', '；',
        ])
        && !first_content
            .starts_with(|character: char| character.is_ascii_digit() || character.is_uppercase())
        && current_width > 0
        && previous_width > 0
        && (current_width - previous_width).abs() < current_width.min(previous_width)
        && current.bbox[1] < previous.bbox[3]
}

pub(crate) fn merge_para_text(nodes: &mut [Node]) {
    for current_index in (0..nodes.len()).rev() {
        let current = match &nodes[current_index] {
            Node::Leaf(block) if block.kind == "text" && block.merge_prev == Some(true) => block,
            _ => continue,
        };
        let mut previous_index = None;
        for index in (0..current_index).rev() {
            match &nodes[index] {
                Node::Visual { .. } => continue,
                Node::Leaf(block) if block.kind == "text" => {
                    if can_merge_text(current, block) {
                        previous_index = Some(index);
                    }
                    break;
                }
                _ => break,
            }
        }
        let Some(previous_index) = previous_index else {
            continue;
        };
        let (before, current_and_after) = nodes.split_at_mut(current_index);
        let Node::Leaf(previous) = &mut before[previous_index] else {
            unreachable!();
        };
        let Node::Leaf(current) = &mut current_and_after[0] else {
            unreachable!();
        };
        previous.lines.append(&mut current.lines);
    }
}

pub(crate) fn block_text(block: &Block) -> String {
    render_block(block, true)
}

pub(crate) fn near_above(child: &Block, parent: &Block) -> bool {
    let width = (parent.bbox[2] - parent.bbox[0]).max(1);
    let height = (child.bbox[3] - child.bbox[1]).max(1);
    child.bbox[3] <= parent.bbox[1]
        && parent.bbox[1] - child.bbox[3] <= (height * 3 / 2).max(12)
        && child.bbox[2] >= parent.bbox[0] - (width * 3 / 100).max(12)
        && child.bbox[0] <= parent.bbox[2] + (width * 3 / 100).max(12)
}

pub(crate) fn caption_fallbacks(blocks: &mut [Block]) {
    // Pinned fallbacks run before visual parent selection; they only reclassify
    // geometrically adjacent text fragments and never discard a block.
    for index in 1..blocks.len().saturating_sub(1) {
        if blocks[index].kind != "text" || blocks[index - 1].kind != "caption" {
            continue;
        }
        if is_visual_body(&blocks[index + 1].kind)
            && near_above(&blocks[index], &blocks[index + 1])
            && blocks[index - 1].bbox[1] < blocks[index].bbox[3]
            && blocks[index - 1].bbox[3] > blocks[index].bbox[1]
        {
            blocks[index].kind = "caption".into();
            blocks[index].merge_prev = None;
        }
    }
    for table_index in 0..blocks.len() {
        if blocks[table_index].kind != "table_body" {
            continue;
        }
        let mut saw_caption = false;
        for index in (0..table_index).rev() {
            if !near_above(&blocks[index], &blocks[table_index]) {
                break;
            }
            if blocks[index].kind == "caption" {
                saw_caption = true;
            } else if saw_caption
                && matches!(blocks[index].kind.as_str(), "text" | "footnote")
                && blocks[index].lines.len() <= 1
            {
                blocks[index].kind = "caption".into();
                blocks[index].merge_prev = None;
            }
        }
        let first_effective = blocks.iter().position(|block| !is_chrome(&block.kind));
        if let Some(first) = first_effective
            && first < table_index
            && blocks[first].kind == "text"
            && near_above(&blocks[first], &blocks[table_index])
            && matches!(block_text(&blocks[first]).to_ascii_lowercase().as_str(), text if text.contains("continued") || text.contains("continuation") || text.contains("续表"))
        {
            blocks[first].kind = "caption".into();
            blocks[first].merge_prev = None;
        }
    }
}

pub(crate) fn node_is_empty(node: &Node) -> bool {
    match node {
        Node::Leaf(block) => block.lines.iter().all(|line| line.spans.is_empty()),
        Node::List { items, .. } => items.is_empty(),
        Node::Visual { .. } => false,
        Node::Tombstone { .. } => true,
    }
}

pub(crate) fn is_ref_list(node: &Node) -> bool {
    matches!(node, Node::List { marker, items } if !items.is_empty() && marker.sub_type.as_deref() == Some("ref_text"))
}

pub(crate) fn table_html_mut(node: &mut Node) -> Option<&mut String> {
    let Node::Visual { kind, body, .. } = node else {
        return None;
    };
    if kind != "table" {
        return None;
    }
    body.lines
        .iter_mut()
        .flat_map(|line| &mut line.spans)
        .find_map(|span| match span {
            Span::Table(html) => Some(html),
            _ => None,
        })
}

pub(crate) fn continuation_caption(node: &Node) -> bool {
    let Node::Visual { kind, captions, .. } = node else {
        return false;
    };
    kind == "table"
        && captions.iter().any(|caption| {
            let text = block_text(caption).to_ascii_lowercase();
            is_continuation_text(&text)
        })
}

pub(crate) fn is_continuation_text(text: &str) -> bool {
    let text: String = text
        .trim()
        .chars()
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap(),
            '　' => ' ',
            _ => c,
        })
        .collect::<String>()
        .to_ascii_lowercase();
    [
        "(续)",
        "(续表)",
        "(续上表)",
        "(continued)",
        "(cont.)",
        "(cont’d)",
        "(…continued)",
        "continued",
        "续表",
    ]
    .iter()
    .any(|marker| {
        text.ends_with(marker)
            && (*marker != "continued"
                || text.len() == marker.len()
                || !text[..text.len() - marker.len()]
                    .chars()
                    .last()
                    .is_some_and(char::is_alphabetic))
    }) || text.contains("(continued)")
}

pub(crate) fn table_children(node: &Node) -> Option<(&[Block], &[Block])> {
    match node {
        Node::Visual {
            kind,
            captions,
            footnotes,
            ..
        } if kind == "table" => Some((captions, footnotes)),
        _ => None,
    }
}

pub(crate) fn last_surviving_node(
    paras: &[Vec<Node>],
    before_page: usize,
) -> Option<(usize, usize)> {
    (0..before_page).rev().find_map(|page| {
        paras[page]
            .iter()
            .rposition(|node| !node_is_empty(node))
            .map(|index| (page, index))
    })
}
