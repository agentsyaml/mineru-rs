#[cfg(any(feature = "office", feature = "legacy-office"))]
use crate::cli_support::*;
#[cfg(feature = "office")]
use crate::mock_support::*;
#[cfg(feature = "office")]
use image::ImageFormat;
#[cfg(feature = "office")]
use serde_json::Value;

#[cfg(feature = "legacy-office")]
use crate::legacy_fixtures;
#[cfg(feature = "office")]
use crate::office_fixtures;

#[cfg(feature = "office")]
#[tokio::test]
#[ignore = "real Office conversion e2e"]
async fn one_level_mixed_inputs_publish_exact_origins_and_selected_pdf_source_page() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let pdf = input.path().join("PDF.PDF");
    multipage_pdf(&pdf, 2);
    let png = input.path().join("image.PnG");
    std::fs::write(&png, encoded_image(ImageFormat::Png)).unwrap();
    let jpg = input.path().join("photo.JpG");
    std::fs::write(&jpg, encoded_image(ImageFormat::Jpeg)).unwrap();
    let office = [
        ("word.DoCx", office_fixtures::docx()),
        ("slides.PpTx", office_fixtures::pptx()),
        ("sheet.XlSx", office_fixtures::xlsx()),
    ];
    for (name, bytes) in &office {
        std::fs::write(input.path().join(name), bytes).unwrap();
    }
    std::fs::write(input.path().join("skip.txt"), b"skip").unwrap();
    std::fs::create_dir(input.path().join("nested")).unwrap();
    std::fs::copy(&pdf, input.path().join("nested/hidden.pdf")).unwrap();
    let (url, seen) = mock().await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(input.path())
        .args(["-o"])
        .arg(output.path())
        .args(["--url", &url, "--start", "1", "--end", "1"]);
    let result = command(cmd).await;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("skip.txt") && stderr.contains("nested"));
    for (stem, target, suffix, source) in [
        ("PDF", "vlm", "pdf", std::fs::read(&pdf).unwrap()),
        ("image", "vlm", "png", std::fs::read(&png).unwrap()),
        ("photo", "vlm", "jpg", std::fs::read(&jpg).unwrap()),
        ("word", "office", "docx", office[0].1.clone()),
        ("slides", "office", "pptx", office[1].1.clone()),
        ("sheet", "office", "xlsx", office[2].1.clone()),
    ] {
        let root = output.path().join(stem).join(target);
        assert!(root.join(format!("{stem}.md")).is_file());
        assert_eq!(
            std::fs::read(root.join(format!("{stem}_origin.{suffix}"))).unwrap(),
            source
        );
    }
    let middle: Value = serde_json::from_slice(
        &std::fs::read(output.path().join("PDF/vlm/PDF_middle.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(middle["pdf_info"][0]["page_idx"], 1);
    assert!(!output.path().join("hidden").exists());
    assert_eq!(
        seen.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(kind, _, _)| kind == "completion")
            .count(),
        6
    );
}

#[cfg(feature = "office")]
#[tokio::test]
#[ignore = "real Office conversion e2e"]
async fn non_pdf_ranges_are_ignored_by_the_direct_consumer() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    std::fs::write(
        input.path().join("image.png"),
        encoded_image(ImageFormat::Png),
    )
    .unwrap();
    std::fs::write(input.path().join("word.docx"), office_fixtures::docx()).unwrap();
    std::fs::create_dir(input.path().join("ignored.pdf")).unwrap();
    let (url, _) = mock().await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(input.path())
        .args(["-o"])
        .arg(output.path())
        .args(["--url", &url, "--start", "2", "--end", "1"]);
    assert!(command(cmd).await.status.success());
    assert!(output.path().join("image/vlm/image_origin.png").is_file());
    assert!(output.path().join("word/office/word_origin.docx").is_file());
}

#[cfg(feature = "legacy-office")]
#[tokio::test]
async fn non_local_legacy_converts_to_pdf_and_uses_the_vlm_route() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    std::fs::write(input.path().join("old.doc"), legacy_fixtures::doc()).unwrap();
    let (url, seen) = mock().await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(input.path().join("old.doc"))
        .args(["-o"])
        .arg(output.path())
        .args(["--url", &url]);
    let result = command(cmd).await;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(output.path().join("old/vlm/old.md").is_file());
    assert!(output.path().join("old/vlm/old_origin.doc").is_file());
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("text-only") && stderr.contains("non-ASCII"));
    assert!(stderr.contains("Microsoft Office or LibreOffice"));
    assert_eq!(
        seen.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(kind, _, _)| kind == "completion")
            .count(),
        1
    );
}

#[cfg(feature = "legacy-office")]
#[tokio::test]
async fn multiple_legacy_warnings_keep_document_scope_and_one_recommendation() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    std::fs::write(input.path().join("old.doc"), legacy_fixtures::doc()).unwrap();
    std::fs::write(input.path().join("notes.rtf"), legacy_fixtures::rtf()).unwrap();
    let (url, seen) = mock().await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(input.path())
        .args(["-o"])
        .arg(output.path())
        .args(["--url", &url]);
    let result = command(cmd).await;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(
        stderr.matches("text-only best-effort PDF fallback").count(),
        2
    );
    assert_eq!(
        stderr
            .matches("non-ASCII characters may be replaced with '?'")
            .count(),
        2
    );
    assert_eq!(stderr.matches("Microsoft Office or LibreOffice").count(), 1);
    assert!(output.path().join("old/vlm/old.md").is_file());
    assert!(output.path().join("notes/vlm/notes.md").is_file());
    assert_eq!(
        seen.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(kind, _, _)| kind == "completion")
            .count(),
        2
    );
}

#[cfg(feature = "legacy-office")]
#[tokio::test]
async fn legacy_conversion_failure_is_reported_before_vlm_connection() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    // The extension is recognized, but the bytes cannot be a DOC. A dead URL proves that the
    // helper conversion is attempted before the VLM client can make a request.
    std::fs::write(input.path().join("broken.doc"), b"not a legacy document").unwrap();
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(input.path().join("broken.doc"))
        .args(["-o"])
        .arg(output.path())
        .args(["--url", "http://127.0.0.1:1"]);
    let result = command(cmd).await;
    assert!(!result.status.success());
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.contains("legacy best-effort PDF conversion failed"),
        "{stderr}"
    );
    assert!(
        stderr.contains("text-only") && stderr.contains("non-ASCII"),
        "{stderr}"
    );
    assert_eq!(
        stderr.matches("Microsoft Office or LibreOffice").count(),
        1,
        "{stderr}"
    );
    assert!(!stderr.contains("request connection failed"), "{stderr}");
    assert!(!output.path().join("broken").exists());
}
