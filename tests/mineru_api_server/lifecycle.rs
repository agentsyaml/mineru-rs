use crate::support::{SERIAL, Server, health, pre_body_policy, reserve_port, run_help, spawn};
use std::{net::TcpListener, time::Duration};
use tokio::sync::Mutex as TokioMutex;

#[tokio::test]
#[ignore = "process-level API server e2e"]
async fn help_health_cwd_and_eof() {
    let _lock = SERIAL.get_or_init(|| TokioMutex::new(())).lock().await;
    let (status, stdout, stderr) = run_help();
    assert!(status.success(), "{}", String::from_utf8_lossy(&stderr));
    let text = String::from_utf8(stdout).unwrap();
    assert!(text.contains("--host") && text.contains("--port"));
    let (mut server, port) = spawn(
        "127.0.0.1",
        &[
            ("MINERU_API_SHUTDOWN_ON_STDIN_EOF", "1"),
            ("MINERU_LOG_LEVEL", "iNfO"),
        ],
    );
    health(&mut server, port).await;
    let output = server.cwd.path().join("output");
    assert!(output.is_dir() && std::fs::read_dir(&output).unwrap().next().is_none());
    server.close_stdin();
    assert!(server.exit(Duration::from_secs(10)).await.success());
    assert_eq!(
        server.diagnostics().lines().collect::<Vec<_>>(),
        vec![
            format!(
                "server started: http://127.0.0.1:{port}: health=http://127.0.0.1:{port}/health"
            ),
            "server stopped: server".into(),
        ]
    );
}

#[tokio::test]
#[ignore = "process-level API server e2e"]
async fn invalid_log_level_exits_before_bind_or_output() {
    let _lock = SERIAL.get_or_init(|| TokioMutex::new(())).lock().await;
    let port = reserve_port();
    let mut server = Server::start_at(
        "127.0.0.1",
        port,
        &[("MINERU_LOG_LEVEL", "raw-secret-invalid")],
    );
    assert!(!server.exit(Duration::from_secs(10)).await.success());
    assert_eq!(server.diagnostics(), "invalid MINERU_LOG_LEVEL\n");
    assert!(!server.cwd.path().join("output").exists());
    TcpListener::bind(("127.0.0.1", port)).unwrap();
}

#[tokio::test]
#[ignore = "process-level API server e2e"]
async fn public_bind_matrix() {
    let _lock = SERIAL.get_or_init(|| TokioMutex::new(())).lock().await;
    let mut bad = Server::start_at("0.0.0.0", reserve_port(), &[]);
    assert!(!bad.exit(Duration::from_secs(10)).await.success());
    assert!(
        bad.diagnostics()
            .contains("--host must be a loopback IP address")
    );
    for (allow, expected) in [
        (
            false,
            (
                400,
                r#"{"detail":"public HTTP-client requests are disabled"}"#,
            ),
        ),
        (
            true,
            (422, r#"{"detail":"exactly one document is required"}"#),
        ),
    ] {
        let mut envs = vec![
            ("MINERU_API_PUBLIC_BIND_EXPOSED", "1"),
            ("MINERU_API_SHUTDOWN_ON_STDIN_EOF", "1"),
        ];
        if allow {
            envs.push(("MINERU_API_ALLOW_PUBLIC_HTTP_CLIENT", "1"));
        }
        let (mut server, port) = spawn("0.0.0.0", &envs);
        health(&mut server, port).await;
        if allow {
            let response = tokio::time::timeout(
                Duration::from_secs(3),
                reqwest::Client::new()
                    .post(format!("http://127.0.0.1:{port}/tasks"))
                    .multipart(reqwest::multipart::Form::new().text("backend", "vlm-http-client"))
                    .send(),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(response.status().as_u16(), expected.0);
            assert_eq!(response.text().await.unwrap(), expected.1);
        } else {
            let (status, body) = pre_body_policy(port).await;
            assert_eq!(status, expected.0);
            assert_eq!(body, expected.1);
        }
        server.close_stdin();
        assert!(server.exit(Duration::from_secs(10)).await.success());
    }
}
