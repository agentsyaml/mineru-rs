use super::fixtures::nested_fixture;
use super::support::TestService;
use super::support::mixed_sync_form;
use super::support::mock;
use super::support::pdf_form;
use super::support::pdf_form_named;
use super::support::pdf_limits;
use super::support::post;
use super::support::test_service;
use super::support::test_service_one;
use super::support::test_service_with;
use super::support::wait_status;
use super::*;

#[tokio::test]
#[ignore = "full VLM API lifecycle integration e2e"]
pub(crate) async fn status_snapshots_preserve_times_filename_and_queue() {
    let model = mock(false, true).await;
    let service = test_service_one(pdf_limits(), 3).await;
    let tasks = futures_util::future::join_all((0..3).map(|index| {
        post(
            &service,
            pdf_form_named(
                &model.url,
                "0",
                "0",
                if index == 0 {
                    "Report.PDF"
                } else {
                    "input.pdf"
                },
            ),
        )
    }))
    .await;
    let mut tasks: Vec<serde_json::Value> =
        futures_util::future::join_all(tasks.into_iter().map(|r| async move {
            assert_eq!(r.status(), StatusCode::ACCEPTED);
            r.json().await.unwrap()
        }))
        .await;
    tasks.sort_by_key(|task| {
        task["task_id"]
            .as_str()
            .unwrap()
            .strip_prefix("local-")
            .unwrap()
            .parse::<u64>()
            .unwrap()
    });
    assert!(
        tasks
            .iter()
            .any(|task| task["file_names"] == json!(["Report.pdf"]))
    );
    assert!(tasks[2]["queued_ahead"].as_u64().unwrap() > 0);
    for task in &tasks {
        assert!(OffsetDateTime::parse(task["created_at"].as_str().unwrap(), &Rfc3339).is_ok());
    }
    tokio::time::timeout(Duration::from_secs(10), async {
        while model.state.entered.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        wait_status(tasks[0]["status_url"].as_str().unwrap(), "processing").await["status"],
        "processing"
    );
    assert_eq!(
        reqwest::get(tasks[1]["status_url"].as_str().unwrap())
            .await
            .unwrap()
            .json::<serde_json::Value>()
            .await
            .unwrap()["queued_ahead"],
        0
    );
    assert_eq!(
        reqwest::get(tasks[2]["status_url"].as_str().unwrap())
            .await
            .unwrap()
            .json::<serde_json::Value>()
            .await
            .unwrap()["queued_ahead"],
        1
    );
    assert_eq!(
        post(&service, pdf_form(&model.url, "0", "0"))
            .await
            .status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    model.state.block.store(false, Ordering::SeqCst);
    model.state.release.notify_waiters();
    for task in &tasks {
        let terminal = wait_status(task["status_url"].as_str().unwrap(), "completed").await;
        assert_eq!(terminal["queued_ahead"], 0);
        for field in ["created_at", "started_at", "completed_at"] {
            assert!(OffsetDateTime::parse(terminal[field].as_str().unwrap(), &Rfc3339).is_ok());
        }
    }
    service.stop().await;
    let _ = model.stop.send(());
    model.task.await.unwrap();

    let failed = mock(true, false).await;
    let service = test_service(pdf_limits(), 1).await;
    let task: serde_json::Value = post(&service, pdf_form(&failed.url, "0", "0"))
        .await
        .json()
        .await
        .unwrap();
    wait_status(task["status_url"].as_str().unwrap(), "failed").await;
    assert_eq!(
        reqwest::get(task["result_url"].as_str().unwrap())
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    for entry in std::fs::read_dir(&service.output).unwrap() {
        let path = entry.unwrap().path();
        assert!(
            !path.join("result.zip").exists()
                && !path.join("result.zip.partial").exists()
                && !path.join("input").exists()
        );
    }
    service.stop().await;
    let _ = failed.stop.send(());
    failed.task.await.unwrap();
}

#[tokio::test]
#[ignore = "full VLM API lifecycle integration e2e"]
pub(crate) async fn protocol2_terminal_pressure_evicts_completed_record_over_http() {
    let model = mock(false, false).await;
    let service = test_service(pdf_limits(), 1).await;
    let first: serde_json::Value = post(&service, pdf_form(&model.url, "0", "0"))
        .await
        .json()
        .await
        .unwrap();
    wait_status(first["status_url"].as_str().unwrap(), "completed").await;
    let second: serde_json::Value = post(&service, pdf_form(&model.url, "0", "0"))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        reqwest::get(first["status_url"].as_str().unwrap())
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    wait_status(second["status_url"].as_str().unwrap(), "completed").await;
    service.stop().await;
    let _ = model.stop.send(());
    model.task.await.unwrap();
}

#[tokio::test]
#[ignore = "full VLM API lifecycle integration e2e"]
pub(crate) async fn protocol2_retention_cleanup_removes_record_and_tempdir() {
    let model = mock(false, false).await;
    let service = test_service_with(
        pdf_limits(),
        1,
        1,
        VlmHttpConfig {
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            http_timeout: Duration::from_secs(10),
            connect_timeout: Duration::from_secs(1),
            ..Default::default()
        },
        Duration::from_millis(30),
        Duration::from_millis(10),
    )
    .await;
    let task: serde_json::Value = post(&service, pdf_form(&model.url, "0", "0"))
        .await
        .json()
        .await
        .unwrap();
    wait_status(task["status_url"].as_str().unwrap(), "completed").await;
    assert_eq!(std::fs::read_dir(&service.output).unwrap().count(), 1);
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if reqwest::get(task["status_url"].as_str().unwrap())
                .await
                .unwrap()
                .status()
                == StatusCode::NOT_FOUND
                && std::fs::read_dir(&service.output).unwrap().count() == 0
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    service.stop().await;
    let _ = model.stop.send(());
    model.task.await.unwrap();
}

#[tokio::test]
#[ignore = "full VLM API lifecycle integration e2e"]
pub(crate) async fn protocol2_shutdown_waits_for_active_service_worker() {
    let model = mock(false, true).await;
    let service = test_service_one(pdf_limits(), 1).await;
    let submitted: serde_json::Value = post(&service, pdf_form(&model.url, "0", "0"))
        .await
        .json()
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        while model.state.entered.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    wait_status(submitted["status_url"].as_str().unwrap(), "processing").await;
    let TestService {
        output,
        root,
        stop,
        mut task,
        ..
    } = service;
    assert_eq!(std::fs::read_dir(&output).unwrap().count(), 1);
    stop.send(()).unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut task)
            .await
            .is_err()
    );
    assert_eq!(std::fs::read_dir(&output).unwrap().count(), 1);
    model.state.block.store(false, Ordering::SeqCst);
    model.state.release.notify_waiters();
    assert!(
        tokio::time::timeout(Duration::from_secs(10), task)
            .await
            .unwrap()
            .unwrap()
            .is_ok()
    );
    assert_eq!(std::fs::read_dir(&output).unwrap().count(), 0);
    drop(root);
    let _ = model.stop.send(());
    model.task.await.unwrap();
}

#[tokio::test]
#[ignore = "full VLM API lifecycle integration e2e"]
pub(crate) async fn shutdown_orders_worker_registries_before_records() {
    let model = mock(false, true).await;
    let root = tempfile::tempdir().unwrap();
    let output = root.path().join("tasks");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = oneshot::channel();
    let (probe, mut phases) = tokio::sync::mpsc::unbounded_channel();
    let events = Arc::new(Mutex::new(Vec::new()));
    let config = ServiceConfig::new(1, output, OfficialPdfOptions::default(), None, None)
        .unwrap()
        .test_limits(pdf_limits(), 1, RETENTION, CLEANUP_INTERVAL)
        .test_http(VlmHttpConfig {
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            http_timeout: Duration::from_secs(10),
            connect_timeout: Duration::from_secs(1),
            ..Default::default()
        })
        .test_shutdown_probe(probe)
        .progress_callback({
            let events = events.clone();
            Arc::new(move |event| events.lock().unwrap().push(event))
        });
    let server = tokio::spawn(serve(listener, config, async move {
        let _ = stopped.await;
    }));
    let service = TestService {
        base,
        output: root.path().join("tasks"),
        root,
        stop,
        task: server,
    };
    tokio::time::timeout(Duration::from_secs(1), async {
        while events.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
    assert!(matches!(
        events.lock().unwrap().first(),
        Some(ProgressEvent::ServerStarted { .. })
    ));
    let task: serde_json::Value = post(&service, pdf_form(&model.url, "0", "0"))
        .await
        .json()
        .await
        .unwrap();
    wait_status(task["status_url"].as_str().unwrap(), "processing").await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while model.state.entered.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let TestService {
        root,
        stop,
        task: server,
        ..
    } = service;
    stop.send(()).unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(100), phases.recv())
            .await
            .is_err()
    );
    model.state.block.store(false, Ordering::SeqCst);
    model.state.release.notify_waiters();
    for expected in ["service_workers", "office", "raster", "records"] {
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(10), phases.recv())
                .await
                .unwrap(),
            Some(expected)
        );
    }
    assert!(server.await.unwrap().is_ok());
    assert!(matches!(
        events.lock().unwrap().first(),
        Some(ProgressEvent::ServerStarted { .. })
    ));
    assert!(matches!(
        events.lock().unwrap().last(),
        Some(ProgressEvent::ServerStopped)
    ));
    drop(root);
    let _ = model.stop.send(());
    model.task.await.unwrap();
}

#[tokio::test]
#[ignore = "full VLM API lifecycle integration e2e"]
pub(crate) async fn file_parse_shares_slots_gate_survives_disconnect_and_shutdown() {
    let model = mock(false, true).await;
    let root = tempfile::tempdir().unwrap();
    let output = root.path().join("tasks");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = oneshot::channel();
    let (probe, mut phases) = tokio::sync::mpsc::unbounded_channel();
    let config = ServiceConfig::new(1, output.clone(), OfficialPdfOptions::default(), None, None)
        .unwrap()
        .test_limits(pdf_limits(), 2, RETENTION, CLEANUP_INTERVAL)
        .test_http(VlmHttpConfig {
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            http_timeout: Duration::from_secs(10),
            connect_timeout: Duration::from_secs(1),
            ..Default::default()
        })
        .test_shutdown_probe(probe);
    let server = tokio::spawn(serve(listener, config, async move {
        let _ = stopped.await;
    }));
    let service = TestService {
        base: base.clone(),
        output: output.clone(),
        root,
        stop,
        task: server,
    };
    let model_url = model.url.clone();
    let sync = tokio::spawn(async move {
        reqwest::Client::new()
            .post(format!("{base}/file_parse"))
            .multipart(mixed_sync_form(
                &model_url,
                "input.pdf",
                nested_fixture(),
                true,
            ))
            .send()
            .await
    });
    tokio::time::timeout(Duration::from_secs(10), async {
        while model.state.entered.load(Ordering::SeqCst) == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    let task: serde_json::Value = post(&service, pdf_form(&model.url, "0", "0"))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(task["status"], "pending");
    assert!(task["started_at"].is_null());
    let response = post(&service, pdf_form(&model.url, "0", "0")).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        response.json::<serde_json::Value>().await.unwrap()["detail"],
        "task capacity is full"
    );

    sync.abort();
    assert!(sync.await.unwrap_err().is_cancelled());
    assert!(output.exists());
    assert!(std::fs::read_dir(&output).unwrap().count() > 0);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), phases.recv())
            .await
            .is_err()
    );

    let TestService {
        root,
        stop,
        task: server,
        ..
    } = service;
    stop.send(()).unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(100), phases.recv())
            .await
            .is_err()
    );
    model.state.block.store(false, Ordering::SeqCst);
    model.state.release.notify_waiters();
    for expected in ["service_workers", "office", "raster", "records"] {
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(10), phases.recv())
                .await
                .unwrap(),
            Some(expected)
        );
    }
    assert!(server.await.unwrap().is_ok());
    assert_eq!(std::fs::read_dir(&output).unwrap().count(), 0);
    drop(root);
    let _ = model.stop.send(());
    model.task.await.unwrap();
}
