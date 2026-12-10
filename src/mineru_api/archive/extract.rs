use std::{
    collections::{HashMap, HashSet},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Mutex, atomic::AtomicBool},
};

use tempfile::NamedTempFile;
use zip::{
    ZipArchive,
    read::{ArchiveOffset, Config},
};

use super::{
    ArchiveLimits,
    commit::{CommitFault, ExtractionTransaction, check_cancellation, commit_staged_overlay},
    files::{publish_file, write_temp_file},
    limits::ratio_exceeded,
    output::output_root,
    paths::{archive_path, ensure_directory, preflight_destination, split_parent},
};
use crate::mineru_api::zip_scan::scan;

#[derive(Debug)]
pub(in crate::mineru_api) struct DownloadedZip(pub(super) NamedTempFile);
impl DownloadedZip {
    #[cfg(test)]
    pub(in crate::mineru_api) fn path(&self) -> &Path {
        self.0.path()
    }
    pub(super) fn reopen(&self) -> std::io::Result<std::fs::File> {
        self.0.reopen()
    }

    /// Extracts a result archive into an existing output root without following links.
    pub(in crate::mineru_api) fn extract(
        &self,
        destination: &Path,
        limits: ArchiveLimits,
    ) -> Result<(), String> {
        self.extract_impl(destination, limits, CommitFault::default(), None, None)
    }

    pub(in crate::mineru_api) fn extract_cancellable(
        &self,
        destination: &Path,
        limits: ArchiveLimits,
        cancellation: &AtomicBool,
        publication_gate: Option<&Mutex<()>>,
    ) -> Result<(), String> {
        check_cancellation(Some(cancellation))?;
        if publication_gate.is_none() {
            return Err("cancellation publication gate unavailable".into());
        }
        self.extract_impl(
            destination,
            limits,
            CommitFault::default(),
            Some(cancellation),
            publication_gate,
        )
    }

    fn extract_impl(
        &self,
        destination: &Path,
        limits: ArchiveLimits,
        fault: CommitFault,
        cancellation: Option<&AtomicBool>,
        publication_gate: Option<&Mutex<()>>,
    ) -> Result<(), String> {
        check_cancellation(cancellation)?;
        let limits = limits.validate()?;
        let compressed = self
            .0
            .as_file()
            .metadata()
            .map_err(|_| "unable to inspect result archive")?
            .len();
        if compressed > limits.max_compressed_bytes {
            return Err("result archive exceeds compressed size limit".into());
        }
        let scanned = scan(
            &mut self.reopen().map_err(|_| "unable to open result archive")?,
            limits.scan,
        )
        .map_err(|_| "invalid result archive")?;
        check_cancellation(cancellation)?;
        let mut zip = ZipArchive::with_config(
            Config {
                archive_offset: ArchiveOffset::Known(0),
            },
            self.reopen().map_err(|_| "unable to open result archive")?,
        )
        .map_err(|_| "invalid result archive")?;
        let count = u64::try_from(zip.len()).map_err(|_| "result archive has too many entries")?;
        if zip.offset() != 0
            || count != scanned.count
            || zip.central_directory_start() != scanned.central_start
        {
            return Err("result archive has too many entries".into());
        }

        let mut entries = Vec::with_capacity(zip.len());
        let mut raw_names = HashSet::new();
        let mut kinds = HashMap::new();
        let mut folded_bytes = 0u64;
        let mut expanded = 0u64;
        for index in 0..zip.len() {
            check_cancellation(cancellation)?;
            let file = zip.by_index(index).map_err(|_| "invalid result archive")?;
            if !raw_names.insert(file.name_raw().to_vec()) {
                return Err("result archive has duplicate paths".into());
            }
            let name = file.name().map_err(|_| "invalid result archive")?;
            let path = archive_path(&name)?;
            let directory = file.is_dir();
            if let Some(mode) = file.unix_mode() {
                let kind = mode & 0o170000;
                if kind != 0 && kind != 0o100000 && kind != 0o040000 {
                    return Err("result archive contains a symlink or special entry".into());
                }
                if directory != (kind == 0o040000) && kind != 0 {
                    return Err("result archive entry type is invalid".into());
                }
            }
            let folded_key = path.to_string_lossy().to_lowercase();
            folded_bytes = folded_bytes
                .checked_add(u64::try_from(folded_key.len()).map_err(|_| "invalid result archive")?)
                .filter(|v| *v <= 32 * 1024 * 1024)
                .ok_or_else(|| "invalid result archive".to_string())?;
            if folded_key.len() > 4 * 1024 || kinds.insert(folded_key, directory).is_some() {
                return Err("result archive has duplicate paths".into());
            }
            let size = file.size();
            let packed = file.compressed_size();
            if size > limits.max_entry_bytes {
                return Err("result archive entry exceeds expanded size limit".into());
            }
            expanded = expanded
                .checked_add(size)
                .filter(|v| *v <= limits.max_expanded_bytes)
                .ok_or_else(|| "result archive exceeds expanded size limit".to_string())?;
            if ratio_exceeded(size, packed, limits.max_ratio)? {
                return Err("result archive exceeds expansion ratio limit".into());
            }
            entries.push((path, directory, size, packed));
        }

        let mut folded: Vec<_> = kinds.keys().map(String::as_str).collect();
        folded.sort_unstable();
        for (index, key) in folded.iter().enumerate() {
            for (slash, _) in key.match_indices('/') {
                if kinds.get(&key[..slash]) == Some(&false) {
                    return Err("result archive has file-directory conflicts".into());
                }
            }
            if kinds.get(*key) == Some(&false)
                && folded.get(index + 1).is_some_and(|next| {
                    next.starts_with(key) && next.as_bytes().get(key.len()) == Some(&b'/')
                })
            {
                return Err("result archive has file-directory conflicts".into());
            }
        }

        validate_contents(self, &entries, limits, compressed, cancellation)?;
        check_cancellation(cancellation)?;
        let root = output_root(destination)?;
        check_cancellation(cancellation)?;
        let transaction = ExtractionTransaction::new(&root, &entries)?;
        let mut total = 0u64;
        let mut buffer = [0u8; 64 * 1024];
        let result = (|| {
            for (index, (path, directory, expected, _)) in entries.iter().enumerate() {
                check_cancellation(cancellation)?;
                if *directory {
                    ensure_directory(&transaction.stage, path)?;
                    continue;
                }
                let (parent, leaf) = split_parent(&transaction.stage, path)?;
                write_temp_file(
                    &parent,
                    leaf,
                    |output| {
                        let mut input =
                            zip.by_index(index).map_err(|_| "invalid result archive")?;
                        let mut actual = 0u64;
                        loop {
                            check_cancellation(cancellation)?;
                            let read = input
                                .read(&mut buffer)
                                .map_err(|_| "invalid result archive")?;
                            if read == 0 {
                                break;
                            }
                            let bytes = u64::try_from(read)
                                .map_err(|_| "result archive exceeds expanded size limit")?;
                            actual = actual
                                .checked_add(bytes)
                                .filter(|v| *v <= limits.max_entry_bytes)
                                .ok_or_else(|| {
                                    "result archive entry exceeds expanded size limit".to_string()
                                })?;
                            total = total
                                .checked_add(bytes)
                                .filter(|v| *v <= limits.max_expanded_bytes)
                                .ok_or_else(|| {
                                    "result archive exceeds expanded size limit".to_string()
                                })?;
                            if ratio_exceeded(total, compressed, limits.max_ratio)? {
                                return Err("result archive exceeds expansion ratio limit".into());
                            }
                            output
                                .write_all(&buffer[..read])
                                .map_err(|_| "unable to write extracted file")?;
                        }
                        if actual != *expected {
                            return Err("result archive entry size does not match metadata".into());
                        }
                        check_cancellation(cancellation)?;
                        Ok(())
                    },
                    publish_file,
                )?;
            }
            for (path, directory, _, _) in &entries {
                check_cancellation(cancellation)?;
                preflight_destination(&root, path, *directory)?;
            }
            check_cancellation(cancellation)?;
            commit_staged_overlay(
                &root,
                &transaction.stage,
                &transaction.backup,
                &entries,
                fault,
                cancellation,
                publication_gate,
            )
        })();
        if !result
            .as_ref()
            .is_err_and(|message| message.contains("partial publication"))
        {
            transaction.cleanup();
        }
        result
    }

    #[cfg(test)]
    pub(super) fn extract_with_commit_fault(
        &self,
        destination: &Path,
        limits: ArchiveLimits,
        fail_after: usize,
        fail_restore_a: bool,
    ) -> Result<(), String> {
        self.extract_impl(
            destination,
            limits,
            CommitFault {
                fail_after: Some(fail_after),
                fail_restore_a,
            },
            None,
            None,
        )
    }
}

fn validate_contents(
    archive: &DownloadedZip,
    entries: &[(PathBuf, bool, u64, u64)],
    limits: ArchiveLimits,
    compressed: u64,
    cancellation: Option<&AtomicBool>,
) -> Result<(), String> {
    check_cancellation(cancellation)?;
    let mut zip = ZipArchive::with_config(
        Config {
            archive_offset: ArchiveOffset::Known(0),
        },
        archive
            .reopen()
            .map_err(|_| "unable to open result archive")?,
    )
    .map_err(|_| "invalid result archive")?;
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    for (index, (_, directory, expected, packed)) in entries.iter().enumerate() {
        check_cancellation(cancellation)?;
        if *directory {
            continue;
        }
        let mut input = zip.by_index(index).map_err(|_| "invalid result archive")?;
        let mut actual = 0u64;
        loop {
            check_cancellation(cancellation)?;
            let read = input
                .read(&mut buffer)
                .map_err(|_| "invalid result archive")?;
            if read == 0 {
                break;
            }
            let bytes =
                u64::try_from(read).map_err(|_| "result archive exceeds expanded size limit")?;
            actual = actual
                .checked_add(bytes)
                .filter(|v| *v <= limits.max_entry_bytes)
                .ok_or_else(|| "result archive entry exceeds expanded size limit".to_string())?;
            total = total
                .checked_add(bytes)
                .filter(|v| *v <= limits.max_expanded_bytes)
                .ok_or_else(|| "result archive exceeds expanded size limit".to_string())?;
        }
        if actual != *expected {
            return Err("result archive entry size does not match metadata".into());
        }
        check_cancellation(cancellation)?;
        if ratio_exceeded(actual, *packed, limits.max_ratio)? {
            return Err("result archive exceeds expansion ratio limit".into());
        }
        // Defense in depth: actual metadata and per-entry checks imply this bound.
        if ratio_exceeded(total, compressed, limits.max_ratio)? {
            return Err("result archive exceeds expansion ratio limit".into());
        }
    }
    check_cancellation(cancellation)?;
    Ok(())
}
