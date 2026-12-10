use super::*;

pub(crate) async fn run_task(
    app: &WorkerContext,
    input: &JobInput,
    deadline: Instant,
    task_work_lease: crate::TaskWorkLease,
) -> Result<ResultFile, String> {
    crate::progress_events::emit(
        &app.events,
        ProgressEvent::DocumentStarted {
            document: input.stem.clone(),
        },
    );
    let kind = input.kind;
    let compact = input.root.path().join("selected.pdf");
    let source = if kind == DocumentKind::Pdf {
        let source_input = input.upload.clone();
        let compact_job = compact.clone();
        let start = input.options.start;
        let end = input.options.end;
        let max_pdf_bytes = app.route.max_pdf_bytes;
        remaining(deadline)?;
        tokio::task::spawn_blocking(move || {
            compact_pdf(
                &source_input,
                &compact_job,
                start,
                end,
                max_pdf_bytes,
                deadline,
            )
            .map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| format!("compact join: {error}"))?
        .map_err(|error| format!("compact PDF: {error}"))?;
        remaining(deadline)?;
        compact.clone()
    } else {
        input.upload.clone()
    };
    remaining(deadline)?;
    let source_bytes = tokio::task::spawn_blocking({
        let source = source.clone();
        let cap = app.route.max_pdf_bytes;
        move || read_capped(&source, cap, deadline)
    })
    .await
    .map_err(|error| format!("source read join: {error}"))?
    .map_err(|error| format!("source read: {error}"))?;
    remaining(deadline)?;
    let mut options = app.route.clone();
    options.start_page = 0;
    options.end_page = None;
    options.formula_enable = input.options.formula;
    options.table_enable = input.options.table;
    options.image_analysis = input.options.image;
    apply_operator_pins(
        &mut options,
        app.env_formula,
        app.env_table,
        app.env_image_analysis,
    );
    let (prepared, warning) = prepare_with_warning_and_ooxml(
        source_bytes,
        kind,
        &options,
        &app.office_workers,
        &app.raster_workers,
        remaining(deadline)?,
        app.ooxml,
    )
    .await?;
    if let Some(message) = warning {
        crate::progress_events::emit(
            &app.events,
            ProgressEvent::OfficeWarning {
                document: input.stem.clone(),
                message,
            },
        );
    }
    crate::progress_events::emit(
        &app.events,
        ProgressEvent::DocumentPrepared {
            document: input.stem.clone(),
        },
    );
    remaining(deadline)?;
    // The base VLM transport config is the frozen startup snapshot; the worker never re-reads
    // the ambient environment. The transport booleans resolved at startup apply on top.
    let mut base_config = app.http_config.clone();
    #[cfg(test)]
    if let Some(test_http) = app.test_http.clone() {
        base_config = test_http;
    }
    base_config.text_before_image = app.vlm_text_before_image;
    base_config.allow_truncated_content = app.vlm_allow_truncated_content;
    base_config.allow_remote_images = app.vlm_allow_remote_images;
    base_config.allow_private_remote_images = app.vlm_allow_private_remote_images;
    let config = task_vlm_config(base_config, input.options.server_url.as_deref())
        .map_err(|_| "task URL config: invalid server URL".to_owned())?;
    let page_concurrency = crate::official_route::OfficialPageConcurrency::new(
        app.official_page_concurrency,
        app.route.processing_window_size,
    )
    .map_err(|error| format!("page concurrency: {error}"))?;
    let client = tokio::time::timeout_at(
        tokio::time::Instant::from_std(deadline),
        MinerUVlmClient::connect_for_task_with_temperature_retry(
            config,
            MinerUVlmConfig {
                concurrency_model: app.concurrency_model,
                ..Default::default()
            },
            app.temperature_retry,
            task_work_lease.clone(),
        ),
    )
    .await
    .map_err(|_| "model connect timed out".to_owned())?
    .map_err(|error| format!("model connect: {error}"))?;
    remaining(deadline)?;
    options.total_deadline = remaining(deadline)?;
    let manifest = client
        .parse_and_write_prepared_pdf_with_totals_and_page_concurrency(
            prepared,
            options,
            input.root.path(),
            &input.stem,
            app.events.clone(),
            None,
            app.totals,
            page_concurrency,
        )
        .await
        .map_err(|error| format!("official route: {error}"))?;
    remaining(deadline)?;
    let result = input.root.path().join(if input.options.zip {
        "result.zip"
    } else {
        "result.json"
    });
    let root = input.root.path().to_owned();
    let stem = input.stem.clone();
    let origin = committed_origin(&manifest, kind);
    let result_job = result.clone();
    let selectors = input.options.clone_selectors();
    let route = app.route.clone();
    let server_zip_cap = app.server_zip_cap;
    remaining(deadline)?;
    tokio::task::spawn_blocking(move || {
        if selectors.zip {
            zip_result_capped(
                &root,
                &stem,
                kind,
                &origin,
                &result_job,
                &selectors,
                &route,
                server_zip_cap,
                deadline,
            )
        } else {
            json_result(
                &root,
                &stem,
                kind,
                &result_job,
                &selectors,
                &route,
                deadline,
            )
        }
        .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| format!("result worker join: {error}"))?
    .map_err(|error| format!("result create: {error}"))?;
    remaining(deadline)?;
    crate::progress_events::emit(
        &app.events,
        ProgressEvent::DocumentCompleted {
            document: input.stem.clone(),
        },
    );
    Ok(ResultFile {
        path: result,
        content_type: if selectors.zip {
            "application/zip"
        } else {
            "application/json"
        },
        keepalive: None,
    })
}
fn remaining(deadline: Instant) -> Result<Duration, String> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|duration| !duration.is_zero())
        .ok_or_else(|| "task deadline expired".to_owned())
}
pub(crate) fn check_deadline(deadline: Instant) -> std::io::Result<()> {
    if Instant::now() >= deadline {
        Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "task deadline expired",
        ))
    } else {
        Ok(())
    }
}
fn read_capped(path: &FsPath, cap: usize, deadline: Instant) -> std::io::Result<Bytes> {
    check_deadline(deadline)?;
    let mut file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    let mut buffer = [0; 65536];
    loop {
        check_deadline(deadline)?;
        let allowed = cap
            .saturating_add(1)
            .saturating_sub(bytes.len())
            .min(buffer.len());
        let n = file.read(&mut buffer[..allowed])?;
        if n == 0 {
            break;
        }
        if bytes.len().checked_add(n).is_none_or(|size| size > cap) {
            return Err(std::io::Error::other("input exceeds PDF byte limit"));
        }
        bytes.extend_from_slice(&buffer[..n]);
        check_deadline(deadline)?;
    }
    check_deadline(deadline)?;
    Ok(Bytes::from(bytes))
}
pub(crate) fn committed_origin(manifest: &OfficialOutputManifest, kind: DocumentKind) -> PathBuf {
    manifest
        .vlm_dir
        .join(format!("{}_origin.{}", manifest.stem, kind.suffix()))
}
#[derive(Clone, Copy)]
pub(crate) struct Selectors {
    pub(crate) md: bool,
    pub(crate) middle: bool,
    pub(crate) model: bool,
    pub(crate) content: bool,
    pub(crate) images: bool,
    pub(crate) origin: bool,
    pub(crate) zip: bool,
}
impl Submit {
    pub(crate) fn clone_selectors(&self) -> Selectors {
        Selectors {
            md: self.md,
            middle: self.middle,
            model: self.model,
            content: self.content,
            images: self.images,
            origin: self.origin,
            zip: self.zip,
        }
    }
}
pub(crate) fn task_vlm_config(
    mut config: VlmHttpConfig,
    server_url: Option<&str>,
) -> Result<VlmHttpConfig, ()> {
    if let Some(url) = server_url.filter(|url| !url.is_empty()) {
        config.server_url = Some(url.parse().map_err(|_| ())?);
        config.invalid_server_url = false;
        config.api_key = None;
        config.headers.clear();
    }
    Ok(config)
}
