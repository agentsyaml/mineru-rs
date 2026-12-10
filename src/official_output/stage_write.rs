use super::cleanup::{CleanupOutcome, OfficialCommit};
use super::install::install_stage_in;
use super::paths::{open_or_create_relative, write_bytes_in};
use super::stage::{OfficialOutputStage, check_stage_deadline};
use super::validate::{invalid, io, validate_asset};
use crate::{Asset, AssetKind, OfficialOutputManifest, VlmError, VlmResult};
use bytes::Bytes;
use cap_std::fs::Dir;
use std::{
    io::{self as stdio, Read, Write},
    path::{Path, PathBuf},
};

impl OfficialOutputStage {
    pub(crate) fn remaining_asset_bytes(&self) -> u64 {
        self.max_asset_bytes.saturating_sub(self.asset_bytes)
    }

    pub(crate) fn remaining_asset_buffer_bytes(&self) -> usize {
        usize::try_from(
            self.remaining_asset_bytes()
                .min(self.resident_asset_bytes as u64),
        )
        .expect("resident asset cap fits usize")
    }

    pub(crate) fn remaining_text_bytes(&self) -> u64 {
        self.max_text_bytes.saturating_sub(self.text_bytes)
    }

    pub(crate) fn write_preview(&mut self, asset: &Asset) -> VlmResult<()> {
        if self.preview_written
            || !matches!(&asset.kind, AssetKind::Other(kind) if kind == "layout_preview")
            || asset.media_type != "application/pdf"
            || asset.data.is_empty()
        {
            return invalid("exactly one layout preview asset is required");
        }
        self.write_asset(asset)?;
        self.preview_written = true;
        Ok(())
    }

    pub(crate) fn assemble(&mut self, deadline: std::time::Instant) -> VlmResult<()> {
        if self.pages.is_empty() || !self.preview_written || self.pages != self.preview_pages {
            return invalid("official stage is incomplete");
        }
        self.write_final_outputs(deadline)?;
        drop(self.parts.take());
        self.stage()?.remove_dir_all("parts").map_err(io)?;
        check_stage_deadline(deadline)?;
        Ok(())
    }

    pub(crate) fn commit(mut self) -> VlmResult<OfficialCommit> {
        let manifest = OfficialOutputManifest {
            root: self.root.clone(),
            stem: self.stem.clone(),
            vlm_dir: self.target.clone(),
        };
        self.close_stage_handles();
        let result = install_stage_in(
            self.staging_parent()?,
            std::ffi::OsStr::new("stage"),
            &self.directory,
            std::ffi::OsStr::new(self.target_name.name()),
        );
        match result {
            Ok(backup) => {
                drop(self.staging_parent.take());
                let mut cleanup = self
                    .cleanup
                    .take()
                    .expect("cleanup admitted before stage live");
                cleanup.job.backup = backup;
                // Publication is complete, but successful callers must not report completion
                // while this admitted, capability-safe cleanup still owns private artifacts.
                let cleanup = cleanup.detach(true);
                Ok(OfficialCommit { manifest, cleanup })
            }
            Err(error) => {
                self.cleanup();
                Err(error)
            }
        }
    }

    /// Consumes the stage so cleanup can be scheduled outside an async executor.
    pub(crate) fn cleanup(mut self) -> CleanupOutcome {
        self.cleanup_now()
    }

    fn cleanup_now(&mut self) -> CleanupOutcome {
        self.close_stage_handles();
        drop(self.staging_parent.take());
        if let Some(cleanup) = self.cleanup.take() {
            cleanup.detach(true)
        } else {
            CleanupOutcome::default()
        }
    }

    pub(super) fn stage(&self) -> VlmResult<&Dir> {
        self.stage.as_ref().ok_or_else(|| VlmError::Protocol {
            operation: "official output staging",
            message: "stage directory is closed".into(),
        })
    }

    pub(super) fn parts(&self) -> VlmResult<&Dir> {
        self.parts.as_ref().ok_or_else(|| VlmError::Protocol {
            operation: "official output staging",
            message: "parts directory is closed".into(),
        })
    }

    pub(super) fn staging_parent(&self) -> VlmResult<&Dir> {
        self.staging_parent
            .as_ref()
            .ok_or_else(|| VlmError::Protocol {
                operation: "official output staging",
                message: "staging parent directory is closed".into(),
            })
    }

    pub(super) fn close_stage_handles(&mut self) {
        drop(self.parts.take());
        drop(self.stage.take());
    }

    pub(super) fn write_asset(&mut self, asset: &Asset) -> VlmResult<()> {
        let path = if matches!(&asset.kind, AssetKind::Other(kind) if kind == "layout_preview") {
            PathBuf::from(format!("{}_layout.pdf", self.stem))
        } else {
            validate_asset(asset, &self.stem)?
        };
        if !self.assets.insert(path.clone()) {
            let parent =
                open_or_create_relative(self.stage()?, path.parent().expect("asset parent"))?;
            let mut existing = Vec::new();
            parent
                .open(path.file_name().expect("asset name"))
                .map_err(io)?
                .read_to_end(&mut existing)
                .map_err(io)?;
            if existing != asset.data {
                return invalid("asset path collision");
            }
            return Ok(());
        }
        let next = self.asset_bytes.saturating_add(asset.data.len() as u64);
        if next > self.max_asset_bytes {
            return Err(VlmError::LimitExceeded {
                resource: "total asset bytes",
                limit: self.max_asset_bytes,
                actual: next,
            });
        }
        let parent = open_or_create_relative(self.stage()?, path.parent().expect("asset parent"))?;
        write_bytes_in(&parent, path.file_name().expect("asset name"), &asset.data)?;
        self.asset_bytes = next;
        Ok(())
    }

    pub(super) fn write_origin(&mut self, origin: Bytes, suffix: &'static str) -> VlmResult<()> {
        if origin.is_empty() {
            return invalid("origin must not be empty");
        }
        let next = self.asset_bytes.saturating_add(origin.len() as u64);
        if next > self.max_asset_bytes {
            return Err(VlmError::LimitExceeded {
                resource: "total asset bytes",
                limit: self.max_asset_bytes,
                actual: next,
            });
        }
        write_bytes_in(
            self.stage()?,
            format!("{}_origin.{suffix}", self.stem),
            &origin,
        )?;
        self.asset_bytes = next;
        Ok(())
    }

    pub(super) fn write_json_in(
        &mut self,
        directory: &Dir,
        name: impl AsRef<Path>,
        value: &serde_json::Value,
    ) -> VlmResult<()> {
        self.write_serialized_in(directory, name, value)
    }

    pub(super) fn write_serialized_in<T: serde::Serialize>(
        &mut self,
        directory: &Dir,
        name: impl AsRef<Path>,
        value: &T,
    ) -> VlmResult<()> {
        let mut output = CappedFile::new(
            directory.create(name).map_err(io)?,
            self.remaining_text_buffer_bytes(),
        );
        if let Err(error) = serde_json::to_writer(&mut output, value) {
            if output.attempted > output.limit {
                return Err(VlmError::LimitExceeded {
                    resource: "staged text/JSON bytes",
                    limit: self.max_text_bytes,
                    actual: self.text_bytes.saturating_add(output.attempted as u64),
                });
            }
            return Err(VlmError::Protocol {
                operation: "official output serialization",
                message: error.to_string(),
            });
        }
        self.charge_text(output.written as u64)
    }

    pub(super) fn write_text_in(
        &mut self,
        directory: &Dir,
        name: impl AsRef<Path>,
        bytes: &[u8],
    ) -> VlmResult<()> {
        self.charge_text(bytes.len() as u64)?;
        write_bytes_in(directory, name, bytes)
    }

    pub(super) fn append_part<W: Write>(
        &mut self,
        output: &mut W,
        name: impl AsRef<Path>,
    ) -> VlmResult<()> {
        let bytes = self.parts()?.metadata(name.as_ref()).map_err(io)?.len();
        self.charge_text(bytes)?;
        stdio::copy(&mut self.parts()?.open(name).map_err(io)?, output).map_err(io)?;
        Ok(())
    }

    pub(crate) fn remaining_text_buffer_bytes(&self) -> usize {
        usize::try_from(
            self.remaining_text_bytes()
                .min(self.resident_text_bytes as u64),
        )
        .expect("resident text cap fits usize")
    }

    pub(super) fn charge_text(&mut self, bytes: u64) -> VlmResult<()> {
        let next = self.text_bytes.saturating_add(bytes);
        if next > self.max_text_bytes {
            return Err(VlmError::LimitExceeded {
                resource: "staged text/JSON bytes",
                limit: self.max_text_bytes,
                actual: next,
            });
        }
        self.text_bytes = next;
        Ok(())
    }
}

struct CappedFile<F> {
    file: F,
    limit: usize,
    written: usize,
    attempted: usize,
}

impl<F> CappedFile<F> {
    fn new(file: F, limit: usize) -> Self {
        Self {
            file,
            limit,
            written: 0,
            attempted: 0,
        }
    }
}

impl<F: Write> Write for CappedFile<F> {
    fn write(&mut self, bytes: &[u8]) -> stdio::Result<usize> {
        self.attempted = self.attempted.saturating_add(bytes.len());
        if self.written.saturating_add(bytes.len()) > self.limit {
            return Err(stdio::Error::other("output limit"));
        }
        self.file.write_all(bytes)?;
        self.written = self.written.saturating_add(bytes.len());
        Ok(bytes.len())
    }

    fn flush(&mut self) -> stdio::Result<()> {
        self.file.flush()
    }
}
