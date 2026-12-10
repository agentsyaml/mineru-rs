use super::*;

#[test]
fn detects_namespaced_docx() {
    assert_kind("docx");
}
#[test]
fn detects_namespaced_pptx() {
    assert_kind("pptx");
}
#[test]
fn detects_namespaced_xlsx() {
    assert_kind("xlsx");
}
#[test]
fn accepts_bare_child_tags() {
    let (r, t) = xml("docx", true);
    assert_eq!(detect_bytes(&package(r, t)), Some("docx"));
}
#[test]
fn first_mapped_relationship_wins() {
    let r = format!(
        "<Relationships><Relationship Type=\"{OFFICE}\" Target=\"missing.xml\"/><Relationship Type=\"{OFFICE}\" Target=\"word/document.xml\"/></Relationships>"
    );
    let t =
        format!("<Types><Override PartName=\"word/document.xml\" ContentType=\"{DOCX}\"/></Types>");
    assert_eq!(detect_bytes(&package(r, t)), Some("docx"));
}
#[test]
fn last_duplicate_override_wins() {
    let r = format!(
        "<Relationships><Relationship Type=\"{OFFICE}\" Target=\"word/document.xml\"/></Relationships>"
    );
    let t = format!(
        "<Types><Override PartName=\"word/document.xml\" ContentType=\"{DOCX}\"/><Override PartName=\"word/document.xml\" ContentType=\"{PPTX}\"/></Types>"
    );
    assert_eq!(detect_bytes(&package(r, t)), Some("pptx"));
}
#[test]
fn normalizes_targets_and_part_names() {
    let r = format!(
        "<Relationships><Relationship Type=\"{OFFICE}\" Target=\"\\\\word\\document.xml\"/></Relationships>"
    );
    let t = format!(
        "<Types><Override PartName=\"///word/document.xml\" ContentType=\"{DOCX}\"/></Types>"
    );
    assert_eq!(detect_bytes(&package(r, t)), Some("docx"));
}
#[test]
fn ignores_exact_external_relationship() {
    let r = format!(
        "<Relationships><Relationship Type=\"{OFFICE}\" TargetMode=\"External\" Target=\"bad\"/><Relationship Type=\"{OFFICE}\" Target=\"word/document.xml\"/></Relationships>"
    );
    let t =
        format!("<Types><Override PartName=\"word/document.xml\" ContentType=\"{DOCX}\"/></Types>");
    assert_eq!(detect_bytes(&package(r, t)), Some("docx"));
}
#[test]
fn rejects_wrong_namespace_type_content_and_match() {
    let r = format!(
        "<Relationships xmlns=\"wrong\"><Relationship Type=\"{OFFICE}\" Target=\"word/document.xml\"/></Relationships>"
    );
    let t =
        format!("<Types><Override PartName=\"word/document.xml\" ContentType=\"{DOCX}\"/></Types>");
    assert_eq!(detect_bytes(&package(r, t)), None);
    let r = "<Relationships><Relationship Type=\"wrong\" Target=\"word/document.xml\"/></Relationships>";
    let t =
        format!("<Types><Override PartName=\"word/document.xml\" ContentType=\"{DOCX}\"/></Types>");
    assert_eq!(detect_bytes(&package(r, t)), None);
    let (r, _) = xml("docx", true);
    assert_eq!(
        detect_bytes(&package(
            r,
            "<Types><Override PartName=\"word/document.xml\" ContentType=\"wrong\"/></Types>"
        )),
        None
    );
}
#[test]
fn detects_utf8_package() {
    let (r, t) = xml("xlsx", false);
    let r = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>{r}");
    assert_eq!(detect_bytes(&package(r, t)), Some("xlsx"));
}
#[test]
fn detects_utf16le_package() {
    let (r, t) = xml("xlsx", false);
    assert_eq!(
        detect_bytes(&package(
            utf16(
                &format!("<?xml version=\"1.0\" encoding=\"UTF-16\"?>{r}"),
                false
            ),
            utf16(
                &format!("<?xml version=\"1.0\" encoding=\"UTF-16\"?>{t}"),
                false
            )
        )),
        Some("xlsx")
    );
}
#[test]
fn detects_utf16be_package() {
    let (r, t) = xml("xlsx", false);
    assert_eq!(
        detect_bytes(&package(
            utf16(
                &format!("<?xml version=\"1.0\" encoding=\"UTF-16\"?>{r}"),
                true
            ),
            utf16(
                &format!("<?xml version=\"1.0\" encoding=\"UTF-16\"?>{t}"),
                true
            )
        )),
        Some("xlsx")
    );
}
#[test]
fn falls_back_for_non_zip() {
    assert_eq!(detect_bytes(b"not a zip"), None);
}
#[test]
fn falls_back_for_missing_relationships() {
    let (r, _) = xml("docx", true);
    assert_eq!(detect_bytes(&bytes(&[(RELS, r.as_bytes())])), None);
}
#[test]
fn falls_back_for_missing_content_types() {
    let (_, t) = xml("docx", true);
    assert_eq!(detect_bytes(&bytes(&[(TYPES, t.as_bytes())])), None);
}
#[test]
fn falls_back_for_duplicate_relationships() {
    let (r, t) = xml("docx", true);
    assert_eq!(
        detect_bytes(&bytes(&[
            (RELS, r.as_bytes()),
            (RELS, r.as_bytes()),
            (TYPES, t.as_bytes())
        ])),
        None
    );
}
#[test]
fn falls_back_for_duplicate_content_types() {
    let (r, t) = xml("docx", true);
    assert_eq!(
        detect_bytes(&bytes(&[
            (RELS, r.as_bytes()),
            (TYPES, t.as_bytes()),
            (TYPES, t.as_bytes())
        ])),
        None
    );
}
#[test]
fn falls_back_for_malformed_relationships() {
    assert_eq!(detect_bytes(&package(b"<Relationships", b"<Types/>")), None);
}
#[test]
fn falls_back_for_malformed_content_types() {
    assert_eq!(detect_bytes(&package(b"<Relationships/>", b"<Types")), None);
}
#[test]
fn falls_back_for_relationship_payload_corruption() {
    let (r, t) = xml("docx", true);
    let mut b = package(r, t);
    corrupt_payload(&mut b, RELS);
    assert_eq!(detect_bytes(&b), None);
}
#[test]
fn falls_back_for_content_types_payload_corruption() {
    let (r, t) = xml("docx", true);
    let mut b = package(r, t);
    corrupt_payload(&mut b, TYPES);
    assert_eq!(detect_bytes(&b), None);
}
#[test]
fn scanner_falls_back_for_unsupported_compression() {
    let (r, t) = xml("docx", true);
    let mut b = package(&r, &t);
    patch_entry(&mut b, RELS, 10, 8, 9);
    assert_eq!(detect_bytes(&b), None);
}
#[test]
fn scanner_falls_back_for_encryption() {
    let (r, t) = xml("docx", true);
    let mut b = package(&r, &t);
    patch_entry(&mut b, RELS, 8, 6, 1);
    assert_eq!(detect_bytes(&b), None);
}
#[test]
fn scanner_falls_back_for_data_descriptor() {
    let (r, t) = xml("docx", true);
    let mut b = package(&r, &t);
    patch_entry(&mut b, RELS, 8, 6, 8);
    assert_eq!(detect_bytes(&b), None);
}
#[test]
fn no_matching_relationship_is_none() {
    assert_eq!(
        detect_bytes(&package(b"<Relationships/>", b"<Types/>")),
        None
    );
}
#[test]
fn no_matching_override_is_none() {
    let r = format!(
        "<Relationships><Relationship Type=\"{OFFICE}\" Target=\"missing.xml\"/></Relationships>"
    );
    let t =
        format!("<Types><Override PartName=\"word/document.xml\" ContentType=\"{DOCX}\"/></Types>");
    assert_eq!(detect_bytes(&package(r, t)), None);
}
#[test]
fn unrelated_valid_zip_is_none() {
    assert_eq!(detect_bytes(&bytes(&[("hello.txt", b"hello")])), None);
}
