use super::*;

#[tokio::test]
async fn runner_uses_fixed_waves_and_publishes_in_task_order() {
    #[derive(Clone)]
    struct WaveState {
        completed: Arc<Mutex<Vec<usize>>>,
        published: Arc<Mutex<Vec<String>>>,
    }
    async fn health() -> axum::Json<Value> {
        axum::Json(
            json!({"status":"healthy","protocol_version":2,"max_concurrent_requests":2,"processing_window_size":1}),
        )
    }
    async fn task(
        State(state): State<WaveState>,
        headers: HeaderMap,
        body: Bytes,
    ) -> impl IntoResponse {
        let id = (1..=3)
            .find(|id| {
                body.windows(6)
                    .any(|part| part == format!("d{id}.png").as_bytes())
            })
            .unwrap();
        if id == 3 {
            let mut completed = state.completed.lock().unwrap().clone();
            completed.sort_unstable();
            assert_eq!(completed, [1, 2]);
            assert_eq!(
                *state.published.lock().unwrap(),
                vec!["task#1 [d1]".to_owned(), "task#2 [d2]".to_owned()]
            );
        }
        let base = format!("http://{}", headers["host"].to_str().unwrap());
        (
            StatusCode::ACCEPTED,
            axum::Json(
                json!({"task_id":id.to_string(),"status_url":format!("{base}/status/{id}"),"result_url":format!("{base}/result/{id}")}),
            ),
        )
    }
    async fn status() -> axum::Json<Value> {
        axum::Json(json!({"status":"completed"}))
    }
    async fn result(
        State(state): State<WaveState>,
        AxumPath(id): AxumPath<usize>,
    ) -> impl IntoResponse {
        state.completed.lock().unwrap().push(id);
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(format!("task-{id}"), SimpleFileOptions::default())
            .unwrap();
        zip.write_all(id.to_string().as_bytes()).unwrap();
        zip.start_file("shared", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(id.to_string().as_bytes()).unwrap();
        (
            [("content-type", "application/zip")],
            zip.finish().unwrap().into_inner(),
        )
    }
    let state = WaveState {
        completed: Arc::new(Mutex::new(Vec::new())),
        published: Arc::new(Mutex::new(Vec::new())),
    };
    let app = Router::new()
        .route("/health", get(health))
        .route("/tasks", post(task))
        .route("/status/{id}", get(status))
        .route("/result/{id}", get(result))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, app).into_future());
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let documents = (1..=3)
        .map(|id| {
            let path = input.path().join(format!("{id}.png"));
            std::fs::write(&path, b"x").unwrap();
            document(path, &format!("d{id}"), 1, id)
        })
        .collect();
    let callback: ProgressCallback = {
        let published = Arc::clone(&state.published);
        Arc::new(move |event| match event {
            ProgressEvent::ApiCompleted { label } => {
                published.lock().unwrap().push(label);
            }
            _ => {}
        })
    };
    assert!(
        tokio::time::timeout(
            Duration::from_secs(5),
            run_core(
                documents,
                output.path(),
                &base,
                RemoteOptions {
                    backend: crate::mineru_api::Backend::HybridEngine,
                    server_url: None,
                    ..Default::default()
                },
                env(),
                Some(callback),
                None,
                None,
                None,
                None,
                service(),
            )
        )
        .await
        .unwrap()
        .unwrap()
        .is_empty()
    );
    let mut completed = state.completed.lock().unwrap().clone();
    completed.sort_unstable();
    assert_eq!(completed, [1, 2, 3]);
    assert_eq!(
        *state.published.lock().unwrap(),
        vec![
            "task#1 [d1]".to_owned(),
            "task#2 [d2]".to_owned(),
            "task#3 [d3]".to_owned(),
        ]
    );
    assert_eq!(std::fs::read(output.path().join("shared")).unwrap(), b"3");
}

#[tokio::test]
async fn runner_keeps_sibling_output_when_later_colliding_zip_is_corrupt() {
    #[derive(Clone)]
    struct FailureState {
        posts: Arc<AtomicUsize>,
        zips: Arc<(Vec<u8>, Vec<u8>)>,
    }
    let good = zip_file("sentinel", b"good");
    let mut bad = zip_file("sentinel", b"bad");
    let p = bad.windows(3).position(|v| v == b"bad").unwrap();
    bad[p] ^= 1;
    async fn health() -> axum::Json<Value> {
        axum::Json(
            json!({"status":"healthy","protocol_version":2,"max_concurrent_requests":3,"processing_window_size":1}),
        )
    }
    async fn task(
        headers: HeaderMap,
        State(state): State<FailureState>,
        body: Bytes,
    ) -> impl IntoResponse {
        state.posts.fetch_add(1, Ordering::SeqCst);
        let id = (1..=3)
            .find(|id| {
                body.windows(9)
                    .any(|part| part == format!("stem{id}.png").as_bytes())
            })
            .unwrap();
        if id == 2 {
            return (StatusCode::BAD_REQUEST, axum::Json(json!({}))).into_response();
        }
        let base = format!("http://{}", headers["host"].to_str().unwrap());
        (StatusCode::ACCEPTED, axum::Json(json!({"task_id":id.to_string(),"status_url":format!("{base}/status/{id}"),"result_url":format!("{base}/result/{id}")}))).into_response()
    }
    async fn status() -> axum::Json<Value> {
        axum::Json(json!({"status":"completed"}))
    }
    async fn result(
        AxumPath(id): AxumPath<usize>,
        State(state): State<FailureState>,
    ) -> impl IntoResponse {
        (
            [("content-type", "application/zip")],
            if id == 1 {
                state.zips.0.clone()
            } else {
                state.zips.1.clone()
            },
        )
    }
    let state = FailureState {
        posts: Arc::new(AtomicUsize::new(0)),
        zips: Arc::new((good, bad)),
    };
    let app = Router::new()
        .route("/health", get(health))
        .route("/tasks", post(task))
        .route("/status/{id}", get(status))
        .route("/result/{id}", get(result))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, app).into_future());
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let docs = (1..=3)
        .map(|n| {
            let p = input.path().join(format!("{n}.png"));
            std::fs::write(&p, b"x").unwrap();
            document(p, &format!("stem{n}"), 1, n)
        })
        .collect();
    let failures = run_core(
        docs,
        output.path(),
        &base,
        RemoteOptions {
            backend: crate::mineru_api::Backend::HybridEngine,
            server_url: None,
            ..Default::default()
        },
        RemoteEnv {
            max_concurrent_requests: 3,
            ..env()
        },
        None,
        None,
        None,
        None,
        None,
        service(),
    )
    .await
    .unwrap();
    assert_eq!(state.posts.load(Ordering::SeqCst), 3);
    assert_eq!(
        std::fs::read(output.path().join("sentinel")).unwrap(),
        b"good"
    );
    assert_eq!(
        failures
            .iter()
            .map(|f| (f.task_index, f.document_stems.clone()))
            .collect::<Vec<_>>(),
        vec![(2, vec!["stem2".into()]), (3, vec!["stem3".into()])]
    );
    assert!(failures[0].message.contains("task submission HTTP 400"));
    assert_eq!(failures[1].message, "invalid result archive");
}
