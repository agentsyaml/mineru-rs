use super::*;

/// Serve protocol 2 on an already-bound listener.
pub async fn serve(
    listener: tokio::net::TcpListener,
    config: ServiceConfig,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), std::io::Error> {
    serve_inner(listener, config, None, shutdown).await
}

pub struct ServiceBuilder {
    config: ServiceConfig,
    official_runtime: Option<crate::official::OfficialRuntime>,
}
impl ServiceBuilder {
    pub fn new(config: ServiceConfig) -> Self {
        Self {
            config,
            official_runtime: None,
        }
    }
    pub fn with_official_runtime(mut self, runtime: crate::official::OfficialRuntime) -> Self {
        self.official_runtime = Some(runtime);
        self
    }
    pub async fn serve(
        self,
        listener: tokio::net::TcpListener,
        shutdown: impl Future<Output = ()> + Send + 'static,
    ) -> Result<(), std::io::Error> {
        serve_inner(listener, self.config, self.official_runtime, shutdown).await
    }
}

async fn serve_inner(
    listener: tokio::net::TcpListener,
    config: ServiceConfig,
    official_runtime: Option<crate::official::OfficialRuntime>,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), std::io::Error> {
    let transport_policy = config
        .document_limits
        .unwrap_or_else(crate::DocumentLimitPolicy::defaults);
    let totals = config
        .document_limits
        .map(crate::document_limits::OfficialDocumentTotals::from_policy)
        .unwrap_or_else(|| {
            crate::document_limits::OfficialDocumentTotals::from_options(&config.route)
        });
    // The service request caps are the resolved Phase-1B server policy (default -> frozen
    // environment -> explicit CLI), not a re-derivation from client document limits.
    let limits = config.limits;
    let addr = listener.local_addr()?;
    let public_listener = !addr.ip().is_loopback();
    if public_listener && !config.public_bind_exposed {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "vlm API requires a loopback listener",
        ));
    }
    std::fs::create_dir_all(&config.output_root)?;
    #[cfg(test)]
    let shutdown_probe = config.shutdown_probe.clone();
    #[cfg(test)]
    let office_workers = match config.test_office.clone() {
        Some(workers) => workers,
        None => office_workers_from(&config),
    };
    #[cfg(not(test))]
    let office_workers = office_workers_from(&config);
    let app = App {
        public_listener,
        allow_public_http_client: config.allow_public_http_client,
        records: Arc::new(Mutex::new(HashMap::new())),
        slots: Arc::new(Semaphore::new(config.record_cap)),
        gate: Arc::new(Semaphore::new(config.concurrency)),
        ids: Arc::new(AtomicU64::new(1)),
        output_root: config.output_root,
        route: config.route,
        env_formula: config.formula,
        env_table: config.table,
        env_image_analysis: config.image_analysis,
        official_page_concurrency: config.official_page_concurrency,
        concurrency_model: config.concurrency_model,
        concurrency: config.concurrency,
        retention: config.retention,
        cleanup_interval: config.cleanup_interval,
        workers: Arc::new(Mutex::new(Some(WorkerRegistry::new()))),
        office_workers,
        raster_workers: RasterWorkers::default(),
        limits,
        record_cap: config.record_cap,
        server_zip_cap: transport_policy.server_zip_bytes,
        totals,
        ooxml: config.ooxml,
        vlm_text_before_image: config.vlm_text_before_image,
        vlm_allow_truncated_content: config.vlm_allow_truncated_content,
        vlm_allow_remote_images: config.vlm_allow_remote_images,
        vlm_allow_private_remote_images: config.vlm_allow_private_remote_images,
        events: config.progress_callback,
        http_config: config.http_config,
        temperature_retry: config.temperature_retry,
        #[cfg(test)]
        test_http: config.test_http,
    };
    let official_service = match official_runtime {
        Some(runtime) => Some(crate::vlm_api_official::start(
            runtime,
            app.slots.clone(),
            app.gate.clone(),
            app.ids.clone(),
            app.retention,
            app.limits.file,
            app.limits.body,
            app.server_zip_cap,
        )?),
        None => None,
    };
    let (cleanup_stop, mut cleanup_stopped) = oneshot::channel();
    let cleanup_app = app.clone();
    let cleanup_official = official_service.clone();
    let cleanup = tokio::spawn(async move {
        let mut tick = tokio::time::interval(cleanup_app.cleanup_interval);
        tick.tick().await;
        loop {
            tokio::select! {
                _ = tick.tick() => { cleanup_records(&cleanup_app.records, cleanup_app.retention); reap_workers(&cleanup_app.workers, &cleanup_app.records, &cleanup_app.events).await; if let Some(service) = &cleanup_official { service.cleanup_expired().await; } }
                _ = &mut cleanup_stopped => break,
            }
        }
    });
    let router = Router::<App>::new()
        .route("/health", get(health))
        .route("/tasks", post(submit))
        .route("/file_parse", post(file_parse))
        .route("/tasks/{id}", get(status))
        .route("/tasks/{id}/result", get(result))
        .layer(DefaultBodyLimit::max(app.limits.body))
        .with_state(app.clone());
    let router = match &official_service {
        Some(service) => router.merge(
            service
                .router()
                .route_layer(from_fn_with_state(app.clone(), official_submission_policy)),
        ),
        None => router.route("/v1/health", get(official_v1_health)),
    };
    crate::progress_events::emit(
        &app.events,
        ProgressEvent::ServerStarted {
            address: addr.to_string(),
        },
    );
    let shutdown_service = official_service.clone();
    let shutdown_signal = async move {
        shutdown.await;
        if let Some(service) = shutdown_service {
            service.stop_admissions();
        }
    };
    let result = axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal)
        .await;
    let _ = cleanup_stop.send(());
    let _ = cleanup.await;
    let workers = { app.workers.lock().unwrap().take() };
    if let Some(mut workers) = workers {
        while let Some(exit) = workers.tasks.join_next_with_id().await {
            let association = match exit {
                Ok((id, ())) => workers.associations.remove(&id),
                Err(error) => workers.associations.remove(&error.id()),
            };
            if let Some(association) = association {
                inspect_worker_exit(&app.records, association, &app.events).await;
            }
        }
    }
    #[cfg(test)]
    if let Some(probe) = &shutdown_probe {
        let _ = probe.send("service_workers");
    }
    app.office_workers.drain().await;
    #[cfg(test)]
    if let Some(probe) = &shutdown_probe {
        let _ = probe.send("office");
    }
    app.raster_workers.drain().await;
    #[cfg(test)]
    if let Some(probe) = &shutdown_probe {
        let _ = probe.send("raster");
    }
    app.records.lock().unwrap().clear();
    if let Some(service) = &official_service {
        service
            .shutdown()
            .await
            .map_err(|error| std::io::Error::other(error.to_string()))?;
    }
    #[cfg(test)]
    if let Some(probe) = &shutdown_probe {
        let _ = probe.send("records");
    }
    crate::progress_events::emit(&app.events, ProgressEvent::ServerStopped);
    result
}
pub(crate) async fn official_v1_health() -> Json<crate::official_api::Health> {
    Json(crate::official_api::Health {
        status: "ok",
        version: crate::official_worker::PACKAGE_VERSION,
        features: crate::official_api::HealthFeatures {
            task_output_formats: Vec::new(),
            sources: Vec::new(),
        },
        runtime: None,
    })
}
pub(crate) fn error(code: StatusCode, message: &'static str) -> Response {
    (code, Json(json!({"detail":message}))).into_response()
}
pub(crate) const PUBLIC_CLIENT_DISABLED: &str = "public HTTP-client requests are disabled";
