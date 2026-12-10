#[cfg(feature = "legacy-office")]
use super::*;

#[cfg(feature = "legacy-office")]
pub(super) async fn extract_text_and_write_local(
    bytes: bytes::Bytes,
    kind: DocumentKind,
    root: &Path,
    stem: &str,
    office_workers: &OfficeWorkers,
    remaining: Duration,
) -> Result<(), DirectError> {
    let text = office_workers
        .convert_text(kind.suffix(), bytes, remaining)
        .await
        .map_err(|error| err(error.to_string()))?;
    write_legacy_text(root, stem, &text)
}

#[cfg(feature = "legacy-office")]
pub(super) fn native_output_bytes(
    route: &OfficialPdfOptions,
    service: &super::service::ResolvedService,
    document_limits: crate::DocumentLimitPolicy,
) -> usize {
    route
        .max_staged_text_bytes
        .min(service.office.output_bytes)
        .min(usize::try_from(document_limits.max_output_bytes).unwrap_or(usize::MAX))
}

#[cfg(feature = "legacy-office")]
static TEXT_TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "legacy-office")]
fn create_text_temp_file(current: &Dir) -> Result<(OsString, cap_std::fs::File), DirectError> {
    for _ in 0..32 {
        let name = OsString::from(format!(
            ".mineru-text-{}-{}",
            std::process::id(),
            TEXT_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let mut options = OpenOptions::new();
        options
            .write(true)
            .create_new(true)
            .follow(FollowSymlinks::No);
        #[cfg(windows)]
        {
            use cap_std::fs::OpenOptionsExt;
            use windows_sys::Win32::{Foundation::GENERIC_WRITE, Storage::FileSystem::DELETE};
            options.access_mode(GENERIC_WRITE | DELETE);
        }
        match current.open_with(&name, &options) {
            Ok(file) => return Ok((name, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(err("output file creation failed")),
        }
    }
    Err(err("output file creation failed"))
}

#[cfg(all(feature = "legacy-office", windows))]
fn replace_text_temp_file(
    current: &Dir,
    file: &cap_std::fs::File,
    target: &std::ffi::OsStr,
) -> std::io::Result<()> {
    use std::{
        mem::size_of,
        os::windows::{ffi::OsStrExt, io::AsRawHandle},
        ptr::copy_nonoverlapping,
    };
    use windows_sys::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{FILE_RENAME_INFO, FileRenameInfo, SetFileInformationByHandle},
    };

    let target: Vec<u16> = target.encode_wide().collect();
    let name_bytes = target
        .len()
        .checked_mul(size_of::<u16>())
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "target too long"))?;
    let name_offset = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let size = name_offset
        .checked_add(name_bytes)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "target too long"))?;
    let size_u32 = u32::try_from(size)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "target too long"))?;
    let mut info = vec![0u64; size.div_ceil(size_of::<u64>())];

    // SAFETY: `info` is aligned for FILE_RENAME_INFO and large enough for its variable name.
    let info = info.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    unsafe {
        (*info).Anonymous.ReplaceIfExists = true;
        (*info).RootDirectory = current.as_raw_handle() as HANDLE;
        (*info).FileNameLength = u32::try_from(name_bytes).map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "target too long")
        })?;
        copy_nonoverlapping(target.as_ptr(), (*info).FileName.as_mut_ptr(), target.len());
        if SetFileInformationByHandle(
            file.as_raw_handle() as HANDLE,
            FileRenameInfo,
            info.cast(),
            size_u32,
        ) == 0
        {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

/// Opens or creates `{root}/{stem}/office` with no-follow directory walks and atomically replaces
/// `{stem}.md` with the symlink-free descriptor-relative publication used for local text output.
#[cfg(feature = "legacy-office")]
pub(super) fn write_text_profile(
    root: &Path,
    stem: &str,
    profile: &str,
    text: &[u8],
) -> Result<(), DirectError> {
    let (anchor, mut names) = anchor_and_names(root)?;
    names.extend([stem.into(), profile.into()]);
    let mut current = Dir::open_ambient_dir(anchor, ambient_authority())?;
    for name in &names {
        match current.symlink_metadata(name) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(err("output path component is not a directory"));
                }
                current = current.open_dir_nofollow(name)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                current
                    .create_dir(name)
                    .map_err(|_| err("output directory creation failed"))?;
                current = current.open_dir_nofollow(name)?;
            }
            Err(e) => return Err(e.into()),
        }
    }
    let target = OsString::from(format!("{stem}.md"));
    match current.symlink_metadata(&target) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => {
            return Err(err("output file creation failed"));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(err("output file creation failed")),
    }

    let (temporary, mut file) = create_text_temp_file(&current)?;
    let write_result = file
        .write_all(text)
        .and_then(|_| file.flush())
        .map_err(|_| err("output write failed"));
    #[cfg(windows)]
    let result = write_result.and_then(|()| {
        replace_text_temp_file(&current, &file, &target)
            .map_err(|_| err("output file replacement failed"))
    });
    #[cfg(windows)]
    drop(file);
    #[cfg(not(windows))]
    let result = write_result.and_then(|()| {
        drop(file);
        current
            .rename(&temporary, &current, &target)
            .map_err(|_| err("output file replacement failed"))
    });
    if result.is_err() {
        let _ = current.remove_file(&temporary);
    }
    result
}

#[cfg(feature = "legacy-office")]
fn write_legacy_text(root: &Path, stem: &str, text: &[u8]) -> Result<(), DirectError> {
    write_text_profile(root, stem, "office", text)
}

#[cfg(feature = "legacy-office")]
pub(super) fn write_native_text(root: &Path, stem: &str, text: &[u8]) -> Result<(), DirectError> {
    write_text_profile(root, stem, "native", text)
}
