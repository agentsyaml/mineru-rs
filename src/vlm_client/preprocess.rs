use crate::*;
use image::{DynamicImage, ImageFormat, RgbImage, imageops::FilterType};
use std::io::Cursor;

use super::common::*;

#[derive(Debug, Clone)]
pub struct MinerUVlmPreprocessor {
    pub config: MinerUVlmConfig,
}
impl MinerUVlmPreprocessor {
    pub(super) fn prompt_for(&self, kind: &str) -> String {
        self.config
            .prompts
            .get(kind)
            .filter(|prompt| !prompt.trim().is_empty())
            .or_else(|| self.config.prompts.get("[default]"))
            .filter(|prompt| !prompt.trim().is_empty())
            .cloned()
            .unwrap_or_default()
    }
    pub(super) fn sampling_for(&self, kind: &str) -> Option<SamplingParams> {
        self.config
            .sampling_params
            .get(kind)
            .or_else(|| self.config.sampling_params.get("[default]"))
            .cloned()
    }
    pub fn resize_by_need(&self, image: DynamicImage) -> VlmResult<DynamicImage> {
        self.resize_by_need_capped(image, u64::MAX)
    }
    pub(super) fn resize_by_need_capped(
        &self,
        image: DynamicImage,
        max_pixels: u64,
    ) -> VlmResult<DynamicImage> {
        image_pixel_limit(image.width(), image.height(), max_pixels)?;
        let mut out = image.to_rgb8();
        let w = out.width();
        let h = out.height();
        let ratio = self.config.max_image_edge_ratio.max(1);
        if w.max(h) > w.min(h).saturating_mul(ratio) {
            let (new_w, new_h) = if w >= h {
                (w, w.div_ceil(ratio))
            } else {
                (h.div_ceil(ratio), h)
            };
            image_pixel_limit(new_w, new_h, max_pixels)?;
            let mut padded = RgbImage::from_pixel(new_w, new_h, image::Rgb([255; 3]));
            image::imageops::overlay(
                &mut padded,
                &out,
                ((new_w - w) / 2) as i64,
                ((new_h - h) / 2) as i64,
            );
            out = padded;
        }
        let edge = out.width().min(out.height()).max(1);
        if edge < self.config.min_image_edge {
            let (new_width, new_height) = image_pipeline::min_edge_dimensions(
                out.width(),
                out.height(),
                self.config.min_image_edge,
            );
            image_pixel_limit(new_width, new_height, max_pixels)?;
            out = image::imageops::resize(&out, new_width, new_height, FilterType::CatmullRom);
        }
        Ok(DynamicImage::ImageRgb8(out))
    }
    pub(super) fn prepare_rgb_for_layout_capped(
        &self,
        image: &RgbImage,
        max_pixels: u64,
    ) -> VlmResult<VlmPreparedLayout> {
        image_pixel_limit(
            self.config.layout_image_size.0,
            self.config.layout_image_size.1,
            max_pixels,
        )?;
        let resized = image::imageops::resize(
            image,
            self.config.layout_image_size.0,
            self.config.layout_image_size.1,
            FilterType::CatmullRom,
        );
        let mut data = Vec::new();
        DynamicImage::ImageRgb8(resized)
            .write_to(&mut Cursor::new(&mut data), ImageFormat::Png)
            .map_err(|e| protocol("layout image", e.to_string()))?;
        Ok(VlmPreparedLayout {
            image: VlmEncodedImage {
                data: data.into(),
                media_type: "image/png".into(),
                width: self.config.layout_image_size.0,
                height: self.config.layout_image_size.1,
            },
        })
    }
    pub fn prepare_for_layout(&self, image: DynamicImage) -> VlmResult<VlmPreparedLayout> {
        self.prepare_for_layout_capped(image, u64::MAX)
    }
    pub(super) fn prepare_for_layout_capped(
        &self,
        image: DynamicImage,
        max_pixels: u64,
    ) -> VlmResult<VlmPreparedLayout> {
        image_pixel_limit(image.width(), image.height(), max_pixels)?;
        self.prepare_rgb_for_layout_capped(&image.to_rgb8(), max_pixels)
    }
    pub fn parse_layout_output(&self, output: &str) -> VlmResult<Vec<VlmLayoutBlock>> {
        self.parse_layout_output_capped(output, usize::MAX)
    }
    pub(super) fn parse_layout_output_capped(
        &self,
        output: &str,
        max_layout_blocks: usize,
    ) -> VlmResult<Vec<VlmLayoutBlock>> {
        let output = output.replace(
            "<|ref_start|>unknown<|ref_end|>",
            "<|ref_start|>image<|ref_end|>",
        );
        layout::parse_layout(&output, max_layout_blocks)
            .map_err(|error| match error {
                Error::LimitExceeded { actual, .. } => VlmError::LimitExceeded {
                    resource: "layout blocks",
                    limit: max_layout_blocks as u64,
                    actual,
                },
                error => protocol("layout parse", error.to_string()),
            })
            .map(|v| {
                let mut v: Vec<_> = v.into_iter().map(to_vlm).collect();
                let tables: Vec<_> = v
                    .iter()
                    .filter(|b| b.block_type == BlockKind::TABLE)
                    .map(|b| b.bbox)
                    .collect();
                v.retain(|b| {
                    !matches!(
                        b.block_type.as_str(),
                        BlockKind::TEXT | BlockKind::EQUATION | BlockKind::EQUATION_BLOCK
                    ) || !tables.iter().any(|t| covered_by(b.bbox, *t))
                });
                v
            })
    }
    pub fn prepare_for_extract(
        &self,
        image: &DynamicImage,
        blocks: &mut [VlmLayoutBlock],
        prompts: &[String],
        image_analysis: Option<bool>,
    ) -> VlmResult<VlmPreparedExtraction> {
        self.prepare_for_extract_capped(image, blocks, prompts, image_analysis, usize::MAX)
    }
    pub(super) fn prepare_for_extract_capped(
        &self,
        image: &DynamicImage,
        blocks: &mut [VlmLayoutBlock],
        prompts: &[String],
        image_analysis: Option<bool>,
        max_semantic_requests: usize,
    ) -> VlmResult<VlmPreparedExtraction> {
        self.prepare_for_extract_limited(
            image,
            blocks,
            prompts,
            image_analysis,
            max_semantic_requests,
            u64::MAX,
        )
    }
    pub(super) fn prepare_for_extract_limited(
        &self,
        image: &DynamicImage,
        blocks: &mut [VlmLayoutBlock],
        prompts: &[String],
        image_analysis: Option<bool>,
        max_semantic_requests: usize,
        max_pixels: u64,
    ) -> VlmResult<VlmPreparedExtraction> {
        let candidates =
            self.semantic_candidates(blocks, prompts, image_analysis, max_semantic_requests)?;
        image_pixel_limit(image.width(), image.height(), max_pixels)?;
        let page = image.to_rgb8();
        let mut out = VlmPreparedExtraction {
            images: vec![],
            prompts: vec![],
            sampling: vec![],
            block_indices: vec![],
        };
        for candidate in candidates {
            let (image, prompt, sampling, block_index) =
                self.encode_semantic_candidate_capped(&page, blocks, &candidate, max_pixels)?;
            out.images.push(image);
            out.prompts.push(prompt);
            out.sampling.push(sampling);
            out.block_indices.push(block_index);
        }
        Ok(out)
    }
}
