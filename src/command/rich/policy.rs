use crate::command::Environment;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::command) struct Policy {
    pub(in crate::command) rich: bool,
    pub(in crate::command) color: bool,
}

impl Policy {
    pub(in crate::command) fn select(stderr_tty: bool, env: &Environment) -> Self {
        let term_dumb = env
            .os("TERM")
            .and_then(|value| value.into_string().ok())
            .is_some_and(|value| value == "dumb");
        let no_color = env.os("NO_COLOR").is_some_and(|value| !value.is_empty());
        Self {
            rich: stderr_tty && !term_dumb && env.os("CI").is_none(),
            color: !no_color,
        }
    }
}
