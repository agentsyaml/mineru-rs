use bytes::Bytes;
use serde_json::Value;

use crate::{TaskWorkLease, VlmError, VlmResult};

use super::errors::protocol;

pub(super) async fn json_body(
    body: Value,
    deadline: Option<tokio::time::Instant>,
    task_work_lease: &TaskWorkLease,
) -> VlmResult<Bytes> {
    json_worker(deadline, "chat", task_work_lease, move || {
        serde_json::to_vec(&body)
            .map(Bytes::from)
            .map_err(|_| protocol("chat", "request JSON serialization failed"))
    })
    .await
}

pub(super) async fn json_response(
    body: Vec<u8>,
    operation: &'static str,
    deadline: Option<tokio::time::Instant>,
    task_work_lease: &TaskWorkLease,
) -> VlmResult<Value> {
    json_worker(deadline, operation, task_work_lease, move || {
        serde_json::from_slice(&body).map_err(|_| protocol(operation, "invalid JSON response"))
    })
    .await
}

pub(super) async fn json_worker<T: Send + 'static>(
    deadline: Option<tokio::time::Instant>,
    operation: &'static str,
    task_work_lease: &TaskWorkLease,
    job: impl FnOnce() -> VlmResult<T> + Send + 'static,
) -> VlmResult<T> {
    let worker = tokio::task::spawn_blocking(task_work_lease.wrap(job));
    let result = if let Some(deadline) = deadline {
        tokio::time::timeout_at(deadline, worker)
            .await
            .map_err(|_| VlmError::Timeout { operation })?
    } else {
        worker.await
    };
    result.map_err(|_| VlmError::Transport {
        operation,
        message: "JSON worker failed".into(),
    })?
}
