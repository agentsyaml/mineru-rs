use crate::*;
use image::{DynamicImage, RgbImage};
use serde_json::Map;

use super::common::*;

impl MinerUVlmPreprocessor {
    pub(super) fn semantic_candidates(
        &self,
        blocks: &mut [VlmLayoutBlock],
        prompts: &[String],
        image_analysis: Option<bool>,
        max_semantic_requests: usize,
    ) -> VlmResult<Vec<SemanticCandidate>> {
        let (candidates, truncated) = self.semantic_candidates_truncated(
            blocks,
            prompts,
            image_analysis,
            max_semantic_requests,
        );
        if truncated {
            // The extract pipelines have no warnings channel, so keep the hard error there; the
            // official snapshot page calls the truncated variant and warns instead.
            return Err(VlmError::LimitExceeded {
                resource: "semantic requests per page",
                limit: max_semantic_requests as u64,
                actual: max_semantic_requests.saturating_add(1) as u64,
            });
        }
        Ok(candidates)
    }
    /// Truncating variant: never fails on the cap; returns the candidates that fit plus whether
    /// the cap was hit (so callers with a warnings channel can degrade instead of aborting).
    pub(super) fn semantic_candidates_truncated(
        &self,
        blocks: &mut [VlmLayoutBlock],
        prompts: &[String],
        image_analysis: Option<bool>,
        max_semantic_requests: usize,
    ) -> (Vec<SemanticCandidate>, bool) {
        let mut native: Vec<_> = blocks.iter().cloned().map(from_vlm).enumerate().collect();
        let suppressed = |kind: &str| prompts.iter().any(|p| p == kind) && is_known_kind(kind);
        let covered_captions: Vec<_> = native
            .iter()
            .filter(|(_, caption)| {
                caption.kind.as_str() == BlockKind::IMAGE_CAPTION
                    && native.iter().any(|other| {
                        matches!(
                            other.1.kind.as_str(),
                            BlockKind::IMAGE | BlockKind::CHART | BlockKind::IMAGE_BLOCK
                        ) && covered_by(caption.bbox, other.1.bbox)
                    })
            })
            .map(|(index, _)| *index)
            .collect();
        // `blocks` is a slice, so mark rather than compact caller-owned storage.
        for &index in &covered_captions {
            blocks[index]
                .metadata
                .insert(COVERED_IMAGE_CAPTION.into(), true.into());
        }
        native.retain(|(index, _)| !covered_captions.contains(index));
        let mut table_images = Vec::<(usize, Vec<usize>)>::new();
        for table in 0..native.len() {
            if native[table].1.kind.as_str() != BlockKind::TABLE || suppressed(BlockKind::TABLE) {
                continue;
            }
            let ids = (0..native.len())
                .filter(|&image| {
                    native[image].1.kind.as_str() == BlockKind::IMAGE
                        && covered_by(native[image].1.bbox, native[table].1.bbox)
                })
                .collect::<Vec<_>>();
            for &image in &ids {
                native[image]
                    .1
                    .metadata
                    .insert("_absorbed_by_table".into(), table.into());
                native[image]
                    .1
                    .metadata
                    .insert("_skip_asset".into(), true.into());
            }
            table_images.push((table, ids));
        }
        for (original_index, src) in &native {
            blocks[*original_index] = to_vlm(src.clone());
        }
        let analyze = image_analysis.unwrap_or(self.config.image_analysis);
        let mut candidates = Vec::new();
        let mut truncated = false;
        for (index, (original_index, block)) in native.iter().enumerate() {
            let kind = block.kind.as_str();
            if block
                .metadata
                .get("_skip_asset")
                .and_then(serde_json::Value::as_bool)
                == Some(true)
                || matches!(
                    kind,
                    BlockKind::LIST | BlockKind::IMAGE_BLOCK | BlockKind::EQUATION_BLOCK
                )
                || suppressed(kind)
                || (matches!(kind, BlockKind::IMAGE | BlockKind::CHART) && !analyze)
            {
                continue;
            }
            if matches!(kind, BlockKind::IMAGE | BlockKind::CHART)
                && (native.iter().any(|other| {
                    other.1.kind.as_str() == BlockKind::IMAGE_BLOCK
                        && covered_by(block.bbox, other.1.bbox)
                }) || !((block.bbox.right - block.bbox.left > 0.1
                    && block.bbox.bottom - block.bbox.top > 0.1)
                    || area(block.bbox) > 0.01))
            {
                continue;
            }
            if candidates.len() >= max_semantic_requests {
                truncated = true;
                break;
            }
            let absorbed = if kind == BlockKind::TABLE {
                table_images
                    .iter()
                    .find(|(i, _)| *i == index)
                    .map(|(_, ids)| ids.iter().map(|i| native[*i].1.clone()).collect())
                    .unwrap_or_default()
            } else {
                vec![]
            };
            candidates.push(SemanticCandidate {
                original_index: *original_index,
                block: block.clone(),
                absorbed,
            });
        }
        (candidates, truncated)
    }
    fn check_table_candidate_allocations(
        &self,
        page: &RgbImage,
        candidate: &SemanticCandidate,
        max_pixels: u64,
    ) -> VlmResult<()> {
        let (_, _, raw_width, raw_height) = crop_rect(page, candidate.block.bbox);
        image_pixel_limit(raw_width, raw_height, max_pixels)?;
        let (mut width, mut height) = match candidate.block.angle {
            Some(Rotation::Deg90 | Rotation::Deg270) => (raw_height, raw_width),
            _ => (raw_width, raw_height),
        };
        let edge = width.min(height).max(1);
        if edge < 28 {
            (width, height) = image_pipeline::min_edge_dimensions(width, height, 28);
            image_pixel_limit(width, height, max_pixels)?;
        }
        if width.max(height) as f32 / width.min(height).max(1) as f32 > 50.0 {
            let side = width.max(height);
            image_pixel_limit(side, side, max_pixels)?;
        }
        for absorbed in &candidate.absorbed {
            let (_, _, width, height) = crop_rect(page, absorbed.bbox);
            image_pixel_limit(width, height, max_pixels)?;
        }
        Ok(())
    }
    pub(super) fn encode_semantic_candidate_capped(
        &self,
        page: &RgbImage,
        blocks: &mut [VlmLayoutBlock],
        candidate: &SemanticCandidate,
        max_pixels: u64,
    ) -> VlmResult<(VlmEncodedImage, String, Option<SamplingParams>, usize)> {
        let (image, prompt, sampling, original_index, tokens) =
            self.encode_semantic_candidate_capped_with_tokens(page, candidate, max_pixels)?;
        if !tokens.is_empty() {
            blocks[original_index].metadata.insert(
                "_table_image_token_map".into(),
                serde_json::Value::Object(tokens),
            );
        }
        Ok((image, prompt, sampling, original_index))
    }
    /// Two-phase variant of the candidate encoder: encodes without touching `blocks`. The table
    /// token map is returned so the caller can backfill it once every parallel encode finished
    /// (parallel writes into the shared block storage would race).
    pub(super) fn encode_semantic_candidate_capped_with_tokens(
        &self,
        page: &RgbImage,
        candidate: &SemanticCandidate,
        max_pixels: u64,
    ) -> VlmResult<EncodedCandidateWithTokens> {
        image_pixel_limit(page.width(), page.height(), max_pixels)?;
        let kind = candidate.block.kind.as_str();
        let (crop, tokens) = if kind == BlockKind::TABLE {
            self.check_table_candidate_allocations(page, candidate, max_pixels)?;
            image_pipeline::mask_and_encode_table_image(page, &candidate.block, &candidate.absorbed)
                .map_err(|e| protocol("extract image", e.to_string()))?
        } else {
            (
                semantic_crop(
                    page,
                    candidate.block.bbox,
                    candidate.block.angle,
                    max_pixels,
                )?,
                Map::new(),
            )
        };
        let crop = self
            .resize_by_need_capped(DynamicImage::ImageRgb8(crop), max_pixels)?
            .to_rgb8();
        let data = image_pipeline::png_bytes(&crop)
            .map_err(|e| protocol("extract image", e.to_string()))?;
        Ok((
            VlmEncodedImage {
                data: data.into(),
                media_type: "image/png".into(),
                width: crop.width(),
                height: crop.height(),
            },
            self.prompt_for(kind),
            self.sampling_for(kind),
            candidate.original_index,
            tokens,
        ))
    }
    pub fn post_process(&self, blocks: Vec<VlmLayoutBlock>) -> VlmResult<Vec<VlmLayoutBlock>> {
        let mut native: Vec<_> = blocks.into_iter().map(from_vlm).collect();
        // Keep caller metadata in a non-internal envelope while the legacy cleaner consumes its keys.
        for block in &mut native {
            let external = block
                .metadata
                .iter()
                .filter(|(k, _)| {
                    !matches!(
                        k.as_str(),
                        "_table_image_token_map" | "_absorbed_by_table" | "_skip_asset"
                    ) && k.as_str() != COVERED_IMAGE_CAPTION
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect::<Map<_, _>>();
            block.metadata.retain(|k, _| {
                matches!(
                    k.as_str(),
                    "_table_image_token_map" | "_absorbed_by_table" | "_skip_asset"
                ) || k == COVERED_IMAGE_CAPTION
            });
            if !external.is_empty() {
                block.metadata.insert(
                    "mineru_external_metadata".into(),
                    serde_json::Value::Object(external),
                );
            }
        }
        // Tables and images use the same lightweight normalization in both modes.
        for block in &mut native {
            if matches!(
                block.kind.as_str(),
                BlockKind::TABLE | BlockKind::IMAGE | BlockKind::CHART
            ) && let Some(content) = block.content.clone()
            {
                vlm_postprocess::clean_block(block, content);
            }
        }
        // The shared full-mode cleaner strips internal metadata, so remove these first.
        native.retain(|block| !block.metadata.contains_key(COVERED_IMAGE_CAPTION));
        if !self.config.simple_post_process {
            // The shared handler must see equation containers and their covered equations together.
            // It also drops lists; preserve them here when the MinerU-compatible option allows it.
            let mut lists = Vec::new();
            if !self.config.abandon_list {
                let mut retained = Vec::new();
                for (index, mut block) in native.into_iter().enumerate() {
                    if block.kind.as_str() == BlockKind::LIST {
                        lists.push((index, block));
                    } else {
                        block
                            .metadata
                            .insert(POST_PROCESS_ORDER.into(), index.into());
                        retained.push(block);
                    }
                }
                native = retained;
            }
            if !self.config.handle_equation_block {
                for block in &mut native {
                    if block.kind.as_str() == BlockKind::EQUATION_BLOCK {
                        block.kind = BlockKind::new("_mineru_equation_block");
                    }
                }
            }
            vlm_postprocess::post_process(&mut native);
            for block in &mut native {
                if block.kind.as_str() == "_mineru_equation_block" {
                    block.kind = BlockKind::new(BlockKind::EQUATION_BLOCK);
                }
            }
            if !lists.is_empty() {
                let mut ordered: Vec<_> = native
                    .into_iter()
                    .map(|mut block| {
                        let index = block
                            .metadata
                            .remove(POST_PROCESS_ORDER)
                            .and_then(|value| value.as_u64())
                            .expect("post-process order is retained")
                            as usize;
                        (index, block)
                    })
                    .chain(lists)
                    .collect();
                ordered.sort_by_key(|(index, _)| *index);
                native = ordered.into_iter().map(|(_, block)| block).collect();
            }
        }
        native.retain(|b| {
            !b.metadata.contains_key(COVERED_IMAGE_CAPTION)
                && !b.metadata.contains_key("_absorbed_by_table")
                && (self.config.simple_post_process
                    || !((self.config.abandon_list && b.kind.as_str() == BlockKind::LIST)
                        || (self.config.abandon_paratext && is_paratext(b.kind.as_str()))))
                && (self.config.simple_post_process || b.kind.as_str() != BlockKind::EQUATION_BLOCK)
        });
        if self.config.simple_post_process {
            for block in &mut native {
                if let Some(content) = block.content.clone() {
                    vlm_postprocess::clean_block(block, content);
                }
            }
        }
        for block in &mut native {
            if let Some(serde_json::Value::Object(external)) =
                block.metadata.remove("mineru_external_metadata")
            {
                block.metadata.extend(external);
            }
            block.metadata.remove("_table_image_token_map");
            block.metadata.remove("_absorbed_by_table");
            block.metadata.remove("_skip_asset");
            block.metadata.remove(COVERED_IMAGE_CAPTION);
            if !self.config.enable_table_formula_eq_wrap
                && block.kind.as_str() == BlockKind::TABLE
                && let Some(content) = &mut block.content
            {
                *content = content.replace("<eq>", r"\(").replace("</eq>", r"\)");
            }
        }
        Ok(native.into_iter().map(to_vlm).collect())
    }
}
