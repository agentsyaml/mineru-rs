use super::*;
use image::{DynamicImage, ImageFormat, RgbImage};
use std::io::Cursor;

pub(super) fn gradient_page() -> Arc<RgbImage> {
    // Horizontal gradient: the three 300/1000-wide crops land on x = 0, 9, 19, so every
    // candidate's top-left pixel is distinct and rotation-independent (`rotate_up` is Deg0).
    Arc::new(RgbImage::from_fn(32, 32, |x, _| {
        image::Rgb([x as u8, 0, 0])
    }))
}

pub(super) fn image_input() -> VlmImageInput {
    sized_image_input(32, 32)
}

pub(super) fn sized_image_input(width: u32, height: u32) -> VlmImageInput {
    let mut bytes = vec![];
    DynamicImage::new_rgb8(width, height)
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .unwrap();
    VlmImageInput::Bytes {
        data: bytes.into(),
        media_type: Some("image/png".into()),
    }
}

pub(super) fn block(kind: &str) -> VlmLayoutBlock {
    VlmLayoutBlock {
        block_type: kind.into(),
        bbox: NormalizedBbox::new(0., 0., 1., 1.).unwrap(),
        angle: None,
        content: None,
        merge_prev: Some(true),
        metadata: Map::from_iter([(String::from("custom"), json!("kept"))]),
    }
}
