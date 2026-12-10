#![cfg(feature = "legacy-office")]

use crate::cli_support::*;
use crate::legacy_fixtures;
use crate::mock_support::*;
use crate::office_fixtures;

#[cfg(feature = "legacy-office")]
#[tokio::test]
async fn all_legacy_batch_uses_the_vlm_route_after_conversion() {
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

#[cfg(all(feature = "office", feature = "legacy-office"))]
#[tokio::test]
async fn legacy_batch_with_doomed_ooxml_candidate_still_reaches_vlm() {
    // A preflight-doomed OOXML candidate must not prevent the surviving legacy document from
    // reaching the VLM route after its best-effort PDF conversion.
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    std::fs::write(input.path().join("old.doc"), legacy_fixtures::doc()).unwrap();
    std::fs::write(input.path().join("huge.docx"), vec![0u8; 64 * 1024]).unwrap();
    let (url, seen) = mock().await;
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(input.path())
        .args(["-o"])
        .arg(output.path())
        .args(["--url", &url])
        .env("MINERU_OFFICE_INPUT_BYTES", "32768");
    let result = command(cmd).await;
    let stderr = String::from_utf8_lossy(&result.stderr);
    // The doomed .docx is announced in the preflight (the batch fails as a whole), but the
    // legacy document must still reach the VLM route.
    assert!(
        stderr.contains("exceeds office conversion input limit"),
        "{stderr}"
    );
    assert!(
        !stderr.contains("legacy best-effort PDF conversion failed"),
        "legacy conversion failed: {stderr}"
    );
    assert!(
        output.path().join("old/vlm/old.md").is_file(),
        "legacy document did not convert: {stderr}"
    );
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
async fn legacy_office_directory_input_extracts_every_format() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let fixtures = legacy_fixtures::all();
    for (index, fixture) in fixtures.iter().enumerate() {
        std::fs::write(
            input.path().join(format!("doc{index}.{}", fixture.kind)),
            &fixture.bytes,
        )
        .unwrap();
    }
    std::fs::write(input.path().join("skip.txt"), b"skip").unwrap();
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(input.path())
        .args(["-o"])
        .arg(output.path())
        .args(["--backend", "local"]);
    let result = command(cmd).await;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    for (index, fixture) in fixtures.iter().enumerate() {
        let stem = format!("doc{index}");
        let markdown = std::fs::read_to_string(
            output
                .path()
                .join(&stem)
                .join("office")
                .join(format!("{stem}.md")),
        )
        .unwrap_or_else(|_| panic!("missing output for {}", fixture.kind));
        assert!(
            !markdown.contains('\u{fffd}'),
            "{}: replacement character",
            fixture.kind
        );
        for expected in fixture.expected {
            assert!(
                markdown.contains(expected),
                "{}: missing {expected:?}",
                fixture.kind
            );
        }
    }
    assert!(String::from_utf8_lossy(&result.stderr).contains("skip.txt"));
}

#[cfg(all(feature = "office", feature = "legacy-office"))]
#[tokio::test]
async fn mixed_legacy_and_ooxml_batch_handles_both_kinds_in_order() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    std::fs::write(input.path().join("old.doc"), legacy_fixtures::doc()).unwrap();
    std::fs::write(input.path().join("word.docx"), office_fixtures::docx()).unwrap();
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
    // The legacy doc takes the best-effort PDF lane and is parsed by the VLM too.
    let _markdown = std::fs::read_to_string(output.path().join("old/vlm/old.md")).unwrap();
    assert!(output.path().join("old/vlm/old_origin.doc").is_file());
    assert_eq!(
        seen.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(kind, _, _)| kind == "completion")
            .count(),
        2
    );
    // The OOXML doc still takes the PDF -> VLM lane with its origin preserved.
    assert!(output.path().join("word/office/word_origin.docx").is_file());
    assert!(output.path().join("word/office/word.md").is_file());
}
