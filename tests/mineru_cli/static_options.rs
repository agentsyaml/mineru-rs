use crate::cli_support::*;
use crate::mock_support::*;
use image::ImageFormat;

#[tokio::test]
#[ignore = "CLI process contract e2e"]
async fn declared_image_mismatch_preserves_existing_target_without_a_completion() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    std::fs::write(
        input.path().join("bad.jpg"),
        encoded_image(ImageFormat::Png),
    )
    .unwrap();
    let target = output.path().join("bad/vlm");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("sentinel"), b"old").unwrap();
    let (url, seen) = mock().await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(input.path())
        .args(["-o"])
        .arg(output.path())
        .args(["--url", &url]);
    let result = command(cmd).await;
    assert!(!result.status.success());
    let stderr = String::from_utf8(result.stderr).unwrap();
    let lines = unstamped(stderr.as_bytes());
    let started = lines
        .iter()
        .position(|line| *line == "document started: bad")
        .unwrap();
    assert!(lines[started + 1].starts_with("document failed: bad:"));
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.starts_with("document failed: bad:"))
            .count(),
        1
    );
    assert!(!lines.iter().any(|line| line.starts_with("failed:")));
    assert!(
        !lines
            .iter()
            .any(|line| line.starts_with("document completed:"))
    );
    assert_eq!(std::fs::read(target.join("sentinel")).unwrap(), b"old");
    assert!(!target.join("bad_origin.jpg").exists());
    assert!(seen.0.lock().unwrap().is_empty());
    assert!(!output.path().join("bad").read_dir().unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".vlm-")
    }));
}

#[tokio::test]
#[ignore = "CLI process contract e2e"]
async fn invalid_static_options_make_no_request_or_output() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("new-output");
    let (url, seen) = mock().await;
    let mut cmd = mineru();
    cmd.args(["-p", "tests/fixtures/pdf/minimal.pdf", "-o"])
        .arg(&output)
        .args(["--start", "3", "--end", "2"])
        .args(["--url", &url]);
    let result = command(cmd).await;
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert_eq!(
        unstamped(&result.stderr),
        ["failed: --end must not be less than --start"]
    );
    assert!(!output.exists());
    assert!(seen.0.lock().unwrap().is_empty());
}

#[tokio::test]
#[ignore = "full CLI/API/PDF output process e2e"]
async fn behaviorless_options_warn_once_with_canonical_progress() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let output = dir.path().join("out");
    let (url, _) = mock().await;
    let mut cmd = mineru();
    cmd.args(["-p"]).arg(pdf).args(["-o"]).arg(&output).args([
        "--url",
        &url,
        "--method",
        "txt",
        "--effort",
        "high",
        "--lang",
        "en",
        "--client-side-output-generation",
        "true",
    ]);
    let result = command(cmd).await;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout, b"");
    assert_eq!(
        unstamped(&result.stderr),
        [
            "warning: ignored direct options: method=txt, effort=high, lang=en, client-side-output-generation=true",
            "document started: document",
            "document prepared: document",
            "document page completed: document: page=0 completed=1/1",
            "document completed: document",
        ]
    );
    assert!(output.join("document/vlm/document.md").is_file());
}

#[tokio::test]
async fn default_vlm_client_keeps_pdf_on_vlm_route() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let output = dir.path().join("out");
    let (url, seen) = mock().await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(pdf)
        .args(["-o"])
        .arg(&output)
        .args(["--url", &url]);
    let result = command(cmd).await;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(
        seen.0
            .lock()
            .unwrap()
            .iter()
            .any(|(kind, _, _)| kind == "completion")
    );
    assert!(output.join("document/vlm/document.md").is_file());
    assert!(!output.join("document/native").exists());
}
