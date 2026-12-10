//! Bounded, path-free conversion of declared document bytes into a PDF.

mod imaging;
mod kind;
#[cfg(feature = "legacy-office")]
mod legacy;
mod prepare;
mod raster;
#[cfg(test)]
mod tests;

pub(crate) use imaging::preflight_image;
pub use kind::DocumentKind;
#[cfg(feature = "legacy-office")]
pub(crate) use legacy::prepare_legacy_with_warning;
pub(crate) use prepare::prepare_with_warning_and_ooxml;
pub use prepare::{PreparedPdf, prepare, prepare_with_warning};
pub use raster::RasterWorkers;
