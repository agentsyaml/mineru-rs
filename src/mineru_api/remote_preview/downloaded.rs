use super::artifacts::read_artifacts;
use super::publish::generate_and_publish;
use crate::{
    DocumentKind, OfficeWorkers, OfficialPdfOptions, ProgressCallback, ProgressEvent, RasterWorkers,
};
use bytes::Bytes;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::AtomicBool},
    time::Instant,
};

pub(in crate::mineru_api) async fn prepare_and_publish_downloaded(
    root: &Path,
    stem: &str,
    kind: DocumentKind,
    route: &OfficialPdfOptions,
    office_workers: &OfficeWorkers,
    raster_workers: &RasterWorkers,
    events: Option<ProgressCallback>,
    response_cap: usize,
    ooxml: crate::command::service::OoxmlLimits,
    cancellation: Option<Arc<AtomicBool>>,
    publication_gate: Option<Arc<Mutex<()>>>,
) -> Result<PathBuf, String> {
    let deadline = Instant::now()
        .checked_add(route.total_deadline)
        .ok_or("preview deadline expired")?;
    let root = root.to_path_buf();
    let stem = stem.to_owned();
    let route = route.clone();
    let artifacts = tokio::task::spawn_blocking({
        let root = root.clone();
        let stem = stem.clone();
        let route = route.clone();
        move || read_artifacts(&root, &stem, kind, &route, response_cap)
    })
    .await
    .map_err(|_| "preview worker stopped")?
    .map_err(|_| "preview artifact read failed")?;
    let source_pdf = if kind == DocumentKind::Pdf {
        artifacts.origin
    } else {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .filter(|remaining| !remaining.is_zero())
            .ok_or("preview deadline expired")?;
        let (prepared, warning) = crate::input_prepare::prepare_with_warning_and_ooxml(
            Bytes::from(artifacts.origin),
            kind,
            &route,
            office_workers,
            raster_workers,
            remaining,
            ooxml,
        )
        .await?;
        if let Some(message) = warning {
            crate::progress_events::emit(
                &events,
                ProgressEvent::OfficeWarning {
                    document: stem.clone(),
                    message,
                },
            );
        }
        prepared.bytes.to_vec()
    };
    tokio::task::spawn_blocking(move || {
        generate_and_publish(
            &root,
            &stem,
            kind,
            &source_pdf,
            &artifacts.middle,
            &route,
            response_cap,
            deadline,
            cancellation.as_deref(),
            publication_gate.as_deref(),
        )
    })
    .await
    .map_err(|_| "preview worker stopped")?
}
