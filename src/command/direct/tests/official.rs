use super::*;

use crate::command::direct::hybrid::validate_official_page_selection;

#[test]
fn official_pdf_page_validation_uses_zero_based_inclusive_bounds() {
    let bytes = pdf_with_pages(3);
    let mut route = OfficialPdfOptions::default();

    route.start_page = 0;
    route.end_page = Some(0);
    assert!(validate_official_page_selection(DocumentKind::Pdf, &route, &bytes).is_ok());
    route.start_page = 2;
    route.end_page = Some(2);
    assert!(validate_official_page_selection(DocumentKind::Pdf, &route, &bytes).is_ok());

    route.start_page = 0;
    route.end_page = Some(3);
    assert!(validate_official_page_selection(DocumentKind::Pdf, &route, &bytes).is_err());
    route.start_page = 3;
    route.end_page = None;
    assert!(validate_official_page_selection(DocumentKind::Pdf, &route, &bytes).is_err());

    route.start_page = 2;
    route.end_page = Some(1);
    assert!(validate_official_page_selection(DocumentKind::Pdf, &route, &bytes).is_err());

    route.start_page = 0;
    route.end_page = Some(2);
    route.max_pages = 2;
    let error = validate_official_page_selection(DocumentKind::Pdf, &route, &bytes)
        .unwrap_err()
        .to_string();
    assert!(error.contains("limit exceeded for pages"), "{error}");

    let empty = pdf_with_pages(0);
    route.max_pages = 3;
    assert!(validate_official_page_selection(DocumentKind::Pdf, &route, &empty).is_err());
}

#[cfg(unix)]
#[tokio::test]
async fn official_hybrid_page_rejection_does_not_spawn_python() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let pdf = temp.path().join("one.pdf");
    std::fs::write(&pdf, pdf_with_pages(1)).unwrap();
    let marker = temp.path().join("spawned");
    let python = temp.path().join("worker.sh");
    std::fs::write(
        &python,
        format!("#!/bin/sh\nprintf spawned > \"{}\"\n", marker.display()),
    )
    .unwrap();
    let mut permissions = std::fs::metadata(&python).unwrap().permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&python, permissions).unwrap();

    let mut route = OfficialPdfOptions::default();
    route.start_page = 1;
    route.end_page = Some(1);
    let candidates = vec![(1, pdf, DocumentKind::Pdf, "one".into())];
    let mut failures = Vec::new();
    let error = run_official_hybrid_documents(
        &test_options(),
        &route,
        OfficialHybridConfig {
            python: Some(python),
            model_base_dir: None,
            config: None,
            server_url: None,
            api_key: None,
            model_name: None,
        },
        Some(crate::command::OfficialWorkerMode::PerDocument),
        &candidates,
        &HashSet::new(),
        temp.path(),
        &None,
        &None,
        &mut failures,
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(error.contains("outside PDF"), "{error}");
    assert_eq!(failures.len(), 1);
    assert!(!marker.exists());
}

#[tokio::test]
async fn official_hybrid_truncated_image_fails_before_worker_creation() {
    use std::io::Cursor;

    let temp = tempfile::tempdir().unwrap();
    let image = temp.path().join("truncated.png");
    let mut bytes = Vec::new();
    image::DynamicImage::new_rgb8(2, 3)
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes.truncate(bytes.len() / 2);
    std::fs::write(&image, bytes).unwrap();

    let candidates = vec![(1, image, DocumentKind::Png, "truncated".into())];
    let mut failures = Vec::new();
    let error = run_official_hybrid_documents(
        &test_options(),
        &OfficialPdfOptions::default(),
        OfficialHybridConfig {
            python: Some("/definitely/missing/python".into()),
            model_base_dir: None,
            config: None,
            server_url: None,
            api_key: None,
            model_name: None,
        },
        Some(crate::command::OfficialWorkerMode::PerDocument),
        &candidates,
        &HashSet::new(),
        temp.path(),
        &None,
        &None,
        &mut failures,
    )
    .await
    .unwrap_err()
    .to_string();
    assert_eq!(error, "1 document(s) failed: truncated: invalid image");
    assert_eq!(failures.len(), 1);
}

#[test]
fn official_page_ranges_use_official_open_ended_syntax() {
    let mut route = OfficialPdfOptions::default();
    assert_eq!(
        official_page_range(DocumentKind::Pdf, &route).unwrap(),
        None
    );

    route.start_page = 2;
    assert_eq!(
        official_page_range(DocumentKind::Pdf, &route).unwrap(),
        Some("3-r1".into())
    );

    route.end_page = Some(4);
    assert_eq!(
        official_page_range(DocumentKind::Pdf, &route).unwrap(),
        Some("3-5".into())
    );
}

#[test]
fn official_page_range_single_page_has_no_dash() {
    let route = OfficialPdfOptions {
        start_page: 4,
        end_page: Some(4),
        ..OfficialPdfOptions::default()
    };
    assert_eq!(
        official_page_range(DocumentKind::Pdf, &route).unwrap(),
        Some("5".into())
    );
}

/// Pins the emitted grammar to upstream's `_SEGMENT_PATTERN` (docvortex
/// `document/page_range.py`) plus its documented rejection of "~" and
/// negative pages, so the guard runs even without the upstream wheel.
#[test]
fn page_range_grammar_matches_upstream_segment_pattern() {
    let segment = regex::Regex::new(r"^(r?[1-9][0-9]*)(?:\s*-\s*(r?[1-9][0-9]*))?$").unwrap();
    let accepts =
        |value: &str| !value.is_empty() && value.split(',').all(|part| segment.is_match(part));

    let mut route = OfficialPdfOptions {
        start_page: 2,
        ..OfficialPdfOptions::default()
    };
    let open = official_page_range(DocumentKind::Pdf, &route)
        .unwrap()
        .unwrap();
    assert!(accepts(&open), "{open}");

    route.end_page = Some(4);
    let closed = official_page_range(DocumentKind::Pdf, &route)
        .unwrap()
        .unwrap();
    assert!(accepts(&closed), "{closed}");

    route.end_page = Some(2);
    let single = official_page_range(DocumentKind::Pdf, &route)
        .unwrap()
        .unwrap();
    assert!(accepts(&single), "{single}");

    // The retired 3.4.x forms must never come back.
    assert!(!accepts("3~-1"));
    assert!(!accepts("3~5"));
}

/// Our emitted strings must parse under the real upstream page-range
/// grammar; this assertion only runs when upstream mineru is importable,
/// so the exact-string tests above remain the always-on guard.
#[test]
fn official_page_ranges_parse_under_upstream_mineru_when_present() {
    let probe = std::process::Command::new("python3")
            .args([
                "-c",
                "import sys; sys.path.insert(0, ''); from mineru.parser.page_range import normalize_page_range_input",
            ])
            .output();
    let Ok(probe) = probe else { return };
    if !probe.status.success() {
        return;
    }
    for range in ["3-r1", "3-5", "5"] {
        let status = std::process::Command::new("python3")
                .args([
                    "-c",
                    "import sys; from mineru.parser.page_range import normalize_page_range_input; normalize_page_range_input(sys.argv[1])",
                    range,
                ])
                .status()
                .expect("upstream mineru check");
        assert!(status.success(), "upstream rejected page range {range:?}");
    }
}

#[tokio::test]
async fn official_open_ended_page_limit_rejects_before_worker_dispatch() {
    use lopdf::{Document, Object, dictionary};

    let temp = tempfile::tempdir().unwrap();
    let pdf = temp.path().join("multi.pdf");
    let mut document = Document::with_version("1.5");
    let pages = document.new_object_id();
    let page_ids: Vec<_> = (0..2)
        .map(|_| {
            let page = document.new_object_id();
            document.objects.insert(
                page,
                Object::Dictionary(dictionary! {
                    "Type" => "Page",
                    "Parent" => pages,
                    "MediaBox" => vec![0.into(), 0.into(), 1.into(), 1.into()],
                }),
            );
            page
        })
        .collect();
    document.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => page_ids.iter().copied().map(Object::Reference).collect::<Vec<_>>(),
            "Count" => 2,
        }),
    );
    let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    document.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    std::fs::write(&pdf, bytes).unwrap();

    let route = OfficialPdfOptions {
        max_pages: 1,
        ..OfficialPdfOptions::default()
    };
    let candidates = vec![(1, pdf, DocumentKind::Pdf, "multi".into())];
    let mut failures = Vec::new();
    let error = run_official_hybrid_documents(
        &test_options(),
        &route,
        OfficialHybridConfig {
            python: Some("/definitely/missing/python".into()),
            model_base_dir: None,
            config: None,
            server_url: None,
            api_key: None,
            model_name: None,
        },
        Some(crate::command::OfficialWorkerMode::PerDocument),
        &candidates,
        &HashSet::new(),
        temp.path(),
        &None,
        &None,
        &mut failures,
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(error.contains("limit exceeded for pages: 2 > 1"), "{error}");
    assert_eq!(failures.len(), 1);
}

#[test]
fn non_default_model_stack_is_rejected() {
    let env = crate::command::Environment::from_values(HashMap::new());
    let mut options = test_options();
    options.model_stack = "full".into();
    options.model_stack_explicit = true;
    let error = resolve_official_hybrid(&options, &env)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("model_stack is not supported by MinerU 4.4.3"),
        "{error}"
    );
    // The removed environment knobs (MINERU_MODEL_STACK,
    // MINERU_OFFICIAL_WORKER_MODE) fail closed in command::run_core for
    // every lane; see the CLI tests for that behavior.
}
