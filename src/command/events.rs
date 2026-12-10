use crate::{ProgressCallback, ProgressEvent};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct DocumentId(pub(crate) usize);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct ApiTaskId(pub(crate) usize);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum CommandScope {
    Document(DocumentId),
    ApiTask(ApiTaskId),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CommandEvent {
    RunPlanned {
        documents: usize,
        api_tasks: usize,
    },
    Progress {
        scope: CommandScope,
        event: ProgressEvent,
    },
    RunCompleted,
    RunFailed {
        message: String,
    },
}

pub(crate) type CommandCallback = Arc<dyn Fn(CommandEvent) + Send + Sync + 'static>;

pub(crate) fn emit_command(callback: &Option<CommandCallback>, event: CommandEvent) {
    if let Some(callback) = callback {
        let _ = catch_unwind(AssertUnwindSafe(|| callback(event)));
    }
}

pub(crate) fn scoped_progress(
    callback: Option<CommandCallback>,
    scope: CommandScope,
) -> ProgressCallback {
    Arc::new(move |event| emit_command(&callback, CommandEvent::Progress { scope, event }))
}
