use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) async fn run_official_hybrid_documents(
    options: &DirectOptions,
    route: &OfficialPdfOptions,
    config: OfficialHybridConfig,
    worker_mode: Option<super::OfficialWorkerMode>,
    candidates: &[(usize, PathBuf, DocumentKind, String)],
    doomed: &HashSet<PathBuf>,
    output: &Path,
    command_events: &Option<super::CommandCallback>,
    events: &Option<ProgressCallback>,
    failures: &mut Vec<(String, String)>,
) -> Result<(), DirectError> {
    let mut doomed = doomed.clone();
    for (candidate_id, path, kind, stem) in candidates {
        if doomed.contains(path) {
            continue;
        }
        let preflight = snapshot(
            path,
            route.max_pdf_bytes,
            options.document_limits.max_input_bytes,
        )
        .and_then(|snapshot| validate_official_hybrid_input(*kind, route, &snapshot.bytes));
        if let Err(error) = preflight {
            let message = error.to_string();
            let task_events = document_events(command_events, events, *candidate_id);
            emit_event(
                &task_events,
                ProgressEvent::DocumentFailed {
                    document: stem.clone(),
                    message: message.clone(),
                },
            );
            failures.push((stem.clone(), message));
            doomed.insert(path.clone());
        }
    }
    if doomed.len() == candidates.len() {
        return Err(err(format_failures(failures)));
    }

    // Automatic selection must use the fully validated runnable set, not just size/feature gates.
    let runnable = candidates
        .iter()
        .filter(|(_, path, _, _)| !doomed.contains(path))
        .count();
    let worker_mode = worker_mode.unwrap_or_else(|| {
        if runnable == 1 {
            super::OfficialWorkerMode::PerDocument
        } else {
            super::OfficialWorkerMode::Persistent
        }
    });
    let persistent_worker = if worker_mode == super::OfficialWorkerMode::Persistent {
        let session = OfficialSessionConfig::new(
            config.model_base_dir.clone(),
            config.config.clone(),
            config.api_key.clone(),
            config.model_name.clone(),
        )
        .map_err(err)?;
        Some(OfficialPersistentWorker::new(config.python.clone(), session).map_err(err)?)
    } else {
        None
    };
    for (candidate_id, path, kind, stem) in candidates {
        if doomed.contains(path) {
            continue;
        }
        let task_events = document_events(command_events, events, *candidate_id);
        emit_event(
            &task_events,
            ProgressEvent::DocumentStarted {
                document: stem.clone(),
            },
        );
        let result: Result<(), DirectError> = async {
            let deadline = Instant::now()
                .checked_add(route.total_deadline)
                .ok_or_else(|| err("input deadline overflow"))?;
            let bytes = snapshot(
                path,
                route.max_pdf_bytes,
                options.document_limits.max_input_bytes,
            )?
            .bytes;
            validate_official_hybrid_input(*kind, route, &bytes)?;
            emit_event(
                &task_events,
                ProgressEvent::DocumentPrepared {
                    document: stem.clone(),
                },
            );
            let page_range = if *kind == DocumentKind::Pdf
                && (route.start_page != 0 || route.end_page.is_some())
            {
                Some(official_page_range(*kind, route)?.expect("selected official page range"))
            } else {
                None
            };
            let request = OfficialRequest::new(
                request_tier(options).into(),
                options.method.clone(),
                route.image_analysis,
                page_range,
                config.server_url.clone(),
                config.api_key.clone(),
                config.model_name.clone(),
                config.model_base_dir.clone(),
                config.config.clone(),
                options.document_limits.max_output_bytes,
                PathBuf::new(),
                PathBuf::new(),
            );
            let bundle = if let Some(worker) = persistent_worker.as_ref() {
                worker.run(&bytes, kind.suffix(), request, deadline).await?
            } else {
                let worker = OfficialWorker::new(config.python.clone()).map_err(err)?;
                worker.run(&bytes, kind.suffix(), request, deadline).await?
            };
            crate::hybrid_v4_output::validate_and_publish(
                bundle.path(),
                output,
                stem,
                options.document_limits.max_output_bytes,
            )?;
            Ok(())
        }
        .await;
        if let Err(error) = result {
            let message = error.to_string();
            emit_event(
                &task_events,
                ProgressEvent::DocumentFailed {
                    document: stem.clone(),
                    message: message.clone(),
                },
            );
            failures.push((stem.clone(), message));
            continue;
        }
        emit_event(
            &task_events,
            ProgressEvent::DocumentCompleted {
                document: stem.clone(),
            },
        );
    }
    if let Some(worker) = persistent_worker.as_ref() {
        worker.shutdown().await.map_err(err)?;
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(err(format_failures(failures)))
    }
}
