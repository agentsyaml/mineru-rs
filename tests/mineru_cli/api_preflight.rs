use crate::cli_support::*;
use crate::mock_support::*;

#[tokio::test]
#[ignore = "CLI process contract e2e"]
async fn api_client_side_output_rejection_precedes_input_and_network() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let api_url = format!("http://{}", listener.local_addr().unwrap());
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(dir.path().join("missing.pdf"))
        .args(["-o"])
        .arg(&output)
        .args([
            "--api-url",
            &api_url,
            "--client-side-output-generation",
            "true",
        ]);
    let result = command(cmd).await;
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert_eq!(
        unstamped(&result.stderr),
        ["failed: client-side output generation is unsupported"]
    );
    assert!(!output.exists());
    assert!(!String::from_utf8_lossy(&result.stderr).contains("missing.pdf"));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[tokio::test]
#[ignore = "CLI process contract e2e"]
async fn api_concurrency_env_rejection_precedes_input_and_network() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let api_url = format!("http://{}", listener.local_addr().unwrap());
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(dir.path().join("missing.pdf"))
        .args(["-o"])
        .arg(&output)
        .args(["--api-url", &api_url])
        .env("MINERU_API_MAX_CONCURRENT_REQUESTS", "0");
    let result = command(cmd).await;
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert_eq!(
        unstamped(&result.stderr),
        ["failed: MINERU_API_MAX_CONCURRENT_REQUESTS must be greater than zero"]
    );
    assert!(!output.exists());
    assert!(!String::from_utf8_lossy(&result.stderr).contains("missing.pdf"));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[tokio::test]
#[ignore = "CLI process contract e2e"]
async fn invalid_log_level_fails_before_network_or_output() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out");
    let (url, seen) = mock().await;
    let mut cmd = mineru();
    cmd.args(["-p", "tests/fixtures/pdf/minimal.pdf", "-o"])
        .arg(&output)
        .args(["--url", &url])
        .env("MINERU_LOG_LEVEL", "Bearer secret");
    let result = command(cmd).await;
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert_eq!(result.stderr, b"invalid MINERU_LOG_LEVEL\n");
    assert!(!output.exists());
    assert!(seen.0.lock().unwrap().is_empty());
}

#[test]
#[ignore = "full CLI/PDF network-failure process e2e"]
fn unsupported_file_is_accepted_when_a_pdf_exists() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy("tests/fixtures/pdf/minimal.pdf", dir.path().join("a.pdf")).unwrap();
    std::fs::write(dir.path().join("note.txt"), "x").unwrap();
    // Connection is intentionally invalid: reaching it proves enumeration accepted the PDF.
    let output_root = tempfile::tempdir().unwrap();
    let output = mineru()
        .args(["-p"])
        .arg(dir.path())
        .args(["-o"])
        .arg(output_root.path())
        .args(["--url", "http://127.0.0.1:1"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("note.txt"));
}

#[test]
#[ignore = "CLI process contract e2e"]
fn parser_rejects_noop_flags() {
    let status = mineru()
        .args(["-p", "x", "-o", "y", "--backend", "x"])
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(2));
    // --log-level and --batch-size are real options now; they must parse (and fail on input,
    // not on the option spelling) instead of being rejected as no-ops.
    let status = mineru()
        .args(["-p", "x", "-o", "y", "--log-level", "debug"])
        .status()
        .unwrap();
    assert_ne!(status.code(), Some(2));
    let status = mineru()
        .args(["-p", "x", "-o", "y", "--batch-size", "4"])
        .status()
        .unwrap();
    assert_ne!(status.code(), Some(2));
}
