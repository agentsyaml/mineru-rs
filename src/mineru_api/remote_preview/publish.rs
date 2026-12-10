use super::super::archive;
use super::artifacts::paths;
use super::cancel::is_cancelled;
use super::middle::parse_middle;
use crate::{DocumentKind, OfficialPdfOptions};
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, atomic::AtomicBool},
    time::Instant,
};

pub(super) fn generate_and_publish(
    root: &Path,
    stem: &str,
    kind: DocumentKind,
    source_pdf: &[u8],
    middle: &[u8],
    route: &OfficialPdfOptions,
    response_cap: usize,
    deadline: Instant,
    cancellation: Option<&AtomicBool>,
    publication_gate: Option<&Mutex<()>>,
) -> Result<PathBuf, String> {
    if is_cancelled(cancellation) {
        return Err("operation cancelled".into());
    }
    if cancellation.is_some() && publication_gate.is_none() {
        return Err("cancellation publication gate unavailable".into());
    }
    if Instant::now() >= deadline {
        return Err("preview deadline expired".into());
    }
    let pages = parse_middle(middle, route)?;
    let resident = crate::official_route::route_limits(route, response_cap);
    let asset_cap = route
        .max_total_asset_bytes
        .min(resident.max_total_asset_bytes);
    let asset_cap =
        usize::try_from(asset_cap).map_err(|_| "preview assets exceed resident limit")?;
    let asset = crate::preview::generate_until(
        source_pdf,
        &pages,
        stem,
        &crate::official_route::route_limits(route, response_cap),
        asset_cap,
        deadline,
    )
    .map_err(|_| "preview generation failed")?;
    if Instant::now() >= deadline {
        return Err("preview deadline expired".into());
    }
    if is_cancelled(cancellation) {
        return Err("operation cancelled".into());
    }
    let (_, _, layout) = paths(stem, kind)?;
    if cancellation.is_none() && publication_gate.is_none() {
        archive::write_relative_atomic(root, &layout, &asset.data)?;
    } else {
        archive::write_relative_atomic_cancellable(
            root,
            &layout,
            &asset.data,
            cancellation,
            publication_gate,
        )?;
    }
    Ok(root.join(layout))
}
