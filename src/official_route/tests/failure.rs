use super::*;

#[tokio::test]
async fn route_prefetch_failure_cancels_current_and_cleans_stage() {
    #[derive(Clone)]
    struct Mock {
        current_entered: Arc<Notify>,
        release_current: Arc<Notify>,
        response_sent: Arc<AtomicBool>,
        layouts: Arc<std::sync::atomic::AtomicUsize>,
        worker_active: mpsc::SyncSender<()>,
    }
    async fn handler(State(mock): State<Mock>, Json(_): Json<Value>) -> Json<Value> {
        if mock.layouts.fetch_add(1, Ordering::SeqCst) == 0 {
            mock.current_entered.notify_one();
            mock.worker_active
                .send(())
                .expect("prefetch worker is waiting");
            mock.release_current.notified().await;
            mock.response_sent.store(true, Ordering::SeqCst);
        }
        Json(json!({"choices":[{"finish_reason":"stop","message":{"content":""}}]}))
    }

    let (worker_active, worker_wait) = mpsc::sync_channel(1);
    let worker_wait = Arc::new(Mutex::new(Some(worker_wait)));
    let worker_entered = Arc::new(Notify::new());
    let worker_finished = Arc::new(Notify::new());
    let worker_events = Arc::new(Mutex::new(Vec::new()));
    let current_entered = Arc::new(Notify::new());
    let release_current = Arc::new(Notify::new());
    let response_sent = Arc::new(AtomicBool::new(false));
    let layouts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mock = Mock {
        current_entered: Arc::clone(&current_entered),
        release_current: Arc::clone(&release_current),
        response_sent: Arc::clone(&response_sent),
        layouts: Arc::clone(&layouts),
        worker_active,
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop_server, server_stopped) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route("/v1/chat/completions", post(handler))
                .with_state(mock),
        )
        .with_graceful_shutdown(async {
            let _ = server_stopped.await;
        })
        .await
        .expect("server");
    });

    let lease_semaphore = Arc::new(tokio::sync::Semaphore::new(1));
    let root_lease = TaskWorkLease::from_permit(
        Arc::clone(&lease_semaphore)
            .acquire_owned()
            .await
            .expect("lease permit"),
    );
    let client = crate::MinerUVlmClient::connect_for_task(
        crate::VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            max_concurrency: 2,
            ..Default::default()
        },
        crate::MinerUVlmConfig {
            layout_image_size: (8, 8),
            ..Default::default()
        },
        root_lease,
    )
    .await
    .expect("client");
    let route_events = Arc::new(Mutex::new(Vec::new()));
    let route_hook = render_test_hook(
        {
            let route_events = Arc::clone(&route_events);
            move |info| {
                route_events
                    .lock()
                    .expect("route events")
                    .push(("before", info.role));
                Box::pin(async { Ok(()) })
            }
        },
        {
            let route_events = Arc::clone(&route_events);
            move |info, _| {
                route_events
                    .lock()
                    .expect("route events")
                    .push(("after", info.role))
            }
        },
        {
            let route_events = Arc::clone(&route_events);
            move |info| {
                route_events
                    .lock()
                    .expect("route events")
                    .push(("drop", info.role))
            }
        },
    );
    let worker_hook = Arc::new(crate::pdf::PageRenderTestHook::new(
        {
            let worker_wait = Arc::clone(&worker_wait);
            let worker_entered = Arc::clone(&worker_entered);
            move |index| match index {
                0 => Ok(()),
                1 => {
                    worker_entered.notify_one();
                    worker_wait
                        .lock()
                        .expect("worker wait")
                        .take()
                        .expect("one prefetch worker")
                        .recv()
                        .expect("current VLM handler");
                    Err(crate::Error::Pdf("injected prefetch render failure".into()))
                }
                _ => panic!("later page {index} was admitted after prefetch failure"),
            }
        },
        {
            let worker_events = Arc::clone(&worker_events);
            let worker_finished = Arc::clone(&worker_finished);
            move |index, result| {
                worker_events
                    .lock()
                    .expect("worker events")
                    .push((index, result.as_ref().err().map(ToString::to_string)));
                // Only the prefetch worker's completion may wake the test; the current page
                // (index 0) completes early and would otherwise resolve the wait before the
                // prefetch event is pushed, racing the assertion below.
                if index == 1 {
                    worker_finished.notify_one();
                }
            }
        },
    ));
    let output = tempfile::tempdir().unwrap();
    let output_root = output.path().to_path_buf();
    let route = tokio::spawn(scope_window_render_test_hook(
        route_hook,
        crate::pdf::scope_page_render_test_hook(worker_hook, async move {
            client
                .parse_and_write_official_pdf(
                    crate::PdfInput::Bytes(route_pdf(3)),
                    route_options(),
                    &output_root,
                    "failed",
                )
                .await
        }),
    ));

    tokio::time::timeout(Duration::from_secs(5), current_entered.notified())
        .await
        .expect("current VLM did not enter");
    tokio::time::timeout(Duration::from_secs(5), worker_entered.notified())
        .await
        .expect("prefetch worker did not enter");
    tokio::time::timeout(Duration::from_secs(5), worker_finished.notified())
        .await
        .expect("prefetch worker did not finish");
    assert!(!response_sent.load(Ordering::SeqCst));
    let worker_events = worker_events.lock().expect("worker events");
    assert!(worker_events.contains(&(
        1,
        Some("PDF error: injected prefetch render failure".into())
    )));
    assert!(!worker_events.iter().any(|(index, _)| *index == 2));
    drop(worker_events);

    let result = tokio::time::timeout(Duration::from_secs(5), route)
        .await
        .expect("route did not stop after prefetch failure")
        .expect("route task");
    assert!(matches!(
        result,
        Err(crate::VlmError::Pdf(message)) if message == "injected prefetch render failure"
    ));
    assert_eq!(layouts.load(Ordering::SeqCst), 1);
    let route_events = route_events.lock().expect("route events");
    assert!(route_events.contains(&("before", RenderRole::Prefetch)));
    assert!(route_events.contains(&("drop", RenderRole::Prefetch)));
    assert!(!route_events.contains(&("after", RenderRole::Prefetch)));
    drop(route_events);
    assert!(!output.path().join("failed/vlm").exists());
    if let Ok(entries) = std::fs::read_dir(output.path().join("failed")) {
        assert!(!entries.flatten().any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".vlm-staging-parent-")
        }));
    }
    let _permit = tokio::time::timeout(Duration::from_secs(5), lease_semaphore.acquire_owned())
        .await
        .expect("tracked task work did not drain")
        .expect("lease semaphore closed");

    release_current.notify_one();
    let _ = stop_server.send(());
    tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .expect("server did not stop")
        .expect("server task");
}
