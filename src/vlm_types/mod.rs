mod blocks;
mod lease;
mod model;
mod options;
mod request;
#[cfg(test)]
mod tests;

pub use blocks::{VlmExtractResult, VlmLayoutBlock, VlmPreparedExtraction, VlmPreparedLayout};
pub(crate) use lease::TaskWorkLease;
pub use lease::{
    VlmBatchCompletionStream, VlmBatchPriority, VlmPriority, VlmSemaphore, VlmSseStream,
};
pub use model::{ModelBlock, ModelOutput, OfficialOutputManifest, sanitize_stem};
pub(crate) use model::{is_safe_stem_char, model_output_wire};
pub use options::OfficialPdfOptions;
pub use request::{VlmCompletion, VlmEncodedImage, VlmImageInput, VlmRequest};
