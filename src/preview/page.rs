use super::generate::check_deadline;
use super::objects::{
    inherited, intersection, number, rect, resolve_object, resource_dict, subresource, unique,
};
use super::writer::{CappedWriter, overflow};
use crate::{BlockKind, ContentBlock, Error, PageResult, Result};
use lopdf::{Dictionary, Document, Object, Stream, dictionary};
use std::io::Write;

pub(in crate::preview) fn append_page(
    doc: &mut Document,
    id: lopdf::ObjectId,
    page: &PageResult,
    overlay_remaining: &mut usize,
    deadline: Option<std::time::Instant>,
) -> Result<()> {
    let media = resolve_object(
        doc,
        &inherited(doc, id, b"MediaBox")?
            .ok_or_else(|| Error::Pdf("page has no MediaBox".into()))?,
    )?;
    let crop = match inherited(doc, id, b"CropBox")? {
        Some(crop) => resolve_object(doc, &crop)?,
        None => media.clone(),
    };
    let visible = intersection(rect(doc, &media)?, rect(doc, &crop)?)
        .ok_or_else(|| Error::Pdf("CropBox does not intersect MediaBox".into()))?;
    if let Some(unit) = inherited(doc, id, b"UserUnit")? {
        let unit = number(doc, &unit)?;
        if !unit.is_finite() || unit <= 0.0 {
            return Err(Error::Pdf("invalid UserUnit".into()));
        }
    }
    let rotation = inherited(doc, id, b"Rotate")?
        .and_then(|v| resolve_object(doc, &v).ok())
        .and_then(|v| v.as_i64().ok())
        .unwrap_or(0)
        .rem_euclid(360) as i32;
    if !matches!(rotation, 0 | 90 | 180 | 270) {
        return Err(Error::Pdf("unsupported page rotation".into()));
    }
    // Contents is not inheritable: only the selected page's local stream(s) survive.
    let old_contents = local_contents(doc, id)?;
    validate_contents(doc, old_contents.as_ref())?;
    let mut resources = inherited(doc, id, b"Resources")?
        .map(|v| resource_dict(doc, v))
        .transpose()?
        .unwrap_or_default();
    let mut gs = subresource(doc, &resources, b"ExtGState")?;
    let alpha = unique(&gs, "MinerUPreviewAlpha");
    gs.set(alpha.clone(), dictionary! { "ca" => 0.3 });
    resources.set("ExtGState", gs);
    let mut fonts = subresource(doc, &resources, b"Font")?;
    let font = unique(&fonts, "MinerUPreviewHelvetica");
    let font_id = doc.add_object(
        dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
    );
    fonts.set(font.clone(), font_id);
    resources.set("Font", fonts);
    let content = overlay(
        page,
        visible,
        rotation,
        &alpha,
        &font,
        *overlay_remaining,
        deadline,
    )?;
    *overlay_remaining = overlay_remaining.saturating_sub(content.len());
    let stream = doc.add_object(Stream::new(Dictionary::new(), content));
    let contents = match old_contents {
        Some(old) => match resolve_object(doc, &old)? {
            Object::Stream(_) => Object::Array(vec![old, stream.into()]),
            Object::Array(mut values) => {
                values.push(stream.into());
                Object::Array(values)
            }
            _ => {
                return Err(Error::Pdf(
                    "page Contents must be a stream or stream array".into(),
                ));
            }
        },
        None => stream.into(),
    };
    let dict = doc
        .get_object_mut(id)
        .map_err(|e| Error::Pdf(e.to_string()))?
        .as_dict_mut()
        .map_err(|e| Error::Pdf(e.to_string()))?;
    dict.set("Resources", resources); // local copy: inherited resources are never mutated
    dict.set("Contents", contents);
    Ok(())
}

fn validate_contents(doc: &Document, contents: Option<&Object>) -> Result<()> {
    match contents
        .map(|contents| resolve_object(doc, contents))
        .transpose()?
    {
        None | Some(Object::Stream(_)) => Ok(()),
        Some(Object::Array(values)) => {
            for value in &values {
                if !matches!(resolve_object(doc, value)?, Object::Stream(_)) {
                    return Err(Error::Pdf(
                        "page Contents array contains a non-stream".into(),
                    ));
                }
            }
            Ok(())
        }
        Some(_) => Err(Error::Pdf(
            "page Contents must be a stream or stream array".into(),
        )),
    }
}

fn local_contents(doc: &Document, id: lopdf::ObjectId) -> Result<Option<Object>> {
    Ok(doc
        .get_object(id)
        .map_err(|error| Error::Pdf(error.to_string()))?
        .as_dict()
        .map_err(|error| Error::Pdf(error.to_string()))?
        .get(b"Contents")
        .ok()
        .cloned())
}

fn overlay(
    page: &PageResult,
    b: [f32; 4],
    rotation: i32,
    alpha: &str,
    font: &str,
    limit: usize,
    deadline: Option<std::time::Instant>,
) -> Result<Vec<u8>> {
    let mut out = CappedWriter::new(limit);
    write!(
        &mut out,
        "q\n{} {} {} {} re W n\n",
        n(b[0]),
        n(b[1]),
        n(b[2] - b[0]),
        n(b[3] - b[1]),
    )
    .map_err(|_| overflow(limit, out.actual()))?;
    for (i, block) in page.blocks.iter().enumerate() {
        check_deadline(deadline)?;
        writeln!(&mut out, "q /{alpha} gs").map_err(|_| overflow(limit, out.actual()))?;
        let p = [
            point(block.bbox.left, block.bbox.top, b, rotation),
            point(block.bbox.right, block.bbox.top, b, rotation),
            point(block.bbox.right, block.bbox.bottom, b, rotation),
            point(block.bbox.left, block.bbox.bottom, b, rotation),
        ];
        let c = color(block);
        write!(
            &mut out,
            "{} {} {} rg\n{} {} m {} {} l {} {} l {} {} l h f\n",
            n(c.0),
            n(c.1),
            n(c.2),
            n(p[0].0),
            n(p[0].1),
            n(p[1].0),
            n(p[1].1),
            n(p[2].0),
            n(p[2].1),
            n(p[3].0),
            n(p[3].1)
        )
        .map_err(|_| overflow(limit, out.actual()))?;
        out.write_all(b"Q\n")
            .map_err(|_| overflow(limit, out.actual()))?;
        let x = p.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
        let y = p.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
        let w = p.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max) - x;
        let h = p.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max) - y;
        let (a, bm, c, d, tx, ty) = match rotation {
            0 => (1, 0, 0, 1, x + w + 2.0, y + h - 10.0),
            90 => (0, 1, -1, 0, x + 10.0, y + h + 2.0),
            180 => (-1, 0, 0, -1, x - 2.0, y + 10.0),
            _ => (0, -1, 1, 0, x + w - 10.0, y - 2.0),
        };
        // The fill's graphics state was restored above; labels are opaque red.
        writeln!(
            &mut out,
            "BT /{} 10 Tf {} {} {} {} {} {} Tm 1 0 0 rg ({}) Tj ET",
            font,
            a,
            bm,
            c,
            d,
            n(tx),
            n(ty),
            i + 1
        )
        .map_err(|_| overflow(limit, out.actual()))?;
    }
    out.write_all(b"Q\n")
        .map_err(|_| overflow(limit, out.actual()))?;
    Ok(out.into_inner())
}

fn point(x: f32, y: f32, b: [f32; 4], r: i32) -> (f32, f32) {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    match r {
        0 => (b[0] + x * w, b[3] - y * h),
        90 => (b[0] + y * w, b[1] + x * h),
        180 => (b[2] - x * w, b[1] + y * h),
        _ => (b[0] + (1.0 - y) * w, b[1] + (1.0 - x) * h),
    }
}
fn color(b: &ContentBlock) -> (f32, f32, f32) {
    let k = b.kind.as_str();
    match k {
        BlockKind::HEADER
        | BlockKind::FOOTER
        | BlockKind::PAGE_NUMBER
        | BlockKind::ASIDE_TEXT
        | BlockKind::PAGE_FOOTNOTE => (158. / 255., 158. / 255., 158. / 255.),
        BlockKind::CODE | BlockKind::ALGORITHM => (102. / 255., 0., 204. / 255.),
        BlockKind::CODE_CAPTION => (204. / 255., 153. / 255., 1.),
        BlockKind::TABLE => (204. / 255., 204. / 255., 0.),
        BlockKind::TABLE_CAPTION => (1., 1., 102. / 255.),
        BlockKind::TABLE_FOOTNOTE => (229. / 255., 1., 204. / 255.),
        BlockKind::IMAGE | BlockKind::IMAGE_BLOCK | BlockKind::CHART => {
            (153. / 255., 1., 51. / 255.)
        }
        BlockKind::IMAGE_CAPTION => (102. / 255., 178. / 255., 1.),
        BlockKind::IMAGE_FOOTNOTE => (1., 178. / 255., 102. / 255.),
        BlockKind::TITLE => (102. / 255., 102. / 255., 1.),
        BlockKind::EQUATION | BlockKind::EQUATION_BLOCK => (0., 1., 0.),
        BlockKind::LIST | BlockKind::LIST_ITEM | BlockKind::INDEX => {
            (40. / 255., 169. / 255., 92. / 255.)
        }
        _ => (153. / 255., 0., 76. / 255.),
    }
}
fn n(v: f32) -> String {
    format!("{v:.3}")
}
