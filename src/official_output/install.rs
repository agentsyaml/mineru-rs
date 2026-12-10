use super::cleanup::Backup;
use super::paths::{COUNTER, open_child_nofollow};
use super::validate::io;
use crate::{VlmError, VlmResult};
use cap_std::fs::Dir;
use std::{
    sync::atomic::Ordering,
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) fn install_stage_in(
    stage_parent_handle: &Dir,
    stage_name: &std::ffi::OsStr,
    directory_handle: &Dir,
    target_name: &std::ffi::OsStr,
) -> VlmResult<Option<Backup>> {
    let target_exists = match directory_handle.symlink_metadata(target_name) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(VlmError::InvalidInput(
                "official output target became a symlink during installation".into(),
            ));
        }
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(io(error)),
    };
    // Keep the parent capabilities before moving the target. Every fallible operation after the
    // rename rolls the original target back without ever following or deleting a public path.
    let backup_parent = stage_parent_handle.try_clone().map_err(io)?;
    let backup_directory_parent = stage_parent_handle.try_clone().map_err(io)?;
    let backup = if target_exists {
        let backup = format!(
            ".vlm-backup-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            COUNTER.fetch_add(1, Ordering::Relaxed),
        );
        let backup_name = std::ffi::OsString::from(backup);
        if let Err(error) = directory_handle.rename(target_name, stage_parent_handle, &backup_name)
        {
            return Err(io(error));
        }
        let directory = match open_child_nofollow(backup_directory_parent, &backup_name) {
            Ok(directory) => directory,
            Err(error) => {
                return rollback_target(
                    stage_parent_handle,
                    &backup_name,
                    directory_handle,
                    target_name,
                    error,
                );
            }
        };
        Some(Backup {
            directory,
            parent: backup_parent,
            name: backup_name,
        })
    } else {
        None
    };
    if let Err(error) = stage_parent_handle.rename(stage_name, directory_handle, target_name) {
        let install_error = error.to_string();
        if let Some(backup) = backup {
            let Backup {
                name, directory, ..
            } = backup;
            drop(directory);
            if let Err(rollback_error) =
                stage_parent_handle.rename(&name, directory_handle, target_name)
            {
                return Err(VlmError::Io {
                    operation: "official output rollback",
                    message: format!(
                        "install failed: {install_error}; restoring previous vlm failed: {rollback_error}"
                    ),
                });
            }
        }
        return Err(VlmError::Io {
            operation: "official output install",
            message: install_error,
        });
    }
    // Publication is committed once stage has been installed. The caller retains descriptor
    // capabilities and detaches any potentially large backup cleanup.
    Ok(backup)
}

fn rollback_target<T>(
    stage_parent_handle: &Dir,
    backup_name: &std::ffi::OsStr,
    directory_handle: &Dir,
    target_name: &std::ffi::OsStr,
    error: VlmError,
) -> VlmResult<T> {
    match stage_parent_handle.rename(backup_name, directory_handle, target_name) {
        Ok(()) => Err(error),
        Err(rollback_error) => Err(VlmError::Io {
            operation: "official output rollback",
            message: format!(
                "install failed: {error}; restoring previous vlm failed: {rollback_error}"
            ),
        }),
    }
}
