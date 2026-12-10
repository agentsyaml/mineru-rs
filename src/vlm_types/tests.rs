use super::*;
use crate::{NormalizedBbox, Rotation};
use bytes::Bytes;
use serde_json::{Map, Value};
use std::sync::Arc;
use std::time::Duration;

#[tokio::test]
async fn task_work_lease_releases_only_after_last_clone() {
    let gate = Arc::new(tokio::sync::Semaphore::new(1));
    let permit = gate.clone().acquire_owned().await.unwrap();
    let root = TaskWorkLease::from_permit(permit);
    let first = root.clone();
    let last = first.clone();

    drop(root);
    drop(first);
    assert!(gate.clone().try_acquire_owned().is_err());
    drop(last);
    assert!(gate.try_acquire_owned().is_ok());
}

#[test]
fn image_request_admits_zero_or_many_inputs() {
    assert!(VlmRequest::default().images.is_empty());
    let request = VlmRequest {
        images: vec![
            VlmImageInput::None,
            VlmImageInput::Bytes {
                data: Bytes::new(),
                media_type: Some("image/png".into()),
            },
        ],
        ..Default::default()
    };
    assert_eq!(request.images.len(), 2);
}

#[test]
fn sensitive_vlm_debug_output_is_redacted() {
    let image = VlmImageInput::Bytes {
        data: Bytes::from_static(b"image-bytes-secret-marker"),
        media_type: Some("image/png".into()),
    };
    let data_url = VlmImageInput::DataUrl("data:image/png;base64,data-url-secret-marker".into());
    let base64 = VlmImageInput::Base64 {
        data: "base64-secret-marker".into(),
        media_type: None,
    };
    let request = VlmRequest {
        images: vec![image, data_url, base64],
        prompt: Some("prompt-secret-marker".into()),
        ..Default::default()
    };
    let completion = VlmCompletion {
        text: "completion-secret-marker".into(),
        finish_reason: "stop".into(),
        request_id: Some("request-id".into()),
    };
    for (debug, marker) in [
        (format!("{request:?}"), "image-bytes-secret-marker"),
        (format!("{request:?}"), "data-url-secret-marker"),
        (format!("{request:?}"), "base64-secret-marker"),
        (format!("{request:?}"), "prompt-secret-marker"),
        (format!("{completion:?}"), "completion-secret-marker"),
    ] {
        assert!(!debug.contains(marker), "{debug}");
    }
}

#[test]
fn output_stem_is_safe() {
    assert_eq!(sanitize_stem("a bad/pdf"), "a bad_pdf");
    assert_eq!(
        sanitize_stem("a<b>c:d\"e|f?g*h\\i\0j"),
        "a_b_c_d_e_f_g_h_i_j"
    );
    assert_eq!(sanitize_stem("a\u{1}b\u{7f}c"), "a_b_c");
    assert_eq!(sanitize_stem("文档《报告》·2026"), "文档《报告》·2026");
}

#[test]
fn model_wire_requires_geometry_and_rejects_reserved_extra() {
    let base = ModelBlock {
        block_type: "text".into(),
        bbox: Some(NormalizedBbox::new(0.0, 0.0, 1.0, 1.0).unwrap()),
        angle: Some(Rotation::Deg0),
        ..Default::default()
    };
    let mut missing_bbox = base.clone();
    missing_bbox.bbox = None;
    assert!(model_output_wire(&vec![vec![missing_bbox]]).is_err());
    let mut missing_angle = base.clone();
    missing_angle.angle = None;
    assert!(model_output_wire(&vec![vec![missing_angle]]).is_err());
    let mut collision = base;
    collision.extra.insert("type".into(), Value::Null);
    assert!(model_output_wire(&vec![vec![collision]]).is_err());
}

#[test]
fn model_wire_serializes_optional_and_extra_fields() {
    let output = vec![vec![ModelBlock {
        block_type: "text".into(),
        bbox: Some(NormalizedBbox::new(0.0, 0.25, 0.75, 1.0).unwrap()),
        angle: Some(Rotation::Deg90),
        content: Some("continued".into()),
        merge_prev: Some(true),
        sub_type: Some("paragraph".into()),
        extra: Map::from_iter([
            ("confidence".into(), serde_json::json!(0.75)),
            ("source".into(), serde_json::json!({"page": 3})),
        ]),
    }]];

    assert_eq!(
        model_output_wire(&output).unwrap(),
        serde_json::json!([[{
            "type": "text",
            "bbox": [0.0, 0.25, 0.75, 1.0],
            "angle": 90,
            "content": "continued",
            "merge_prev": true,
            "sub_type": "paragraph",
            "confidence": 0.75,
            "source": {"page": 3}
        }]])
    );
}

#[test]
fn official_pdf_options_validate_table() {
    let cases = [
        (OfficialPdfOptions::default(), true),
        (
            OfficialPdfOptions {
                start_page: 2,
                end_page: Some(1),
                ..Default::default()
            },
            false,
        ),
        (
            OfficialPdfOptions {
                end_page: Some(10_000),
                ..Default::default()
            },
            false,
        ),
        (
            OfficialPdfOptions {
                render_workers: 4,
                ..Default::default()
            },
            true,
        ),
        (
            OfficialPdfOptions {
                render_workers: 0,
                ..Default::default()
            },
            false,
        ),
        (
            OfficialPdfOptions {
                processing_window_size: 0,
                ..Default::default()
            },
            false,
        ),
        (
            OfficialPdfOptions {
                render_timeout: Duration::ZERO,
                ..Default::default()
            },
            false,
        ),
        (
            OfficialPdfOptions {
                max_raw_output_bytes: 0,
                ..Default::default()
            },
            false,
        ),
        (
            OfficialPdfOptions {
                max_requests_per_batch: 0,
                ..Default::default()
            },
            false,
        ),
        (
            OfficialPdfOptions {
                max_pdf_bytes: 0,
                ..Default::default()
            },
            false,
        ),
        (
            OfficialPdfOptions {
                max_pages: 0,
                ..Default::default()
            },
            false,
        ),
        (
            OfficialPdfOptions {
                max_page_pixels: 0,
                ..Default::default()
            },
            false,
        ),
        (
            OfficialPdfOptions {
                max_rendered_image_bytes: 0,
                ..Default::default()
            },
            false,
        ),
        (
            OfficialPdfOptions {
                max_in_flight_image_bytes: 0,
                ..Default::default()
            },
            false,
        ),
        (
            OfficialPdfOptions {
                max_total_asset_bytes: 0,
                ..Default::default()
            },
            false,
        ),
        (
            OfficialPdfOptions {
                max_encoded_batch_bytes: 0,
                ..Default::default()
            },
            false,
        ),
        (
            OfficialPdfOptions {
                max_encoded_document_bytes: 0,
                ..Default::default()
            },
            false,
        ),
        (
            OfficialPdfOptions {
                max_staged_text_bytes: 0,
                ..Default::default()
            },
            false,
        ),
        (
            OfficialPdfOptions {
                total_deadline: Duration::ZERO,
                ..Default::default()
            },
            false,
        ),
    ];
    for (options, valid) in cases {
        assert_eq!(options.validate().is_ok(), valid);
    }
}
