use super::*;

#[test]
fn zip64_extra_rejects_missing_local_offset() {
    let (h, _) = zip64_extra([false, false, true, false], [0, 0, 1, 0]);
    assert!(zip64_values(&h46(h), &[]).is_err());
}
#[test]
fn zip64_extra_rejects_missing_disk() {
    let (h, _) = zip64_extra([false, false, false, true], [0, 0, 0, 0]);
    assert!(zip64_values(&h46(h), &[]).is_err());
}
#[test]
fn zip64_extra_rejects_truncated() {
    let (h, mut x) = zip64_extra([true; 4], [1, 2, 3, 0]);
    x.truncate(x.len() - 1);
    assert!(zip64_values(&h46(h.clone()), &x).is_err());
}
#[test]
fn zip64_extra_rejects_nonzero_disk() {
    let (h, x) = zip64_extra([true; 4], [1, 2, 3, 1]);
    assert!(zip64_values(&h46(h.clone()), &x).is_err());
}
#[test]
fn zip64_extra_rejects_duplicate_id() {
    let (h, x) = zip64_extra([true; 4], [1, 2, 3, 0]);
    let mut twice = x.clone();
    twice.extend(x);
    assert!(zip64_values(&h46(h), &twice).is_err());
}
#[test]
fn production_limits_cap_entries_without_allocating() {
    assert_eq!(ScanLimits::production(0).max_entries, 0);
    assert_eq!(ScanLimits::production(u64::MAX).max_entries, ENTRY_CAP);
}
#[test]
fn scanner_errors_classify_fallbacks_and_limits() {
    let mut unsupported = one();
    let central_offset = central(&unsupported);
    p16(&mut unsupported, central_offset + 10, 9);
    assert_eq!(err(unsupported, limits()), ScanError::Fallback);
    let mut descriptor = one();
    let central_offset = central(&descriptor);
    p16(&mut descriptor, central_offset + 8, 8);
    assert_eq!(err(descriptor, limits()), ScanError::Fallback);
    let mut truncated = one();
    truncated.truncate(truncated.len() - 1);
    assert_eq!(err(truncated, limits()), ScanError::Fallback);

    let entries = zip(&[(b"a", b""), (b"b", b"")]);
    let mut l = limits();
    l.max_entries = 1;
    assert_eq!(err(entries, l), ScanError::Limit);
    let mut l = limits();
    l.central_cap = 46;
    assert_eq!(err(one(), l), ScanError::Limit);
    let mut l = limits();
    l.name_cap = 1;
    assert_eq!(err(zip(&[(b"ab", b"")]), l), ScanError::Limit);
    let mut l = limits();
    l.component_cap = 1;
    assert_eq!(err(zip(&[(b"ab", b"")]), l), ScanError::Limit);
    let mut l = limits();
    l.depth_cap = 1;
    assert_eq!(err(zip(&[(b"a/b", b"")]), l), ScanError::Limit);
    let mut l = limits();
    l.total_name_cap = 1;
    assert_eq!(err(zip(&[(b"a", b""), (b"b", b"")]), l), ScanError::Limit);
    let mut l = limits();
    l.total_component_cap = 1;
    assert_eq!(err(zip(&[(b"a", b""), (b"b", b"")]), l), ScanError::Limit);
    let mut l = limits();
    l.zip64_cap = 43;
    assert_eq!(err(one(), l), ScanError::Limit);
}
