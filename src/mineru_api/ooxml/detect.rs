use super::content_types::parse_overrides;
use super::entry::{entry_name_key, is_xml_name, read_entry};
use super::limits::Limits;
use super::rels::{
    office2pdf_xml_target, parse_internal_relationships, parse_relationships, rels_owner,
    resolve_opc_target,
};
use super::syntax::validate_xml;
use super::{RELS, TYPES};
use crate::mineru_api::zip_scan::{ScanError, scan};
use std::collections::HashSet;
use std::io::{Cursor, Read};
#[cfg(test)]
use std::{fs::File, path::Path};
use zip::{
    ZipArchive,
    read::{ArchiveOffset, Config},
};

/// Detect an OOXML package from the exact bounded bytes that will be consumed.
pub(crate) fn detect_bytes_with_limits(
    bytes: &[u8],
    ooxml: crate::command::service::OoxmlLimits,
) -> Result<Option<&'static str>, String> {
    // The legacy detector is a classifier; callers still receive no office kind on rejection.
    Ok(preflight_ooxml_bytes_with(bytes, ooxml).unwrap_or(None))
}

/// Preflights with the resolved operator policy (the office helper reads it once at startup).
#[doc(hidden)]
pub fn preflight_ooxml_bytes_with(
    bytes: &[u8],
    ooxml: crate::command::service::OoxmlLimits,
) -> Result<Option<&'static str>, String> {
    let limits = Limits::from_resolved(ooxml)?;
    detect_reader(Cursor::new(bytes), bytes.len() as u64, limits)
}

#[cfg(test)]
pub(super) fn detect_with(path: &Path, limits: Limits) -> Result<Option<&'static str>, String> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(_) => return Ok(None),
    };
    let size = match file.metadata() {
        Ok(metadata) => metadata.len(),
        Err(_) => return Ok(None),
    };
    if size > limits.archive {
        return Err(format!(
            "OOXML archive exceeds size limit ({size} bytes; limit {} bytes); raise with --ooxml-archive-bytes or MINERU_OOXML_ARCHIVE_BYTES",
            limits.archive
        ));
    }
    detect_reader(file, size, limits)
}

fn detect_reader<R: Read + std::io::Seek>(
    mut file: R,
    size: u64,
    limits: Limits,
) -> Result<Option<&'static str>, String> {
    if limits.archive == 0 || limits.total == 0 || limits.xml == 0 || limits.ratio == 0 {
        return Err("OOXML limits are invalid".into());
    }
    if size > limits.archive {
        return Err(format!(
            "OOXML archive exceeds size limit ({size} bytes; limit {} bytes); raise with --ooxml-archive-bytes or MINERU_OOXML_ARCHIVE_BYTES",
            limits.archive
        ));
    }
    let scanned = match scan(&mut file, limits.scan) {
        Ok(v) => v,
        Err(ScanError::Fallback) => return Ok(None),
        Err(ScanError::Limit) => return Err("OOXML archive exceeds scan limit".into()),
    };
    let mut zip = match ZipArchive::with_config(
        Config {
            archive_offset: ArchiveOffset::Known(0),
        },
        file,
    ) {
        Ok(v) => v,
        Err(_) => return Ok(None),
    };
    if zip.offset() != 0
        || u64::try_from(zip.len()).ok() != Some(scanned.count)
        || zip.central_directory_start() != scanned.central_start
    {
        return Err("OOXML archive directory does not match its entries".into());
    }
    let mut total = 0u64;
    let mut xml_total = 0u64;
    let mut names = HashSet::new();
    let mut validated_xml = HashSet::new();
    let mut rels = Vec::new();
    let mut relationships = None;
    let mut overrides = None;
    for i in 0..zip.len() {
        let mut entry = match zip.by_index(i) {
            Ok(v) => v,
            Err(_) => return Ok(None),
        };
        let name = match entry.name() {
            Ok(name) => name.into_owned(),
            Err(_) => return Ok(None),
        };
        if !names.insert(entry_name_key(&name)) {
            return Err("OOXML archive contains duplicate entry names".into());
        }
        let mode = entry.unix_mode().unwrap_or(0) & 0o170000;
        if mode != 0 && mode != 0o100000 && mode != 0o040000 {
            return Err("OOXML archive contains a symlink or special entry".into());
        }
        total = total
            .checked_add(entry.size())
            .filter(|v| *v <= limits.total)
            .ok_or_else(|| {
                format!(
                    "OOXML archive exceeds expanded size limit ({} bytes; limit {} bytes); raise with --ooxml-expanded-bytes or MINERU_OOXML_EXPANDED_BYTES",
                    total.saturating_add(entry.size()),
                    limits.total
                )
            })?;
        let named_xml = is_xml_name(&name);
        let declared = entry.size();
        let packed = entry.compressed_size();
        if declared > 0
            && (packed == 0
                || packed
                    .checked_mul(limits.ratio)
                    .is_none_or(|limit| declared > limit))
        {
            return Err("OOXML entry compression ratio exceeds limit".into());
        }
        let bytes = read_entry(&mut entry, declared, named_xml, limits, &mut xml_total)?;
        if let Some(bytes) = bytes {
            validate_xml(&bytes, &limits).map_err(|_| "OOXML XML is unsafe or malformed")?;
            validated_xml.insert(name.clone());
            if name.as_bytes().ends_with(b".rels") {
                rels.push((name.clone(), bytes.clone()));
            }
            if name == RELS {
                if relationships.replace(bytes).is_some() {
                    return Ok(None);
                }
            } else if name == TYPES && overrides.replace(bytes).is_some() {
                return Ok(None);
            }
        }
    }
    let forced_xml: HashSet<String> = rels
        .iter()
        .flat_map(|(rels_name, bytes)| {
            let owner = rels_owner(rels_name);
            parse_internal_relationships(bytes)
                .unwrap_or_default()
                .into_iter()
                .filter_map(move |(typ, target)| {
                    office2pdf_xml_target(&owner, typ.as_deref().unwrap_or(""), &target)
                        .then(|| resolve_opc_target(&owner, &target))
                        .flatten()
                })
        })
        .collect();
    for target in forced_xml {
        if !validated_xml.insert(target.clone()) {
            continue;
        }
        let Ok(mut entry) = zip.by_name(&target) else {
            continue;
        };
        let declared = entry.size();
        let bytes = read_entry(&mut entry, declared, true, limits, &mut xml_total)?
            .ok_or("OOXML XML relationship target is invalid")?;
        validate_xml(&bytes, &limits).map_err(|_| "OOXML XML is unsafe or malformed")?;
    }
    let (relationships, overrides) = match (relationships, overrides) {
        (Some(a), Some(b)) => (a, b),
        _ => return Ok(None),
    };
    let targets = parse_relationships(&relationships, &limits).ok();
    let overrides = parse_overrides(&overrides, &limits).ok();
    let (Some(targets), Some(overrides)) = (targets, overrides) else {
        return Ok(None);
    };
    Ok(targets.into_iter().find_map(|target| match overrides.get(&target)?.as_str() {
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml" => Some("docx"),
        "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml" => Some("pptx"),
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml" => Some("xlsx"),
        _ => None,
    }))
}
