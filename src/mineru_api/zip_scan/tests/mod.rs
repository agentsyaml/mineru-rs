use super::*;
use std::io::Cursor;

use super::bytes::{u16at, u32at, u64at};
use super::directory::directory_values;
use super::fields::{validate_extra, zip64_values};
use super::limits::ENTRY_CAP;

fn limits() -> ScanLimits {
    ScanLimits {
        max_entries: 4,
        central_cap: 4096,
        zip64_cap: 64,
        name_cap: 16,
        component_cap: 8,
        depth_cap: 3,
        total_name_cap: 32,
        total_component_cap: 8,
    }
}
fn zip(entries: &[(&[u8], &[u8])]) -> Vec<u8> {
    let mut b = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let local = b.len() as u32;
        b.extend(b"PK\x03\x04");
        b.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        b.extend([0; 4]);
        b.extend((data.len() as u32).to_le_bytes());
        b.extend((data.len() as u32).to_le_bytes());
        b.extend((name.len() as u16).to_le_bytes());
        b.extend(0u16.to_le_bytes());
        b.extend(*name);
        b.extend(*data);
        central.extend(b"PK\x01\x02");
        central.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        central.extend([0; 4]);
        central.extend((data.len() as u32).to_le_bytes());
        central.extend((data.len() as u32).to_le_bytes());
        central.extend((name.len() as u16).to_le_bytes());
        central.extend([0; 12]);
        central.extend(local.to_le_bytes());
        central.extend(*name);
    }
    let start = b.len() as u32;
    let size = central.len() as u32;
    b.extend(central);
    b.extend(b"PK\x05\x06");
    b.extend([0; 4]);
    b.extend((entries.len() as u16).to_le_bytes());
    b.extend((entries.len() as u16).to_le_bytes());
    b.extend(size.to_le_bytes());
    b.extend(start.to_le_bytes());
    b.extend(0u16.to_le_bytes());
    b
}
fn pos(b: &[u8], sig: &[u8; 4]) -> usize {
    b.windows(4).rposition(|x| x == sig).unwrap()
}
fn p16(b: &mut [u8], i: usize, n: u16) {
    b[i..i + 2].copy_from_slice(&n.to_le_bytes());
}
fn p32(b: &mut [u8], i: usize, n: u32) {
    b[i..i + 4].copy_from_slice(&n.to_le_bytes());
}
fn p64(b: &mut [u8], i: usize, n: u64) {
    b[i..i + 8].copy_from_slice(&n.to_le_bytes());
}
fn ok(b: Vec<u8>, l: ScanLimits) -> bool {
    scan(&mut Cursor::new(b), l).is_ok()
}
fn err(b: Vec<u8>, l: ScanLimits) -> ScanError {
    scan(&mut Cursor::new(b), l).unwrap_err()
}
fn zip64(mut b: Vec<u8>) -> Vec<u8> {
    let e = pos(&b, b"PK\x05\x06");
    let count = u16at(&b, e + 10) as u64;
    let size = u32at(&b, e + 12) as u64;
    let start = u32at(&b, e + 16) as u64;
    let mut r = b"PK\x06\x06".to_vec();
    r.extend(44u64.to_le_bytes());
    r.extend(45u16.to_le_bytes());
    r.extend(45u16.to_le_bytes());
    r.extend(0u32.to_le_bytes());
    r.extend(0u32.to_le_bytes());
    r.extend(count.to_le_bytes());
    r.extend(count.to_le_bytes());
    r.extend(size.to_le_bytes());
    r.extend(start.to_le_bytes());
    let mut l = b"PK\x06\x07".to_vec();
    l.extend(0u32.to_le_bytes());
    l.extend((e as u64).to_le_bytes());
    l.extend(1u32.to_le_bytes());
    p16(&mut b, e + 8, u16::MAX);
    p16(&mut b, e + 10, u16::MAX);
    p32(&mut b, e + 12, u32::MAX);
    p32(&mut b, e + 16, u32::MAX);
    b.splice(e..e, r.into_iter().chain(l));
    b
}
fn central(b: &[u8]) -> usize {
    b.windows(4).position(|x| x == b"PK\x01\x02").unwrap()
}
fn local(b: &[u8]) -> usize {
    b.windows(4).position(|x| x == b"PK\x03\x04").unwrap()
}
fn eocd(b: &[u8]) -> usize {
    pos(b, b"PK\x05\x06")
}
fn one() -> Vec<u8> {
    zip(&[(b"a", b"x")])
}
fn zip64_extra(need: [bool; 4], values: [u64; 4]) -> (Vec<u8>, Vec<u8>) {
    let mut h = [0; 46];
    let mut body = Vec::new();
    for (i, needed) in need.into_iter().enumerate() {
        if needed {
            match i {
                0 => p32(&mut h, 24, u32::MAX),
                1 => p32(&mut h, 20, u32::MAX),
                2 => p32(&mut h, 42, u32::MAX),
                _ => p16(&mut h, 34, u16::MAX),
            }
            if i == 3 {
                body.extend((values[i] as u32).to_le_bytes())
            } else {
                body.extend(values[i].to_le_bytes())
            }
        }
    }
    let mut extra = 1u16.to_le_bytes().to_vec();
    extra.extend((body.len() as u16).to_le_bytes());
    extra.extend(body);
    (h.to_vec(), extra)
}
fn h46(v: Vec<u8>) -> [u8; 46] {
    v.try_into().unwrap()
}

mod directory;
mod names;
mod zip32;
mod zip64_extra;
