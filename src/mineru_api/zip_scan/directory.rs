use super::bytes::{at, bad, u16at, u32at, u64at};
use super::limits::ScanError;
use std::io::{Read, Seek};

pub(super) fn directory_values<R: Read + Seek>(
    reader: &mut R,
    e: &[u8],
    eocd_at: u64,
    end: u64,
    zip64_cap: u64,
    count_saturated: bool,
    size_or_offset_saturated: bool,
) -> Result<(u64, u64, u64, u64), ScanError> {
    let zip32 = || {
        (
            u16at(e, 8) as u64,
            u32at(e, 12) as u64,
            u32at(e, 16) as u64,
            eocd_at,
        )
    };
    if size_or_offset_saturated {
        zip64(reader, eocd_at, end, zip64_cap)
    } else if count_saturated {
        // 0xffff is valid ZIP32 unless the complete ZIP64 record validates.
        match zip64(reader, eocd_at, end, zip64_cap) {
            Ok(values) => Ok(values),
            Err(ScanError::Fallback) => Ok(zip32()),
            Err(ScanError::Limit) => Err(ScanError::Limit),
        }
    } else {
        Ok(zip32())
    }
}

pub(super) fn zip64<R: Read + Seek>(
    r: &mut R,
    eocd: u64,
    end: u64,
    cap: u64,
) -> Result<(u64, u64, u64, u64), ScanError> {
    if eocd < 20 {
        return Err(bad());
    }
    let mut l = [0; 20];
    at(r, eocd - 20, &mut l)?;
    if &l[..4] != b"PK\x06\x07" || u32at(&l, 4) != 0 || u32at(&l, 16) != 1 {
        return Err(bad());
    }
    let pos = u64at(&l, 8);
    let mut fixed = [0; 12];
    at(r, pos, &mut fixed)?;
    if &fixed[..4] != b"PK\x06\x06" {
        return Err(bad());
    }
    let payload = u64at(&fixed, 4);
    if payload < 44 {
        return Err(ScanError::Fallback);
    }
    if payload > cap {
        return Err(ScanError::Limit);
    }
    let record_end = pos
        .checked_add(12)
        .and_then(|v| v.checked_add(payload))
        .ok_or_else(bad)?;
    if record_end != eocd - 20 || record_end > end {
        return Err(bad());
    }
    let mut p = vec![0; usize::try_from(payload).map_err(|_| ScanError::Fallback)?];
    at(r, pos + 12, &mut p)?;
    if u32at(&p, 4) != 0 || u32at(&p, 8) != 0 || u64at(&p, 12) != u64at(&p, 20) {
        return Err(bad());
    }
    Ok((u64at(&p, 12), u64at(&p, 28), u64at(&p, 36), pos))
}
