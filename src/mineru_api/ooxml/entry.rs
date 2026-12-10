use super::limits::Limits;

use std::io::Read;

pub(super) fn entry_name_key(name: &str) -> Vec<u8> {
    let mut key = name.as_bytes().to_vec();
    key.make_ascii_lowercase();
    while key.last() == Some(&b'/') {
        key.pop();
    }
    key
}

pub(super) fn is_xml_name(name: &str) -> bool {
    let name = name.as_bytes();
    name.len() >= 4
        && (name[name.len() - 4..].eq_ignore_ascii_case(b".xml")
            || (name.len() >= 5 && name[name.len() - 5..].eq_ignore_ascii_case(b".rels")))
}

fn xml_like(bytes: &[u8]) -> bool {
    let mut bytes = bytes;
    while let Some((first, rest)) = bytes.split_first() {
        if !matches!(first, b' ' | b'\t' | b'\r' | b'\n') {
            break;
        }
        bytes = rest;
    }
    bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    while let Some((first, rest)) = bytes.split_first() {
        if !matches!(first, b' ' | b'\t' | b'\r' | b'\n') {
            break;
        }
        bytes = rest;
    }
    bytes.starts_with(b"\xff\xfe")
        || bytes.starts_with(b"\xfe\xff")
        || bytes.starts_with(b"\xff\xfe\0\0")
        || bytes.starts_with(b"\0\0\xfe\xff")
        || bytes.starts_with(b"<\0")
        || bytes.starts_with(b"\0<")
        || bytes.starts_with(b"<\0\0\0")
        || bytes.starts_with(b"\0\0\0<")
        || bytes.starts_with(b"<?xml")
        || bytes.starts_with(b"<!")
        || matches!(bytes.first(), Some(b'<'))
            && matches!(bytes.get(1), Some(b'A'..=b'Z' | b'a'..=b'z' | b'_' | b':'))
}

pub(super) fn read_entry<R: Read>(
    entry: &mut R,
    declared: u64,
    named_xml: bool,
    limits: Limits,
    xml_total: &mut u64,
) -> Result<Option<Vec<u8>>, String> {
    let mut out = Vec::new();
    let mut total = 0u64;
    let mut chunk = [0u8; 8192];
    loop {
        let n = entry
            .read(&mut chunk)
            .map_err(|_| "OOXML entry decompression or CRC check failed")?;
        if n == 0 {
            break;
        }
        total = total
            .checked_add(n as u64)
            .ok_or("OOXML entry is too large")?;
        if total <= limits.xml {
            out.extend_from_slice(&chunk[..n]);
        }
    }
    if total != declared {
        return Err("OOXML entry length does not match its declaration".into());
    }
    if named_xml || xml_like(&out) {
        if total > limits.xml {
            return Err(format!(
                "OOXML XML exceeds per-entry limit ({total} bytes; limit {} bytes); raise with --ooxml-xml-entry-bytes or MINERU_OOXML_XML_ENTRY_BYTES",
                limits.xml
            ));
        }
        *xml_total = xml_total
            .checked_add(total)
            .filter(|v| *v <= limits.xml_total)
            .ok_or_else(|| {
                format!(
                    "OOXML XML exceeds aggregate limit ({} bytes; limit {} bytes); raise with --ooxml-xml-total-bytes or MINERU_OOXML_XML_TOTAL_BYTES",
                    xml_total.saturating_add(total),
                    limits.xml_total
                )
            })?;
        return Ok(Some(out));
    }
    Ok(None)
}
