use crate::vlm_http::ByteBudget;
use crate::*;
use futures_util::future::try_join_all;
use image::RgbImage;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Semaphore;

impl MinerUVlmClient {
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn official_two_step_snapshot_window(
        &self,
        images: Vec<Arc<RgbImage>>,
        image_analysis: bool,
        formula_enable: bool,
        table_enable: bool,
        max_layout_blocks: usize,
        max_semantic_requests: usize,
        max_requests_per_batch: usize,
        max_encoded_request_bytes: usize,
        max_encoded_batch_bytes: usize,
        remaining_encoded_document_bytes: usize,
        remaining_raw_reply_bytes: usize,
        deadline: Instant,
    ) -> VlmResult<
        Vec<(
            Vec<ModelBlock>,
            Vec<VlmLayoutBlock>,
            usize,
            usize,
            Vec<String>,
        )>,
    > {
        self.official_two_step_snapshot_window_with_budgets(
            images,
            image_analysis,
            formula_enable,
            table_enable,
            max_layout_blocks,
            max_semantic_requests,
            max_requests_per_batch,
            max_encoded_request_bytes,
            max_encoded_batch_bytes,
            Arc::new(ByteBudget::new(remaining_encoded_document_bytes as u64)),
            Arc::new(ByteBudget::new(remaining_raw_reply_bytes as u64)),
            deadline,
        )
        .await
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn official_two_step_snapshot_window_with_budgets(
        &self,
        images: Vec<Arc<RgbImage>>,
        image_analysis: bool,
        formula_enable: bool,
        table_enable: bool,
        max_layout_blocks: usize,
        max_semantic_requests: usize,
        max_requests_per_batch: usize,
        max_encoded_request_bytes: usize,
        max_encoded_batch_bytes: usize,
        encoded_budget: Arc<ByteBudget>,
        raw_budget: Arc<ByteBudget>,
        deadline: Instant,
    ) -> VlmResult<
        Vec<(
            Vec<ModelBlock>,
            Vec<VlmLayoutBlock>,
            usize,
            usize,
            Vec<String>,
        )>,
    > {
        self.official_two_step_snapshot_window_with_budgets_and_page_semaphore(
            images,
            image_analysis,
            formula_enable,
            table_enable,
            max_layout_blocks,
            max_semantic_requests,
            max_requests_per_batch,
            max_encoded_request_bytes,
            max_encoded_batch_bytes,
            encoded_budget,
            raw_budget,
            deadline,
            self.official_page_semaphore.clone(),
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn official_two_step_snapshot_window_with_budgets_and_page_semaphore(
        &self,
        images: Vec<Arc<RgbImage>>,
        image_analysis: bool,
        formula_enable: bool,
        table_enable: bool,
        max_layout_blocks: usize,
        max_semantic_requests: usize,
        max_requests_per_batch: usize,
        max_encoded_request_bytes: usize,
        max_encoded_batch_bytes: usize,
        encoded_budget: Arc<ByteBudget>,
        raw_budget: Arc<ByteBudget>,
        deadline: Instant,
        page_semaphore: Arc<Semaphore>,
    ) -> VlmResult<
        Vec<(
            Vec<ModelBlock>,
            Vec<VlmLayoutBlock>,
            usize,
            usize,
            Vec<String>,
        )>,
    > {
        // Document-wide resident-encoded-bytes ledger for the two-phase model: a defensive
        // invariant sentinel, not a binding control. Each page's encode-all stage holds up to
        // `max_encoded_batch_bytes` of encoded images while its request-all stage drains, every
        // page in this window charges the ledger once, so the cumulative bound is the batch cap
        // times the window's page count and it can only trip on broken accounting. Classic pages
        // receive the same Arc but never charge it, so the classic path is unchanged.
        let image_count = images.len().max(1);
        let resident_encoded_budget = Arc::new(ByteBudget::new(
            (max_encoded_batch_bytes as u64).saturating_mul(image_count as u64),
        ));
        try_join_all(images.into_iter().map(|image| {
            self.official_two_step_snapshot_page_core(
                image,
                image_analysis,
                formula_enable,
                table_enable,
                max_layout_blocks,
                max_semantic_requests,
                max_requests_per_batch,
                max_encoded_request_bytes,
                max_encoded_batch_bytes,
                raw_budget.clone(),
                encoded_budget.clone(),
                resident_encoded_budget.clone(),
                deadline,
                page_semaphore.clone(),
            )
        }))
        .await
    }
}
