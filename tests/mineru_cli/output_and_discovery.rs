use crate::cli_support::*;
use crate::mock_support::*;
use serde_json::Value;

#[tokio::test]
#[ignore = "full CLI/API/PDF request-and-output process e2e"]
async fn cli_env_precedence_and_canonical_request_are_real() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let (url, seen) = mock().await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(&pdf)
        .args(["-o"])
        .arg(dir.path().join("out"))
        .args([
            "--url",
            &url,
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
        .env("MINERU_VL_SERVER", "not-a-url")
        .env("MINERU_VL_MODEL_NAME", "env-model")
        .env("MINERU_VL_API_KEY", "env-key");
    assert!(command(cmd).await.status.success());
    let calls = seen.0.lock().unwrap();
    assert_eq!(
        calls.iter().filter(|(kind, _, _)| kind == "models").count(),
        0
    );
    let (_, request, auth) = calls
        .iter()
        .find(|(kind, _, _)| kind == "completion")
        .unwrap();
    assert_eq!(request["model"], "env-model");
    assert_eq!(auth.as_deref(), Some("Bearer env-key"));
    assert_eq!(
        calls
            .iter()
            .filter(|(kind, _, _)| kind == "completion")
            .count(),
        1
    );
    // Options are consumed by the official route before its canonical OpenAI request.
    let vlm = dir.path().join("out/document/vlm");
    for name in [
        "document.md",
        "document_middle.json",
        "document_model.json",
        "document_content_list.json",
        "document_content_list_v2.json",
        "document_layout.pdf",
    ] {
        assert!(vlm.join(name).is_file(), "{name}");
    }
    assert!(!dir.path().join("out/document/document.json").exists());
}

#[tokio::test]
async fn chinese_basename_stem_reaches_final_output_paths_and_artifacts() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = dir.path().join("文档《报告》·2026.pdf");
    std::fs::copy("tests/fixtures/pdf/minimal.pdf", &pdf).unwrap();
    let (url, seen) = mock().await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(&pdf)
        .args(["-o"])
        .arg(dir.path().join("out"))
        .args(["--url", &url]);
    let result = command(cmd).await;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let vlm = dir.path().join("out/文档《报告》·2026/vlm");
    for name in [
        "文档《报告》·2026.md",
        "文档《报告》·2026_middle.json",
        "文档《报告》·2026_model.json",
        "文档《报告》·2026_content_list.json",
        "文档《报告》·2026_content_list_v2.json",
        "文档《报告》·2026_layout.pdf",
    ] {
        assert!(vlm.join(name).is_file(), "{name}");
    }
    assert!(
        seen.0
            .lock()
            .unwrap()
            .iter()
            .any(|(kind, _, _)| kind == "completion")
    );
}

#[tokio::test]
#[ignore = "full CLI/API/PDF rendering process e2e"]
async fn selected_page_and_disabled_semantics_only_request_layout() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = dir.path().join("document.pdf");
    multipage_pdf(&pdf, 2);
    let (url, seen) = mock_with(true, None).await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(&pdf)
        .args(["-o"])
        .arg(dir.path().join("out"))
        .args([
            "--url",
            &url,
            "--start",
            "1",
            "--end",
            "1",
            "--formula",
            "false",
            "--table",
            "false",
            "--image-analysis",
            "false",
        ]);
    let result = command(cmd).await;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let middle: Value = serde_json::from_slice(
        &std::fs::read(dir.path().join("out/document/vlm/document_middle.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(middle["pdf_info"][0]["page_idx"], 1);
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

#[cfg(unix)]
#[tokio::test]
#[ignore = "CLI process contract e2e"]
async fn output_recheck_rejects_model_discovery_mutation_before_completion() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let output = dir.path().join("out");
    let (url, seen) = mock_with(false, Some(output.clone())).await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(pdf)
        .args(["-o"])
        .arg(&output)
        .arg("--url")
        .arg(url)
        .env_remove("MINERU_VL_MODEL_NAME");
    assert!(!command(cmd).await.status.success());
    let calls = seen.0.lock().unwrap();
    assert_eq!(
        calls.iter().filter(|(kind, _, _)| kind == "models").count(),
        1
    );
    assert!(
        std::fs::symlink_metadata(output.join("document"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        calls
            .iter()
            .filter(|(kind, _, _)| kind == "completion")
            .count(),
        0
    );
    assert!(!output.join("document/vlm").exists());
}

#[tokio::test]
#[ignore = "full CLI/API/PDF authenticated process e2e"]
async fn env_model_and_key_bypass_discovery() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let (url, seen) = mock().await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(pdf)
        .args(["-o"])
        .arg(dir.path().join("out"))
        .env("MINERU_VL_SERVER", &url)
        .env("MINERU_VL_MODEL_NAME", "env-model")
        .env("MINERU_VL_API_KEY", "env-key");
    assert!(command(cmd).await.status.success());
    let calls = seen.0.lock().unwrap();
    assert_eq!(
        calls.iter().filter(|(kind, _, _)| kind == "models").count(),
        0
    );
    let (_, request, auth) = calls
        .iter()
        .find(|(kind, _, _)| kind == "completion")
        .unwrap();
    assert_eq!(request["model"], "env-model");
    assert_eq!(auth.as_deref(), Some("Bearer env-key"));
}

#[tokio::test]
#[ignore = "full CLI/API/PDF model-discovery process e2e"]
async fn absent_model_discovers_exactly_once() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let (url, seen) = mock().await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(pdf)
        .args(["-o"])
        .arg(dir.path().join("out"))
        .env("MINERU_VL_SERVER", &url)
        .env_remove("MINERU_VL_MODEL_NAME");
    assert!(command(cmd).await.status.success());
    let calls = seen.0.lock().unwrap();
    assert_eq!(
        calls.iter().filter(|(kind, _, _)| kind == "models").count(),
        1
    );
    assert_eq!(
        calls
            .iter()
            .filter(|(kind, _, _)| kind == "completion")
            .count(),
        1
    );
    assert_eq!(
        calls
            .iter()
            .find(|(kind, _, _)| kind == "completion")
            .unwrap()
            .1["model"],
        "discovered"
    );
}
