use crate::{Error, Result};
use lopdf::{Dictionary, Document, Object};
use std::collections::HashSet;

pub(in crate::preview) fn inherited(
    doc: &Document,
    mut id: lopdf::ObjectId,
    key: &[u8],
) -> Result<Option<Object>> {
    let mut seen = HashSet::new();
    loop {
        if !seen.insert(id) {
            return Err(Error::Pdf("cyclic page parent".into()));
        }
        let d = doc
            .get_object(id)
            .map_err(|error| Error::Pdf(error.to_string()))?
            .as_dict()
            .map_err(|error| Error::Pdf(error.to_string()))?;
        if let Ok(v) = d.get(key) {
            return Ok(Some(v.clone()));
        }
        id = match d.get(b"Parent").ok() {
            Some(Object::Reference(p)) => *p,
            _ => return Ok(None),
        }
    }
}

pub(in crate::preview) fn resource_dict(doc: &Document, o: Object) -> Result<Dictionary> {
    let o = resolve_object(doc, &o)?;
    o.as_dict().cloned().map_err(|e| Error::Pdf(e.to_string()))
}
pub(in crate::preview) fn resolve_object(doc: &Document, o: &Object) -> Result<Object> {
    let mut o = o.clone();
    let mut seen = HashSet::new();
    while let Object::Reference(id) = o {
        if !seen.insert(id) {
            return Err(Error::Pdf("cyclic indirect object".into()));
        }
        o = doc
            .get_object(id)
            .map_err(|e| Error::Pdf(e.to_string()))?
            .clone();
    }
    Ok(o)
}
pub(in crate::preview) fn subresource(
    doc: &Document,
    r: &Dictionary,
    k: &[u8],
) -> Result<Dictionary> {
    r.get(k)
        .ok()
        .cloned()
        .map(|o| resource_dict(doc, o))
        .transpose()
        .map(|v| v.unwrap_or_default())
}
pub(in crate::preview) fn unique(d: &Dictionary, base: &str) -> String {
    let mut n = base.to_owned();
    let mut i = 1;
    while d.get(n.as_bytes()).is_ok() {
        n = format!("{base}{i}");
        i += 1
    }
    n
}
pub(in crate::preview) fn number(doc: &Document, o: &Object) -> Result<f32> {
    let o = resolve_object(doc, o)?;
    o.as_f32()
        .or_else(|_| o.as_i64().map(|v| v as f32))
        .map_err(|_| Error::Pdf("invalid page number".into()))
}
pub(in crate::preview) fn rect(doc: &Document, o: &Object) -> Result<[f32; 4]> {
    let a = o
        .as_array()
        .map_err(|_| Error::Pdf("invalid page box".into()))?;
    if a.len() != 4 {
        return Err(Error::Pdf("invalid page box".into()));
    }
    let r = [
        number(doc, &a[0])?,
        number(doc, &a[1])?,
        number(doc, &a[2])?,
        number(doc, &a[3])?,
    ];
    if !r.iter().all(|x| x.is_finite()) || r[0] >= r[2] || r[1] >= r[3] {
        return Err(Error::Pdf("invalid page box".into()));
    }
    Ok(r)
}
pub(in crate::preview) fn intersection(a: [f32; 4], b: [f32; 4]) -> Option<[f32; 4]> {
    let r = [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ];
    (r[0] < r[2] && r[1] < r[3]).then_some(r)
}
