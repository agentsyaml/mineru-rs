use super::cleanup::{CleanupAdmission, create_private_stage, remove_private_stage};
use super::paths::{OutputTree, open_child_nofollow};
use super::validate::{canonical_stem, invalid, io};
use crate::{
    Asset, PageResult, VlmError, VlmResult,
    official_builders::{
        OfficialBuildArtifacts, OfficialPreparedPage, finalize_official_document_until,
    },
};
use bytes::Bytes;
use cap_std::fs::Dir;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

/// Closed publication targets for official output.
#[derive(Clone, Copy)]
pub(crate) enum OfficialOutputTarget {
    Vlm,
    Office,
}

impl OfficialOutputTarget {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Vlm => "vlm",
            Self::Office => "office",
        }
    }
}
/// Route-owned staging keeps generated assets and serialized page output off the heap.
pub(crate) struct OfficialOutputStage {
    pub(super) root: PathBuf,
    pub(super) stem: String,
    pub(super) target_name: OfficialOutputTarget,
    pub(super) target: PathBuf,
    pub(super) directory: Dir,
    pub(super) staging_parent: Option<Dir>,
    pub(super) stage: Option<Dir>,
    pub(super) parts: Option<Dir>,
    pub(super) pages: Vec<usize>,
    pub(super) preview_pages: Vec<usize>,
    pub(super) assets: HashSet<PathBuf>,
    pub(super) asset_bytes: u64,
    pub(super) text_bytes: u64,
    pub(super) max_asset_bytes: u64,
    pub(super) max_text_bytes: u64,
    pub(super) resident_asset_bytes: usize,
    pub(super) resident_text_bytes: usize,
    pub(super) preview_written: bool,
    pub(super) cleanup: Option<CleanupAdmission>,
}
impl OfficialOutputStage {
    #[cfg(test)]
    pub(crate) fn begin(
        root: &Path,
        stem: &str,
        target_name: OfficialOutputTarget,
        max_asset_bytes: u64,
        max_text_bytes: u64,
        origin: Option<(Bytes, &'static str)>,
    ) -> VlmResult<Self> {
        Self::begin_with_resident(
            root,
            stem,
            target_name,
            max_asset_bytes,
            max_text_bytes,
            usize::try_from(max_asset_bytes).unwrap_or(usize::MAX),
            usize::try_from(max_text_bytes).unwrap_or(usize::MAX),
            origin,
        )
    }
    pub(crate) fn begin_with_resident(
        root: &Path,
        stem: &str,
        target_name: OfficialOutputTarget,
        max_asset_bytes: u64,
        max_text_bytes: u64,
        resident_asset_bytes: usize,
        resident_text_bytes: usize,
        origin: Option<(Bytes, &'static str)>,
    ) -> VlmResult<Self> {
        let stem = canonical_stem(stem)?;
        let tree = OutputTree::open(root, &stem, target_name)?;
        let (staging_parent_name, staging_parent, stage) = create_private_stage(&tree.directory)?;
        if let Err(error) = stage.create_dir("parts").map_err(io) {
            drop(stage);
            remove_private_stage(&tree.directory, &staging_parent_name, staging_parent);
            return Err(error);
        }
        let parts = match open_child_nofollow(stage.try_clone().map_err(io)?, "parts") {
            Ok(parts) => parts,
            Err(error) => {
                drop(stage);
                remove_private_stage(&tree.directory, &staging_parent_name, staging_parent);
                return Err(error);
            }
        };
        // Admit cleanup while begin is already running on a blocking worker. Drop can then
        // transfer retained descriptor capabilities without cloning handles or spawning.
        let cleanup = match CleanupAdmission::new(
            &tree.directory,
            staging_parent_name.clone(),
            &staging_parent,
        ) {
            Ok(cleanup) => cleanup,
            Err(error) => {
                drop(parts);
                drop(stage);
                remove_private_stage(&tree.directory, &staging_parent_name, staging_parent);
                return Err(error);
            }
        };
        let mut output = Self {
            root: root.to_path_buf(),
            stem,
            target_name,
            target: tree.target,
            directory: tree.directory,
            staging_parent: Some(staging_parent),
            stage: Some(stage),
            parts: Some(parts),
            pages: Vec::new(),
            preview_pages: Vec::new(),
            assets: HashSet::new(),
            asset_bytes: 0,
            text_bytes: 0,
            max_asset_bytes,
            max_text_bytes,
            resident_asset_bytes,
            resident_text_bytes,
            preview_written: false,
            cleanup: Some(cleanup),
        };
        if let Some((origin, suffix)) = origin {
            output.write_origin(origin, suffix)?;
        }
        Ok(output)
    }

    pub(crate) fn write_prepared_page(
        &mut self,
        source_page_idx: usize,
        prepared: OfficialPreparedPage,
        assets: &[Asset],
    ) -> VlmResult<()> {
        if self
            .pages
            .last()
            .is_some_and(|previous| *previous >= source_page_idx)
        {
            return invalid("official pages must have increasing source indexes");
        }
        self.write_serialized_in(
            &self.parts()?.try_clone().map_err(io)?,
            format!("{source_page_idx:020}-prepared.json"),
            &prepared,
        )?;
        for asset in assets {
            self.write_asset(asset)?;
        }
        self.pages.push(source_page_idx);
        Ok(())
    }

    pub(crate) fn finalize_document(
        &mut self,
        formula_enable: bool,
        table_enable: bool,
        deadline: std::time::Instant,
    ) -> VlmResult<()> {
        let prepared_bytes = self.pages.iter().try_fold(0u64, |total, page| {
            let bytes = self
                .parts()?
                .metadata(format!("{page:020}-prepared.json"))
                .map_err(io)?
                .len();
            Ok::<_, VlmError>(total.saturating_add(bytes))
        })?;
        if prepared_bytes > self.max_text_bytes {
            return Err(VlmError::LimitExceeded {
                resource: "staged prepared-page bytes",
                limit: self.max_text_bytes as u64,
                actual: prepared_bytes as u64,
            });
        }
        let prepared = self
            .pages
            .iter()
            .map(|page| {
                check_stage_deadline(deadline)?;
                serde_json::from_reader(
                    self.parts()?
                        .open(format!("{page:020}-prepared.json"))
                        .map_err(io)?,
                )
                .map_err(|error| VlmError::Protocol {
                    operation: "official output staging",
                    message: error.to_string(),
                })
            })
            .collect::<VlmResult<Vec<OfficialPreparedPage>>>()?;
        let built = finalize_official_document_until(
            prepared,
            formula_enable,
            table_enable,
            Some(deadline),
        )?;
        if built.len() != self.pages.len() {
            return invalid("official document page count changed during canonicalization");
        }
        for (source_page_idx, built) in self.pages.clone().into_iter().zip(built) {
            check_stage_deadline(deadline)?;
            self.write_final_page(source_page_idx, built)?;
        }
        Ok(())
    }

    fn write_final_page(
        &mut self,
        source_page_idx: usize,
        built: OfficialBuildArtifacts,
    ) -> VlmResult<()> {
        let model = crate::vlm_types::model_output_wire(&built.model_output)?;
        let model = model
            .as_array()
            .and_then(|pages| pages.first())
            .ok_or_else(|| VlmError::Protocol {
                operation: "official output staging",
                message: "page model output is missing".into(),
            })?;
        let middle = built
            .middle_json
            .get("pdf_info")
            .and_then(serde_json::Value::as_array)
            .and_then(|pages| pages.first())
            .ok_or_else(|| VlmError::Protocol {
                operation: "official output staging",
                message: "page middle output is missing".into(),
            })?;
        let v2 = built
            .content_list_v2
            .as_array()
            .and_then(|pages| pages.first())
            .ok_or_else(|| VlmError::Protocol {
                operation: "official output staging",
                message: "page content-list-v2 output is missing".into(),
            })?;
        let parts = self.parts()?.try_clone().map_err(io)?;
        self.write_json_in(&parts, format!("{source_page_idx:020}-model.json"), model)?;
        self.write_json_in(&parts, format!("{source_page_idx:020}-middle.json"), middle)?;
        self.write_json_in(
            &parts,
            format!("{source_page_idx:020}-content.json"),
            &built.content_list,
        )?;
        self.write_json_in(&parts, format!("{source_page_idx:020}-v2.json"), v2)?;
        self.write_text_in(
            &parts,
            format!("{source_page_idx:020}-markdown.md"),
            built.markdown.as_bytes(),
        )?;
        Ok(())
    }

    pub(crate) fn write_preview_page(&mut self, page: &PageResult) -> VlmResult<()> {
        if self
            .preview_pages
            .last()
            .is_some_and(|previous| *previous >= page.page_index)
        {
            return invalid("official pages must have increasing source indexes");
        }
        self.write_serialized_in(
            &self.parts()?.try_clone().map_err(io)?,
            format!("{:020}-preview.json", page.page_index),
            page,
        )?;
        self.preview_pages.push(page.page_index);
        Ok(())
    }

    pub(crate) fn preview_pages(&self) -> VlmResult<Vec<PageResult>> {
        self.preview_pages
            .iter()
            .map(|page| {
                serde_json::from_reader(
                    self.parts()?
                        .open(format!("{page:020}-preview.json"))
                        .map_err(io)?,
                )
                .map_err(|error| VlmError::Protocol {
                    operation: "official output staging",
                    message: error.to_string(),
                })
            })
            .collect()
    }
}

pub(super) fn check_stage_deadline(deadline: std::time::Instant) -> VlmResult<()> {
    if std::time::Instant::now() >= deadline {
        Err(VlmError::Timeout {
            operation: "official PDF",
        })
    } else {
        Ok(())
    }
}
