use super::*;

#[tokio::test]
async fn run_core_owned_drains_workers_after_returns() {
    let root = tempfile::tempdir().unwrap();
    let input = root.path().join("doc.png");
    std::fs::write(&input, b"x").unwrap();
    let state = TestState {
        events: Arc::new(Mutex::new(Vec::new())),
        posts: Arc::new(AtomicUsize::new(0)),
        zip: Arc::new(preview_zip("doc", false)),
        window: 1,
    };
    let base = test_server(state).await;
    let office = OfficeWorkers::with_executable("unused".into());
    let raster = RasterWorkers::default();
    let office_clone = office.clone();
    let raster_clone = raster.clone();
    assert!(
        run_core_owned(
            vec![document(input, "doc", 1, 0)],
            root.path(),
            &base,
            RemoteOptions::default(),
            env(),
            None,
            None,
            crate::OfficialPdfOptions::default(),
            office,
            raster,
            10 * 1024 * 1024,
            service(),
        )
        .await
        .unwrap()
        .is_empty()
    );
    assert_workers_draining(&office_clone, &raster_clone).await;

    let office = OfficeWorkers::with_executable("unused".into());
    let raster = RasterWorkers::default();
    let office_clone = office.clone();
    let raster_clone = raster.clone();
    assert!(
        run_core_owned(
            vec![],
            root.path(),
            "",
            RemoteOptions::default(),
            env(),
            None,
            None,
            crate::OfficialPdfOptions::default(),
            office,
            raster,
            10 * 1024 * 1024,
            service(),
        )
        .await
        .is_err()
    );
    assert_workers_draining(&office_clone, &raster_clone).await;
}

#[tokio::test]
async fn run_core_owned_cancellation_drains_workers_without_late_output() {
    async fn health(
        State(waiter): State<Arc<Mutex<Option<tokio::sync::oneshot::Sender<()>>>>>,
    ) -> axum::Json<Value> {
        if let Some(sender) = waiter.lock().unwrap().take() {
            let _ = sender.send(());
        }
        std::future::pending::<axum::Json<Value>>().await
    }

    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("sentinel"), b"old").unwrap();
    let input = root.path().join("doc.png");
    std::fs::write(&input, b"x").unwrap();
    let (started, wait_started) = tokio::sync::oneshot::channel();
    let app = Router::new()
        .route("/health", get(health))
        .with_state(Arc::new(Mutex::new(Some(started))));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, app).into_future());

    let office = OfficeWorkers::with_executable("unused".into());
    let raster = RasterWorkers::default();
    let office_clone = office.clone();
    let raster_clone = raster.clone();
    let mut future = Box::pin(run_core_owned(
        vec![document(input, "doc", 1, 0)],
        root.path(),
        &base,
        RemoteOptions::default(),
        env(),
        None,
        None,
        crate::OfficialPdfOptions::default(),
        office,
        raster,
        10 * 1024 * 1024,
        service(),
    ));
    tokio::select! {
        result = &mut future => panic!("run completed before cancellation: {result:?}"),
        _ = wait_started => {}
    }
    drop(future);
    tokio::task::yield_now().await;

    assert_workers_draining(&office_clone, &raster_clone).await;
    assert_eq!(std::fs::read(root.path().join("sentinel")).unwrap(), b"old");
    assert!(!root.path().join("doc/vlm/doc_layout.pdf").exists());
}
