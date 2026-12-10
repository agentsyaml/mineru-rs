use std::{
    collections::HashSet,
    path::{Component, Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use super::{
    files::TEMP_COUNTER,
    paths::{ensure_directory, existing_parent, relative_parts},
};
use cap_fs_ext::DirExt;
use cap_std::fs::Dir;

#[derive(Clone, Copy, Default)]
pub(super) struct CommitFault {
    #[cfg(test)]
    pub(super) fail_after: Option<usize>,
    #[cfg(test)]
    pub(super) fail_restore_a: bool,
}

pub(super) struct ExtractionTransaction {
    root: Dir,
    name: std::ffi::OsString,
    pub(super) stage: Dir,
    pub(super) backup: Dir,
}

impl ExtractionTransaction {
    pub(super) fn new(root: &Dir, entries: &[(PathBuf, bool, u64, u64)]) -> Result<Self, String> {
        let cleanup_root = root.try_clone().map_err(|_| "unable to open output root")?;
        let reserved: HashSet<_> = entries
            .iter()
            .filter_map(|(path, _, _, _)| path.components().next())
            .filter_map(|component| match component {
                Component::Normal(name) => Some(name.to_string_lossy().to_lowercase()),
                _ => None,
            })
            .collect();
        for _ in 0..reserved.len().saturating_add(32) {
            let name = std::ffi::OsString::from(format!(
                ".mineru-archive-{}-{}",
                std::process::id(),
                TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            if reserved.contains(&name.to_string_lossy().to_lowercase()) {
                continue;
            }
            #[cfg(unix)]
            let create_result = {
                use cap_std::fs::DirBuilderExt;
                let mut builder = cap_std::fs::DirBuilder::new();
                builder.mode(0o700);
                root.create_dir_with(&name, &builder)
            };
            #[cfg(not(unix))]
            let create_result = root.create_dir(&name);
            match create_result {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err("unable to safely create extraction transaction".into()),
            }
            let transaction = match root.open_dir_nofollow(&name) {
                Ok(transaction) => transaction,
                Err(_) => {
                    let _ = root.remove_dir(&name);
                    return Err("unable to safely create extraction transaction".into());
                }
            };
            let directories = (|| {
                transaction
                    .create_dir("stage")
                    .map_err(|_| "unable to safely create extraction transaction")?;
                transaction
                    .create_dir("backup")
                    .map_err(|_| "unable to safely create extraction transaction")?;
                let stage = transaction
                    .open_dir_nofollow("stage")
                    .map_err(|_| "unable to safely create extraction transaction")?;
                let backup = transaction
                    .open_dir_nofollow("backup")
                    .map_err(|_| "unable to safely create extraction transaction")?;
                Ok::<_, String>((stage, backup))
            })();
            drop(transaction);
            return match directories {
                Ok((stage, backup)) => Ok(Self {
                    root: cleanup_root,
                    name,
                    stage,
                    backup,
                }),
                Err(error) => {
                    let _ = root.remove_dir_all(&name);
                    Err(error)
                }
            };
        }
        Err("unable to safely create extraction transaction".into())
    }

    pub(super) fn cleanup(self) {
        let Self {
            root,
            name,
            stage,
            backup,
        } = self;
        drop(stage);
        drop(backup);
        let _ = root.remove_dir_all(name);
    }
}

struct CommitState<'a> {
    root: &'a Dir,
    backup: &'a Dir,
    installed: Vec<PathBuf>,
    backed_up: Vec<PathBuf>,
    created_dirs: Vec<PathBuf>,
    publications: usize,
    cancellation: Option<&'a AtomicBool>,
    #[cfg_attr(not(test), allow(dead_code))] // test fault-injection plumbing
    fault: CommitFault,
}

impl CommitState<'_> {
    fn published(&mut self) -> Result<(), String> {
        check_cancellation(self.cancellation)?;
        self.publications += 1;
        #[cfg(test)]
        if self.fault.fail_after == Some(self.publications) {
            return Err("unable to publish extracted file".into());
        }
        Ok(())
    }

    fn ensure_directory(&mut self, path: &Path) -> Result<Dir, String> {
        check_cancellation(self.cancellation)?;
        let mut dir = self
            .root
            .try_clone()
            .map_err(|_| "unable to open output root")?;
        let mut current = PathBuf::new();
        for part in path.components() {
            let Component::Normal(name) = part else {
                return Err("result archive has an unsafe path".into());
            };
            current.push(name);
            match dir.symlink_metadata(name) {
                Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {}
                Ok(_) => return Err("output path contains a symlink or non-directory".into()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    check_cancellation(self.cancellation)?;
                    dir.create_dir(name)
                        .map_err(|_| "unable to create output directory")?;
                    self.created_dirs.push(current.clone());
                    self.published()?;
                }
                Err(_) => return Err("unable to inspect output path".into()),
            }
            dir = dir
                .open_dir_nofollow(name)
                .map_err(|_| "output path contains a symlink or non-directory")?;
        }
        Ok(dir)
    }

    fn install(&mut self, stage: &Dir, path: &Path) -> Result<(), String> {
        check_cancellation(self.cancellation)?;
        let leaf = path
            .file_name()
            .ok_or_else(|| "result archive has an unsafe path".to_string())?;
        let parent_path = path.parent().unwrap_or(Path::new(""));
        let destination_parent = self.ensure_directory(parent_path)?;
        let staged_parent = ensure_directory(stage, parent_path)?;
        match destination_parent.symlink_metadata(leaf) {
            Ok(meta) if meta.is_dir() || (!meta.is_file() && !meta.file_type().is_symlink()) => {
                return Err("output path contains a directory or special file".into());
            }
            Ok(_) => {
                let backup_parent = ensure_directory(self.backup, parent_path)
                    .map_err(|_| "unable to prepare publication rollback")?;
                destination_parent
                    .rename(leaf, &backup_parent, leaf)
                    .map_err(|_| "unable to prepare publication rollback")?;
                self.backed_up.push(path.to_path_buf());
                self.published()?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err("unable to inspect output path".into()),
        }
        check_cancellation(self.cancellation)?;
        staged_parent
            .rename(leaf, &destination_parent, leaf)
            .map_err(|_| "unable to publish extracted file")?;
        self.installed.push(path.to_path_buf());
        self.published()
    }

    fn rollback(&mut self) -> bool {
        let mut succeeded = true;
        for path in self.installed.iter().rev() {
            succeeded &= remove_relative_file(self.root, path).is_ok();
        }
        for path in self.backed_up.iter().rev() {
            #[cfg(test)]
            let restore = if self.fault.fail_restore_a && path == Path::new("a") {
                Err(())
            } else {
                restore_relative_file(self.backup, self.root, path)
            };
            #[cfg(not(test))]
            let restore = restore_relative_file(self.backup, self.root, path);
            succeeded &= restore.is_ok();
        }
        for path in self.created_dirs.iter().rev() {
            succeeded &= remove_relative_directory(self.root, path).is_ok();
        }
        succeeded
    }
}

pub(super) fn commit_staged_overlay(
    root: &Dir,
    stage: &Dir,
    backup: &Dir,
    entries: &[(PathBuf, bool, u64, u64)],
    fault: CommitFault,
    cancellation: Option<&AtomicBool>,
    publication_gate: Option<&Mutex<()>>,
) -> Result<(), String> {
    // The cancellation guard takes this lock before setting the flag; hold it through every
    // public rename so cancellation and publication have one linearization point.
    let _publication_gate =
        publication_gate.map(|gate| gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
    let mut state = CommitState {
        root,
        backup,
        installed: Vec::new(),
        backed_up: Vec::new(),
        created_dirs: Vec::new(),
        publications: 0,
        cancellation,
        fault,
    };
    let result = (|| {
        check_cancellation(cancellation)?;
        for (path, directory, _, _) in entries {
            if *directory {
                state.ensure_directory(path)?;
            } else {
                state.install(stage, path)?;
            }
        }
        Ok(())
    })();
    match result {
        Ok(()) => match check_cancellation(cancellation) {
            Ok(()) => Ok(()),
            Err(error) if state.rollback() => Err(error),
            Err(_) => Err("partial publication: unable to fully roll back result archive".into()),
        },
        Err(error) if state.rollback() => Err(error),
        Err(_) => Err("partial publication: unable to fully roll back result archive".into()),
    }
}

fn remove_relative_file(root: &Dir, path: &Path) -> Result<(), ()> {
    let (parts, leaf) = relative_parts(path).map_err(|_| ())?;
    existing_parent(root, &parts)
        .map_err(|_| ())?
        .remove_file(leaf)
        .map_err(|_| ())
}

fn restore_relative_file(backup: &Dir, root: &Dir, path: &Path) -> Result<(), ()> {
    let (parts, leaf) = relative_parts(path).map_err(|_| ())?;
    let backup_parent = existing_parent(backup, &parts).map_err(|_| ())?;
    let destination_parent = existing_parent(root, &parts).map_err(|_| ())?;
    backup_parent
        .rename(leaf, &destination_parent, leaf)
        .map_err(|_| ())
}

fn remove_relative_directory(root: &Dir, path: &Path) -> Result<(), ()> {
    let (parts, leaf) = relative_parts(path).map_err(|_| ())?;
    existing_parent(root, &parts)
        .map_err(|_| ())?
        .remove_dir(leaf)
        .map_err(|_| ())
}

pub(super) fn check_cancellation(cancellation: Option<&AtomicBool>) -> Result<(), String> {
    if cancellation.is_some_and(|flag| flag.load(Ordering::Acquire)) {
        Err("operation cancelled".into())
    } else {
        Ok(())
    }
}
