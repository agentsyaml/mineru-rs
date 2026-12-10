use image::{DynamicImage, ImageBuffer, ImageFormat, Rgba};
use mineru::{
    OfficeWorkers, OfficialPdfOptions,
    input_prepare::{DocumentKind, RasterWorkers, prepare as core_prepare},
};
use std::{io::Cursor, time::Duration};

pub(crate) fn workers() -> OfficeWorkers {
    OfficeWorkers::new().unwrap()
}
pub(crate) fn options() -> OfficialPdfOptions {
    OfficialPdfOptions::default()
}
pub(crate) fn rgba() -> DynamicImage {
    DynamicImage::ImageRgba8(ImageBuffer::from_pixel(2, 3, Rgba([10, 20, 30, 255])))
}
pub(crate) fn encoded(format: ImageFormat) -> Vec<u8> {
    let mut bytes = Vec::new();
    rgba()
        .write_to(&mut Cursor::new(&mut bytes), format)
        .unwrap();
    bytes
}
pub(crate) fn oriented_jpeg() -> Vec<u8> {
    let mut jpeg = encoded(ImageFormat::Jpeg);
    // APP1 Exif, little-endian TIFF IFD with Orientation=6 (rotate 90° CW).
    let exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
    let mut output = vec![0xff, 0xd8, 0xff, 0xe1, 0, exif.len() as u8 + 2];
    output.extend_from_slice(exif);
    output.extend_from_slice(&jpeg.split_off(2));
    output
}
pub(crate) async fn prepared(
    bytes: Vec<u8>,
    kind: DocumentKind,
    options: &OfficialPdfOptions,
) -> Vec<u8> {
    let value = prepare(bytes, kind, options, &workers(), Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(value.kind, kind);
    value.bytes.to_vec()
}
pub(crate) async fn prepare(
    bytes: Vec<u8>,
    kind: DocumentKind,
    options: &OfficialPdfOptions,
    workers: &OfficeWorkers,
    remaining: Duration,
) -> Result<mineru::input_prepare::PreparedPdf, String> {
    let raster_workers = RasterWorkers::default();
    let result = core_prepare(bytes, kind, options, workers, &raster_workers, remaining).await;
    raster_workers.drain().await;
    result
}
pub(crate) fn assert_one_page(pdf: &[u8]) {
    let document = lopdf::Document::load_mem(pdf).unwrap();
    assert!(!document.is_encrypted());
    assert_eq!(document.get_pages().len(), 1);
}
