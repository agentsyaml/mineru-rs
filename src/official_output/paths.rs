use super::stage::OfficialOutputTarget;
use super::validate::io;
use crate::{VlmError, VlmResult};
use cap_primitives::fs::{open_ambient_dir, open_dir_nofollow};
use cap_std::{ambient_authority, fs::Dir};
use std::{
    io::Write,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) static COUNTER: AtomicU64 = AtomicU64::new(0);
pub(super) fn write_bytes_in(
    directory: &Dir,
    name: impl AsRef<Path>,
    bytes: &[u8],
) -> VlmResult<()> {
    let mut file = directory.create(name).map_err(io)?;
    file.write_all(bytes).map_err(io)
}
fn sibling(parent: &Path, kind: &str) -> PathBuf {
    parent.join(format!(
        ".vlm-{kind}-{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ))
}

pub(super) fn sibling_name(kind: &str) -> std::ffi::OsString {
    sibling(Path::new(""), kind)
        .file_name()
        .expect("sibling name")
        .to_os_string()
}
pub(super) struct OutputTree {
    pub(super) directory: Dir,
    pub(super) target: PathBuf,
}

impl OutputTree {
    pub(super) fn open(
        root: &Path,
        stem: &str,
        target_name: OfficialOutputTarget,
    ) -> VlmResult<Self> {
        let root_dir = open_or_create_root(root)?;
        if root_dir.symlink_metadata(stem).is_err() {
            root_dir.create_dir(stem).map_err(io)?;
        }
        let directory = open_child_nofollow(root_dir, std::ffi::OsStr::new(stem))?;
        Ok(Self {
            directory,
            target: root.join(stem).join(target_name.name()),
        })
    }
}
pub(crate) fn open_or_create_root(path: &Path) -> VlmResult<Dir> {
    #[cfg(windows)]
    let (start, skip) = windows_root_anchor(path)?;
    #[cfg(not(windows))]
    let start = if path.is_absolute() {
        PathBuf::from("/")
    } else {
        PathBuf::from(".")
    };
    let components: Vec<_> = path.components().collect();
    #[cfg(not(windows))]
    let skip = 0;
    let mut dir = Dir::from_std_file(open_ambient_dir(&start, ambient_authority()).map_err(io)?);
    let macos_private_alias = cfg!(target_os = "macos")
        && matches!(components.as_slice(), [Component::RootDir, Component::Normal(name), ..] if *name == "var" || *name == "tmp");
    if macos_private_alias {
        dir = open_child_nofollow(dir, "private")?;
    }
    for (index, component) in components.into_iter().enumerate().skip(skip) {
        match component {
            Component::RootDir | Component::CurDir => continue,
            Component::ParentDir => {
                return Err(VlmError::InvalidInput(
                    "output root must not contain parent traversal".into(),
                ));
            }
            Component::Prefix(_) => {
                return Err(VlmError::InvalidInput("unsupported output root".into()));
            }
            Component::Normal(name) => {
                // macOS's /var and /tmp are fixed /private system aliases, not
                // caller-controlled output component.
                if macos_private_alias && index == 1 {
                    dir = open_child_nofollow(dir, name)?;
                    continue;
                }
                if dir.symlink_metadata(name).is_err() {
                    dir.create_dir(name).map_err(io)?;
                }
                dir = open_child_nofollow(dir, name)?;
            }
        }
    }
    Ok(dir)
}
#[cfg(windows)]
pub(super) fn windows_root_anchor(path: &Path) -> VlmResult<(PathBuf, usize)> {
    use std::path::Prefix;

    let components: Vec<_> = path.components().collect();
    let Some(Component::Prefix(prefix)) = components.first() else {
        if matches!(components.first(), Some(Component::RootDir)) {
            return Err(VlmError::InvalidInput(
                "Windows output root must include a drive or UNC share".into(),
            ));
        }
        return Ok((PathBuf::from("."), 0));
    };
    match prefix.kind() {
        Prefix::Disk(_) | Prefix::UNC(_, _) if path.is_absolute() => {
            let mut anchor = PathBuf::from(prefix.as_os_str());
            anchor.push(std::path::MAIN_SEPARATOR_STR);
            let skip = 1 + usize::from(matches!(components.get(1), Some(Component::RootDir)));
            Ok((anchor, skip))
        }
        Prefix::Disk(_) | Prefix::UNC(_, _) => Err(VlmError::InvalidInput(
            "drive-relative output roots are unsupported".into(),
        )),
        Prefix::DeviceNS(_) => Err(VlmError::InvalidInput(
            "Windows device namespace output roots are unsupported".into(),
        )),
        Prefix::Verbatim(_) | Prefix::VerbatimDisk(_) | Prefix::VerbatimUNC(_, _) => Err(
            VlmError::InvalidInput("Windows verbatim output roots are unsupported".into()),
        ),
    }
}
pub(super) fn open_or_create_relative(parent: &Dir, path: &Path) -> VlmResult<Dir> {
    let mut dir = parent.try_clone().map_err(io)?;
    for component in path.components() {
        let Component::Normal(name) = component else {
            return Err(VlmError::InvalidInput(
                "output path must be relative without traversal".into(),
            ));
        };
        if dir.symlink_metadata(name).is_err() {
            dir.create_dir(name).map_err(io)?;
        }
        dir = open_child_nofollow(dir, name)?;
    }
    Ok(dir)
}
pub(crate) fn open_child_nofollow(parent: Dir, name: impl AsRef<Path>) -> VlmResult<Dir> {
    Ok(Dir::from_std_file(
        open_dir_nofollow(&parent.into_std_file(), name.as_ref()).map_err(io)?,
    ))
}
