use super::super::archive;
use crate::{DocumentKind, OfficialPdfOptions};
use std::path::{Path, PathBuf};

pub(super) struct Artifacts {
    pub(super) middle: Vec<u8>,
    pub(super) origin: Vec<u8>,
}
pub(super) fn paths(stem: &str, kind: DocumentKind) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    if crate::canonical_stem(stem).ok().as_deref() != Some(stem) {
        return Err("invalid preview stem".into());
    }
    let mode = if kind.is_office() { "office" } else { "vlm" };
    let dir = PathBuf::from(stem).join(mode);
    Ok((
        dir.join(format!("{stem}_middle.json")),
        dir.join(format!("{stem}_origin.{}", kind.suffix())),
        dir.join(format!("{stem}_layout.pdf")),
    ))
}
pub(super) fn read_artifacts(
    root: &Path,
    stem: &str,
    kind: DocumentKind,
    route: &OfficialPdfOptions,
    response_cap: usize,
) -> Result<Artifacts, String> {
    let (middle, origin, _) = paths(stem, kind)?;
    let resident = crate::official_route::route_limits(route, response_cap);
    let middle_cap = route.max_staged_text_bytes.min(resident.max_response_bytes);
    let middle_cap =
        usize::try_from(middle_cap).map_err(|_| "preview middle exceeds resident limit")?;
    Ok(Artifacts {
        middle: archive::read_relative_capped(root, &middle, middle_cap)?,
        origin: archive::read_relative_capped(root, &origin, route.max_pdf_bytes)?,
    })
}
