use std::{io::Cursor, sync::Arc};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use bytes::Bytes;
use image::{DynamicImage, ImageFormat};

use crate::{VlmError, VlmHttpConfig, VlmImageInput, vlm_image::admit_local};

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    DynamicImage::new_rgb8(width, height)
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .unwrap();
    bytes
}

#[tokio::test]
async fn local_image_admission_rejects_oversized_path_and_encoded_payload() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("oversized.png");
    std::fs::write(&path, [0_u8; 5]).unwrap();
    let config = Arc::new(VlmHttpConfig {
        max_image_bytes: 4,
        ..Default::default()
    });
    assert!(matches!(
        admit_local(VlmImageInput::Path(path), config.clone()).await,
        Err(VlmError::LimitExceeded {
            resource: "image bytes",
            ..
        })
    ));
    assert!(matches!(
        admit_local(
            VlmImageInput::Base64 {
                data: "A".repeat(9),
                media_type: None,
            },
            config,
        )
        .await,
        Err(VlmError::LimitExceeded {
            resource: "image bytes",
            ..
        })
    ));
}

#[tokio::test]
async fn local_image_admission_enforces_pixels_and_keeps_valid_bytes() {
    let bytes = png(2, 3);
    let config = Arc::new(VlmHttpConfig {
        max_image_bytes: bytes.len(),
        max_decoded_pixels: 5,
        ..Default::default()
    });
    assert!(matches!(
        admit_local(
            VlmImageInput::DataUrl(format!("data:image/png;base64,{}", STANDARD.encode(&bytes))),
            config,
        )
        .await,
        Err(VlmError::LimitExceeded {
            resource: "image pixels",
            limit: 5,
            actual: 6,
        })
    ));

    let shared = Bytes::from(bytes.clone());
    let shared_ptr = shared.as_ptr();
    let admitted = admit_local(
        VlmImageInput::Bytes {
            data: shared,
            media_type: Some("image/png".into()),
        },
        Arc::new(VlmHttpConfig {
            max_image_bytes: bytes.len(),
            max_decoded_pixels: 6,
            ..Default::default()
        }),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(admitted.0.as_ref(), bytes.as_slice());
    assert_eq!(admitted.0.as_ptr(), shared_ptr);
    assert_eq!(admitted.1, "image/png");
}

#[tokio::test]
async fn data_url_rejects_media_mismatch_and_huge_header() {
    let bytes = png(1, 1);
    let config = Arc::new(VlmHttpConfig::default());
    assert!(matches!(
        admit_local(
            VlmImageInput::DataUrl(format!(
                "data:image/jpeg;base64,{}",
                STANDARD.encode(&bytes)
            )),
            config.clone(),
        )
        .await,
        Err(VlmError::InvalidImageInput(message)) if message == "image media type mismatch"
    ));
    assert!(matches!(
        admit_local(
            VlmImageInput::DataUrl(format!(
                "data:image/png{};base64,AA==",
                "x".repeat(1_000_000)
            )),
            config,
        )
        .await,
        Err(VlmError::InvalidImageInput(message)) if message == "unsupported image media type"
    ));
}
