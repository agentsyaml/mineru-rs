use super::*;

#[derive(Clone)]
pub(crate) struct App {
    pub(crate) public_listener: bool,
    pub(crate) allow_public_http_client: bool,
    pub(crate) records: Arc<Mutex<HashMap<String, Arc<Record>>>>,
    pub(crate) slots: Arc<Semaphore>,
    pub(crate) gate: Arc<Semaphore>,
    pub(crate) ids: Arc<AtomicU64>,
    pub(crate) output_root: PathBuf,
    pub(crate) route: OfficialPdfOptions,
    pub(crate) env_formula: Option<bool>,
    pub(crate) env_table: Option<bool>,
    pub(crate) env_image_analysis: Option<bool>,
    pub(crate) concurrency: usize,
    pub(crate) official_page_concurrency: usize,
    pub(crate) concurrency_model: ConcurrencyModel,
    pub(crate) retention: Duration,
    pub(crate) cleanup_interval: Duration,
    pub(crate) workers: Arc<Mutex<Option<WorkerRegistry>>>,
    pub(crate) office_workers: OfficeWorkers,
    pub(crate) raster_workers: RasterWorkers,
    pub(crate) limits: RequestLimits,
    pub(crate) record_cap: usize,
    pub(crate) server_zip_cap: u64,
    pub(crate) totals: crate::document_limits::OfficialDocumentTotals,
    pub(crate) ooxml: crate::command::service::OoxmlLimits,
    pub(crate) vlm_text_before_image: bool,
    pub(crate) vlm_allow_truncated_content: bool,
    pub(crate) vlm_allow_remote_images: bool,
    pub(crate) vlm_allow_private_remote_images: bool,
    pub(crate) events: Option<ProgressCallback>,
    /// Frozen VLM transport base config, resolved once at startup.
    pub(crate) http_config: VlmHttpConfig,
    pub(crate) temperature_retry: bool,
    #[cfg(test)]
    pub(crate) test_http: Option<VlmHttpConfig>,
}

/// Constructs the service's office helper from the frozen startup policy.
pub(crate) fn office_workers_from(config: &ServiceConfig) -> OfficeWorkers {
    match config.office_limits {
        Some(limits) => OfficeWorkers::with_executable_and_policy(
            std::env::current_exe()
                .map(|exe| {
                    exe.with_file_name(if cfg!(windows) {
                        "mineru-office-convert.exe"
                    } else {
                        "mineru-office-convert"
                    })
                })
                .unwrap_or_else(|_| PathBuf::from("mineru-office-convert")),
            limits,
            config.ooxml,
        ),
        None => OfficeWorkers::new().unwrap_or_else(|_| {
            OfficeWorkers::with_executable(PathBuf::from("mineru-office-convert"))
        }),
    }
}
pub(crate) struct WorkerRegistry {
    pub(crate) tasks: JoinSet<()>,
    pub(crate) associations: HashMap<tokio::task::Id, WorkerAssociation>,
}
impl WorkerRegistry {
    pub(crate) fn new() -> Self {
        Self {
            tasks: JoinSet::new(),
            associations: HashMap::new(),
        }
    }
}
pub(crate) type SyncOutcome = Result<ResultFile, (StatusCode, String)>;
#[derive(Clone)]
pub(crate) struct SyncCompletion {
    sender: Arc<Mutex<Option<oneshot::Sender<SyncOutcome>>>>,
    events: Option<ProgressCallback>,
    label: String,
    document: String,
}
impl SyncCompletion {
    #[cfg(test)]
    pub(crate) fn new(sender: oneshot::Sender<SyncOutcome>) -> Self {
        Self::with_events(sender, None, String::new())
    }
    pub(crate) fn with_events(
        sender: oneshot::Sender<SyncOutcome>,
        events: Option<ProgressCallback>,
        label: String,
    ) -> Self {
        Self {
            sender: Arc::new(Mutex::new(Some(sender))),
            events,
            document: label.clone(),
            label,
        }
    }
    pub(crate) fn complete(&self, outcome: SyncOutcome) {
        if let Some(sender) = self.take_sender() {
            let failure = match &outcome {
                Ok(_) => None,
                Err((_, message)) => Some(message.clone()),
            };
            Self::deliver(Some(sender), outcome);
            if let Some(message) = failure {
                crate::progress_events::emit(
                    &self.events,
                    ProgressEvent::DocumentFailed {
                        document: self.document.clone(),
                        message: message.clone(),
                    },
                );
                crate::progress_events::emit(
                    &self.events,
                    ProgressEvent::RequestFailed {
                        label: self.label.clone(),
                        message,
                    },
                );
            } else {
                crate::progress_events::emit(
                    &self.events,
                    ProgressEvent::RequestCompleted {
                        label: self.label.clone(),
                    },
                );
            }
        }
    }
    fn take_sender(&self) -> Option<oneshot::Sender<SyncOutcome>> {
        self.sender
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }
    fn deliver(sender: Option<oneshot::Sender<SyncOutcome>>, outcome: SyncOutcome) {
        if let Some(sender) = sender {
            drop(sender.send(outcome));
        } else {
            drop(outcome);
        }
    }
}
pub(crate) enum WorkerAssociation {
    Async(String),
    Sync(SyncCompletion),
}
pub(crate) struct SyncWorkerGuard {
    pub(crate) input: Option<Arc<JobInput>>,
    pub(crate) completion: SyncCompletion,
    armed: bool,
}
impl SyncWorkerGuard {
    pub(crate) fn new(input: Arc<JobInput>, completion: SyncCompletion) -> Self {
        Self {
            input: Some(input),
            completion,
            armed: true,
        }
    }
    pub(crate) fn success(mut self, mut result: ResultFile) {
        self.armed = false;
        result.keepalive = self.input.take();
        self.completion.complete(Ok(result));
    }
    pub(crate) fn failure(mut self, error: (StatusCode, String)) {
        self.armed = false;
        drop(self.input.take());
        self.completion.complete(Err(error));
    }
    pub(crate) fn discard(mut self) {
        drop(self.completion.take_sender());
        self.armed = false;
        drop(self.input.take());
    }
}
impl Drop for SyncWorkerGuard {
    fn drop(&mut self) {
        if self.armed {
            self.armed = false;
            // Approved service flow never aborts this task; arbitrary cancellation while pathful work is awaited is unsafe/out of scope.
            if let Some(input) = self.input.take() {
                cleanup_failure(input.root.path(), &input.stem);
                drop(input);
            }
            self.completion.complete(Err((
                StatusCode::CONFLICT,
                "task worker terminated unexpectedly".into(),
            )));
        }
    }
}
#[derive(Clone, Copy)]
pub(crate) struct RequestLimits {
    pub(crate) body: usize,
    pub(crate) file: u64,
    pub(crate) text: usize,
    pub(crate) text_total: usize,
    pub(crate) fields: usize,
}
#[derive(Clone)]
pub(crate) struct WorkerContext {
    pub(crate) gate: Arc<Semaphore>,
    pub(crate) route: OfficialPdfOptions,
    pub(crate) env_formula: Option<bool>,
    pub(crate) env_table: Option<bool>,
    pub(crate) env_image_analysis: Option<bool>,
    pub(crate) official_page_concurrency: usize,
    pub(crate) concurrency_model: ConcurrencyModel,
    pub(crate) office_workers: OfficeWorkers,
    pub(crate) raster_workers: RasterWorkers,
    pub(crate) events: Option<ProgressCallback>,
    pub(crate) server_zip_cap: u64,
    pub(crate) totals: crate::document_limits::OfficialDocumentTotals,
    pub(crate) ooxml: crate::command::service::OoxmlLimits,
    pub(crate) vlm_text_before_image: bool,
    pub(crate) vlm_allow_truncated_content: bool,
    pub(crate) vlm_allow_remote_images: bool,
    pub(crate) vlm_allow_private_remote_images: bool,
    /// Frozen VLM transport base config; the worker clones this instead of re-reading the
    /// ambient environment per task.
    pub(crate) http_config: VlmHttpConfig,
    pub(crate) temperature_retry: bool,
    #[cfg(test)]
    pub(crate) test_http: Option<VlmHttpConfig>,
}
