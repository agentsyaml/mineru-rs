//! MinerU VLM chat client: preprocessing, transport facade, and the official page pipelines.

use crate::{ConcurrencyModel, TaskWorkLease, VlmHttpConfig};
use std::sync::Arc;
use tokio::sync::Semaphore;

mod backend;
mod common;
mod connect;
mod content;
mod extract_batch;
mod layout;
mod official_route;
mod official_window;
mod page;
mod preprocess;
mod preprocess_semantic;
mod two_phase;
mod two_step;

#[cfg(test)]
mod tests;

use backend::VlmBackend;
pub use preprocess::MinerUVlmPreprocessor;

#[derive(Clone)]
pub struct MinerUVlmClient {
    backend: VlmBackend,
    image_config: Arc<VlmHttpConfig>,
    max_decoded_pixels: u64,
    task_work_lease: TaskWorkLease,
    preprocessor: MinerUVlmPreprocessor,
    layout_semaphore: Arc<Semaphore>,
    official_page_semaphore: Arc<Semaphore>,
    /// Request-level concurrency model selected by `MINERU_OFFICIAL_CONCURRENCY_MODEL`.
    /// `Classic` runs the single-slot pipeline; `TwoPhase` runs encode-all then request-all.
    concurrency_model: ConcurrencyModel,
    /// Global CPU cap for parallel semantic-candidate encoding (two-phase model).
    encode_cpu_semaphore: Arc<Semaphore>,
    /// Chunk size for the two-phase encode-all stage: equals the encode CPU semaphore's
    /// capacity so one chunk's encoders run fully in parallel without internal queueing.
    encode_cpu_parallelism: usize,
    #[cfg(test)]
    semantic_scheduler_hook: Option<SemanticSchedulerHook>,
}
#[cfg(test)]
#[derive(Clone)]
struct SemanticSchedulerHook {
    before_encode: Arc<dyn Fn(usize) + Send + Sync>,
    after_encode: Arc<dyn Fn(usize) + Send + Sync>,
    state: Arc<dyn Fn(usize, usize, usize) + Send + Sync>,
    completed: Arc<dyn Fn(usize) + Send + Sync>,
}
#[cfg(test)]
impl std::fmt::Debug for SemanticSchedulerHook {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SemanticSchedulerHook")
    }
}
impl std::fmt::Debug for MinerUVlmClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MinerUVlmClient")
            .field("backend", &self.backend)
            .field("preprocessor", &self.preprocessor)
            .finish_non_exhaustive()
    }
}
