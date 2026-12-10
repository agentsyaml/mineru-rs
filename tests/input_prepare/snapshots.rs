use crate::support::{encoded, options, prepare, rgba, workers};
use bytes::Bytes;
use image::ImageFormat;
use mineru::input_prepare::{DocumentKind, RasterWorkers, prepare as core_prepare};
use std::{io::Cursor, time::Duration};

#[tokio::test]
async fn prepared_snapshots_keep_pdf_storage_and_exact_inputs() {
    let workers = workers();
    let raster = RasterWorkers::default();
    let pdf = Bytes::from_static(b"%PDF-1.4\n%%EOF");
    let prepared_pdf = core_prepare(
        pdf.clone(),
        DocumentKind::Pdf,
        &options(),
        &workers,
        &raster,
        Duration::from_secs(1),
    )
    .await
    .unwrap();
    assert_eq!(prepared_pdf.bytes.as_ptr(), prepared_pdf.original.as_ptr());
    let image = Bytes::from(encoded(ImageFormat::Png));
    let prepared_image = core_prepare(
        image.clone(),
        DocumentKind::Png,
        &options(),
        &workers,
        &raster,
        Duration::from_secs(1),
    )
    .await
    .unwrap();
    assert_eq!(prepared_image.original, image);
    raster.drain().await;
}

#[tokio::test]
async fn real_animated_and_multipage_images_are_rejected() {
    let mut gif = Vec::new();
    let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
    encoder
        .encode_frame(image::Frame::new(rgba().to_rgba8()))
        .unwrap();
    encoder
        .encode_frame(image::Frame::new(rgba().to_rgba8()))
        .unwrap();
    drop(encoder);
    let mut tiff = Cursor::new(Vec::new());
    {
        let mut e = tiff::encoder::TiffEncoder::new(&mut tiff).unwrap();
        e.new_image::<tiff::encoder::colortype::RGB8>(2, 3)
            .unwrap()
            .write_data(&[0; 18])
            .unwrap();
        e.new_image::<tiff::encoder::colortype::RGB8>(2, 3)
            .unwrap()
            .write_data(&[0; 18])
            .unwrap();
    }
    let apng = include_bytes!("../fixtures/input/two-frame.apng").to_vec();
    assert!(
        image::codecs::png::PngDecoder::new(Cursor::new(&apng))
            .unwrap()
            .is_apng()
            .unwrap()
    );
    let webp = include_bytes!("../fixtures/input/two-frame.webp").to_vec();
    assert!(
        image::codecs::webp::WebPDecoder::new(Cursor::new(&webp))
            .unwrap()
            .has_animation()
    );
    let cases = [
        (gif, DocumentKind::Gif),
        (apng, DocumentKind::Png),
        (webp, DocumentKind::Webp),
        (tiff.into_inner(), DocumentKind::Tiff),
    ];
    for (bytes, kind) in cases {
        let error = prepare(bytes, kind, &options(), &workers(), Duration::from_secs(1))
            .await
            .unwrap_err();
        assert!(
            error.contains("animated or multi-page images are unsupported"),
            "{error}"
        );
    }
}
