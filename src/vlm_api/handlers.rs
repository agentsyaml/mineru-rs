use super::*;

pub(crate) async fn health(State(app): State<App>) -> Json<serde_json::Value> {
    Json(
        json!({"status":"healthy","protocol_version":2,"max_concurrent_requests":app.concurrency,"processing_window_size":app.route.processing_window_size,"task_count":app.records.lock().unwrap().len()}),
    )
}

pub(crate) async fn submit(
    State(app): State<App>,
    _: PublicPostPolicy,
    RequestAuthority(authority): RequestAuthority,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let Some(deadline) = Instant::now().checked_add(app.route.total_deadline) else {
        rejected(&app.events, REQUEST_DEADLINE_EXPIRED);
        return error(StatusCode::REQUEST_TIMEOUT, REQUEST_DEADLINE_EXPIRED);
    };
    let mut form = match form {
        Ok(form) => form,
        Err(rejection) => {
            rejected(&app.events, "invalid multipart form");
            return rejection.into_response();
        }
    };
    reap_workers(&app.workers, &app.records, &app.events).await;
    let Some(slot) = reserve(&app) else {
        rejected(&app.events, "task capacity is full");
        return error(StatusCode::SERVICE_UNAVAILABLE, "task capacity is full");
    };
    let parsed = parse_form_until(&mut form, &app.output_root, app.limits, slot, deadline).await;
    match parsed {
        Ok(input) => {
            let sequence = app.ids.fetch_add(1, Ordering::Relaxed);
            let id = format!("local-{sequence}");
            let record = Arc::new(Record {
                sequence,
                base_url: format!("http://{authority}"),
                input,
                state: Mutex::new(TaskState::Pending),
                created_at: timestamp(),
            });
            app.records
                .lock()
                .unwrap()
                .insert(id.clone(), record.clone());
            let context = worker_context(&app);
            let value = status_snapshot(&app, &id, &record);
            let spawned = {
                let mut workers = app.workers.lock().unwrap();
                if let Some(workers) = workers.as_mut() {
                    crate::progress_events::emit(
                        &app.events,
                        ProgressEvent::RequestAccepted { label: id.clone() },
                    );
                    let task_id = workers
                        .tasks
                        .spawn(worker(
                            context,
                            record.clone(),
                            id.clone(),
                            app.events.clone(),
                        ))
                        .id();
                    workers
                        .associations
                        .insert(task_id, WorkerAssociation::Async(id.clone()));
                    true
                } else {
                    false
                }
            };
            if !spawned {
                fail_record(&record, "task service is shutting down").await;
                rejected(&app.events, "task service is shutting down");
                return error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "task service is shutting down",
                );
            }
            let mut value = value;
            value["message"] = json!("Task submitted successfully");
            (StatusCode::ACCEPTED, Json(value)).into_response()
        }
        Err((code, msg)) => {
            rejected(&app.events, msg);
            error(code, msg)
        }
    }
}
pub(crate) async fn file_parse(
    State(app): State<App>,
    _: PublicPostPolicy,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let Some(deadline) = Instant::now().checked_add(app.route.total_deadline) else {
        rejected(&app.events, REQUEST_DEADLINE_EXPIRED);
        return error(StatusCode::REQUEST_TIMEOUT, REQUEST_DEADLINE_EXPIRED);
    };
    let mut form = match form {
        Ok(form) => form,
        Err(rejection) => {
            rejected(&app.events, "invalid multipart form");
            return rejection.into_response();
        }
    };
    reap_workers(&app.workers, &app.records, &app.events).await;
    let Some(slot) = reserve(&app) else {
        rejected(&app.events, "task capacity is full");
        return error(StatusCode::SERVICE_UNAVAILABLE, "task capacity is full");
    };
    let input =
        match parse_form_until(&mut form, &app.output_root, app.limits, slot, deadline).await {
            Ok(input) => Arc::new(input),
            Err((code, message)) => {
                rejected(&app.events, message);
                return error(code, message);
            }
        };
    let (sender, receiver) = oneshot::channel();
    let label = input.stem.clone();
    let guard = SyncWorkerGuard::new(
        input,
        SyncCompletion::with_events(sender, app.events.clone(), label.clone()),
    );
    let receiver = match spawn_sync_worker(
        &app.workers,
        worker_context(&app),
        guard,
        &app.events,
        label,
    ) {
        Ok(()) => receiver,
        Err(guard) => {
            guard.discard();
            drop(receiver);
            rejected(&app.events, "task service is shutting down");
            return error(
                StatusCode::SERVICE_UNAVAILABLE,
                "task service is shutting down",
            );
        }
    };
    match receiver.await {
        Ok(Ok(result)) => stream_result(result, None).await,
        Ok(Err((status, message))) => (status, Json(json!({"detail":message}))).into_response(),
        Err(_) => error(StatusCode::CONFLICT, "task worker terminated unexpectedly"),
    }
}

pub(crate) async fn status(State(app): State<App>, Path(id): Path<String>) -> Response {
    let Some(record) = app.records.lock().unwrap().get(&id).cloned() else {
        return error(StatusCode::NOT_FOUND, "unknown task");
    };
    Json(status_snapshot(&app, &id, &record)).into_response()
}
pub(crate) async fn result(State(app): State<App>, Path(id): Path<String>) -> Response {
    let Some(record) = app.records.lock().unwrap().get(&id).cloned() else {
        return error(StatusCode::NOT_FOUND, "unknown task");
    };
    let result = {
        let state = record_state(&record);
        match &*state {
            TaskState::Completed { result, .. } => result.clone(),
            TaskState::Pending | TaskState::Processing { .. } => {
                return (
                    StatusCode::ACCEPTED,
                    Json(json!({"status":"processing","message":"task is not complete"})),
                )
                    .into_response();
            }
            TaskState::Failed { error: message, .. } => {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({"status":"failed","message":message})),
                )
                    .into_response();
            }
        }
    };
    stream_result(result, Some(record)).await
}
pub(crate) async fn stream_result(result: ResultFile, record: Option<Arc<Record>>) -> Response {
    let content_type = result.content_type;
    let file = match tokio::fs::File::open(&result.path).await {
        Ok(file) => file,
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "result is unavailable"),
    };
    let stream = stream::try_unfold(
        (Some(file), result, record),
        |(file, result, record)| async move {
            let Some(mut file) = file else {
                return Ok::<
                    Option<(
                        bytes::Bytes,
                        (Option<tokio::fs::File>, ResultFile, Option<Arc<Record>>),
                    )>,
                    std::io::Error,
                >(None);
            };
            let mut buf = vec![0; 65536];
            let n = tokio::io::AsyncReadExt::read(&mut file, &mut buf).await?;
            Ok(if n == 0 {
                None
            } else {
                Some((
                    bytes::Bytes::copy_from_slice(&buf[..n]),
                    (Some(file), result, record),
                ))
            })
        },
    );
    (
        [(header::CONTENT_TYPE, content_type)],
        Body::from_stream(stream),
    )
        .into_response()
}
