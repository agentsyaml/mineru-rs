use crate::cli_support::*;
use crate::official_shims::*;
use serde_json::Value;

#[cfg(unix)]
#[tokio::test]
async fn official_shim_normalizes_bare_image_assets_and_references() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let output = dir.path().join("out");
    let python = fake_official_asset_shim_python(dir.path(), "figure.jpg");
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(pdf)
        .args([
            "-o",
            output.to_str().unwrap(),
            "--backend",
            "hybrid-http-client",
            "--official-python",
        ])
        .arg(python);
    let result = command(cmd).await;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );

    let bundle = output.join("document/hybrid-v4");
    assert_eq!(
        std::fs::read(bundle.join("images/figure.jpg")).unwrap(),
        b"\xff\xd8\x00\xff\xd9"
    );
    assert_eq!(
        std::fs::read_to_string(bundle.join("markdown.md")).unwrap(),
        "![figure](images/figure.jpg)\n"
    );
    let middle: Value =
        serde_json::from_slice(&std::fs::read(bundle.join("middle_json.json")).unwrap()).unwrap();
    assert_eq!(middle["schema"], "docvortex.middle");
    assert_eq!(middle["schema_version"], "2.0");
    assert_eq!(middle["is_full_document"], true);
    assert_eq!(middle["pages"][0]["image_path"], "images/figure.jpg");
    assert_eq!(middle["pages"][0]["figure.jpg"], "ordinary-key");
    assert!(!bundle.join("content_list.json").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn official_shim_rejects_unsafe_bare_image_paths() {
    for path in [
        "/figure.jpg",
        "../figure.jpg",
        "nested/figure.jpg",
        r#"nested\figure.jpg"#,
        "figure.jpg\0",
        "figure.jpg.",
        "CON.jpg",
        "images/../figure.jpg",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let pdf = input(&dir);
        let output = dir.path().join("out");
        let python = fake_official_asset_shim_python(dir.path(), path);
        let mut cmd = mineru();
        cmd.args(["-p"])
            .arg(pdf)
            .args([
                "-o",
                output.to_str().unwrap(),
                "--backend",
                "hybrid-http-client",
                "--official-python",
            ])
            .arg(python);
        let result = command(cmd).await;
        assert!(
            !result.status.success(),
            "unsafe path unexpectedly succeeded: {path}"
        );
        assert!(!output.exists(), "unsafe path was published: {path}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn official_shim_enforces_package_pin_and_save_cap() {
    let bad_dir = tempfile::tempdir().unwrap();
    let bad_pdf = input(&bad_dir);
    let bad_output = bad_dir.path().join("out");
    let bad_python = fake_official_shim_python(bad_dir.path(), "3.4.5", false);
    let mut bad_cmd = mineru();
    bad_cmd
        .args(["-p"])
        .arg(bad_pdf)
        .args(["-o"])
        .arg(&bad_output)
        .args(["--backend", "hybrid-http-client", "--official-python"])
        .arg(bad_python);
    let bad_result = command(bad_cmd).await;
    assert!(!bad_result.status.success());
    assert!(
        unstamped(&bad_result.stderr)
            .join("\n")
            .contains("package version is not 4.4.3")
    );
    assert!(!bad_dir.path().join("fake-mineru-record.json").exists());
    assert!(!bad_output.exists());

    let cap_dir = tempfile::tempdir().unwrap();
    let cap_pdf = input(&cap_dir);
    let cap_output = cap_dir.path().join("out");
    let cap_python = fake_official_shim_python(cap_dir.path(), "4.4.3", true);
    let mut cap_cmd = mineru();
    cap_cmd
        .args(["-p"])
        .arg(cap_pdf)
        .args(["-o"])
        .arg(&cap_output)
        .args(["--backend", "hybrid-http-client", "--official-python"])
        .arg(cap_python)
        .args(["--max-output-bytes", "1024"]);
    let cap_result = command(cap_cmd).await;
    assert!(!cap_result.status.success());
    assert!(
        unstamped(&cap_result.stderr)
            .join("\n")
            .contains("official bundle exceeds configured byte limit"),
        "{}",
        String::from_utf8_lossy(&cap_result.stderr)
    );
    assert!(!cap_output.exists());
}

#[cfg(unix)]
#[tokio::test]
async fn direct_hybrid_default_official_options_reach_the_shim() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = input(&dir);
    let output = dir.path().join("out");
    let python = fake_official_shim_python(dir.path(), "4.4.3", false);
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(pdf)
        .args(["-o"])
        .arg(&output)
        .args(["--backend", "hybrid-http-client", "--official-python"])
        .arg(python);
    let result = command(cmd).await;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let record: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("fake-mineru-record.json")).unwrap())
            .unwrap();
    assert_eq!(record["kwargs"]["tier"], "standard");
    assert!(record["kwargs"].get("page_range").is_none());
}
