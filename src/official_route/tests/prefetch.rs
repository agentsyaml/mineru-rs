use super::*;

#[tokio::test]
async fn route_prefetch_render_starts_while_current_vlm_is_blocked() {
    #[derive(Clone)]
    struct Mock {
        entered: Arc<Notify>,
        release: Arc<Notify>,
        layouts: Arc<std::sync::atomic::AtomicUsize>,
    }
    async fn handler(State(mock): State<Mock>, Json(_): Json<Value>) -> Json<Value> {
        if mock.layouts.fetch_add(1, Ordering::SeqCst) == 0 {
            mock.entered.notify_one();
            mock.release.notified().await;
        }
        Json(json!({"choices":[{"finish_reason":"stop","message":{"content":""}}]}))
    }
    let mock = Mock {
        entered: Arc::new(Notify::new()),
        release: Arc::new(Notify::new()),
        layouts: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
    };
    let client = route_client(
        Router::new()
            .route("/v1/chat/completions", post(handler))
            .with_state(mock.clone()),
    )
    .await;
    let prefetch = Arc::new(Notify::new());
    let events = Arc::new(Mutex::new(Vec::new()));
    let hook = render_test_hook(
        {
            let prefetch = Arc::clone(&prefetch);
            let events = Arc::clone(&events);
            move |info| {
                events.lock().unwrap().push(("before", info.role));
                if info.role == RenderRole::Prefetch {
                    prefetch.notify_one();
                }
                Box::pin(async { Ok(()) })
            }
        },
        {
            let events = Arc::clone(&events);
            move |info, _| events.lock().unwrap().push(("after", info.role))
        },
        |_| {},
    );
    let output = tempfile::tempdir().unwrap();
    let task = tokio::spawn(scope_window_render_test_hook(hook, async move {
        client
            .parse_and_write_official_pdf(
                crate::PdfInput::Bytes(route_pdf(2)),
                route_options(),
                output.path(),
                "two",
            )
            .await
    }));
    tokio::time::timeout(Duration::from_secs(5), mock.entered.notified())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), prefetch.notified())
        .await
        .unwrap();
    assert!(!task.is_finished());
    mock.release.notify_one();
    assert!(
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap()
            .is_ok()
    );
    let events = events.lock().unwrap();
    let current_rendered = events
        .iter()
        .position(|event| *event == ("after", RenderRole::Current))
        .expect("current render completed");
    let prefetch_started = events
        .iter()
        .position(|event| *event == ("before", RenderRole::Prefetch))
        .expect("prefetch render started");
    assert!(current_rendered < prefetch_started);
}

#[tokio::test]
async fn route_render_hook_proves_combined_rgb_high_water() {
    async fn handler(Json(_): Json<Value>) -> Json<Value> {
        Json(json!({"choices":[{"finish_reason":"stop","message":{"content":""}}]}))
    }
    let client = route_client(Router::new().route("/v1/chat/completions", post(handler))).await;
    let observed = Arc::new(Mutex::new(Vec::new()));
    let hook = render_test_hook(
        |_| Box::pin(async { Ok(()) }),
        {
            let observed = Arc::clone(&observed);
            move |info, actual| observed.lock().unwrap().push((info, actual))
        },
        |_| {},
    );
    let options = route_options();
    let output = tempfile::tempdir().unwrap();
    let manifest = scope_window_render_test_hook(
        hook,
        client.parse_and_write_official_pdf(
            crate::PdfInput::Bytes(route_pdf(2)),
            options.clone(),
            output.path(),
            "two",
        ),
    )
    .await
    .unwrap();
    let observed = observed.lock().unwrap();
    assert_eq!(observed.len(), 2);
    assert_eq!(observed[0].0.indexes, vec![0]);
    assert_eq!(observed[1].0.indexes, vec![1]);
    assert_eq!(observed[0].0.role, RenderRole::Current);
    assert_eq!(observed[1].0.role, RenderRole::Prefetch);
    assert!(
        observed
            .iter()
            .all(|(info, actual)| *actual > 0 && *actual == info.planned_bytes)
    );
    assert!(observed[0].1 + observed[1].1 <= options.max_in_flight_image_bytes);
    let middle: serde_json::Value =
        serde_json::from_slice(&std::fs::read(manifest.vlm_dir.join("two_middle.json")).unwrap())
            .unwrap();
    assert_eq!(
        middle["pdf_info"]
            .as_array()
            .unwrap()
            .iter()
            .map(|page| page["page_idx"].as_u64())
            .collect::<Vec<_>>(),
        vec![Some(0), Some(1)]
    );
}

#[tokio::test]
async fn route_reverse_render_completion_preserves_source_staging_order() {
    async fn handler(Json(_): Json<Value>) -> Json<Value> {
        Json(json!({"choices":[{"finish_reason":"stop","message":{"content":""}}]}))
    }

    assert_eq!(effective_render_workers(2, 2, 60), 2);
    let starts = Arc::new(Mutex::new(Vec::new()));
    let completions = Arc::new(Mutex::new(Vec::new()));
    let errors = Arc::new(Mutex::new(Vec::new()));
    let (release_zero, wait_for_one) = mpsc::sync_channel(1);
    let wait_for_one = Arc::new(Mutex::new(Some(wait_for_one)));
    let rest_gate = Arc::new((Mutex::new(false), Condvar::new()));
    let worker_hook = Arc::new(crate::pdf::PageRenderTestHook::new(
        {
            let starts = Arc::clone(&starts);
            let wait_for_one = Arc::clone(&wait_for_one);
            let rest_gate = Arc::clone(&rest_gate);
            move |index| {
                starts.lock().expect("starts").push(index);
                match index {
                    0 => wait_for_one
                        .lock()
                        .expect("zero gate")
                        .take()
                        .expect("one releases zero")
                        .recv()
                        .expect("one completed"),
                    1 => {}
                    _ => {
                        let (open, ready) = &*rest_gate;
                        let mut open = open.lock().expect("rest gate");
                        while !*open {
                            open = ready.wait(open).expect("rest gate");
                        }
                    }
                }
                Ok(())
            }
        },
        {
            let completions = Arc::clone(&completions);
            let errors = Arc::clone(&errors);
            let rest_gate = Arc::clone(&rest_gate);
            move |index, result| {
                if let Err(error) = result {
                    errors.lock().expect("errors").push(error.to_string());
                }
                completions.lock().expect("completions").push(index);
                match index {
                    1 if result.is_ok() => release_zero.send(()).expect("zero worker"),
                    0 if result.is_ok() => {
                        let (open, ready) = &*rest_gate;
                        *open.lock().expect("rest gate") = true;
                        ready.notify_all();
                    }
                    _ => {}
                }
            }
        },
    ));
    let client = route_client(Router::new().route("/v1/chat/completions", post(handler))).await;
    let mut options = route_options();
    options.processing_window_size = 60;
    options.render_workers = 2;
    let output = tempfile::tempdir().unwrap();
    let manifest = tokio::time::timeout(
        Duration::from_secs(30),
        scope_available_render_parallelism(
            2,
            crate::pdf::scope_page_render_test_hook(
                worker_hook,
                client.parse_and_write_official_pdf(
                    crate::PdfInput::Bytes(route_pdf(60)),
                    options,
                    output.path(),
                    "ordered",
                ),
            ),
        ),
    )
    .await
    .expect("route timed out")
    .expect("route");

    let starts = starts.lock().expect("starts");
    assert!(starts.contains(&0));
    assert!(starts.contains(&1));
    drop(starts);
    let completions = completions.lock().expect("completions");
    assert_eq!(&completions[..2], &[1, 0]);
    let mut completed = completions.clone();
    completed.sort_unstable();
    assert_eq!(completed, (0..60).collect::<Vec<_>>());
    drop(completions);
    assert!(errors.lock().expect("errors").is_empty());
    let middle: Value = serde_json::from_slice(
        &std::fs::read(manifest.vlm_dir.join("ordered_middle.json")).expect("middle"),
    )
    .expect("middle JSON");
    let pages = middle["pdf_info"].as_array().expect("pdf_info");
    assert_eq!(pages.len(), 60);
    assert_eq!(
        pages
            .iter()
            .map(|page| page["page_idx"].as_u64().expect("page index"))
            .collect::<Vec<_>>(),
        (0..60).map(|index| index as u64).collect::<Vec<_>>(),
    );
}
