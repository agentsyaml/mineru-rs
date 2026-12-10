use super::{
    concurrency::OfficialPageConcurrency,
    deadline::RouteDeadline,
    error::map,
    limits::{CleanupWarningCallback, route_limits},
    plan::{
        PrefetchState, WindowPlanMode, in_flight_image_limit, plan_route_window,
        plan_route_window_in_slot, retain_window, split_image_slot_caps,
    },
    render::{
        RenderRole, available_render_parallelism, effective_render_workers, render_route_window,
    },
    staging::{WindowSnapshots, commit_stage, dispose_stage, stage_window},
};
use crate::{
    MinerUVlmClient, OfficialOutputManifest, OfficialPdfOptions, PdfInput, ProgressCallback,
    VlmError, VlmResult,
    official_output::{OfficialOutputStage, OfficialOutputTarget},
    pdf, preview,
};
use bytes::Bytes;
use std::{path::Path, sync::Arc};

pub(super) async fn parse_and_write_to(
    client: &MinerUVlmClient,
    input: PdfInput,
    options: OfficialPdfOptions,
    root: &Path,
    stem: &str,
    target: OfficialOutputTarget,
    origin: Option<(Bytes, &'static str)>,
    events: Option<ProgressCallback>,
    cleanup_warning: Option<CleanupWarningCallback>,
    totals: crate::document_limits::OfficialDocumentTotals,
    page_concurrency: OfficialPageConcurrency,
) -> VlmResult<OfficialOutputManifest> {
    options.validate()?;
    let task_work_lease = client.task_work_lease();
    let stem = crate::canonical_stem(stem)?;
    let deadline = RouteDeadline::new(options.total_deadline)?;
    let limits = route_limits(&options, client.official_response_cap());

    let read_limits = limits.clone();
    let bytes = deadline
        .blocking(&task_work_lease, move || {
            pdf::read_input(input, &read_limits)
        })
        .await?
        .map_err(map)?;
    let parse_limits = limits.clone();
    let parsed = deadline
        .blocking(&task_work_lease, move || {
            pdf::parse_document(bytes, &parse_limits)
        })
        .await?
        .map_err(map)?;
    let count = pdf::page_count(&parsed);
    let end = options.end_page.unwrap_or_else(|| count.saturating_sub(1));
    if options.start_page >= count || end >= count {
        return Err(VlmError::InvalidInput(
            "selected page range is outside the PDF".into(),
        ));
    }
    let indexes: Vec<_> = (options.start_page..=end).collect();
    if indexes.len() > options.max_pages {
        return Err(VlmError::LimitExceeded {
            resource: "pages",
            limit: options.max_pages as u64,
            actual: indexes.len() as u64,
        });
    }

    let root = root.to_path_buf();
    let stage_stem = stem.clone();
    let max_stage_assets = totals.assets;
    let max_stage_text = totals.staged_text;
    let resident_stage_assets = options.max_total_asset_bytes;
    let resident_stage_text = options.max_staged_text_bytes;
    let mut stage = deadline
        .blocking(&task_work_lease, move || {
            OfficialOutputStage::begin_with_resident(
                &root,
                &stage_stem,
                target,
                max_stage_assets,
                max_stage_text,
                resident_stage_assets,
                resident_stage_text,
                origin,
            )
        })
        .await??;
    let total = indexes.len();
    let mut completed = 0usize;
    let raw_budget = Arc::new(crate::vlm_http::ByteBudget::new(totals.raw));
    let encoded_budget = Arc::new(crate::vlm_http::ByteBudget::new(totals.encoded));
    let mut cursor = 0usize;
    let mut render_limits = limits.clone();
    render_limits.max_rendered_image_bytes = options
        .max_rendered_image_bytes
        .min(options.max_in_flight_image_bytes);
    let render_workers = effective_render_workers(
        available_render_parallelism(),
        options.render_workers,
        indexes.len(),
    );
    let slot_caps = {
        let (first, second) = split_image_slot_caps(options.max_in_flight_image_bytes);
        [first, second]
    };
    let overlap_enabled = slot_caps[0] != 0 && slot_caps[1] != 0;
    let mut next_slot = 0usize;
    let mut prefetch: Option<PrefetchState> = None;
    // Snapshots produced by phase B for the window held in `prefetch` as `Rendered`.
    let mut next_snapshots: Option<WindowSnapshots> = None;

    while cursor < indexes.len() || prefetch.is_some() {
        if let Err(error) = deadline.check() {
            return Err(dispose_stage(stage, error).await);
        }
        let (current, pending_snapshots) = match prefetch.take() {
            Some(PrefetchState::Rendered(current)) => (
                current,
                Some(
                    next_snapshots
                        .take()
                        .expect("a rendered prefetch always carries its phase-B snapshots"),
                ),
            ),
            Some(PrefetchState::PendingFallback((plan, plan_warnings))) => {
                match render_route_window(
                    RenderRole::Fallback,
                    deadline,
                    options.render_timeout,
                    parsed.clone(),
                    plan,
                    plan_warnings,
                    render_limits.clone(),
                    render_workers,
                    task_work_lease.clone(),
                )
                .await
                {
                    Ok(current) => (current, None),
                    Err(error) => return Err(dispose_stage(stage, error).await),
                }
            }
            None => {
                let (plan, plan_warnings) = match if overlap_enabled {
                    plan_route_window_in_slot(
                        &parsed,
                        &indexes,
                        cursor,
                        &options,
                        &render_limits,
                        slot_caps[next_slot],
                    )
                } else {
                    plan_route_window(&parsed, &indexes, cursor, &options, &render_limits)
                } {
                    Ok(window) => window,
                    Err(error) => return Err(dispose_stage(stage, error).await),
                };
                if let Err(error) = retain_window(&mut cursor, &plan) {
                    return Err(dispose_stage(stage, error).await);
                }
                match render_route_window(
                    RenderRole::Current,
                    deadline,
                    options.render_timeout,
                    parsed.clone(),
                    plan,
                    plan_warnings,
                    render_limits.clone(),
                    render_workers,
                    task_work_lease.clone(),
                )
                .await
                {
                    Ok(current) => (current, None),
                    Err(error) => return Err(dispose_stage(stage, error).await),
                }
            }
        };

        // The current window's VLM future exists only when phase B of the previous iteration did
        // not already complete it (a prefetched current carries its snapshots).
        let vlm = if pending_snapshots.is_none() {
            let images: Vec<_> = current
                .rendered
                .iter()
                .map(|page| Arc::clone(&page.image))
                .collect();
            Some(
                client.official_two_step_snapshot_window_with_budgets_and_page_semaphore(
                    images,
                    options.image_analysis,
                    options.formula_enable,
                    options.table_enable,
                    options.max_layout_blocks_per_page,
                    options.max_semantic_requests_per_page,
                    options.max_requests_per_batch,
                    options.max_encoded_request_bytes,
                    options.max_encoded_batch_bytes,
                    Arc::clone(&encoded_budget),
                    Arc::clone(&raw_budget),
                    deadline.instant(),
                    page_concurrency.semaphore(),
                ),
            )
        } else {
            None
        };

        let mut pending_fallback = None;
        let next = if overlap_enabled
            && current.plan.mode == WindowPlanMode::Slot
            && cursor < indexes.len()
        {
            match plan_route_window_in_slot(
                &parsed,
                &indexes,
                cursor,
                &options,
                &render_limits,
                slot_caps[1 - next_slot],
            ) {
                Ok((next, next_warnings)) if next.mode == WindowPlanMode::Slot => {
                    if let Err(error) = retain_window(&mut cursor, &next) {
                        return Err(dispose_stage(stage, error).await);
                    }
                    Some((next, next_warnings))
                }
                Ok((fallback, fallback_warnings)) => {
                    if let Err(error) = retain_window(&mut cursor, &fallback) {
                        return Err(dispose_stage(stage, error).await);
                    }
                    // The full-cap fallback consumes both half slots, so resume at A.
                    next_slot = 0;
                    pending_fallback = Some((fallback, fallback_warnings));
                    None
                }
                Err(error) => return Err(dispose_stage(stage, error).await),
            }
        } else {
            None
        };

        // Phase A: remaining VLM(current) || render(next). A prefetched current already has its
        // snapshots from the previous phase-B overlap, so only the next render remains here.
        let snapshots = if let Some((next, next_warnings)) = next {
            if current
                .plan
                .bytes
                .checked_add(next.bytes)
                .is_none_or(|bytes| bytes > options.max_in_flight_image_bytes)
            {
                return Err(dispose_stage(
                    stage,
                    in_flight_image_limit(options.max_in_flight_image_bytes, usize::MAX),
                )
                .await);
            }
            let render = render_route_window(
                RenderRole::Prefetch,
                deadline,
                options.render_timeout,
                parsed.clone(),
                next,
                next_warnings,
                render_limits.clone(),
                render_workers,
                task_work_lease.clone(),
            );
            match pending_snapshots {
                Some(snapshots) => match render.await {
                    Ok(prefetched) => {
                        prefetch = Some(PrefetchState::Rendered(prefetched));
                        next_slot = 1 - next_slot;
                        Ok(snapshots)
                    }
                    Err(error) => Err(error),
                },
                None => {
                    match tokio::try_join!(deadline.future(vlm.expect("vlm pending")), render) {
                        Ok((snapshots, prefetched)) => {
                            prefetch = Some(PrefetchState::Rendered(prefetched));
                            next_slot = 1 - next_slot;
                            Ok(snapshots)
                        }
                        Err(error) => Err(error),
                    }
                }
            }
        } else {
            match pending_snapshots {
                Some(snapshots) => Ok(snapshots),
                None => deadline.future(vlm.expect("vlm pending")).await,
            }
        };
        let snapshots = match snapshots {
            Ok(snapshots) if snapshots.len() == current.rendered.len() => snapshots,
            Ok(_) => {
                return Err(dispose_stage(
                    stage,
                    VlmError::Pdf("VLM returned an unexpected page count".into()),
                )
                .await);
            }
            Err(error) => return Err(dispose_stage(stage, error).await),
        };

        // Phase B: stage(current) || deadline-wrapped VLM(next). Staging/publication stays source
        // ordered; the prefetched next window keeps the engine supplied for the whole staging
        // loop, so the staging-time inference bubble is gone. A staging failure disposes the stage
        // and drops the next-window VLM future; a VLM failure drops the staging future (the owned
        // stage's capability-only Drop schedules cleanup) and rolls back.
        let phase_b = match prefetch.take() {
            Some(PrefetchState::Rendered(next_window)) => {
                let next_images: Vec<_> = next_window
                    .rendered
                    .iter()
                    .map(|page| Arc::clone(&page.image))
                    .collect();
                let vlm_next = client
                    .official_two_step_snapshot_window_with_budgets_and_page_semaphore(
                        next_images,
                        options.image_analysis,
                        options.formula_enable,
                        options.table_enable,
                        options.max_layout_blocks_per_page,
                        options.max_semantic_requests_per_page,
                        options.max_requests_per_batch,
                        options.max_encoded_request_bytes,
                        options.max_encoded_batch_bytes,
                        Arc::clone(&encoded_budget),
                        Arc::clone(&raw_budget),
                        deadline.instant(),
                        page_concurrency.semaphore(),
                    );
                let staging = stage_window(
                    stage,
                    deadline,
                    &task_work_lease,
                    &events,
                    &stem,
                    total,
                    current,
                    snapshots,
                    completed,
                );
                match tokio::try_join!(staging, deadline.future(vlm_next)) {
                    Ok((staged, next_window_snapshots)) => {
                        if next_window_snapshots.len() != next_window.rendered.len() {
                            let error =
                                VlmError::Pdf("VLM returned an unexpected page count".into());
                            return Err(dispose_stage(staged.stage, error).await);
                        }
                        next_snapshots = Some(next_window_snapshots);
                        prefetch = Some(PrefetchState::Rendered(next_window));
                        Ok(staged)
                    }
                    Err(error) => Err(error),
                }
            }
            Some(PrefetchState::PendingFallback(_)) => {
                // A pending fallback is stored only after phase B completes, never during it.
                return Err(dispose_stage(
                    stage,
                    VlmError::Pdf("invalid prefetch state during phase B".into()),
                )
                .await);
            }
            None => {
                stage_window(
                    stage,
                    deadline,
                    &task_work_lease,
                    &events,
                    &stem,
                    total,
                    current,
                    snapshots,
                    completed,
                )
                .await
            }
        };
        match phase_b {
            Ok(staged) => {
                stage = staged.stage;
                completed = staged.completed;
            }
            Err(error) => return Err(error),
        }
        if let Some(fallback) = pending_fallback {
            prefetch = Some(PrefetchState::PendingFallback(fallback));
        }
    }

    if let Err(error) = deadline.check() {
        return Err(dispose_stage(stage, error).await);
    }
    let preview_limits = limits.clone();
    let preview_stem = stem.clone();
    let formula_enable = options.formula_enable;
    let table_enable = options.table_enable;
    let (stage, result) = deadline
        .blocking(&task_work_lease, move || {
            let result = (|| {
                stage.finalize_document(formula_enable, table_enable, deadline.instant())?;
                let preview_pages = stage.preview_pages()?;
                let preview_indexes = preview_pages
                    .iter()
                    .map(|page| page.page_index)
                    .collect::<Vec<_>>();
                deadline.check()?;
                let selected = pdf::extract_selected_pages_for_preview(&parsed, &preview_indexes)
                    .map_err(map)?;
                deadline.check()?;
                let preview = preview::generate_selected_until(
                    selected,
                    &preview_pages,
                    &preview_stem,
                    &preview_limits,
                    stage.remaining_asset_buffer_bytes(),
                    deadline.instant(),
                )
                .map_err(map)?;
                stage.write_preview(&preview)?;
                stage.assemble(deadline.instant())
            })();
            (stage, result)
        })
        .await?;
    if let Err(error) = result {
        return Err(dispose_stage(stage, error).await);
    }
    if let Err(error) = deadline.check() {
        return Err(dispose_stage(stage, error).await);
    }
    let committed = commit_stage(stage, deadline, &task_work_lease).await?;
    if committed.cleanup.failed()
        && let Some(callback) = cleanup_warning
    {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback()));
    }
    Ok(committed.manifest)
}
