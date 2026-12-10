use super::{deadline::RouteDeadline, plan::WindowState};
use crate::{
    PageResult, ProgressCallback, ProgressEvent, TaskWorkLease, VlmError, VlmResult,
    official_builders::{OfficialBuildPage, prepare_official_page_until},
    official_output::OfficialOutputStage,
};
use std::sync::Arc;

/// Snapshot output of one window's two-step VLM work, in source page order. The final element
/// carries LLM-output warnings collected for that page (malformed layout/semantic replies).
pub(super) type WindowSnapshots = Vec<(
    Vec<crate::ModelBlock>,
    Vec<crate::VlmLayoutBlock>,
    usize,
    usize,
    Vec<String>,
)>;

pub(super) struct StagedWindow {
    pub(super) stage: OfficialOutputStage,
    pub(super) completed: usize,
}

/// Serial, source-ordered staging/publication of one rendered window. Extracted so Phase B can
/// poll it concurrently with the next window's VLM future. Internal failures keep today's
/// `dispose_stage` semantics; if the future itself is dropped (a sibling VLM failure), the owned
/// stage's capability-only Drop schedules the same cleanup.
pub(super) async fn stage_window(
    mut stage: OfficialOutputStage,
    deadline: RouteDeadline,
    task_work_lease: &TaskWorkLease,
    events: &Option<ProgressCallback>,
    stem: &str,
    total: usize,
    current: WindowState,
    snapshots: WindowSnapshots,
    mut completed: usize,
) -> VlmResult<StagedWindow> {
    for warning in &current.warnings {
        crate::progress_events::emit(
            events,
            ProgressEvent::VlmWarning {
                message: warning.clone(),
            },
        );
    }
    let mut rendered = current.rendered.into_iter().peekable();
    let mut snapshots = snapshots.into_iter();
    for &index in &current.plan.indexes {
        if let Err(error) = deadline.check() {
            return Err(dispose_stage(stage, error).await);
        }
        // A page missing from the rendered window (tolerant render failure) degrades to an
        // empty placeholder so the output keeps every source page index.
        if !rendered.peek().is_some_and(|page| page.index == index) {
            stage = write_placeholder_page(stage, deadline, task_work_lease, index).await?;
            completed += 1;
            crate::progress_events::emit(
                events,
                ProgressEvent::DocumentPageCompleted {
                    document: stem.to_string(),
                    page_index: index,
                    completed,
                    total,
                },
            );
            continue;
        }
        let page = rendered.next().expect("peeked rendered page");
        let (snapshot, cleaned, _raw, _encoded, warnings) =
            snapshots.next().expect("snapshots match rendered pages");
        for warning in warnings {
            crate::progress_events::emit(
                events,
                ProgressEvent::VlmWarning {
                    message: official_vlm_warning(stem, page.index, warning),
                },
            );
        }

        let preview_page = PageResult {
            page_index: page.index,
            page_size: page.size,
            blocks: cleaned
                .into_iter()
                .map(|block| crate::ContentBlock {
                    kind: crate::BlockKind::new(block.block_type),
                    bbox: block.bbox,
                    angle: block.angle,
                    content: block.content,
                    merge_previous: block.merge_prev.unwrap_or(false),
                    metadata: block.metadata,
                })
                .collect(),
        };
        let (returned_stage, result) = deadline
            .blocking(task_work_lease, move || {
                let result = (|| {
                    deadline.check()?;
                    stage.write_preview_page(&preview_page)
                })();
                (stage, result)
            })
            .await?;
        stage = returned_stage;
        if let Err(error) = result {
            return Err(dispose_stage(stage, error).await);
        }
        let remaining_assets = stage.remaining_asset_buffer_bytes();
        let remaining_text = stage.remaining_text_buffer_bytes();
        let image = match Arc::try_unwrap(page.image) {
            Ok(image) => image,
            Err(_) => {
                return Err(dispose_stage(
                    stage,
                    VlmError::Transport {
                        operation: "official PDF",
                        message: "official PDF image ownership was retained".into(),
                    },
                )
                .await);
            }
        };
        let built = match deadline
            .blocking(task_work_lease, move || {
                prepare_official_page_until(
                    OfficialBuildPage {
                        slice_page_idx: page.index,
                        page_size_points: page.size,
                        // The page's actual adaptive scale, so bbox mapping and the RGB-size
                        // validation match the downscaled raster of oversized pages.
                        render_scale: page.scale,
                        rgb: image,
                        snapshot,
                    },
                    remaining_assets,
                    remaining_text,
                    Some(deadline.instant()),
                )
            })
            .await
        {
            Ok(Ok(built)) => built,
            Ok(Err(error)) => return Err(dispose_stage(stage, error).await),
            Err(error) => return Err(dispose_stage(stage, error).await),
        };
        if let Err(error) = deadline.check() {
            return Err(dispose_stage(stage, error).await);
        }
        let (returned_stage, result) = deadline
            .blocking(task_work_lease, move || {
                let result = (|| {
                    deadline.check()?;
                    stage.write_prepared_page(page.index, built.page, &built.assets)
                })();
                (stage, result)
            })
            .await?;
        stage = returned_stage;
        if let Err(error) = result {
            return Err(dispose_stage(stage, error).await);
        }
        completed += 1;
        crate::progress_events::emit(
            events,
            ProgressEvent::DocumentPageCompleted {
                document: stem.to_string(),
                page_index: page.index,
                completed,
                total,
            },
        );
    }
    Ok(StagedWindow { stage, completed })
}

fn official_vlm_warning(document: &str, page_index: usize, warning: String) -> String {
    format!("document={document} page={page_index} {warning}")
}

/// Stages one page whose render failed: an empty preview page plus a minimal blank prepared
/// page, so `pages == preview_pages` holds and every source index stays in the manifest.
async fn write_placeholder_page(
    mut stage: OfficialOutputStage,
    deadline: RouteDeadline,
    task_work_lease: &TaskWorkLease,
    index: usize,
) -> VlmResult<OfficialOutputStage> {
    let preview_page = PageResult {
        page_index: index,
        page_size: [1.0, 1.0],
        blocks: Vec::new(),
    };
    let (returned_stage, result) = deadline
        .blocking(task_work_lease, move || {
            let result = (|| {
                deadline.check()?;
                stage.write_preview_page(&preview_page)
            })();
            (stage, result)
        })
        .await?;
    let mut stage = returned_stage;
    if let Err(error) = result {
        return Err(dispose_stage(stage, error).await);
    }
    let remaining_assets = stage.remaining_asset_buffer_bytes();
    let remaining_text = stage.remaining_text_buffer_bytes();
    // ponytail: a failed page is staged as a minimal 1x1 pt blank page (empty blocks, no
    // assets). Its true size is unknowable when dimensions extraction itself failed; a fixed
    // valid size keeps `prepare_official_page_until` happy. Pass real sizes if that matters.
    let built = match deadline
        .blocking(task_work_lease, move || {
            prepare_official_page_until(
                OfficialBuildPage {
                    slice_page_idx: index,
                    page_size_points: [1.0, 1.0],
                    render_scale: 200.0 / 72.0,
                    rgb: image::RgbImage::new(3, 3),
                    snapshot: Vec::new(),
                },
                remaining_assets,
                remaining_text,
                Some(deadline.instant()),
            )
        })
        .await
    {
        Ok(Ok(built)) => built,
        Ok(Err(error)) => return Err(dispose_stage(stage, error).await),
        Err(error) => return Err(dispose_stage(stage, error).await),
    };
    if let Err(error) = deadline.check() {
        return Err(dispose_stage(stage, error).await);
    }
    let (returned_stage, result) = deadline
        .blocking(task_work_lease, move || {
            let result = (|| {
                deadline.check()?;
                stage.write_prepared_page(index, built.page, &built.assets)
            })();
            (stage, result)
        })
        .await?;
    let stage = returned_stage;
    if let Err(error) = result {
        return Err(dispose_stage(stage, error).await);
    }
    Ok(stage)
}

pub(super) async fn commit_stage(
    stage: OfficialOutputStage,
    deadline: RouteDeadline,
    task_work_lease: &TaskWorkLease,
) -> VlmResult<crate::official_output::OfficialCommit> {
    let (started_tx, mut started_rx) = tokio::sync::oneshot::channel();
    let (permit_tx, permit_rx) = std::sync::mpsc::sync_channel(1);
    let task = tokio::task::spawn_blocking(task_work_lease.wrap(move || {
        let _ = started_tx.send(());
        admitted_commit(stage, permit_rx, deadline)
    }));
    // A queued blocking task owns the stage but cannot publish: it is parked on the permit.
    // Abort before admission drops that stage, whose capability-only Drop schedules cleanup.
    tokio::select! {
        result = &mut started_rx => result.map_err(|_| VlmError::Pdf("commit worker stopped".into()))?,
        _ = tokio::time::sleep(deadline.remaining()?) => {
            task.abort();
            return Err(VlmError::Timeout { operation: "official PDF" });
        }
    }
    deadline.check()?;
    // The worker rechecks the deadline immediately before this irreversible admission. Once the
    // permit is sent, await without a timeout: atomic rename must finish rather than be cancelled.
    permit_tx
        .send(())
        .map_err(|_| VlmError::Pdf("commit worker stopped".into()))?;
    task.await
        .map_err(|error| VlmError::Pdf(error.to_string()))?
}

pub(super) fn admitted_commit(
    stage: OfficialOutputStage,
    permit_rx: std::sync::mpsc::Receiver<()>,
    deadline: RouteDeadline,
) -> VlmResult<crate::official_output::OfficialCommit> {
    match permit_rx.recv() {
        Ok(()) if deadline.check().is_ok() => stage.commit(),
        _ => {
            // Admission failed or expired before commit: Drop keeps no-follow cleanup detached.
            drop(stage);
            Err(VlmError::Timeout {
                operation: "official PDF",
            })
        }
    }
}

pub(super) async fn dispose_stage(stage: OfficialOutputStage, error: VlmError) -> VlmError {
    if matches!(error, VlmError::Timeout { .. }) {
        // Timeout must return promptly; Drop retains detached capability cleanup.
        drop(stage);
    } else {
        // Non-timeout failures own a recovered stage, so complete cleanup off-runtime.
        let _ = tokio::task::spawn_blocking(move || stage.cleanup()).await;
    }
    error
}
