use super::renderer::State;
use super::styles::{overall_style, print_status};

pub(super) fn plan_overview(state: &State) {
    if !state.show_progress {
        return;
    }
    let total = state.planned_documents.saturating_add(state.planned_tasks);
    if total == 0 {
        state.overview.set_message("No parsing work planned");
        return;
    }
    state.overview.disable_steady_tick();
    state.overview.set_style(overall_style(state.color));
    state.overview.set_length(total as u64);
    state
        .overview
        .set_prefix(match (state.planned_documents, state.planned_tasks) {
            (documents, 0) => format!(
                "MinerU · {documents} doc{}",
                if documents == 1 { "" } else { "s" }
            ),
            (0, tasks) => format!("MinerU · {tasks} task{}", if tasks == 1 { "" } else { "s" }),
            _ => format!("MinerU · {total} items"),
        });
}

pub(super) fn update_overview(state: &State) {
    if !state.show_progress {
        return;
    }
    let total = state.planned_documents.saturating_add(state.planned_tasks);
    if total == 0 {
        return;
    }
    state
        .overview
        .set_position(state.completed.saturating_add(state.failed).min(total) as u64);
}

pub(super) fn finish(state: &mut State, success: bool, visible: bool) {
    if state.finished {
        return;
    }
    cleanup_active(state);
    clear_overview(state);
    let _ = state.multi.clear();
    if visible {
        print_status(
            state,
            if success {
                "✓ Parsing complete"
            } else {
                "✗ Parsing failed"
            },
            if success { "1;32" } else { "1;31" },
            &format!(
                "{} completed · {} failed · {} warning{}",
                state.completed,
                state.failed,
                state.warnings,
                if state.warnings == 1 { "" } else { "s" }
            ),
        );
    }
    state.finished = true;
}

pub(super) fn cleanup(state: &mut State) {
    if state.finished {
        return;
    }
    cleanup_active(state);
    clear_overview(state);
    let _ = state.multi.clear();
    state.finished = true;
}

fn cleanup_active(state: &mut State) {
    for (_, bar) in std::mem::take(&mut state.active) {
        bar.disable_steady_tick();
        bar.finish_and_clear();
        state.multi.remove(&bar);
    }
    if let Some(activity) = state.activity.take() {
        activity.finish_and_clear();
        state.multi.remove(&activity);
    }
}

fn clear_overview(state: &State) {
    if state.show_progress {
        state.overview.disable_steady_tick();
        state.overview.finish_and_clear();
        state.multi.remove(&state.overview);
    }
}
