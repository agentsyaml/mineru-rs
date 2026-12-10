use super::renderer::{Activity, State, Terminal};
use super::status::update_overview;
use super::styles::{bar_style, clean, print_status, scope_kind, spinner_style, update_activity};
use crate::ProgressEvent;
use crate::command::CommandScope;
use indicatif::ProgressBar;
use std::time::Duration;

pub(super) fn handle_progress(
    state: &mut State,
    scope: CommandScope,
    event: ProgressEvent,
    visible: bool,
) {
    if state.terminal.contains_key(&scope) {
        return;
    }
    match event {
        ProgressEvent::DocumentCompleted { document } => {
            terminal(state, scope, Terminal::Completed, &document, None);
        }
        ProgressEvent::ApiCompleted { label } => {
            terminal(state, scope, Terminal::Completed, &label, None);
        }
        ProgressEvent::DocumentFailed { document, message } => {
            terminal(
                state,
                scope,
                Terminal::Failed,
                &document,
                visible.then_some(message.as_str()),
            );
        }
        ProgressEvent::ApiFailed { label, message } => {
            terminal(
                state,
                scope,
                Terminal::Failed,
                &label,
                visible.then_some(message.as_str()),
            );
        }
        ProgressEvent::OfficeWarning { document, message } => {
            if !visible {
                return;
            }
            state.warnings = state.warnings.saturating_add(1);
            print_status(
                state,
                "! Warning",
                "1;33",
                &format!("{} · {}", clean(&document), clean(&message)),
            );
            update_activity(state, Activity::Warning, &clean(&document));
            if state.show_progress {
                update_item(state, scope, &document, "warning", None);
            }
            update_overview(state);
        }
        ProgressEvent::VlmWarning { message } => {
            if !visible {
                return;
            }
            state.warnings = state.warnings.saturating_add(1);
            print_status(state, "! Warning", "1;33", &clean(&message));
            update_activity(state, Activity::Warning, &clean(&message));
            update_overview(state);
        }
        ProgressEvent::ApiWarning { label, message } => {
            if !visible {
                return;
            }
            state.warnings = state.warnings.saturating_add(1);
            print_status(
                state,
                "! Warning",
                "1;33",
                &format!("{} · {}", clean(&label), clean(&message)),
            );
            update_activity(state, Activity::Warning, &clean(&label));
            if state.show_progress {
                update_item(state, scope, &label, "warning", None);
            }
            update_overview(state);
        }
        ProgressEvent::DocumentStarted { document } => {
            if visible {
                update_item(state, scope, &document, "starting", None)
            }
        }
        ProgressEvent::DocumentPrepared { document } => {
            if visible {
                update_item(state, scope, &document, "prepared · parsing", None)
            }
        }
        ProgressEvent::DocumentPageCompleted {
            document,
            completed,
            total,
            ..
        } => {
            if visible {
                update_item(
                    state,
                    scope,
                    &document,
                    "parsing pages",
                    Some((completed, total)),
                )
            }
        }
        ProgressEvent::ApiSubmitted { label } => {
            if visible {
                update_item(state, scope, &label, "submitted", None)
            }
        }
        ProgressEvent::ApiPending {
            label,
            queued_ahead,
        } => {
            if visible {
                let stage = match queued_ahead {
                    Some(count) => format!("waiting · {count} ahead"),
                    None => "waiting".into(),
                };
                update_item(state, scope, &label, &stage, None)
            }
        }
        ProgressEvent::ApiProcessing { label } => {
            if visible {
                update_item(state, scope, &label, "processing", None)
            }
        }
        ProgressEvent::ApiDownloading { label } => {
            if visible {
                update_item(state, scope, &label, "downloading results", None)
            }
        }
        ProgressEvent::ApiExtracting { label } => {
            if visible {
                update_item(state, scope, &label, "extracting output", None)
            }
        }
        _ => {}
    }
}

fn update_item(
    state: &mut State,
    scope: CommandScope,
    label: &str,
    stage: &str,
    pages: Option<(usize, usize)>,
) {
    if !state.active.contains_key(&scope) {
        let position = 1 + state
            .active
            .keys()
            .filter(|existing| **existing < scope)
            .count();
        let bar = state.multi.insert(position, ProgressBar::new_spinner());
        bar.set_style(spinner_style(state.color));
        bar.set_prefix(scope_kind(scope));
        if state.steady {
            bar.enable_steady_tick(Duration::from_millis(100));
        }
        state.active.insert(scope, bar);
    }
    let bar = state.active.get(&scope).expect("active item inserted");
    if let Some((completed, total)) = pages {
        bar.set_style(bar_style(state.color));
        bar.set_prefix(clean(label));
        bar.set_length(total as u64);
        bar.set_position(completed.min(total) as u64);
    }
    bar.set_message(format!("{} · {stage}", clean(label)));
}

fn terminal(
    state: &mut State,
    scope: CommandScope,
    result: Terminal,
    label: &str,
    message: Option<&str>,
) {
    if state.terminal.contains_key(&scope) {
        return;
    }
    state.terminal.insert(scope, result);
    if let Some(bar) = state.active.remove(&scope) {
        bar.disable_steady_tick();
        bar.finish_and_clear();
        state.multi.remove(&bar);
    }
    match result {
        Terminal::Completed => {
            state.completed = state.completed.saturating_add(1);
            print_status(
                state,
                "✓ Completed",
                "1;32",
                &format!("{} · {}", scope_kind(scope), clean(label)),
            );
            update_activity(
                state,
                Activity::Completed,
                &format!("{} · {}", scope_kind(scope), clean(label)),
            );
        }
        Terminal::Failed => {
            state.failed = state.failed.saturating_add(1);
            if let Some(message) = message {
                print_status(
                    state,
                    "✗ Failed",
                    "1;31",
                    &format!("{} · {}", clean(label), clean(message)),
                );
            }
            update_activity(
                state,
                Activity::Failed,
                &format!("{} · {}", scope_kind(scope), clean(label)),
            );
        }
    }
    update_overview(state);
}
