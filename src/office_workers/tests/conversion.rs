use super::super::OfficeConvertError;
use super::super::probe::STDERR_CAP;
use super::super::types::ConvertMode;
use super::{convert, workers};
use lopdf::Document;
use std::time::Duration;

#[tokio::test]
async fn valid_pdf_with_concurrent_pipes_succeeds() {
    assert!(
        convert(&workers(), "ok")
            .await
            .unwrap()
            .starts_with(b"%PDF-")
    );
}

#[tokio::test]
async fn successful_warning_is_sanitized_and_convert_discards_it() {
    let w = workers();
    let (pdf, warning) = w
        .convert_with_warning("warning", b"input".to_vec(), Duration::from_secs(5))
        .await
        .unwrap();
    let warning = warning.unwrap();
    assert!(pdf.starts_with(b"%PDF-") && warning.len() <= STDERR_CAP);
    assert!(!warning.contains("secret") && !warning.contains("example.test"));
    assert!(!warning.chars().any(char::is_control));
    assert!(
        w.convert("warning", b"input".to_vec(), Duration::from_secs(5))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn crash_and_stderr_overflow_have_bounded_diagnostics() {
    let error = convert(&workers(), "crash").await.unwrap_err().to_string();
    assert!(error.contains("bad") && error.contains("diagnostic"));
    assert!(error.len() <= STDERR_CAP + 64 && !error.contains('\0'));
    assert!(!error.contains("secret"));
    assert!(
        convert(&workers(), "errlarge")
            .await
            .unwrap()
            .starts_with(b"%PDF-")
    );
}
#[tokio::test]
async fn nonzero_status_never_waits_unbounded_for_stderr() {
    let w = workers();
    let start = tokio::time::Instant::now();
    let error = convert(&w, "child_failure_stderr_hang").await.unwrap_err();
    assert!(error.to_string().contains("child failed"));
    assert!(start.elapsed() < Duration::from_secs(1));
}
#[tokio::test]
async fn invalid_multibyte_stderr_is_bounded_and_safe() {
    let error = convert(&workers(), "unicode_invalid_stderr")
        .await
        .unwrap_err();
    let OfficeConvertError::Failed(message) = error else {
        panic!("wrong error")
    };
    assert!(!message.is_empty() && message.len() <= STDERR_CAP);
    assert!(!message.chars().any(|c| c.is_control()));
}

#[tokio::test]
async fn signature_only_pdf_is_rejected() {
    assert!(convert(&workers(), "signature_only").await.is_err());
}

#[tokio::test]
async fn legacy_pdf_mode_uses_the_pdf_contract() {
    let pdf = workers()
        .convert_legacy_pdf("doc", b"input".to_vec(), Duration::from_secs(5))
        .await
        .unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    assert_eq!(Document::load_mem(&pdf).unwrap().get_pages().len(), 1);
}

#[tokio::test]
async fn text_mode_accepts_utf8_markdown_and_discards_warning() {
    let w = workers();
    let (text, warning) = w
        .convert_text_with_warning("ok_markdown", b"input".to_vec(), Duration::from_secs(5))
        .await
        .unwrap();
    assert!(text.starts_with(b"hello markdown"));
    assert!(String::from_utf8_lossy(&text).contains('中'));
    assert_eq!(warning, None);
    assert!(
        w.convert_text("ok_markdown", b"input".to_vec(), Duration::from_secs(5))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn text_mode_rejects_empty_and_non_utf8_output() {
    let w = workers();
    let error = w
        .convert_text("invalid_text", b"input".to_vec(), Duration::from_secs(5))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("invalid text output"), "{error}");
    let error = w
        .convert_text("empty_markdown", b"input".to_vec(), Duration::from_secs(5))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("invalid text output"), "{error}");
}

#[tokio::test]
async fn text_mode_honors_deadline_and_output_cap() {
    let w = workers();
    let start = tokio::time::Instant::now();
    assert!(
        w.convert_text("hang", vec![], Duration::from_millis(100))
            .await
            .is_err()
    );
    assert!(start.elapsed() < Duration::from_secs(2));
    let start = tokio::time::Instant::now();
    assert!(
        w.convert_text("largeout", vec![], Duration::from_secs(10))
            .await
            .is_err()
    );
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[tokio::test]
async fn native_pdf_mode_uses_the_bounded_markdown_contract() {
    let w = workers();
    let (markdown, warning) = w
        .convert_inner(
            "ok_markdown",
            b"input".to_vec(),
            Duration::from_secs(5),
            ConvertMode::NativePdf {
                max_pages: 10,
                max_output_bytes: w.limits.output_bytes,
            },
        )
        .await
        .unwrap();
    assert_eq!(warning, None);
    assert_eq!(markdown, b"hello markdown \xe4\xb8\xad\xe6\x96\x87");
}

#[tokio::test]
async fn native_pdf_mode_rejects_invalid_output_and_honors_timeout() {
    let w = workers();
    let error = w
        .convert_inner(
            "invalid_text",
            b"input".to_vec(),
            Duration::from_secs(5),
            ConvertMode::NativePdf {
                max_pages: 10,
                max_output_bytes: w.limits.output_bytes,
            },
        )
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("invalid text output"), "{error}");

    let error = w
        .convert_inner(
            "hang",
            b"input".to_vec(),
            Duration::from_millis(100),
            ConvertMode::NativePdf {
                max_pages: 10,
                max_output_bytes: w.limits.output_bytes,
            },
        )
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("timed out"), "{error}");

    let error = w
        .convert_native_pdf(
            b"input".to_vec(),
            10,
            w.limits.output_bytes + 1,
            Duration::from_secs(5),
        )
        .await;
    assert!(
        error
            .unwrap_err()
            .to_string()
            .contains("invalid native PDF request")
    );
}
