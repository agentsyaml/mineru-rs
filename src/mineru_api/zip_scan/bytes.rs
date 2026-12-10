use super::limits::ScanError;
use std::io::{Read, Seek, SeekFrom};

pub(super) fn bad() -> ScanError {
    ScanError::Fallback
}
pub(super) fn u16at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
pub(super) fn u32at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
pub(super) fn u64at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}
pub(super) fn at<R: Read + Seek>(r: &mut R, pos: u64, b: &mut [u8]) -> Result<(), ScanError> {
    r.seek(SeekFrom::Start(pos))
        .map_err(|_| ScanError::Fallback)?;
    r.read_exact(b).map_err(|_| ScanError::Fallback)
}
pub(super) fn take<R: Read + Seek>(
    r: &mut R,
    cursor: &mut u64,
    end: u64,
    b: &mut [u8],
) -> Result<(), ScanError> {
    let next = cursor
        .checked_add(b.len() as u64)
        .filter(|v| *v <= end)
        .ok_or_else(bad)?;
    at(r, *cursor, b)?;
    *cursor = next;
    Ok(())
}

pub(super) fn skip<R: Read + Seek>(
    r: &mut R,
    cursor: &mut u64,
    end: u64,
    n: u64,
) -> Result<(), ScanError> {
    let next = cursor
        .checked_add(n)
        .filter(|v| *v <= end)
        .ok_or_else(bad)?;
    r.seek(SeekFrom::Start(next)).map_err(|_| bad())?;
    *cursor = next;
    Ok(())
}
