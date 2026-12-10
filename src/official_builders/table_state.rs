use super::*;

use std::collections::{BTreeMap, BTreeSet};

pub(crate) type TailOccupied = BTreeMap<usize, BTreeSet<usize>>;

#[derive(Clone)]
pub(crate) struct RowMetrics {
    pub(super) row_idx: usize,
    pub(super) effective_cols: usize,
    pub(super) actual_cols: usize,
}

#[derive(Clone)]
pub(crate) struct RowSignature {
    pub(super) effective_cols: usize,
    pub(super) colspans: Vec<usize>,
    pub(super) rowspans: Vec<usize>,
    pub(super) normalized_texts: Vec<String>,
    pub(super) display_texts: Vec<String>,
}

pub(crate) struct RowScan {
    pub(super) effective: Vec<usize>,
    pub(super) metrics: Vec<RowMetrics>,
    pub(super) total_cols: usize,
    pub(super) last_nonempty: Option<RowMetrics>,
    pub(super) tail: TailOccupied,
}

pub(crate) struct TableMergeState {
    pub(super) document: TableDocument,
    pub(super) rows: Vec<TableRow>,
    pub(super) total_cols: usize,
    pub(super) front_headers: Vec<RowSignature>,
    pub(super) front_metrics: BTreeMap<usize, RowMetrics>,
    pub(super) last_data: Option<RowMetrics>,
    pub(super) effective: Vec<usize>,
    pub(super) tail: TailOccupied,
}

pub(crate) fn scan_rows(
    rows: &[TableRow],
    initial: &TailOccupied,
    start_row_idx: usize,
) -> Option<RowScan> {
    let mut occupied: BTreeMap<usize, BTreeSet<usize>> = initial.clone();
    let mut total_cols = occupied
        .values()
        .flat_map(|cols| cols.iter())
        .max()
        .map_or(0, |column| column + 1);
    let mut effective = Vec::with_capacity(rows.len());
    let mut metrics = Vec::with_capacity(rows.len());
    let mut last_nonempty = None;
    for (row_idx, row) in rows.iter().enumerate() {
        let parsed = parse_row(&row.raw)?;
        let occupied_row = occupied.entry(row_idx).or_default().clone();
        let mut column = 0;
        let mut actual_cols = 0;
        for cell in &parsed.cells {
            while occupied_row.contains(&column)
                || occupied
                    .get(&row_idx)
                    .is_some_and(|columns| columns.contains(&column))
            {
                column += 1;
            }
            actual_cols += cell.colspan;
            for offset in 0..cell.rowspan {
                occupied
                    .entry(row_idx + offset)
                    .or_default()
                    .extend(column..column + cell.colspan);
            }
            column += cell.colspan;
            total_cols = total_cols.max(column);
        }
        let effective_cols = occupied
            .get(&row_idx)
            .and_then(|columns| columns.last().copied())
            .map_or(0, |column| column + 1);
        total_cols = total_cols.max(effective_cols);
        effective.push(effective_cols);
        let metric = RowMetrics {
            row_idx: start_row_idx + row_idx,
            effective_cols,
            actual_cols,
        };
        if !parsed.cells.is_empty() {
            last_nonempty = Some(metric.clone());
        }
        metrics.push(metric);
    }
    let tail = occupied
        .into_iter()
        .filter_map(|(row_idx, columns)| {
            if row_idx >= rows.len() && !columns.is_empty() {
                Some((row_idx - rows.len(), columns))
            } else {
                None
            }
        })
        .collect();
    Some(RowScan {
        effective,
        metrics,
        total_cols,
        last_nonempty,
        tail,
    })
}

pub(crate) fn row_signature(row: &TableRow, effective_cols: usize) -> Option<RowSignature> {
    let parsed = parse_row(&row.raw)?;
    let mut colspans = Vec::new();
    let mut rowspans = Vec::new();
    let mut normalized_texts = Vec::new();
    let mut display_texts = Vec::new();
    for (index, cell) in parsed.cells.iter().enumerate() {
        let text = cell_text(&row.raw[cell.open_end..cell.content_end]);
        colspans.push(cell.colspan);
        rowspans.push(cell.rowspan);
        normalized_texts.push(full_to_half(&text).split_whitespace().collect::<String>());
        display_texts.push(full_to_half(text.trim()));
        let _ = index;
    }
    Some(RowSignature {
        effective_cols,
        colspans,
        rowspans,
        normalized_texts,
        display_texts,
    })
}

pub(crate) fn build_front_cache(
    rows: &[TableRow],
) -> Option<(Vec<RowSignature>, BTreeMap<usize, RowMetrics>)> {
    let limit = rows.len().min(6);
    let scan = scan_rows(&rows[..limit], &TailOccupied::new(), 0)?;
    let headers = (0..limit.min(5))
        .map(|index| row_signature(&rows[index], scan.effective[index]))
        .collect::<Option<Vec<_>>>()?;
    Some((headers, scan.metrics.into_iter().enumerate().collect()))
}

pub(crate) fn build_table_state(html: &str) -> Option<TableMergeState> {
    let document = TableDocument::parse(html)?;
    let rows = document
        .row_ranges
        .iter()
        .map(|(start, end)| TableRow {
            raw: document.source[*start..*end].into(),
            deleted: false,
        })
        .collect::<Vec<_>>();
    let scan = scan_rows(&rows, &TailOccupied::new(), 0)?;
    let (front_headers, front_metrics) = build_front_cache(&rows)?;
    Some(TableMergeState {
        document,
        rows,
        total_cols: scan.total_cols,
        front_headers,
        front_metrics,
        last_data: scan.last_nonempty,
        effective: scan.effective,
        tail: scan.tail,
    })
}

pub(crate) fn refresh_state(state: &mut TableMergeState) -> Option<()> {
    let scan = scan_rows(&state.rows, &TailOccupied::new(), 0)?;
    let (front_headers, front_metrics) = build_front_cache(&state.rows)?;
    state.total_cols = scan.total_cols;
    state.last_data = scan.last_nonempty;
    state.effective = scan.effective;
    state.tail = scan.tail;
    state.front_headers = front_headers;
    state.front_metrics = front_metrics;
    Some(())
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct CellSource(isize, usize);

pub(crate) fn visual_sources(
    rows: &[TableRow],
    target: usize,
    initial: &TailOccupied,
) -> Option<(BTreeMap<usize, CellSource>, usize)> {
    if target >= rows.len() {
        return None;
    }
    let mut occupied: BTreeMap<usize, BTreeMap<usize, CellSource>> = initial
        .iter()
        .map(|(row, columns)| {
            (
                *row,
                columns
                    .iter()
                    .map(|column| (*column, CellSource(-1, *column)))
                    .collect(),
            )
        })
        .collect();
    let mut total_cols = occupied
        .values()
        .flat_map(|columns| columns.keys())
        .max()
        .map_or(0, |column| column + 1);
    for (row_idx, row) in rows.iter().enumerate().take(target + 1) {
        let mut column = 0;
        let cells = parse_row(&row.raw)?.cells;
        for (cell_idx, cell) in cells.iter().enumerate() {
            while occupied
                .get(&row_idx)
                .is_some_and(|columns| columns.contains_key(&column))
            {
                column += 1;
            }
            let source = CellSource(row_idx as isize, cell_idx);
            for offset in 0..cell.rowspan {
                for target_column in column..column + cell.colspan {
                    occupied
                        .entry(row_idx + offset)
                        .or_default()
                        .insert(target_column, source);
                }
            }
            column += cell.colspan;
            total_cols = total_cols.max(column);
        }
    }
    Some((occupied.remove(&target).unwrap_or_default(), total_cols))
}

pub(crate) fn visual_mapping(
    rows: &[TableRow],
    target: usize,
    initial: &TailOccupied,
) -> Option<Vec<usize>> {
    let (occupied, _) = visual_sources(rows, target, initial)?;
    let cells = parse_row(&rows[target].raw)?.cells;
    let mut column = 0;
    let mut mapping = Vec::with_capacity(cells.len());
    for cell in cells {
        while occupied
            .get(&column)
            .is_some_and(|source| source.0 < target as isize)
        {
            column += 1;
        }
        mapping.push(column);
        column += cell.colspan;
    }
    Some(mapping)
}

pub(crate) fn rendered_segments(
    rows: &[TableRow],
    target: usize,
    initial: &TailOccupied,
) -> Option<usize> {
    let (occupied, total_cols) = visual_sources(rows, target, initial)?;
    let mut previous = None;
    let mut count = 0;
    for column in 0..total_cols {
        let source = occupied.get(&column).copied();
        if source != previous {
            if source.is_some() {
                count += 1;
            }
            previous = source;
        }
    }
    Some(count)
}

pub(crate) fn detect_table_headers(
    previous: &TableMergeState,
    current: &TableMergeState,
) -> Option<(usize, Vec<Vec<String>>)> {
    let limit = previous
        .front_headers
        .len()
        .min(current.front_headers.len())
        .min(5);
    let mut count = 0;
    let mut texts = Vec::new();
    for index in 0..limit {
        let left = &previous.front_headers[index];
        let right = &current.front_headers[index];
        if left.colspans.len() == right.colspans.len()
            && left.effective_cols == right.effective_cols
            && left.colspans == right.colspans
            && left.rowspans == right.rowspans
            && left.normalized_texts == right.normalized_texts
        {
            count += 1;
            texts.push(left.display_texts.clone());
        } else {
            break;
        }
    }
    if count > 0 {
        return Some((count, texts));
    }
    for index in 0..limit {
        let left = &previous.front_headers[index];
        let right = &current.front_headers[index];
        if left.normalized_texts == right.normalized_texts
            && rendered_segments(&previous.rows, index, &TailOccupied::new())?
                == rendered_segments(&current.rows, index, &TailOccupied::new())?
        {
            count += 1;
            texts.push(left.display_texts.clone());
        } else {
            break;
        }
    }
    Some((count, texts))
}

pub(crate) fn expand_header_rowspans(rows: &[TableRow], mut count: usize) -> Option<usize> {
    let mut index = 0;
    while index < count.min(rows.len()) {
        for cell in parse_row(&rows[index].raw)?.cells {
            count = count.max(index + cell.rowspan).min(rows.len());
        }
        index += 1;
    }
    Some(count)
}

pub(crate) fn rows_match(previous: &TableMergeState, current: &TableMergeState) -> Option<bool> {
    let last = previous.last_data.as_ref()?;
    let (header_count, _) = detect_table_headers(previous, current)?;
    let first = current
        .front_metrics
        .get(&expand_header_rowspans(&current.rows, header_count)?)?;
    Some(
        last.effective_cols == first.effective_cols
            || last.actual_cols == first.actual_cols
            || rendered_segments(&previous.rows, last.row_idx, &TailOccupied::new())?
                == rendered_segments(&current.rows, first.row_idx, &TailOccupied::new())?,
    )
}

pub(crate) fn compatible_tables(
    previous: &TableMergeState,
    current: &TableMergeState,
) -> Option<bool> {
    if previous.total_cols == current.total_cols {
        Some(true)
    } else {
        rows_match(previous, current)
    }
}
