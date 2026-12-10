//! Official PDF route: windowed render/VLM pipeline with staged output publication.

mod concurrency;
mod deadline;
mod error;
mod limits;
mod plan;
mod render;
mod request;
mod run;
mod staging;
#[cfg(test)]
mod tests;

pub(crate) use concurrency::OfficialPageConcurrency;
#[cfg(test)]
pub(crate) use concurrency::effective_page_concurrency;
pub(crate) use limits::{CleanupWarningCallback, route_limits};
pub(crate) use request::{OfficialParseRequest, OfficialRouteSource, parse_and_write};
