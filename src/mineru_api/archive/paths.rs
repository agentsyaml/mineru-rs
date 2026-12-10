use std::path::{Component, Path, PathBuf};

use cap_fs_ext::DirExt;
use cap_std::fs::Dir;

pub(super) fn archive_path(name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || name.contains('\\') || name.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err("result archive has an unsafe path".into());
    }
    let segments: Vec<_> = name.split('/').collect();
    if segments
        .iter()
        .any(|segment| *segment == "." || *segment == "..")
        || segments.iter().enumerate().any(|(index, segment)| {
            segment.is_empty()
                && (index != segments.len() - 1 || !name.ends_with('/') || segments.len() < 2)
        })
    {
        return Err("result archive has an unsafe path".into());
    }
    let path = Path::new(name);
    if path.is_absolute() || matches!(path.components().next(), Some(Component::Prefix(_))) {
        return Err("result archive has an unsafe path".into());
    }
    let mut result = PathBuf::new();
    for component in path.components() {
        let Component::Normal(part) = component else {
            return Err("result archive has an unsafe path".into());
        };
        let text = part
            .to_str()
            .ok_or_else(|| "result archive has an unsafe path".to_string())?;
        let upper = text.split('.').next().unwrap_or(text).to_ascii_uppercase();
        if text.contains(['<', '>', ':', '"', '|', '?', '*'])
            || text.ends_with(['.', ' '])
            || matches!(
                upper.as_str(),
                "CON"
                    | "PRN"
                    | "AUX"
                    | "NUL"
                    | "COM1"
                    | "COM2"
                    | "COM3"
                    | "COM4"
                    | "COM5"
                    | "COM6"
                    | "COM7"
                    | "COM8"
                    | "COM9"
                    | "LPT1"
                    | "LPT2"
                    | "LPT3"
                    | "LPT4"
                    | "LPT5"
                    | "LPT6"
                    | "LPT7"
                    | "LPT8"
                    | "LPT9"
            )
        {
            return Err("result archive has an unsafe path".into());
        }
        result.push(part);
    }
    if result.as_os_str().is_empty() {
        Err("result archive has an unsafe path".into())
    } else {
        Ok(result)
    }
}

pub(super) fn relative_parts(
    path: &Path,
) -> Result<(Vec<&std::ffi::OsStr>, &std::ffi::OsStr), String> {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) if !part.is_empty() => parts.push(part),
            _ => return Err("relative path is unsafe".into()),
        }
    }
    let leaf = parts.pop().ok_or("relative path is unsafe")?;
    Ok((parts, leaf))
}

pub(super) fn existing_parent(root: &Dir, parts: &[&std::ffi::OsStr]) -> Result<Dir, String> {
    let mut dir = root.try_clone().map_err(|_| "unable to open output root")?;
    for part in parts {
        match dir.symlink_metadata(part) {
            Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {}
            Ok(_) => return Err("output path contains a symlink or non-directory".into()),
            Err(_) => return Err("output path is missing".into()),
        }
        dir = dir
            .open_dir_nofollow(part)
            .map_err(|_| "unable to open output path")?;
    }
    Ok(dir)
}

pub(super) fn split_parent<'a>(
    root: &Dir,
    path: &'a Path,
) -> Result<(Dir, &'a std::ffi::OsStr), String> {
    let leaf = path
        .file_name()
        .ok_or_else(|| "result archive has an unsafe path".to_string())?;
    let parent = path.parent().unwrap_or(Path::new(""));
    Ok((ensure_directory(root, parent)?, leaf))
}
pub(super) fn ensure_directory(root: &Dir, path: &Path) -> Result<Dir, String> {
    let mut dir = root.try_clone().map_err(|_| "unable to open output root")?;
    for part in path.components() {
        let Component::Normal(name) = part else {
            return Err("result archive has an unsafe path".into());
        };
        match dir.symlink_metadata(name) {
            Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {}
            Ok(_) => return Err("output path contains a symlink or non-directory".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => dir
                .create_dir(name)
                .map_err(|_| "unable to create output directory")?,
            Err(_) => return Err("unable to inspect output path".into()),
        }
        dir = dir
            .open_dir_nofollow(name)
            .map_err(|_| "output path contains a symlink or non-directory")?;
    }
    Ok(dir)
}
pub(super) fn preflight_destination(
    root: &Dir,
    path: &Path,
    directory: bool,
) -> Result<(), String> {
    let leaf = path
        .file_name()
        .ok_or_else(|| "result archive has an unsafe path".to_string())?;
    let mut dir = root.try_clone().map_err(|_| "unable to open output root")?;
    for part in path.parent().unwrap_or(Path::new("")).components() {
        let Component::Normal(name) = part else {
            return Err("result archive has an unsafe path".into());
        };
        match dir.symlink_metadata(name) {
            Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {
                dir = dir
                    .open_dir_nofollow(name)
                    .map_err(|_| "output path contains a symlink")?
            }
            Ok(_) => return Err("output path contains a symlink or non-directory".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err("unable to inspect output path".into()),
        }
    }
    match dir.symlink_metadata(leaf) {
        Ok(meta)
            if meta.file_type().is_symlink()
                || (directory && !meta.is_dir())
                || (!directory && !meta.is_file()) =>
        {
            Err("output path contains a symlink or special file".into())
        }
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("unable to inspect output path".into()),
    }
}
