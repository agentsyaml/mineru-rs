mod parse;
mod preview;
mod render;
#[cfg(test)]
mod test_hook;
#[cfg(test)]
mod tests;

pub(crate) use parse::{ParsedPdf, page_count, parse_document, read_input};
#[cfg(test)]
pub(crate) use preview::page_stream_for_preview_test;
pub(crate) use preview::{SelectedPreview, extract_selected_pages_for_preview};
pub(crate) use render::{RenderedPage, page_image_bytes, render_window_for_task_tolerant};
#[cfg(test)]
pub(crate) use render::{render_page, render_page_safe};
#[cfg(test)]
pub(crate) use test_hook::{PageRenderTestHook, scope_page_render_test_hook};
