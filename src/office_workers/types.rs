#[derive(Debug, thiserror::Error)]
#[doc(hidden)]
pub enum OfficeConvertError {
    #[error("office conversion is unavailable")]
    Unavailable,
    #[error("office conversion is shutting down")]
    Draining,
    #[error("office conversion failed: {0}")]
    Failed(String),
}

/// Output contract of a conversion: PDF mode validates the `%PDF-` signature plus lopdf
/// structure (OOXML family); legacy PDF mode uses the same contract but asks the helper for its
/// best-effort AnyDoc-to-text-PDF fallback; Markdown modes validate non-empty UTF-8 text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ConvertMode {
    Pdf,
    LegacyPdf,
    Markdown,
    NativePdf {
        max_pages: usize,
        max_output_bytes: usize,
    },
}
