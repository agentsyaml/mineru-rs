use crate::{VlmError, VlmResult};
use std::sync::Arc;
use tokio::sync::Semaphore;

#[derive(Clone)]
pub(crate) struct OfficialPageConcurrency(Arc<Semaphore>);

impl OfficialPageConcurrency {
    pub(crate) fn new(configured: usize, window: usize) -> VlmResult<Self> {
        // The tokio capacity is a legitimate representability bound; an explicit value above it
        // fails here instead of being silently reduced.
        if configured > Semaphore::MAX_PERMITS {
            return Err(VlmError::InvalidConfig(
                "page concurrency exceeds the tokio semaphore capacity".into(),
            ));
        }
        Ok(Self(Arc::new(Semaphore::new(effective_page_concurrency(
            configured, window,
        )))))
    }

    pub(super) fn semaphore(&self) -> Arc<Semaphore> {
        Arc::clone(&self.0)
    }

    pub(crate) fn from_semaphore(semaphore: Arc<Semaphore>) -> Self {
        Self(semaphore)
    }
}

pub(crate) fn effective_page_concurrency(configured: usize, window: usize) -> usize {
    // The page semaphore now bounds only how many page pipelines run at once; HTTP admission is
    // the request-level `layout_semaphore`'s job, so `http.max_concurrency` no longer enters the
    // derivation. The lower bound of one keeps a degenerate derived input from creating a
    // zero-permit semaphore; the `Semaphore::MAX_PERMITS` representability guard lives in
    // `OfficialPageConcurrency::new`.
    configured.min(window).max(1)
}
