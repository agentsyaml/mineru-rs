use crate::mock::{Mock, chat, models};
#[cfg(unix)]
use crate::signals::{SIGTERM, signal};
use crate::support::{SERIAL, health, spawn};
use axum::{
    Router,
    routing::{get, post},
};
use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Mutex as TokioMutex, oneshot};

#[tokio::test]
#[ignore = "process-level API server e2e"]
async fn active_worker_drains_before_exit() {
    let _lock = SERIAL.get_or_init(|| TokioMutex::new(())).lock().await;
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
                .with_state(mock.clone()),
        )
        .with_graceful_shutdown(async {
            let _ = stop_rx.await;
        })
        .await
        .unwrap();
    });
    let (mut server, port) = spawn("127.0.0.1", &[("MINERU_API_SHUTDOWN_ON_STDIN_EOF", "1")]);
    health(&mut server, port).await;
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pdf/minimal.pdf");
    let form = reqwest::multipart::Form::new()
        .text("backend", "vlm-http-client")
        .text("server_url", base)
        .text("formula_enable", "false")
        .text("table_enable", "false")
        .text("image_analysis", "false")
        .part(
            "files",
            reqwest::multipart::Part::file(file)
                .await
                .unwrap()
                .file_name("input.pdf")
                .mime_str("application/pdf")
                .unwrap(),
        );
    assert_eq!(
        tokio::time::timeout(
            Duration::from_secs(5),
            reqwest::Client::new()
                .post(format!("http://127.0.0.1:{port}/tasks"))
                .multipart(form)
                .send(),
        )
        .await
        .unwrap()
        .unwrap()
        .status(),
        reqwest::StatusCode::ACCEPTED
    );
    tokio::time::timeout(Duration::from_secs(30), entered_rx)
        .await
        .unwrap()
        .unwrap();
    assert!(
        std::fs::read_dir(server.cwd.path().join("output"))
            .unwrap()
            .next()
            .is_some()
    );
    #[cfg(unix)]
    signal(server.child.id(), SIGTERM);
    #[cfg(not(unix))]
    server.close_stdin();
    server.alive_after(Duration::from_millis(200)).await;
    release_tx.send(()).unwrap();
    assert!(server.exit(Duration::from_secs(30)).await.success());
    let diagnostics = server.diagnostics();
    let events: Vec<_> = diagnostics
        .lines()
        .filter(|line| {
            line.starts_with("server started:")
                || line.starts_with("request accepted:")
                || line.starts_with("document started:")
                || line.starts_with("document prepared:")
                || line.starts_with("document page completed:")
                || line.starts_with("document completed:")
                || line.starts_with("request completed:")
                || line.starts_with("server stopped:")
        })
        .collect();
    assert_eq!(
        events,
        vec![
            format!(
                "server started: http://127.0.0.1:{port}: health=http://127.0.0.1:{port}/health"
            ),
            "request accepted: local-1".into(),
            "document started: input".into(),
            "document prepared: input".into(),
            "document page completed: input: page=0 completed=1/1".into(),
            "document completed: input".into(),
            "request completed: local-1".into(),
            "server stopped: server".into(),
        ]
    );
    assert!(chats.load(Ordering::SeqCst) >= 1);
    assert!(
        std::fs::read_dir(server.cwd.path().join("output"))
            .unwrap()
            .next()
            .is_none()
    );
    let _ = stop_tx.send(());
    mock_task.await.unwrap();
}
