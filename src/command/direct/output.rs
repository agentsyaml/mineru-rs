use super::*;

pub(super) fn output_chain(
    root: &Path,
    stem: &str,
    input: Option<&Dir>,
    target: &str,
) -> Result<PathBuf, DirectError> {
    let root = absolute(root)?;
    let (anchor, mut names) = anchor_and_names(&root)?;
    let mut current = Dir::open_ambient_dir(anchor, ambient_authority())?;
    if let Some(input) = input {
        if same_dir(&current, input)? {
            return Err(err("output directory must not be inside input directory"));
        }
    }
    let mut exists = true;
    names.extend([stem.into(), target.into()]);
    for name in names {
        if exists {
            for entry in current.read_dir(".")? {
                let n = entry?.file_name();
                if n != name {
                    match (n.to_str(), name.to_str()) {
                        (Some(a), Some(b)) if a.to_lowercase() == b.to_lowercase() => {
                            return Err(err("output path has a case-insensitive alias"));
                        }
                        (None, _) | (_, None) => return Err(err("output path has an unsafe name")),
                        _ => {}
                    }
                }
            }
            match current.symlink_metadata(&name) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() || !meta.is_dir() {
                        return Err(err("output path component is not a directory"));
                    }
                    let next = current.open_dir_nofollow(&name)?;
                    if let Some(input) = input {
                        if same_dir(&next, input)? {
                            return Err(err("output directory must not be inside input directory"));
                        }
                    }
                    current = next;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => exists = false,
                Err(e) => return Err(e.into()),
            }
        }
    }
    Ok(root)
}

pub(super) fn output_target(options: &DirectOptions, kind: DocumentKind) -> &'static str {
    if options.official_hybrid {
        "hybrid-v4"
    } else if options.local_backend && kind == DocumentKind::Pdf {
        "native"
    } else if kind.is_office() || (options.local_backend && kind.is_legacy_office()) {
        "office"
    } else {
        "vlm"
    }
}

pub(super) fn official_image_or_pdf(kind: DocumentKind) -> bool {
    matches!(
        kind,
        DocumentKind::Pdf
            | DocumentKind::Png
            | DocumentKind::Jpeg
            | DocumentKind::Jpg
            | DocumentKind::Jp2
            | DocumentKind::Webp
            | DocumentKind::Gif
            | DocumentKind::Bmp
            | DocumentKind::Tiff
    )
}
