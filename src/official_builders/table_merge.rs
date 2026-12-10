use super::*;

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn adjust_colspans(
    rows: &mut [TableRow],
    start: usize,
    effective: &[usize],
    structure_reference: &TableRow,
    match_reference: &TableRow,
    target_cols: usize,
) -> Option<()> {
    let reference_cells = parse_row(&structure_reference.raw)?.cells;
    let match_cells = parse_row(&match_reference.raw)?.cells;
    let reference_spans = reference_cells
        .iter()
        .map(|cell| cell.colspan)
        .collect::<Vec<_>>();
    for (row_idx, row) in rows.iter_mut().enumerate().skip(start) {
        let parsed = parse_row(&row.raw)?;
        if parsed.cells.is_empty() {
            continue;
        }
        if parsed.cells.len() != reference_cells.len() {
            continue;
        }
        let actual = parsed.cells.iter().map(|cell| cell.colspan).sum::<usize>();
        if effective.get(row_idx).copied().unwrap_or(0) >= target_cols || actual >= target_cols {
            continue;
        }
        let spans_match = parsed.cells.len() == match_cells.len()
            && parsed
                .cells
                .iter()
                .map(|cell| cell.colspan)
                .eq(match_cells.iter().map(|cell| cell.colspan));
        if spans_match {
            for (index, span) in reference_spans.iter().copied().enumerate() {
                if span > 1 {
                    set_row_cell_span(row, index, "colspan", span)?;
                }
            }
        } else {
            let difference = target_cols - effective.get(row_idx).copied().unwrap_or(0);
            let last = parsed.cells.len() - 1;
            set_row_cell_span(
                row,
                last,
                "colspan",
                parsed.cells[last].colspan + difference,
            )?;
        }
    }
    Some(())
}

pub(crate) fn insert_cell_before_visual_column(
    rows: &mut [TableRow],
    target: usize,
    start_column: usize,
    cell: &str,
) -> Option<()> {
    let mapping = visual_mapping(rows, target, &TailOccupied::new())?;
    let parsed = parse_row(&rows[target].raw)?;
    let insert_at = mapping
        .iter()
        .position(|column| *column >= start_column)
        .map(|index| parsed.cells[index].start)
        .unwrap_or(parsed.close_start);
    rows[target].raw.insert_str(insert_at, cell);
    Some(())
}

pub(crate) fn carry_blank_rowspans(rows: &mut [TableRow], row_idx: usize) -> Option<()> {
    if row_idx + 1 >= rows.len() {
        return Some(());
    }
    let parsed = parse_row(&rows[row_idx].raw)?;
    let mapping = visual_mapping(rows, row_idx, &TailOccupied::new())?;
    let mut carried = Vec::new();
    for (index, cell) in parsed.cells.iter().enumerate() {
        if cell.rowspan > 1 && !cell_has_semantic_content(&rows[row_idx], index)? {
            let raw = &rows[row_idx].raw[cell.start..cell.end];
            let copied = if cell.rowspan == 2 {
                remove_span(raw, "rowspan")?
            } else {
                rewrite_span(raw, "rowspan", cell.rowspan - 1)?
            };
            carried.push((mapping[index], copied));
        }
    }
    for (column, cell) in carried.into_iter().rev() {
        insert_cell_before_visual_column(rows, row_idx + 1, column, &cell)?;
    }
    Some(())
}

pub(crate) fn clip_overlapped_blank_rowspans(
    rows: &mut [TableRow],
    initial: &TailOccupied,
) -> Option<bool> {
    let mut moves = Vec::new();
    let mut removals = Vec::new();
    for row_idx in 0..rows.len() {
        let parsed = parse_row(&rows[row_idx].raw)?;
        let mapping = visual_mapping(rows, row_idx, &TailOccupied::new())?;
        for (cell_idx, cell) in parsed.cells.iter().enumerate() {
            if cell.rowspan <= 1 || cell_has_semantic_content(&rows[row_idx], cell_idx)? {
                continue;
            }
            let columns = mapping[cell_idx]..mapping[cell_idx] + cell.colspan;
            let mut overlap = 0;
            while overlap < cell.rowspan
                && initial.get(&(row_idx + overlap)).is_some_and(|occupied| {
                    columns.clone().all(|column| occupied.contains(&column))
                })
            {
                overlap += 1;
            }
            if overlap == 0 || (cell.rowspan > overlap && row_idx + overlap >= rows.len()) {
                continue;
            }
            removals.push((row_idx, cell_idx));
            if cell.rowspan > overlap {
                let raw = &rows[row_idx].raw[cell.start..cell.end];
                let copied = if cell.rowspan == overlap + 1 {
                    remove_span(raw, "rowspan")?
                } else {
                    rewrite_span(raw, "rowspan", cell.rowspan - overlap)?
                };
                moves.push((row_idx + overlap, mapping[cell_idx], copied));
            }
        }
    }
    if removals.is_empty() {
        return Some(false);
    }
    removals.sort_unstable_by(|left, right| right.cmp(left));
    for (row_idx, cell_idx) in removals {
        let cell = parse_row(&rows[row_idx].raw)?.cells.get(cell_idx)?.clone();
        rows[row_idx].raw.replace_range(cell.start..cell.end, "");
    }
    moves.sort_unstable_by(|left, right| right.0.cmp(&left.0).then_with(|| right.1.cmp(&left.1)));
    for (row_idx, column, cell) in moves {
        insert_cell_before_visual_column(rows, row_idx, column, &cell)?;
    }
    Some(true)
}

pub(crate) fn apply_cell_merge(
    previous: &mut TableMergeState,
    current: &mut TableMergeState,
    header_count: usize,
    flags: Option<&Value>,
) -> Option<()> {
    let Some(flags) = flags.and_then(Value::as_array) else {
        return Some(());
    };
    if header_count >= current.rows.len() || previous.rows.is_empty() {
        return Some(());
    }
    let previous_row = previous.rows.len() - 1;
    let previous_cells = parse_row(&previous.rows[previous_row].raw)?.cells;
    let current_cells = parse_row(&current.rows[header_count].raw)?.cells;
    let previous_mapping = visual_mapping(&previous.rows, previous_row, &TailOccupied::new())?;
    let current_mapping = visual_mapping(&current.rows[header_count..], 0, &previous.tail)?;
    let mut previous_by_column = BTreeMap::new();
    let mut current_by_column = BTreeMap::new();
    for (index, cell) in previous_cells.iter().enumerate() {
        for column in previous_mapping[index]..previous_mapping[index] + cell.colspan {
            previous_by_column.insert(column, index);
        }
    }
    for (index, cell) in current_cells.iter().enumerate() {
        for column in current_mapping[index]..current_mapping[index] + cell.colspan {
            current_by_column.insert(column, index);
        }
    }
    let mut pairs = BTreeSet::new();
    for (column, flag) in flags.iter().enumerate() {
        if (flag.as_i64() == Some(1) || flag.as_bool() == Some(true))
            && let (Some(&left), Some(&right)) = (
                previous_by_column.get(&column),
                current_by_column.get(&column),
            )
        {
            pairs.insert((left, right));
        }
    }
    for (left, right) in pairs.iter().copied() {
        let content = row_cell_content(&current.rows[header_count], right)?;
        let mut previous_content = row_cell_content(&previous.rows[previous_row], left)?;
        previous_content.push_str(&content);
        replace_cell_content(&mut previous.rows[previous_row], left, &previous_content)?;
    }
    for right in pairs
        .into_iter()
        .map(|(_, right)| right)
        .collect::<BTreeSet<_>>()
    {
        replace_cell_content(&mut current.rows[header_count], right, "")?;
    }
    let semantic = (0..parse_row(&current.rows[header_count].raw)?.cells.len())
        .any(|index| cell_has_semantic_content(&current.rows[header_count], index).unwrap_or(true));
    if !semantic {
        carry_blank_rowspans(&mut current.rows, header_count)?;
        current.rows[header_count].deleted = true;
    }
    Some(())
}

pub(crate) fn merged_table_html(previous: &Node, current: &Node) -> Option<String> {
    let (previous_body, _, previous_html) = body_data(previous);
    let (current_body, _, current_html) = body_data(current);
    let previous_width = previous_body.bbox[2] - previous_body.bbox[0];
    let current_width = current_body.bbox[2] - current_body.bbox[0];
    if previous_width <= 0
        || current_width <= 0
        || (previous_width - current_width).abs() * 10 >= previous_width.min(current_width)
    {
        return None;
    }
    let mut previous_state = build_table_state(previous_html?)?;
    let mut current_state = build_table_state(current_html?)?;
    if !compatible_tables(&previous_state, &current_state)? {
        return None;
    }
    let (header_count, _) = detect_table_headers(&previous_state, &current_state)?;
    let header_count = expand_header_rowspans(&current_state.rows, header_count)?;
    if header_count < current_state.rows.len()
        && clip_overlapped_blank_rowspans(
            &mut current_state.rows[header_count..],
            &previous_state.tail,
        )?
    {
        refresh_state(&mut current_state)?;
    }
    if header_count < current_state.rows.len() && !previous_state.rows.is_empty() {
        if previous_state.total_cols > current_state.total_cols {
            let reference = previous_state.rows.last()?.clone();
            let match_reference = current_state.rows.get(header_count)?.clone();
            adjust_colspans(
                &mut current_state.rows,
                header_count,
                &current_state.effective,
                &reference,
                &match_reference,
                previous_state.total_cols,
            )?;
        } else if current_state.total_cols > previous_state.total_cols {
            let reference = current_state.rows.get(header_count)?.clone();
            let match_reference = previous_state.rows.last()?.clone();
            adjust_colspans(
                &mut previous_state.rows,
                0,
                &previous_state.effective,
                &reference,
                &match_reference,
                current_state.total_cols,
            )?;
            refresh_state(&mut previous_state)?;
        }
    }
    let flags = match current {
        Node::Visual { cell_merge, .. } => cell_merge.as_ref().filter(|value| json_truthy(value)),
        _ => None,
    };
    apply_cell_merge(&mut previous_state, &mut current_state, header_count, flags)?;
    previous_state.rows.extend(
        current_state
            .rows
            .into_iter()
            .skip(header_count)
            .filter(|row| !row.deleted),
    );
    refresh_state(&mut previous_state)?;
    previous_state.document.serialize(&previous_state.rows)
}

pub(crate) fn tombstone(node: &Node) -> Node {
    match node {
        Node::List { marker, .. } => Node::Tombstone {
            kind: "list".into(),
            bbox: marker.bbox,
            angle: marker.angle,
            index: marker.index,
            sub_type: marker.sub_type.clone(),
        },
        Node::Visual { kind, body, .. } => Node::Tombstone {
            kind: kind.clone(),
            bbox: body.bbox,
            angle: body.angle,
            index: body.index,
            sub_type: None,
        },
        _ => unreachable!("only structural roots become tombstones"),
    }
}
