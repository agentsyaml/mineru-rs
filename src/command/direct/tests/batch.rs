use super::*;

#[tokio::test]
async fn callback_runner_preflights_oversized_documents_and_continues() {
    use crate::command::{CommandEvent, CommandScope, DocumentId};
    use std::sync::Mutex;

    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    // `a` exceeds the configured input limit, `b` exceeds the resident cap (below the input
    // limit), and `c` is small enough to run but has invalid content.
    std::fs::write(input.path().join("a.png"), [b'x'; 12]).unwrap();
    std::fs::write(input.path().join("b.png"), [b'y'; 8]).unwrap();
    std::fs::write(input.path().join("c.png"), b"nope").unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let event_callback = {
        let events = Arc::clone(&events);
        Arc::new(move |event| events.lock().unwrap().push(event)) as crate::command::CommandCallback
    };
    let warnings = Arc::new(Mutex::new(Vec::new()));
    let warning_callback = {
        let warnings = Arc::clone(&warnings);
        Arc::new(move |source: &str, message: &str| {
            warnings
                .lock()
                .unwrap()
                .push((source.to_owned(), message.to_owned()))
        }) as WarningCallback
    };
    let env = crate::command::Environment::from_values(HashMap::from([(
        "MINERU_MAX_PDF_BYTES",
        OsString::from("5"),
    )]));
    let result = run_with_scoped_events(
        DirectOptions {
            input: input.path().to_owned(),
            output: output.path().to_owned(),
            local_backend: false,
            base_url: Some("http://127.0.0.1:1".into()),
            server_option_label: "--url",
            model: Some("mock".into()),
            api_key: None,
            official_hybrid: false,
            official_worker_mode: None,
            tier: None,
            effort: "medium".into(),
            method: "auto".into(),
            model_stack: "auto".into(),
            model_stack_explicit: false,
            official_python: None,
            official_model_dir: None,
            official_config: None,
            page_start: None,
            page_end: None,
            no_formula: None,
            no_table: None,
            no_image_analysis: None,
            document_limits: crate::DocumentLimitPolicy::new(10, 10, 10).unwrap(),
        },
        OfficeWorkers::with_executable(std::env::current_exe().unwrap()),
        env,
        crate::command::RunOverrides::default(),
        crate::command::service::resolve_service(
            &(|name| std::env::var_os(name)),
            &crate::command::service::ServiceOverrides::default(),
            crate::DocumentLimitPolicy::defaults(),
        )
        .unwrap(),
        Some(event_callback),
        Some(warning_callback),
    )
    .await;
    let summary = result.unwrap_err().to_string();
    assert!(summary.contains("3 document(s) failed"), "{summary}");
    assert!(summary.contains("--max-input-bytes"), "{summary}");
    assert!(summary.contains("--max-pdf-bytes"), "{summary}");
    assert!(summary.contains("c: invalid image"), "{summary}");
    let events = events.lock().unwrap();
    assert!(matches!(
        events[0],
        CommandEvent::RunPlanned {
            documents: 3,
            api_tasks: 0
        }
    ));
    // Both oversized documents are announced up front, before any document starts.
    assert!(matches!(
        events[1],
        CommandEvent::Progress {
            scope: CommandScope::Document(DocumentId(1)),
            event: ProgressEvent::DocumentFailed { .. },
        }
    ));
    assert!(matches!(
        events[2],
        CommandEvent::Progress {
            scope: CommandScope::Document(DocumentId(2)),
            event: ProgressEvent::DocumentFailed { .. },
        }
    ));
    // The in-limit document still runs and fails on its own; the batch did not abort.
    assert!(matches!(
        events[3],
        CommandEvent::Progress {
            scope: CommandScope::Document(DocumentId(3)),
            event: ProgressEvent::DocumentStarted { .. },
        }
    ));
    assert!(matches!(
        events[4],
        CommandEvent::Progress {
            scope: CommandScope::Document(DocumentId(3)),
            event: ProgressEvent::DocumentFailed { .. },
        }
    ));
    // The preflight-skipped documents never started.
    assert!(!events.iter().any(|event| matches!(
        event,
        CommandEvent::Progress {
            scope: CommandScope::Document(DocumentId(1) | DocumentId(2)),
            event: ProgressEvent::DocumentStarted { .. },
        }
    )));
    assert!(warnings.lock().unwrap().is_empty());
}

#[tokio::test]
async fn scoped_runner_keeps_second_id_after_first_success_then_failure() {
    use crate::command::{CommandEvent, CommandScope, DocumentId};
    use axum::{Json, Router, routing::post};
    use serde_json::json;
    use std::io::Cursor;
    use std::sync::Mutex;

    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let mut png = Vec::new();
    image::DynamicImage::new_rgb8(1, 1)
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    std::fs::write(input.path().join("a.png"), png).unwrap();
    std::fs::write(input.path().join("b.png"), b"also not a PNG").unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(
        axum::serve(
            listener,
            Router::new().route(
                "/v1/chat/completions",
                post(|| async {
                    Json(json!({"choices":[{"finish_reason":"stop","message":{"content":""}}]}))
                }),
            ),
        )
        .into_future(),
    );
    let events = Arc::new(Mutex::new(Vec::new()));
    let callback = {
        let events = Arc::clone(&events);
        Arc::new(move |event| events.lock().unwrap().push(event)) as crate::command::CommandCallback
    };
    let result = run_with_scoped_events(
        DirectOptions {
            input: input.path().to_owned(),
            output: output.path().to_owned(),
            local_backend: false,
            base_url: Some(base_url),
            server_option_label: "--url",
            model: Some("mock".into()),
            api_key: None,
            official_hybrid: false,
            official_worker_mode: None,
            tier: None,
            effort: "medium".into(),
            method: "auto".into(),
            model_stack: "auto".into(),
            model_stack_explicit: false,
            official_python: None,
            official_model_dir: None,
            official_config: None,
            page_start: None,
            page_end: None,
            no_formula: None,
            no_table: None,
            no_image_analysis: None,
            document_limits: crate::DocumentLimitPolicy::defaults(),
        },
        OfficeWorkers::with_executable(std::env::current_exe().unwrap()),
        crate::command::Environment::process(),
        crate::command::RunOverrides::default(),
        crate::command::service::resolve_service(
            &(|name| std::env::var_os(name)),
            &crate::command::service::ServiceOverrides::default(),
            crate::DocumentLimitPolicy::defaults(),
        )
        .unwrap(),
        Some(callback),
        None,
    )
    .await;
    // The second document fails but no longer aborts the batch; the run summarizes instead.
    let summary = result.unwrap_err().to_string();
    assert_eq!(
        summary, "1 document(s) failed: b: invalid image",
        "{summary}"
    );
    let events = events.lock().unwrap();
    assert!(matches!(
        events[0],
        CommandEvent::RunPlanned {
            documents: 2,
            api_tasks: 0
        }
    ));
    let first_completed = events
        .iter()
        .position(|event| {
            matches!(
                event,
                CommandEvent::Progress {
                    scope: CommandScope::Document(DocumentId(1)),
                    event: ProgressEvent::DocumentCompleted { .. }
                }
            )
        })
        .unwrap();
    let second_started = events
        .iter()
        .position(|event| {
            matches!(
                event,
                CommandEvent::Progress {
                    scope: CommandScope::Document(DocumentId(2)),
                    event: ProgressEvent::DocumentStarted { .. }
                }
            )
        })
        .unwrap();
    let second_failed = events
        .iter()
        .position(|event| {
            matches!(
                event,
                CommandEvent::Progress {
                    scope: CommandScope::Document(DocumentId(2)),
                    event: ProgressEvent::DocumentFailed { .. }
                }
            )
        })
        .unwrap();
    assert!(first_completed < second_started && second_started < second_failed);
    assert!(!events.iter().any(|event| matches!(
        event,
        CommandEvent::Progress {
            scope: CommandScope::Document(DocumentId(1)),
            event: ProgressEvent::DocumentFailed { .. }
        }
    )));
}
