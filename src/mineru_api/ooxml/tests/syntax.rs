use super::*;

#[test]
fn attribute_namespaces_are_resolved() {
    let (r, t) = xml("docx", true);
    assert_eq!(
        detect_bytes(&package(r.replace("/>", " bad:extra=\"x\"/>"), &t)),
        None
    );
    assert_eq!(
        detect_bytes(&package(&r, t.replace("/>", " bad:extra=\"x\"/>"))),
        None
    );
    assert_eq!(
        detect_bytes(&package(
            r.replace("<Relationships", "<Relationships xmlns:bad=\"urn:bad\"")
                .replace("/>", " bad:extra=\"x\"/>"),
            t.replace("<Types", "<Types xmlns:bad=\"urn:bad\"")
                .replace("/>", " bad:extra=\"x\"/>")
        )),
        Some("docx")
    );
}
#[test]
fn attributes_are_validated_on_every_element() {
    let (r, t) = xml("docx", true);
    for (r, t) in [
        (
            r.replacen("<Relationships", "<Relationships bad:extra=\"x\"", 1),
            t.clone(),
        ),
        (r.clone(), t.replacen("<Types", "<Types bad:extra=\"x\"", 1)),
        (
            r.replacen(
                "</Relationships>",
                "<x bad:extra=\"x\"/></Relationships>",
                1,
            ),
            t.clone(),
        ),
        (
            r.clone(),
            t.replacen("</Types>", "<x bad:extra=\"x\"/></Types>", 1),
        ),
    ] {
        assert_eq!(detect_bytes(&package(r, t)), None);
    }
    let r = r
        .replacen(
            "<Relationships",
            "<Relationships xmlns:bad=\"urn:bad\" bad:root=\"x\"",
            1,
        )
        .replace("/>", " bad:candidate=\"x\"/><x bad:child=\"x\"/>");
    let t = t
        .replacen("<Types", "<Types xmlns:bad=\"urn:bad\" bad:root=\"x\"", 1)
        .replace("/>", " bad:candidate=\"x\"/><x bad:child=\"x\"/>");
    assert_eq!(detect_bytes(&package(r, t)), Some("docx"));
}
#[test]
fn only_xml_s_is_allowed_outside_root() {
    let (r, t) = xml("docx", true);
    assert_eq!(
        detect_bytes(&package(format!(" \t\r\n{r} \t\r\n"), &t)),
        Some("docx")
    );
    for byte in ['\u{b}', '\u{c}'] {
        assert_eq!(detect_bytes(&package(format!("{byte}{r}"), &t)), None);
        assert_eq!(detect_bytes(&package(format!("{r}{byte}"), &t)), None);
    }
}
#[test]
fn general_references_are_limited_without_dtd() {
    let (r, t) = xml("docx", true);
    for r in [
        r.replacen("</Relationships>", "<x>&unknown;</x></Relationships>", 1),
        r.replacen("</Relationships>", "&unknown;</Relationships>", 1),
    ] {
        assert_eq!(detect_bytes(&package(r, &t)), None);
    }
    assert_eq!(
        detect_bytes(&package(
            r.replacen(
                "</Relationships>",
                "<x>&lt;&gt;&amp;&apos;&quot;&#65;&#x41;</x></Relationships>",
                1
            ),
            t.replacen(
                "</Types>",
                "<x>&lt;&gt;&amp;&apos;&quot;&#65;&#x41;</x></Types>",
                1
            )
        )),
        Some("docx")
    );
    for entity in ["&#;", "&#x;", "&#x110000;", "&#xD800;", "&#0;"] {
        let r = r.replacen(
            "</Relationships>",
            &format!("<x>{entity}</x></Relationships>"),
            1,
        );
        assert_eq!(detect_bytes(&package(r, &t)), None);
    }
    for version in ["1.0", "1.1"] {
        for entity in ["&#x110000;", "&#xD800;", "&#0;"] {
            let r = r.replacen(
                "</Relationships>",
                &format!("<x>{entity}</x></Relationships>"),
                1,
            );
            let r = format!("<?xml version=\"{version}\"?>{r}");
            assert_eq!(detect_bytes(&package(r, &t)), None);
        }
    }
    let r10 = format!(
        "<?xml version=\"1.0\"?>{}",
        r.replacen("</Relationships>", "<x>&#1;</x></Relationships>", 1,)
    );
    let r11 = r10.replacen("version=\"1.0\"", "version=\"1.1\"", 1);
    assert_eq!(detect_bytes(&package(r10, &t)), None);
    assert_eq!(detect_bytes(&package(r11, &t)), Some("docx"));
    assert_eq!(
        detect_bytes(&package(
            &r,
            t.replacen("</Types>", "<x>&unknown;</x></Types>", 1)
        )),
        None
    );
}
#[test]
fn only_immediate_children_are_matched_and_xml_must_be_single_root() {
    let (r, t) = xml("docx", true);
    assert_eq!(
        detect_bytes(&package(
            format!("<Relationship Type=\"{OFFICE}\" Target=\"word/document.xml\"/>"),
            &t
        )),
        None
    );
    assert_eq!(
        detect_bytes(&package(
            format!("<Relationships><x>{r}</x></Relationships>"),
            &t
        )),
        None
    );
    assert_eq!(
        detect_bytes(&package(
            &r,
            format!("<Override PartName=\"word/document.xml\" ContentType=\"{DOCX}\"/>")
        )),
        None
    );
    assert_eq!(
        detect_bytes(&package(&r, format!("<Types><x>{t}</x></Types>"))),
        None
    );
    assert_eq!(detect_bytes(&package(r, t)), Some("docx"));
    let (r, t) = xml("docx", true);
    assert_eq!(detect_bytes(&package(format!("{r}{r}"), &t)), None);
    assert_eq!(detect_bytes(&package(format!("{r}junk"), t)), None);
    assert_eq!(
        detect_bytes(&package(
            b"<!DOCTYPE Relationships><Relationships/>",
            b"<Types/>"
        )),
        None
    );
    assert_eq!(
        detect_bytes(&package(b"<Relationships/>", b"<!DOCTYPE Types><Types/>")),
        None
    );
}
#[test]
fn duplicate_and_empty_paths_follow_detection_rules() {
    let r = format!(
        "<Relationships><Relationship Type=\"{OFFICE}\" Target=\"/\"/><Relationship Type=\"{OFFICE}\" Target=\"word/document.xml\"/></Relationships>"
    );
    let t = format!(
        "<Types><Override PartName=\"/\" ContentType=\"{DOCX}\"/><Override PartName=\"word/document.xml\" ContentType=\"{DOCX}\"/><Override PartName=\"word/document.xml\" ContentType=\"unknown\"/></Types>"
    );
    assert_eq!(detect_bytes(&package(r, t)), None);
    let (r, _) = xml("docx", true);
    let t = format!(
        "<Types><Override PartName=\"word/document.xml\" ContentType=\"{DOCX}\"/><Override PartName=\"word/document.xml\" ContentType=\"\"/></Types>"
    );
    assert_eq!(detect_bytes(&package(r, t)), Some("docx"));
}
