use crate::OfficialPdfOptions;
use bytes::Bytes;
use hayro_jpeg2000::{DecodeSettings, Image as Jp2Image};
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use lopdf::{Document, Object, Stream, dictionary};
use std::io::{BufReader, Cursor};

use super::kind::DocumentKind;

pub(super) fn format_for(kind: DocumentKind) -> Option<ImageFormat> {
    Some(match kind {
        DocumentKind::Png => ImageFormat::Png,
        DocumentKind::Jpeg | DocumentKind::Jpg => ImageFormat::Jpeg,
        DocumentKind::Webp => ImageFormat::WebP,
        DocumentKind::Gif => ImageFormat::Gif,
        DocumentKind::Bmp => ImageFormat::Bmp,
        DocumentKind::Tiff => ImageFormat::Tiff,
        _ => return None,
    })
}

/// Validate an image for the direct official Hybrid lane without materializing a PDF.
pub(crate) fn preflight_image(
    bytes: &[u8],
    declared: DocumentKind,
    options: &OfficialPdfOptions,
) -> Result<(), String> {
    if declared == DocumentKind::Jp2 {
        let image = Jp2Image::new(bytes, &DecodeSettings::default()).map_err(|_| "invalid JP2")?;
        limits(image.width(), image.height(), options)?;
        return Ok(());
    }
    let expected = format_for(declared).ok_or("unsupported document kind")?;
    let reader = ImageReader::with_format(Cursor::new(bytes), expected);
    let mut decoder = reader.into_decoder().map_err(|_| "invalid image")?;
    let (w, h) = decoder.dimensions();
    limits(w, h, options)?;
    reject_animation(bytes, expected)?;
    decoder.orientation().map_err(|_| "invalid image")?;
    DynamicImage::from_decoder(decoder)
        .map(|_| ())
        .map_err(|_| "invalid image")?;
    Ok(())
}

pub(super) fn image_pdf(
    bytes: Bytes,
    expected: ImageFormat,
    options: &OfficialPdfOptions,
) -> Result<Vec<u8>, String> {
    let reader = ImageReader::with_format(Cursor::new(&bytes), expected);
    let mut decoder = reader.into_decoder().map_err(|_| "invalid image")?;
    let (w, h) = decoder.dimensions();
    limits(w, h, options)?;
    reject_animation(&bytes, expected)?;
    let orientation = decoder.orientation().map_err(|_| "invalid image")?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| "invalid image")?;
    image.apply_orientation(orientation);
    let rgb = white_rgb(image);
    limits(rgb.width(), rgb.height(), options)?;
    pdf_from_rgb(rgb.width(), rgb.height(), rgb.into_raw(), options)
}
pub(super) fn jp2_pdf(bytes: Bytes, options: &OfficialPdfOptions) -> Result<Vec<u8>, String> {
    let image = Jp2Image::new(&bytes, &DecodeSettings::default()).map_err(|_| "invalid JP2")?;
    let (w, h) = (image.width(), image.height());
    limits(w, h, options)?;
    // Image::new validates the JP2/J2C container and codestream header; JPXDecode
    // retains the validated source bytes without allocating a second raster.
    pdf_from_jpx(w, h, bytes.to_vec(), options)
}
fn limits(w: u32, h: u32, o: &OfficialPdfOptions) -> Result<(), String> {
    let px = (w as u64)
        .checked_mul(h as u64)
        .ok_or("image dimensions overflow")?;
    let rgb = px.checked_mul(3).ok_or("image dimensions overflow")?;
    if w > u16::MAX as u32
        || h > u16::MAX as u32
        || px > o.max_page_pixels
        || rgb > o.max_rendered_image_bytes.min(o.max_in_flight_image_bytes) as u64
    {
        Err("image exceeds limits".into())
    } else {
        Ok(())
    }
}
fn white_rgb(image: DynamicImage) -> image::RgbImage {
    let rgba = image.to_rgba8();
    image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y);
        let a = p[3] as u16;
        image::Rgb([
            ((p[0] as u16 * a + 255 * (255 - a)) / 255) as u8,
            ((p[1] as u16 * a + 255 * (255 - a)) / 255) as u8,
            ((p[2] as u16 * a + 255 * (255 - a)) / 255) as u8,
        ])
    })
}
fn pdf_from_rgb(w: u32, h: u32, data: Vec<u8>, o: &OfficialPdfOptions) -> Result<Vec<u8>, String> {
    let mut doc = Document::with_version("1.5");
    let mut stream = Stream::new(
        dictionary! {"Type"=>"XObject","Subtype"=>"Image","Width"=>w as i64,"Height"=>h as i64,"ColorSpace"=>"DeviceRGB","BitsPerComponent"=>8},
        data,
    );
    stream.compress().map_err(|_| "image compression failed")?;
    let image = doc.add_object(stream);
    finish_image_pdf(&mut doc, image, w, h, o)
}
fn pdf_from_jpx(w: u32, h: u32, data: Vec<u8>, o: &OfficialPdfOptions) -> Result<Vec<u8>, String> {
    let mut doc = Document::with_version("1.5");
    // JPXDecode carries its own colorspace and component metadata.
    let image = doc.add_object(Stream::new(dictionary!{"Type"=>"XObject","Subtype"=>"Image","Width"=>w as i64,"Height"=>h as i64,"Filter"=>"JPXDecode"}, data));
    finish_image_pdf(&mut doc, image, w, h, o)
}
fn finish_image_pdf(
    doc: &mut Document,
    image: lopdf::ObjectId,
    w: u32,
    h: u32,
    o: &OfficialPdfOptions,
) -> Result<Vec<u8>, String> {
    let content = doc.add_object(Stream::new(
        dictionary! {},
        format!(
            "q {} 0 0 {} 0 0 cm /Im0 Do Q",
            w as f64 * 72.0 / 200.0,
            h as f64 * 72.0 / 200.0
        )
        .into_bytes(),
    ));
    let page=doc.add_object(dictionary!{"Type"=>"Page","MediaBox"=>vec![0.into(),0.into(),(w as f64*72./200.).into(),(h as f64*72./200.).into()],"Resources"=>dictionary!{"XObject"=>dictionary!{"Im0"=>image}},"Contents"=>content});
    let pages = doc.new_object_id();
    doc.objects.insert(
        pages,
        Object::Dictionary(dictionary! {"Type"=>"Pages","Kids"=>vec![page.into()],"Count"=>1}),
    );
    doc.get_object_mut(page)
        .map_err(|_| "PDF construction failed")?
        .as_dict_mut()
        .map_err(|_| "PDF construction failed")?
        .set("Parent", pages);
    let catalog = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|_| "PDF construction failed")?;
    validate_image_pdf(&out, o)?;
    Ok(out)
}
pub(super) fn validate_prepared_pdf(bytes: &[u8], o: &OfficialPdfOptions) -> Result<(), String> {
    if bytes.len() > o.max_pdf_bytes {
        return Err(format!(
            "PDF exceeds size limit ({} bytes; limit {} bytes); raise with --max-pdf-bytes or MINERU_MAX_PDF_BYTES",
            bytes.len(),
            o.max_pdf_bytes
        ));
    }
    let doc = Document::load_mem(bytes).map_err(|_| "invalid generated PDF")?;
    if doc.is_encrypted() || doc.get_pages().is_empty() || doc.get_pages().len() > o.max_pages {
        return Err("PDF page limit exceeded".into());
    }
    Ok(())
}
fn validate_image_pdf(bytes: &[u8], o: &OfficialPdfOptions) -> Result<(), String> {
    validate_prepared_pdf(bytes, o)?;
    (Document::load_mem(bytes)
        .map_err(|_| "invalid generated PDF")?
        .get_pages()
        .len()
        == 1)
        .then_some(())
        .ok_or("generated PDF is not one page".into())
}
fn reject_animation(bytes: &[u8], f: ImageFormat) -> Result<(), String> {
    match f {
        ImageFormat::Png => image::codecs::png::PngDecoder::new(BufReader::new(Cursor::new(bytes)))
            .map_err(|_| "invalid image")?
            .is_apng()
            .map_err(|_| "invalid image")?
            .then_some(()),
        ImageFormat::WebP => image::codecs::webp::WebPDecoder::new(Cursor::new(bytes))
            .map_err(|_| "invalid image")?
            .has_animation()
            .then_some(()),
        ImageFormat::Gif => {
            let mut frames = image::codecs::gif::GifDecoder::new(Cursor::new(bytes))
                .map_err(|_| "invalid image")?
                .into_frames();
            frames.next().transpose().map_err(|_| "invalid image")?;
            frames
                .next()
                .transpose()
                .map_err(|_| "invalid image")?
                .is_some()
                .then_some(())
        }
        ImageFormat::Tiff => tiff::decoder::Decoder::new(Cursor::new(bytes))
            .map_err(|_| "invalid image")?
            .more_images()
            .then_some(()),
        _ => None,
    }
    .map_or(Ok(()), |_| {
        Err("animated or multi-page images are unsupported".into())
    })
}
