use super::limits::Limits;
use super::syntax::{
    is_ascii_whitespace_text, normalize, valid_general_ref, validate_attributes,
    validate_declaration, xml_reader,
};
use super::{OFFICE, REL_NS, RELS};
use quick_xml::{XmlVersion, events::Event, name::ResolveResult, reader::NsReader};
use std::io::Cursor;

pub(super) fn rels_owner(name: &str) -> String {
    if name == RELS {
        return String::new();
    }
    let Some((dir, file)) = name.rsplit_once("/_rels/") else {
        return String::new();
    };
    file.strip_suffix(".rels")
        .map(|file| format!("{dir}/{file}"))
        .unwrap_or_default()
}

pub(super) fn resolve_opc_target(owner: &str, target: &str) -> Option<String> {
    let mut parts: Vec<&str> = if target.starts_with('/') {
        Vec::new()
    } else {
        owner
            .rsplit_once('/')
            .map(|(dir, _)| dir.split('/').collect())?
    };
    for part in target.trim_start_matches('/').split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

// office2pdf 0.6.5 dynamic XML inventory: PPT presentation/slide/layout/master/theme,
// chart and SmartArt; DOCX headers/footers/charts; XLSX workbook sheets, worksheet
// drawings, and drawing charts. Image/media rels are binary-only under their owners.
pub(super) fn office2pdf_xml_target(owner: &str, typ: &str, target: &str) -> bool {
    let owner = owner.to_ascii_lowercase();
    let typ = typ.to_ascii_lowercase();
    let target = target.to_ascii_lowercase();
    if owner == "ppt/presentation.xml" {
        // parse_rels_xml ignores Type and TargetMode before slide-id/theme selection.
        return true;
    }
    if owner.starts_with("ppt/slides/") {
        return target.contains("slidelayout")
            || (target.contains("chart")
                && !target.contains("chartstyle")
                && !target.contains("chartcolor"))
            || target.contains("diagrams/data")
            || target.contains("diagram/data")
            || target.contains("diagrams/drawing")
            || target.contains("diagram/drawing")
            || typ.contains("diagramdrawing");
    }
    if owner.starts_with("ppt/slidelayouts/") {
        return target.contains("slidemaster");
    }
    if owner == "word/document.xml" {
        return typ.contains("/header") || typ.contains("/footer") || typ.contains("chart");
    }
    if owner == "xl/workbook.xml" {
        // Workbook relationship targets are selected by r:id, not relationship Type.
        return true;
    }
    if owner.starts_with("xl/worksheets/") {
        return typ.contains("drawing");
    }
    if owner.starts_with("xl/drawings/") {
        return !pptx_binary_media_relationship(&typ, &target);
    }
    false
}

fn pptx_binary_media_relationship(typ: &str, target: &str) -> bool {
    typ.contains("/image")
        || typ.contains("hdphoto")
        || target.contains("/media/")
        || target.ends_with(".png")
        || target.ends_with(".jpg")
        || target.ends_with(".jpeg")
        || target.ends_with(".gif")
        || target.ends_with(".bmp")
        || target.ends_with(".tiff")
        || target.ends_with(".tif")
        || target.ends_with(".emf")
}

pub(super) fn parse_internal_relationships(
    bytes: &[u8],
) -> Result<Vec<(Option<String>, String)>, ()> {
    let mut reader = xml_reader(bytes)?;
    let decoder = NsReader::from_reader(Cursor::new(b"".as_slice())).decoder();
    let mut buf = Vec::new();
    let mut version = XmlVersion::Implicit1_0;
    let mut out = Vec::new();
    loop {
        buf.clear();
        let (_, event) = reader.read_resolved_event_into(&mut buf).map_err(|_| ())?;
        if let Event::Decl(decl) = &event {
            version = decl.xml_version().map_err(|_| ())?;
        }
        if let Event::Start(element) | Event::Empty(element) = &event
            && element.local_name().as_ref() == b"Relationship"
        {
            let mut typ = None;
            let mut id = None;
            let mut target = None;
            for attribute in element.attributes() {
                let attribute = attribute.map_err(|_| ())?;
                let value = attribute
                    .decoded_and_normalized_value(version, decoder)
                    .map_err(|_| ())?;
                match attribute.key.local_name().as_ref() {
                    b"Id" => id = Some(value.into_owned()),
                    b"Type" => typ = Some(value.into_owned()),
                    b"Target" => target = Some(value.into_owned()),
                    _ => {}
                }
            }
            // office2pdf 0.6.5 keeps Id+Target entries, omits Type, and ignores TargetMode.
            if let (Some(_), Some(target)) = (id, target) {
                out.push((typ, target));
            }
        }
        if matches!(event, Event::Eof) {
            return Ok(out);
        }
    }
}

pub(super) fn parse_relationships(bytes: &[u8], limits: &Limits) -> Result<Vec<String>, ()> {
    let mut reader = xml_reader(bytes)?;
    let utf8_decoder = NsReader::from_reader(Cursor::new(b"".as_slice())).decoder();
    let mut buf = Vec::new();
    let mut out = Vec::new();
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
            || matches!(ns, ResolveResult::Bound(n) if n.as_ref() == REL_NS);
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
                if child && e.local_name().as_ref() == b"Relationship" && allowed_ns =>
            {
                let mut typ = None;
                let mut target = None;
                let mut external = false;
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
                        b"Type" => {
                            typ = Some(
                                a.decoded_and_normalized_value(version, utf8_decoder)
                                    .map_err(|_| ())?
                                    .into_owned(),
                            )
                        }
                        b"Target" => {
                            target = Some(
                                a.decoded_and_normalized_value(version, utf8_decoder)
                                    .map_err(|_| ())?
                                    .into_owned(),
                            )
                        }
                        b"TargetMode" => {
                            external = a
                                .decoded_and_normalized_value(version, utf8_decoder)
                                .map_err(|_| ())?
                                .as_ref()
                                == "External"
                        }
                        _ => {}
                    }
                }
                if !external && typ.as_deref() == Some(OFFICE) {
                    if let Some(t) = target {
                        let t = normalize(t);
                        if !t.is_empty() {
                            out.push(t);
                        }
                    }
                }
            }
            Event::Eof => return (root_seen && depth == 0).then_some(out).ok_or(()),
            _ => {}
        }
    }
}
