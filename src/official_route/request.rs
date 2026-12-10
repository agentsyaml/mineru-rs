use super::{
    concurrency::OfficialPageConcurrency, limits::CleanupWarningCallback, run::parse_and_write_to,
};
use crate::{
    MinerUVlmClient, OfficialOutputManifest, OfficialPdfOptions, PdfInput, ProgressCallback,
    VlmResult, official_output::OfficialOutputTarget,
};
use std::path::Path;

/// Everything the official route needs for one document. This is the single entry point;
/// the previous per-callback/concurrency wrapper chain collapsed into callers filling the
/// optional fields explicitly.
pub(crate) struct OfficialParseRequest<'a> {
    pub client: &'a MinerUVlmClient,
    pub options: OfficialPdfOptions,
    pub root: &'a Path,
    pub stem: &'a str,
    pub source: OfficialRouteSource,
    pub events: Option<ProgressCallback>,
    pub cleanup_warning: Option<CleanupWarningCallback>,
    /// Document-limit totals; defaults to `OfficialDocumentTotals::from_options(&options)`.
    pub totals: Option<crate::document_limits::OfficialDocumentTotals>,
    /// Page admission semaphore; defaults to the client's configured page concurrency.
    pub page_concurrency: Option<OfficialPageConcurrency>,
}

pub(crate) enum OfficialRouteSource {
    /// Direct document bytes staged into the VLM output tree.
    Pdf(PdfInput),
    /// Direct document bytes staged into the office output tree.
    Office(PdfInput),
    /// An already-prepared document; target and origin derive from its kind and its
    /// page range is suppressed when the kind cannot express one.
    Prepared(crate::input_prepare::PreparedPdf),
}

pub(crate) async fn parse_and_write(
    request: OfficialParseRequest<'_>,
) -> VlmResult<OfficialOutputManifest> {
    let OfficialParseRequest {
        client,
        mut options,
        root,
        stem,
        source,
        events,
        cleanup_warning,
        totals,
        page_concurrency,
    } = request;
    let (input, target, origin) = match source {
        OfficialRouteSource::Pdf(input) => (input, OfficialOutputTarget::Vlm, None),
        OfficialRouteSource::Office(input) => (input, OfficialOutputTarget::Office, None),
        OfficialRouteSource::Prepared(prepared) => {
            if !prepared.kind.supports_page_range() {
                options.start_page = 0;
                options.end_page = None;
            }
            let target = if prepared.kind.is_office() {
                OfficialOutputTarget::Office
            } else {
                OfficialOutputTarget::Vlm
            };
            (
                PdfInput::Bytes(prepared.bytes),
                target,
                Some((prepared.original, prepared.kind.suffix())),
            )
        }
    };
    let totals = totals
        .unwrap_or_else(|| crate::document_limits::OfficialDocumentTotals::from_options(&options));
    let page_concurrency = page_concurrency.unwrap_or_else(|| client.official_page_concurrency());
    parse_and_write_to(
        client,
        input,
        options,
        root,
        stem,
        target,
        origin,
        events,
        cleanup_warning,
        totals,
        page_concurrency,
    )
    .await
}
