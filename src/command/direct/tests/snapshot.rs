use super::*;

#[test]
fn snapshot_uses_an_overflow_probe_and_names_the_file_and_knob() {
    let temp = tempfile::tempdir().unwrap();
    let pdf = temp.path().join("large.pdf");
    std::fs::write(&pdf, b"12345").unwrap();
    // Over the configured input limit (checked first) names the input knob and the file.
    let max_input = snapshot_pdf(&pdf, 10, 4).unwrap_err().to_string();
    assert!(max_input.contains("large.pdf"), "{max_input}");
    assert!(max_input.contains("configured input limit"), "{max_input}");
    assert!(max_input.contains("--max-input-bytes"), "{max_input}");
    assert!(max_input.contains("MINERU_MAX_INPUT_BYTES"), "{max_input}");
    // Over the resident preparation cap names the resident knob and the file.
    let resident = snapshot_pdf(&pdf, 4, 10).unwrap_err().to_string();
    assert!(resident.contains("large.pdf"), "{resident}");
    assert!(
        resident.contains("resident preparation limit"),
        "{resident}"
    );
    assert!(resident.contains("--max-pdf-bytes"), "{resident}");
    assert!(resident.contains("MINERU_MAX_PDF_BYTES"), "{resident}");
    assert_eq!(snapshot_pdf(&pdf, 5, 5).unwrap().bytes.as_ref(), b"12345");
}

#[test]
fn preflight_names_the_tripped_limit_and_respects_kind() {
    let plain = |len| preflight_limit_message("big", len, DocumentKind::Pdf, 100, 10, 100, 100);
    assert!(plain(101).unwrap().contains("--max-input-bytes"));
    let resident = plain(11).unwrap();
    assert!(resident.contains("--max-pdf-bytes"), "{resident}");
    assert!(
        resident.contains("resident preparation limit"),
        "{resident}"
    );
    assert!(plain(10).is_none());

    let office = |len| preflight_limit_message("big", len, DocumentKind::Docx, 100, 100, 5, 100);
    assert!(office(6).unwrap().contains("--ooxml-archive-bytes"));
    assert!(office(5).is_none());
    let office = |len| preflight_limit_message("big", len, DocumentKind::Xlsx, 100, 100, 100, 4);
    assert!(office(5).unwrap().contains("--office-input-bytes"));
    assert!(office(4).is_none());

    // The OOXML archive limit never trips legacy kinds (they are not archives); their gate
    // is the office input limit, reported with its own wording.
    let legacy = |len| preflight_limit_message("big", len, DocumentKind::Doc, 100, 100, 5, 100);
    assert!(
        legacy(6).is_none(),
        "archive limit must not bind legacy kinds"
    );
    let legacy = |len| preflight_limit_message("big", len, DocumentKind::Rtf, 100, 100, 100, 4);
    let message = legacy(5).unwrap();
    assert!(message.contains("--office-input-bytes"), "{message}");
    assert!(!message.contains("OOXML archive"), "{message}");

    // The resident cap applies to every kind, including legacy: preflight announces it (with
    // the PDF-named wording) exactly as snapshot enforces it, so a huge legacy input is never
    // a mid-run surprise.
    let legacy_resident =
        |len| preflight_limit_message("big", len, DocumentKind::Doc, 1000, 100, 1000, 1000);
    let resident_message = legacy_resident(150).unwrap();
    assert!(
        resident_message.contains("--max-pdf-bytes"),
        "{resident_message}"
    );
    assert!(legacy_resident(100).is_none());

    // The office-only limits never trip non-office kinds.
    assert!(preflight_limit_message("big", 50, DocumentKind::Png, 100, 100, 5, 4).is_none());
}

#[test]
fn feature_unavailable_gate_tracks_compiled_features() {
    // The gate is a compile-time constant: a kind is only reported unavailable when the
    // build lacks the feature that owns its lane. This test runs under every feature set.
    assert_eq!(
        feature_unavailable_message(DocumentKind::Doc).is_some(),
        !cfg!(feature = "legacy-office")
    );
    assert_eq!(
        feature_unavailable_message(DocumentKind::Docx).is_some(),
        !cfg!(feature = "office")
    );
    assert!(feature_unavailable_message(DocumentKind::Pdf).is_none());
}

#[test]
fn failure_summary_counts_and_caps_details_at_sixteen() {
    let failures: Vec<(String, String)> = (0..20)
        .map(|i| (format!("doc{i}"), format!("boom {i}")))
        .collect();
    let summary = format_failures(&failures);
    assert!(summary.starts_with("20 document(s) failed: "), "{summary}");
    assert!(summary.contains("doc0: boom 0"), "{summary}");
    assert!(summary.contains("doc15: boom 15"), "{summary}");
    assert!(!summary.contains("doc16"), "{summary}");
    assert!(summary.ends_with("; ..."), "{summary}");
    let one = format_failures(&[("a".into(), "bad".into())]);
    assert_eq!(one, "1 document(s) failed: a: bad");
}

#[test]
fn oversized_pdf_is_rejected_from_the_opened_descriptor() {
    use lopdf::{Document, Object, Stream, dictionary};

    let temp = tempfile::tempdir().unwrap();
    let pdf = temp.path().join("large.pdf");
    let mut doc = Document::with_version("1.5");
    let page = doc.add_object(
        dictionary! {"Type" => "Page", "MediaBox" => vec![0.into(), 0.into(), 1.into(), 1.into()]},
    );
    let pages = doc.new_object_id();
    doc.objects.insert(
        pages,
        Object::Dictionary(
            dictionary! {"Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1},
        ),
    );
    doc.get_object_mut(page)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set("Parent", pages);
    let catalog = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages});
    doc.trailer.set("Root", catalog);
    doc.add_object(Stream::new(dictionary! {}, vec![b'x'; 4096]));
    let mut source = Vec::new();
    doc.save_to(&mut source).unwrap();
    std::fs::write(&pdf, source).unwrap();

    assert!(snapshot(&pdf, 1024, 8192).is_err());
}

#[test]
fn non_pdf_over_resident_cap_is_rejected_before_reading() {
    let temp = tempfile::tempdir().unwrap();
    let png = temp.path().join("large.png");
    std::fs::write(&png, [0; 5]).unwrap();
    assert!(snapshot(&png, 4, 10).is_err());
}
