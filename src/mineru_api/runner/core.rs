use super::super::{
    InputDocument, RemoteEnv, RemoteOptions, TaskFailure, archive, http::MineruApiClient, planning,
};
use super::cancel::CancellationGuard;
use super::stage::{stage, stems, task_label};
use crate::{OfficeWorkers, ProgressCallback, ProgressEvent, RasterWorkers};
use futures_util::future::join_all;
use std::{
    path::Path,
    sync::{Arc, Mutex, atomic::AtomicBool},
};

pub(super) async fn run_core_owned(
    documents: Vec<InputDocument>,
    output: &Path,
    api_url: &str,
    options: RemoteOptions,
    env: RemoteEnv,
    events: Option<ProgressCallback>,
    command_events: Option<crate::command::CommandCallback>,
    route: crate::OfficialPdfOptions,
    office: OfficeWorkers,
    raster: RasterWorkers,
    response_cap: usize,
    service: crate::command::service::ResolvedService,
) -> Result<Vec<TaskFailure>, String> {
    let cancellation = Arc::new(AtomicBool::new(false));
    let publication_gate = Arc::new(Mutex::new(()));
    let mut cancellation_guard = CancellationGuard::new(
        Arc::clone(&cancellation),
        Arc::clone(&publication_gate),
        office.clone(),
        raster.clone(),
    );
    let result = run_core(
        documents,
        output,
        api_url,
        options,
        env,
        events,
        command_events,
        Some((&route, response_cap, &office, &raster)),
        Some(cancellation),
        Some(publication_gate),
        service,
    )
    .await;
    office.drain().await;
    raster.drain().await;
    cancellation_guard.disarm();
    result
}

pub(super) async fn run_core(
    documents: Vec<InputDocument>,
    output: &Path,
    api_url: &str,
    options: RemoteOptions,
    env: RemoteEnv,
    events: Option<ProgressCallback>,
    command_events: Option<crate::command::CommandCallback>,
    preview: Option<(
        &crate::OfficialPdfOptions,
        usize,
        &OfficeWorkers,
        &RasterWorkers,
    )>,
    cancellation: Option<Arc<AtomicBool>>,
    publication_gate: Option<Arc<Mutex<()>>>,
    service: crate::command::service::ResolvedService,
) -> Result<Vec<TaskFailure>, String> {
    archive::preflight_output_root(output)?;
    let client = Arc::new(MineruApiClient::new_with_transport(
        api_url,
        service.api_connect_timeout,
        service.api_acquisition_timeout,
        service.api_send_timeout,
        service.api_poll_interval,
        options.api_key.clone(),
    )?);
    let health = client.health().await?;
    let tasks = planning::plan_tasks(options.backend, &documents, health.processing_window_size)?;
    let concurrency = planning::effective_concurrency(
        env.max_concurrent_requests,
        health.max_concurrent_requests,
        tasks.len(),
    )?;
    crate::command::emit_command(
        &command_events,
        crate::command::CommandEvent::RunPlanned {
            documents: 0,
            api_tasks: tasks.len(),
        },
    );
    let output = output.to_path_buf();
    let mut failures = Vec::new();
    for wave in tasks.chunks(concurrency) {
        let staged = join_all(wave.iter().cloned().map(|task| {
            let client = Arc::clone(&client);
            let options = options.clone();
            let task_events = command_events
                .as_ref()
                .map(|events| {
                    crate::command::scoped_progress(
                        Some(Arc::clone(events)),
                        crate::command::CommandScope::ApiTask(crate::command::ApiTaskId(
                            task.index,
                        )),
                    )
                })
                .or_else(|| events.clone());
            async move {
                let result = stage(client, &options, env, task.clone(), task_events.clone()).await;
                (task, task_events, result)
            }
        }))
        .await;
        for (task, task_events, result) in staged {
            match result {
                Ok(zip) => {
                    crate::progress_events::emit(
                        &task_events,
                        ProgressEvent::ApiExtracting {
                            label: task_label(&task),
                        },
                    );
                    let destination = output.clone();
                    let index = task.index;
                    let stems = stems(&task.documents);
                    let cancellation_for_extract = cancellation.clone();
                    let publication_gate_for_extract = publication_gate.clone();
                    let extracted = tokio::task::spawn_blocking(move || {
                        if let Some(cancellation) = cancellation_for_extract.as_deref() {
                            zip.extract_cancellable(
                                &destination,
                                options.archive_limits,
                                cancellation,
                                publication_gate_for_extract.as_deref(),
                            )
                        } else {
                            zip.extract(&destination, options.archive_limits)
                        }
                    })
                    .await
                    .unwrap_or_else(|_| Err("internal archive extraction task failed".into()));
                    if let Err(message) = extracted {
                        crate::progress_events::emit(
                            &task_events,
                            ProgressEvent::ApiFailed {
                                label: task_label(&task),
                                message: message.clone(),
                            },
                        );
                        failures.push(TaskFailure {
                            task_index: index,
                            document_stems: stems,
                            message,
                        });
                    } else {
                        if let Some((route, response_cap, office, raster)) = preview {
                            for document in &task.documents {
                                let kind = crate::DocumentKind::from_suffix(&document.suffix)
                                    .ok_or_else(|| {
                                        format!("unsupported document kind: {}", document.suffix)
                                    })?;
                                if let Err(message) =
                                crate::mineru_api::remote_preview::prepare_and_publish_downloaded(
                                    &output,
                                    &document.stem,
                                    kind,
                                    route,
                                    office,
                                    raster,
                                    task_events.clone(),
                                    response_cap,
                                    service.ooxml,
                                    cancellation.clone(),
                                    publication_gate.clone(),
                                )
                                .await
                            {
                                crate::progress_events::emit(
                                    &task_events,
                                    ProgressEvent::ApiWarning {
                                        label: task_label(&task),
                                        message,
                                    },
                                );
                            }
                            }
                        }
                        crate::progress_events::emit(
                            &task_events,
                            ProgressEvent::ApiCompleted {
                                label: task_label(&task),
                            },
                        );
                    }
                }
                Err(message) => {
                    crate::progress_events::emit(
                        &task_events,
                        ProgressEvent::ApiFailed {
                            label: task_label(&task),
                            message: message.clone(),
                        },
                    );
                    failures.push(TaskFailure {
                        task_index: task.index,
                        document_stems: stems(&task.documents),
                        message,
                    })
                }
            }
        }
    }
    failures.sort_by_key(|failure| failure.task_index);
    Ok(failures)
}
