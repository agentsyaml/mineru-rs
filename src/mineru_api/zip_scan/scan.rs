use super::bytes::{at, bad, skip, take, u16at, u32at};
use super::directory::directory_values;
use super::fields::{validate_extra, validate_name, zip64_values};
use super::limits::{ScanError, ScanLimits, ScanResult};
use std::io::{Read, Seek, SeekFrom};

pub(crate) fn scan<R: Read + Seek>(
    reader: &mut R,
    limits: ScanLimits,
) -> Result<ScanResult, ScanError> {
    if limits.max_entries == 0
        || limits.central_cap == 0
        || limits.zip64_cap < 44
        || limits.name_cap == 0
        || limits.component_cap == 0
        || limits.depth_cap == 0
        || limits.total_name_cap == 0
        || limits.total_component_cap == 0
    {
        return Err(ScanError::Limit);
    }
    let end = reader.seek(SeekFrom::End(0)).map_err(|_| bad())?;
    let tail_start = end.saturating_sub(22 + 65_535);
    let mut tail = vec![0; usize::try_from(end - tail_start).map_err(|_| ScanError::Fallback)?];
    at(reader, tail_start, &mut tail)?;
    let eocd_at = tail
        .windows(4)
        .enumerate()
        .rev()
        .find_map(|(i, x)| {
            if x != b"PK\x05\x06" || i + 22 > tail.len() {
                return None;
            }
            let n = u16at(&tail, i + 20) as usize;
            (i + 22 + n == tail.len()).then_some(tail_start + i as u64)
        })
        .ok_or_else(bad)?;
    let e = &tail[usize::try_from(eocd_at - tail_start).map_err(|_| bad())?..];
    if u16at(e, 4) != 0 || u16at(e, 6) != 0 || u16at(e, 8) != u16at(e, 10) {
        return Err(bad());
    }
    let count_saturated = u16at(e, 8) == u16::MAX;
    let size_or_offset_saturated = u32at(e, 12) == u32::MAX || u32at(e, 16) == u32::MAX;
    let (count, central_size, central_start, central_end_expected) = directory_values(
        reader,
        e,
        eocd_at,
        end,
        limits.zip64_cap,
        count_saturated,
        size_or_offset_saturated,
    )?;
    if count > limits.max_entries || central_size > limits.central_cap {
        return Err(ScanError::Limit);
    }
    let central_end = central_start.checked_add(central_size).ok_or_else(bad)?;
    if central_end != central_end_expected || central_end > end {
        return Err(bad());
    }
    let mut cursor = central_start;
    let mut names = 0u64;
    let mut components = 0u64;
    let mut ranges = Vec::with_capacity(usize::try_from(count).map_err(|_| bad())?);
    for _ in 0..count {
        let mut h = [0; 46];
        take(reader, &mut cursor, central_end, &mut h)?;
        if &h[..4] != b"PK\x01\x02" || !matches!(u16at(&h, 34), 0 | u16::MAX) {
            return Err(bad());
        }
        let flags = u16at(&h, 8);
        let method = u16at(&h, 10);
        if flags & 0x0009 != 0 || !matches!(method, 0 | 8) {
            return Err(bad());
        }
        let nl = u16at(&h, 28) as usize;
        let xl = u16at(&h, 30) as usize;
        let cl = u16at(&h, 32) as usize;
        if nl > limits.name_cap {
            return Err(ScanError::Limit);
        }
        names = names
            .checked_add(nl as u64)
            .filter(|v| *v <= limits.total_name_cap)
            .ok_or(ScanError::Limit)?;
        let mut name = vec![0; nl];
        take(reader, &mut cursor, central_end, &mut name)?;
        validate_name(&name, limits, &mut components)?;
        let mut extra = vec![0; xl];
        take(reader, &mut cursor, central_end, &mut extra)?;
        validate_extra(&extra)?;
        skip(reader, &mut cursor, central_end, cl as u64)?;
        let (compressed, local) = zip64_values(&h, &extra)?;
        if local
            .checked_add(30)
            .filter(|end| *end <= central_start)
            .is_none()
        {
            return Err(bad());
        }
        let mut local_h = [0; 30];
        at(reader, local, &mut local_h)?;
        if &local_h[..4] != b"PK\x03\x04" || u16at(&local_h, 8) != method {
            return Err(bad());
        }
        let local_flags = u16at(&local_h, 6);
        if local_flags & 0x0009 != 0 {
            return Err(bad());
        }
        let lnl = u16at(&local_h, 26) as usize;
        let lxl = u16at(&local_h, 28) as u64;
        if lnl > limits.name_cap {
            return Err(ScanError::Limit);
        }
        let name_at = local.checked_add(30).ok_or_else(bad)?;
        let mut local_name = vec![0; lnl];
        at(reader, name_at, &mut local_name)?;
        if local_name != name {
            return Err(bad());
        }
        let mut local_extra = vec![0; usize::try_from(lxl).map_err(|_| bad())?];
        at(reader, name_at + lnl as u64, &mut local_extra)?;
        validate_extra(&local_extra)?;
        let data = name_at
            .checked_add(lnl as u64)
            .and_then(|v| v.checked_add(lxl))
            .ok_or_else(bad)?;
        let data_end = data.checked_add(compressed).ok_or_else(bad)?;
        if data_end > central_start {
            return Err(bad());
        }
        ranges.push((local, data_end));
    }
    if cursor != central_end {
        return Err(bad());
    }
    // Sorted preflight replaces zip's O(n²) has_overlapping_files check.
    ranges.sort_unstable();
    if count == 0 && central_start != 0 || count != 0 && ranges.iter().map(|r| r.0).min() != Some(0)
    {
        return Err(bad());
    }
    if ranges.windows(2).any(|r| r[0].1 > r[1].0) {
        return Err(bad());
    }
    Ok(ScanResult {
        count,
        central_start,
    })
}
