use crate::cli_support::*;
use crate::mock_support::*;

#[tokio::test]
#[ignore = "CLI process contract e2e"]
async fn malformed_core_flags_and_env_fail_before_network_or_output() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let (url, seen) = mock().await;
    let cases: Vec<(&[&str], &str)> = vec![
        (
            &["--processing-window-size", "0"],
            "MINERU_PROCESSING_WINDOW_SIZE",
        ),
        (&["--batch-size", "0"], "MINERU_BATCH_SIZE"),
        (&["--render-workers", "+5"], "MINERU_PDF_RENDER_THREADS"),
        (
            &["--http-retry-backoff-factor", "NaN"],
            "MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR",
        ),
        (
            &["--http-max-concurrency", "184467440737095516160"],
            "MINERU_VLM_HTTP_CONCURRENCY",
        ),
    ];
    for (index, (extra, needle)) in cases.into_iter().enumerate() {
        let output = dir.path().join(format!("case-{index}"));
        let mut cmd = mineru();
        cmd.args(["-p"])
            .arg(&pdf)
            .args(["-o"])
            .arg(&output)
            .args(["--url", &url])
            .args(extra);
        let result = command(cmd).await;
        assert!(!result.status.success(), "{extra:?}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains(needle), "{extra:?}: {stderr}");
        assert!(!output.exists(), "{extra:?}");
    }
    let output = dir.path().join("env-bad");
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(&pdf)
        .args(["-o"])
        .arg(&output)
        .args(["--url", &url])
        .env("MINERU_MAX_PAGE_PIXELS", "1e6");
    let result = command(cmd).await;
    assert!(!result.status.success());
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("MINERU_MAX_PAGE_PIXELS"), "{stderr}");
    assert!(!output.exists());
    assert!(seen.0.lock().unwrap().is_empty());

    // Strict boolean grammar: `1`/`yes`/`on` are rejected, not silently treated as false.
    for (env_name, value) in [
        ("MINERU_FORMULA_ENABLE", "1"),
        ("MINERU_TABLE_ENABLE", "yes"),
        ("MINERU_IMAGE_ANALYSIS_ENABLE", "on"),
        ("MINERU_VL_DEBUG_ENABLE", ""),
    ] {
        let output = dir.path().join("env-bool-bad");
        let mut cmd = mineru();
        cmd.args(["-p"])
            .arg(&pdf)
            .args(["-o"])
            .arg(&output)
            .args(["--url", &url])
            .env(env_name, value);
        let result = command(cmd).await;
        assert!(!result.status.success(), "{env_name}={value}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains(env_name), "{env_name}: {stderr}");
        assert!(!output.exists(), "{env_name}={value}");
    }
    assert!(seen.0.lock().unwrap().is_empty());
}

#[tokio::test]
#[ignore = "full CLI/API/PDF request-and-output process e2e"]
async fn boolean_env_and_flags_reach_the_route_with_strict_precedence() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    // Env-disabled semantics suppress all three semantic candidates: one layout request only.
    let (url, seen) = mock_with(true, None).await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(&pdf)
        .args(["-o"])
        .arg(dir.path().join("env-out"))
        .args(["--url", &url])
        .env("MINERU_FORMULA_ENABLE", "false")
        .env("MINERU_TABLE_ENABLE", "false")
        .env("MINERU_IMAGE_ANALYSIS_ENABLE", "false");
    assert!(command(cmd).await.status.success());
    {
        let calls = seen.0.lock().unwrap();
        assert_eq!(
            calls
                .iter()
                .filter(|(kind, _, _)| kind == "completion")
                .count(),
            1
        );
        assert!(calls.iter().any(|(kind, body, _)| kind == "completion"
            && body["messages"].to_string().contains("Layout Detection")));
    }

    // An explicit CLI flag beats the frozen environment (false via env, true via CLI).
    let (url, seen) = mock_with(true, None).await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(&pdf)
        .args(["-o"])
        .arg(dir.path().join("cli-out"))
        .args([
            "--url",
            &url,
            "--formula",
            "true",
            "--table",
            "true",
            "--image-analysis",
            "true",
        ])
        .env("MINERU_FORMULA_ENABLE", "false")
        .env("MINERU_TABLE_ENABLE", "false")
        .env("MINERU_IMAGE_ANALYSIS_ENABLE", "false");
    assert!(command(cmd).await.status.success());
    let calls = seen.0.lock().unwrap();
    let completions = calls
        .iter()
        .filter(|(kind, _, _)| kind == "completion")
        .count();
    // Env said false but the explicit CLI booleans re-enable all three semantic candidates.
    assert_eq!(completions, 4, "{calls:?}");
}

#[tokio::test]
#[ignore = "CLI process contract e2e"]
async fn remote_mode_rejects_local_vlm_transport_controls_before_work() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let api_url = format!("http://{}", listener.local_addr().unwrap());
    for extra in [
        &["--http-max-concurrency", "50"][..],
        &["--batch-size", "8"][..],
        &["--vlm-debug", "true"][..],
        &["--page-concurrency", "9"][..],
    ] {
        let mut cmd = mineru();
        cmd.args(["-p", "tests/fixtures/pdf/minimal.pdf", "-o"])
            .arg(&output)
            .args(["--api-url", &api_url])
            .args(extra);
        let result = command(cmd).await;
        assert!(!result.status.success(), "{extra:?}");
        assert!(
            String::from_utf8_lossy(&result.stderr).contains("local VLM transport controls"),
            "{extra:?}"
        );
        assert!(!output.exists(), "{extra:?}");
    }
    let mut cmd = mineru();
    cmd.args(["-p", "tests/fixtures/pdf/minimal.pdf", "-o"])
        .arg(&output)
        .args(["--api-url", &api_url])
        .env("MINERU_VL_DEBUG_ENABLE", "true");
    let result = command(cmd).await;
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("MINERU_VL_DEBUG_ENABLE"),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!output.exists());
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
