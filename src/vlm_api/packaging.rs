use super::*;

pub(crate) fn task_dir(root: &FsPath) -> Result<Dir, Box<dyn std::error::Error>> {
    Ok(Dir::open_ambient_dir(root, ambient_authority())?)
}
pub(crate) fn open_origin(
    task_root: &FsPath,
    origin: &FsPath,
) -> Result<cap_std::fs::File, Box<dyn std::error::Error>> {
    let relative = origin
        .strip_prefix(task_root)
        .map_err(|_| "origin is outside task root")?;
    let components: Vec<_> = relative
        .components()
        .map(|component| match component {
            std::path::Component::Normal(name) => Ok(name),
            _ => Err("unsafe origin path"),
        })
        .collect::<Result<_, _>>()?;
    let (name, parents) = components.split_last().ok_or("empty origin path")?;
    let mut dir = task_dir(task_root)?;
    for parent in parents {
        dir = dir.open_dir_nofollow(parent)?;
    }
    open_regular(&dir, name)
}
pub(crate) fn open_regular(
    dir: &Dir,
    name: &std::ffi::OsStr,
) -> Result<cap_std::fs::File, Box<dyn std::error::Error>> {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    let file = dir.open_with(name, &options)?;
    if !file.metadata()?.is_file() {
        return Err("artifact is not a regular file".into());
    }
    Ok(file)
}
pub(crate) struct Artifact {
    pub(crate) name: String,
    pub(crate) file: Option<cap_std::fs::File>,
    pub(crate) image_source: Option<(std::sync::Arc<Dir>, std::ffi::OsString)>,
    pub(crate) len: u64,
}
pub(crate) fn package_files(
    root: &FsPath,
    stem: &str,
    kind: DocumentKind,
    selectors: &Selectors,
    deadline: Instant,
) -> Result<Vec<Artifact>, Box<dyn std::error::Error>> {
    check_deadline(deadline)?;
    let root = task_dir(root)?;
    check_deadline(deadline)?;
    let stem_dir = root.open_dir_nofollow(stem)?;
    check_deadline(deadline)?;
    let vlm = stem_dir.open_dir_nofollow(artifact_target(kind))?;
    check_deadline(deadline)?;
    let mut out = Vec::new();
    for (enabled, name) in [
        (selectors.md, format!("{stem}.md")),
        (selectors.middle, format!("{stem}_middle.json")),
        (selectors.model, format!("{stem}_model.json")),
        (selectors.content, format!("{stem}_content_list.json")),
        (selectors.content, format!("{stem}_content_list_v2.json")),
    ] {
        if enabled {
            check_deadline(deadline)?;
            let file = open_regular(&vlm, name.as_ref())?;
            let len = file.metadata()?.len();
            out.push(Artifact {
                name,
                file: Some(file),
                image_source: None,
                len,
            });
            check_deadline(deadline)?;
        }
    }
    if !selectors.images {
        return Ok(out);
    }
    match vlm.open_dir_nofollow("images") {
        Ok(images) => {
            check_deadline(deadline)?;
            let mut names = Vec::new();
            for entry in images.entries()? {
                check_deadline(deadline)?;
                let entry = entry?;
                let name = entry.file_name();
                let meta = images.symlink_metadata(&name)?;
                if !meta.is_file() || meta.file_type().is_symlink() {
                    return Err("images contains a symlink, special file, or directory".into());
                }
                if name.to_str().is_none() {
                    return Err("image name is not UTF-8".into());
                }
                names.push(name);
            }
            names.sort();
            check_deadline(deadline)?;
            let images = std::sync::Arc::new(images);
            for name in names {
                check_deadline(deadline)?;
                let shown = format!("images/{}", name.to_str().ok_or("image name is not UTF-8")?);
                let file = open_regular(&images, &name)?;
                let len = file.metadata()?.len();
                drop(file);
                out.push(Artifact {
                    name: shown,
                    file: None,
                    image_source: Some((images.clone(), name)),
                    len,
                });
                check_deadline(deadline)?;
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    check_deadline(deadline)?;
    Ok(out)
}
pub(crate) fn artifact_target(kind: DocumentKind) -> &'static str {
    if kind.is_office() { "office" } else { "vlm" }
}
pub(crate) fn read_snapshot(
    file: &mut cap_std::fs::File,
    expected: usize,
    deadline: Instant,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    check_deadline(deadline)?;
    let mut bytes = vec![0; expected];
    for chunk in bytes.chunks_mut(65536) {
        check_deadline(deadline)?;
        file.read_exact(chunk)?;
        check_deadline(deadline)?;
    }
    let mut overflow = [0];
    check_deadline(deadline)?;
    let overflowed = file.read(&mut overflow)? != 0;
    check_deadline(deadline)?;
    let actual = file.metadata()?.len();
    check_deadline(deadline)?;
    if overflowed || actual != u64::try_from(expected)? {
        return Err("artifact changed while packaging".into());
    }
    Ok(bytes)
}
pub(crate) fn copy_snapshot(
    file: &mut cap_std::fs::File,
    expected: u64,
    output: &mut impl Write,
    deadline: Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    check_deadline(deadline)?;
    let mut copied = 0u64;
    let mut buffer = [0; 65536];
    while copied < expected {
        check_deadline(deadline)?;
        let wanted = usize::try_from((expected - copied).min(buffer.len() as u64))?;
        let n = file.read(&mut buffer[..wanted])?;
        if n == 0 {
            break;
        }
        output.write_all(&buffer[..n])?;
        copied += u64::try_from(n)?;
        check_deadline(deadline)?;
    }
    let mut overflow = [0];
    check_deadline(deadline)?;
    let overflowed = file.read(&mut overflow)? != 0;
    check_deadline(deadline)?;
    let actual = file.metadata()?.len();
    check_deadline(deadline)?;
    if copied != expected || overflowed || actual != expected {
        return Err("artifact changed while packaging".into());
    }
    Ok(())
}
pub(crate) fn image_mime(name: &str) -> Option<&'static str> {
    match name.rsplit('.').next()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}
pub(crate) struct CappedFile {
    file: std::fs::File,
    used: u64,
    cap: u64,
    deadline: Instant,
}
impl CappedFile {
    pub(crate) fn new(path: &FsPath, cap: u64, deadline: Instant) -> std::io::Result<Self> {
        check_deadline(deadline)?;
        let file = std::fs::File::create(path)?;
        check_deadline(deadline)?;
        Ok(Self {
            file,
            used: 0,
            cap,
            deadline,
        })
    }
    pub(crate) fn finish(mut self) -> std::io::Result<()> {
        check_deadline(self.deadline)?;
        self.flush()?;
        self.file.sync_all()?;
        check_deadline(self.deadline)
    }
}
impl Write for CappedFile {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        check_deadline(self.deadline)?;
        let position = self.file.stream_position()?;
        let end = position
            .checked_add(
                u64::try_from(b.len())
                    .map_err(|_| std::io::Error::other("result exceeds size limit"))?,
            )
            .ok_or_else(|| std::io::Error::other("result exceeds size limit"))?;
        if end > self.cap {
            return Err(std::io::Error::other("result exceeds size limit"));
        }
        let n = self.file.write(b)?;
        self.used = self.used.max(
            position
                .checked_add(
                    u64::try_from(n)
                        .map_err(|_| std::io::Error::other("result exceeds size limit"))?,
                )
                .ok_or_else(|| std::io::Error::other("result exceeds size limit"))?,
        );
        check_deadline(self.deadline)?;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        check_deadline(self.deadline)?;
        self.file.flush()?;
        check_deadline(self.deadline)
    }
}
impl Seek for CappedFile {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        check_deadline(self.deadline)?;
        let position = self.file.seek(pos)?;
        check_deadline(self.deadline)?;
        Ok(position)
    }
}
