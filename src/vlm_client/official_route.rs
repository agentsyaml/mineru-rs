use crate::*;
use std::time::Instant;

impl MinerUVlmClient {
    pub async fn parse_and_write_official_pdf(
        &self,
        input: PdfInput,
        options: OfficialPdfOptions,
        output_root: &std::path::Path,
        stem: &str,
    ) -> VlmResult<OfficialOutputManifest> {
        crate::official_route::parse_and_write(crate::official_route::OfficialParseRequest {
            client: self,
            options,
            root: output_root,
            stem,
            source: crate::official_route::OfficialRouteSource::Pdf(input),
            events: None,
            cleanup_warning: None,
            totals: None,
            page_concurrency: None,
        })
        .await
    }
    pub async fn parse_and_write_official_office_pdf(
        &self,
        input: PdfInput,
        options: OfficialPdfOptions,
        output_root: &std::path::Path,
        stem: &str,
    ) -> VlmResult<OfficialOutputManifest> {
        crate::official_route::parse_and_write(crate::official_route::OfficialParseRequest {
            client: self,
            options,
            root: output_root,
            stem,
            source: crate::official_route::OfficialRouteSource::Office(input),
            events: None,
            cleanup_warning: None,
            totals: None,
            page_concurrency: None,
        })
        .await
    }
    #[doc(hidden)]
    pub async fn parse_and_write_prepared_pdf(
        &self,
        prepared: crate::input_prepare::PreparedPdf,
        options: OfficialPdfOptions,
        output_root: &std::path::Path,
        stem: &str,
    ) -> VlmResult<OfficialOutputManifest> {
        self.parse_and_write_prepared_pdf_with_events(prepared, options, output_root, stem, None)
            .await
    }
    #[doc(hidden)]
    pub async fn parse_and_write_prepared_pdf_with_events(
        &self,
        prepared: crate::input_prepare::PreparedPdf,
        options: OfficialPdfOptions,
        output_root: &std::path::Path,
        stem: &str,
        events: Option<ProgressCallback>,
    ) -> VlmResult<OfficialOutputManifest> {
        crate::official_route::parse_and_write(crate::official_route::OfficialParseRequest {
            client: self,
            options,
            root: output_root,
            stem,
            source: crate::official_route::OfficialRouteSource::Prepared(prepared),
            events,
            cleanup_warning: None,
            totals: None,
            page_concurrency: None,
        })
        .await
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn parse_and_write_prepared_pdf_with_totals_and_page_concurrency(
        &self,
        prepared: crate::input_prepare::PreparedPdf,
        options: OfficialPdfOptions,
        output_root: &std::path::Path,
        stem: &str,
        events: Option<ProgressCallback>,
        cleanup_warning: Option<crate::official_route::CleanupWarningCallback>,
        totals: crate::document_limits::OfficialDocumentTotals,
        page_concurrency: crate::official_route::OfficialPageConcurrency,
    ) -> VlmResult<OfficialOutputManifest> {
        crate::official_route::parse_and_write(crate::official_route::OfficialParseRequest {
            client: self,
            options,
            root: output_root,
            stem,
            source: crate::official_route::OfficialRouteSource::Prepared(prepared),
            events,
            cleanup_warning,
            totals: Some(totals),
            page_concurrency: Some(page_concurrency),
        })
        .await
    }
    /// Official-route seam: this deliberately snapshots replies before the shared
    /// cleaner mutates them.  It is crate-private so public two-step semantics stay
    /// unchanged.
    pub(super) async fn official_blocking<T: Send + 'static>(
        &self,
        deadline: Instant,
        job: impl FnOnce() -> VlmResult<T> + Send + 'static,
    ) -> VlmResult<T> {
        let deadline = tokio::time::Instant::from_std(deadline);
        if tokio::time::Instant::now() >= deadline {
            return Err(VlmError::Timeout {
                operation: "official PDF",
            });
        }
        tokio::time::timeout_at(
            deadline,
            tokio::task::spawn_blocking(self.task_work_lease().wrap(job)),
        )
        .await
        .map_err(|_| VlmError::Timeout {
            operation: "official PDF",
        })?
        .map_err(|_| VlmError::Transport {
            operation: "official PDF",
            message: "worker failed".into(),
        })?
    }
}
