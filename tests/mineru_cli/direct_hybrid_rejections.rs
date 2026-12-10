use crate::cli_support::*;
use image::{DynamicImage, ImageFormat};

#[tokio::test]
async fn direct_hybrid_rejects_invalid_vlm_url_syntax() {
    // Upstream VlmConfig._normalize_server_url parity: credentials, query,
    // fragment, whitespace and bad ports are rejected; a missing URL is fine.
    for url in [
        "http://user:pass@vlm.example/v1",
        "http://@vlm.example/v1",
        "http://vlm.example/v1?key=1",
        "http://vlm.example/v1#frag",
        "http://vlm .example/v1",
        "http://vlm.example:99999/v1",
        "ftp://vlm.example/v1",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let pdf = input(&dir);
        let output = dir.path().join("out");
        let mut cmd = mineru();
        cmd.args(["-p"]).arg(pdf).args(["-o"]).arg(&output).args([
            "--backend",
            "hybrid-http-client",
            "--url",
            url,
        ]);
        let result = command(cmd).await;
        assert!(!result.status.success(), "{url} unexpectedly accepted");
        assert!(
            unstamped(&result.stderr)
                .join("\n")
                .contains("without credentials, query or fragment"),
            "{url}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(!output.exists());
    }
}

#[tokio::test]
async fn direct_hybrid_rejects_v3_transport_controls() {
    let cases = [
        ("--http-timeout-seconds", "1", "v3-only transport controls"),
        ("--vlm-debug", "true", "v3-only transport controls"),
        (
            "--client-side-output-generation",
            "false",
            "client-side output generation",
        ),
    ];
    for (flag, value, expected) in cases {
        let dir = tempfile::tempdir().unwrap();
        let pdf = input(&dir);
        let output = dir.path().join("out");
        let mut cmd = mineru();
        cmd.args(["-p"]).arg(pdf).args(["-o"]).arg(&output).args([
            "--backend",
            "hybrid-http-client",
            flag,
            value,
        ]);
        let result = command(cmd).await;
        assert!(!result.status.success(), "{flag} unexpectedly succeeded");
        assert!(
            unstamped(&result.stderr).join("\n").contains(expected),
            "{flag}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(!output.exists());
    }

    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let output = dir.path().join("out");
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(pdf)
        .args(["-o"])
        .arg(&output)
        .args(["--backend", "hybrid-http-client"])
        .env("MINERU_VLM_HTTP_TIMEOUT", "1");
    let result = command(cmd).await;
    assert!(!result.status.success());
    assert!(
        unstamped(&result.stderr)
            .join("\n")
            .contains("v3-only transport controls")
    );
    assert!(!output.exists());
}

#[tokio::test]
async fn direct_hybrid_rejects_invalid_stack_and_relative_official_paths() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let output = dir.path().join("out");
    let mut invalid_stack = mineru();
    invalid_stack.args(["-p"]).arg(&pdf).args([
        "-o",
        output.to_str().unwrap(),
        "--backend",
        "hybrid-http-client",
        "--model-stack",
        "auto",
    ]);
    assert!(!command(invalid_stack).await.status.success());

    let mut relative_python = mineru();
    relative_python
        .args(["-p"])
        .arg(pdf)
        .args(["-o"])
        .arg(&output)
        .args([
            "--backend",
            "hybrid-http-client",
            "--official-python",
            "python",
        ]);
    let result = command(relative_python).await;
    assert!(!result.status.success());
    assert!(
        unstamped(&result.stderr)
            .join("\n")
            .contains("official Python executable path must be absolute")
    );
}

#[tokio::test]
async fn direct_hybrid_fails_closed_on_removed_worker_mode_env() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let output = dir.path().join("out");
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(pdf)
        .args(["-o"])
        .arg(&output)
        .args(["--backend", "hybrid-http-client"])
        .env("MINERU_OFFICIAL_WORKER_MODE", "persistent");
    let result = command(cmd).await;
    assert!(!result.status.success());
    assert_eq!(
        unstamped(&result.stderr),
        ["failed: MINERU_OFFICIAL_WORKER_MODE is no longer supported; use --official-worker-mode"]
    );
    assert!(!output.exists());
}

#[cfg(unix)]
#[tokio::test]
async fn direct_hybrid_image_input_rejects_a_page_range() {
    // Upstream page_range_invalid parity: images parse the full document.
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("document.png");
    let mut png = Vec::new();
    DynamicImage::new_rgb8(2, 2)
        .write_to(&mut std::io::Cursor::new(&mut png), ImageFormat::Png)
        .unwrap();
    std::fs::write(&image, png).unwrap();
    let output = dir.path().join("out");
    let mut cmd = mineru();
    cmd.args(["-p"]).arg(image).args(["-o"]).arg(&output).args([
        "--backend",
        "hybrid-http-client",
        "--start",
        "0",
        "--end",
        "1",
    ]);
    let result = command(cmd).await;
    assert!(!result.status.success());
    assert!(
        unstamped(&result.stderr)
            .join("\n")
            .contains("page ranges are only supported for PDF input"),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!output.exists());
}

#[cfg(feature = "office")]
#[tokio::test]
async fn direct_hybrid_rejects_office_before_spawning() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("document.docx"), b"not an Office package").unwrap();
    let output = dir.path().join("out");
    let python = std::env::current_exe().unwrap();
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(dir.path().join("document.docx"))
        .args([
            "-o",
            output.to_str().unwrap(),
            "--backend",
            "hybrid-http-client",
            "--official-python",
        ])
        .arg(python);
    let result = command(cmd).await;
    assert!(!result.status.success());
    let stderr = unstamped(&result.stderr).join("\n");
    assert!(
        stderr.contains("accepts only PDF and official image inputs"),
        "{stderr}"
    );
    assert!(
        !stderr.contains("official worker"),
        "worker spawned: {stderr}"
    );
}

#[tokio::test]
async fn api_mode_hybrid_backend_is_explicitly_unsupported() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let output = dir.path().join("out");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let api_url = format!("http://{}", listener.local_addr().unwrap());
    let mut cmd = mineru();
    cmd.args(["-p"]).arg(pdf).args(["-o"]).arg(&output).args([
        "--api-url",
        &api_url,
        "--backend",
        "hybrid-http-client",
        "--official-worker-mode",
        "persistent",
    ]);
    let result = command(cmd).await;
    assert!(!result.status.success());
    assert_eq!(result.stdout, b"");
    assert_eq!(
        unstamped(&result.stderr),
        ["failed: backend=hybrid-http-client is direct-only; API mode does not support Hybrid"]
    );
    assert!(!output.exists());
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
