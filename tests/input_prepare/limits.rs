use crate::support::{assert_one_page, encoded, options, prepare, prepared, workers};
use image::ImageFormat;
use mineru::{
    OfficialPdfOptions,
    input_prepare::{DocumentKind, RasterWorkers, prepare as core_prepare},
};
use std::time::Duration;

#[tokio::test]
async fn limits_and_deadlines_reject_before_unbounded_work() {
    let png = encoded(ImageFormat::Png);
    let w = workers();
    assert!(
        prepare(
            png.clone(),
            DocumentKind::Png,
            &options(),
            &w,
            Duration::ZERO
        )
        .await
        .is_err()
    );
    let too_small = OfficialPdfOptions {
        max_pdf_bytes: png.len() - 1,
        ..options()
    };
    assert!(
        prepare(
            png.clone(),
            DocumentKind::Png,
            &too_small,
            &w,
            Duration::from_secs(1)
        )
        .await
        .is_err()
    );
    let pixels = OfficialPdfOptions {
        max_page_pixels: 5,
        ..options()
    };
    assert!(
        prepare(png, DocumentKind::Png, &pixels, &w, Duration::from_secs(1))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn non_pdf_page_ranges_are_normalized_before_validation() {
    let invalid_range = OfficialPdfOptions {
        start_page: 2,
        end_page: Some(1),
        ..options()
    };
    let image = prepare(
        encoded(ImageFormat::Png),
        DocumentKind::Png,
        &invalid_range,
        &workers(),
        Duration::from_secs(1),
    )
    .await
    .unwrap();
    assert_eq!(image.kind, DocumentKind::Png);
    assert_one_page(&image.bytes);
}

#[tokio::test]
async fn gif_dimensions_are_limited_before_frame_decode() {
    // GIF header declares 3x3, but the missing image data would fail frame decoding.
    let gif = b"GIF89a\x03\0\x03\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x03\0\x03\0\0\x02\x01\0\0;"
        .to_vec();
    let options = OfficialPdfOptions {
        max_page_pixels: 4,
        ..options()
    };
    assert_eq!(
        prepare(
            gif,
            DocumentKind::Gif,
            &options,
            &workers(),
            Duration::from_secs(1)
        )
        .await
        .unwrap_err(),
        "image exceeds limits"
    );
}

#[tokio::test]
async fn near_zero_raster_deadline_waits_for_its_tracked_owner() {
    let raster_workers = RasterWorkers::default();
    let result = core_prepare(
        encoded(ImageFormat::Png),
        DocumentKind::Png,
        &options(),
        &workers(),
        &raster_workers,
        Duration::from_nanos(1),
    )
    .await;
    assert_eq!(result.unwrap_err(), "input preparation deadline expired");
    raster_workers.drain().await;
}

#[tokio::test]
async fn exact_image_and_pdf_limits_hold_at_the_boundary() {
    let png = encoded(ImageFormat::Png);
    let w = workers();
    for (field, ok) in [(6, true), (5, false)] {
        let o = OfficialPdfOptions {
            max_page_pixels: field,
            ..options()
        };
        assert_eq!(
            prepare(
                png.clone(),
                DocumentKind::Png,
                &o,
                &w,
                Duration::from_secs(1)
            )
            .await
            .is_ok(),
            ok
        );
    }
    for rendered in [true, false] {
        for (cap, ok) in [(18, true), (17, false)] {
            let o = if rendered {
                OfficialPdfOptions {
                    max_rendered_image_bytes: cap,
                    ..options()
                }
            } else {
                OfficialPdfOptions {
                    max_in_flight_image_bytes: cap,
                    ..options()
                }
            };
            assert_eq!(
                prepare(
                    png.clone(),
                    DocumentKind::Png,
                    &o,
                    &w,
                    Duration::from_secs(1)
                )
                .await
                .is_ok(),
                ok
            );
        }
    }
    let pdf = prepared(png.clone(), DocumentKind::Png, &options()).await;
    assert!(png.len() < pdf.len());
    let exact = OfficialPdfOptions {
        max_pdf_bytes: pdf.len(),
        ..options()
    };
    assert!(
        prepare(
            png.clone(),
            DocumentKind::Png,
            &exact,
            &w,
            Duration::from_secs(1)
        )
        .await
        .is_ok()
    );
    assert!(
        prepare(
            png,
            DocumentKind::Png,
            &OfficialPdfOptions {
                max_pdf_bytes: exact.max_pdf_bytes - 1,
                ..options()
            },
            &w,
            Duration::from_secs(1)
        )
        .await
        .is_err()
    );
    let source = b"%PDF-1.4\n%%EOF".to_vec();
    let exact_source = OfficialPdfOptions {
        max_pdf_bytes: source.len(),
        ..options()
    };
    assert!(
        prepare(
            source.clone(),
            DocumentKind::Pdf,
            &exact_source,
            &w,
            Duration::from_secs(1)
        )
        .await
        .is_ok()
    );
    assert!(
        prepare(
            source,
            DocumentKind::Pdf,
            &OfficialPdfOptions {
                max_pdf_bytes: exact_source.max_pdf_bytes - 1,
                ..options()
            },
            &w,
            Duration::from_secs(1)
        )
        .await
        .is_err()
    );
}
