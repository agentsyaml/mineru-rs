use super::super::zip_scan::ScanLimits;
use super::detect::detect_with;
use super::limits::Limits;
use super::*;
use std::io::{Cursor, Write};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

#[cfg(test)]
const MAX_XML_ENTRY_BYTES: u64 = 8 * 1024 * 1024;
#[cfg(test)]
const MAX_XML_DEPTH: usize = 128;
#[cfg(test)]
const MAX_XML_EVENTS: usize = 100_000;
#[cfg(test)]
const MAX_XML_ATTRIBUTES: usize = 256;
#[cfg(test)]
const MAX_XML_NAMESPACES: usize = 256;
#[cfg(test)]
const RATIO_CAP: u64 = 500;

const DOCX: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
const PPTX: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml";
const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";

/// Preflights with the compiled defaults (the production entry point takes an explicit
/// resolved policy, so tests use the defaults through this wrapper).
fn preflight(bytes: &[u8]) -> Result<Option<&'static str>, String> {
    preflight_ooxml_bytes_with(
        bytes,
        crate::command::service::OoxmlLimits::default_resolved(),
    )
}

fn bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let local = out.len() as u32;
        let crc = crc32(data);
        out.extend(b"PK\x03\x04");
        out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend(crc.to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        out.extend((name.len() as u16).to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend(name.as_bytes());
        out.extend(*data);
        central.extend(b"PK\x01\x02");
        central.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        central.extend(crc.to_le_bytes());
        central.extend((data.len() as u32).to_le_bytes());
        central.extend((data.len() as u32).to_le_bytes());
        central.extend((name.len() as u16).to_le_bytes());
        central.extend([0; 12]);
        central.extend(local.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    let size = central.len() as u32;
    out.extend(central);
    out.extend(b"PK\x05\x06");
    out.extend([0; 4]);
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}
fn crc32(bytes: &[u8]) -> u32 {
    bytes.iter().fold(!0u32, |crc, b| {
        (0..8).fold(crc ^ *b as u32, |crc, _| {
            (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1))
        })
    }) ^ !0
}
fn detect_bytes(bytes: &[u8]) -> Option<&'static str> {
    detect_with_bytes(bytes, Limits::default()).unwrap_or(None)
}
fn detect_with_bytes(bytes: &[u8], limits: Limits) -> Result<Option<&'static str>, String> {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(bytes).unwrap();
    detect_with(file.path(), limits)
}
fn limits(bytes: &[u8]) -> Limits {
    Limits {
        archive: bytes.len() as u64,
        total: u64::MAX,
        xml: u64::MAX,
        ratio: RATIO_CAP,
        ..Limits::default()
    }
}
fn xml(kind: &str, bare: bool) -> (String, String) {
    let content = match kind {
        "docx" => DOCX,
        "pptx" => PPTX,
        _ => XLSX,
    };
    let (rr, r, end) = if bare {
        ("Relationships", "Relationship", "Relationships")
    } else {
        (
            "Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"",
            "Relationship",
            "Relationships",
        )
    };
    let tt = if bare {
        "Types"
    } else {
        "Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\""
    };
    (
        format!("<{rr}><{r} Type=\"{OFFICE}\" Target=\"word/document.xml\"/></{end}>"),
        format!(
            "<{tt}><Override PartName=\"/word/document.xml\" ContentType=\"{content}\"/></Types>"
        ),
    )
}
fn package(rels: impl AsRef<[u8]>, types: impl AsRef<[u8]>) -> Vec<u8> {
    bytes(&[(RELS, rels.as_ref()), (TYPES, types.as_ref())])
}
fn package_part(kind: &str, name: &str, part: &[u8]) -> Vec<u8> {
    let (relationships, types) = xml(kind, false);
    bytes(&[
        (RELS, relationships.as_bytes()),
        (TYPES, types.as_bytes()),
        (name, part),
    ])
}
fn relationship_package(
    kind: &str,
    owner: &str,
    target: &str,
    typ: &str,
    target_path: &str,
    part: &[u8],
) -> Vec<u8> {
    let (relationships, types) = xml(kind, false);
    let (dir, file) = owner.rsplit_once('/').unwrap();
    let rels_name = format!("{dir}/_rels/{file}.rels");
    let rels = format!(
        "<Relationships><Relationship Id=\"rId1\" Type=\"{typ}\" Target=\"{target}\"/></Relationships>"
    );
    bytes(&[
        (RELS, relationships.as_bytes()),
        (TYPES, types.as_bytes()),
        (owner, b"<root/>"),
        (rels_name.as_str(), rels.as_bytes()),
        (target_path, part),
    ])
}
fn pptx_slide_target(target: &str, typ: &str, part: &[u8]) -> Vec<u8> {
    pptx_slide_target_with(
        "ppt/slides/slide1.xml",
        "ppt/charts/chart.bin",
        target,
        Some(typ),
        None,
        part,
    )
}
fn pptx_slide_target_with(
    slide: &str,
    chart: &str,
    target: &str,
    typ: Option<&str>,
    mode: Option<&str>,
    part: &[u8],
) -> Vec<u8> {
    let relationships = format!(
        "<Relationships><Relationship Type=\"{OFFICE}\" Target=\"ppt/presentation.xml\"/></Relationships>"
    );
    let types = format!(
        "<Types><Override PartName=\"/ppt/presentation.xml\" ContentType=\"{PPTX}\"/></Types>"
    );
    let typ = typ
        .map(|value| format!(" Type=\"{value}\""))
        .unwrap_or_default();
    let mode = mode
        .map(|value| format!(" TargetMode=\"{value}\""))
        .unwrap_or_default();
    let rels = format!(
        "<Relationships><Relationship Id=\"rId1\"{typ} Target=\"{target}\"{mode}/></Relationships>"
    );
    let (dir, file) = slide.rsplit_once('/').unwrap();
    let slide_rels = format!("{dir}/_rels/{file}.rels");
    let presentation_target = slide.strip_prefix("ppt/").unwrap_or(slide);
    let presentation_rels = format!(
        "<Relationships><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"{presentation_target}\"/></Relationships>"
    );
    bytes(&[
        (RELS, relationships.as_bytes()),
        (TYPES, types.as_bytes()),
        (
            "ppt/presentation.xml",
            b"<p:presentation xmlns:p=\"urn:p\" xmlns:r=\"urn:r\"><p:sldIdLst><p:sldId r:id=\"rId1\"/></p:sldIdLst></p:presentation>",
        ),
        ("ppt/_rels/presentation.xml.rels", presentation_rels.as_bytes()),
        (slide, b"<p:sld xmlns:p=\"urn:p\"/>"),
        (slide_rels.as_str(), rels.as_bytes()),
        (chart, part),
    ])
}
fn deflated_package(rels: &[u8], types: &[u8]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in [(RELS, rels), (TYPES, types)] {
        zip.start_file(name, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}
fn deflated_package_part(kind: &str, name: &str, part: &[u8]) -> Vec<u8> {
    let (relationships, types) = xml(kind, false);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in [
        (RELS, relationships.as_bytes()),
        (TYPES, types.as_bytes()),
        (name, part),
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}
fn xml_ratio(bytes: &[u8]) -> u64 {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    [RELS, TYPES]
        .into_iter()
        .map(|name| {
            let entry = zip.by_name(name).unwrap();
            entry.size().div_ceil(entry.compressed_size())
        })
        .max()
        .unwrap()
}
fn assert_kind(kind: &str) {
    let (r, t) = xml(kind, false);
    assert_eq!(detect_bytes(&package(r, t)), Some(kind));
}

fn utf16(s: &str, be: bool) -> Vec<u8> {
    let mut out = if be {
        vec![0xfe, 0xff]
    } else {
        vec![0xff, 0xfe]
    };
    for c in s.encode_utf16() {
        out.extend(if be { c.to_be_bytes() } else { c.to_le_bytes() });
    }
    out
}
fn utf16_no_bom(s: &str, be: bool) -> Vec<u8> {
    s.encode_utf16()
        .flat_map(|c| if be { c.to_be_bytes() } else { c.to_le_bytes() })
        .collect()
}
fn windows_1252(s: &str) -> Vec<u8> {
    s.chars()
        .map(|c| if c == 'é' { 0xe9 } else { c as u8 })
        .collect()
}
fn central(bytes: &[u8], name: &str) -> usize {
    bytes
        .windows(4)
        .enumerate()
        .find_map(|(i, sig)| {
            (sig == b"PK\x01\x02" && bytes[i + 46..].starts_with(name.as_bytes())).then_some(i)
        })
        .unwrap()
}
fn patch16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}
fn patch32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}
fn patch_central32(bytes: &mut [u8], name: &str, at: usize, value: u32) {
    patch32(bytes, central(bytes, name) + at, value);
}
fn patch_entry(bytes: &mut [u8], name: &str, central_at: usize, local_at: usize, value: u16) {
    let c = central(bytes, name);
    patch16(bytes, c + central_at, value);
    let local = u32::from_le_bytes(bytes[c + 42..c + 46].try_into().unwrap()) as usize;
    patch16(bytes, local + local_at, value);
}
fn corrupt_payload(bytes: &mut [u8], name: &str) {
    let c = central(bytes, name);
    let local = u32::from_le_bytes(bytes[c + 42..c + 46].try_into().unwrap()) as usize;
    let data = local
        + 30
        + u16::from_le_bytes(bytes[local + 26..local + 28].try_into().unwrap()) as usize
        + u16::from_le_bytes(bytes[local + 28..local + 30].try_into().unwrap()) as usize;
    bytes[data] ^= 1;
}

mod declaration;
mod detect;
mod limits;
mod preflight;
mod syntax;
