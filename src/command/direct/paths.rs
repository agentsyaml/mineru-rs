use super::*;

#[cfg(unix)]
pub(super) fn absolute(path: &Path) -> Result<PathBuf, DirectError> {
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::RootDir => out.push(c.as_os_str()),
            Component::Normal(x) => out.push(x),
            Component::CurDir => {}
            Component::ParentDir => return Err(err("paths must not contain parent traversal")),
            Component::Prefix(_) => return Err(err("unsupported path")),
        }
    }
    #[cfg(target_os = "macos")]
    {
        if out.starts_with("/tmp") || out.starts_with("/var") {
            out = Path::new("/private").join(out.strip_prefix("/").unwrap());
        }
    }
    Ok(out)
}
#[cfg(windows)]
pub(super) fn absolute(path: &Path) -> Result<PathBuf, DirectError> {
    use std::path::Prefix;

    if let Some(Component::Prefix(prefix)) = path.components().next() {
        match prefix.kind() {
            Prefix::Disk(_) | Prefix::UNC(_, _) if !path.is_absolute() => {
                return Err(err("drive-relative paths are unsupported"));
            }
            Prefix::Disk(_) | Prefix::UNC(_, _) => {}
            _ => return Err(err("device namespace paths are unsupported")),
        }
    }
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(_) | Prefix::UNC(_, _) => out.push(c.as_os_str()),
                _ => return Err(err("device namespace paths are unsupported")),
            },
            Component::RootDir => out.push(c.as_os_str()),
            Component::Normal(x) => out.push(x),
            Component::CurDir => {}
            Component::ParentDir => return Err(err("paths must not contain parent traversal")),
        }
    }
    if !out.is_absolute() {
        return Err(err("unsupported path"));
    }
    Ok(out)
}
#[cfg(not(any(unix, windows)))]
pub(super) fn absolute(_path: &Path) -> Result<PathBuf, DirectError> {
    Err(err("direct paths are unsupported on this platform"))
}

#[cfg(unix)]
pub(super) fn anchor_and_names(path: &Path) -> Result<(PathBuf, Vec<OsString>), DirectError> {
    let mut components = path.components();
    let Some(Component::RootDir) = components.next() else {
        return Err(err("path is not absolute"));
    };
    let names = components
        .map(|c| match c {
            Component::Normal(name) => Ok(name.to_owned()),
            _ => Err(err("invalid absolute path")),
        })
        .collect::<Result<_, _>>()?;
    Ok((PathBuf::from("/"), names))
}
#[cfg(windows)]
pub(super) fn anchor_and_names(path: &Path) -> Result<(PathBuf, Vec<OsString>), DirectError> {
    use std::path::Prefix;

    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return Err(err("path has no filesystem prefix"));
    };
    match prefix.kind() {
        Prefix::Disk(_) | Prefix::UNC(_, _) => {}
        _ => return Err(err("device namespace paths are unsupported")),
    }
    let mut anchor = PathBuf::from(prefix.as_os_str());
    match (prefix.kind(), components.next()) {
        (Prefix::Disk(_), Some(root @ Component::RootDir))
        | (Prefix::UNC(_, _), Some(root @ Component::RootDir)) => {
            anchor.push(root.as_os_str());
        }
        (Prefix::UNC(_, _), None) => {}
        (Prefix::Disk(_), _) => return Err(err("drive-relative paths are unsupported")),
        _ => return Err(err("invalid absolute path")),
    }
    let names = components
        .map(|c| match c {
            Component::Normal(name) => Ok(name.to_owned()),
            _ => Err(err("invalid absolute path")),
        })
        .collect::<Result<_, _>>()?;
    Ok((anchor, names))
}
#[cfg(not(any(unix, windows)))]
pub(super) fn anchor_and_names(_path: &Path) -> Result<(PathBuf, Vec<OsString>), DirectError> {
    Err(err("direct paths are unsupported on this platform"))
}

pub(super) fn open_dir(path: &Path) -> Result<Dir, DirectError> {
    let (anchor, names) = anchor_and_names(path)?;
    let mut dir = Dir::open_ambient_dir(anchor, ambient_authority())?;
    for name in names {
        dir = dir.open_dir_nofollow(name)?;
    }
    Ok(dir)
}

#[cfg(unix)]
pub(super) fn same_dir(a: &Dir, b: &Dir) -> std::io::Result<bool> {
    let a = a.dir_metadata()?;
    let b = b.dir_metadata()?;
    Ok(a.dev() == b.dev() && a.ino() == b.ino())
}
#[cfg(windows)]
pub(super) fn same_dir(a: &Dir, b: &Dir) -> std::io::Result<bool> {
    use std::{
        mem::{MaybeUninit, size_of},
        os::windows::io::AsRawHandle,
    };
    use windows_sys::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{FILE_ID_INFO, FileIdInfo, GetFileInformationByHandleEx},
    };

    fn identity(dir: &Dir) -> std::io::Result<(u64, [u8; 16])> {
        let mut info = MaybeUninit::<FILE_ID_INFO>::uninit();
        // SAFETY: `info` is sized for FileIdInfo and initialized only on API success.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                dir.as_raw_handle() as HANDLE,
                FileIdInfo,
                info.as_mut_ptr().cast(),
                size_of::<FILE_ID_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: a successful call initialized the complete FILE_ID_INFO buffer.
        let info = unsafe { info.assume_init() };
        Ok((info.VolumeSerialNumber, info.FileId.Identifier))
    }

    Ok(identity(a)? == identity(b)?)
}
#[cfg(not(any(unix, windows)))]
pub(super) fn same_dir(_a: &Dir, _b: &Dir) -> std::io::Result<bool> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "directory identity is unsupported on this platform",
    ))
}
