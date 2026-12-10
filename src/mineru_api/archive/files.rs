use std::{
    io::Write,
    sync::atomic::{AtomicU64, Ordering},
};

use cap_fs_ext::{FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, OpenOptions};

pub(super) static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(super) fn create_temp_file(
    parent: &Dir,
) -> Result<(std::ffi::OsString, cap_std::fs::File), String> {
    for _ in 0..32 {
        let name = std::ffi::OsString::from(format!(
            ".mineru-extract-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let mut options = OpenOptions::new();
        options
            .write(true)
            .create_new(true)
            .follow(FollowSymlinks::No);
        match parent.open_with(&name, &options) {
            Ok(file) => return Ok((name, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err("unable to safely create extracted file".into()),
        }
    }
    Err("unable to safely create extracted file".into())
}

pub(super) fn write_temp_file(
    parent: &Dir,
    leaf: &std::ffi::OsStr,
    writer: impl FnOnce(&mut cap_std::fs::File) -> Result<(), String>,
    publisher: impl FnOnce(&Dir, &std::ffi::OsStr, &std::ffi::OsStr) -> Result<(), String>,
) -> Result<(), String> {
    let (temp, mut output) = create_temp_file(parent)?;
    let write_result = writer(&mut output).and_then(|_| {
        output
            .flush()
            .map_err(|_| "unable to write extracted file".to_string())
    });
    drop(output);
    let result = write_result.and_then(|_| publisher(parent, &temp, leaf));
    if result.is_err() {
        let _ = parent.remove_file(&temp);
    }
    result
}

pub(super) fn publish_file(
    parent: &Dir,
    temp: &std::ffi::OsStr,
    leaf: &std::ffi::OsStr,
) -> Result<(), String> {
    match parent.symlink_metadata(leaf) {
        Ok(meta) if meta.is_dir() || (!meta.is_file() && !meta.file_type().is_symlink()) => {
            return Err("output path contains a directory or special file".into());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err("unable to inspect output path".into()),
    }
    parent
        .rename(temp, parent, leaf)
        .map_err(|_| "unable to publish extracted file".into())
}
