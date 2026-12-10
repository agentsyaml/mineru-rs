use super::*;

#[cfg(unix)]
#[tokio::test]
async fn persistent_worker_reuses_one_pid_and_keeps_bundles_independent() {
    let temp = tempfile::tempdir().unwrap();
    let (script, log, starts, _, startup) = persistent_fixture(temp.path(), "success");
    let config = persistent_config(temp.path());
    let worker = OfficialPersistentWorker::new(Some(script), config.clone()).unwrap();
    assert!(!starts.exists(), "persistent startup must be lazy");

    let first = worker
        .run(
            b"first",
            "pdf",
            persistent_request(temp.path(), &config, "first", "standard"),
            Instant::now() + Duration::from_secs(60),
        )
        .await
        .unwrap();
    let first_markdown = std::fs::read_to_string(first.path().join("markdown.md")).unwrap();
    drop(first);

    let second = worker
        .run(
            b"second",
            "pdf",
            persistent_request(temp.path(), &config, "second", "standard"),
            Instant::now() + Duration::from_secs(60),
        )
        .await
        .unwrap();
    let second_markdown = std::fs::read_to_string(second.path().join("markdown.md")).unwrap();
    drop(second);
    worker.shutdown().await.unwrap();

    assert_eq!(first_markdown, "request-1\n");
    assert_eq!(second_markdown, "request-2\n");
    let startup: Value = serde_json::from_slice(&std::fs::read(startup).unwrap()).unwrap();
    assert_eq!(startup["type"], "start");
    assert_eq!(startup["protocol"], PERSISTENT_PROTOCOL);
    assert_eq!(startup["package_version"], PACKAGE_VERSION);
    assert_eq!(startup["schema_version"], SCHEMA_VERSION);
    assert_eq!(
        startup["model_base_dir"],
        temp.path().join("models").to_str().unwrap()
    );
    assert_eq!(
        startup["config"],
        temp.path().join("config.toml").to_str().unwrap()
    );
    assert_eq!(startup["vlm_api_key"], "test-key");
    assert_eq!(startup["vlm_model"], "test-model");
    assert_eq!(startup["capabilities"], persistent_capabilities(&config));
    assert_eq!(std::fs::read_to_string(starts).unwrap(), "1");
    let entries = std::fs::read_to_string(log).unwrap();
    let entries = entries.lines().collect::<Vec<_>>();
    assert_eq!(entries.len(), 2);
    let first_parts = entries[0].split_whitespace().collect::<Vec<_>>();
    let second_parts = entries[1].split_whitespace().collect::<Vec<_>>();
    assert_eq!(first_parts[0], second_parts[0]);
    assert_eq!(first_parts[1..], ["first", "1"]);
    assert_eq!(second_parts[1..], ["second", "2"]);
}

#[cfg(unix)]
#[tokio::test]
async fn persistent_worker_restarts_only_after_crash_without_retrying_request() {
    let temp = tempfile::tempdir().unwrap();
    let (script, log, starts, _, _) = persistent_fixture(temp.path(), "crash-once");
    let config = persistent_config(temp.path());
    let worker = OfficialPersistentWorker::new(Some(script), config.clone()).unwrap();
    let first = worker
        .run(
            b"first",
            "pdf",
            persistent_request(temp.path(), &config, "crashed", "standard"),
            Instant::now() + Duration::from_secs(60),
        )
        .await;
    assert!(first.is_err());

    let second = worker
        .run(
            b"second",
            "pdf",
            persistent_request(temp.path(), &config, "recovered", "standard"),
            Instant::now() + Duration::from_secs(60),
        )
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(second.path().join("markdown.md")).unwrap(),
        "request-1\n"
    );
    drop(second);
    worker.shutdown().await.unwrap();

    assert_eq!(std::fs::read_to_string(starts).unwrap(), "2");
    let entries = std::fs::read_to_string(log).unwrap();
    let entries = entries.lines().collect::<Vec<_>>();
    assert_eq!(
        entries.len(),
        2,
        "the committed request must not be retried"
    );
    assert_ne!(
        entries[0].split_whitespace().next(),
        entries[1].split_whitespace().next()
    );
}

#[cfg(unix)]
#[tokio::test]
async fn persistent_worker_cancellation_kills_group_and_allows_new_session() {
    let temp = tempfile::tempdir().unwrap();
    let (script, log, starts, pids, _) = persistent_fixture(temp.path(), "hang-first");
    let config = persistent_config(temp.path());
    let worker = Arc::new(OfficialPersistentWorker::new(Some(script), config.clone()).unwrap());
    let task_worker = Arc::clone(&worker);
    let request = persistent_request(temp.path(), &config, "cancelled", "standard");
    let task = tokio::spawn(async move {
        task_worker
            .run(
                b"first",
                "pdf",
                request,
                Instant::now() + Duration::from_secs(120),
            )
            .await
    });
    wait_for_file(&pids).await;
    assert!(!task.is_finished(), "request timed out before caller abort");
    task.abort();
    assert!(
        matches!(task.await, Err(error) if error.is_cancelled()),
        "caller abort must cancel the request future"
    );
    assert_pids_dead(&pids).await;

    let second = worker
        .run(
            b"second",
            "pdf",
            persistent_request(temp.path(), &config, "after-cancel", "standard"),
            Instant::now() + Duration::from_secs(60),
        )
        .await
        .unwrap();
    drop(second);
    worker.shutdown().await.unwrap();
    assert_eq!(std::fs::read_to_string(starts).unwrap(), "2");
    let entries = std::fs::read_to_string(log).unwrap();
    let entries = entries.lines().collect::<Vec<_>>();
    assert_eq!(entries.len(), 2);
    assert_ne!(
        entries[0].split_whitespace().next(),
        entries[1].split_whitespace().next()
    );
}

#[cfg(unix)]
#[tokio::test]
async fn persistent_worker_drains_stderr_and_keeps_document_errors_reusable() {
    let temp = tempfile::tempdir().unwrap();
    let (script, _, starts, _, _) = persistent_fixture(temp.path(), "stderr-error-once");
    let config = persistent_config(temp.path());
    let worker = OfficialPersistentWorker::new(Some(script), config.clone()).unwrap();
    let first = worker
        .run(
            b"first",
            "pdf",
            persistent_request(temp.path(), &config, "document-error", "standard"),
            Instant::now() + Duration::from_secs(60),
        )
        .await;
    let first = match first {
        Err(error) => error,
        Ok(_) => panic!("document error fixture unexpectedly succeeded"),
    };
    assert!(first.contains("document failed"));
    assert!(first.contains("first-request-stderr"));

    let second = worker
        .run(
            b"second",
            "pdf",
            persistent_request(temp.path(), &config, "document-ok", "standard"),
            Instant::now() + Duration::from_secs(60),
        )
        .await
        .unwrap();
    drop(second);
    worker.shutdown().await.unwrap();
    assert_eq!(std::fs::read_to_string(starts).unwrap(), "1");
}

#[cfg(unix)]
#[tokio::test]
async fn persistent_worker_fails_closed_on_handshake_frame_and_protocol_errors() {
    for mode in ["bad-handshake", "bad-result", "oversize"] {
        let temp = tempfile::tempdir().unwrap();
        let (script, _, _, _, _) = persistent_fixture(temp.path(), mode);
        let config = persistent_config(temp.path());
        let worker = OfficialPersistentWorker::new(Some(script), config.clone()).unwrap();
        let result = worker
            .run(
                b"input",
                "pdf",
                persistent_request(temp.path(), &config, "bad", "standard"),
                Instant::now() + Duration::from_secs(60),
            )
            .await;
        assert!(result.is_err(), "mode={mode} must fail closed");
        worker.shutdown().await.unwrap();
    }
}

#[cfg(unix)]
#[tokio::test]
async fn persistent_worker_shutdown_reaps_an_active_owner() {
    let temp = tempfile::tempdir().unwrap();
    let (script, _, _, pids, _) = persistent_fixture(temp.path(), "hang-first");
    let config = persistent_config(temp.path());
    let worker = Arc::new(OfficialPersistentWorker::new(Some(script), config.clone()).unwrap());
    let task_worker = Arc::clone(&worker);
    let task = tokio::spawn(async move {
        task_worker
            .run(
                b"input",
                "pdf",
                persistent_request(Path::new("unused"), &config, "shutdown", "standard"),
                Instant::now() + Duration::from_secs(120),
            )
            .await
    });
    wait_for_file(&pids).await;
    assert!(
        !task.is_finished(),
        "request timed out before worker shutdown"
    );
    worker.shutdown().await.unwrap();
    assert!(task.await.unwrap().is_err());
    assert_pids_dead(&pids).await;
}

#[cfg(unix)]
#[tokio::test]
async fn persistent_worker_drop_reaps_an_idle_owner() {
    let temp = tempfile::tempdir().unwrap();
    let (script, _, _, pids, _) = persistent_fixture(temp.path(), "success");
    let config = persistent_config(temp.path());
    let worker = OfficialPersistentWorker::new(Some(script), config.clone()).unwrap();
    let bundle = worker
        .run(
            b"input",
            "pdf",
            persistent_request(temp.path(), &config, "drop", "standard"),
            Instant::now() + Duration::from_secs(60),
        )
        .await
        .unwrap();
    drop(bundle);
    drop(worker);
    assert_pids_dead(&pids).await;
}
