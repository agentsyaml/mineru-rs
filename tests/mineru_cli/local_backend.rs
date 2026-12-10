use crate::cli_support::*;

#[cfg(feature = "legacy-office")]
use crate::legacy_fixtures;

#[cfg(feature = "legacy-office")]
#[tokio::test]
async fn local_backend_extracts_legacy_markdown_without_a_vlm_request() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    std::fs::write(input.path().join("old.doc"), legacy_fixtures::doc()).unwrap();
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(input.path().join("old.doc"))
        .args(["-o"])
        .arg(output.path())
        .args(["--backend", "local", "--url", "not a URL"]);
    let result = command(cmd).await;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let markdown = std::fs::read_to_string(output.path().join("old/office/old.md")).unwrap();
    assert!(markdown.contains("Legacy DOC fixture"));
    assert!(!String::from_utf8_lossy(&result.stderr).contains("request connection failed"));
}

#[cfg(feature = "legacy-office")]
#[tokio::test]
async fn local_backend_ignores_invalid_vlm_environment() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    std::fs::write(input.path().join("old.doc"), legacy_fixtures::doc()).unwrap();
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(input.path().join("old.doc"))
        .args(["-o"])
        .arg(output.path())
        .args(["--backend", "local"])
        .env("MINERU_VL_SERVER", "not a URL")
        .env("MINERU_VL_API_KEY", "invalid\nkey");
    let result = command(cmd).await;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(output.path().join("old/office/old.md").is_file());
}

#[cfg(feature = "legacy-office")]
#[tokio::test]
async fn local_backend_ignores_invalid_vlm_transport_environment() {
    let input = tempfile::tempdir().unwrap();
    std::fs::write(input.path().join("old.doc"), legacy_fixtures::doc()).unwrap();
    for (index, (name, value)) in [
        ("MINERU_VLM_HTTP_TIMEOUT", "not-a-duration"),
        ("MINERU_VLM_ALLOW_REMOTE_IMAGES", "maybe"),
    ]
    .into_iter()
    .enumerate()
    {
        let output = input.path().join(format!("out-{index}"));
        let mut cmd = mineru();
        cmd.args(["-p"])
            .arg(input.path().join("old.doc"))
            .args(["-o"])
            .arg(&output)
            .args(["--backend", "local"])
            .env(name, value);
        let result = command(cmd).await;
        assert!(
            result.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(output.join("old/office/old.md").is_file());
    }
}

#[cfg(feature = "legacy-office")]
#[tokio::test]
async fn non_local_still_rejects_invalid_vlm_transport_environment() {
    let input = tempfile::tempdir().unwrap();
    std::fs::write(input.path().join("old.doc"), legacy_fixtures::doc()).unwrap();
    for (index, (name, value)) in [
        ("MINERU_VLM_HTTP_TIMEOUT", "not-a-duration"),
        ("MINERU_VLM_ALLOW_REMOTE_IMAGES", "maybe"),
    ]
    .into_iter()
    .enumerate()
    {
        let output = input.path().join(format!("out-{index}"));
        let mut cmd = mineru();
        cmd.args(["-p"])
            .arg(input.path().join("old.doc"))
            .args(["-o"])
            .arg(&output)
            .env(name, value);
        let result = command(cmd).await;
        assert!(!result.status.success(), "{name}");
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(name),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(!output.exists());
    }
}

#[cfg(feature = "legacy-office")]
#[tokio::test]
async fn local_backend_rejects_helper_only_limits_from_flag_or_environment() {
    let input = tempfile::tempdir().unwrap();
    std::fs::write(input.path().join("old.doc"), legacy_fixtures::doc()).unwrap();
    for (index, env_name) in [(0, None), (1, Some("MINERU_OFFICE_CPU_SECONDS"))] {
        let output = input.path().join(format!("out-{index}"));
        let mut cmd = mineru();
        cmd.args(["-p"])
            .arg(input.path().join("old.doc"))
            .args(["-o"])
            .arg(&output)
            .args(["--backend", "local"]);
        if let Some(name) = env_name {
            cmd.env(name, "1");
        } else {
            cmd.args(["--office-wall-seconds", "1"]);
        }
        let result = command(cmd).await;
        assert!(!result.status.success(), "case {index}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            stderr.contains("backend=local") && stderr.contains("helper-only"),
            "{stderr}"
        );
        assert!(!output.join("old").exists());
    }
}

#[cfg(feature = "legacy-office")]
#[tokio::test]
async fn non_local_legacy_still_validates_invalid_url() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    std::fs::write(input.path().join("old.doc"), legacy_fixtures::doc()).unwrap();
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(input.path().join("old.doc"))
        .args(["-o"])
        .arg(output.path())
        .args(["--url", "not a URL"]);
    let result = command(cmd).await;
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("best-effort"),
        "conversion warning was not emitted before VLM failure: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!output.path().join("old").exists());
}

#[cfg(feature = "legacy-office")]
#[tokio::test]
async fn local_backend_uses_bounded_helper_for_legacy_conversion_without_vlm() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    std::fs::write(input.path().join("old.doc"), legacy_fixtures::doc()).unwrap();
    let mut options = mineru::RunOptions::new(input.path().join("old.doc"), output.path());
    options.backend = "local".into();
    options.url = Some("http://127.0.0.1:1".into());
    let context =
        mineru::command::RunContext::with_office_executable(bundled_office_helper()).unwrap();
    let result = mineru::command::run_with_context(options, context).await;
    assert!(result.is_ok(), "{result:?}");
    assert!(output.path().join("old/office/old.md").is_file());
}

#[cfg(feature = "legacy-office")]
#[tokio::test]
async fn local_backend_extracts_clean_pdf_native_markdown_through_bounded_helper_without_vlm() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let pdf = input.path().join("document.pdf");
    native_text_pdf(&pdf);
    let options = mineru::RunOptions {
        path: pdf,
        output: output.path().to_owned(),
        backend: "local".into(),
        url: Some("not a URL".into()),
        ..mineru::RunOptions::new("unused", "unused")
    };
    let context =
        mineru::command::RunContext::with_office_executable(bundled_office_helper()).unwrap();
    let result = mineru::command::run_with_context(options, context).await;
    assert!(result.is_ok(), "{result:?}");
    let native = output.path().join("document/native/document.md");
    assert!(
        std::fs::read_to_string(native)
            .unwrap()
            .contains("Native PDF text")
    );
    assert!(!output.path().join("document/vlm").exists());
    assert!(!output.path().join("document/document.json").exists());
}

#[cfg(feature = "legacy-office")]
#[tokio::test]
async fn local_backend_rejects_low_quality_pdf_without_vlm_fallback() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let pdf = input.path().join("sparse.pdf");
    low_quality_text_pdf(&pdf);
    let options = mineru::RunOptions {
        path: pdf,
        output: output.path().to_owned(),
        backend: "local".into(),
        url: Some("http://127.0.0.1:1".into()),
        ..mineru::RunOptions::new("unused", "unused")
    };
    let result = mineru::command::run_with_context(
        options,
        mineru::command::RunContext::with_office_executable(bundled_office_helper()).unwrap(),
    )
    .await;
    let error = result.unwrap_err().to_string();
    assert!(error.contains("native PDF Markdown unavailable"), "{error}");
    assert!(
        error.contains("low_confidence") || error.contains("ocr_required"),
        "{error}"
    );
    assert!(!error.contains("request connection failed"));
    assert!(!output.path().join("sparse").exists());
}

#[cfg(feature = "legacy-office")]
#[tokio::test]
async fn local_backend_rejects_ten_page_mixed_text_image_pdf() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let pdf = input.path().join("mixed.pdf");
    mixed_text_image_pdf(&pdf, 7);
    let options = mineru::RunOptions {
        path: pdf,
        output: output.path().to_owned(),
        backend: "local".into(),
        ..mineru::RunOptions::new("unused", "unused")
    };
    let error = mineru::command::run_with_context(
        options,
        mineru::command::RunContext::with_office_executable(bundled_office_helper()).unwrap(),
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(error.contains("mixed_pdf"), "{error}");
    assert!(error.contains("images_present"), "{error}");
    assert!(!output.path().join("mixed").exists());
}

#[cfg(not(feature = "legacy-office"))]
#[tokio::test]
async fn local_backend_rejects_pdf_without_native_feature() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let pdf = input.path().join("document.pdf");
    std::fs::copy("tests/fixtures/pdf/minimal.pdf", &pdf).unwrap();
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(&pdf)
        .args(["-o"])
        .arg(output.path())
        .args(["--backend", "local", "--url", "http://127.0.0.1:1"]);
    let result = command(cmd).await;
    assert!(!result.status.success());
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("native PDF Markdown requires the legacy-office feature"));
    assert!(!stderr.contains("request connection failed"));
    assert!(!output.path().join("document").exists());
}
