use crate::{Error, Limits, PdfInput, Result};
use bytes::Bytes;
use hayro::hayro_syntax::{
    Pdf,
    object::{Dict as HayroDict, Number, Object as HayroObject, ObjectIdentifier},
};
use lopdf::Document as LoPdf;
use std::{collections::HashSet, fs::File, io::Read, sync::Arc};

const LOPDF_ENCRYPTED_WITHOUT_PASSWORD: &str = "PDF is encrypted and requires a password. Use Document::load_metadata_with_password() instead.";

/// Owns the source data required by Hayro as well as its single parsed view.
pub(crate) struct ParsedPdf {
    pub(super) _bytes: Arc<Bytes>,
    pub(super) pdf: Pdf,
    // lopdf's page tree is authoritative: Hayro may omit blank leaf pages.
    source_pages: usize,
}

pub(crate) fn read_input(input: PdfInput, limits: &Limits) -> Result<Bytes> {
    let bytes = match input {
        PdfInput::Path(path) => Bytes::from(read_file_capped(path, limits.max_pdf_bytes)?),
        PdfInput::Bytes(bytes) => {
            check_limit("pdf bytes", limits.max_pdf_bytes as u64, bytes.len() as u64)?;
            bytes
        }
    };
    check_limit("pdf bytes", limits.max_pdf_bytes as u64, bytes.len() as u64)?;
    Ok(bytes)
}

fn read_file_capped(path: std::path::PathBuf, cap: usize) -> Result<Vec<u8>> {
    let metadata = std::fs::metadata(&path)?;
    check_limit("pdf bytes", cap as u64, metadata.len())?;
    let mut file = File::open(path)?;
    let mut bytes = Vec::new();
    file.by_ref().take(cap as u64 + 1).read_to_end(&mut bytes)?;
    check_limit("pdf bytes", cap as u64, bytes.len() as u64)?;
    Ok(bytes)
}

pub(crate) fn parse_document(bytes: impl Into<Bytes>, limits: &Limits) -> Result<Arc<ParsedPdf>> {
    let bytes = Arc::new(bytes.into());
    let metadata = LoPdf::load_metadata_mem(bytes.as_ref().as_ref()).map_err(|e| match e {
        lopdf::Error::InvalidPassword
        | lopdf::Error::Decryption(_)
        | lopdf::Error::Unimplemented(LOPDF_ENCRYPTED_WITHOUT_PASSWORD) => {
            Error::Pdf("encrypted PDFs are unsupported".into())
        }
        _ => Error::Pdf(format!("unsupported or invalid PDF: {e}")),
    })?;
    let source_pages = metadata.page_count as usize;
    check_limit("pages", limits.max_pages as u64, source_pages as u64)?;
    let data: Arc<dyn AsRef<[u8]> + Send + Sync> = bytes.clone();
    let pdf = Pdf::new(data).map_err(|e| match e {
        hayro::hayro_syntax::LoadPdfError::Decryption(_) => {
            Error::Pdf("encrypted PDFs are unsupported".into())
        }
        _ => Error::Pdf(format!("unsupported or invalid PDF: {e:?}")),
    })?;
    // Do not reindex a document if the renderer skipped a valid page.  Rendering a
    // synthetic page is only safe once Hayro exposes source page identities.
    if pdf.pages().len() != source_pages {
        return Err(Error::Pdf(format!(
            "renderer/source page mapping mismatch (Hayro {}, source {source_pages})",
            pdf.pages().len()
        )));
    }
    Ok(Arc::new(ParsedPdf {
        _bytes: bytes,
        pdf,
        source_pages,
    }))
}

pub(crate) fn page_count(document: &ParsedPdf) -> usize {
    document.source_pages
}

pub(super) fn inherited_user_unit(
    page: &hayro::hayro_syntax::page::Page<'_>,
) -> Result<Option<f32>> {
    let mut dict = page.raw().clone();
    let mut seen = HashSet::<ObjectIdentifier>::new();
    loop {
        if let Some(id) = dict.obj_id()
            && !seen.insert(id)
        {
            return Err(Error::Pdf("cyclic page parent".into()));
        }
        if dict.contains_key(b"UserUnit".as_slice()) {
            let value = dict
                .get::<Number>(b"UserUnit".as_slice())
                .ok_or_else(|| Error::Pdf("invalid UserUnit".into()))?
                .as_f32();
            if !value.is_finite() || value <= 0.0 {
                return Err(Error::Pdf("invalid UserUnit".into()));
            }
            return Ok(Some(value));
        }
        let parent_ref = dict
            .get_ref(b"Parent".as_slice())
            .map(ObjectIdentifier::from);
        let parent = parent_ref
            .and_then(|id| page.xref().get::<HayroDict<'_>>(id))
            .or_else(|| dict.get::<HayroDict<'_>>(b"Parent".as_slice()));
        let Some(parent) = parent else {
            return Ok(None);
        };
        if parent.obj_id().is_none()
            && let Some(id) = parent_ref
            && !seen.insert(id)
        {
            return Err(Error::Pdf("cyclic page parent".into()));
        }
        dict = parent;
    }
}

pub(super) fn validate_page_contents(page: &hayro::hayro_syntax::page::Page<'_>) -> Result<()> {
    let dict = page.raw();
    if !dict.contains_key(b"Contents".as_slice()) {
        return Ok(());
    }
    match dict.get::<HayroObject<'_>>(b"Contents".as_slice()) {
        Some(HayroObject::Stream(_)) => Ok(()),
        Some(HayroObject::Array(streams)) => {
            if streams
                .iter::<HayroObject<'_>>()
                .all(|stream| matches!(stream, HayroObject::Stream(_)))
            {
                Ok(())
            } else {
                Err(Error::Pdf(
                    "page Contents array contains a non-stream".into(),
                ))
            }
        }
        _ => Err(Error::Pdf(
            "page Contents must be a stream or stream array".into(),
        )),
    }
}

fn check_limit(resource: &'static str, limit: u64, actual: u64) -> Result<()> {
    if actual > limit {
        Err(Error::LimitExceeded {
            resource,
            limit,
            actual,
        })
    } else {
        Ok(())
    }
}
