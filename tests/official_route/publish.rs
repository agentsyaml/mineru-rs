use crate::support::{client, route_options, tiny_pdf};
use bytes::Bytes;
use mineru::{
    OfficialPdfOptions, PdfInput, ProgressCallback, ProgressEvent,
    input_prepare::{DocumentKind, PreparedPdf},
};
use serde_json::Value;
use std::sync::Arc;

#[tokio::test]
async fn official_route_stages_and_publishes_complete_artifacts() {
    let output = tempfile::tempdir().unwrap();
    let manifest = client()
        .await
        .parse_and_write_official_pdf(
            PdfInput::Path("tests/fixtures/pdf/minimal.pdf".into()),
            OfficialPdfOptions::default(),
            output.path(),
            "minimal",
        )
        .await
        .unwrap();

    assert_eq!(manifest.vlm_dir, output.path().join("minimal/vlm"));
    for name in [
        "minimal.md",
        "minimal_middle.json",
        "minimal_model.json",
        "minimal_content_list.json",
        "minimal_content_list_v2.json",
        "minimal_layout.pdf",
    ] {
        assert!(manifest.vlm_dir.join(name).is_file(), "{name}");
    }
    assert!(!manifest.vlm_dir.join("parts").exists());
    assert!(!manifest.vlm_dir.join("minimal_origin.pdf").exists());
    let middle: Value = serde_json::from_slice(
        &std::fs::read(manifest.vlm_dir.join("minimal_middle.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(middle["pdf_info"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn official_office_route_publishes_only_the_closed_office_target() {
    let output = tempfile::tempdir().unwrap();
    let manifest = client()
        .await
        .parse_and_write_official_office_pdf(
            PdfInput::Path("tests/fixtures/pdf/minimal.pdf".into()),
            OfficialPdfOptions::default(),
            output.path(),
            "minimal",
        )
        .await
        .unwrap();

    assert_eq!(manifest.vlm_dir, output.path().join("minimal/office"));
    for name in [
        "minimal.md",
        "minimal_middle.json",
        "minimal_model.json",
        "minimal_content_list.json",
        "minimal_content_list_v2.json",
        "minimal_layout.pdf",
    ] {
        assert!(manifest.vlm_dir.join(name).is_file(), "{name}");
    }
    assert!(!output.path().join("minimal/vlm").exists());
    assert!(!manifest.vlm_dir.join("minimal_origin.pdf").exists());
}

#[tokio::test]
#[ignore = "full PDF route/output integration e2e"]
async fn prepared_routes_publish_exact_closed_origins_and_normalize_ranges() {
    let output = tempfile::tempdir().unwrap();
    let client = client().await;
    let pdf = tiny_pdf(2);
    let manifest = client
        .parse_and_write_prepared_pdf(
            PreparedPdf {
                bytes: pdf.clone(),
                kind: DocumentKind::Pdf,
                original: pdf.clone(),
            },
            OfficialPdfOptions {
                start_page: 1,
                end_page: Some(1),
                ..route_options(1)
            },
            output.path(),
            "pdf",
        )
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(manifest.vlm_dir.join("pdf_origin.pdf")).unwrap(),
        pdf
    );
    let middle: Value =
        serde_json::from_slice(&std::fs::read(manifest.vlm_dir.join("pdf_middle.json")).unwrap())
            .unwrap();
    assert_eq!(middle["pdf_info"][0]["page_idx"], 1);

    for (kind, suffix, root) in [
        (DocumentKind::Png, "png", "vlm"),
        (DocumentKind::Docx, "docx", "office"),
    ] {
        let original = Bytes::from_static(b"exact origin");
        let manifest = client
            .parse_and_write_prepared_pdf(
                PreparedPdf {
                    bytes: tiny_pdf(1),
                    kind,
                    original: original.clone(),
                },
                OfficialPdfOptions {
                    start_page: 2,
                    end_page: Some(1),
                    ..route_options(1)
                },
                output.path(),
                kind.suffix(),
            )
            .await
            .unwrap();
        assert_eq!(
            manifest.vlm_dir,
            output.path().join(format!("{}/{root}", kind.suffix()))
        );
        assert_eq!(
            std::fs::read(
                manifest
                    .vlm_dir
                    .join(format!("{}_origin.{suffix}", kind.suffix()))
            )
            .unwrap(),
            original
        );
    }
}

#[tokio::test]
#[ignore = "full PDF route/output integration e2e"]
async fn prepared_route_page_events_follow_successful_staging_and_ignore_panics() {
    let output = tempfile::tempdir().unwrap();
    let events = Arc::new(std::sync::Mutex::new(Vec::new()));
    let callback: ProgressCallback = {
        let events = events.clone();
        Arc::new(move |event| events.lock().unwrap().push(event))
    };
    let pdf = tiny_pdf(3);
    client()
        .await
        .parse_and_write_prepared_pdf_with_events(
            PreparedPdf {
                bytes: pdf.clone(),
                kind: DocumentKind::Pdf,
                original: pdf,
            },
            OfficialPdfOptions {
                start_page: 1,
                end_page: Some(2),
                ..route_options(1)
            },
            output.path(),
            "event-doc",
            Some(callback),
        )
        .await
        .unwrap();
    assert_eq!(
        *events.lock().unwrap(),
        vec![
            ProgressEvent::DocumentPageCompleted {
                document: "event-doc".into(),
                page_index: 1,
                completed: 1,
                total: 2
            },
            ProgressEvent::DocumentPageCompleted {
                document: "event-doc".into(),
                page_index: 2,
                completed: 2,
                total: 2
            },
        ]
    );
    let pdf = tiny_pdf(1);
    client()
        .await
        .parse_and_write_prepared_pdf_with_events(
            PreparedPdf {
                bytes: pdf.clone(),
                kind: DocumentKind::Pdf,
                original: pdf,
            },
            route_options(1),
            output.path(),
            "panic",
            Some(Arc::new(|_| panic!("event"))),
        )
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "full PDF route/output integration e2e"]
async fn closed_targets_allow_stem_collisions_without_cross_publication() {
    assert_eq!(mineru::canonical_stem("../office").unwrap(), ".._office");
    let output = tempfile::tempdir().unwrap();
    let client = client().await;
    client
        .parse_and_write_official_pdf(
            PdfInput::Path("tests/fixtures/pdf/minimal.pdf".into()),
            OfficialPdfOptions::default(),
            output.path(),
            "same",
        )
        .await
        .unwrap();
    client
        .parse_and_write_official_office_pdf(
            PdfInput::Path("tests/fixtures/pdf/minimal.pdf".into()),
            OfficialPdfOptions::default(),
            output.path(),
            "same",
        )
        .await
        .unwrap();

    assert!(output.path().join("same/vlm/same.md").is_file());
    assert!(output.path().join("same/office/same.md").is_file());
}
