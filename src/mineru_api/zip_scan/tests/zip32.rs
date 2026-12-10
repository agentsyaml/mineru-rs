use super::*;

#[test]
fn accepts_zip32() {
    assert!(ok(one(), limits()));
}
#[test]
fn accepts_zip64() {
    assert!(ok(zip64(one()), limits()));
}
#[test]
fn accepts_zip32_count_65535_without_locator() {
    let entries: Vec<_> = (0..65_535)
        .map(|i| (format!("{i:05x}").into_bytes(), Vec::new()))
        .collect();
    let refs: Vec<_> = entries
        .iter()
        .map(|(name, data)| (name.as_slice(), data.as_slice()))
        .collect();
    let result = scan(
        &mut Cursor::new(zip(&refs)),
        ScanLimits::production(100_000),
    )
    .unwrap();
    assert_eq!(result.count, 65_535);
}
#[test]
fn accepts_saturated_count_with_valid_zip64_locator() {
    assert!(ok(zip64(one()), limits()));
}
#[test]
fn invalid_zip64_locator_does_not_hijack_exact_zip32_count() {
    let mut locator = b"PK\x06\x07".to_vec();
    locator.extend(0u32.to_le_bytes());
    locator.extend(0u64.to_le_bytes());
    locator.extend(1u32.to_le_bytes());
    let mut eocd = [0; 22];
    p16(&mut eocd, 8, u16::MAX);
    p16(&mut eocd, 10, u16::MAX);
    p32(&mut eocd, 12, 46);
    p32(&mut eocd, 16, 30);
    assert_eq!(
        directory_values(
            &mut Cursor::new(locator),
            &eocd,
            20,
            42,
            limits().zip64_cap,
            true,
            false,
        ),
        Ok((65_535, 46, 30, 20))
    );
}
#[test]
fn saturated_count_zip64_limit_does_not_fall_back_to_zip32() {
    let mut b = zip64(one());
    let e = eocd(&b);
    let record = e - 76;
    let size = u64at(&b, record + 48) as u32;
    let start = u64at(&b, record + 56) as u32;
    p32(&mut b, e + 12, size);
    p32(&mut b, e + 16, start);
    assert_eq!(
        directory_values(
            &mut Cursor::new(&b),
            &b[e..e + 22],
            e as u64,
            b.len() as u64,
            43,
            true,
            false,
        ),
        Err(ScanError::Limit)
    );
}
#[test]
fn rejects_saturated_size_or_offset_without_locator() {
    for offset in [12, 16] {
        let mut b = one();
        let e = eocd(&b);
        p32(&mut b, e + offset, u32::MAX);
        assert!(!ok(b, limits()));
    }
}
#[test]
fn accepts_eocd_signature_in_comment() {
    let mut b = one();
    let e = eocd(&b);
    p16(&mut b, e + 20, 4);
    b.extend(b"PK\x05\x06");
    assert!(ok(b.clone(), limits()));
}
