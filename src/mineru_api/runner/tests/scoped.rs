use super::*;

#[tokio::test]
async fn scoped_facade_keeps_two_task_ids_through_preview_warning_and_terminal() {
    use crate::command::{ApiTaskId, CommandEvent, CommandScope};

    let root = tempfile::tempdir().unwrap();
    let paths = ["bad", "good"].map(|stem| {
        let path = root.path().join(format!("{stem}.png"));
        std::fs::write(&path, b"x").unwrap();
        path
    });
    let state = TestState {
        events: Arc::new(Mutex::new(Vec::new())),
        posts: Arc::new(AtomicUsize::new(0)),
        zip: Arc::new(preview_zips(&[("bad", true), ("good", false)])),
        window: 1,
    };
    let base = test_server(state).await;
    let commands = Arc::new(Mutex::new(Vec::new()));
    let callback = {
        let commands = Arc::clone(&commands);
        Arc::new(move |event| commands.lock().unwrap().push(event))
            as crate::command::CommandCallback
    };
    let failures = run_documents_scoped_with_workers(
        paths
            .into_iter()
            .zip(["bad", "good"])
            .enumerate()
            .map(
                |(order, (path, stem))| crate::mineru_api::RemoteApiDocument {
                    path,
                    kind: crate::DocumentKind::Png,
                    stem: stem.into(),
                    effective_pages: 1,
                    order,
                },
            )
            .collect(),
        &root.path().join("out"),
        &base,
        crate::mineru_api::RemoteApiOptions::default(),
        crate::mineru_api::RemoteApiEnv {
            max_concurrent_requests: 2,
            result_timeout_seconds: 2.,
            download_timeout_seconds: 2.,
        },
        Some(callback),
        OfficeWorkers::with_executable(std::env::current_exe().unwrap()),
        crate::DocumentLimitPolicy::defaults(),
        10 * 1024 * 1024,
        service(),
    )
    .await
    .unwrap();
    assert!(failures.is_empty());
    let commands = commands.lock().unwrap();
    assert!(matches!(
        commands[0],
        CommandEvent::RunPlanned {
            documents: 0,
            api_tasks: 2
        }
    ));
    for (id, label) in [(1, "task#1 [bad]"), (2, "task#2 [good]")] {
        let scope = CommandScope::ApiTask(ApiTaskId(id));
        assert!(commands.iter().any(|event| matches!(event, CommandEvent::Progress { scope: seen, event: ProgressEvent::ApiSubmitted { label: seen_label } } if *seen == scope && seen_label == label)));
        assert!(commands.iter().any(|event| matches!(event, CommandEvent::Progress { scope: seen, event: ProgressEvent::ApiCompleted { label: seen_label } } if *seen == scope && seen_label == label)));
    }
    assert!(commands.iter().any(|event| matches!(event, CommandEvent::Progress { scope: CommandScope::ApiTask(ApiTaskId(1)), event: ProgressEvent::ApiWarning { message, .. } } if message == "invalid preview middle JSON")));
    drop(commands);

    let state = TestState {
        events: Arc::new(Mutex::new(Vec::new())),
        posts: Arc::new(AtomicUsize::new(0)),
        zip: Arc::new(b"not a zip".to_vec()),
        window: 1,
    };
    let base = test_server(state).await;
    let commands = Arc::new(Mutex::new(Vec::new()));
    let callback = {
        let commands = Arc::clone(&commands);
        Arc::new(move |event| commands.lock().unwrap().push(event))
            as crate::command::CommandCallback
    };
    let failures = run_documents_scoped_with_workers(
        ["bad", "good"]
            .into_iter()
            .enumerate()
            .map(|(order, stem)| crate::mineru_api::RemoteApiDocument {
                path: root.path().join(format!("{stem}.png")),
                kind: crate::DocumentKind::Png,
                stem: stem.into(),
                effective_pages: 1,
                order,
            })
            .collect(),
        &root.path().join("failed-out"),
        &base,
        crate::mineru_api::RemoteApiOptions::default(),
        crate::mineru_api::RemoteApiEnv {
            max_concurrent_requests: 2,
            result_timeout_seconds: 2.,
            download_timeout_seconds: 2.,
        },
        Some(callback),
        OfficeWorkers::with_executable(std::env::current_exe().unwrap()),
        crate::DocumentLimitPolicy::defaults(),
        10 * 1024 * 1024,
        service(),
    )
    .await
    .unwrap();
    assert_eq!(failures.len(), 2);
    let commands = commands.lock().unwrap();
    for id in [1, 2] {
        assert!(commands.iter().any(|event| matches!(event, CommandEvent::Progress { scope: CommandScope::ApiTask(ApiTaskId(seen)), event: ProgressEvent::ApiFailed { .. } } if *seen == id)));
    }
}

#[tokio::test]
async fn scoped_events_deduplicate_snapshots_and_survive_callback_panic() {
    use crate::command::{ApiTaskId, CommandEvent, CommandScope};

    #[derive(Clone)]
    struct EventState {
        status: Arc<AtomicUsize>,
        zip: Arc<Vec<u8>>,
    }
    async fn health() -> axum::Json<Value> {
        axum::Json(
            json!({"status":"healthy","protocol_version":2,"max_concurrent_requests":1,"processing_window_size":1}),
        )
    }
    async fn task(headers: HeaderMap, body: Bytes) -> impl IntoResponse {
        assert!(
            body.windows(b"filename=\"doc.png\"".len())
                .any(|part| part == b"filename=\"doc.png\"")
        );
        let base = format!("http://{}", headers["host"].to_str().unwrap());
        (
            StatusCode::ACCEPTED,
            axum::Json(
                json!({"task_id":"1","status_url":format!("{base}/status"),"result_url":format!("{base}/result")}),
            ),
        )
    }
    async fn status(State(state): State<EventState>) -> axum::Json<Value> {
        axum::Json(match state.status.fetch_add(1, Ordering::SeqCst) {
            0 | 1 => json!({"status":"pending","queued_ahead":2}),
            2 => json!({"status":"processing"}),
            _ => json!({"status":"completed"}),
        })
    }
    async fn result(State(state): State<EventState>) -> impl IntoResponse {
        ([("content-type", "application/zip")], (*state.zip).clone())
    }

    let state = EventState {
        status: Arc::new(AtomicUsize::new(0)),
        zip: Arc::new(preview_zip("doc", false)),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(
        axum::serve(
            listener,
            Router::new()
                .route("/health", get(health))
                .route("/tasks", post(task))
                .route("/status", get(status))
                .route("/result", get(result))
                .with_state(state.clone()),
        )
        .into_future(),
    );
    let root = tempfile::tempdir().unwrap();
    let input = root.path().join("doc.png");
    let output = root.path().join("out");
    std::fs::write(&input, b"x").unwrap();
    let commands = Arc::new(Mutex::new(Vec::new()));
    let callback = {
        let commands = Arc::clone(&commands);
        Arc::new(move |event| {
            let panic = matches!(
                &event,
                CommandEvent::Progress {
                    event: ProgressEvent::ApiPending { .. },
                    ..
                }
            );
            commands.lock().unwrap().push(event);
            if panic {
                panic!("event callback");
            }
        }) as crate::command::CommandCallback
    };

    let failures = run_documents_scoped_with_workers(
        vec![crate::mineru_api::RemoteApiDocument {
            path: input,
            kind: crate::DocumentKind::Png,
            stem: "doc".into(),
            effective_pages: 1,
            order: 0,
        }],
        &output,
        &base,
        crate::mineru_api::RemoteApiOptions::default(),
        crate::mineru_api::RemoteApiEnv {
            max_concurrent_requests: 1,
            result_timeout_seconds: 10.,
            download_timeout_seconds: 10.,
        },
        Some(callback),
        OfficeWorkers::with_executable(std::env::current_exe().unwrap()),
        crate::DocumentLimitPolicy::defaults(),
        10 * 1024 * 1024,
        service(),
    )
    .await
    .unwrap();

    assert!(failures.is_empty(), "{failures:?}");
    assert_eq!(state.status.load(Ordering::SeqCst), 4);
    assert!(output.join("doc/vlm/doc_layout.pdf").is_file());
    let progress = commands
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            CommandEvent::Progress {
                scope: CommandScope::ApiTask(ApiTaskId(1)),
                event,
            } => Some(event.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        progress,
        vec![
            ProgressEvent::ApiSubmitted {
                label: "task#1 [doc]".into(),
            },
            ProgressEvent::ApiPending {
                label: "task#1 [doc]".into(),
                queued_ahead: Some(2),
            },
            ProgressEvent::ApiProcessing {
                label: "task#1 [doc]".into(),
            },
            ProgressEvent::ApiDownloading {
                label: "task#1 [doc]".into(),
            },
            ProgressEvent::ApiExtracting {
                label: "task#1 [doc]".into(),
            },
            ProgressEvent::ApiCompleted {
                label: "task#1 [doc]".into(),
            },
        ]
    );
}
