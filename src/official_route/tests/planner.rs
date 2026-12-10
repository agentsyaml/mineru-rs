use super::*;

#[test]
fn window_planner_preserves_order_count_bound_and_byte_sum() {
    let (window, warnings) = plan_window(&[7, 3, 9], 0, 2, 16, 16, |index| {
        Ok(match index {
            7 => 4,
            3 => 5,
            9 => 6,
            _ => unreachable!(),
        })
    })
    .expect("window");
    assert!(warnings.is_empty());

    assert_eq!(window.indexes, vec![7, 3]);
    assert_eq!(window.bytes, 9);
    assert_eq!(window.mode, WindowPlanMode::Slot);
    assert_eq!(window.consumed, 2);
}

#[test]
fn window_planner_admits_slot_boundary_and_stops_before_next_page() {
    let (window, warnings) =
        plan_window(&[0, 1, 2], 0, 3, 10, 10, |index| Ok([7, 3, 1][index])).expect("window");
    assert!(warnings.is_empty());
    assert_eq!(window.indexes, vec![0, 1]);
    assert_eq!(window.bytes, 10);

    let (next, warnings) =
        plan_window(&[0, 1, 2], 2, 3, 10, 10, |index| Ok([7, 3, 1][index])).expect("next window");
    assert!(warnings.is_empty());
    assert_eq!(next.indexes, vec![2]);
    assert_eq!(next.bytes, 1);
}

#[test]
fn window_planner_uses_single_page_full_cap_fallback_then_resumes() {
    let (window, warnings) =
        plan_window(&[4, 5], 0, 2, 5, 10, |index| Ok([6, 2][index - 4])).expect("fallback window");
    assert!(warnings.is_empty());
    assert_eq!(window.indexes, vec![4]);
    assert_eq!(window.bytes, 6);
    assert_eq!(window.mode, WindowPlanMode::FullCapFallback);

    let (next, warnings) =
        plan_window(&[4, 5], 1, 2, 5, 10, |index| Ok([6, 2][index - 4])).expect("resumed window");
    assert!(warnings.is_empty());
    assert_eq!(next.indexes, vec![5]);
    assert_eq!(next.bytes, 2);
    assert_eq!(next.mode, WindowPlanMode::Slot);
}

#[test]
fn window_planner_skips_full_cap_pages_with_warning() {
    let mut looked_up = Vec::new();
    let (window, warnings) = plan_window(&[12, 13], 0, 2, 5, 10, |index| {
        looked_up.push(index);
        Ok(if index == 12 { 11 } else { 3 })
    })
    .expect("a page over the full cap is skipped, not fatal");

    assert_eq!(looked_up, vec![12, 13]);
    assert_eq!(window.indexes, vec![13]);
    assert_eq!(window.bytes, 3);
    assert_eq!(window.mode, WindowPlanMode::Slot);
    assert_eq!(window.consumed, 2);
    assert_eq!(
        warnings,
        vec!["page 12 skipped: page exceeds the in-flight image byte budget (11 bytes)".to_owned()]
    );
}

#[test]
fn window_planner_skips_pages_whose_byte_estimate_fails_with_warning() {
    let (window, warnings) = plan_window(&[0, 1, 2], 0, 3, 16, 16, |index| {
        if index == 1 {
            Err(crate::VlmError::Pdf("page 1 has invalid dimensions".into()))
        } else {
            Ok(match index {
                0 => 4,
                2 => 6,
                _ => unreachable!(),
            })
        }
    })
    .expect("an unrenderable page is skipped, not fatal");

    assert_eq!(window.indexes, vec![0, 2]);
    assert_eq!(window.bytes, 10);
    assert_eq!(window.mode, WindowPlanMode::Slot);
    assert_eq!(window.consumed, 3);
    assert_eq!(
        warnings,
        vec!["page 1 skipped: PDF error: page 1 has invalid dimensions".to_owned()]
    );
}

#[test]
fn window_planner_hard_errors_when_every_page_is_skipped() {
    let error = plan_window(&[0, 1], 0, 2, 16, 16, |_| {
        Err(crate::VlmError::Pdf("unrenderable page".into()))
    })
    .expect_err("an all-skipped window must stay a hard error");

    assert!(matches!(
        error,
        crate::VlmError::Pdf(message) if message == "unrenderable page"
    ));
}

#[test]
fn image_slot_caps_split_odd_and_tiny_full_caps_without_overflow() {
    assert_eq!(split_image_slot_caps(1), (0, 1));
    let (first, second) = split_image_slot_caps(11);
    assert_eq!((first, second), (5, 6));
    assert_eq!(first + second, 11);
    let (first, second) = split_image_slot_caps(usize::MAX);
    assert_eq!(first, usize::MAX / 2);
    assert_eq!(second, usize::MAX - first);
    assert_eq!(first.checked_add(second), Some(usize::MAX));
}

#[test]
fn window_planner_rejects_overflowing_hostile_byte_estimates() {
    let error = plan_window(&[0, 1], 0, 2, usize::MAX, usize::MAX, |index| {
        Ok(if index == 0 { usize::MAX } else { 1 })
    })
    .expect_err("overflow must not wrap into an empty or undercounted window");

    assert!(matches!(
        error,
        crate::VlmError::LimitExceeded {
            resource: "in-flight image bytes",
            limit,
            actual: u64::MAX,
        } if limit == usize::MAX as u64
    ));
}

#[test]
fn window_ownership_three_window_trace_advances_cursor_once_per_acceptance() {
    let indexes = [0, 1, 2, 3, 4, 5];
    let mut cursor = 0;
    let mut trace = Vec::new();

    let (current, _) = plan_window(&indexes, cursor, 2, 2, 4, |_| Ok(1)).expect("current");
    retain_window(&mut cursor, &current).expect("retain current");
    trace.extend(current.indexes.iter().copied());

    let (prefetch, _) = plan_window(&indexes, cursor, 2, 2, 4, |_| Ok(1)).expect("prefetch");
    retain_window(&mut cursor, &prefetch).expect("retain prefetch");
    trace.extend(prefetch.indexes.iter().copied());
    let cursor_after_prefetch = cursor;
    let promoted = prefetch; // Promotion moves ownership; it never changes the cursor.
    assert_eq!(cursor, cursor_after_prefetch);

    let (next, _) = plan_window(&indexes, cursor, 2, 2, 4, |_| Ok(1)).expect("next");
    retain_window(&mut cursor, &next).expect("retain next");
    trace.extend(next.indexes.iter().copied());

    assert_eq!(promoted.indexes, vec![2, 3]);
    assert_eq!(trace, indexes);
    assert_eq!(cursor, indexes.len());
}

#[test]
fn last_prefetched_window_is_promoted_without_extra_planning() {
    let indexes = [0, 1, 2, 3];
    let mut cursor = 0;
    let (current, _) = plan_window(&indexes, cursor, 2, 2, 4, |_| Ok(1)).expect("current");
    retain_window(&mut cursor, &current).expect("retain current");
    let (prefetch, _) = plan_window(&indexes, cursor, 2, 2, 4, |_| Ok(1)).expect("prefetch");
    retain_window(&mut cursor, &prefetch).expect("retain prefetch");

    let promoted = prefetch;
    assert_eq!(current.indexes, vec![0, 1]);
    assert_eq!(promoted.indexes, vec![2, 3]);
    assert_eq!(cursor, indexes.len());
}

#[test]
fn fallback_ownership_is_sequential_then_slot_a_resumes() {
    let indexes = [0, 1, 2, 3];
    let bytes = [2, 6, 2, 2];
    let mut cursor = 0;
    let (current, _) =
        plan_window(&indexes, cursor, 2, 5, 10, |index| Ok(bytes[index])).expect("current slot");
    retain_window(&mut cursor, &current).expect("retain current");
    let (fallback, _) =
        plan_window(&indexes, cursor, 2, 5, 10, |index| Ok(bytes[index])).expect("fallback");
    retain_window(&mut cursor, &fallback).expect("retain fallback");
    let cursor_after_fallback = cursor;
    let promoted = fallback;
    assert_eq!(cursor, cursor_after_fallback);

    let (resumed, _) =
        plan_window(&indexes, cursor, 2, 5, 10, |index| Ok(bytes[index])).expect("resumed slot A");
    assert_eq!(current.indexes, vec![0]);
    assert_eq!(promoted.mode, WindowPlanMode::FullCapFallback);
    assert_eq!(promoted.indexes, vec![1]);
    assert_eq!(resumed.indexes, vec![2, 3]);
}

#[test]
fn effective_render_workers_uses_selected_page_total_cpu_and_configured_caps() {
    // No arbitrary 3-worker or /30 page ceiling: only CPU, configured, and page capacities.
    assert_eq!(effective_render_workers(8, 8, 29), 8);
    assert_eq!(effective_render_workers(8, 8, 30), 8);
    assert_eq!(effective_render_workers(8, 8, 59), 8);
    assert_eq!(effective_render_workers(8, 8, 60), 8);
    assert_eq!(effective_render_workers(8, 8, 89), 8);
    assert_eq!(effective_render_workers(8, 8, 90), 8);
    assert_eq!(effective_render_workers(1, 8, 90), 1);
    assert_eq!(effective_render_workers(8, 1, 90), 1);
    assert_eq!(effective_render_workers(8, 99, 90), 8);
    assert_eq!(effective_render_workers(16, 16, 100), 16);
    assert_eq!(effective_render_workers(64, 64, 200), 64);
    assert_eq!(effective_render_workers(64, 64, 3), 3);
}

#[test]
fn page_concurrency_obeys_window_bound_and_rejects_unrepresentable() {
    assert_eq!(effective_page_concurrency(4, 2), 2);
    // HTTP concurrency no longer participates: a low http cap does not clamp the page cap.
    assert_eq!(effective_page_concurrency(4, 8), 4);
    assert_eq!(effective_page_concurrency(16, 8), 8);
    assert_eq!(effective_page_concurrency(16, 3), 3);
    // Values above the removed 1..=8 ceiling flow through and meet actual capacities.
    assert_eq!(effective_page_concurrency(64, 64), 64);
    // No silent clamp: the pure derivation is min(...), and the tokio-capacity guard lives
    // in `OfficialPageConcurrency::new`, where explicit values fail.
    assert_eq!(
        effective_page_concurrency(usize::MAX, usize::MAX),
        usize::MAX
    );
    assert!(OfficialPageConcurrency::new(usize::MAX, usize::MAX).is_err());
    assert!(OfficialPageConcurrency::new(Semaphore::MAX_PERMITS, usize::MAX).is_ok());
}
