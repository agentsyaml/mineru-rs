use crate::VlmResult;
use futures_core::Stream;
use std::{
    pin::Pin,
    sync::{Arc, mpsc},
};

pub type VlmPriority = Option<i32>;
#[derive(Debug, Clone)]
pub enum VlmBatchPriority {
    All(VlmPriority),
}
pub type VlmSemaphore = Option<Arc<tokio::sync::Semaphore>>;
#[derive(Clone, Default)]
pub(crate) struct TaskWorkLease(Option<Arc<tokio::sync::OwnedSemaphorePermit>>);
impl TaskWorkLease {
    pub(crate) fn from_permit(permit: tokio::sync::OwnedSemaphorePermit) -> Self {
        Self(Some(Arc::new(permit)))
    }

    pub(crate) fn wrap<T, F>(&self, job: F) -> impl FnOnce() -> T + Send + 'static
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        let lease = self.clone();
        move || lease.run(job)
    }

    fn run<T>(self, job: impl FnOnce() -> T) -> T {
        let Self(permit) = self;
        let result = job();
        drop(permit);
        result
    }
}
pub type VlmBatchCompletionStream =
    Pin<Box<dyn Stream<Item = VlmResult<(usize, String)>> + Send + Unpin>>;
pub struct VlmSseStream {
    inner: mpsc::Receiver<VlmResult<String>>,
}
impl VlmSseStream {
    pub(crate) fn channel() -> (mpsc::Sender<VlmResult<String>>, Self) {
        let (sender, receiver) = mpsc::channel();
        (sender, Self { inner: receiver })
    }
}
impl Iterator for VlmSseStream {
    type Item = VlmResult<String>;
    fn next(&mut self) -> Option<Self::Item> {
        self.inner.recv().ok()
    }
}
