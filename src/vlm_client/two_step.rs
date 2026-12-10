use crate::*;
use futures_util::future::try_join_all;

use super::common::priority_for;

impl MinerUVlmClient {
    pub async fn two_step_extract(
        &self,
        i: VlmImageInput,
        p: VlmPriority,
        q: Vec<String>,
        image_analysis: Option<bool>,
    ) -> VlmResult<VlmExtractResult> {
        let i = self.admit_semantic_image(i).await?;
        let semaphore = self.default_batch_semaphore();
        let layout = self
            .layout_admitted_raw(i.clone(), p, semaphore.clone())
            .await?;
        let mut out = self
            .extract_admitted(i, layout.blocks, p, &q, image_analysis, semaphore)
            .await?;
        out.layout_completion = layout.layout_completion;
        Ok(out)
    }
    pub async fn aio_two_step_extract(
        &self,
        i: VlmImageInput,
        p: VlmPriority,
        sem: VlmSemaphore,
        q: Vec<String>,
        image_analysis: Option<bool>,
    ) -> VlmResult<VlmExtractResult> {
        let i = self.admit_semantic_image(i).await?;
        let sem = sem.or_else(|| self.default_batch_semaphore());
        let layout = self.layout_admitted_raw(i.clone(), p, sem.clone()).await?;
        let mut out = self
            .extract_admitted(i, layout.blocks, p, &q, image_analysis, sem)
            .await?;
        out.layout_completion = layout.layout_completion;
        Ok(out)
    }
    pub async fn concurrent_two_step_extract(
        &self,
        i: Vec<VlmImageInput>,
        p: VlmBatchPriority,
        q: Vec<String>,
        image_analysis: Option<bool>,
    ) -> VlmResult<Vec<VlmExtractResult>> {
        self.aio_concurrent_two_step_extract(
            i,
            p,
            q,
            self.default_batch_semaphore(),
            image_analysis,
        )
        .await
    }
    pub async fn aio_concurrent_two_step_extract(
        &self,
        i: Vec<VlmImageInput>,
        p: VlmBatchPriority,
        q: Vec<String>,
        sem: VlmSemaphore,
        image_analysis: Option<bool>,
    ) -> VlmResult<Vec<VlmExtractResult>> {
        let sem = sem.or_else(|| self.default_batch_semaphore());
        let ps = priority_for(i.len(), p, self.preprocessor.config.incremental_priority)?;
        try_join_all(i.into_iter().zip(ps).map(|(image, priority)| {
            self.aio_two_step_extract(image, priority, sem.clone(), q.clone(), image_analysis)
        }))
        .await
    }
    pub async fn stepping_two_step_extract(
        &self,
        i: Vec<VlmImageInput>,
        p: VlmBatchPriority,
        q: Vec<String>,
        image_analysis: Option<bool>,
    ) -> VlmResult<Vec<VlmExtractResult>> {
        self.aio_stepping_two_step_extract(i, p, q, self.default_batch_semaphore(), image_analysis)
            .await
    }
    pub async fn aio_stepping_two_step_extract(
        &self,
        i: Vec<VlmImageInput>,
        p: VlmBatchPriority,
        q: Vec<String>,
        sem: VlmSemaphore,
        image_analysis: Option<bool>,
    ) -> VlmResult<Vec<VlmExtractResult>> {
        let sem = sem.or_else(|| self.default_batch_semaphore());
        let priorities = priority_for(i.len(), p, self.preprocessor.config.incremental_priority)?;
        let mut admitted = Vec::with_capacity(i.len());
        for image in i {
            admitted.push(self.admit_semantic_image(image).await?);
        }
        let layouts = try_join_all(
            admitted
                .iter()
                .cloned()
                .zip(priorities.iter().copied())
                .map(|(image, priority)| self.layout_admitted_raw(image, priority, sem.clone())),
        )
        .await?;
        let completions: Vec<_> = layouts
            .iter()
            .map(|layout| layout.layout_completion.clone())
            .collect();
        let pages = layouts.into_iter().map(|layout| layout.blocks).collect();
        let mut extracted = self
            .batch_extract_flat_inner(admitted, pages, priorities, &q, image_analysis, sem, true)
            .await?;
        for (result, completion) in extracted.iter_mut().zip(completions) {
            result.layout_completion = completion;
        }
        Ok(extracted)
    }
    pub async fn batch_two_step_extract(
        &self,
        images: Vec<VlmImageInput>,
        p: VlmBatchPriority,
        q: Vec<String>,
        image_analysis: Option<bool>,
    ) -> VlmResult<Vec<VlmExtractResult>> {
        self.concurrent_two_step_extract(images, p, q, image_analysis)
            .await
    }
    pub async fn extract_with_layout(
        &self,
        i: VlmImageInput,
        blocks: Vec<VlmLayoutBlock>,
        p: VlmPriority,
        q: Vec<String>,
        image_analysis: Option<bool>,
    ) -> VlmResult<VlmExtractResult> {
        self.extract(
            i,
            blocks,
            p,
            &q,
            image_analysis,
            self.default_batch_semaphore(),
        )
        .await
    }
}
