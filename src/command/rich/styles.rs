use super::renderer::{Activity, State};
use crate::command::CommandScope;
use crate::sanitize_event_text;
use indicatif::{ProgressBar, ProgressStyle};

const TEXT_CAP: usize = 512;

pub(super) fn spinner_style(color: bool) -> ProgressStyle {
    ProgressStyle::with_template(if color {
        "{spinner:.cyan} {prefix:.bold}  {elapsed_precise}  {wide_msg}"
    } else {
        "{spinner} {prefix}  {elapsed_precise}  {wide_msg}"
    })
    .unwrap()
    .tick_chars("⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏")
}

pub(super) fn bar_style(color: bool) -> ProgressStyle {
    ProgressStyle::with_template(if color {
        "{prefix:.bold}  [{wide_bar:.cyan/blue}] {pos}/{len} {percent:>3}%"
    } else {
        "{prefix}  [{wide_bar}] {pos}/{len} {percent:>3}%"
    })
    .unwrap()
    .progress_chars("█▓░")
}

pub(super) fn overall_style(color: bool) -> ProgressStyle {
    ProgressStyle::with_template(if color {
        "{prefix:.bold.cyan} {wide_bar:.cyan/blue} {pos}/{len} {percent:>3}%"
    } else {
        "{prefix} {wide_bar} {pos}/{len} {percent:>3}%"
    })
    .unwrap()
    .progress_chars("━╸─")
}

pub(super) fn scope_kind(scope: CommandScope) -> &'static str {
    match scope {
        CommandScope::Document(_) => "Document",
        CommandScope::ApiTask(_) => "API",
    }
}

pub(super) fn update_activity(state: &mut State, activity: Activity, message: &str) {
    if !state.show_progress {
        return;
    }
    let bar = state.activity.get_or_insert_with(|| {
        let bar = state.multi.add(ProgressBar::new(0));
        bar.set_style(activity_style(activity, state.color));
        bar
    });
    bar.set_style(activity_style(activity, state.color));
    bar.set_prefix(match activity {
        Activity::Completed => "✓ Completed",
        Activity::Warning => "! Warning",
        Activity::Failed => "✗ Failed",
    });
    bar.set_message(message.to_owned());
}

fn activity_style(activity: Activity, color: bool) -> ProgressStyle {
    let template = match (activity, color) {
        (Activity::Completed, true) => "  {prefix:.bold.green}  {wide_msg}",
        (Activity::Warning, true) => "  {prefix:.bold.yellow}  {wide_msg}",
        (Activity::Failed, true) => "  {prefix:.bold.red}  {wide_msg}",
        _ => "  {prefix}  {wide_msg}",
    };
    ProgressStyle::with_template(template).unwrap()
}

pub(super) fn print_status(state: &State, status: &str, ansi: &str, message: &str) {
    let status = if state.color {
        format!("\x1b[{ansi}m{status}\x1b[0m")
    } else {
        status.to_owned()
    };
    let _ = state
        .multi
        .println(format!("{} {status}  {message}", state.clock.stamp()));
}

pub(super) fn clean(value: &str) -> String {
    sanitize_event_text(value, TEXT_CAP)
}
