use super::*;

pub(crate) async fn worker(
    app: WorkerContext,
    record: Arc<Record>,
    label: String,
    events: Option<ProgressCallback>,
) {
    let permit = match tokio::time::timeout_at(
        tokio::time::Instant::from_std(record.input.deadline),
        app.gate.clone().acquire_owned(),
    )
    .await
    {
        Ok(Ok(permit)) => permit,
        Ok(Err(_)) => {
            finish_worker(record, label, events, async {
                Err("task gate closed".to_owned())
            })
            .await;
            return;
        }
        Err(_) => {
            finish_worker(record, label, events, async {
                Err(REQUEST_DEADLINE_EXPIRED.to_owned())
            })
            .await;
            return;
        }
    };
    let root_lease = crate::TaskWorkLease::from_permit(permit);
    let task_work_lease = root_lease.clone();
    finish_worker(record.clone(), label, events, async {
        let started_at = timestamp();
        *record_state(&record) = TaskState::Processing {
            started_at: started_at.clone(),
        };
        let deadline = record.input.deadline;
        Ok::<_, String>((
            run_task(&app, &record.input, deadline, task_work_lease).await?,
            started_at,
        ))
    })
    .await;
    drop(root_lease);
}
pub(crate) async fn sync_worker(app: WorkerContext, guard: SyncWorkerGuard) {
    let input = guard
        .input
        .as_ref()
        .expect("armed guard owns input")
        .clone();
    let permit = match tokio::time::timeout_at(
        tokio::time::Instant::from_std(input.deadline),
        app.gate.clone().acquire_owned(),
    )
    .await
    {
        Ok(Ok(permit)) => permit,
        Ok(Err(_)) => {
            finish_sync_worker(guard, async { Err("task gate closed".to_owned()) }).await;
            return;
        }
        Err(_) => {
            finish_sync_worker(guard, async { Err(REQUEST_DEADLINE_EXPIRED.to_owned()) }).await;
            return;
        }
    };
    let root_lease = crate::TaskWorkLease::from_permit(permit);
    let task_work_lease = root_lease.clone();
    finish_sync_worker(guard, async move {
        let deadline = input.deadline;
        match run_task(&app, &input, deadline, task_work_lease).await {
            Ok(result) => Ok(result),
            Err(error) => {
                cleanup_input(&input).await;
                if Instant::now() >= deadline {
                    Err(REQUEST_DEADLINE_EXPIRED.to_owned())
                } else {
                    Err(error)
                }
            }
        }
    })
    .await;
    drop(root_lease);
}
pub(crate) async fn finish_sync_worker<F>(guard: SyncWorkerGuard, future: F)
where
    F: Future<Output = Result<ResultFile, String>>,
{
    match std::panic::AssertUnwindSafe(future).catch_unwind().await {
        Ok(Ok(result)) => guard.success(result),
        Ok(Err(error)) => guard.failure((
            if error == REQUEST_DEADLINE_EXPIRED {
                StatusCode::REQUEST_TIMEOUT
            } else {
                StatusCode::CONFLICT
            },
            crate::error::sanitize_vlm_error_bytes(error.as_bytes(), 4096),
        )),
        Err(_) => {
            if let Some(input) = guard.input.as_ref() {
                cleanup_input(input).await;
            }
            guard.failure((StatusCode::CONFLICT, "task worker panicked".into()));
        }
    }
}
pub(crate) fn spawn_sync_worker(
    workers: &Arc<Mutex<Option<WorkerRegistry>>>,
    context: WorkerContext,
    guard: SyncWorkerGuard,
    events: &Option<ProgressCallback>,
    label: String,
) -> Result<(), SyncWorkerGuard> {
    let mut workers = workers.lock().unwrap();
    let Some(workers) = workers.as_mut() else {
        return Err(guard);
    };
    let completion = guard.completion.clone();
    crate::progress_events::emit(events, ProgressEvent::RequestAccepted { label });
    let id = workers.tasks.spawn(sync_worker(context, guard)).id();
    workers
        .associations
        .insert(id, WorkerAssociation::Sync(completion));
    Ok(())
}
pub(crate) async fn finish_worker<F>(
    record: Arc<Record>,
    label: String,
    events: Option<ProgressCallback>,
    future: F,
) where
    F: Future<Output = Result<(ResultFile, String), String>>,
{
    let outcome = std::panic::AssertUnwindSafe(future).catch_unwind().await;
    match outcome {
        Ok(Ok((result, started_at))) => {
            *record_state(&record) = TaskState::Completed {
                result,
                started_at,
                completed_at: timestamp(),
                terminal_at: Instant::now(),
            };
            crate::progress_events::emit(&events, ProgressEvent::RequestCompleted { label });
        }
        Ok(Err(error)) => emit_async_failure(&record, &label, &events, &error).await,
        Err(_) => emit_async_failure(&record, &label, &events, "task worker panicked").await,
    }
}
pub(crate) async fn emit_async_failure(
    record: &Record,
    label: &str,
    events: &Option<ProgressCallback>,
    error: &str,
) {
    if let Some(message) = fail_record(record, error).await {
        crate::progress_events::emit(
            events,
            ProgressEvent::DocumentFailed {
                document: record.input.stem.clone(),
                message: message.clone(),
            },
        );
        crate::progress_events::emit(
            events,
            ProgressEvent::RequestFailed {
                label: label.into(),
                message,
            },
        );
    }
}
pub(crate) async fn fail_record(record: &Record, error: &str) -> Option<String> {
    let started_at = match state_snapshot(record) {
        TaskState::Pending => None,
        TaskState::Processing { started_at } => Some(started_at),
        TaskState::Completed { .. } | TaskState::Failed { .. } => return None,
    };
    cleanup_input(&record.input).await;
    let mut state = record_state(record);
    if matches!(*state, TaskState::Pending | TaskState::Processing { .. }) {
        let error = crate::error::sanitize_vlm_error_bytes(error.as_bytes(), 4096);
        *state = TaskState::Failed {
            error: error.clone(),
            started_at,
            completed_at: timestamp(),
            terminal_at: Instant::now(),
        };
        Some(error)
    } else {
        None
    }
}
pub(crate) async fn cleanup_input(input: &JobInput) {
    let root = input.root.path().to_owned();
    let stem = input.stem.clone();
    let _ = tokio::task::spawn_blocking(move || cleanup_failure(&root, &stem)).await;
}
pub(crate) fn cleanup_failure(root: &FsPath, stem: &str) {
    let _ = std::fs::remove_file(root.join("result.zip"));
    let _ = std::fs::remove_file(root.join("result.zip.partial"));
    let _ = std::fs::remove_file(root.join("result.json"));
    let _ = std::fs::remove_file(root.join("result.json.partial"));
    let _ = std::fs::remove_dir_all(root.join(stem));
}
