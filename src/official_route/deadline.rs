use crate::{TaskWorkLease, VlmError, VlmResult};
use std::{future::Future, time::Instant};

#[derive(Clone, Copy)]
pub(super) struct RouteDeadline(pub(super) Instant);

impl RouteDeadline {
    pub(super) fn new(duration: std::time::Duration) -> VlmResult<Self> {
        Instant::now()
            .checked_add(duration)
            .map(Self)
            .ok_or(VlmError::InvalidConfig(
                "official PDF deadline is outside Instant's range".into(),
            ))
    }

    pub(super) fn remaining(self) -> VlmResult<std::time::Duration> {
        self.0
            .checked_duration_since(Instant::now())
            .filter(|remaining| !remaining.is_zero())
            .ok_or(VlmError::Timeout {
                operation: "official PDF",
            })
    }

    pub(super) fn check(self) -> VlmResult<()> {
        self.remaining().map(|_| ())
    }

    pub(super) fn instant(self) -> Instant {
        self.0
    }

    pub(super) async fn future<T>(
        self,
        future: impl Future<Output = VlmResult<T>>,
    ) -> VlmResult<T> {
        tokio::time::timeout(self.remaining()?, future)
            .await
            .map_err(|_| VlmError::Timeout {
                operation: "official PDF",
            })?
    }

    pub(super) async fn blocking<T: Send + 'static>(
        self,
        task_work_lease: &TaskWorkLease,
        job: impl FnOnce() -> T + Send + 'static,
    ) -> VlmResult<T> {
        let remaining = self.remaining()?;
        let mut task = tokio::task::spawn_blocking(task_work_lease.wrap(job));
        let wait = tokio::time::sleep(remaining);
        tokio::pin!(wait);
        tokio::select! {
            result = &mut task => result.map_err(|error| VlmError::Pdf(error.to_string())),
            _ = &mut wait => {
                // Blocking library work may not be cancellable after it starts. Its task lease
                // keeps admission held until it exits; staged output retains its cleanup guard.
                task.abort();
                drop(task);
                Err(VlmError::Timeout { operation: "official PDF" })
            }
        }
    }
}
