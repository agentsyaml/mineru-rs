use super::super::{InputDocument, RemoteOptions, archive, planning};
use super::core::run_core_owned;
use crate::{OfficeWorkers, ProgressCallback, RasterWorkers};
use std::path::Path;

pub(in crate::mineru_api) async fn run_documents_scoped_with_workers(
    documents: Vec<super::RemoteApiDocument>,
    output: &Path,
    api_url: &str,
    options: super::RemoteApiOptions,
    env: super::RemoteApiEnv,
    events: Option<crate::command::CommandCallback>,
    office: OfficeWorkers,
    policy: crate::DocumentLimitPolicy,
    response_cap: usize,
    service: crate::command::service::ResolvedService,
) -> Result<Vec<super::RemoteApiFailure>, String> {
    run_documents_impl(
        documents,
        output,
        api_url,
        options,
        env,
        None,
        events,
        office,
        policy,
        response_cap,
        service,
    )
    .await
}

async fn run_documents_impl(
    documents: Vec<super::RemoteApiDocument>,
    output: &Path,
    api_url: &str,
    options: super::RemoteApiOptions,
    env: super::RemoteApiEnv,
    events: Option<ProgressCallback>,
    command_events: Option<crate::command::CommandCallback>,
    office: OfficeWorkers,
    policy: crate::DocumentLimitPolicy,
    response_cap: usize,
    service: crate::command::service::ResolvedService,
) -> Result<Vec<super::RemoteApiFailure>, String> {
    if options.client_side_output_generation {
        return Err("client-side output generation is unsupported".into());
    }
    if options.backend == "hybrid-http-client" {
        return Err(crate::command::HYBRID_HTTP_CLIENT_UNSUPPORTED.into());
    }
    if !matches!(options.backend.as_str(), "vlm-http-client") {
        return Err(format!("unsupported backend: {}", options.backend));
    }
    let backend = super::Backend::parse(&options.backend)?;
    let method = super::ParseMethod::parse(&options.method)?;
    let effort = super::Effort::parse(&options.effort)?;
    let lang = super::normalize_remote_language(&options.language)?;
    if options.end.is_some_and(|end| options.start > end)
        || documents.is_empty()
        || env.max_concurrent_requests == 0
        || !env.result_timeout_seconds.is_finite()
        || env.result_timeout_seconds < 1.
        || !env.download_timeout_seconds.is_finite()
        || env.download_timeout_seconds < 1.
    {
        return Err("invalid remote API options".into());
    }
    options
        .route
        .validate()
        .map_err(|_| "invalid route options")?;
    let api_url = super::normalize_api_url(api_url);
    if !valid_url(&api_url) {
        return Err("invalid API URL".into());
    }
    if let Some(url) = options
        .server_url
        .as_deref()
        .filter(|url| !url.trim().is_empty())
    {
        if !valid_url(url) {
            return Err("invalid model server URL".into());
        }
    }
    let server_url = options
        .server_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(str::to_owned);
    let raw_stems = documents.iter().map(|d| d.stem.clone()).collect::<Vec<_>>();
    if planning::unique_stems(&raw_stems) != raw_stems {
        return Err("invalid document stems".into());
    }
    let mut last_order = None;
    let documents = documents
        .into_iter()
        .map(|d| {
            let suffix = d
                .path
                .extension()
                .and_then(|s| s.to_str())
                .and_then(crate::input_prepare::DocumentKind::from_suffix);
            if suffix.is_some_and(|kind| kind.is_legacy_office()) {
                return Err("legacy office formats are not supported by the API".into());
            }
            if d.effective_pages == 0
                || suffix != Some(d.kind)
                || crate::canonical_stem(&d.stem).ok().as_deref() != Some(&d.stem)
                || last_order.is_some_and(|order| d.order <= order)
                || std::fs::symlink_metadata(&d.path)
                    .ok()
                    .filter(|m| m.file_type().is_file() && !m.file_type().is_symlink())
                    .is_none()
            {
                return Err("invalid document record".into());
            }
            last_order = Some(d.order);
            Ok(InputDocument {
                path: d.path,
                suffix: d.kind.suffix().into(),
                stem: d.stem,
                effective_pages: d.effective_pages,
                order: d.order,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let route = options.route.clone();
    let options = RemoteOptions {
        lang,
        backend,
        method,
        effort,
        formula: options.formula,
        table: options.table,
        image_analysis: options.image_analysis,
        server_url,
        api_key: options.api_key.clone(),
        start: options.start,
        end: options.end,
        client_side: false,
        max_input_bytes: policy.max_input_bytes,
        archive_limits: service.archive,
    };
    archive::preflight_output_root(output)?;
    let raster = RasterWorkers::default();
    run_core_owned(
        documents,
        output,
        &api_url,
        options,
        env.into(),
        events,
        command_events,
        route,
        office,
        raster,
        response_cap,
        service,
    )
    .await
    .map(|v| {
        v.into_iter()
            .map(|f| super::RemoteApiFailure {
                task_index: f.task_index,
                document_stems: f.document_stems,
                message: f.message,
            })
            .collect()
    })
}

fn valid_url(value: &str) -> bool {
    url::Url::parse(value).ok().is_some_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
    })
}
