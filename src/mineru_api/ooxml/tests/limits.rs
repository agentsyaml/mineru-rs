use super::*;

#[test]
fn archive_limit_boundary_is_hard_error() {
    let (r, t) = xml("docx", true);
    let b = package(r, t);
    assert_eq!(detect_with_bytes(&b, limits(&b)), Ok(Some("docx")));
    let mut l = limits(&b);
    l.archive -= 1;
    assert!(detect_with_bytes(&b, l).is_err());
}

#[test]
fn limit_errors_name_their_raise_knobs() {
    let (r, t) = xml("docx", true);
    let b = package(r, t);

    let mut archive = limits(&b);
    archive.archive -= 1;
    let error = detect_with_bytes(&b, archive).unwrap_err();
    assert!(error.contains("OOXML archive exceeds size limit"));
    assert!(
        error.contains("--ooxml-archive-bytes") && error.contains("MINERU_OOXML_ARCHIVE_BYTES")
    );

    let error = detect_with_bytes(
        &b,
        Limits {
            archive: u64::MAX,
            total: 1,
            ..limits(&b)
        },
    )
    .unwrap_err();
    assert!(error.contains("OOXML archive exceeds expanded size limit"));
    assert!(
        error.contains("--ooxml-expanded-bytes") && error.contains("MINERU_OOXML_EXPANDED_BYTES")
    );

    let error = detect_with_bytes(
        &b,
        Limits {
            archive: u64::MAX,
            total: u64::MAX,
            xml: 10,
            ..limits(&b)
        },
    )
    .unwrap_err();
    assert!(error.contains("OOXML XML exceeds per-entry limit"));
    assert!(
        error.contains("--ooxml-xml-entry-bytes") && error.contains("MINERU_OOXML_XML_ENTRY_BYTES")
    );

    let error = detect_with_bytes(
        &b,
        Limits {
            archive: u64::MAX,
            total: u64::MAX,
            xml: u64::MAX,
            xml_total: 10,
            ..limits(&b)
        },
    )
    .unwrap_err();
    assert!(error.contains("OOXML XML exceeds aggregate limit"));
    assert!(
        error.contains("--ooxml-xml-total-bytes") && error.contains("MINERU_OOXML_XML_TOTAL_BYTES")
    );
}
#[test]
fn zero_limits_are_hard_errors() {
    let (r, t) = xml("docx", true);
    let b = package(r, t);
    for limit in [
        Limits {
            archive: 0,
            ..limits(&b)
        },
        Limits {
            total: 0,
            ..limits(&b)
        },
        Limits {
            xml: 0,
            ..limits(&b)
        },
        Limits {
            ratio: 0,
            ..limits(&b)
        },
        Limits {
            scan: ScanLimits::production(0),
            ..limits(&b)
        },
    ] {
        assert!(detect_with_bytes(&b, limit).is_err());
    }
}
#[test]
fn scan_limits_map_to_hard_errors() {
    let (r, t) = xml("docx", true);
    let b = package(r, t);
    let mut exact = limits(&b);
    exact.scan.max_entries = 2;
    assert_eq!(detect_with_bytes(&b, exact), Ok(Some("docx")));
    exact.scan.max_entries = 1;
    assert!(detect_with_bytes(&b, exact).is_err());
    let mut named = limits(&b);
    named.scan.name_cap = RELS.len() - 1;
    assert!(detect_with_bytes(&b, named).is_err());
}
#[test]
fn total_limit_counts_every_declared_entry() {
    let (r, t) = xml("docx", true);
    let b = bytes(&[
        (RELS, r.as_bytes()),
        (TYPES, t.as_bytes()),
        ("junk", b"payload"),
    ]);
    let total = (r.len() + t.len() + 7) as u64;
    let mut l = limits(&b);
    l.total = total;
    assert_eq!(detect_with_bytes(&b, l), Ok(Some("docx")));
    l.total -= 1;
    assert!(detect_with_bytes(&b, l).is_err());
}
#[test]
fn xml_declared_and_actual_limits_are_hard_errors() {
    let (r, t) = xml("docx", true);
    let b = package(&r, &t);
    let mut l = limits(&b);
    l.xml = r.len() as u64;
    assert_eq!(detect_with_bytes(&b, l), Ok(Some("docx")));
    l.xml -= 1;
    assert!(detect_with_bytes(&b, l).is_err());

    let b = package(b"<Relationships/>", &t);
    let mut l = limits(&b);
    l.xml = t.len() as u64;
    assert_eq!(detect_with_bytes(&b, l), Ok(None));
    l.xml -= 1;
    assert!(detect_with_bytes(&b, l).is_err());

    let mut forged = b.clone();
    patch_central32(&mut forged, RELS, 24, 1);
    let mut l = limits(&forged);
    l.xml = 1;
    assert!(detect_with_bytes(&forged, l).is_err());
}
#[test]
fn xml_ratio_limits_are_checked_and_hard_errors() {
    let (r, t) = xml("docx", true);
    let b = deflated_package(r.as_bytes(), t.as_bytes());
    let ratio = xml_ratio(&b);
    let mut l = limits(&b);
    l.ratio = ratio;
    assert_eq!(detect_with_bytes(&b, l), Ok(Some("docx")));
    l.ratio -= 1;
    assert!(detect_with_bytes(&b, l).is_err());

    let mut zero_packed = b;
    patch_central32(&mut zero_packed, RELS, 20, 0);
    assert!(detect_with_bytes(&zero_packed, limits(&zero_packed)).is_err());
}
#[test]
fn symlink_and_special_modes_are_hard_errors() {
    let (r, t) = xml("docx", true);
    for mode in [0o120000, 0o140000] {
        let mut b = package(&r, &t);
        let c = central(&b, RELS);
        b[c + 5] = 3;
        patch32(&mut b, c + 38, mode << 16);
        assert!(detect_with_bytes(&b, limits(&b)).is_err());
    }
}
#[test]
fn unrelated_corruption_is_read_and_rejected() {
    let (r, t) = xml("docx", true);
    let mut b = bytes(&[
        (RELS, r.as_bytes()),
        (TYPES, t.as_bytes()),
        ("junk", b"payload"),
    ]);
    corrupt_payload(&mut b, "junk");
    assert!(detect_with_bytes(&b, limits(&b)).is_err());
    let mut l = limits(&b);
    l.total = (r.len() + t.len() + 6) as u64;
    assert!(detect_with_bytes(&b, l).is_err());
}
#[test]
fn production_scan_entry_boundary_is_hard_error() {
    let (r, t) = xml("docx", true);
    let mut entries = vec![(RELS, r.as_bytes()), (TYPES, t.as_bytes())];
    let names: Vec<String> = (0..9_998).map(|i| format!("x{i}")).collect();
    entries.extend(names.iter().map(|name| (name.as_str(), b"".as_slice())));
    let b = bytes(&entries);
    assert_eq!(detect_with_bytes(&b, limits(&b)), Ok(Some("docx")));
    let mut entries = entries;
    entries.push(("one-more", b""));
    let b = bytes(&entries);
    assert!(detect_with_bytes(&b, limits(&b)).is_err());
}
