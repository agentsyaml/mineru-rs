use super::bytes::{bad, u16at, u32at, u64at};
use super::limits::{ScanError, ScanLimits};

pub(super) fn zip64_values(h: &[u8; 46], extra: &[u8]) -> Result<(u64, u64), ScanError> {
    let mut need = [
        u32at(h, 24) == u32::MAX,
        u32at(h, 20) == u32::MAX,
        u32at(h, 42) == u32::MAX,
        u16at(h, 34) == u16::MAX,
    ];
    let mut values = [
        u32at(h, 24) as u64,
        u32at(h, 20) as u64,
        u32at(h, 42) as u64,
        u16at(h, 34) as u64,
    ];
    let mut i = 0;
    let mut found = false;
    while i < extra.len() {
        if i + 4 > extra.len() {
            return Err(bad());
        }
        let id = u16at(extra, i);
        let n = u16at(extra, i + 2) as usize;
        i += 4;
        if i + n > extra.len() {
            return Err(bad());
        }
        if id == 1 {
            if found {
                return Err(bad());
            }
            found = true;
            let mut j = i;
            for k in 0..4 {
                if need[k] {
                    let width = if k == 3 { 4 } else { 8 };
                    if j + width > i + n {
                        return Err(bad());
                    }
                    values[k] = if k == 3 {
                        u32at(extra, j) as u64
                    } else {
                        u64at(extra, j)
                    };
                    j += width;
                    need[k] = false;
                }
            }
        }
        i += n;
    }
    if need.iter().any(|v| *v) {
        return Err(bad());
    }
    if values[3] != 0 {
        return Err(bad());
    }
    Ok((values[1], values[2]))
}
pub(super) fn validate_extra(extra: &[u8]) -> Result<(), ScanError> {
    let mut i = 0;
    while i < extra.len() {
        if i + 4 > extra.len() {
            return Err(bad());
        }
        let id = u16at(extra, i);
        let n = u16at(extra, i + 2) as usize;
        i += 4;
        if i + n > extra.len() || id == 0x7075 {
            return Err(bad());
        }
        i += n;
    }
    Ok(())
}
pub(super) fn validate_name(
    n: &[u8],
    l: ScanLimits,
    components: &mut u64,
) -> Result<(), ScanError> {
    if n.is_empty() || n.iter().any(|b| *b == b'\\' || *b < 0x20 || *b == 0x7f) {
        return Err(bad());
    }
    let mut parts = n.split(|b| *b == b'/').peekable();
    while let Some(p) = parts.next() {
        if p.is_empty() && parts.peek().is_none() {
            continue;
        }
        if p.len() > l.component_cap {
            return Err(ScanError::Limit);
        }
        if p.is_empty() || p == b"." || p == b".." {
            return Err(bad());
        }
        *components = components
            .checked_add(1)
            .filter(|v| *v <= l.total_component_cap)
            .ok_or(ScanError::Limit)?;
    }
    let depth = n.split(|b| *b == b'/').filter(|p| !p.is_empty()).count();
    if depth > l.depth_cap {
        return Err(ScanError::Limit);
    }
    Ok(())
}
