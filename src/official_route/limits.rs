use crate::{Limits, OfficialPdfOptions};
use std::sync::Arc;

pub(crate) fn route_limits(options: &OfficialPdfOptions, response_cap: usize) -> Limits {
    Limits {
        max_pdf_bytes: options.max_pdf_bytes,
        max_total_asset_bytes: options.max_total_asset_bytes,
        max_pages: options.max_pages,
        max_page_pixels: options.max_page_pixels,
        max_response_bytes: response_cap,
        max_rendered_image_bytes: options.max_rendered_image_bytes,
        max_in_flight_image_bytes: options.max_in_flight_image_bytes,
        max_blocks_per_page: options.max_layout_blocks_per_page,
        ..Limits::default()
    }
}

pub(crate) type CleanupWarningCallback = Arc<dyn Fn() + Send + Sync + 'static>;
