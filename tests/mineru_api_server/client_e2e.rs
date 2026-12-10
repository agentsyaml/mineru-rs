use crate::mock::{Mock, chat, models};
use crate::support::{SERIAL, Server, health, reserve_port, scrub};
use axum::{
    Router,
    routing::{get, post},
};
use serde_json::{Value, json};
use std::{
    path::Path,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Mutex as TokioMutex, oneshot};

#[cfg(feature = "office")]
#[tokio::test]
#[ignore = "process-level API server e2e"]
async fn canonical_client_consumes_real_api_server_zip_and_publishes_layout() {
    let _lock = SERIAL.get_or_init(|| TokioMutex::new(())).lock().await;
    let _office_convert = env!("CARGO_BIN_EXE_mineru-office-convert");
    let (entered_tx, entered_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    let mock = Mock {
        entered: Arc::new(Mutex::new(Some(entered_tx))),
        release: Arc::new(TokioMutex::new(Some(release_rx))),
        chats: Arc::new(AtomicUsize::new(0)),
    };
    let chats = mock.chats.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    let mock_task = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new()
                .route("/v1/models", get(models))
                .route("/v1/chat/completions", post(chat))
                .with_state(mock),
        )
        .with_graceful_shutdown(async {
            let _ = stop_rx.await;
        })
        .await
        .unwrap();
    });
    let port = reserve_port();
    let mut server = Server::start_at(
        "127.0.0.1",
        port,
        &[
            ("MINERU_API_OUTPUT_ROOT", "server-output"),
            ("MINERU_API_MAX_CONCURRENT_REQUESTS", "1"),
            ("MINERU_API_SHUTDOWN_ON_STDIN_EOF", "1"),
            ("MINERU_LOG_LEVEL", "INFO"),
            ("MINERU_VL_SERVER", &base),
            ("MINERU_VL_MODEL_NAME", "mock"),
        ],
    );
    health(&mut server, port).await;
    let health: Value = reqwest::Client::new()
        .get(format!("http://127.0.0.1:{port}/health"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        health,
        json!({"status":"healthy","protocol_version":2,"max_concurrent_requests":1,"processing_window_size":64,"task_count":0})
    );
    let server_output = server.cwd.path().join("server-output");
    assert!(server_output.is_dir() && std::fs::read_dir(&server_output).unwrap().next().is_none());

    let client_dir = tempfile::tempdir().unwrap();
    let document = client_dir.path().join("document.pdf");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pdf/minimal.pdf"),
        &document,
    )
    .unwrap();
    let client_output = client_dir.path().join("client-output");
    let api_url = format!("http://127.0.0.1:{port}");
    release_tx.send(()).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_mineru"));
    scrub(&mut command);
    for key in [
        "MINERU_TASK_RESULT_TIMEOUT_SECONDS",
        "MINERU_TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS",
        "MINERU_OFFICE_FAKE_CHILD",
        "MINERU_OFFICE_FAKE_MODE",
        "MINERU_OFFICE_FAKE_READY",
    ] {
        command.env_remove(key);
    }
    command
        .args([
            "-p",
            document.to_str().unwrap(),
            "-o",
            client_output.to_str().unwrap(),
            "--api-url",
            &api_url,
            "--start",
            "0",
            "--end",
            "0",
            "--formula",
            "false",
            "--table",
            "false",
            "--image-analysis",
            "false",
        ])
        .env("MINERU_API_MAX_CONCURRENT_REQUESTS", "1")
        .env("MINERU_TASK_RESULT_TIMEOUT_SECONDS", "30")
        .env("MINERU_TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS", "30")
        .env("MINERU_LOG_LEVEL", "INFO");
    let client = tokio::task::spawn_blocking(move || command.output())
        .await
        .unwrap();
    let output_was_nonempty = std::fs::read_dir(&server_output).unwrap().next().is_some();
    server.close_stdin();
    let server_status = server.exit(Duration::from_secs(30)).await;
    let diagnostics = server.diagnostics();
    let _ = stop_tx.send(());
    let mock_status = tokio::time::timeout(Duration::from_secs(5), mock_task).await;

    let client = client.unwrap();
    let stdout = String::from_utf8_lossy(&client.stdout);
    let stderr = String::from_utf8_lossy(&client.stderr);
    assert!(client.status.success(), "{stderr}");
    assert!(stdout.is_empty(), "{stdout}");
    for event in ["submitted", "downloading", "extracting", "completed"] {
        assert!(
            stderr.contains(&format!("{event}: task#1 [document]")),
            "{stderr}"
        );
    }
    assert!(!stderr.contains("api warning:") && !stderr.contains("api failed:"));
    assert!(
        !stderr.lines().any(|line| line.starts_with("failed:")),
        "{stderr}"
    );
    assert!(
        tokio::time::timeout(Duration::from_secs(5), entered_rx)
            .await
            .unwrap()
            .is_ok()
    );
    assert!(chats.load(Ordering::SeqCst) >= 1);
    assert!(mock_status.is_ok() && mock_status.unwrap().is_ok());
    for file in [
        client_output.join("document/vlm/document_middle.json"),
        client_output.join("document/vlm/document_origin.pdf"),
        client_output.join("document/vlm/document_layout.pdf"),
    ] {
        assert!(file.is_file(), "missing {}", file.display());
    }
    let middle: Value = serde_json::from_slice(
        &std::fs::read(client_output.join("document/vlm/document_middle.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(middle["pdf_info"][0]["page_idx"], 0);
    assert!(
        middle["pdf_info"][0]["preproc_blocks"][0]["bbox"]
            .as_array()
            .is_some_and(|bbox| bbox.len() == 4)
    );
    let layout =
        lopdf::Document::load(client_output.join("document/vlm/document_layout.pdf")).unwrap();
    assert_eq!(layout.get_pages().len(), 1);
    assert!(output_was_nonempty);
    assert!(server_status.success(), "{diagnostics}");
    for event in [
        "request accepted: local-1",
        "document completed: document",
        "request completed: local-1",
        "server stopped: server",
    ] {
        assert!(diagnostics.contains(event), "{diagnostics}");
    }
    assert!(std::fs::read_dir(&server_output).unwrap().next().is_none());
}
