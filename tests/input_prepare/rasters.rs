use crate::support::{
    assert_one_page, encoded, options, oriented_jpeg, prepare, prepared, workers,
};
use image::{DynamicImage, ImageBuffer, ImageFormat, Rgba};
use mineru::{OfficialPdfOptions, input_prepare::DocumentKind};
use std::{io::Cursor, sync::Arc, time::Duration};

#[tokio::test]
async fn static_rasters_become_bounded_one_page_pdfs() {
    for (kind, format) in [
        (DocumentKind::Png, ImageFormat::Png),
        (DocumentKind::Jpeg, ImageFormat::Jpeg),
        (DocumentKind::Jpg, ImageFormat::Jpeg),
        (DocumentKind::Webp, ImageFormat::WebP),
        (DocumentKind::Gif, ImageFormat::Gif),
        (DocumentKind::Bmp, ImageFormat::Bmp),
        (DocumentKind::Tiff, ImageFormat::Tiff),
    ] {
        let options = options();
        let pdf = prepared(encoded(format), kind, &options).await;
        assert!(pdf.len() <= options.max_pdf_bytes);
        assert_one_page(&pdf);
    }
}

#[tokio::test]
async fn image_content_must_match_declaration_and_be_well_formed() {
    let w = workers();
    let o = options();
    assert!(
        prepare(
            encoded(ImageFormat::Png),
            DocumentKind::Jpeg,
            &o,
            &w,
            Duration::from_secs(1)
        )
        .await
        .is_err()
    );
    assert!(
        prepare(
            b"not an image".to_vec(),
            DocumentKind::Png,
            &o,
            &w,
            Duration::from_secs(1)
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn png_alpha_is_flattened_to_white_and_rgb_is_flate_compressed() {
    let image = DynamicImage::ImageRgba8(ImageBuffer::from_pixel(32, 32, Rgba([0, 0, 0, 0])));
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .unwrap();
    let pdf = prepared(png, DocumentKind::Png, &options()).await;
    let document = lopdf::Document::load_mem(&pdf).unwrap();
    let stream = document
        .objects
        .values()
        .find_map(|o| {
            let stream = o.as_stream().ok()?;
            (stream.dict.get(b"Subtype").ok()?.as_name().ok()? == b"Image").then_some(stream)
        })
        .unwrap();
    assert_eq!(
        stream.dict.get(b"Filter").unwrap().as_name().unwrap(),
        b"FlateDecode"
    );
    assert_eq!(
        &stream.decompressed_content().unwrap()[..3],
        &[255, 255, 255]
    );
}

#[tokio::test]
async fn jpeg_exif_orientation_swaps_embedded_image_dimensions() {
    let pdf = prepared(oriented_jpeg(), DocumentKind::Jpeg, &options()).await;
    let document = lopdf::Document::load_mem(&pdf).unwrap();
    let image = document
        .objects
        .values()
        .find_map(|o| {
            let stream = o.as_stream().ok()?;
            (stream.dict.get(b"Subtype").ok()?.as_name().ok()? == b"Image").then_some(stream)
        })
        .unwrap();
    assert_eq!(image.dict.get(b"Width").unwrap().as_i64().unwrap(), 3);
    assert_eq!(image.dict.get(b"Height").unwrap().as_i64().unwrap(), 2);
}

#[tokio::test]
async fn jp2_fixture_is_validated_and_embedded_as_jpx() {
    let jp2 = include_bytes!("../fixtures/input/tiny-rgb.jp2").to_vec();
    assert!(hayro_jpeg2000::Image::new(&jp2, &hayro_jpeg2000::DecodeSettings::default()).is_ok());
    let pdf = prepared(jp2.clone(), DocumentKind::Jp2, &options()).await;
    assert_one_page(&pdf);
    let document = lopdf::Document::load_mem(&pdf).unwrap();
    let image = document
        .objects
        .values()
        .find_map(|o| {
            let stream = o.as_stream().ok()?;
            (stream.dict.get(b"Subtype").ok()?.as_name().ok()? == b"Image").then_some(stream)
        })
        .unwrap();
    assert_eq!(
        image.dict.get(b"Filter").unwrap().as_name().unwrap(),
        b"JPXDecode"
    );
    let data: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(pdf);
    let rendered = hayro::render(
        hayro::hayro_syntax::Pdf::new(data)
            .unwrap()
            .pages()
            .get(0)
            .unwrap(),
        &hayro::hayro_interpret::InterpreterSettings::default(),
        &hayro::RenderSettings {
            x_scale: 200.0 / 72.0,
            y_scale: 200.0 / 72.0,
            width: Some(1),
            height: Some(1),
            bg_color: hayro::vello_cpu::color::palette::css::WHITE,
        },
    );
    assert_eq!(rendered.data_as_u8_slice().len(), 4);
    let w = workers();
    assert!(
        prepare(
            jp2[..jp2.len() / 2].to_vec(),
            DocumentKind::Jp2,
            &options(),
            &w,
            Duration::from_secs(1)
        )
        .await
        .is_err()
    );
    for o in [
        OfficialPdfOptions {
            max_page_pixels: 0,
            ..options()
        },
        OfficialPdfOptions {
            max_rendered_image_bytes: 1,
            ..options()
        },
    ] {
        assert!(
            prepare(
                jp2.clone(),
                DocumentKind::Jp2,
                &o,
                &w,
                Duration::from_secs(1)
            )
            .await
            .is_err()
        );
    }
}
