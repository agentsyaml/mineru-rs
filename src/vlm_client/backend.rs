use crate::vlm_http::ByteBudget;
use crate::*;
use std::sync::Arc;

// Finite compatibility default for the client-created official page semaphore. This is a
// default, not a clamp: commands pass their own resolved `OfficialPageConcurrency`, and
// `MINERU_OFFICIAL_PAGE_CONCURRENCY`/`--page-concurrency` accept any positive value. The page
// semaphore bounds only how many page pipelines run at once; HTTP admission is the request-level
// `layout_semaphore`'s job.
pub(super) const OFFICIAL_PAGE_CONCURRENCY: usize = 64;

#[derive(Debug, Clone)]
pub(super) enum VlmBackend {
    Http(VlmHttpClient),
}

impl VlmBackend {
    pub(super) async fn predict_official_budgeted(
        &self,
        request: VlmRequest,
        cap: usize,
        budget: Option<Arc<ByteBudget>>,
        deadline: tokio::time::Instant,
        stage: &'static str,
    ) -> VlmResult<(String, usize, Vec<String>)> {
        let Self::Http(client) = self;
        client
            .predict_official_budgeted_with_stage(request, cap, budget, deadline, stage)
            .await
    }

    pub(super) async fn aio_batch_predict(
        &self,
        requests: Vec<VlmRequest>,
        semaphore: VlmSemaphore,
    ) -> VlmResult<Vec<String>> {
        let Self::Http(client) = self;
        client.aio_batch_predict(requests, semaphore).await
    }
}
