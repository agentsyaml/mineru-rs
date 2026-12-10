use super::*;

use crate::VlmResult;

pub(crate) fn merge_document_paras(
    paras: &mut [Vec<Node>],
    table_enable: bool,
    deadline: Option<std::time::Instant>,
) -> VlmResult<()> {
    for nodes in paras.iter_mut() {
        check_builder_deadline(deadline)?;
        merge_para_text(nodes);
    }
    for page in 0..paras.len() {
        check_builder_deadline(deadline)?;
        let mut index = 0;
        while index < paras[page].len() {
            if !is_ref_list(&paras[page][index]) {
                index += 1;
                continue;
            }
            let previous = if index > 0 {
                Some((page, index - 1))
            } else {
                last_surviving_node(paras, page)
            };
            let Some((previous_page, previous_index)) = previous else {
                index += 1;
                continue;
            };
            if !is_ref_list(&paras[previous_page][previous_index]) {
                index += 1;
                continue;
            }
            if previous_page == page {
                let (before, current) = paras[page].split_at_mut(index);
                let moved = match &mut current[0] {
                    Node::List { items, .. } => std::mem::take(items),
                    _ => unreachable!(),
                };
                let deleted = tombstone(&current[0]);
                let Node::List { items, .. } = &mut before[previous_index] else {
                    unreachable!()
                };
                items.extend(moved);
                current[0] = deleted;
            } else {
                let (before, current_pages) = paras.split_at_mut(page);
                let current = &mut current_pages[0][index];
                let mut moved = match current {
                    Node::List { items, .. } => std::mem::take(items),
                    _ => unreachable!(),
                };
                for item in &mut moved {
                    item.cross_page = true;
                }
                let deleted = tombstone(current);
                let Node::List { items, .. } = &mut before[previous_page][previous_index] else {
                    unreachable!()
                };
                items.extend(moved);
                *current = deleted;
            }
            index += 1;
        }
    }
    if !table_enable {
        return Ok(());
    }
    for page in (1..paras.len()).rev() {
        check_builder_deadline(deadline)?;
        if !matches!(paras[page].first(), Some(Node::Visual { kind, .. }) if kind == "table") {
            continue;
        }
        let current_index = 0;
        let Some(previous_index) = paras[page - 1].len().checked_sub(1) else {
            continue;
        };
        if !matches!(&paras[page - 1][previous_index], Node::Visual { kind, .. } if kind == "table")
        {
            continue;
        }
        let (captions, _) = table_children(&paras[page][current_index]).expect("checked table");
        let current_body_bottom = match &paras[page][current_index] {
            Node::Visual { body, .. } => body.bbox[3],
            _ => unreachable!(),
        };
        let merge_captions = captions
            .iter()
            .filter(|caption| {
                is_continuation_text(&block_text(caption)) || caption.bbox[1] < current_body_bottom
            })
            .count();
        let (_, previous_footnotes) =
            table_children(&paras[page - 1][previous_index]).expect("checked table");
        if previous_footnotes.len() > 1
            || (merge_captions == 0 && !previous_footnotes.is_empty())
            || (merge_captions > 0 && !continuation_caption(&paras[page][current_index]))
        {
            continue;
        }
        let Some(html) = merged_table_html(
            &paras[page - 1][previous_index],
            &paras[page][current_index],
        ) else {
            continue;
        };
        let previous_body_index = match &paras[page - 1][previous_index] {
            Node::Visual { body, .. } => body.index,
            _ => unreachable!(),
        };
        *table_html_mut(&mut paras[page - 1][previous_index]).expect("checked table") = html;
        let moved_footnotes = match &paras[page][current_index] {
            Node::Visual { footnotes, .. } => footnotes.clone(),
            _ => unreachable!(),
        };
        if let Node::Visual {
            footnotes: previous_footnotes,
            ..
        } = &mut paras[page - 1][previous_index]
        {
            *previous_footnotes = moved_footnotes
                .into_iter()
                .enumerate()
                .map(|(offset, mut footnote)| {
                    footnote.cross_page = true;
                    footnote.index = previous_body_index + offset + 1;
                    footnote
                })
                .collect();
        }
        let Node::Visual { captions, .. } = &mut paras[page][current_index] else {
            unreachable!()
        };
        let old_captions = std::mem::take(captions);
        let (restored, retained): (Vec<_>, Vec<_>) =
            old_captions.into_iter().partition(|caption| {
                !is_continuation_text(&block_text(caption))
                    && caption.bbox[1] >= current_body_bottom
            });
        *captions = retained;
        for mut caption in restored {
            caption.kind = "text".into();
            caption.merge_prev = None;
            paras[page].push(Node::Leaf(caption));
        }
        let Node::Visual {
            body,
            captions,
            footnotes,
            ..
        } = &mut paras[page][current_index]
        else {
            unreachable!()
        };
        for block in std::iter::once(body)
            .chain(captions.iter_mut())
            .chain(footnotes.iter_mut())
        {
            block.lines.clear();
            block.lines_deleted = true;
        }
        paras[page].sort_by_key(node_index);
    }
    Ok(())
}
