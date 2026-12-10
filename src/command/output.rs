use super::{CommandCallback, direct, plain, rich};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// Run-relative elapsed clock shared by the plain and rich stderr renderers.
/// The stamp mirrors indicatif's `{elapsed_precise}` rendering (`HH:MM:SS`,
/// days-prefixed past 24h) so plain lines and rich bars stay consistent.
pub(crate) struct RunClock(Instant);

impl RunClock {
    pub(crate) fn start() -> Self {
        Self(Instant::now())
    }

    /// ANSI-free elapsed stamp since run start, e.g. `[+00:00:05]`.
    pub(crate) fn stamp(&self) -> String {
        format!("[+{}]", Self::render(self.0.elapsed()))
    }

    pub(super) fn render(elapsed: Duration) -> String {
        let mut t = elapsed.as_secs();
        let seconds = t % 60;
        t /= 60;
        let minutes = t % 60;
        t /= 60;
        let hours = t % 24;
        t /= 24;
        if t > 0 {
            format!("{t}d {hours:02}:{minutes:02}:{seconds:02}")
        } else {
            format!("{hours:02}:{minutes:02}:{seconds:02}")
        }
    }
}

pub(super) enum CliOutput {
    Plain(Arc<plain::EventSink<std::io::Stderr>>),
    Rich(Arc<rich::Renderer>),
}

impl CliOutput {
    pub(super) fn new(level: plain::LogLevel, policy: rich::Policy) -> Self {
        if policy.rich {
            Self::Rich(rich::Renderer::stderr(level, policy.color))
        } else {
            Self::Plain(Arc::new(plain::EventSink::with_elapsed(
                std::io::stderr(),
                false,
                level,
            )))
        }
    }

    pub(super) fn command_callback(&self) -> CommandCallback {
        match self {
            Self::Plain(sink) => sink.command_callback(),
            Self::Rich(renderer) => renderer.callback(),
        }
    }

    pub(super) fn warning_callback(&self) -> direct::WarningCallback {
        match self {
            Self::Plain(sink) => sink.warning_callback(),
            Self::Rich(renderer) => renderer.warning_callback(),
        }
    }

    pub(super) fn fail(&self, message: &str) {
        match self {
            Self::Plain(sink) => sink.fail(message),
            Self::Rich(renderer) => renderer.fail(message),
        }
    }

    pub(super) fn finish(&self) {
        match self {
            Self::Plain(sink) => sink.finish(),
            Self::Rich(renderer) => renderer.finish(),
        }
    }
}
