use crate::cli_support::*;
use crate::official_shims::*;
use serde_json::Value;

#[tokio::test]
async fn direct_mode_hybrid_backend_uses_the_official_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let output = dir.path().join("out");
    let mut cmd = mineru();
    let python = std::env::current_exe().unwrap();
    cmd.args(["-p"])
        .arg(pdf)
        .args(["-o"])
        .arg(&output)
        .args(["--backend", "hybrid-http-client", "--official-python"])
        .arg(python);
    let result = command(cmd).await;
    assert!(!result.status.success());
    assert_eq!(result.stdout, b"");
    let stderr = unstamped(&result.stderr).join("\n");
    assert!(!stderr.contains("local-model worker is integrated"));
    assert!(
        stderr.contains("official worker") || stderr.contains("official Python"),
        "{stderr}"
    );
    assert!(!output.exists());
}

#[cfg(unix)]
#[tokio::test]
async fn direct_hybrid_accepts_and_forwards_a_vlm_url_at_any_tier() {
    // Upstream honours a remote VLM at any tier; the URL must be accepted and
    // recorded as vlm_config.server_url for standard (medium effort) too.
    for (label, url_args, env_url) in [
        ("flag", vec!["--url", "http://vlm.example/v1"], None),
        ("env", Vec::<&str>::new(), Some("http://vlm.example/v1")),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let pdf = input(&dir);
        multipage_pdf(&pdf, 1);
        let output = dir.path().join("out");
        let python = fake_official_shim_python(dir.path(), "4.4.3", false);
        let mut cmd = mineru();
        cmd.args(["-p"])
            .arg(&pdf)
            .args(["-o"])
            .arg(&output)
            .args(["--backend", "hybrid-http-client", "--effort", "medium"])
            .args(&url_args)
            .args(["--official-python"])
            .arg(&python);
        match env_url {
            Some(url) => {
                cmd.env("MINERU_VL_SERVER", url);
            }
            None => {
                cmd.env_remove("MINERU_VL_SERVER");
            }
        }
        let result = command(cmd).await;
        assert!(
            result.status.success(),
            "{label}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        let record: Value = serde_json::from_slice(
            &std::fs::read(dir.path().join("fake-mineru-record.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(record["kwargs"]["tier"], "standard");
        assert_eq!(record["vlm_config"]["server_url"], "http://vlm.example/v1");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn direct_hybrid_medium_propagates_options_without_a_url() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    multipage_pdf(&pdf, 5);
    let output = dir.path().join("out");
    let python = fake_official_python(dir.path());
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(pdf)
        .args(["-o"])
        .arg(&output)
        .args([
            "--backend",
            "hybrid-http-client",
            "--effort",
            "medium",
            "--image-analysis",
            "false",
            "--start",
            "0",
            "--end",
            "4",
            "--official-python",
        ])
        .arg(python);
    let result = command(cmd).await;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(output.join("document/hybrid-v4/markdown.md")).unwrap(),
        "tier=standard page=1-5\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("official-worker-pids"))
            .unwrap()
            .lines()
            .count(),
        1
    );
}

#[cfg(unix)]
#[tokio::test]
async fn direct_hybrid_persistent_mode_reuses_one_worker_for_two_documents() {
    let dir = tempfile::tempdir().unwrap();
    let inputs = dir.path().join("inputs");
    std::fs::create_dir(&inputs).unwrap();
    for stem in ["first", "second"] {
        std::fs::copy(
            "tests/fixtures/pdf/minimal.pdf",
            inputs.join(format!("{stem}.pdf")),
        )
        .unwrap();
    }
    let output = dir.path().join("out");
    let (python, record) = fake_persistent_python(dir.path());
    let model_dir = dir.path().join("models");
    let config = dir.path().join("mineru.toml");
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(&inputs)
        .args(["-o", output.to_str().unwrap()])
        .args([
            "--backend",
            "hybrid-http-client",
            "--official-worker-mode",
            "persistent",
            "--effort",
            "medium",
            "--image-analysis",
            "false",
            "--official-python",
        ])
        .arg(&python)
        .args(["--official-model-dir", model_dir.to_str().unwrap()])
        .args(["--official-config", config.to_str().unwrap()])
        .env("MINERU_VL_API_KEY", "persistent-key")
        .env("MINERU_VL_MODEL_NAME", "persistent-model");
    let result = command(cmd).await;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );

    let entries: Vec<Value> = serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
    assert_eq!(entries.len(), 2);
    for entry in &entries {
        assert_eq!(entry["kwargs"]["tier"], "standard");
        assert_eq!(entry["kwargs"]["ocr_mode"], "auto");
        assert_eq!(entry["kwargs"]["image_analysis"], false);
        assert!(entry["kwargs"].get("vlm_config").is_none());
        // Session credentials reach parse_async as a local (no server_url)
        // VlmConfig built from the startup-frame vlm_* fields.
        assert_eq!(
            entry["vlm_config"],
            serde_json::json!({
                "server_url": "",
                "api_key": "persistent-key",
                "model": "persistent-model",
            })
        );
        assert_eq!(
            entry["env"]["MINERU_MODEL_BASE_DIR"],
            model_dir.to_str().unwrap()
        );
        assert_eq!(entry["env"]["MINERU_CONFIG"], config.to_str().unwrap());
    }
    assert_ne!(entries[0]["path"], entries[1]["path"]);
    assert_eq!(
        std::fs::read_to_string(format!("{}.init", record.display())).unwrap(),
        "1"
    );
    assert_eq!(
        std::fs::read_to_string(format!("{}.parse", record.display())).unwrap(),
        "2"
    );
    let pids = std::fs::read_to_string(dir.path().join("persistent-pids")).unwrap();
    assert_eq!(pids.lines().collect::<Vec<_>>().len(), 1);
    for stem in ["first", "second"] {
        let markdown = output.join(format!("{stem}/hybrid-v4/markdown.md"));
        assert!(markdown.is_file(), "missing {}", markdown.display());
        assert!(
            std::fs::read_to_string(markdown)
                .unwrap()
                .contains("request-")
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn direct_hybrid_automatic_mode_reuses_one_worker_for_two_documents() {
    let dir = tempfile::tempdir().unwrap();
    let inputs = dir.path().join("inputs");
    std::fs::create_dir(&inputs).unwrap();
    for stem in ["first", "second"] {
        std::fs::copy(
            "tests/fixtures/pdf/minimal.pdf",
            inputs.join(format!("{stem}.pdf")),
        )
        .unwrap();
    }
    let output = dir.path().join("out");
    let (python, record) = fake_persistent_python(dir.path());
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(&inputs)
        .args(["-o", output.to_str().unwrap()])
        .args(["--backend", "hybrid-http-client", "--official-python"])
        .arg(python);
    let result = command(cmd).await;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let entries: Vec<Value> = serde_json::from_slice(&std::fs::read(record).unwrap()).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("persistent-pids"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    for stem in ["first", "second"] {
        assert!(
            output
                .join(format!("{stem}/hybrid-v4/markdown.md"))
                .is_file()
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn direct_hybrid_automatic_mode_counts_only_runnable_documents() {
    use std::io::Write;

    let dir = tempfile::tempdir().unwrap();
    let inputs = dir.path().join("inputs");
    std::fs::create_dir(&inputs).unwrap();
    let runnable = inputs.join("runnable.pdf");
    std::fs::copy("tests/fixtures/pdf/minimal.pdf", &runnable).unwrap();
    let doomed = inputs.join("doomed.pdf");
    std::fs::copy(&runnable, &doomed).unwrap();
    std::fs::OpenOptions::new()
        .append(true)
        .open(&doomed)
        .unwrap()
        .write_all(b"x")
        .unwrap();
    let limit = std::fs::metadata(&runnable).unwrap().len().to_string();
    let output = dir.path().join("out");
    let python = fake_official_python(dir.path());
    let mut cmd = mineru();
    cmd.args([
        "-p",
        inputs.to_str().unwrap(),
        "-o",
        output.to_str().unwrap(),
    ])
    .args(["--backend", "hybrid-http-client", "--official-python"])
    .arg(python)
    .args(["--max-input-bytes", limit.as_str()]);
    let result = command(cmd).await;
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("max-input-bytes"));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("official-worker-pids"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    assert!(output.join("runnable/hybrid-v4/markdown.md").is_file());
    assert!(!output.join("doomed").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn direct_hybrid_automatic_mode_preflights_semantic_rejections() {
    let dir = tempfile::tempdir().unwrap();
    let inputs = dir.path().join("inputs");
    std::fs::create_dir(&inputs).unwrap();
    multipage_pdf(&inputs.join("valid.pdf"), 2);
    multipage_pdf(&inputs.join("rejected.pdf"), 1);
    let output = dir.path().join("out");
    let python = fake_official_python(dir.path());
    let mut cmd = mineru();
    cmd.args([
        "-p",
        inputs.to_str().unwrap(),
        "-o",
        output.to_str().unwrap(),
    ])
    .args([
        "--backend",
        "hybrid-http-client",
        "--start",
        "0",
        "--end",
        "1",
        "--official-python",
    ])
    .arg(python);
    let result = command(cmd).await;
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("outside PDF"));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("official-worker-pids"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    assert!(!dir.path().join("persistent-pids").exists());
    assert!(output.join("valid/hybrid-v4/markdown.md").is_file());
    assert!(!output.join("rejected").exists());
}
