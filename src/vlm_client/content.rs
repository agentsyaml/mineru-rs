use crate::*;
use futures_util::future::try_join_all;
use serde_json::Map;

use super::common::*;

impl MinerUVlmClient {
    async fn content_raw(
        &self,
        i: VlmImageInput,
        prompt: String,
        p: VlmPriority,
        semaphore: VlmSemaphore,
    ) -> VlmResult<Option<String>> {
        let semaphore = semaphore.or_else(|| self.default_batch_semaphore());
        if matches!(i, VlmImageInput::RemoteUrl(_)) {
            return Err(VlmError::InvalidImageInput(
                "semantic operations require a local image".into(),
            ));
        }
        let image = self.decode_local_image(i).await?.ok_or_else(|| {
            VlmError::InvalidImageInput("semantic operations require a local image".into())
        })?;
        let mut blocks = vec![VlmLayoutBlock {
            block_type: prompt,
            bbox: NormalizedBbox::new(0., 0., 1., 1.).unwrap(),
            angle: None,
            content: None,
            merge_prev: None,
            metadata: Map::new(),
        }];
        let preprocessor = self.preprocessor.clone();
        let max_pixels = self.max_decoded_pixels;
        let (next_blocks, prepared) = self
            .image_blocking(move || {
                let prepared = preprocessor.prepare_for_extract_limited(
                    &image,
                    &mut blocks,
                    &[],
                    None,
                    usize::MAX,
                    max_pixels,
                )?;
                Ok((blocks, prepared))
            })
            .await?;
        blocks = next_blocks;
        let Some((encoded, prompt, sampling, index)) = prepared
            .images
            .into_iter()
            .zip(prepared.prompts)
            .zip(prepared.sampling)
            .zip(prepared.block_indices)
            .next()
            .map(|(((a, b), c), d)| (a, b, c, d))
        else {
            return Ok(None);
        };
        let request = self.request(
            VlmImageInput::Bytes {
                data: encoded.data,
                media_type: Some(encoded.media_type),
            },
            prompt,
            sampling,
            p,
        );
        let text = self
            .backend
            .aio_batch_predict(vec![request], semaphore)
            .await?
            .pop()
            .unwrap_or_default();
        let mut native = from_vlm(blocks[index].clone());
        vlm_postprocess::clean_block(&mut native, text);
        Ok(self
            .preprocessor
            .post_process(vec![to_vlm(native)])?
            .into_iter()
            .next()
            .and_then(|block| block.content)
            .filter(|x| !x.trim().is_empty()))
    }
    pub async fn content_extract(
        &self,
        i: VlmImageInput,
        prompt: String,
        p: VlmPriority,
    ) -> VlmResult<Option<String>> {
        self.content_raw(i, prompt, p, self.default_batch_semaphore())
            .await
    }
    pub async fn batch_content_extract(
        &self,
        images: Vec<VlmImageInput>,
        prompts: Vec<String>,
        p: VlmBatchPriority,
    ) -> VlmResult<Vec<Option<String>>> {
        check_lengths(
            images.len(),
            prompts.len(),
            "content",
            "image/prompt length mismatch",
        )?;
        let ps = priority_for(
            images.len(),
            p,
            self.preprocessor.config.incremental_priority,
        )?;
        let semaphore = self.default_batch_semaphore();
        try_join_all(
            images
                .into_iter()
                .zip(prompts)
                .zip(ps)
                .map(|((image, prompt), priority)| {
                    self.content_raw(image, prompt, priority, semaphore.clone())
                }),
        )
        .await
    }
    pub async fn aio_content_extract(
        &self,
        i: VlmImageInput,
        q: String,
        p: VlmPriority,
        sem: VlmSemaphore,
    ) -> VlmResult<Option<String>> {
        self.content_raw(i, q, p, sem.or_else(|| self.default_batch_semaphore()))
            .await
    }
    pub async fn aio_batch_content_extract(
        &self,
        i: Vec<VlmImageInput>,
        q: Vec<String>,
        p: VlmBatchPriority,
        sem: VlmSemaphore,
    ) -> VlmResult<Vec<Option<String>>> {
        check_lengths(i.len(), q.len(), "content", "image/prompt length mismatch")?;
        let sem = sem.or_else(|| self.default_batch_semaphore());
        let ps = priority_for(i.len(), p, self.preprocessor.config.incremental_priority)?;
        try_join_all(
            i.into_iter()
                .zip(q)
                .zip(ps)
                .map(|((image, prompt), priority)| {
                    self.content_raw(image, prompt, priority, sem.clone())
                }),
        )
        .await
    }
}
