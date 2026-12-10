use super::*;

fn kind_for(path: &Path) -> Option<DocumentKind> {
    DocumentKind::from_suffix(path.extension()?.to_str()?)
}
fn enumerate(
    path: &Path,
    inputs: &mut Vec<(PathBuf, DocumentKind)>,
    skipped: &mut Vec<PathBuf>,
) -> Result<(), DirectError> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !(meta.is_file() || meta.is_dir()) {
        return Err(err(format!(
            "unsupported symlink or special file: {}",
            path.display()
        )));
    }
    if meta.is_file() {
        let kind =
            kind_for(path).ok_or_else(|| err(format!("unsupported input: {}", path.display())))?;
        inputs.push((path.to_owned(), kind));
        return Ok(());
    }
    let mut entries: Vec<_> = std::fs::read_dir(path)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let entry_path = entry.path();
        let meta = std::fs::symlink_metadata(&entry_path)?;
        if meta.is_file() {
            if let Some(kind) = kind_for(&entry_path) {
                inputs.push((entry_path, kind));
            } else {
                skipped.push(entry_path);
            }
        } else {
            skipped.push(entry_path);
        }
    }
    Ok(())
}

pub(crate) fn discover_inputs(
    path: &Path,
) -> Result<(PathBuf, Vec<(PathBuf, DocumentKind)>, Vec<PathBuf>), DirectError> {
    let input = absolute(path)?;
    let mut inputs = Vec::new();
    let mut skipped = Vec::new();
    enumerate(&input, &mut inputs, &mut skipped)?;
    inputs.sort_by(|a, b| a.0.cmp(&b.0));
    if inputs.is_empty() {
        return Err(err("no supported inputs found"));
    }
    Ok((input, inputs, skipped))
}

pub(crate) fn allocate_input_stems(
    inputs: &[(PathBuf, DocumentKind)],
) -> Result<Vec<String>, DirectError> {
    let raw_stems: Vec<_> = inputs
        .iter()
        .map(|(p, _)| {
            let stem = p
                .file_stem()
                .and_then(|x| x.to_str())
                .ok_or_else(|| err("non-UTF-8 input name"))?;
            canonical_stem(stem).map_err(|e| -> DirectError { Box::new(e) })
        })
        .collect::<Result<_, DirectError>>()?;
    Ok(crate::mineru_api::planning::unique_stems(&raw_stems))
}

#[derive(Debug)]
pub(super) struct Snapshot {
    pub(super) bytes: bytes::Bytes,
}

pub(super) fn snapshot(
    path: &Path,
    cap: usize,
    max_input_bytes: u64,
) -> Result<Snapshot, DirectError> {
    let path = absolute(path)?;
    let (anchor, names) = anchor_and_names(&path)?;
    let (leaf, parents) = names
        .split_last()
        .ok_or_else(|| err("input path has no file"))?;
    let mut dir = Dir::open_ambient_dir(anchor, ambient_authority())?;
    for p in parents {
        dir = dir.open_dir_nofollow(p)?;
    }
    let mut options = OpenOptions::new();
    options.read(true);
    options.follow(FollowSymlinks::No);
    let mut file = dir.open_with(leaf, &options)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(err("input is not a regular file"));
    }
    let size = metadata.len();
    let label = path.display().to_string();
    if size > max_input_bytes {
        return Err(err(format!(
            "input \"{label}\" is {size} bytes; exceeds configured input limit of {max_input_bytes} bytes; raise with --max-input-bytes or MINERU_MAX_INPUT_BYTES"
        )));
    }
    if size > cap as u64 {
        return Err(err(format!(
            "input \"{label}\" is {size} bytes; exceeds resident preparation limit of {cap} bytes; raise with --max-pdf-bytes or MINERU_MAX_PDF_BYTES"
        )));
    }
    let mut data = Vec::with_capacity(cap.min(1024 * 1024));
    copy_capped(&mut file, &mut data, cap, max_input_bytes, &label)?;
    Ok(Snapshot { bytes: data.into() })
}

fn copy_capped(
    input: &mut impl Read,
    output: &mut Vec<u8>,
    cap: usize,
    source_cap: u64,
    label: &str,
) -> Result<(), DirectError> {
    let mut total = 0u64;
    let mut buffer = [0; 64 * 1024];
    loop {
        let read = input.read(&mut buffer)?;
        if read == 0 {
            return Ok(());
        }
        total = total.saturating_add(read as u64);
        if total > source_cap {
            return Err(err(format!(
                "input \"{label}\" is {total} bytes; exceeds configured input limit of {source_cap} bytes; raise with --max-input-bytes or MINERU_MAX_INPUT_BYTES"
            )));
        }
        if output.len().saturating_add(read) > cap {
            return Err(err(format!(
                "input \"{label}\" is {total} bytes; exceeds maximum input size of {cap} bytes; raise with --max-pdf-bytes or MINERU_MAX_PDF_BYTES"
            )));
        }
        output.extend_from_slice(&buffer[..read]);
    }
}
