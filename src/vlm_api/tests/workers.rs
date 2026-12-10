use super::compact::terminal;
use super::fixtures::far_deadline;
use super::*;

#[tokio::test]
pub(crate) async fn worker_exit_paths_terminalize_records() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let callback: ProgressCallback = {
        let events = events.clone();
        Arc::new(move |event| events.lock().unwrap().push(event))
    };
    let slots = Arc::new(Semaphore::new(3));
    let panic_record = terminal(slots.clone(), Duration::ZERO).await;
    *record_state(&panic_record) = TaskState::Processing {
        started_at: timestamp(),
    };
    std::fs::write(
        panic_record.input.root.path().join("result.zip.partial"),
        b"x",
    )
    .unwrap();
    std::fs::create_dir(panic_record.input.root.path().join("out")).unwrap();
    finish_worker(
        panic_record.clone(),
        "panic".into(),
        Some(callback.clone()),
        async { panic!("test worker panic") },
    )
    .await;
    match state_snapshot(&panic_record) {
        TaskState::Failed {
            error,
            started_at: Some(_),
            ..
        } => {
            assert_eq!(error, "task worker panicked")
        }
        _ => panic!("caught panic did not terminalize"),
    }
    assert!(
        !panic_record
            .input
            .root
            .path()
            .join("result.zip.partial")
            .exists()
    );
    assert!(!panic_record.input.root.path().join("out").exists());
    assert_eq!(
        *events.lock().unwrap(),
        vec![
            ProgressEvent::DocumentFailed {
                document: panic_record.input.stem.clone(),
                message: "task worker panicked".into()
            },
            ProgressEvent::RequestFailed {
                label: "panic".into(),
                message: "task worker panicked".into()
            },
        ]
    );
    emit_async_failure(&panic_record, "panic", &Some(callback.clone()), "again").await;
    assert_eq!(events.lock().unwrap().len(), 2);
    events.lock().unwrap().clear();

    let raw_record = terminal(slots.clone(), Duration::ZERO).await;
    *record_state(&raw_record) = TaskState::Pending;
    std::fs::write(
        raw_record.input.root.path().join("result.zip.partial"),
        b"x",
    )
    .unwrap();
    let records = Arc::new(Mutex::new(HashMap::from([(
        "raw".into(),
        raw_record.clone(),
    )])));
    let workers = Arc::new(Mutex::new(Some(WorkerRegistry::new())));
    {
        let mut registry = workers.lock().unwrap();
        let registry = registry.as_mut().unwrap();
        let task_id = registry.tasks.spawn(async { panic!("raw panic") }).id();
        registry
            .associations
            .insert(task_id, WorkerAssociation::Async("raw".into()));
    }
    tokio::task::yield_now().await;
    reap_workers(&workers, &records, &Some(callback.clone())).await;
    match state_snapshot(&raw_record) {
        TaskState::Failed {
            started_at: None, ..
        } => {}
        _ => panic!("raw JoinError did not terminalize"),
    }
    assert!(
        !raw_record
            .input
            .root
            .path()
            .join("result.zip.partial")
            .exists()
    );
    assert_eq!(
        *events.lock().unwrap(),
        vec![
            ProgressEvent::DocumentFailed {
                document: raw_record.input.stem.clone(),
                message: "task worker terminated unexpectedly".into()
            },
            ProgressEvent::RequestFailed {
                label: "raw".into(),
                message: "task worker terminated unexpectedly".into()
            },
        ]
    );
    inspect_worker_exit(
        &records,
        WorkerAssociation::Async("raw".into()),
        &Some(callback.clone()),
    )
    .await;
    assert_eq!(events.lock().unwrap().len(), 2);
    events.lock().unwrap().clear();
    assert!(
        workers
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .associations
            .is_empty()
    );

    let gate_record = terminal(slots, Duration::ZERO).await;
    *record_state(&gate_record) = TaskState::Pending;
    std::fs::write(
        gate_record.input.root.path().join("result.zip.partial"),
        b"x",
    )
    .unwrap();
    let gate = Arc::new(Semaphore::new(1));
    gate.close();
    worker(
        WorkerContext {
            gate,
            route: OfficialPdfOptions::default(),
            env_formula: None,
            env_table: None,
            env_image_analysis: None,
            official_page_concurrency: 4,
            concurrency_model: ConcurrencyModel::Classic,
            office_workers: OfficeWorkers::new().unwrap(),
            raster_workers: RasterWorkers::default(),
            events: Some(callback.clone()),
            server_zip_cap: crate::DocumentLimitPolicy::defaults().server_zip_bytes,
            totals: crate::document_limits::OfficialDocumentTotals::from_options(
                &OfficialPdfOptions::default(),
            ),
            ooxml: crate::command::service::OoxmlLimits::default_resolved(),
            vlm_text_before_image: false,
            vlm_allow_truncated_content: false,
            vlm_allow_remote_images: false,
            vlm_allow_private_remote_images: false,
            http_config: VlmHttpConfig::default(),
            temperature_retry: false,
            test_http: None,
        },
        gate_record.clone(),
        "gate".into(),
        Some(callback.clone()),
    )
    .await;
    match state_snapshot(&gate_record) {
        TaskState::Failed {
            started_at: None, ..
        } => {}
        _ => panic!("closed gate did not terminalize"),
    }
    assert!(
        !gate_record
            .input
            .root
            .path()
            .join("result.zip.partial")
            .exists()
    );
    assert_eq!(events.lock().unwrap().len(), 2);
}

#[tokio::test]
pub(crate) async fn sync_completion_and_registry_association_are_exactly_once() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let callback: ProgressCallback = {
        let events = events.clone();
        Arc::new(move |event| events.lock().unwrap().push(event))
    };
    let (sender, receiver) = oneshot::channel();
    let completion = SyncCompletion::with_events(sender, Some(callback.clone()), "sync".into());
    completion.complete(Err((StatusCode::CONFLICT, "first".into())));
    let root = tempfile::tempdir().unwrap();
    let root_path = root.path().to_owned();
    let slots = Arc::new(Semaphore::new(1));
    completion.complete(Ok(ResultFile {
        path: root_path.join("result.json"),
        content_type: "application/json",
        keepalive: Some(Arc::new(JobInput {
            root,
            _slot: slots.clone().acquire_owned().await.unwrap(),
            deadline: far_deadline(),
            stem: "input".into(),
            canonical_filename: "input.pdf".into(),
            kind: DocumentKind::Pdf,
            upload: root_path.join("upload.pdf"),
            options: Submit::default(),
        })),
    }));
    assert!(!root_path.exists());
    assert!(slots.try_acquire().is_ok());
    assert!(matches!(receiver.await.unwrap(), Err((_, message)) if message == "first"));
    assert_eq!(
        *events.lock().unwrap(),
        vec![
            ProgressEvent::DocumentFailed {
                document: "sync".into(),
                message: "first".into()
            },
            ProgressEvent::RequestFailed {
                label: "sync".into(),
                message: "first".into()
            },
        ]
    );

    let workers = Arc::new(Mutex::new(Some(WorkerRegistry::new())));
    let records = Arc::new(Mutex::new(HashMap::new()));
    let (sender, receiver) = oneshot::channel();
    let completion = SyncCompletion::new(sender);
    {
        let mut registry = workers.lock().unwrap();
        let registry = registry.as_mut().unwrap();
        let task_id = registry
            .tasks
            .spawn(async { panic!("raw sync panic") })
            .id();
        registry
            .associations
            .insert(task_id, WorkerAssociation::Sync(completion.clone()));
    }
    tokio::task::yield_now().await;
    reap_workers(&workers, &records, &None).await;
    assert!(matches!(
        receiver.await.unwrap(),
        Err((StatusCode::CONFLICT, _))
    ));
    assert!(
        workers
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .associations
            .is_empty()
    );
    completion.complete(Err((StatusCode::CONFLICT, "ignored".into())));

    let (sender, receiver) = oneshot::channel();
    let completion = SyncCompletion::new(sender);
    {
        let mut registry = workers.lock().unwrap();
        let registry = registry.as_mut().unwrap();
        let task_id = registry.tasks.spawn(async {}).id();
        registry
            .associations
            .insert(task_id, WorkerAssociation::Sync(completion.clone()));
    }
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            reap_workers(&workers, &records, &None).await;
            if workers
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .associations
                .is_empty()
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(matches!(
        receiver.await.unwrap(),
        Err((StatusCode::CONFLICT, message)) if message == "task worker terminated unexpectedly"
    ));
    completion.complete(Err((StatusCode::CONFLICT, "ignored".into())));
}

#[tokio::test]
pub(crate) async fn sync_completion_handles_caught_panic_raw_join_and_closed_registry_once() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().to_owned();
    let slots = Arc::new(Semaphore::new(1));
    std::fs::create_dir(path.join("input")).unwrap();
    std::fs::write(path.join("result.zip.partial"), b"x").unwrap();
    let input = Arc::new(JobInput {
        root,
        _slot: slots.clone().acquire_owned().await.unwrap(),
        deadline: far_deadline(),
        stem: "input".into(),
        canonical_filename: "input.pdf".into(),
        kind: DocumentKind::Pdf,
        upload: path.join("upload.pdf"),
        options: Submit::default(),
    });
    let (sender, receiver) = oneshot::channel();
    finish_sync_worker(
        SyncWorkerGuard::new(input, SyncCompletion::new(sender)),
        async { panic!("caught") },
    )
    .await;
    assert!(
        matches!(receiver.await.unwrap(), Err((StatusCode::CONFLICT, message)) if message == "task worker panicked")
    );
    assert!(!path.exists());
    assert!(slots.try_acquire().is_ok());

    let root = tempfile::tempdir().unwrap();
    let path = root.path().to_owned();
    let slots = Arc::new(Semaphore::new(1));
    let input = Arc::new(JobInput {
        root,
        _slot: slots.clone().acquire_owned().await.unwrap(),
        deadline: far_deadline(),
        stem: "input".into(),
        canonical_filename: "input.pdf".into(),
        kind: DocumentKind::Pdf,
        upload: path.join("upload.pdf"),
        options: Submit::default(),
    });
    let (sender, receiver) = oneshot::channel();
    let guard = SyncWorkerGuard::new(input, SyncCompletion::new(sender));
    let workers = Arc::new(Mutex::new(Some(WorkerRegistry::new())));
    let records = Arc::new(Mutex::new(HashMap::new()));
    {
        let mut registry = workers.lock().unwrap();
        let registry = registry.as_mut().unwrap();
        let completion = guard.completion.clone();
        let id = registry
            .tasks
            .spawn(async move {
                let _guard = guard;
                panic!("outer")
            })
            .id();
        registry
            .associations
            .insert(id, WorkerAssociation::Sync(completion));
    }
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(1), receiver)
            .await
            .unwrap()
            .unwrap(),
        Err((StatusCode::CONFLICT, _))
    ));
    reap_workers(&workers, &records, &None).await;
    assert!(
        workers
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .associations
            .is_empty()
    );
    assert!(!path.exists() && slots.try_acquire().is_ok());

    let root = tempfile::tempdir().unwrap();
    let path = root.path().to_owned();
    let slots = Arc::new(Semaphore::new(1));
    let input = Arc::new(JobInput {
        root,
        _slot: slots.clone().acquire_owned().await.unwrap(),
        deadline: far_deadline(),
        stem: "input".into(),
        canonical_filename: "input.pdf".into(),
        kind: DocumentKind::Pdf,
        upload: path.join("upload.pdf"),
        options: Submit::default(),
    });
    let (sender, receiver) = oneshot::channel();
    let guard = SyncWorkerGuard::new(input, SyncCompletion::new(sender));
    let none = Arc::new(Mutex::new(None));
    let context = WorkerContext {
        gate: Arc::new(Semaphore::new(1)),
        route: OfficialPdfOptions::default(),
        env_formula: None,
        env_table: None,
        env_image_analysis: None,
        official_page_concurrency: 4,
        concurrency_model: ConcurrencyModel::Classic,
        office_workers: OfficeWorkers::new().unwrap(),
        raster_workers: RasterWorkers::default(),
        events: None,
        server_zip_cap: crate::DocumentLimitPolicy::defaults().server_zip_bytes,
        totals: crate::document_limits::OfficialDocumentTotals::from_options(
            &OfficialPdfOptions::default(),
        ),
        ooxml: crate::command::service::OoxmlLimits::default_resolved(),
        vlm_text_before_image: false,
        vlm_allow_truncated_content: false,
        vlm_allow_remote_images: false,
        vlm_allow_private_remote_images: false,
        http_config: VlmHttpConfig::default(),
        temperature_retry: false,
        test_http: None,
    };
    let guard = spawn_sync_worker(&none, context, guard, &None, "input".into()).unwrap_err();
    guard.discard();
    assert!(receiver.await.is_err());
    assert!(!path.exists() && slots.try_acquire().is_ok());

    let root = tempfile::tempdir().unwrap();
    let path = root.path().to_owned();
    let slots = Arc::new(Semaphore::new(1));
    let input = Arc::new(JobInput {
        root,
        _slot: slots.clone().acquire_owned().await.unwrap(),
        deadline: far_deadline(),
        stem: "input".into(),
        canonical_filename: "input.pdf".into(),
        kind: DocumentKind::Pdf,
        upload: path.join("upload.pdf"),
        options: Submit::default(),
    });
    let (sender, receiver) = oneshot::channel::<SyncOutcome>();
    drop(receiver);
    finish_sync_worker(
        SyncWorkerGuard::new(input, SyncCompletion::new(sender)),
        async {
            Ok(ResultFile {
                path: path.join("result.json"),
                content_type: "application/json",
                keepalive: None,
            })
        },
    )
    .await;
    assert!(!path.exists() && slots.try_acquire().is_ok());
}
