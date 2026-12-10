use crate::cli_support::*;
use crate::official_shims::*;
use crate::persistent_protocol::*;
use serde_json::{Value, json};

#[cfg(unix)]
#[test]
fn persistent_c2a_handshake_and_two_requests_are_hermetic() {
    let dir = tempfile::tempdir().unwrap();
    let (python, record) = fake_persistent_python(dir.path());
    let start = persistent_start(dir.path(), persistent_capabilities());
    let mut first = persistent_request(dir.path(), "c2a-1", 1, "advanced", Some("2-3"));
    first["max_bundle_bytes"] = json!(384);
    let mut second = persistent_request(dir.path(), "c2a-2", 2, "advanced", None);
    second["max_bundle_bytes"] = json!(384);
    let output = run_persistent(&python, &[start, first, second]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let frames = persistent_stdout_frames(&output);
    assert_eq!(frames.len(), 3, "stdout contained a non-protocol print");
    assert_eq!(frames[0]["type"], "handshake");
    assert_eq!(frames[0]["protocol"], "mineru-rs-official-worker/2");
    assert_eq!(frames[0]["status"], "ready");
    assert_eq!(frames[0]["package_version"], "4.4.3");
    assert_eq!(frames[0]["schema_version"], "2.0");
    assert_eq!(frames[0]["max_in_flight"], 1);
    assert_eq!(frames[0]["capabilities"], persistent_capabilities());
    assert!(
        frames[0]["diagnostic"]
            .as_str()
            .unwrap()
            .contains("persistent parser import stderr")
    );
    for (frame, request_id, sequence) in [(&frames[1], "c2a-1", 1), (&frames[2], "c2a-2", 2)] {
        assert_eq!(frame["type"], "result");
        assert_eq!(frame["protocol"], "mineru-rs-official-worker/2");
        assert_eq!(frame["status"], "ok");
        assert_eq!(frame["request_id"], request_id);
        assert_eq!(frame["sequence"], sequence);
        assert_eq!(frame["package_version"], "4.4.3");
        assert_eq!(frame["schema_version"], "2.0");
        assert_eq!(frame["bundle_name"], "hybrid-v4");
        assert!(
            frame["diagnostic"]
                .as_str()
                .unwrap()
                .contains("persistent result.save stderr")
        );
    }

    let entries: Vec<Value> = serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["kwargs"]["tier"], "advanced");
    assert_eq!(entries[0]["kwargs"]["ocr_mode"], "auto");
    assert_eq!(entries[0]["kwargs"]["page_range"], "2-3");
    assert!(entries[1]["kwargs"].get("page_range").is_none());
    assert_eq!(entries[1]["kwargs"]["tier"], "advanced");
    assert_eq!(
        entries[0]["vlm_config"],
        serde_json::json!({
            "server_url": "http://vlm.example/v1",
            "api_key": "persistent-key",
            "model": "persistent-model",
        })
    );
    assert_eq!(
        entries[0]["env"]["MINERU_MODEL_BASE_DIR"],
        dir.path().join("models").to_str().unwrap()
    );
    assert_eq!(
        entries[0]["env"]["MINERU_CONFIG"],
        dir.path().join("config.toml").to_str().unwrap()
    );
    assert_eq!(
        std::fs::read_to_string(format!("{}.init", record.display())).unwrap(),
        "1"
    );
    assert_eq!(
        std::fs::read_to_string(format!("{}.parse", record.display())).unwrap(),
        "2"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("bundle-1/markdown.md")).unwrap(),
        format!("request-1\\n{}", "x".repeat(200))
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("bundle-2/markdown.md")).unwrap(),
        format!("request-2\\n{}", "x".repeat(200))
    );
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("persistent mineru import stdout"));
    assert!(stderr.contains("persistent parser import stdout"));
    assert!(stderr.contains("persistent parse_async stdout"));
    assert!(stderr.contains("persistent result.save stdout"));
}

#[cfg(unix)]
#[test]
fn persistent_c2a_rejects_bad_startup_and_frames() {
    let mut cases = Vec::new();
    let dir = tempfile::tempdir().unwrap();
    let (python, _) = fake_persistent_python(dir.path());
    let mut bad_package = persistent_start(dir.path(), persistent_capabilities());
    bad_package["package_version"] = json!("3.4.5");
    cases.push((dir, python, vec![bad_package], false));

    let dir = tempfile::tempdir().unwrap();
    let (python, _) = fake_persistent_python(dir.path());
    let mut bad_capabilities = persistent_capabilities();
    bad_capabilities["cancellation"] = json!("retry");
    let start = persistent_start(dir.path(), bad_capabilities);
    cases.push((dir, python, vec![start], false));

    let dir = tempfile::tempdir().unwrap();
    let (python, _) = fake_persistent_python(dir.path());
    let start = persistent_start(dir.path(), persistent_capabilities());
    cases.push((
        dir,
        python,
        vec![
            start,
            json!({"type":"unknown","protocol":"mineru-rs-official-worker/2"}),
        ],
        true,
    ));

    let dir = tempfile::tempdir().unwrap();
    let (python, _) = fake_persistent_python(dir.path());
    let start = persistent_start(dir.path(), persistent_capabilities());
    let mut same_path = persistent_request(dir.path(), "same-path", 1, "standard", None);
    same_path["bundle_path"] = same_path["input_path"].clone();
    cases.push((dir, python, vec![start, same_path], true));

    let dir = tempfile::tempdir().unwrap();
    let (python, _) = fake_persistent_python(dir.path());
    let mut unsupported = persistent_request(dir.path(), "bad-kwargs", 1, "standard", None);
    unsupported["method"] = json!("ocr");
    let start = persistent_start(dir.path(), persistent_capabilities());
    cases.push((dir, python, vec![start, unsupported], true));

    let dir = tempfile::tempdir().unwrap();
    let (python, _) = fake_persistent_python(dir.path());
    let start = persistent_start(dir.path(), persistent_capabilities());
    cases.push((
        dir,
        python,
        vec![
            start,
            json!({
                "type": "request",
                "payload": "x".repeat(70 * 1024),
            }),
        ],
        true,
    ));

    for (_dir, python, frames, has_handshake) in cases {
        let output = run_persistent(&python, &frames);
        assert!(!output.status.success());
        let response = persistent_stdout_frames(&output);
        if has_handshake {
            assert_eq!(response.first().unwrap()["type"], "handshake");
        }
        assert_eq!(response.last().unwrap()["type"], "error");
        assert_eq!(response.last().unwrap()["status"], "error");
    }
}

#[cfg(unix)]
#[test]
fn persistent_c2a_request_error_does_not_poison_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let (python, _) = fake_persistent_python(dir.path());
    let start = persistent_start(dir.path(), persistent_capabilities());
    let mut failed = persistent_request(dir.path(), "c2a-error", 1, "standard", None);
    failed["max_bundle_bytes"] = json!(64);
    let recovered = persistent_request(dir.path(), "c2a-recovered", 2, "standard", None);
    let output = run_persistent(&python, &[start, failed, recovered]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let frames = persistent_stdout_frames(&output);
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[0]["type"], "handshake");
    assert_eq!(frames[1]["request_id"], "c2a-error");
    assert_eq!(frames[1]["status"], "error");
    assert_eq!(frames[2]["request_id"], "c2a-recovered");
    assert_eq!(frames[2]["status"], "ok");
    assert!(dir.path().join("bundle-2/markdown.md").is_file());
}

#[cfg(unix)]
#[test]
fn persistent_c2a_oversized_document_error_does_not_poison_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let (python, _) = fake_persistent_oversized_error_python(dir.path());
    let start = persistent_start(dir.path(), persistent_capabilities());
    let first = persistent_request(dir.path(), "c2a-oversized-error", 1, "standard", None);
    let second = persistent_request(dir.path(), "c2a-after-oversized-error", 2, "standard", None);
    let output = run_persistent(&python, &[start, first, second]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        std::str::from_utf8(&output.stdout)
            .unwrap()
            .lines()
            .all(|line| line.len() < 64 * 1024)
    );

    let frames = persistent_stdout_frames(&output);
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[0]["type"], "handshake");
    assert_eq!(frames[1]["type"], "result");
    assert_eq!(frames[1]["status"], "error");
    assert_eq!(frames[1]["request_id"], "c2a-oversized-error");
    assert!(
        frames[1]["error"]
            .as_str()
            .is_some_and(|error| error.starts_with("parser error "))
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("captured parser diagnostic"));
    assert_eq!(frames[2]["type"], "result");
    assert_eq!(frames[2]["status"], "ok");
    assert_eq!(frames[2]["request_id"], "c2a-after-oversized-error");
    assert!(dir.path().join("bundle-2/markdown.md").is_file());
}

#[cfg(unix)]
#[tokio::test]
async fn official_worker_rejects_bad_protocol_and_lifecycle_failures() {
    for mode in [
        "protocol", "request", "package", "schema", "stdout", "stderr", "crash",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let pdf = input(&dir);
        let output = dir.path().join("out");
        let python = fake_official_failure(dir.path(), mode);
        let mut cmd = mineru();
        cmd.args(["-p"])
            .arg(pdf)
            .args(["-o"])
            .arg(&output)
            .args(["--backend", "hybrid-http-client", "--official-python"])
            .arg(python);
        let result = command(cmd).await;
        assert!(!result.status.success(), "{mode} unexpectedly succeeded");
        assert!(!output.exists(), "{mode} published output");
        assert!(
            !unstamped(&result.stderr)
                .join("\n")
                .contains("local-model worker is integrated"),
            "{mode} took the C0 path"
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn official_worker_deadline_terminates_fake_child() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let output = dir.path().join("out");
    let python = fake_official_failure(dir.path(), "timeout");
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(pdf)
        .args(["-o"])
        .arg(&output)
        .args(["--backend", "hybrid-http-client", "--official-python"])
        .arg(python)
        .args(["--total-deadline-seconds", "1"]);
    let result = command(cmd).await;
    assert!(!result.status.success());
    assert!(
        unstamped(&result.stderr)
            .join("\n")
            .contains("official worker deadline expired")
    );
    assert!(!output.exists());
}

#[cfg(unix)]
#[tokio::test]
async fn official_worker_reaps_successful_child_process_group() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let output = dir.path().join("out");
    let python = fake_official_python_with_background(dir.path(), true);
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(pdf)
        .args(["-o", output.to_str().unwrap()])
        .args(["--backend", "hybrid-http-client", "--official-python"])
        .arg(python);
    // This covers process startup and input preflight as well as worker cleanup;
    // keep it below the fake descendant's 30-second lifetime while allowing
    // concurrent test suites enough scheduler headroom.
    let result = tokio::time::timeout(std::time::Duration::from_secs(15), command(cmd))
        .await
        .expect("successful worker command timed out during process-group cleanup");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(output.join("document/hybrid-v4/markdown.md").is_file());
}
