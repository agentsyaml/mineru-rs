use super::*;

#[test]
fn preflight_validates_downstream_xml_in_every_office_format() {
    for (kind, part) in [
        ("docx", "word/document.xml"),
        ("pptx", "ppt/slides/slide1.xml"),
        ("xlsx", "xl/worksheets/sheet1.xml"),
    ] {
        assert_eq!(
            preflight(&package_part(kind, part, b"<root/>")),
            Ok(Some(kind))
        );
        for attack in [
            format!("<root {} />", "a=\"x\" ".repeat(MAX_XML_ATTRIBUTES + 1)),
            format!(
                "<root {} />",
                (0..=MAX_XML_NAMESPACES)
                    .map(|i| format!("xmlns:n{i}=\"u{i}\""))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            "<root a=\"1\" a=\"2\"/>".into(),
            "<!DOCTYPE root [<!ENTITY x 'x'>]><root>&x;</root>".into(),
            format!(
                "{}<x/>{}",
                "<x>".repeat(MAX_XML_DEPTH + 1),
                "</x>".repeat(MAX_XML_DEPTH + 1)
            ),
        ] {
            assert!(preflight(&package_part(kind, part, attack.as_bytes())).is_err());
        }
    }
}

#[test]
fn preflight_rejects_xml_like_parts_and_duplicate_names() {
    let event_bomb = format!("<root>{}</root>", "<x/>".repeat(MAX_XML_EVENTS));
    assert!(preflight(&package_part("docx", "payload.bin", event_bomb.as_bytes())).is_err());
    let (relationships, types) = xml("docx", false);
    let duplicate = bytes(&[
        (RELS, relationships.as_bytes()),
        (TYPES, types.as_bytes()),
        ("word/document.xml", b"<x/>"),
        ("word/document.xml", b"<x/>"),
    ]);
    assert!(preflight(&duplicate).is_err());
    assert!(
        preflight(&package_part(
            "docx",
            "relationship-target.bin",
            b" \xef\xbb\xbf<root>"
        ))
        .is_err()
    );
}

#[test]
fn preflight_accepts_safe_refs_and_rejects_custom_xml_like_encodings() {
    assert_eq!(
        preflight(&package_part(
            "docx",
            "word/document.xml",
            b"<root>&amp;&#65;&#x41;</root>"
        )),
        Ok(Some("docx"))
    );
    for part in [utf16("<root/>", false), utf16("<root/>", true)] {
        assert_eq!(
            preflight(&package_part("docx", "payload.bin", &part)),
            Ok(Some("docx"))
        );
    }
    for (i, part) in [
        b"<!DOCTYPE root [<!ENTITY x 'x'>]><root>&x;</root>".as_slice(),
        b"<root>&custom;</root>".as_slice(),
        &utf16("<root>", false),
        &utf16("<root>", true),
        b"\xff\xfe\0\0<\0\0\0r\0\0\0".as_slice(),
        b"\0\0\xfe\xff\0\0\0<\0\0\0r".as_slice(),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(
            preflight(&package_part("docx", "payload.bin", part)).is_err(),
            "{i}"
        );
    }
}

#[test]
fn preflight_rejects_non_xml_ratio_and_normalized_name_aliases() {
    assert!(
        preflight(&deflated_package_part(
            "docx",
            "payload.bin",
            &vec![0; 128 * 1024]
        ))
        .is_err()
    );
    let (relationships, types) = xml("docx", false);
    for aliases in [
        [("A.bin", b"".as_slice()), ("a.BIN", b"")],
        [("a", b""), ("a/", b"")],
    ] {
        let mut entries = vec![(RELS, relationships.as_bytes()), (TYPES, types.as_bytes())];
        entries.extend(aliases);
        assert!(preflight(&bytes(&entries)).is_err());
    }
}

#[test]
fn preflight_forces_office2pdf_relationship_xml_targets() {
    let hostile = format!("junk<root {} />", "a=\"x\" ".repeat(MAX_XML_ATTRIBUTES + 1));
    let chart_type = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart";
    for (slide, target, typ, mode) in [
        (
            "ppt/slides/slide1.xml",
            "../charts/chart.bin",
            Some(chart_type),
            Some("External"),
        ),
        ("ppt/slides/slide1.xml", "../charts/chart.bin", None, None),
        (
            "ppt/Slides/Slide1.xml",
            "../charts/chart.bin",
            Some(chart_type),
            None,
        ),
        (
            "ppt/slides/slide1.xml",
            "../../../../ppt/charts/chart.bin",
            Some(chart_type),
            None,
        ),
    ] {
        assert!(
            preflight(&pptx_slide_target_with(
                slide,
                "ppt/charts/chart.bin",
                target,
                typ,
                mode,
                hostile.as_bytes()
            ))
            .is_err()
        );
        assert_eq!(
            preflight(&pptx_slide_target_with(
                slide,
                "ppt/charts/chart.bin",
                target,
                typ,
                mode,
                b"<root/>"
            )),
            Ok(Some("pptx"))
        );
    }
    let mut oversized = vec![b' '; MAX_XML_ENTRY_BYTES as usize + 1];
    oversized.extend_from_slice(hostile.as_bytes());
    assert!(
        preflight(&pptx_slide_target(
            "../charts/chart.bin",
            chart_type,
            &oversized
        ))
        .is_err()
    );
    let image_type = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
    assert_eq!(
        preflight(&pptx_slide_target(
            "../media/image.bin",
            image_type,
            b"binary"
        )),
        Ok(Some("pptx"))
    );
}

#[test]
fn preflight_forces_docx_and_xlsx_relationship_xml_targets() {
    let hostile = format!("junk<root {} />", "a=\"x\" ".repeat(MAX_XML_ATTRIBUTES + 1));
    let cases = [
        (
            "docx",
            "word/document.xml",
            "header.bin",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/header",
            "word/header.bin",
        ),
        (
            "docx",
            "word/document.xml",
            "charts/chart.bin",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart",
            "word/charts/chart.bin",
        ),
        (
            "xlsx",
            "xl/workbook.xml",
            "worksheets/sheet.bin",
            "ignored",
            "xl/worksheets/sheet.bin",
        ),
        (
            "xlsx",
            "xl/worksheets/sheet.bin",
            "../drawings/drawing.bin",
            "drawing",
            "xl/drawings/drawing.bin",
        ),
        (
            "xlsx",
            "xl/drawings/drawing.bin",
            "../charts/chart.bin",
            "chart",
            "xl/charts/chart.bin",
        ),
    ];
    for (kind, owner, target, typ, path) in cases {
        assert!(
            preflight(&relationship_package(
                kind,
                owner,
                target,
                typ,
                path,
                hostile.as_bytes()
            ))
            .is_err()
        );
        assert_eq!(
            preflight(&relationship_package(
                kind, owner, target, typ, path, b"<root/>"
            )),
            Ok(Some(kind))
        );
    }
    assert_eq!(
        preflight(&relationship_package(
            "xlsx",
            "xl/drawings/drawing.bin",
            "../media/image.bin",
            "image",
            "xl/media/image.bin",
            b"binary"
        )),
        Ok(Some("xlsx"))
    );
}
