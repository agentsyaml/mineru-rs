use crate::document_limits::GIB;
use crate::{VlmError, VlmResult};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct OfficialPdfOptions {
    pub start_page: usize,
    pub end_page: Option<usize>,
    pub formula_enable: bool,
    pub table_enable: bool,
    pub image_analysis: bool,
    pub render_workers: usize,
    pub processing_window_size: usize,
    pub render_timeout: Duration,
    pub max_pdf_bytes: usize,
    pub max_pages: usize,
    pub max_page_pixels: u64,
    pub max_rendered_image_bytes: usize,
    pub max_in_flight_image_bytes: usize,
    pub max_raw_output_bytes: usize,
    pub max_layout_blocks_per_page: usize,
    pub max_semantic_requests_per_page: usize,
    pub max_requests_per_batch: usize,
    pub max_encoded_request_bytes: usize,
    pub max_encoded_batch_bytes: usize,
    pub max_encoded_document_bytes: usize,
    pub max_total_asset_bytes: usize,
    pub max_staged_text_bytes: usize,
    pub total_deadline: Duration,
}
impl Default for OfficialPdfOptions {
    fn default() -> Self {
        Self {
            start_page: 0,
            end_page: None,
            formula_enable: true,
            table_enable: true,
            image_analysis: true,
            render_workers: std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(8)
                .min(8),
            processing_window_size: 64,
            render_timeout: Duration::from_secs(300),
            max_pdf_bytes: GIB as usize,
            max_pages: 10_000,
            max_page_pixels: 100_000_000,
            max_rendered_image_bytes: 64 * 1024 * 1024,
            max_in_flight_image_bytes: 512 * 1024 * 1024,
            max_raw_output_bytes: 128 * 1024 * 1024,
            max_layout_blocks_per_page: 256,
            max_semantic_requests_per_page: 128,
            max_requests_per_batch: 64,
            max_encoded_request_bytes: 16 * 1024 * 1024,
            max_encoded_batch_bytes: 64 * 1024 * 1024,
            max_encoded_document_bytes: 1024 * 1024 * 1024,
            max_total_asset_bytes: GIB as usize,
            max_staged_text_bytes: 256 * 1024 * 1024,
            total_deadline: Duration::from_secs(24 * 60 * 60),
        }
    }
}
impl OfficialPdfOptions {
    pub fn validate(&self) -> VlmResult<()> {
        if self.end_page.is_some_and(|end| {
            self.start_page > end
                || end
                    .checked_sub(self.start_page)
                    .and_then(|count| count.checked_add(1))
                    .is_none_or(|count| count > self.max_pages)
        }) || self.render_workers == 0
            || self.processing_window_size == 0
            || self.render_timeout.is_zero()
            || self.max_pdf_bytes == 0
            || self.max_pages == 0
            || self.max_page_pixels == 0
            || self.max_rendered_image_bytes == 0
            || self.max_in_flight_image_bytes == 0
            || self.max_raw_output_bytes == 0
            || self.max_layout_blocks_per_page == 0
            || self.max_semantic_requests_per_page == 0
            || self.max_requests_per_batch == 0
            || self.max_encoded_request_bytes == 0
            || self.max_encoded_batch_bytes == 0
            || self.max_encoded_document_bytes == 0
            || self.max_total_asset_bytes == 0
            || self.max_staged_text_bytes == 0
            || self.total_deadline.is_zero()
        {
            return Err(VlmError::InvalidConfig(
                "invalid official PDF options".into(),
            ));
        }
        Ok(())
    }
}
