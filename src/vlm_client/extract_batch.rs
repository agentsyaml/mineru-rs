use crate::*;

use super::common::*;

impl MinerUVlmClient {
    #[allow(clippy::too_many_arguments)]
    async fn batch_extract_flat(
        &self,
        images: Vec<VlmImageInput>,
        pages: Vec<Vec<VlmLayoutBlock>>,
        priorities: Vec<VlmPriority>,
        prompts: &[String],
        image_analysis: Option<bool>,
        semaphore: VlmSemaphore,
    ) -> VlmResult<Vec<VlmExtractResult>> {
        self.batch_extract_flat_inner(
            images,
            pages,
            priorities,
            prompts,
            image_analysis,
            semaphore,
            false,
        )
        .await
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn batch_extract_flat_inner(
        &self,
        images: Vec<VlmImageInput>,
        mut pages: Vec<Vec<VlmLayoutBlock>>,
        priorities: Vec<VlmPriority>,
        prompts: &[String],
        image_analysis: Option<bool>,
        semaphore: VlmSemaphore,
        admitted: bool,
    ) -> VlmResult<Vec<VlmExtractResult>> {
        let mut requests = Vec::new();
        let mut locations = Vec::new();
        for (page_index, ((image, blocks), priority)) in images
            .into_iter()
            .zip(pages.iter_mut())
            .zip(priorities)
            .enumerate()
        {
            let image = if admitted {
                image
            } else {
                self.admit_semantic_image(image).await?
            };
            let image = self.decode_admitted_image(image).await?.ok_or_else(|| {
                VlmError::InvalidImageInput("semantic operations require a local image".into())
            })?;
            let preprocessor = self.preprocessor.clone();
            let page_blocks = std::mem::take(blocks);
            let prompts = prompts.to_vec();
            let max_pixels = self.max_decoded_pixels;
            let (next_blocks, prepared) = self
                .image_blocking(move || {
                    let mut blocks = page_blocks;
                    let prepared = preprocessor.prepare_for_extract_limited(
                        &image,
                        &mut blocks,
                        &prompts,
                        image_analysis,
                        usize::MAX,
                        max_pixels,
                    )?;
                    Ok((blocks, prepared))
                })
                .await?;
            *blocks = next_blocks;
            for (((image, prompt), sampling), block_index) in prepared
                .images
                .into_iter()
                .zip(prepared.prompts)
                .zip(prepared.sampling)
                .zip(prepared.block_indices)
            {
                requests.push(self.request(
                    VlmImageInput::Bytes {
                        data: image.data,
                        media_type: Some(image.media_type),
                    },
                    prompt,
                    sampling,
                    priority,
                ));
                locations.push((page_index, block_index));
            }
        }
        let responses = self.backend.aio_batch_predict(requests, semaphore).await?;
        if responses.len() != locations.len() {
            return Err(protocol("extract", "response/request length mismatch"));
        }
        for ((page_index, block_index), response) in locations.into_iter().zip(responses) {
            let mut block = from_vlm(pages[page_index][block_index].clone());
            vlm_postprocess::clean_block(&mut block, response);
            pages[page_index][block_index] = to_vlm(block);
        }
        pages
            .into_iter()
            .map(|blocks| {
                Ok(VlmExtractResult {
                    blocks: self.preprocessor.post_process(blocks)?,
                    layout_completion: None,
                })
            })
            .collect()
    }
    pub async fn batch_extract_with_layout(
        &self,
        images: Vec<VlmImageInput>,
        blocks: Vec<Vec<VlmLayoutBlock>>,
        p: VlmBatchPriority,
        q: Vec<String>,
        image_analysis: Option<bool>,
    ) -> VlmResult<Vec<VlmExtractResult>> {
        check_lengths(
            images.len(),
            blocks.len(),
            "extract",
            "image/layout length mismatch",
        )?;
        let ps = priority_for(
            images.len(),
            p,
            self.preprocessor.config.incremental_priority,
        )?;
        self.batch_extract_flat(
            images,
            blocks,
            ps,
            &q,
            image_analysis,
            self.default_batch_semaphore(),
        )
        .await
    }
    #[allow(clippy::too_many_arguments)]
    pub async fn aio_extract_with_layout(
        &self,
        i: VlmImageInput,
        b: Vec<VlmLayoutBlock>,
        p: VlmPriority,
        sem: VlmSemaphore,
        q: Vec<String>,
        image_analysis: Option<bool>,
    ) -> VlmResult<VlmExtractResult> {
        self.extract(
            i,
            b,
            p,
            &q,
            image_analysis,
            sem.or_else(|| self.default_batch_semaphore()),
        )
        .await
    }
}
