use super::*;

#[test]
fn rejects_bad_central_fixed_header() {
    let mut b = one();
    let c = central(&b);
    p32(&mut b, c, 0);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_central_name_escape() {
    let mut b = one();
    let c = central(&b);
    p16(&mut b, c + 28, 2);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_central_extra_escape() {
    let mut b = one();
    let c = central(&b);
    p16(&mut b, c + 30, 1);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_unicode_path_extra_and_accepts_utf8_raw_name() {
    let mut b = one();
    let c = central(&b);
    p16(&mut b, c + 30, 5);
    b.splice(c + 47..c + 47, [0x75, 0x70, 1, 0, 0]);
    let e = eocd(&b);
    p32(&mut b, e + 12, 52);
    assert_eq!(err(b, limits()), ScanError::Fallback);
    assert!(ok(zip(&[("é".as_bytes(), b"")]), limits()));
    assert!(validate_extra(&[0x75, 0x70, 1, 0]).is_err());
}
#[test]
fn rejects_central_comment_escape() {
    let mut b = one();
    let c = central(&b);
    p16(&mut b, c + 32, 1);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_central_offset_mismatch() {
    let mut b = one();
    let e = eocd(&b);
    p32(&mut b, e + 16, 1);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_central_size_mismatch() {
    let mut b = one();
    let e = eocd(&b);
    p32(&mut b, e + 12, 46);
    assert!(!ok(b, limits()));
}
#[test]
fn name_cap_boundary() {
    let mut l = limits();
    l.name_cap = 1;
    assert!(ok(one(), l));
    assert!(!ok(zip(&[(b"ab", b"")]), l));
}
#[test]
fn component_cap_boundary() {
    let mut l = limits();
    l.name_cap = 16;
    l.component_cap = 1;
    assert!(ok(one(), l));
    assert!(!ok(zip(&[(b"ab", b"")]), l));
}
#[test]
fn depth_cap_boundary() {
    let mut l = limits();
    l.name_cap = 16;
    l.component_cap = 16;
    l.depth_cap = 1;
    assert!(ok(zip(&[(b"a", b"")]), l));
    assert!(!ok(zip(&[(b"a/b", b"")]), l));
}
#[test]
fn total_name_and_component_limits() {
    let b = zip(&[(b"a", b""), (b"b", b"")]);
    let mut l = limits();
    l.total_name_cap = 2;
    l.total_component_cap = 2;
    assert!(ok(b.clone(), l));
    l.total_name_cap = 1;
    assert!(!ok(b.clone(), l));
    l.total_name_cap = 2;
    l.total_component_cap = 1;
    assert!(!ok(b, l));
}
#[test]
fn rejects_empty_name() {
    assert!(!ok(zip(&[(b"", b"")]), limits()));
}
#[test]
fn rejects_leading_slash() {
    assert!(!ok(zip(&[(b"/a", b"")]), limits()));
}
#[test]
fn rejects_internal_or_extra_trailing_slash() {
    assert!(!ok(zip(&[(b"a//b", b"")]), limits()));
    assert!(!ok(zip(&[(b"a///", b"")]), limits()));
}
#[test]
fn rejects_dot_name() {
    assert!(!ok(zip(&[(b".", b"")]), limits()));
}
#[test]
fn rejects_dotdot_name() {
    assert!(!ok(zip(&[(b"..", b"")]), limits()));
}
#[test]
fn rejects_interior_dot_segment() {
    assert!(!ok(zip(&[(b"a/./b", b"")]), limits()));
}
#[test]
fn rejects_interior_dotdot_segment() {
    assert!(!ok(zip(&[(b"a/../b", b"")]), limits()));
}
#[test]
fn rejects_trailing_dot_segment() {
    assert!(!ok(zip(&[(b"a/.", b"")]), limits()));
}
#[test]
fn rejects_trailing_dotdot_segment() {
    assert!(!ok(zip(&[(b"a/..", b"")]), limits()));
}
#[test]
fn rejects_backslash_name() {
    assert!(!ok(zip(&[(b"a\\b", b"")]), limits()));
}
#[test]
fn rejects_control_name() {
    assert!(!ok(zip(&[(b"a\x01", b"")]), limits()));
}
#[test]
fn rejects_central_method() {
    let mut b = one();
    let c = central(&b);
    p16(&mut b, c + 10, 9);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_central_encryption() {
    let mut b = one();
    let c = central(&b);
    p16(&mut b, c + 8, 1);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_central_data_descriptor() {
    let mut b = one();
    let c = central(&b);
    p16(&mut b, c + 8, 0x0008);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_local_method() {
    let mut b = one();
    let l = local(&b);
    p16(&mut b, l + 8, 8);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_local_encryption() {
    let mut b = one();
    let l = local(&b);
    p16(&mut b, l + 6, 1);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_local_data_descriptor() {
    let mut b = one();
    let l = local(&b);
    p16(&mut b, l + 6, 0x0008);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_local_raw_name() {
    let mut b = one();
    let l = local(&b);
    b[l + 30] = b'b';
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_local_crossing_central() {
    let mut b = one();
    let c = central(&b);
    p32(&mut b, c + 42, (c - 29) as u32);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_trailing_bytes() {
    let mut b = one();
    b.push(0);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_adjusted_prepend() {
    let mut b = one();
    let c = central(&b);
    let e = eocd(&b);
    p32(&mut b, c + 42, 4);
    p32(&mut b, e + 16, (c + 4) as u32);
    b.splice(0..0, b"junk".iter().copied());
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_overlapping_locals() {
    let mut b = zip(&[(b"a", b"x"), (b"a", b"y")]);
    let c = central(&b);
    p32(&mut b, c + 47 + 42, 0);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_duplicate_zero_length_local() {
    let mut b = zip(&[(b"a", b""), (b"a", b"")]);
    let c = central(&b);
    p32(&mut b, c + 47 + 42, 0);
    assert!(!ok(b, limits()));
}
#[test]
fn zip64_extra_values_and_valid_disk_zero() {
    let (h, x) = zip64_extra([true; 4], [1, 2, 3, 0]);
    assert_eq!(zip64_values(&h46(h), &x), Ok((2, 3)));
    let (h, x) = zip64_extra([false; 4], [0; 4]);
    assert_eq!(zip64_values(&h46(h), &x), Ok((0, 0)));
}
#[test]
fn zip64_extra_rejects_missing_uncompressed() {
    let (h, _) = zip64_extra([true, false, false, false], [1, 0, 0, 0]);
    assert!(zip64_values(&h46(h), &[]).is_err());
}
#[test]
fn zip64_extra_rejects_missing_compressed() {
    let (h, _) = zip64_extra([false, true, false, false], [0, 1, 0, 0]);
    assert!(zip64_values(&h46(h), &[]).is_err());
}
