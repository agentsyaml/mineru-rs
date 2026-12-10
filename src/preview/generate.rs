use super::page::append_page;
use super::writer::{CappedWriter, limit_or_pdf, overflow};
use crate::{Asset, AssetKind, Error, Limits, PageResult, Result};
use bytes::Bytes;
use lopdf::Document;
use std::collections::HashSet;
use std::path::PathBuf;

const PREVIEW_KIND: &str = "layout_preview";

pub(crate) fn generate_until(
    source: &[u8],
    pages: &[PageResult],
    stem: &str,
    limits: &Limits,
    remaining: usize,
    deadline: std::time::Instant,
) -> Result<Asset> {
    generate_inner(source, pages, stem, limits, remaining, Some(deadline))
}

pub(crate) fn generate_selected_until(
    selected: crate::pdf::SelectedPreview,
    pages: &[PageResult],
    stem: &str,
    limits: &Limits,
    remaining: usize,
    deadline: std::time::Instant,
) -> Result<Asset> {
    generate_selected_inner(selected, Some(pages), stem, limits, remaining, deadline)
}

pub(in crate::preview) fn generate_selected_inner(
    selected: crate::pdf::SelectedPreview,
    pages: Option<&[PageResult]>,
    stem: &str,
    limits: &Limits,
    remaining: usize,
    deadline: std::time::Instant,
) -> Result<Asset> {
    if !safe_stem(stem) {
        return Err(Error::InvalidInput("unsafe preview file stem".into()));
    }
    check_deadline(Some(deadline))?;
    let cap = remaining.min(limits.max_total_asset_bytes);
    if selected.bytes.len() > cap {
        return Err(overflow(cap, selected.bytes.len()));
    }
    if selected.page_indices.len() != selected.user_units.len()
        || pages.is_some_and(|pages| pages.len() != selected.page_indices.len())
    {
        return Err(Error::InvalidInput(
            "preview page/result count mismatch".into(),
        ));
    }
    if pages.is_some_and(|pages| {
        selected
            .page_indices
            .iter()
            .zip(pages)
            .any(|(index, page)| *index != page.page_index)
    }) {
        return Err(Error::InvalidInput("preview page order mismatch".into()));
    }
    let mut doc = Document::load_mem(&selected.bytes)
        .map_err(|e| Error::Pdf(format!("cannot create layout preview: {e}")))?;
    if doc.is_encrypted() {
        return Err(Error::Pdf("encrypted PDFs are unsupported".into()));
    }
    let selected_pages = doc.get_pages();
    if selected_pages.len() != selected.page_indices.len() {
        return Err(Error::Pdf("selected PDF page count mismatch".into()));
    }
    let mut overlay_remaining = cap;
    for (position, user_unit) in selected.user_units.into_iter().enumerate() {
        check_deadline(Some(deadline))?;
        let id = *selected_pages
            .get(&((position + 1) as u32))
            .ok_or_else(|| Error::Pdf("selected PDF page order mismatch".into()))?;
        if let Some(user_unit) = user_unit {
            doc.get_object_mut(id)
                .map_err(|e| Error::Pdf(e.to_string()))?
                .as_dict_mut()
                .map_err(|e| Error::Pdf(e.to_string()))?
                .set("UserUnit", user_unit);
        }
        if let Some(page) = pages.and_then(|pages| pages.get(position)) {
            append_page(&mut doc, id, page, &mut overlay_remaining, Some(deadline))?;
        }
    }
    check_deadline(Some(deadline))?;
    doc.prune_objects();
    check_deadline(Some(deadline))?;
    let mut out = CappedWriter::new(cap);
    doc.save_to(&mut out)
        .map_err(|e| limit_or_pdf(e, out.limit, out.actual()))?;
    let data = out.into_inner();
    Ok(Asset {
        kind: AssetKind::Other(PREVIEW_KIND.into()),
        relative_path: PathBuf::from(format!("{stem}_layout.pdf")),
        media_type: "application/pdf".into(),
        md5: format!("{:x}", md5::compute(&data)),
        data: Bytes::from(data),
    })
}

fn generate_inner(
    source: &[u8],
    pages: &[PageResult],
    stem: &str,
    limits: &Limits,
    remaining: usize,
    deadline: Option<std::time::Instant>,
) -> Result<Asset> {
    if !safe_stem(stem) {
        return Err(Error::InvalidInput("unsafe preview file stem".into()));
    }
    check_deadline(deadline)?;
    if source.len() > remaining.min(limits.max_total_asset_bytes) {
        return Err(overflow(
            remaining.min(limits.max_total_asset_bytes),
            source.len(),
        ));
    }
    let mut doc = Document::load_mem(source)
        .map_err(|e| Error::Pdf(format!("cannot create layout preview: {e}")))?;
    if doc.is_encrypted() {
        return Err(Error::Pdf("encrypted PDFs are unsupported".into()));
    }
    let page_ids = doc.get_pages();
    let mut overlay_remaining = remaining.min(limits.max_total_asset_bytes);
    for page in pages {
        check_deadline(deadline)?;
        let id = *page_ids
            .get(&((page.page_index + 1) as u32))
            .ok_or_else(|| {
                Error::Pdf(format!(
                    "preview page {} is outside the PDF",
                    page.page_index
                ))
            })?;
        append_page(&mut doc, id, page, &mut overlay_remaining, deadline)?;
    }
    let selected: HashSet<u32> = pages
        .iter()
        .map(|page| page.page_index as u32 + 1)
        .collect();
    let removed: Vec<u32> = page_ids
        .keys()
        .copied()
        .filter(|page| !selected.contains(page))
        .collect();
    doc.delete_pages(&removed);
    // delete_pages updates the page tree but retains unrelated indirect streams.
    // Pruning prevents a selected-page preview from serializing hidden source content.
    doc.prune_objects();
    check_deadline(deadline)?;
    let mut out = CappedWriter::new(remaining.min(limits.max_total_asset_bytes));
    doc.save_to(&mut out)
        .map_err(|e| limit_or_pdf(e, out.limit, out.actual()))?;
    let data = out.into_inner();
    Ok(Asset {
        kind: AssetKind::Other(PREVIEW_KIND.into()),
        relative_path: PathBuf::from(format!("{stem}_layout.pdf")),
        media_type: "application/pdf".into(),
        md5: format!("{:x}", md5::compute(&data)),
        data: Bytes::from(data),
    })
}

pub(in crate::preview) fn check_deadline(deadline: Option<std::time::Instant>) -> Result<()> {
    if deadline.is_some_and(|deadline| std::time::Instant::now() >= deadline) {
        Err(Error::Timeout {
            operation: "official PDF",
        })
    } else {
        Ok(())
    }
}

fn safe_stem(s: &str) -> bool {
    !s.is_empty() && !s.contains(['/', '\\', '\0']) && s != "." && s != ".."
}
