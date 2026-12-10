use super::*;

pub(crate) fn rejected(events: &Option<ProgressCallback>, message: &'static str) {
    crate::progress_events::emit(
        events,
        ProgressEvent::RequestRejected {
            message: message.into(),
        },
    );
}
pub(crate) fn timestamp() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .expect("system time must format as RFC3339")
}
pub(crate) fn record_state(record: &Record) -> std::sync::MutexGuard<'_, TaskState> {
    record
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
pub(crate) fn state_snapshot(record: &Record) -> TaskState {
    record_state(record).clone()
}

pub(crate) fn reserve(app: &App) -> Option<OwnedSemaphorePermit> {
    let mut records = app.records.lock().unwrap();
    remove_expired(&mut records, app.retention);
    let mut permit = app.slots.clone().try_acquire_owned().ok();
    while permit.is_none() {
        let oldest = records
            .iter()
            .filter_map(|(id, r)| match state_snapshot(r) {
                TaskState::Completed { terminal_at, .. }
                | TaskState::Failed { terminal_at, .. } => Some((id.clone(), terminal_at)),
                _ => None,
            })
            .min_by_key(|(_, at)| *at)
            .map(|(id, _)| id);
        if let Some(id) = oldest {
            records.remove(&id);
            permit = app.slots.clone().try_acquire_owned().ok();
        } else {
            return None;
        }
    }
    permit
}
fn remove_expired(records: &mut HashMap<String, Arc<Record>>, retention: Duration) {
    let now = Instant::now();
    records.retain(|_, r| !matches!(state_snapshot(r), TaskState::Completed { terminal_at, .. } | TaskState::Failed { terminal_at, .. } if now.duration_since(terminal_at) >= retention));
}
pub(crate) fn cleanup_records(
    records: &Arc<Mutex<HashMap<String, Arc<Record>>>>,
    retention: Duration,
) {
    remove_expired(&mut records.lock().unwrap(), retention);
}
pub(crate) async fn reap_workers(
    workers: &Arc<Mutex<Option<WorkerRegistry>>>,
    records: &Arc<Mutex<HashMap<String, Arc<Record>>>>,
    events: &Option<ProgressCallback>,
) {
    let mut ids = Vec::new();
    {
        let mut workers = workers.lock().unwrap();
        let Some(workers) = workers.as_mut() else {
            return;
        };
        while let Some(exit) = workers.tasks.try_join_next_with_id() {
            let association = match exit {
                Ok((id, ())) => workers.associations.remove(&id),
                Err(error) => workers.associations.remove(&error.id()),
            };
            if let Some(association) = association {
                ids.push(association);
            }
        }
    }
    for association in ids {
        inspect_worker_exit(records, association, events).await;
    }
}
pub(crate) async fn inspect_worker_exit(
    records: &Arc<Mutex<HashMap<String, Arc<Record>>>>,
    association: WorkerAssociation,
    events: &Option<ProgressCallback>,
) {
    match association {
        WorkerAssociation::Async(id) => {
            let record = { records.lock().unwrap().get(&id).cloned() };
            if let Some(record) = record {
                if matches!(
                    state_snapshot(&record),
                    TaskState::Pending | TaskState::Processing { .. }
                ) {
                    if let Some(message) =
                        fail_record(&record, "task worker terminated unexpectedly").await
                    {
                        crate::progress_events::emit(
                            events,
                            ProgressEvent::DocumentFailed {
                                document: record.input.stem.clone(),
                                message: message.clone(),
                            },
                        );
                        crate::progress_events::emit(
                            events,
                            ProgressEvent::RequestFailed { label: id, message },
                        );
                    }
                }
            }
        }
        WorkerAssociation::Sync(completion) => completion.complete(Err((
            StatusCode::CONFLICT,
            "task worker terminated unexpectedly".into(),
        ))),
    }
}

pub(crate) fn status_snapshot(app: &App, id: &str, record: &Record) -> serde_json::Value {
    let state = state_snapshot(record);
    let queued_ahead = if matches!(state, TaskState::Pending) {
        app.records
            .lock()
            .unwrap()
            .values()
            .take(app.record_cap)
            .filter(|other| {
                other.sequence < record.sequence
                    && matches!(state_snapshot(other), TaskState::Pending)
            })
            .count()
    } else {
        0
    };
    let (status, started_at, completed_at, error) = match state {
        TaskState::Pending => ("pending", None, None, None),
        TaskState::Processing { started_at } => ("processing", Some(started_at), None, None),
        TaskState::Completed {
            started_at,
            completed_at,
            ..
        } => ("completed", Some(started_at), Some(completed_at), None),
        TaskState::Failed {
            error,
            started_at,
            completed_at,
            ..
        } => ("failed", started_at, Some(completed_at), Some(error)),
    };
    let base = &record.base_url;
    json!({"task_id":id,"status":status,"backend":"vlm-http-client","file_names":[record.input.canonical_filename],"created_at":record.created_at,"started_at":started_at,"completed_at":completed_at,"error":error,"queued_ahead":queued_ahead,"status_url":format!("{base}/tasks/{id}"),"result_url":format!("{base}/tasks/{id}/result")})
}
