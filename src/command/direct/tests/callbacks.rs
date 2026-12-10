use super::*;

#[test]
fn direct_callbacks_ignore_panics() {
    emit_event(
        &Some(Arc::new(|_| panic!("event callback"))),
        ProgressEvent::DocumentStarted {
            document: "doc".into(),
        },
    );
    emit_warning(
        &Some(Arc::new(|_, _| panic!("warning callback"))),
        "source",
        "message",
    );
    crate::command::emit_command(
        &Some(Arc::new(|_| panic!("command callback"))),
        crate::command::CommandEvent::RunCompleted,
    );
}

#[test]
fn cleanup_failure_warning_is_generic_and_emitted_once() {
    use std::sync::Mutex;

    let warnings = Arc::new(Mutex::new(Vec::new()));
    let callback = {
        let warnings = Arc::clone(&warnings);
        Arc::new(move |source: &str, message: &str| {
            warnings
                .lock()
                .unwrap()
                .push((source.to_owned(), message.to_owned()))
        }) as WarningCallback
    };
    cleanup_warning_callback(&Some(callback)).unwrap()();
    assert_eq!(
        *warnings.lock().unwrap(),
        vec![(
            "official output cleanup".into(),
            "published output cleanup failed".into()
        )]
    );
}

#[test]
fn document_callbacks_keep_page_events_on_their_stable_scope() {
    use crate::command::{CommandEvent, CommandScope, DocumentId};
    use std::sync::Mutex;

    let commands = Arc::new(Mutex::new(Vec::new()));
    let callback = {
        let commands = Arc::clone(&commands);
        Arc::new(move |event| commands.lock().unwrap().push(event))
            as crate::command::CommandCallback
    };
    let first = document_events(&Some(callback.clone()), &None, 1).unwrap();
    let second = document_events(&Some(callback), &None, 2).unwrap();
    first(ProgressEvent::DocumentStarted {
        document: "a".into(),
    });
    first(ProgressEvent::DocumentPageCompleted {
        document: "a".into(),
        page_index: 0,
        completed: 1,
        total: 1,
    });
    second(ProgressEvent::DocumentStarted {
        document: "b".into(),
    });
    let events = commands.lock().unwrap();
    assert!(matches!(
        events[0],
        CommandEvent::Progress {
            scope: CommandScope::Document(DocumentId(1)),
            ..
        }
    ));
    assert!(matches!(
        events[1],
        CommandEvent::Progress {
            scope: CommandScope::Document(DocumentId(1)),
            event: ProgressEvent::DocumentPageCompleted { .. }
        }
    ));
    assert!(matches!(
        events[2],
        CommandEvent::Progress {
            scope: CommandScope::Document(DocumentId(2)),
            ..
        }
    ));
}
