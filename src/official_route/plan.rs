use super::error::map;
use crate::{Limits, OfficialPdfOptions, VlmError, VlmResult, pdf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WindowPlanMode {
    Slot,
    FullCapFallback,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct PlannedWindow {
    pub(super) indexes: Vec<usize>,
    pub(super) bytes: usize,
    pub(super) mode: WindowPlanMode,
    /// Number of source page positions this window consumed, including pages skipped during
    /// planning (unrenderable or over the in-flight budget). `retain_window` advances the cursor
    /// past them so a skipped page is never re-planned by the next window.
    pub(super) consumed: usize,
}

pub(super) struct WindowState {
    pub(super) plan: PlannedWindow,
    pub(super) rendered: Vec<pdf::RenderedPage>,
    /// Render degradations for this window, surfaced as VlmWarning events during staging.
    pub(super) warnings: Vec<String>,
}

pub(super) enum PrefetchState {
    Rendered(WindowState),
    PendingFallback((PlannedWindow, Vec<String>)),
}

pub(super) fn split_image_slot_caps(full_cap: usize) -> (usize, usize) {
    let first = full_cap / 2;
    (first, full_cap - first)
}

pub(super) fn in_flight_image_limit(full_cap: usize, actual: usize) -> VlmError {
    VlmError::LimitExceeded {
        resource: "in-flight image bytes",
        limit: full_cap as u64,
        actual: actual as u64,
    }
}

pub(super) fn retain_window(cursor: &mut usize, window: &PlannedWindow) -> VlmResult<()> {
    *cursor = cursor
        .checked_add(window.consumed)
        .ok_or_else(|| in_flight_image_limit(usize::MAX, usize::MAX))?;
    Ok(())
}

pub(super) fn plan_window(
    indexes: &[usize],
    cursor: usize,
    processing_window_size: usize,
    slot_cap: usize,
    full_cap: usize,
    mut page_bytes: impl FnMut(usize) -> VlmResult<usize>,
) -> VlmResult<(PlannedWindow, Vec<String>)> {
    if processing_window_size == 0 || slot_cap == 0 || full_cap == 0 || slot_cap > full_cap {
        return Err(VlmError::InvalidConfig(
            "invalid official PDF options".into(),
        ));
    }
    if cursor >= indexes.len() {
        return Err(VlmError::InvalidInput(
            "window cursor is outside selected pages".into(),
        ));
    }

    let mut planned = Vec::new();
    let mut total = 0usize;
    let mut warnings = Vec::new();
    let mut first_error = None;
    let mut consumed = 0usize;
    for &index in indexes.iter().skip(cursor) {
        if planned.len() >= processing_window_size {
            break;
        }
        // A page whose byte estimate fails (invalid dimensions, viewport beyond u16) is skipped
        // with a warning instead of aborting the window; only an entirely skipped window errors.
        let bytes = match page_bytes(index) {
            Ok(bytes) => bytes,
            Err(error) => {
                consumed += 1;
                warnings.push(format!("page {index} skipped: {error}"));
                if first_error.is_none() {
                    first_error = Some(error);
                }
                continue;
            }
        };
        if bytes > full_cap {
            consumed += 1;
            warnings.push(format!(
                "page {index} skipped: page exceeds the in-flight image byte budget ({bytes} bytes)"
            ));
            if first_error.is_none() {
                first_error = Some(in_flight_image_limit(full_cap, bytes));
            }
            continue;
        }
        if planned.is_empty() && bytes > slot_cap {
            consumed += 1;
            return Ok((
                PlannedWindow {
                    indexes: vec![index],
                    bytes,
                    mode: WindowPlanMode::FullCapFallback,
                    consumed,
                },
                warnings,
            ));
        }
        let next_total = total
            .checked_add(bytes)
            .ok_or_else(|| in_flight_image_limit(full_cap, usize::MAX))?;
        if next_total > slot_cap {
            break;
        }
        consumed += 1;
        total = next_total;
        planned.push(index);
    }

    if planned.is_empty() {
        // Every page in this window was skipped: a hard error, never an empty placeholder
        // document masquerading as output.
        return Err(first_error.unwrap_or_else(|| in_flight_image_limit(full_cap, usize::MAX)));
    }
    Ok((
        PlannedWindow {
            indexes: planned,
            bytes: total,
            mode: WindowPlanMode::Slot,
            consumed,
        },
        warnings,
    ))
}

pub(super) fn plan_route_window(
    parsed: &pdf::ParsedPdf,
    indexes: &[usize],
    cursor: usize,
    options: &OfficialPdfOptions,
    render_limits: &Limits,
) -> VlmResult<(PlannedWindow, Vec<String>)> {
    plan_window(
        indexes,
        cursor,
        options.processing_window_size,
        options.max_in_flight_image_bytes,
        options.max_in_flight_image_bytes,
        |index| pdf::page_image_bytes(parsed, index, render_limits).map_err(map),
    )
}

pub(super) fn plan_route_window_in_slot(
    parsed: &pdf::ParsedPdf,
    indexes: &[usize],
    cursor: usize,
    options: &OfficialPdfOptions,
    render_limits: &Limits,
    slot_cap: usize,
) -> VlmResult<(PlannedWindow, Vec<String>)> {
    plan_window(
        indexes,
        cursor,
        options.processing_window_size,
        slot_cap,
        options.max_in_flight_image_bytes,
        |index| pdf::page_image_bytes(parsed, index, render_limits).map_err(map),
    )
}
