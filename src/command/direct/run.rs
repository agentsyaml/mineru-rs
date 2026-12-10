use super::*;

pub(crate) async fn run_with_scoped_events(
    options: DirectOptions,
    office_workers: OfficeWorkers,
    env: super::Environment,
    overrides: super::RunOverrides,
    service: super::service::ResolvedService,
    events: Option<super::CommandCallback>,
    warnings: Option<WarningCallback>,
) -> Result<(), DirectError> {
    let raster_workers = RasterWorkers::default();
    let result = run_inner(
        &options,
        &office_workers,
        &raster_workers,
        None,
        events,
        warnings,
        &env,
        &overrides,
        &service,
    )
    .await;
    office_workers.drain().await;
    raster_workers.drain().await;
    result
}

async fn run_inner(
    options: &DirectOptions,
    office_workers: &OfficeWorkers,
    raster_workers: &RasterWorkers,
    events: Option<ProgressCallback>,
    command_events: Option<super::CommandCallback>,
    warnings: Option<WarningCallback>,
    env: &super::Environment,
    overrides: &super::RunOverrides,
    service: &super::service::ResolvedService,
) -> Result<(), DirectError> {
    let mut resolved = resolved_route(options, env, overrides)?;
    let temperature_retry = if options.local_backend {
        false
    } else {
        super::env::resolve_temperature_retry(&|name| env.os(name), &overrides.core).map_err(err)?
    };
    apply_document_limits(
        &mut resolved.route,
        options.document_limits,
        &overrides.core,
    )?;
    let totals =
        crate::document_limits::OfficialDocumentTotals::from_policy(options.document_limits);
    let route = resolved.route;
    let official_config = options
        .official_hybrid
        .then(|| resolve_official_hybrid(options, env))
        .transpose()?;
    let input = absolute(&options.input)?;
    let output = absolute(&options.output)?;
    let (_, inputs, skipped) = discover_inputs(&input)?;
    if options.official_hybrid
        && let Some((path, kind)) = inputs
            .iter()
            .find(|(_, kind)| !official_image_or_pdf(*kind))
    {
        return Err(err(format!(
            "direct Hybrid accepts only PDF and official image inputs; {} ({}) is unsupported",
            path.display(),
            kind.suffix()
        )));
    }
    if options.local_backend
        && let Some((path, kind)) = inputs
            .iter()
            .find(|(_, kind)| !kind.is_legacy_office() && *kind != DocumentKind::Pdf)
    {
        return Err(err(format!(
            "backend=local supports AnyDoc legacy Office formats and native text PDFs; input \"{}\" ({}) is unsupported (images and OOXML inputs require a VLM backend)",
            path.display(),
            kind.suffix()
        )));
    }
    if options.local_backend
        && inputs.iter().any(|(_, kind)| *kind == DocumentKind::Pdf)
        && (route.start_page != 0 || route.end_page.is_some())
    {
        return Err(err(
            "backend=local native PDF Markdown does not support --start/--end page selection",
        ));
    }
    let input_dir = if std::fs::symlink_metadata(&input)?.is_dir() {
        Some(open_dir(&input)?)
    } else {
        None
    };
    let mut validation = route.clone();
    if !inputs.iter().any(|(_, kind)| *kind == DocumentKind::Pdf) {
        validation.start_page = 0;
        validation.end_page = None;
    }
    validation.validate()?;
    let allocated = allocate_input_stems(&inputs)?;
    let candidates: Vec<_> = inputs
        .into_iter()
        .zip(allocated)
        .enumerate()
        .map(|(index, ((p, kind), stem))| {
            output_chain(
                &output,
                &stem,
                input_dir.as_ref(),
                output_target(options, kind),
            )?;
            Ok((index + 1, p, kind, stem))
        })
        .collect::<Result<_, DirectError>>()?;
    super::emit_command(
        &command_events,
        super::CommandEvent::RunPlanned {
            documents: candidates.len(),
            api_tasks: 0,
        },
    );
    for path in skipped {
        emit_warning(&warnings, "unsupported input", &path.display().to_string());
    }
    // Advisory batch preflight: announce every document that will be rejected before any parsing
    // starts — either by a preparation limit or by a missing office feature. `snapshot` remains
    // the final enforcer for limits; doomed documents are skipped in the main loop below so the
    // rest of the batch still runs.
    let mut failures: Vec<(String, String)> = Vec::new();
    let mut doomed: HashSet<PathBuf> = HashSet::new();
    #[cfg(feature = "legacy-office")]
    let mut legacy_recommendation_emitted = false;
    for (candidate_id, path, kind, stem) in &candidates {
        let Ok(metadata) = std::fs::symlink_metadata(path) else {
            continue;
        };
        let Some(message) = feature_unavailable_message(*kind)
            .map(str::to_owned)
            .or_else(|| {
                preflight_limit_message(
                    &path.display().to_string(),
                    metadata.len(),
                    *kind,
                    options.document_limits.max_input_bytes,
                    route.max_pdf_bytes,
                    service.ooxml.archive_bytes,
                    service.office.input_bytes,
                )
            })
        else {
            continue;
        };
        #[cfg(feature = "legacy-office")]
        let message = if kind.is_legacy_office()
            && message.contains(crate::legacy_office::LEGACY_PDF_RECOMMENDATION)
        {
            legacy_message_once(message, &mut legacy_recommendation_emitted)
        } else {
            message
        };
        let task_events = document_events(&command_events, &events, *candidate_id);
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
    if !doomed.is_empty() && doomed.len() == candidates.len() {
        return Err(err(format_failures(&failures)));
    }
    if options.official_hybrid {
        return run_official_hybrid_documents(
            options,
            &route,
            official_config.expect("official Hybrid configuration"),
            options.official_worker_mode,
            &candidates,
            &doomed,
            &output,
            &command_events,
            &events,
            &mut failures,
        )
        .await;
    }
    let page_concurrency = crate::official_route::OfficialPageConcurrency::new(
        resolved.page_concurrency,
        route.processing_window_size,
    )
    .map_err(|error| err(error.to_string()))?;
    // The client is lazy so a legacy conversion failure is handled before any VLM discovery or
    // request. Only the client is retained across documents; each prepared document is consumed by
    // the route immediately, keeping resident memory bounded to one.
    let mut client = None;
    let mut client_http = Some(resolved.http);
    for (candidate_id, path, kind, stem) in &candidates {
        if doomed.contains(path) {
            continue;
        }
        let task_events = document_events(&command_events, &events, *candidate_id);
        emit_event(
            &task_events,
            ProgressEvent::DocumentStarted {
                document: stem.clone(),
            },
        );
        let cleanup_warning = cleanup_warning_callback(&warnings);
        let result: Result<(), DirectError> = async {
            let root = output_chain(
                &output,
                stem,
                input_dir.as_ref(),
                output_target(options, *kind),
            )?;
            let deadline = Instant::now()
                .checked_add(route.total_deadline)
                .ok_or_else(|| err("input deadline overflow"))?;
            let bytes = snapshot(
                path,
                route.max_pdf_bytes,
                options.document_limits.max_input_bytes,
            )?
            .bytes;
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .filter(|d| !d.is_zero())
                .ok_or_else(|| err("input deadline expired"))?;
            if options.local_backend && *kind == DocumentKind::Pdf {
                #[cfg(feature = "legacy-office")]
                {
                    let markdown = office_workers
                        .convert_native_pdf(
                            bytes,
                            route.max_pages,
                            native_output_bytes(&route, service, options.document_limits),
                            remaining,
                        )
                        .await
                        .map_err(|error| err(error.to_string()))?;
                    write_native_text(&root, stem, &markdown)?;
                    emit_event(
                        &task_events,
                        ProgressEvent::DocumentPrepared {
                            document: stem.clone(),
                        },
                    );
                    return Ok(());
                }
                #[cfg(not(feature = "legacy-office"))]
                return Err(err(
                    "backend=local native PDF Markdown requires the legacy-office feature (AnyDoc PDF support)",
                ));
            }
            if kind.is_legacy_office() {
                if options.local_backend {
                    #[cfg(feature = "legacy-office")]
                    extract_text_and_write_local(
                        bytes,
                        *kind,
                        &root,
                        stem,
                        office_workers,
                        remaining,
                    )
                    .await?;
                    #[cfg(not(feature = "legacy-office"))]
                    return Err(err(
                        "backend=local requires the legacy-office feature for AnyDoc parsing",
                    ));
                    #[cfg(feature = "legacy-office")]
                    {
                        emit_event(
                            &task_events,
                            ProgressEvent::DocumentPrepared {
                                document: stem.clone(),
                            },
                        );
                        return Ok(());
                    }
                } else {
                    #[cfg(feature = "legacy-office")]
                    {
                        let (prepared, warning) =
                            crate::input_prepare::prepare_legacy_with_warning(
                                bytes,
                                *kind,
                                &route,
                                office_workers,
                                remaining,
                            )
                            .await
                            .map_err(err)?;
                        if let Some(message) = warning {
                            emit_event(
                                &task_events,
                                ProgressEvent::OfficeWarning {
                                    document: stem.clone(),
                                    message: legacy_message_once(
                                        message,
                                        &mut legacy_recommendation_emitted,
                                    ),
                                },
                            );
                        }
                        emit_event(
                            &task_events,
                            ProgressEvent::DocumentPrepared {
                                document: stem.clone(),
                            },
                        );
                        let mut route = route.clone();
                        route.start_page = 0;
                        route.end_page = None;
                        route.total_deadline = deadline
                            .checked_duration_since(Instant::now())
                            .filter(|d| !d.is_zero())
                            .ok_or_else(|| err("input deadline expired"))?;
                        ensure_vlm_client(
                            &mut client,
                            &mut client_http,
                            options,
                            env,
                            resolved.concurrency_model,
                            temperature_retry,
                        )
                        .await?;
                        client
                            .as_ref()
                            .expect("a non-local legacy candidate implies a connected VLM client")
                            .parse_and_write_prepared_pdf_with_totals_and_page_concurrency(
                                prepared,
                                route,
                                &root,
                                stem,
                                task_events.clone(),
                                cleanup_warning,
                                totals,
                                page_concurrency.clone(),
                            )
                            .await
                            .map_err(|e| -> DirectError { Box::new(e) })?;
                        return Ok(());
                    }
                    #[cfg(not(feature = "legacy-office"))]
                    return Err(err(
                        "legacy PDF conversion requires the legacy-office feature",
                    ));
                }
            }
            let (prepared, warning) = prepare_with_warning_and_ooxml(
                bytes,
                *kind,
                &route,
                office_workers,
                raster_workers,
                remaining,
                service.ooxml,
            )
            .await
            .map_err(err)?;
            if let Some(message) = warning {
                emit_event(
                    &task_events,
                    ProgressEvent::OfficeWarning {
                        document: stem.clone(),
                        message,
                    },
                );
            }
            emit_event(
                &task_events,
                ProgressEvent::DocumentPrepared {
                    document: stem.clone(),
                },
            );
            let mut route = route.clone();
            if !kind.supports_page_range() {
                route.start_page = 0;
                route.end_page = None;
            }
            route.total_deadline = deadline
                .checked_duration_since(Instant::now())
                .filter(|d| !d.is_zero())
                .ok_or_else(|| err("input deadline expired"))?;
            ensure_vlm_client(
                &mut client,
                &mut client_http,
                options,
                env,
                resolved.concurrency_model,
                temperature_retry,
            )
            .await?;
            client
                .as_ref()
                .expect("a VLM candidate implies a connected VLM client")
                .parse_and_write_prepared_pdf_with_totals_and_page_concurrency(
                    prepared,
                    route,
                    &root,
                    stem,
                    task_events.clone(),
                    cleanup_warning,
                    totals,
                    page_concurrency.clone(),
                )
                .await
                .map_err(|e| -> DirectError { Box::new(e) })?;
            Ok(())
        }
        .await;
        if let Err(e) = result {
            let message = e.to_string();
            #[cfg(feature = "legacy-office")]
            let message = {
                let mut message = message;
                if !options.local_backend
                    && kind.is_legacy_office()
                    && message.starts_with("legacy best-effort PDF conversion failed")
                {
                    message = legacy_message_once(message, &mut legacy_recommendation_emitted);
                }
                message
            };
            // Client discovery/configuration historically failed before document events. Keep
            // that fail-fast behavior, while conversion errors remain document-scoped so later
            // documents can still run.
            if !options.local_backend && client.is_none() && client_http.is_none() {
                return Err(e);
            }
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
    if failures.is_empty() {
        Ok(())
    } else {
        Err(err(format_failures(&failures)))
    }
}
