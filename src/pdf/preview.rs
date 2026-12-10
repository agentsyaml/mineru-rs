use crate::{Error, Result};
use hayro_write::ExtractionQuery;
use pdf_writer::Ref;

use super::parse::{ParsedPdf, inherited_user_unit, validate_page_contents};

pub(crate) struct SelectedPreview {
    pub(crate) bytes: Vec<u8>,
    pub(crate) page_indices: Vec<usize>,
    pub(crate) user_units: Vec<Option<f32>>,
}

pub(crate) fn extract_selected_pages_for_preview(
    document: &ParsedPdf,
    page_indices: &[usize],
) -> Result<SelectedPreview> {
    let user_units = page_indices
        .iter()
        .map(|index| {
            let page =
                document.pdf.pages().get(*index).ok_or_else(|| {
                    Error::Pdf(format!("preview page {index} is outside the PDF"))
                })?;
            validate_page_contents(page)?;
            inherited_user_unit(page)
        })
        .collect::<Result<Vec<_>>>()?;
    let count = i32::try_from(page_indices.len())
        .map_err(|_| Error::Pdf("selected PDF page count is too large".into()))?;
    let mut output = pdf_writer::Pdf::new();
    let mut next_ref = Ref::new(1);
    let catalog_id = next_ref.bump();
    let queries = page_indices
        .iter()
        .copied()
        .map(ExtractionQuery::new_page)
        .collect::<Vec<_>>();
    let extracted = hayro_write::extract(&document.pdf, Box::new(|| next_ref.bump()), &queries)
        .map_err(|error| Error::Pdf(format!("cannot extract selected PDF: {error:?}")))?;
    if extracted.root_refs.len() != page_indices.len() {
        return Err(Error::Pdf(
            "selected PDF extraction root count mismatch".into(),
        ));
    }
    let roots = extracted
        .root_refs
        .into_iter()
        .map(|root| {
            root.map_err(|error| Error::Pdf(format!("cannot extract selected PDF: {error:?}")))
        })
        .collect::<Result<Vec<_>>>()?;
    output
        .catalog(catalog_id)
        .pages(extracted.page_tree_parent_ref);
    output
        .pages(extracted.page_tree_parent_ref)
        .kids(roots)
        .count(count);
    output.extend(&extracted.chunk);
    Ok(SelectedPreview {
        bytes: output.finish(),
        page_indices: page_indices.to_vec(),
        user_units,
    })
}

#[cfg(test)]
pub(crate) fn page_stream_for_preview_test(document: &ParsedPdf, index: usize) -> Result<&[u8]> {
    let page = document
        .pdf
        .pages()
        .get(index)
        .ok_or_else(|| Error::Pdf(format!("page {index} is outside the PDF")))?;
    Ok(page.page_stream().unwrap_or(b""))
}
