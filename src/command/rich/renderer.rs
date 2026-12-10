use super::progress::handle_progress;
use super::status::{cleanup, finish, plan_overview, update_overview};
use super::styles::{clean, print_status, spinner_style, update_activity};
use crate::command::direct::WarningCallback;
use crate::command::{CommandCallback, CommandEvent, CommandScope, RunClock, plain};
use indicatif::{MultiProgress, ProgressBar, ProgressDrawTarget};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Terminal {
    Completed,
    Failed,
}

#[derive(Clone, Copy)]
pub(super) enum Activity {
    Completed,
    Warning,
    Failed,
}

pub(in crate::command) struct Renderer {
    state: Mutex<State>,
    level: plain::LogLevel,
}

pub(super) struct State {
    pub(super) multi: MultiProgress,
    pub(super) overview: ProgressBar,
    pub(super) active: BTreeMap<CommandScope, ProgressBar>,
    pub(super) activity: Option<ProgressBar>,
    pub(super) terminal: BTreeMap<CommandScope, Terminal>,
    pub(super) planned_documents: usize,
    pub(super) planned_tasks: usize,
    pub(super) completed: usize,
    pub(super) failed: usize,
    pub(super) warnings: usize,
    pub(super) finished: bool,
    pub(super) color: bool,
    pub(super) steady: bool,
    pub(super) show_progress: bool,
    pub(super) clock: RunClock,
}

impl Renderer {
    pub(in crate::command) fn stderr(level: plain::LogLevel, color: bool) -> Arc<Self> {
        Self::new(ProgressDrawTarget::stderr_with_hz(20), level, color, true)
    }

    pub(super) fn new(
        target: ProgressDrawTarget,
        level: plain::LogLevel,
        color: bool,
        steady: bool,
    ) -> Arc<Self> {
        let multi = MultiProgress::with_draw_target(target);
        let show_progress = level.admits(plain::Severity::Info);
        let overview = if show_progress {
            let overview = multi.add(ProgressBar::new_spinner());
            overview.set_style(spinner_style(color));
            overview.set_prefix("MinerU");
            overview.set_message("Preparing parsing plan");
            if steady {
                overview.enable_steady_tick(Duration::from_millis(100));
            }
            overview
        } else {
            ProgressBar::hidden()
        };
        Arc::new(Self {
            state: Mutex::new(State {
                multi,
                overview,
                active: BTreeMap::new(),
                activity: None,
                terminal: BTreeMap::new(),
                planned_documents: 0,
                planned_tasks: 0,
                completed: 0,
                failed: 0,
                warnings: 0,
                finished: false,
                color,
                steady,
                show_progress,
                clock: RunClock::start(),
            }),
            level,
        })
    }

    pub(in crate::command) fn callback(self: &Arc<Self>) -> CommandCallback {
        let renderer = Arc::clone(self);
        Arc::new(move |event| renderer.handle(event))
    }

    pub(in crate::command) fn warning_callback(self: &Arc<Self>) -> WarningCallback {
        let renderer = Arc::clone(self);
        Arc::new(move |source, message| renderer.warning(source, message))
    }

    pub(super) fn handle(&self, event: CommandEvent) {
        let mut state = self.lock();
        if state.finished {
            return;
        }
        match event {
            CommandEvent::RunPlanned {
                documents,
                api_tasks,
            } => {
                state.planned_documents = documents;
                state.planned_tasks = api_tasks;
                plan_overview(&state);
                update_overview(&state);
            }
            CommandEvent::Progress { scope, event } => {
                let visible = self.level.admits(plain::event_severity(&event));
                handle_progress(&mut state, scope, event, visible);
            }
            CommandEvent::RunCompleted => {
                finish(&mut state, true, self.level.admits(plain::Severity::Info))
            }
            CommandEvent::RunFailed { .. } => {
                finish(&mut state, false, self.level.admits(plain::Severity::Error))
            }
        }
    }

    pub(super) fn warning(&self, source: &str, message: &str) {
        if !self.level.admits(plain::Severity::Warning) {
            return;
        }
        let mut state = self.lock();
        if state.finished {
            return;
        }
        state.warnings = state.warnings.saturating_add(1);
        print_status(
            &state,
            "! Warning",
            "1;33",
            &format!("{} · {}", clean(source), clean(message)),
        );
        update_activity(&mut state, Activity::Warning, &clean(source));
        update_overview(&state);
    }

    pub(in crate::command) fn fail(&self, message: &str) {
        if !self.level.admits(plain::Severity::Error) {
            return;
        }
        let state = self.lock();
        if !state.finished {
            print_status(&state, "✗ Failed", "1;31", &clean(message));
        }
    }

    pub(in crate::command) fn finish(&self) {
        let mut state = self.lock();
        cleanup(&mut state);
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        let state = self
            .state
            .get_mut()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cleanup(state);
    }
}
