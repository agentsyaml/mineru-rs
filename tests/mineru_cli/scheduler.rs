use crate::cli_support::*;
use crate::mock_support::*;
use serde_json::{Value, json};
use std::sync::atomic::Ordering;

#[tokio::test]
#[ignore = "full CLI/API/PDF request-and-output process e2e"]
async fn cli_core_overrides_and_batch_reach_the_scheduler() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    // A deterministic three-candidate layout plus held completions makes the real semantic
    // scheduler's active/peak admissions observable: batch 1 admits one request at a time,
    // batch 3 admits all three candidates concurrently.
    for (batch, expected_peak) in [("1", 1), ("3", 3)] {
        let (url, seen, peak) = batch_mock().await;
        let out = dir.path().join(format!("out-{batch}"));
        let mut cmd = mineru();
        cmd.args(["-p"])
            .arg(&pdf)
            .args(["-o"])
            .arg(&out)
            .args([
                "--url",
                &url,
                "--processing-window-size",
                "1",
                "--page-concurrency",
                "9",
                "--render-workers",
                "4",
                "--batch-size",
                batch,
                "--http-max-concurrency",
                "6",
            ])
            // The frozen environment must lose to the explicit CLI batch value.
            .env("MINERU_PROCESSING_WINDOW_SIZE", "2")
            .env("MINERU_OFFICIAL_PAGE_CONCURRENCY", "5")
            .env("MINERU_BATCH_SIZE", "1");
        let result = command(cmd).await;
        assert!(
            result.status.success(),
            "batch {batch}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        let observed_peak = peak.load(Ordering::SeqCst);
        assert_eq!(
            observed_peak, expected_peak,
            "batch {batch}: observed peak concurrent semantic requests"
        );
        let calls = seen.0.lock().unwrap();
        let completions = calls
            .iter()
            .filter(|(kind, _, _)| kind == "completion")
            .count();
        // One layout plus three semantic candidates per page prove real admission.
        assert_eq!(completions, 4, "batch {batch}: {calls:?}");
        assert!(calls.iter().any(|(kind, body, _)| kind == "completion"
            && body["messages"].to_string().contains("Layout Detection")));
        let middle: Value = serde_json::from_slice(
            &std::fs::read(out.join("document/vlm/document_middle.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(middle["pdf_info"][0]["page_idx"], 0);
    }
}

#[tokio::test]
#[ignore = "full CLI/API/PDF request-and-output process e2e"]
async fn vlm_debug_flag_reaches_the_http_request_body() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let (url, seen, _) = batch_mock().await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(&pdf)
        .args(["-o"])
        .arg(dir.path().join("out"))
        .args(["--url", &url, "--vlm-debug", "true"]);
    assert!(command(cmd).await.status.success(), "vlm-debug run failed");
    let calls = seen.0.lock().unwrap();
    let (_, request, _) = calls
        .iter()
        .find(|(kind, _, _)| kind == "completion")
        .unwrap();
    assert_eq!(request["vllm_xargs"]["debug"], json!(true), "{request}");
}

#[tokio::test]
#[ignore = "CLI process contract e2e"]
async fn backend_and_zero_batch_fail_before_network_or_output() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let (url, seen) = mock().await;
    for extra in [["--backend", "pipeline"], ["--batch-size", "0"]] {
        let output = dir.path().join(extra[1]);
        let mut cmd = mineru();
        cmd.args(["-p"])
            .arg(&pdf)
            .args(["-o"])
            .arg(&output)
            .args(["--url", &url])
            .args(extra);
        assert!(!command(cmd).await.status.success());
        assert!(!output.exists());
    }
    assert!(seen.0.lock().unwrap().is_empty());
}

#[tokio::test]
#[ignore = "full CLI/PDF fail-stop process e2e"]
async fn sequential_documents_stop_at_failed_document() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.pdf", "b.pdf", "c.pdf"] {
        std::fs::copy("tests/fixtures/pdf/minimal.pdf", dir.path().join(name)).unwrap();
    }
    let output_root = tempfile::tempdir().unwrap();
    let output = output_root.path().join("out");
    let (url, seen) = failing_mock(2).await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(dir.path())
        .args(["-o"])
        .arg(&output)
        .args(["--url", &url]);
    let result = command(cmd).await;
    assert!(!result.status.success());
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("failed"));
    assert!(!stderr.contains(&format!("completed {}", dir.path().join("b.pdf").display())));
    let calls = seen.0.lock().unwrap();
    assert_eq!(
        calls
            .iter()
            .filter(|(kind, _, _)| kind == "completion")
            .count(),
        2
    );
    assert!(output.join("a/vlm/a.md").is_file());
    assert!(!output.join("b/vlm").exists());
    assert!(!output.join("c/vlm").exists());
}

#[tokio::test]
#[ignore = "CLI process contract e2e"]
async fn invalid_process_inputs_make_no_network_or_output() {
    let dir = tempfile::tempdir().unwrap();
    let (url, seen) = mock().await;
    assert!(!command(mineru()).await.status.success());
    for args in [["-o", "out"], ["-p", "input.pdf"]] {
        let mut cmd = mineru();
        cmd.args(args);
        assert!(!command(cmd).await.status.success());
    }
    for path in [dir.path().join("empty"), dir.path().join("no-match")].iter() {
        std::fs::create_dir_all(path).unwrap();
        if path.ends_with("no-match") {
            std::fs::write(path.join("x.txt"), b"x").unwrap();
        }
        let output = path.join("out");
        let mut cmd = mineru();
        cmd.args(["-p"])
            .arg(path)
            .args(["-o"])
            .arg(&output)
            .args(["--url", &url]);
        assert!(!command(cmd).await.status.success());
        assert!(!output.exists());
    }
    assert!(seen.0.lock().unwrap().is_empty());
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "CLI process contract e2e"]
async fn special_files_make_no_network_or_socket_output() {
    use std::os::unix::net::UnixListener;
    let dir = tempfile::tempdir().unwrap();
    let (url, seen) = mock().await;
    let socket = UnixListener::bind(dir.path().join("input.sock")).unwrap();
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(dir.path().join("input.sock"))
        .args(["-o"])
        .arg(dir.path().join("socket-out"))
        .args(["--url", &url]);
    let result = command(cmd).await;
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("unsupported symlink or special file")
    );
    assert!(!dir.path().join("socket-out").exists());
    assert!(seen.0.lock().unwrap().is_empty());
    drop(socket);
}

#[tokio::test]
#[ignore = "full CLI/API/PDF multi-document process e2e"]
async fn duplicate_canonical_stems_receive_smallest_suffixes() {
    let dir = tempfile::tempdir().unwrap();
    let (url, seen) = mock().await;
    std::fs::copy("tests/fixtures/pdf/minimal.pdf", dir.path().join("a?.pdf")).unwrap();
    std::fs::copy("tests/fixtures/pdf/minimal.pdf", dir.path().join("a*.pdf")).unwrap();
    let output_root = tempfile::tempdir().unwrap();
    let output = output_root.path().join("duplicate-out");
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(dir.path())
        .args(["-o"])
        .arg(&output)
        .args(["--url", &url]);
    let result = command(cmd).await;
    assert!(result.status.success());
    assert!(output.join("a_/vlm/a__origin.pdf").is_file());
    assert!(output.join("a__2/vlm/a__2_origin.pdf").is_file());
    assert_eq!(seen.0.lock().unwrap().len(), 2);
}
