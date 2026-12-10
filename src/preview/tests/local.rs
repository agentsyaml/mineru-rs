use super::super::objects::inherited;
use super::super::writer::{CappedWriter, limit_or_pdf};
use super::*;
use std::io::{self, Write};

#[test]
fn preview_is_parseable_collision_safe_opaque_and_rotated_in_crop_box() {
    let asset = generate(
        &source(90, None),
        &[page()],
        "preview",
        &Limits::default(),
        1 << 20,
    )
    .unwrap();
    let doc = Document::load_mem(&asset.data).unwrap();
    let page_id = *doc.get_pages().get(&1).unwrap();
    let page = doc.get_object(page_id).unwrap().as_dict().unwrap();
    let resources = page.get(b"Resources").unwrap().as_dict().unwrap();
    let gs = resources.get(b"ExtGState").unwrap().as_dict().unwrap();
    let fonts = resources.get(b"Font").unwrap().as_dict().unwrap();
    assert!(gs.get(b"MinerUPreviewAlpha1").is_ok());
    assert!(fonts.get(b"MinerUPreviewHelvetica1").is_ok());
    let contents = page.get(b"Contents").unwrap();
    let contents = match contents {
        Object::Reference(id) => doc.get_object(*id).unwrap(),
        contents => contents,
    };
    let stream = contents.as_stream().unwrap();
    let content = String::from_utf8(stream.content.clone()).unwrap();
    assert!(content.contains("q /MinerUPreviewAlpha1 gs\n"));
    assert!(content.contains("Q\nBT /MinerUPreviewHelvetica1 10 Tf"));
    assert!(content.contains("1 0 0 rg (1) Tj ET"));
    assert!(content.contains("10.000 20.000 m 10.000 120.000 l 60.000 120.000 l"));
}

#[test]
fn inherited_indirect_attributes_and_contents_array_are_resolved() {
    let asset = generate(
        &inherited_indirect_source(),
        &[page()],
        "preview",
        &Limits::default(),
        1 << 20,
    )
    .unwrap();
    let doc = Document::load_mem(&asset.data).unwrap();
    let page_id = *doc.get_pages().get(&1).unwrap();
    let page = doc.get_object(page_id).unwrap().as_dict().unwrap();
    let contents = page.get(b"Contents").unwrap().as_array().unwrap();
    assert_eq!(contents.len(), 2);
    let source = match &contents[0] {
        Object::Reference(id) => doc.get_object(*id).unwrap(),
        object => object,
    }
    .as_stream()
    .unwrap();
    assert_eq!(source.content, b"q\nQ\n");
    let overlay = match &contents[1] {
        Object::Reference(id) => doc.get_object(*id).unwrap(),
        object => object,
    }
    .as_stream()
    .unwrap();
    let overlay = String::from_utf8(overlay.content.clone()).unwrap();
    assert!(overlay.contains("10.000 20.000 m 10.000 120.000 l 60.000 120.000 l"));
}

#[test]
fn fixture_preview_retains_source_text_and_fonts() {
    let asset = generate(
        include_bytes!("../../../tests/fixtures/pdf/minimal.pdf"),
        &[page()],
        "minimal",
        &Limits::default(),
        1 << 20,
    )
    .unwrap();
    let preview = Document::load_mem(&asset.data).unwrap();
    let text = preview.extract_text(&[1]).unwrap();
    assert!(text.contains("minimal"));
    assert!(text.contains('1'));
    let page_id = *preview.get_pages().get(&1).unwrap();
    let resources = preview
        .get_object(page_id)
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Resources")
        .unwrap()
        .as_dict()
        .unwrap();
    let fonts = resources.get(b"Font").unwrap().as_dict().unwrap();
    assert!(fonts.get(b"F1").is_ok());
    assert!(fonts.get(b"MinerUPreviewHelvetica").is_ok());
}

#[test]
fn malformed_local_contents_is_rejected() {
    let mut doc = Document::load_mem(&source(0, None)).unwrap();
    let page_id = *doc.get_pages().get(&1).unwrap();
    doc.get_object_mut(page_id)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set("Contents", 1);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    assert!(matches!(
        generate(&bytes, &[page()], "preview", &Limits::default(), 1 << 20),
        Err(Error::Pdf(_))
    ));
}

#[test]
fn ancestor_contents_is_ignored() {
    let asset = generate(
        &ancestor_contents_source(),
        &[page()],
        "preview",
        &Limits::default(),
        1 << 20,
    )
    .unwrap();
    let preview = Document::load_mem(&asset.data).unwrap();
    assert!(!preview.extract_text(&[1]).unwrap().contains("ANCESTOR"));
    let page_id = *preview.get_pages().get(&1).unwrap();
    let contents = preview
        .get_object(page_id)
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Contents")
        .unwrap();
    assert!(matches!(contents, Object::Reference(_)));
}

#[test]
fn rejected_write_reports_limit_exceeded() {
    let mut out = CappedWriter::new(3);
    assert!(out.write_all(b"four").is_err());
    assert!(matches!(
        limit_or_pdf(io::Error::other("limit"), out.limit, out.actual()),
        Error::LimitExceeded { actual: 4, .. }
    ));
}

#[test]
fn rejects_invalid_user_unit() {
    assert!(matches!(
        generate(
            &source(0, Some(0.0)),
            &[page()],
            "preview",
            &Limits::default(),
            1 << 20
        ),
        Err(Error::Pdf(_))
    ));
}

#[test]
fn page_parent_cycles_are_rejected() {
    let mut doc = Document::with_version("1.5");
    let page = doc.new_object_id();
    doc.objects.insert(
        page,
        dictionary! { "Type" => "Page", "Parent" => page }.into(),
    );
    assert!(matches!(
        inherited(&doc, page, b"MediaBox"),
        Err(Error::Pdf(message)) if message == "cyclic page parent"
    ));
}
