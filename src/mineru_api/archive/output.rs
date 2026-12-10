#[cfg(windows)]
use std::path::PathBuf;
use std::{
    io::{Read, Write},
    path::{Component, Path},
    sync::{Mutex, atomic::AtomicBool},
};

use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
#[cfg(not(windows))]
use cap_primitives::fs::open_dir_nofollow;
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};

use super::{
    commit::check_cancellation,
    files::{publish_file, write_temp_file},
    paths::{existing_parent, relative_parts},
};

#[cfg(windows)]
fn windows_output_root_parts(path: &Path) -> Result<(PathBuf, Vec<Component<'_>>), String> {
    use std::path::Prefix;

    let mut components = path.components();
    let mut parts = Vec::new();
    let anchor = match components.next() {
        Some(Component::Prefix(prefix)) => {
            let mut anchor = PathBuf::from(prefix.as_os_str());
            match (prefix.kind(), components.next()) {
                (Prefix::Disk(_), Some(root @ Component::RootDir)) => {
                    anchor.push(root.as_os_str());
                }
                (Prefix::UNC(server, share), Some(root @ Component::RootDir))
                    if !server.is_empty() && !share.is_empty() =>
                {
                    anchor.push(root.as_os_str());
                }
                (Prefix::UNC(server, share), None) if !server.is_empty() && !share.is_empty() => {}
                _ => return Err("output root is unsafe".into()),
            }
            anchor
        }
        Some(Component::RootDir | Component::ParentDir) => {
            return Err("output root is unsafe".into());
        }
        Some(component @ (Component::Normal(_) | Component::CurDir)) => {
            parts.push(component);
            PathBuf::from(".")
        }
        None => PathBuf::from("."),
    };
    for component in components {
        match component {
            Component::Normal(_) | Component::CurDir => parts.push(component),
            _ => return Err("output root is unsafe".into()),
        }
    }
    Ok((anchor, parts))
}

fn open_output_root(path: &Path, create: bool) -> Result<Dir, String> {
    #[cfg(windows)]
    let (anchor, components) = windows_output_root_parts(path)?;
    #[cfg(not(windows))]
    let components: Vec<_> = path.components().collect();
    #[cfg(not(windows))]
    if components
        .iter()
        .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
    {
        return Err("output root is unsafe".into());
    }
    #[cfg(not(windows))]
    let anchor = if path.is_absolute() { "/" } else { "." };
    let mut root = Dir::open_ambient_dir(anchor, ambient_authority())
        .map_err(|_| "unable to open output root")?;
    #[cfg(not(windows))]
    let alias = cfg!(target_os = "macos")
        && matches!(components.as_slice(), [Component::RootDir, Component::Normal(x), ..] if *x == "tmp" || *x == "var");
    #[cfg(not(windows))]
    if alias {
        root = Dir::from_std_file(
            open_dir_nofollow(&root.into_std_file(), Path::new("private"))
                .map_err(|_| "unable to open output root")?,
        );
    }
    for component in components {
        if let Component::Normal(name) = component {
            match root.symlink_metadata(name) {
                Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {}
                Ok(_) => return Err("output root contains a symlink or non-directory".into()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && create => root
                    .create_dir(name)
                    .map_err(|_| "unable to create output root")?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Err("output root is missing".into());
                }
                Err(_) => return Err("unable to inspect output root".into()),
            }
            root = root
                .open_dir_nofollow(name)
                .map_err(|_| "unable to open output root")?;
        }
    }
    Ok(root)
}
pub(super) fn output_root(path: &Path) -> Result<Dir, String> {
    open_output_root(path, true)
}

/// Creates and validates the root without exposing the capability outside this module.
pub(in crate::mineru_api) fn preflight_output_root(path: &Path) -> Result<(), String> {
    drop(output_root(path)?);
    Ok(())
}

pub(in crate::mineru_api) fn read_relative_capped(
    root: &Path,
    relative: &Path,
    cap: usize,
) -> Result<Vec<u8>, String> {
    let root = open_output_root(root, false)?;
    let (parts, leaf) = relative_parts(relative)?;
    let parent = existing_parent(&root, &parts)?;
    match parent.symlink_metadata(leaf) {
        Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {}
        Ok(_) => return Err("output path is not a regular file".into()),
        Err(_) => return Err("output path is missing".into()),
    }
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    let mut file = parent
        .open_with(leaf, &options)
        .map_err(|_| "unable to open output file")?;
    let mut out = Vec::with_capacity(cap.min(8192));
    let mut buffer = [0u8; 8192];
    while out.len() < cap {
        let amount = buffer.len().min(cap - out.len());
        let read = file
            .read(&mut buffer[..amount])
            .map_err(|_| "unable to read output file")?;
        if read == 0 {
            return Ok(out);
        }
        out.extend_from_slice(&buffer[..read]);
    }
    let mut probe = [0u8; 1];
    if file
        .read(&mut probe)
        .map_err(|_| "unable to read output file")?
        != 0
    {
        return Err("output file exceeds size limit".into());
    }
    Ok(out)
}

pub(in crate::mineru_api) fn write_relative_atomic(
    root: &Path,
    relative: &Path,
    bytes: &[u8],
) -> Result<(), String> {
    write_relative_atomic_cancellable(root, relative, bytes, None, None)
}

pub(in crate::mineru_api) fn write_relative_atomic_cancellable(
    root: &Path,
    relative: &Path,
    bytes: &[u8],
    cancellation: Option<&AtomicBool>,
    publication_gate: Option<&Mutex<()>>,
) -> Result<(), String> {
    check_cancellation(cancellation)?;
    if cancellation.is_some() && publication_gate.is_none() {
        return Err("cancellation publication gate unavailable".into());
    }
    let root = open_output_root(root, false)?;
    let (parts, leaf) = relative_parts(relative)?;
    let parent = existing_parent(&root, &parts)?;
    write_temp_file(
        &parent,
        leaf,
        |file| {
            file.write_all(bytes)
                .map_err(|_| "unable to write output file".into())
        },
        |parent, temp, leaf| {
            // The final rename must be ordered with the cancellation guard, not just preceded by
            // an atomic flag load.
            let _publication_gate = publication_gate
                .map(|gate| gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
            check_cancellation(cancellation)?;
            publish_file(parent, temp, leaf)
        },
    )
}
