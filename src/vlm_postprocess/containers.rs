use crate::{BlockKind, ContentBlock};

use super::clean::clean_block;

/// Final page cleanup; kept separate so extraction can wire it in after all jobs finish.
pub(crate) fn post_process(blocks: &mut Vec<ContentBlock>) {
    for block in blocks.iter_mut() {
        if let Some(content) = block.content.clone() {
            clean_block(block, content);
        }
    }
    let remove_containers = resolve_containers(blocks);
    let mut index = 0;
    blocks.retain(|block| {
        let remove_container = remove_containers[index];
        index += 1;
        !(remove_container
            || block.metadata.contains_key("_absorbed_by_table")
            || block.kind.as_str() == "paratext"
            || block.kind.as_str() == BlockKind::LIST && block.content.is_none())
    });
    for block in blocks {
        block.metadata.retain(|key, _| !key.starts_with('_'));
    }
}

fn resolve_containers(blocks: &mut [ContentBlock]) -> Vec<bool> {
    let mut remove = vec![false; blocks.len()];
    for index in 0..blocks.len() {
        let kind = blocks[index].kind.as_str();
        if kind == BlockKind::EQUATION_BLOCK {
            let children: Vec<_> = blocks
                .iter()
                .enumerate()
                .filter(|(child_index, child)| {
                    *child_index != index
                        && child.kind.as_str() == BlockKind::EQUATION
                        && child
                            .content
                            .as_deref()
                            .is_some_and(|content| !content.trim().is_empty())
                        && covers(&blocks[index], child)
                })
                .map(|(child_index, _)| child_index)
                .collect();
            match children.len() {
                0 => {}
                1 => remove[index] = true,
                _ => {
                    let contents = children
                        .iter()
                        .filter_map(|child_index| blocks[*child_index].content.as_deref())
                        .map(str::to_owned)
                        .collect::<Vec<_>>();
                    blocks[index].kind = BlockKind::new(BlockKind::EQUATION);
                    blocks[index].content = Some(format!(
                        r"\begin{{array}}{{l}} {} \end{{array}}",
                        contents.join(r" \\ ")
                    ));
                    for child_index in children {
                        remove[child_index] = true;
                    }
                }
            }
        } else if kind == BlockKind::IMAGE_BLOCK {
            let has_child = blocks.iter().enumerate().any(|(child_index, child)| {
                child_index != index
                    && matches!(
                        child.kind.as_str(),
                        BlockKind::IMAGE
                            | BlockKind::CHART
                            | BlockKind::TABLE
                            | BlockKind::EQUATION
                    )
                    && (child
                        .content
                        .as_deref()
                        .is_some_and(|content| !content.trim().is_empty())
                        || child.metadata.contains_key("asset_path"))
                    && covers(&blocks[index], child)
            });
            if has_child {
                remove[index] = true;
            } else if blocks[index].content.is_none() {
                block_as_image(&mut blocks[index]);
            }
        } else if kind == BlockKind::LIST {
            let has_child = blocks.iter().enumerate().any(|(child_index, child)| {
                child_index != index
                    && child.kind.as_str() == BlockKind::TEXT
                    && child
                        .content
                        .as_deref()
                        .is_some_and(|content| !content.trim().is_empty())
                    && covers(&blocks[index], child)
            });
            if has_child {
                remove[index] = true;
            }
        }
    }
    remove
}

fn block_as_image(block: &mut ContentBlock) {
    block.kind = BlockKind::new(BlockKind::IMAGE);
}

fn covers(parent: &ContentBlock, child: &ContentBlock) -> bool {
    let left = parent.bbox.left.max(child.bbox.left);
    let top = parent.bbox.top.max(child.bbox.top);
    let right = parent.bbox.right.min(child.bbox.right);
    let bottom = parent.bbox.bottom.min(child.bbox.bottom);
    let overlap = (right - left).max(0.0) * (bottom - top).max(0.0);
    let child_area = (child.bbox.right - child.bbox.left) * (child.bbox.bottom - child.bbox.top);
    child_area > 0.0 && overlap / child_area > 0.9
}
