use super::TYPE_NS;
use super::limits::Limits;
use super::syntax::{
    is_ascii_whitespace_text, normalize, valid_general_ref, validate_attributes,
    validate_declaration, xml_reader,
};
use quick_xml::{XmlVersion, events::Event, name::ResolveResult, reader::NsReader};
use std::collections::HashMap;
use std::io::Cursor;

pub(super) fn parse_overrides(
    bytes: &[u8],
    limits: &Limits,
) -> Result<HashMap<String, String>, ()> {
    let mut reader = xml_reader(bytes)?;
    let utf8_decoder = NsReader::from_reader(Cursor::new(b"".as_slice())).decoder();
    let mut buf = Vec::new();
    let mut out = HashMap::new();
    let mut events = 0usize;
    let mut version = XmlVersion::Implicit1_0;
    let mut depth = 0usize;
    let mut root_seen = false;
    let mut declaration_seen = false;
    let mut first_event = true;
    loop {
        buf.clear();
        let (ns, event) = reader.read_resolved_event_into(&mut buf).map_err(|_| ())?;
        if matches!(ns, ResolveResult::Unknown(_)) {
            return Err(());
        }
        let allowed_ns = matches!(ns, ResolveResult::Unbound)
            || matches!(ns, ResolveResult::Bound(n) if n.as_ref() == TYPE_NS);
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
        if let Event::Start(e) | Event::Empty(e) = &event {
            validate_attributes(&reader, e)?;
        }
        let child = depth == 1;
        match &event {
            Event::DocType(_) => return Err(()),
            Event::CData(_) | Event::GeneralRef(_) if depth == 0 => return Err(()),
            Event::GeneralRef(reference) if !valid_general_ref(reference.as_ref(), version) => {
                return Err(());
            }
            Event::Start(_) => {
                if depth == 0 {
                    if root_seen {
                        return Err(());
                    }
                    root_seen = true;
                }
                depth += 1;
            }
            Event::Empty(_) => {
                if depth == 0 {
                    if root_seen {
                        return Err(());
                    }
                    root_seen = true;
                }
            }
            Event::End(_) => depth = depth.checked_sub(1).ok_or(())?,
            Event::Text(text) if depth == 0 && !is_ascii_whitespace_text(text) => {
                return Err(());
            }
            _ => {}
        }
        match event {
            Event::Start(e) | Event::Empty(e)
                if child && e.local_name().as_ref() == b"Override" && allowed_ns =>
            {
                let mut part = None;
                let mut content = None;
                for a in e.attributes() {
                    let a = a.map_err(|_| ())?;
                    if a.key.as_namespace_binding().is_some() {
                        continue;
                    }
                    let (attribute_ns, _) = reader.resolver().resolve_attribute(a.key);
                    if matches!(attribute_ns, ResolveResult::Unknown(_)) {
                        return Err(());
                    }
                    if !matches!(attribute_ns, ResolveResult::Unbound) {
                        continue;
                    }
                    match a.key.as_ref() {
                        b"PartName" => {
                            part = Some(
                                a.decoded_and_normalized_value(version, utf8_decoder)
                                    .map_err(|_| ())?
                                    .into_owned(),
                            )
                        }
                        b"ContentType" => {
                            content = Some(
                                a.decoded_and_normalized_value(version, utf8_decoder)
                                    .map_err(|_| ())?
                                    .into_owned(),
                            )
                        }
                        _ => {}
                    }
                }
                if let (Some(part), Some(content)) = (part, content) {
                    let part = normalize(part);
                    if !part.is_empty() && !content.is_empty() {
                        out.insert(part, content);
                    }
                }
            }
            Event::Eof => return (root_seen && depth == 0).then_some(out).ok_or(()),
            _ => {}
        }
    }
}
