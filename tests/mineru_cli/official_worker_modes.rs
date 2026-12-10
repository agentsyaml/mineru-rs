use crate::cli_support::*;
use crate::official_shims::*;
use serde_json::Value;

#[cfg(unix)]
#[tokio::test]
async fn official_worker_mode_flag_selects_and_invalid_values_fail_closed() {
    let flag_dir = tempfile::tempdir().unwrap();
    let flag_inputs = flag_dir.path().join("inputs");
    std::fs::create_dir(&flag_inputs).unwrap();
    for stem in ["first", "second"] {
        std::fs::copy(
            "tests/fixtures/pdf/minimal.pdf",
            flag_inputs.join(format!("{stem}.pdf")),
        )
        .unwrap();
    }
    let flag_output = flag_dir.path().join("out");
    let flag_python = fake_official_python(flag_dir.path());
    let mut flag_cmd = mineru();
    flag_cmd
        .args(["-p"])
        .arg(&flag_inputs)
        .args(["-o", flag_output.to_str().unwrap()])
        .args([
            "--backend",
            "hybrid-http-client",
            "--official-worker-mode",
            "per-document",
            "--official-python",
        ])
        .arg(&flag_python);
    let flag_result = command(flag_cmd).await;
    assert!(
        flag_result.status.success(),
        "{}",
        String::from_utf8_lossy(&flag_result.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(flag_dir.path().join("official-worker-pids"))
            .unwrap()
            .lines()
            .count(),
        2
    );

    let invalid_cli_dir = tempfile::tempdir().unwrap();
    let invalid_cli_pdf = input(&invalid_cli_dir);
    let invalid_cli_output = invalid_cli_dir.path().join("out");
    let mut invalid_cli_cmd = mineru();
    invalid_cli_cmd.args(["-p"]).arg(invalid_cli_pdf).args([
        "-o",
        invalid_cli_output.to_str().unwrap(),
        "--backend",
        "hybrid-http-client",
        "--official-worker-mode",
        "unexpected",
    ]);
    let invalid_cli_result = command(invalid_cli_cmd).await;
    assert!(!invalid_cli_result.status.success());
    assert!(
        String::from_utf8_lossy(&invalid_cli_result.stderr).contains("invalid value 'unexpected'")
    );
    assert!(!invalid_cli_output.exists());
}

#[cfg(unix)]
#[tokio::test]
async fn persistent_cli_handshake_failure_never_falls_back_to_one_shot() {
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
    let python = fake_persistent_bad_handshake(dir.path());
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(&inputs)
        .args([
            "-o",
            output.to_str().unwrap(),
            "--backend",
            "hybrid-http-client",
            "--official-worker-mode",
            "persistent",
            "--official-python",
        ])
        .arg(python);
    let result = command(cmd).await;
    assert!(!result.status.success());
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.contains("official persistent handshake mismatch"),
        "{stderr}"
    );
    assert!(!stderr.contains("official worker protocol version mismatch"));
    assert!(!output.exists());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("persistent-pids"))
            .unwrap()
            .lines()
            .count(),
        2
    );
}

#[cfg(unix)]
#[tokio::test]
async fn official_shim_propagates_exact_kwargs_and_environment() {
    for effort in ["high", "xhigh"] {
        let dir = tempfile::tempdir().unwrap();
        let pdf = input(&dir);
        multipage_pdf(&pdf, 3);
        let output = dir.path().join("out");
        let python = fake_official_shim_python(dir.path(), "4.4.3", false);
        let model_dir = dir.path().join("models");
        let config = dir.path().join("mineru.toml");
        let mut cmd = mineru();
        cmd.args(["-p"])
            .arg(pdf)
            .args(["-o"])
            .arg(&output)
            .args([
                "--backend",
                "hybrid-http-client",
                "--effort",
                effort,
                "--url",
                "http://model.example/v1",
                "--image-analysis",
                "false",
                "--start",
                "2",
                "--official-python",
            ])
            .arg(python)
            .args(["--official-model-dir"])
            .arg(&model_dir)
            .args(["--official-config"])
            .arg(&config)
            .env("MINERU_VL_API_KEY", "test-key")
            .env("MINERU_VL_MODEL_NAME", "test-model");
        let result = command(cmd).await;
        assert!(
            result.status.success(),
            "{effort}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(result.stdout, b"");
        let record: Value = serde_json::from_slice(
            &std::fs::read(dir.path().join("fake-mineru-record.json")).unwrap(),
        )
        .unwrap();
        let expected_tier = if effort == "medium" {
            "standard"
        } else {
            "advanced"
        };
        assert_eq!(record["kwargs"]["tier"], expected_tier);
        assert_eq!(record["kwargs"]["ocr_mode"], "auto");
        assert_eq!(record["kwargs"]["image_analysis"], false);
        assert_eq!(record["kwargs"]["page_range"], "3-r1");
        assert_eq!(
            record["vlm_config"],
            serde_json::json!({
                "server_url": "http://model.example/v1",
                "api_key": "test-key",
                "model": "test-model",
            })
        );
        assert_eq!(
            record["env"]["MINERU_MODEL_BASE_DIR"],
            model_dir.to_str().unwrap()
        );
        assert_eq!(record["env"]["MINERU_CONFIG"], config.to_str().unwrap());
        assert!(output.join("document/hybrid-v4/markdown.md").is_file());
        assert_eq!(
            std::fs::read(output.join("document/hybrid-v4/images/fake.png")).unwrap(),
            b"png"
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn direct_hybrid_tier_flag_and_ocr_mode_reach_the_shim() {
    for (extra, expected_tier, expected_ocr) in [
        (vec!["--tier", "basic"], "basic", "auto"),
        (
            vec!["--tier", "flash", "--effort", "xhigh"],
            "flash",
            "auto",
        ),
        (vec!["--effort", "medium"], "standard", "auto"),
        (vec!["--method", "ocr"], "standard", "ocr"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let pdf = input(&dir);
        multipage_pdf(&pdf, 1);
        let output = dir.path().join("out");
        let python = fake_official_shim_python(dir.path(), "4.4.3", false);
        let mut cmd = mineru();
        cmd.args(["-p"])
            .arg(pdf)
            .args(["-o"])
            .arg(&output)
            .args(["--backend", "hybrid-http-client"])
            .args(&extra)
            .args(["--official-python"])
            .arg(&python);
        let result = command(cmd).await;
        assert!(
            result.status.success(),
            "{extra:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        let record: Value = serde_json::from_slice(
            &std::fs::read(dir.path().join("fake-mineru-record.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(record["kwargs"]["tier"], expected_tier, "{extra:?}");
        assert_eq!(record["kwargs"]["ocr_mode"], expected_ocr, "{extra:?}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn tier_and_removed_env_vars_fail_closed_off_the_official_lane() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let output = dir.path().join("out");

    for extra in [vec![], vec!["--api-url", "http://127.0.0.1:1"]] {
        let mut cmd = mineru();
        cmd.args(["-p"])
            .arg(&pdf)
            .args(["-o"])
            .arg(&output)
            .args(&extra)
            .args(["--tier", "basic"]);
        let result = command(cmd).await;
        assert!(!result.status.success(), "{extra:?} accepted --tier");
        assert!(
            String::from_utf8_lossy(&result.stderr)
                .contains("applies only to direct backend=hybrid-http-client"),
            "{extra:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }

    for (name, value, expected) in [
        (
            "MINERU_OFFICIAL_WORKER_MODE",
            "persistent",
            "MINERU_OFFICIAL_WORKER_MODE is no longer supported",
        ),
        (
            "MINERU_MODEL_STACK",
            "auto",
            "MINERU_MODEL_STACK is no longer supported",
        ),
    ] {
        let mut cmd = mineru();
        cmd.args(["-p"])
            .arg(&pdf)
            .args(["-o"])
            .arg(&output)
            .env(name, value);
        let result = command(cmd).await;
        assert!(!result.status.success(), "{name} was ignored");
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(expected),
            "{name}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
}
