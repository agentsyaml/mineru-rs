use crate::Result;
use std::sync::Arc;

use super::render::RenderedPage;

#[cfg(test)]
pub(crate) struct PageRenderTestHook {
    pub(super) before: Arc<dyn Fn(usize) -> Result<()> + Send + Sync>,
    pub(super) after: Arc<dyn Fn(usize, &Result<RenderedPage>) + Send + Sync>,
}

#[cfg(test)]
impl PageRenderTestHook {
    pub(crate) fn new(
        before: impl Fn(usize) -> Result<()> + Send + Sync + 'static,
        after: impl Fn(usize, &Result<RenderedPage>) + Send + Sync + 'static,
    ) -> Self {
        Self {
            before: Arc::new(before),
            after: Arc::new(after),
        }
    }
}

#[cfg(test)]
tokio::task_local! {
    static PAGE_RENDER_TEST_HOOK: Arc<PageRenderTestHook>;
}

#[cfg(test)]
pub(crate) async fn scope_page_render_test_hook<T>(
    hook: Arc<PageRenderTestHook>,
    future: impl std::future::Future<Output = T>,
) -> T {
    PAGE_RENDER_TEST_HOOK.scope(hook, future).await
}

#[cfg(test)]
pub(crate) fn page_render_test_hook() -> Option<Arc<PageRenderTestHook>> {
    PAGE_RENDER_TEST_HOOK.try_with(Arc::clone).ok()
}
