use super::limits::Limits;
use quick_xml::{
    Reader, XmlVersion,
    encoding::DecodingReader,
    events::{BytesDecl, BytesStart, Event},
    name::ResolveResult,
    reader::NsReader,
};
use std::collections::HashSet;
use std::io::Cursor;

pub(super) fn validate_xml(bytes: &[u8], limits: &Limits) -> Result<(), ()> {
    let mut reader = xml_reader(bytes)?;
    let mut buf = Vec::new();
    let mut events = 0usize;
    let mut depth = 0usize;
    let mut root_seen = false;
    let mut declaration_seen = false;
    let mut first_event = true;
    let mut version = XmlVersion::Implicit1_0;
    loop {
        buf.clear();
        let (ns, event) = reader.read_resolved_event_into(&mut buf).map_err(|_| ())?;
        if matches!(ns, ResolveResult::Unknown(_)) {
            return Err(());
        }
        events += 1;
        if events > limits.xml_events {
            return Err(());
        }
        if let Event::Decl(decl) = &event {
            if !first_event || declaration_seen || root_seen {
                return Err(());
            }
            declaration_seen = true;
            version = decl.xml_version().map_err(|_| ())?;
            validate_declaration(decl, bytes)?;
        }
        first_event = false;
        if let Event::Start(element) | Event::Empty(element) = &event {
            validate_xml_attributes(&reader, element, limits)?;
        }
        match &event {
            Event::DocType(_) => return Err(()),
            Event::GeneralRef(reference)
                if depth == 0 || !valid_general_ref(reference.as_ref(), version) =>
            {
                return Err(());
            }
            Event::CData(_) if depth == 0 => return Err(()),
            Event::Start(_) => {
                if depth == 0 && root_seen {
                    return Err(());
                }
                root_seen = true;
                depth = depth.checked_add(1).ok_or(())?;
                if depth > limits.xml_depth {
                    return Err(());
                }
            }
            Event::Empty(_) => {
                if depth == 0 && root_seen {
                    return Err(());
                }
                root_seen = true;
            }
            Event::End(_) => depth = depth.checked_sub(1).ok_or(())?,
            Event::Text(text) if depth == 0 && !is_ascii_whitespace_text(text) => return Err(()),
            Event::Eof => return (root_seen && depth == 0).then_some(()).ok_or(()),
            _ => {}
        }
    }
}

fn validate_xml_attributes(
    reader: &NsReader<DecodingReader<Cursor<&[u8]>>>,
    element: &quick_xml::events::BytesStart<'_>,
    limits: &Limits,
) -> Result<(), ()> {
    let mut attributes = 0usize;
    let mut namespaces = 0usize;
    let mut names = HashSet::new();
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|_| ())?;
        attributes += 1;
        if attributes > limits.xml_attributes {
            return Err(());
        }
        if attribute.key.as_namespace_binding().is_some() {
            namespaces += 1;
            if namespaces > limits.xml_namespaces || !names.insert(attribute.key.as_ref().to_vec())
            {
                return Err(());
            }
        } else {
            let (namespace, local) = reader.resolver().resolve_attribute(attribute.key);
            let mut name = Vec::new();
            match namespace {
                ResolveResult::Unbound => name.push(0),
                ResolveResult::Bound(namespace) => {
                    name.push(1);
                    name.extend_from_slice(namespace.as_ref());
                    name.push(0);
                }
                ResolveResult::Unknown(_) => return Err(()),
            }
            name.extend_from_slice(local.as_ref());
            if !names.insert(name) {
                return Err(());
            }
        }
    }
    Ok(())
}

pub(super) fn xml_reader(bytes: &[u8]) -> Result<NsReader<DecodingReader<Cursor<&[u8]>>>, ()> {
    let mut decoding = DecodingReader::new(Cursor::new(bytes));
    if bytes.starts_with(b"<?xml") {
        let mut raw = Reader::from_reader(Cursor::new(bytes));
        let mut buf = Vec::new();
        let Event::Decl(decl) = raw.read_event_into(&mut buf).map_err(|_| ())? else {
            return Err(());
        };
        decl.xml_version().map_err(|_| ())?;
        validate_declaration(&decl, bytes)?;
        if let Some(encoding) = decl.encoding() {
            encoding.map_err(|_| ())?;
            let encoder = decl.encoder().ok_or(())?;
            if !encoder.is_ascii_compatible() {
                return Err(());
            }
            decoding.set_encoding(encoder);
        }
    }
    Ok(NsReader::from_reader(decoding))
}

pub(super) fn validate_attributes(
    reader: &NsReader<DecodingReader<Cursor<&[u8]>>>,
    element: &quick_xml::events::BytesStart<'_>,
) -> Result<(), ()> {
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|_| ())?;
        if attribute.key.as_namespace_binding().is_none()
            && matches!(
                reader.resolver().resolve_attribute(attribute.key).0,
                ResolveResult::Unknown(_)
            )
        {
            return Err(());
        }
    }
    Ok(())
}

pub(super) fn valid_general_ref(reference: &[u8], version: XmlVersion) -> bool {
    if matches!(reference, b"lt" | b"gt" | b"amp" | b"apos" | b"quot") {
        return true;
    }
    let value = match reference.strip_prefix(b"#x") {
        Some(hex) if !hex.is_empty() && hex.iter().all(u8::is_ascii_hexdigit) => {
            u32::from_str_radix(std::str::from_utf8(hex).unwrap_or(""), 16)
        }
        None if reference.starts_with(b"#")
            && reference.len() > 1
            && reference[1..].iter().all(u8::is_ascii_digit) =>
        {
            std::str::from_utf8(&reference[1..]).unwrap_or("").parse()
        }
        _ => return false,
    };
    let Ok(value) = value else { return false };
    if matches!(version, XmlVersion::Explicit1_1) {
        matches!(value, 0x1..=0xd7ff | 0xe000..=0xfffd | 0x10000..=0x10ffff)
    } else {
        matches!(value, 0x9 | 0xa | 0xd | 0x20..=0xd7ff | 0xe000..=0xfffd | 0x10000..=0x10ffff)
    }
}

pub(super) fn validate_declaration(decl: &BytesDecl<'_>, bytes: &[u8]) -> Result<(), ()> {
    let content = std::str::from_utf8(decl.as_ref()).map_err(|_| ())?;
    let start = BytesStart::from_content(content, 3);
    let mut attributes = start.attributes();
    let version = attributes.next().ok_or(())?.map_err(|_| ())?;
    if version.key.as_ref() != b"version" || !matches!(version.value.as_ref(), b"1.0" | b"1.1") {
        return Err(());
    }
    let mut encoding_seen = false;
    let mut standalone_seen = false;
    for attribute in attributes {
        let attribute = attribute.map_err(|_| ())?;
        match attribute.key.as_ref() {
            b"encoding" if !encoding_seen && !standalone_seen => {
                let value = attribute.value.as_ref();
                let Some((first, rest)) = value.split_first() else {
                    return Err(());
                };
                if !first.is_ascii_alphabetic()
                    || !rest.iter().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')
                    })
                {
                    return Err(());
                }
                encoding_seen = true;
            }
            b"standalone" if !standalone_seen => {
                if !matches!(attribute.value.as_ref(), b"yes" | b"no") {
                    return Err(());
                }
                standalone_seen = true;
            }
            _ => return Err(()),
        }
    }
    let Some(encoding) = decl.encoding() else {
        return Ok(());
    };
    let encoding = encoding.map_err(|_| ())?;
    let encoding = encoding.as_ref();
    if decl.encoder().is_none() {
        return Err(());
    }
    let eq = |name: &[u8]| encoding.eq_ignore_ascii_case(name);
    let utf8 = eq(b"UTF-8") || eq(b"UTF8");
    let utf16 = eq(b"UTF-16");
    let le = eq(b"UTF-16LE");
    let be = eq(b"UTF-16BE");
    let prefix = &bytes[..bytes.len().min(4)];
    let detected_le = bytes.starts_with(b"\xff\xfe") || prefix.starts_with(b"<\0?\0");
    let detected_be = bytes.starts_with(b"\xfe\xff") || prefix.starts_with(b"\0<\0?");
    if bytes.starts_with(b"\xef\xbb\xbf") && !utf8 {
        return Err(());
    }
    if (detected_le && !(utf16 || le)) || (detected_be && !(utf16 || be)) {
        return Err(());
    }
    if !detected_le && !detected_be && (utf16 || le || be) {
        return Err(());
    }
    Ok(())
}

pub(super) fn is_ascii_whitespace_text(text: &quick_xml::events::BytesText<'_>) -> bool {
    let text: &[u8] = text.as_ref();
    text.iter()
        .all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
}

pub(super) fn normalize(value: String) -> String {
    value.replace('\\', "/").trim_start_matches('/').into()
}
