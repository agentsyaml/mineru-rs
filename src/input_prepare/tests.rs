use super::imaging::{preflight_image, validate_prepared_pdf};
use super::kind::DocumentKind;
#[cfg(feature = "legacy-office")]
use super::legacy::prepare_legacy_with_warning;
use super::prepare::{deadline_expired, prepare_with_warning};
use super::raster::RasterWorkers;
use crate::{OfficeWorkers, OfficialPdfOptions};
use bytes::Bytes;
use image::{DynamicImage, ImageFormat};
#[cfg(feature = "legacy-office")]
use lopdf::Document;
use std::{
    io::Cursor,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

#[test]
fn document_kind_suffixes_are_closed_and_case_insensitive() {
    let all = [
        DocumentKind::Pdf,
        DocumentKind::Png,
        DocumentKind::Jpeg,
        DocumentKind::Jpg,
        DocumentKind::Jp2,
        DocumentKind::Webp,
        DocumentKind::Gif,
        DocumentKind::Bmp,
        DocumentKind::Tiff,
        DocumentKind::Docx,
        DocumentKind::Pptx,
        DocumentKind::Xlsx,
        DocumentKind::Doc,
        DocumentKind::Ppt,
        DocumentKind::Xls,
        DocumentKind::Odt,
        DocumentKind::Rtf,
        DocumentKind::Epub,
        DocumentKind::Ods,
        DocumentKind::Odp,
        DocumentKind::Csv,
    ];
    for kind in all {
        assert_eq!(DocumentKind::from_suffix(kind.suffix()), Some(kind));
        assert_eq!(
            DocumentKind::from_suffix(&kind.suffix().to_ascii_uppercase()),
            Some(kind)
        );
    }
    assert_eq!(DocumentKind::from_suffix("txt"), None);
}

#[test]
fn office_and_legacy_office_kinds_partition() {
    let kinds = [
        DocumentKind::Pdf,
        DocumentKind::Png,
        DocumentKind::Jpeg,
        DocumentKind::Jpg,
        DocumentKind::Jp2,
        DocumentKind::Webp,
        DocumentKind::Gif,
        DocumentKind::Bmp,
        DocumentKind::Tiff,
        DocumentKind::Docx,
        DocumentKind::Pptx,
        DocumentKind::Xlsx,
        DocumentKind::Doc,
        DocumentKind::Ppt,
        DocumentKind::Xls,
        DocumentKind::Odt,
        DocumentKind::Rtf,
        DocumentKind::Epub,
        DocumentKind::Ods,
        DocumentKind::Odp,
        DocumentKind::Csv,
    ];
    for kind in kinds {
        assert!(
            !(kind.is_office() && kind.is_legacy_office()),
            "{kind:?} is both office and legacy office"
        );
    }
    for kind in [DocumentKind::Docx, DocumentKind::Pptx, DocumentKind::Xlsx] {
        assert!(kind.is_office() && !kind.is_legacy_office());
    }
    for kind in [
        DocumentKind::Doc,
        DocumentKind::Ppt,
        DocumentKind::Xls,
        DocumentKind::Odt,
        DocumentKind::Rtf,
        DocumentKind::Epub,
        DocumentKind::Ods,
        DocumentKind::Odp,
        DocumentKind::Csv,
    ] {
        assert!(!kind.is_office() && kind.is_legacy_office());
    }
}

#[test]
fn deadline_is_expired_at_the_boundary() {
    assert_eq!(
        deadline_expired(Instant::now()).unwrap_err(),
        "input preparation deadline expired"
    );
}

#[tokio::test]
async fn non_office_preparation_has_no_warning() {
    let workers = OfficeWorkers::with_executable("unused".into());
    let (prepared, warning) = prepare_with_warning(
        Bytes::from_static(b"%PDF-1.4"),
        DocumentKind::Pdf,
        &OfficialPdfOptions::default(),
        &workers,
        &RasterWorkers::default(),
        Duration::from_secs(1),
    )
    .await
    .unwrap();
    assert_eq!(prepared.kind, DocumentKind::Pdf);
    assert_eq!(warning, None);
}

#[cfg(feature = "legacy-office")]
#[tokio::test]
async fn legacy_preparation_validates_a_pdf_and_emits_the_fallback_warning() {
    let workers = OfficeWorkers::with_test_executable(std::env::current_exe().unwrap());
    let (prepared, warning) = prepare_legacy_with_warning(
        Bytes::from_static(b"fake legacy input"),
        DocumentKind::Doc,
        &OfficialPdfOptions::default(),
        &workers,
        Duration::from_secs(5),
    )
    .await
    .unwrap();
    assert_eq!(prepared.kind, DocumentKind::Doc);
    assert!(prepared.bytes.starts_with(b"%PDF-"));
    assert_eq!(
        Document::load_mem(&prepared.bytes)
            .unwrap()
            .get_pages()
            .len(),
        1
    );
    let warning = warning.unwrap();
    assert!(warning.contains("text-only") && warning.contains("may be lost"));
    assert!(warning.contains("non-ASCII") && warning.contains("?"));
    assert!(warning.contains("Microsoft Office"));
    workers.drain().await;
}

#[cfg(feature = "legacy-office")]
#[tokio::test]
async fn legacy_preparation_failure_recommends_office_conversion() {
    let workers = OfficeWorkers::with_executable("missing-legacy-helper".into());
    let error = prepare_legacy_with_warning(
        Bytes::from_static(b"fake legacy input"),
        DocumentKind::Doc,
        &OfficialPdfOptions::default(),
        &workers,
        Duration::from_secs(5),
    )
    .await
    .unwrap_err();
    assert!(error.contains("legacy best-effort PDF conversion failed"));
    assert!(error.contains("text-only") && error.contains("non-ASCII"));
    assert!(error.contains("Microsoft Office or LibreOffice"));
}

#[tokio::test]
async fn pdf_byte_limit_error_names_the_raise_knob() {
    let workers = OfficeWorkers::with_executable("unused".into());
    let mut options = OfficialPdfOptions::default();
    options.max_pdf_bytes = 4;
    let error = prepare_with_warning(
        Bytes::from_static(b"%PDF-1.4"),
        DocumentKind::Pdf,
        &options,
        &workers,
        &RasterWorkers::default(),
        Duration::from_secs(1),
    )
    .await
    .unwrap_err();
    assert!(error.contains("input exceeds PDF byte limit"));
    assert!(error.contains("--max-pdf-bytes") && error.contains("MINERU_MAX_PDF_BYTES"));
}

#[test]
fn prepared_pdf_size_error_names_the_raise_knob() {
    let mut options = OfficialPdfOptions::default();
    options.max_pdf_bytes = 4;
    let error = validate_prepared_pdf(b"0123456789", &options).unwrap_err();
    assert!(error.contains("PDF exceeds size limit"));
    assert!(error.contains("--max-pdf-bytes") && error.contains("MINERU_MAX_PDF_BYTES"));
}

#[test]
fn official_image_preflight_enforces_pixel_and_byte_boundaries() {
    let mut bytes = Vec::new();
    DynamicImage::new_rgb8(2, 3)
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .unwrap();
    let mut options = OfficialPdfOptions::default();
    assert!(preflight_image(&bytes, DocumentKind::Png, &options).is_ok());

    options.max_page_pixels = 5;
    assert_eq!(
        preflight_image(&bytes, DocumentKind::Png, &options).unwrap_err(),
        "image exceeds limits"
    );
    options.max_page_pixels = 6;
    options.max_rendered_image_bytes = 17;
    assert!(preflight_image(&bytes, DocumentKind::Png, &options).is_err());
    options.max_rendered_image_bytes = 18;
    options.max_in_flight_image_bytes = 17;
    assert!(preflight_image(&bytes, DocumentKind::Png, &options).is_err());
    options.max_in_flight_image_bytes = 18;
    assert!(preflight_image(&bytes, DocumentKind::Png, &options).is_ok());
}

#[test]
fn official_image_preflight_rejects_truncated_static_images() {
    for (kind, format) in [
        (DocumentKind::Png, ImageFormat::Png),
        (DocumentKind::Jpeg, ImageFormat::Jpeg),
        (DocumentKind::Webp, ImageFormat::WebP),
        (DocumentKind::Bmp, ImageFormat::Bmp),
        (DocumentKind::Tiff, ImageFormat::Tiff),
    ] {
        let mut bytes = Vec::new();
        DynamicImage::new_rgb8(2, 3)
            .write_to(&mut Cursor::new(&mut bytes), format)
            .unwrap();
        bytes.truncate(bytes.len() / 2);
        assert!(
            preflight_image(&bytes, kind, &OfficialPdfOptions::default()).is_err(),
            "truncated {} was accepted",
            kind.suffix()
        );
    }
}

#[tokio::test]
async fn raster_owner_survives_caller_abort_and_drain_closes_admission() {
    let workers = RasterWorkers::default();
    let (started_send, started) = oneshot::channel();
    let (release_send, release) = std::sync::mpsc::channel();
    let done = Arc::new(AtomicBool::new(false));
    let job_workers = workers.clone();
    let job_done = done.clone();
    let caller = tokio::spawn(async move {
        job_workers
            .submit(move || {
                let _ = started_send.send(());
                release.recv().unwrap();
                job_done.store(true, Ordering::SeqCst);
                Ok(())
            })
            .await
    });
    started.await.unwrap();
    caller.abort();
    let _ = caller.await;
    let mut draining = tokio::spawn({
        let workers = workers.clone();
        async move { workers.drain().await }
    });
    assert!(
        tokio::time::timeout(Duration::from_millis(20), &mut draining)
            .await
            .is_err()
    );
    release_send.send(()).unwrap();
    draining.await.unwrap();
    assert!(done.load(Ordering::SeqCst));
    assert_eq!(
        workers.submit(|| Ok(())).await.unwrap_err(),
        "image preparation workers are draining"
    );
}

#[tokio::test]
async fn concurrent_drains_wait_for_the_same_blocked_owner() {
    let workers = RasterWorkers::default();
    let (started_send, started) = oneshot::channel();
    let (release_send, release) = std::sync::mpsc::channel();
    let job_workers = workers.clone();
    let caller = tokio::spawn(async move {
        job_workers
            .submit(move || {
                let _ = started_send.send(());
                release.recv().unwrap();
                Ok(())
            })
            .await
    });
    started.await.unwrap();
    caller.abort();
    let _ = caller.await;

    let mut first = tokio::spawn({
        let workers = workers.clone();
        async move { workers.drain().await }
    });
    let mut second = tokio::spawn({
        let workers = workers.clone();
        async move { workers.drain().await }
    });
    assert!(
        tokio::time::timeout(Duration::from_millis(20), async {
            tokio::select! {
                _ = &mut first => (),
                _ = &mut second => (),
            }
        })
        .await
        .is_err()
    );
    release_send.send(()).unwrap();
    first.await.unwrap();
    second.await.unwrap();
}
