use super::Policy;
use super::renderer::Renderer;
use crate::ProgressEvent;
use crate::command::{ApiTaskId, CommandEvent, CommandScope, DocumentId, plain};
use indicatif::{ProgressDrawTarget, TermLike};
use std::{
    ffi::OsString,
    fmt, io,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Screen {
    lines: Vec<String>,
    cursor: usize,
    history: Vec<String>,
    max_rows: usize,
    clears: usize,
}

#[derive(Clone)]
struct TestTerm(Arc<Mutex<Screen>>, u16);

impl Default for TestTerm {
    fn default() -> Self {
        Self(Arc::default(), 32)
    }
}

impl fmt::Debug for TestTerm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("TestTerm")
    }
}

impl TestTerm {
    fn with_width(width: u16) -> Self {
        Self(Arc::default(), width)
    }

    fn update(screen: &mut Screen) {
        screen.max_rows = screen
            .max_rows
            .max(screen.lines.iter().filter(|line| !line.is_empty()).count());
    }

    fn text(&self) -> String {
        let screen = self.0.lock().unwrap();
        screen
            .history
            .iter()
            .chain(screen.lines.iter())
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl TermLike for TestTerm {
    fn width(&self) -> u16 {
        self.1
    }

    fn height(&self) -> u16 {
        8
    }

    fn move_cursor_up(&self, n: usize) -> io::Result<()> {
        let mut screen = self.0.lock().unwrap();
        screen.cursor = screen.cursor.saturating_sub(n);
        Ok(())
    }

    fn move_cursor_down(&self, n: usize) -> io::Result<()> {
        let mut screen = self.0.lock().unwrap();
        screen.cursor = screen.cursor.saturating_add(n);
        Ok(())
    }

    fn move_cursor_right(&self, _n: usize) -> io::Result<()> {
        Ok(())
    }

    fn move_cursor_left(&self, _n: usize) -> io::Result<()> {
        Ok(())
    }

    fn write_line(&self, value: &str) -> io::Result<()> {
        let mut screen = self.0.lock().unwrap();
        let cursor = screen.cursor;
        if screen.lines.len() <= cursor {
            screen.lines.resize(cursor + 1, String::new());
        }
        screen.lines[cursor].push_str(value);
        screen.history.push(value.to_owned());
        screen.cursor += 1;
        Self::update(&mut screen);
        Ok(())
    }

    fn write_str(&self, value: &str) -> io::Result<()> {
        let mut screen = self.0.lock().unwrap();
        let cursor = screen.cursor;
        if screen.lines.len() <= cursor {
            screen.lines.resize(cursor + 1, String::new());
        }
        screen.lines[cursor].push_str(value);
        screen.history.push(value.to_owned());
        Self::update(&mut screen);
        Ok(())
    }

    fn clear_line(&self) -> io::Result<()> {
        let mut screen = self.0.lock().unwrap();
        let cursor = screen.cursor;
        if screen.lines.len() <= cursor {
            screen.lines.resize(cursor + 1, String::new());
        }
        screen.lines[cursor].clear();
        screen.clears += 1;
        Ok(())
    }

    fn flush(&self) -> io::Result<()> {
        Ok(())
    }
}

fn renderer(term: TestTerm) -> Arc<Renderer> {
    Renderer::new(
        ProgressDrawTarget::term_like(Box::new(term)),
        plain::LogLevel::Info,
        false,
        false,
    )
}

#[test]
fn state_machine_is_bounded_sanitized_and_terminal_is_irreversible() {
    let term = TestTerm::default();
    let renderer = renderer(term.clone());
    renderer.handle(CommandEvent::RunPlanned {
        documents: 2,
        api_tasks: 0,
    });
    for (id, label) in [(1, "one\x1b[31m"), (2, "two")] {
        renderer.handle(CommandEvent::Progress {
            scope: CommandScope::Document(DocumentId(id)),
            event: ProgressEvent::DocumentStarted {
                document: label.into(),
            },
        });
    }
    renderer.handle(CommandEvent::Progress {
        scope: CommandScope::Document(DocumentId(1)),
        event: ProgressEvent::DocumentPageCompleted {
            document: "one".into(),
            page_index: 1,
            completed: 1,
            total: 2,
        },
    });
    renderer.handle(CommandEvent::Progress {
        scope: CommandScope::Document(DocumentId(1)),
        event: ProgressEvent::DocumentFailed {
            document: "one".into(),
            message: "bad\x1b[2J".into(),
        },
    });
    renderer.handle(CommandEvent::Progress {
        scope: CommandScope::Document(DocumentId(1)),
        event: ProgressEvent::DocumentCompleted {
            document: "one".into(),
        },
    });
    for _ in 0..2 {
        renderer.handle(CommandEvent::Progress {
            scope: CommandScope::Document(DocumentId(2)),
            event: ProgressEvent::DocumentCompleted {
                document: "two".into(),
            },
        });
    }
    renderer.handle(CommandEvent::RunFailed {
        message: "overall".into(),
    });
    renderer.handle(CommandEvent::RunCompleted);

    let state = renderer.lock();
    assert_eq!((state.completed, state.failed), (1, 1));
    assert!(state.active.is_empty() && state.finished);
    drop(state);
    let text = term.text();
    assert!(!text.contains('\x1b'));
    assert!(!text.contains("\x1b[31m") && !text.contains("\x1b[2J"));
    assert!(
        text.contains("\\u{1B}") && text.contains("Parsing failed"),
        "{text}"
    );
    assert!(!text.contains("run completed"));
    assert!(term.0.lock().unwrap().max_rows <= 4);
}

#[test]
fn renders_determinate_document_progress_and_success() {
    let term = TestTerm::with_width(80);
    let renderer = renderer(term.clone());
    renderer.handle(CommandEvent::RunPlanned {
        documents: 1,
        api_tasks: 0,
    });
    for event in [
        ProgressEvent::DocumentStarted {
            document: "report.pdf".into(),
        },
        ProgressEvent::DocumentPrepared {
            document: "report.pdf".into(),
        },
        ProgressEvent::DocumentPageCompleted {
            document: "report.pdf".into(),
            page_index: 0,
            completed: 1,
            total: 2,
        },
    ] {
        renderer.handle(CommandEvent::Progress {
            scope: CommandScope::Document(DocumentId(1)),
            event,
        });
    }
    let progress = term.text();
    for expected in [
        "MinerU · 1 doc",
        "report.pdf · starting",
        "prepared · parsing",
        "1/2",
        "50%",
        "█",
    ] {
        assert!(
            progress.contains(expected),
            "missing {expected:?}: {progress}"
        );
    }

    renderer.handle(CommandEvent::Progress {
        scope: CommandScope::Document(DocumentId(1)),
        event: ProgressEvent::DocumentCompleted {
            document: "report.pdf".into(),
        },
    });
    renderer.handle(CommandEvent::RunCompleted);
    let final_output = term.text();
    assert!(final_output.contains("✓ Completed  Document · report.pdf"));
    assert!(final_output.contains("1/1 100%"));
    assert!(final_output.contains("✓ Parsing complete  1 completed · 0 failed · 0 warnings"));
}

#[test]
fn api_phases_and_warning_remain_informative() {
    let term = TestTerm::with_width(96);
    let renderer = renderer(term.clone());
    let scope = CommandScope::ApiTask(ApiTaskId(1));
    renderer.handle(CommandEvent::RunPlanned {
        documents: 0,
        api_tasks: 1,
    });
    for event in [
        ProgressEvent::ApiSubmitted {
            label: "task#1 [quarterly-report]".into(),
        },
        ProgressEvent::ApiPending {
            label: "task#1 [quarterly-report]".into(),
            queued_ahead: Some(3),
        },
        ProgressEvent::ApiProcessing {
            label: "task#1 [quarterly-report]".into(),
        },
        ProgressEvent::ApiDownloading {
            label: "task#1 [quarterly-report]".into(),
        },
        ProgressEvent::ApiExtracting {
            label: "task#1 [quarterly-report]".into(),
        },
        ProgressEvent::ApiWarning {
            label: "task#1 [quarterly-report]".into(),
            message: "preview unavailable".into(),
        },
    ] {
        renderer.handle(CommandEvent::Progress { scope, event });
    }
    let text = term.text();
    for expected in [
        "MinerU · 1 task",
        "submitted",
        "waiting · 3 ahead",
        "processing",
        "downloading results",
        "extracting output",
        "! Warning  task#1 [quarterly-report] · preview unavailable",
    ] {
        assert!(text.contains(expected), "missing {expected:?}: {text}");
    }
}

#[test]
fn vlm_warning_renders_as_warning_and_counts() {
    let term = TestTerm::with_width(96);
    let renderer = renderer(term.clone());
    let scope = CommandScope::Document(DocumentId(1));
    renderer.handle(CommandEvent::RunPlanned {
        documents: 1,
        api_tasks: 0,
    });
    renderer.handle(CommandEvent::Progress {
        scope,
        event: ProgressEvent::VlmWarning {
            message: "malformed layout reply".into(),
        },
    });
    renderer.handle(CommandEvent::RunCompleted);
    let text = term.text();
    assert!(text.contains("! Warning  malformed layout reply"), "{text}");
    assert!(text.contains("1 warning"), "{text}");
}

#[test]
fn narrow_live_rows_are_clipped_instead_of_wrapped() {
    let term = TestTerm::with_width(24);
    let renderer = renderer(term.clone());
    renderer.handle(CommandEvent::RunPlanned {
        documents: 1,
        api_tasks: 0,
    });
    renderer.handle(CommandEvent::Progress {
        scope: CommandScope::Document(DocumentId(1)),
        event: ProgressEvent::DocumentStarted {
            document: "a-very-long-document-name.pdf".into(),
        },
    });
    let text = term.text();
    assert!(
        !text.contains("a-very-long-document-name.pdf"),
        "the narrow live row should be clipped rather than wrapped: {text}"
    );
    let screen = term.0.lock().unwrap();
    assert!(
        screen
            .history
            .iter()
            .flat_map(|write| write.lines())
            .all(|line| { line.chars().count() <= usize::from(term.1) })
    );
}

#[test]
fn finish_and_drop_clear_all_active_rows() {
    let term = TestTerm::default();
    {
        let renderer = renderer(term.clone());
        renderer.handle(CommandEvent::RunPlanned {
            documents: 0,
            api_tasks: 1,
        });
        renderer.handle(CommandEvent::Progress {
            scope: CommandScope::ApiTask(ApiTaskId(1)),
            event: ProgressEvent::ApiSubmitted {
                label: "task".into(),
            },
        });
    }
    let screen = term.0.lock().unwrap();
    assert!(screen.clears > 0);
    assert!(screen.lines.iter().all(String::is_empty));
}

#[test]
fn policy_uses_tty_term_ci_and_no_color_independently() {
    fn env(values: &[(&'static str, &str)]) -> crate::command::Environment {
        crate::command::Environment(Arc::new(
            values
                .iter()
                .map(|&(name, value)| (name, OsString::from(value)))
                .collect(),
        ))
    }
    assert_eq!(
        Policy::select(true, &env(&[])),
        Policy {
            rich: true,
            color: true
        }
    );
    assert!(!Policy::select(false, &env(&[])).rich);
    assert!(!Policy::select(true, &env(&[("TERM", "dumb")])).rich);
    assert!(!Policy::select(true, &env(&[("CI", "0")])).rich);
    assert_eq!(
        Policy::select(true, &env(&[("NO_COLOR", "1")])),
        Policy {
            rich: true,
            color: false
        }
    );
}
