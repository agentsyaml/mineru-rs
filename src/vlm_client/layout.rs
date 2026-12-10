use crate::*;
use futures_util::future::try_join_all;

use super::common::{from_vlm, priority_for, to_vlm};

impl MinerUVlmClient {
    async fn layout_raw(
        &self,
        image: VlmImageInput,
        priority: VlmPriority,
        semaphore: VlmSemaphore,
    ) -> VlmResult<VlmExtractResult> {
        let image = self.admit_semantic_image(image).await?;
        self.layout_admitted_raw(image, priority, semaphore).await
    }
    pub(super) async fn layout_admitted_raw(
        &self,
        image: VlmImageInput,
        priority: VlmPriority,
        semaphore: VlmSemaphore,
    ) -> VlmResult<VlmExtractResult> {
        let semaphore = semaphore.or_else(|| self.default_batch_semaphore());
        let image = if let Some(image) = self.decode_admitted_image(image).await? {
            let preprocessor = self.preprocessor.clone();
            let max_pixels = self.max_decoded_pixels;
            let prepared = self
                .image_blocking(move || preprocessor.prepare_for_layout_capped(image, max_pixels))
                .await?;
            VlmImageInput::Bytes {
                data: prepared.image.data,
                media_type: Some(prepared.image.media_type),
            }
        } else {
            VlmImageInput::None
        };
        let request = self.request(
            image,
            self.preprocessor.prompt_for("[layout]"),
            self.preprocessor.sampling_for("[layout]"),
            priority,
        );
        let text = self
            .backend
            .aio_batch_predict(vec![request], semaphore)
            .await?
            .pop()
            .unwrap_or_default();
        Ok(VlmExtractResult {
            blocks: self.preprocessor.parse_layout_output(&text)?,
            layout_completion: Some(VlmCompletion {
                text,
                finish_reason: "stop".into(),
                request_id: None,
            }),
        })
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn extract(
        &self,
        image: VlmImageInput,
        blocks: Vec<VlmLayoutBlock>,
        priority: VlmPriority,
        not_extract_list: &[String],
        image_analysis: Option<bool>,
        semaphore: VlmSemaphore,
    ) -> VlmResult<VlmExtractResult> {
        let image = self.admit_semantic_image(image).await?;
        self.extract_admitted(
            image,
            blocks,
            priority,
            not_extract_list,
            image_analysis,
            semaphore,
        )
        .await
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn extract_admitted(
        &self,
        image: VlmImageInput,
        mut blocks: Vec<VlmLayoutBlock>,
        priority: VlmPriority,
        not_extract_list: &[String],
        image_analysis: Option<bool>,
        semaphore: VlmSemaphore,
    ) -> VlmResult<VlmExtractResult> {
        let semaphore = semaphore.or_else(|| self.default_batch_semaphore());
        if let Some(decoded) = self.decode_admitted_image(image).await? {
            let preprocessor = self.preprocessor.clone();
            let prompts = not_extract_list.to_vec();
            let max_pixels = self.max_decoded_pixels;
            let (next_blocks, prepared) = self
                .image_blocking(move || {
                    let prepared = preprocessor.prepare_for_extract_limited(
                        &decoded,
                        &mut blocks,
                        &prompts,
                        image_analysis,
                        usize::MAX,
                        max_pixels,
                    )?;
                    Ok((blocks, prepared))
                })
                .await?;
            blocks = next_blocks;
            let requests = prepared
                .images
                .into_iter()
                .zip(prepared.prompts)
                .zip(prepared.sampling)
                .map(|((image, prompt), sampling)| {
                    self.request(
                        VlmImageInput::Bytes {
                            data: image.data,
                            media_type: Some(image.media_type),
                        },
                        prompt,
                        sampling,
                        priority,
                    )
                })
                .collect();
            let responses = self.backend.aio_batch_predict(requests, semaphore).await?;
            for (index, response) in prepared.block_indices.into_iter().zip(responses) {
                let mut native = from_vlm(blocks[index].clone());
                vlm_postprocess::clean_block(&mut native, response);
                blocks[index] = to_vlm(native);
            }
            return Ok(VlmExtractResult {
                blocks: self.preprocessor.post_process(blocks)?,
                layout_completion: None,
            });
        }
        Err(VlmError::InvalidImageInput(
            "semantic operations require a local image".into(),
        ))
    }
    pub async fn layout_detect(
        &self,
        i: VlmImageInput,
        p: VlmPriority,
    ) -> VlmResult<VlmExtractResult> {
        self.layout_raw(i, p, self.default_batch_semaphore()).await
    }
    pub async fn batch_layout_detect(
        &self,
        images: Vec<VlmImageInput>,
        p: VlmBatchPriority,
    ) -> VlmResult<Vec<VlmExtractResult>> {
        let ps = priority_for(
            images.len(),
            p,
            self.preprocessor.config.incremental_priority,
        )?;
        try_join_all(images.into_iter().zip(ps).map(|(image, priority)| {
            self.layout_raw(image, priority, Some(self.layout_semaphore.clone()))
        }))
        .await
    }
    pub async fn aio_layout_detect(
        &self,
        i: VlmImageInput,
        p: VlmPriority,
        sem: VlmSemaphore,
    ) -> VlmResult<VlmExtractResult> {
        self.layout_raw(i, p, sem.or_else(|| self.default_batch_semaphore()))
            .await
    }
    pub async fn aio_batch_layout_detect(
        &self,
        i: Vec<VlmImageInput>,
        p: VlmBatchPriority,
        sem: VlmSemaphore,
    ) -> VlmResult<Vec<VlmExtractResult>> {
        let sem = sem.or_else(|| self.default_batch_semaphore());
        let ps = priority_for(i.len(), p, self.preprocessor.config.incremental_priority)?;
        try_join_all(
            i.into_iter()
                .zip(ps)
                .map(|(image, priority)| self.layout_raw(image, priority, sem.clone())),
        )
        .await
    }
}
