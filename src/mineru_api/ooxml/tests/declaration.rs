use super::*;

#[test]
fn detects_utf16_without_bom() {
    let (r, t) = xml("docx", false);
    for be in [false, true] {
        let r = utf16_no_bom(
            &format!("<?xml version=\"1.0\" encoding=\"UTF-16\"?>{r}"),
            be,
        );
        let t = utf16_no_bom(
            &format!("<?xml version=\"1.0\" encoding=\"UTF-16\"?>{t}"),
            be,
        );
        assert_eq!(detect_bytes(&package(r, t)), Some("docx"));
    }
}
#[test]
fn detects_windows_1252_after_declaration() {
    let r = format!(
        "<?xml version=\"1.0\" encoding=\"windows-1252\"?><Relationships><Relationship Type=\"{OFFICE}\" Target=\"word/café.xml\"/></Relationships>"
    );
    let t = format!(
        "<?xml version=\"1.0\" encoding=\"windows-1252\"?><Types><Override PartName=\"word/café.xml\" ContentType=\"{DOCX}\"/></Types>"
    );
    assert_eq!(
        detect_bytes(&package(windows_1252(&r), windows_1252(&t))),
        Some("docx")
    );
}
#[test]
fn invalid_or_conflicting_declarations_fall_back() {
    let (r, t) = xml("docx", true);
    for bad in [
        b"<?xml version=\"wat\"?><Relationships/>".as_slice(),
        b"<?xml version=\"1.0\" encoding=\"unknown\"?><Relationships/>".as_slice(),
        b"\xef\xbb\xbf<?xml version=\"1.0\" encoding=\"windows-1252\"?><Relationships/>".as_slice(),
        &utf16(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships/>",
            false,
        ),
        &utf16_no_bom(
            "<?xml version=\"1.0\" encoding=\"UTF-16BE\"?><Relationships/>",
            false,
        ),
    ] {
        assert_eq!(detect_bytes(&package(bad, t.as_bytes())), None);
    }
    assert_eq!(
        detect_bytes(&package(
            r,
            b"<?xml version=\"1.0\" encoding=\"unknown\"?><Types/>"
        )),
        None
    );
    for encoding in ["UTF-16", "UTF-16LE", "UTF-16BE"] {
        let r = format!("<?xml version=\"1.0\" encoding=\"{encoding}\"?><Relationships/>");
        assert_eq!(detect_bytes(&package(r, t.as_bytes())), None);
    }
}
#[test]
fn declaration_grammar_is_enforced() {
    let (_, t) = xml("docx", true);
    for declaration in [
        "<?xml version=\"1.0\" unknown=\"x\"?>",
        "<?xml version=\"1.0\" standalone=\"maybe\"?>",
        "<?xml version=\"1.0\" version=\"1.0\"?>",
        "<?xml version=\"1.0\" encoding=\"UTF-8\" encoding=\"UTF-8\"?>",
        "<?xml version=\"1.0\" standalone=\"yes\" standalone=\"no\"?>",
        "<?xml encoding=\"UTF-8\" version=\"1.0\"?>",
        "<?xml version=\"1.0\" standalone=\"yes\" encoding=\"UTF-8\"?>",
    ] {
        assert_eq!(
            detect_bytes(&package(format!("{declaration}<Relationships/>"), &t)),
            None
        );
    }
    for declaration in [
        "<?xml version=\"1.0\" standalone=\"yes\"?>",
        "<?xml version=\"1.1\" standalone=\"no\"?>",
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
    ] {
        let (r, t) = xml("docx", true);
        assert_eq!(
            detect_bytes(&package(
                format!("{declaration}{r}"),
                format!("{declaration}{t}")
            )),
            Some("docx")
        );
    }
}
#[test]
fn xml11_normalizes_literal_nel_in_attributes() {
    let r = format!(
        "<?xml version=\"1.1\"?><Relationships><Relationship Type=\"{OFFICE}\" Target=\"word\u{85}document.xml\"/></Relationships>"
    );
    let t = format!(
        "<?xml version=\"1.1\"?><Types><Override PartName=\"word document.xml\" ContentType=\"{DOCX}\"/></Types>"
    );
    assert_eq!(detect_bytes(&package(r, t)), Some("docx"));
}
#[test]
fn late_and_repeated_declarations_fall_back() {
    let (_, t) = xml("docx", true);
    for r in [
        "<?xml version=\"1.0\"?><?xml version=\"1.0\"?><Relationships/>",
        "<Relationships/><?xml version=\"1.0\"?>",
    ] {
        assert_eq!(detect_bytes(&package(r, t.as_bytes())), None);
    }
}
#[test]
fn detects_overlong_windows_1252_declaration() {
    let declaration = format!(
        "<?xml version=\"1.0\"{}encoding=\"windows-1252\"?>",
        " ".repeat(64)
    );
    let r = format!(
        "{declaration}<Relationships><Relationship Type=\"{OFFICE}\" Target=\"word/café.xml\"/></Relationships>"
    );
    let t = format!(
        "{declaration}<Types><Override PartName=\"word/café.xml\" ContentType=\"{DOCX}\"/></Types>"
    );
    assert_eq!(
        detect_bytes(&package(windows_1252(&r), windows_1252(&t))),
        Some("docx")
    );
}
#[test]
fn declaration_must_be_first_emitted_event() {
    let (_, t) = xml("docx", true);
    for prefix in [" \t", "<!--before-->", "<?before value?>"] {
        let r = format!("{prefix}<?xml version=\"1.0\"?><Relationships/>");
        assert_eq!(detect_bytes(&package(r, t.as_bytes())), None);
    }
}
#[test]
fn allows_misc_around_root_but_rejects_top_level_content() {
    let (r, t) = xml("docx", true);
    assert_eq!(
        detect_bytes(&package(
            format!(" \t<!--before--><?pi x?>{r}<?after x?><!--after-->\r\n"),
            format!(" \t<!--before--><?pi x?>{t}<?after x?><!--after-->\r\n")
        )),
        Some("docx")
    );
    for r in [
        "<![CDATA[x]]><Relationships/>",
        "&unresolved;<Relationships/>",
    ] {
        assert_eq!(detect_bytes(&package(r, b"<Types/>")), None);
    }
}
