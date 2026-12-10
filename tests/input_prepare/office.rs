use crate::office_fixtures;
use crate::support::{assert_one_page, options, prepare};
use mineru::{OfficeWorkers, OfficialPdfOptions, input_prepare::DocumentKind};
use std::{path::PathBuf, time::Duration};

#[cfg(feature = "office")]
#[tokio::test]
#[ignore = "real Office conversion e2e"]
async fn office_prepare_uses_real_helper_and_accepts_multiple_pages() {
    let workers =
        OfficeWorkers::with_executable(PathBuf::from(env!("CARGO_BIN_EXE_mineru-office-convert")));
    for (bytes, kind) in [
        (office_fixtures::docx(), DocumentKind::Docx),
        (office_fixtures::pptx(), DocumentKind::Pptx),
        (office_fixtures::xlsx(), DocumentKind::Xlsx),
    ] {
        let original = bytes.clone();
        let invalid_range = OfficialPdfOptions {
            start_page: 2,
            end_page: Some(1),
            ..options()
        };
        let value = prepare(
            bytes,
            kind,
            &invalid_range,
            &workers,
            Duration::from_secs(60),
        )
        .await
        .unwrap_or_else(|error| panic!("{kind:?}: {error}"));
        assert_eq!(value.kind, kind);
        assert_eq!(value.original, original);
        assert_one_page(&value.bytes);
    }
    let two = office_fixtures::pptx_two_slides();
    let value = prepare(
        two.clone(),
        DocumentKind::Pptx,
        &OfficialPdfOptions {
            max_pages: 2,
            ..options()
        },
        &workers,
        Duration::from_secs(60),
    )
    .await
    .unwrap();
    assert_eq!(
        lopdf::Document::load_mem(&value.bytes)
            .unwrap()
            .get_pages()
            .len(),
        2
    );
    assert!(
        prepare(
            two,
            DocumentKind::Pptx,
            &OfficialPdfOptions {
                max_pages: 1,
                ..options()
            },
            &workers,
            Duration::from_secs(60)
        )
        .await
        .is_err()
    );
    let bad_workers = OfficeWorkers::with_executable(PathBuf::from("definitely-not-a-helper"));
    let error = prepare(
        office_fixtures::docx(),
        DocumentKind::Pptx,
        &options(),
        &bad_workers,
        Duration::from_secs(1),
    )
    .await
    .unwrap_err();
    assert_eq!(error, "suffix/content mismatch");
    bad_workers.drain().await;

    let source = office_fixtures::docx();
    let generated = prepare(
        source.clone(),
        DocumentKind::Docx,
        &options(),
        &workers,
        Duration::from_secs(60),
    )
    .await
    .unwrap()
    .bytes;
    assert!(source.len() < generated.len());
    assert!(
        prepare(
            source,
            DocumentKind::Docx,
            &OfficialPdfOptions {
                max_pdf_bytes: generated.len() - 1,
                ..options()
            },
            &workers,
            Duration::from_secs(60),
        )
        .await
        .is_err()
    );
    workers.drain().await;

    let abort_workers =
        OfficeWorkers::with_executable(PathBuf::from(env!("CARGO_BIN_EXE_mineru-office-convert")));
    let task_workers = abort_workers.clone();
    let task = tokio::spawn(async move {
        prepare(
            office_fixtures::docx_large(),
            DocumentKind::Docx,
            &options(),
            &task_workers,
            Duration::from_secs(10),
        )
        .await
    });
    tokio::task::yield_now().await;
    tokio::time::sleep(Duration::from_millis(10)).await;
    task.abort();
    let _ = task.await;
    tokio::time::timeout(Duration::from_secs(10), abort_workers.drain())
        .await
        .unwrap();

    let deadline_workers =
        OfficeWorkers::with_executable(PathBuf::from(env!("CARGO_BIN_EXE_mineru-office-convert")));
    let _ = prepare(
        office_fixtures::docx(),
        DocumentKind::Docx,
        &options(),
        &deadline_workers,
        Duration::from_nanos(1),
    )
    .await;
    deadline_workers.drain().await;
}
