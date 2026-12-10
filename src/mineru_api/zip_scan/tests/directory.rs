use super::*;

#[test]
fn rejects_eocd_disk_number() {
    let mut b = one();
    let e = eocd(&b);
    p16(&mut b, e + 4, 1);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_eocd_central_disk() {
    let mut b = one();
    let e = eocd(&b);
    p16(&mut b, e + 6, 1);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_eocd_per_disk_count_mismatch() {
    let mut b = one();
    let e = eocd(&b);
    p16(&mut b, e + 8, 0);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_zip64_bad_locator_signature() {
    let mut b = zip64(one());
    let e = eocd(&b);
    p32(&mut b, e - 20, 0);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_zip64_locator_disk() {
    let mut b = zip64(one());
    let e = eocd(&b);
    p32(&mut b, e - 16, 1);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_zip64_locator_count() {
    let mut b = zip64(one());
    let e = eocd(&b);
    p32(&mut b, e - 4, 2);
    assert!(!ok(b, limits()));
}
#[test]
fn zip64_payload_boundaries() {
    let b = zip64(one());
    let e = eocd(&b);
    let r = e - 76;
    let mut short = b.clone();
    p64(&mut short, r + 4, 43);
    assert_eq!(err(short, limits()), ScanError::Fallback);
    let mut payload64 = b;
    p64(&mut payload64, r + 4, 64);
    payload64.splice(r + 56..r + 56, [0; 20]);
    let mut exact = limits();
    exact.zip64_cap = 64;
    assert!(ok(payload64.clone(), exact));
    exact.zip64_cap = 63;
    assert_eq!(err(payload64, exact), ScanError::Limit);
}
#[test]
fn rejects_zip64_record_end_mismatch() {
    let mut b = zip64(one());
    let e = eocd(&b);
    p64(&mut b, e - 12, 0);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_zip64_central_end_mismatch() {
    let mut b = zip64(one());
    let e = eocd(&b);
    p64(&mut b, e - 76 + 48, 0);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_zip64_record_disk_number() {
    let mut b = zip64(one());
    let e = eocd(&b);
    p32(&mut b, e - 76 + 16, 1);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_zip64_record_central_disk() {
    let mut b = zip64(one());
    let e = eocd(&b);
    p32(&mut b, e - 76 + 20, 1);
    assert!(!ok(b, limits()));
}
#[test]
fn rejects_zip64_record_count_mismatch() {
    let mut b = zip64(one());
    let e = eocd(&b);
    p64(&mut b, e - 76 + 24, 0);
    assert!(!ok(b, limits()));
}
#[test]
fn entry_limit_boundary() {
    let b = zip(&[(b"a", b""), (b"b", b"")]);
    let mut l = limits();
    l.max_entries = 2;
    assert!(ok(b.clone(), l));
    l.max_entries = 1;
    assert!(!ok(b, l));
}
#[test]
fn central_cap_boundary() {
    let b = one();
    let mut l = limits();
    l.central_cap = 47;
    assert!(ok(b.clone(), l));
    l.central_cap = 46;
    assert!(!ok(b, l));
}
