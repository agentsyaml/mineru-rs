#[cfg(test)]
use super::plan::in_flight_image_limit;
use super::{
    deadline::RouteDeadline,
    error::map,
    plan::{PlannedWindow, WindowState},
};
use crate::{Limits, TaskWorkLease, VlmError, VlmResult, pdf};
use std::{future::Future, sync::Arc, time::Duration};

pub(super) fn effective_render_workers(
    available_cpus: usize,
    configured_workers: usize,
    selected_pages: usize,
) -> usize {
    available_cpus
        .min(configured_workers)
        .min(selected_pages)
        .max(1)
}

#[cfg(test)]
tokio::task_local! {
    static AVAILABLE_RENDER_PARALLELISM: usize;
}

#[cfg(test)]
pub(super) async fn scope_available_render_parallelism<T>(
    available: usize,
    future: impl Future<Output = T>,
) -> T {
    AVAILABLE_RENDER_PARALLELISM.scope(available, future).await
}

#[cfg(test)]
pub(super) fn available_render_parallelism() -> usize {
    AVAILABLE_RENDER_PARALLELISM
        .try_with(|available| *available)
        .unwrap_or_else(|_| std::thread::available_parallelism().map_or(1, std::num::NonZero::get))
}

#[cfg(not(test))]
pub(super) fn available_render_parallelism() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RenderRole {
    Current,
    Prefetch,
    Fallback,
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RenderTestInfo {
    pub(super) role: RenderRole,
    pub(super) indexes: Vec<usize>,
    pub(super) planned_bytes: usize,
}

#[cfg(test)]
pub(super) type RenderBeforeCallback = Arc<
    dyn Fn(RenderTestInfo) -> std::pin::Pin<Box<dyn Future<Output = VlmResult<()>> + Send>>
        + Send
        + Sync,
>;

#[cfg(test)]
pub(super) struct WindowRenderTestHook {
    pub(super) before: RenderBeforeCallback,
    pub(super) after: Arc<dyn Fn(RenderTestInfo, usize) + Send + Sync>,
    pub(super) on_drop: Arc<dyn Fn(RenderTestInfo) + Send + Sync>,
}

#[cfg(test)]
tokio::task_local! {
    static WINDOW_RENDER_TEST_HOOK: Arc<WindowRenderTestHook>;
}

#[cfg(test)]
pub(super) async fn scope_window_render_test_hook<T>(
    hook: Arc<WindowRenderTestHook>,
    future: impl Future<Output = T>,
) -> T {
    WINDOW_RENDER_TEST_HOOK.scope(hook, future).await
}

#[cfg(test)]
pub(super) fn window_render_test_hook() -> Option<Arc<WindowRenderTestHook>> {
    WINDOW_RENDER_TEST_HOOK.try_with(Arc::clone).ok()
}

#[cfg(test)]
struct RenderDropGuard {
    hook: Arc<WindowRenderTestHook>,
    info: RenderTestInfo,
    complete: bool,
}

#[cfg(test)]
impl Drop for RenderDropGuard {
    fn drop(&mut self) {
        if !self.complete {
            (self.hook.on_drop)(self.info.clone());
        }
    }
}

pub(super) async fn render_with_timeout<T>(
    deadline: RouteDeadline,
    render_timeout: Duration,
    future: impl Future<Output = VlmResult<T>>,
) -> VlmResult<T> {
    let remaining = deadline.remaining()?;
    if render_timeout < remaining {
        tokio::time::timeout(render_timeout, future)
            .await
            .map_err(|_| VlmError::Timeout {
                operation: "PDF rendering",
            })?
    } else {
        deadline.future(future).await
    }
}

#[cfg(test)]
pub(super) async fn observe_route_render<T>(
    hook: Option<Arc<WindowRenderTestHook>>,
    info: RenderTestInfo,
    render: impl Future<Output = VlmResult<T>>,
    actual_bytes: impl FnOnce(&T) -> VlmResult<usize>,
) -> VlmResult<T> {
    let Some(hook) = hook else {
        return render.await;
    };
    let mut guard = RenderDropGuard {
        hook: Arc::clone(&hook),
        info: info.clone(),
        complete: false,
    };
    (hook.before)(info.clone()).await?;
    let rendered = render.await?;
    let actual = actual_bytes(&rendered)?;
    (hook.after)(info, actual);
    guard.complete = true;
    Ok(rendered)
}

pub(super) async fn render_route_window(
    role: RenderRole,
    deadline: RouteDeadline,
    render_timeout: Duration,
    parsed: Arc<pdf::ParsedPdf>,
    plan: PlannedWindow,
    plan_warnings: Vec<String>,
    render_limits: Limits,
    render_workers: usize,
    task_work_lease: TaskWorkLease,
) -> VlmResult<WindowState> {
    #[cfg(not(test))]
    let _ = role;
    #[cfg(test)]
    let hook = window_render_test_hook();
    #[cfg(test)]
    let info = RenderTestInfo {
        role,
        indexes: plan.indexes.clone(),
        planned_bytes: plan.bytes,
    };
    let render = render_with_timeout(deadline, render_timeout, async {
        pdf::render_window_for_task_tolerant(
            parsed,
            plan.indexes.clone(),
            render_limits,
            render_workers,
            task_work_lease,
        )
        .await
        .map_err(map)
    });
    #[cfg(test)]
    let (rendered, render_warnings) = observe_route_render(hook, info, render, |(pages, _)| {
        pages.iter().try_fold(0usize, |total, page| {
            total
                .checked_add(page.image.as_raw().len())
                .ok_or_else(|| in_flight_image_limit(usize::MAX, usize::MAX))
        })
    })
    .await?;
    #[cfg(not(test))]
    let (rendered, render_warnings) = render.await?;

    // Tolerant within a window: failed pages degrade to placeholders (with a warning) rather
    // than failing the document. Only an entirely failed window hard-errors, which the tolerant
    // renderer already reports as an Err. `stage_window` re-derives which pages are placeholders
    // from `plan.indexes` vs `rendered`, and surfaces `warnings` as VlmWarning events.
    let mut warnings = plan_warnings;
    warnings.extend(render_warnings);
    Ok(WindowState {
        plan,
        rendered,
        warnings,
    })
}
