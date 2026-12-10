use crate::{OfficeWorkers, RasterWorkers};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

pub(super) struct CancellationGuard {
    cancellation: Arc<AtomicBool>,
    publication_gate: Arc<Mutex<()>>,
    workers: Option<(OfficeWorkers, RasterWorkers)>,
    handle: Option<tokio::runtime::Handle>,
    armed: bool,
}

impl CancellationGuard {
    pub(super) fn new(
        cancellation: Arc<AtomicBool>,
        publication_gate: Arc<Mutex<()>>,
        office: OfficeWorkers,
        raster: RasterWorkers,
    ) -> Self {
        Self {
            cancellation,
            publication_gate,
            workers: Some((office, raster)),
            handle: tokio::runtime::Handle::try_current().ok(),
            armed: true,
        }
    }

    pub(super) fn disarm(&mut self) {
        self.armed = false;
        self.workers.take();
        self.handle.take();
    }
}

impl Drop for CancellationGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let publication_gate = self
            .publication_gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.cancellation.store(true, Ordering::Release);
        drop(publication_gate);
        let Some((office, raster)) = self.workers.take() else {
            return;
        };
        let Some(handle) = self.handle.take() else {
            return;
        };
        // The publication gate above provides the ordering guarantee; this task only reaps workers.
        handle.spawn(async move {
            tokio::join!(office.drain(), raster.drain());
        });
    }
}
