use super::{
    CommandCallback, FAILURE_CAP, RunContext, RunError, RunOptions, TEXT_CAP, direct, env, service,
};
use crate::{OfficeWorkers, RemoteApiDocument, RemoteApiOptions, sanitize_event_text};

pub(super) async fn run_api(
    options: RunOptions,
    api_url: String,
    language: String,
    document_limits: crate::DocumentLimitPolicy,
    resolved: env::ResolvedCore,
    service: service::ResolvedService,
    office_workers: OfficeWorkers,
    context: &RunContext,
    events: CommandCallback,
    warnings: direct::WarningCallback,
) -> Result<(), RunError> {
    if options.client_side_output_generation {
        return Err(RunError::new(
            "client-side output generation is unsupported",
        ));
    }
    // The frozen startup snapshot is the only timing/concurrency source for the remote API
    // client; no worker re-reads a drifting process environment after startup.
    let env = crate::RemoteApiEnv {
        max_concurrent_requests: service.remote_concurrency,
        result_timeout_seconds: service.task_result_timeout.as_secs_f64(),
        download_timeout_seconds: service.task_download_timeout.as_secs_f64(),
    };
    let mut route = resolved.route;
    route.start_page = options.start;
    route.end_page = options.end;
    // Formula/table/image-analysis arrive already resolved with strict default -> frozen
    // environment -> explicit CLI precedence from `resolve_core`; no late env fallback.
    let start =
        u64::try_from(options.start).map_err(|_| RunError::new("page start exceeds u64"))?;
    let end = options
        .end
        .map(|value| u64::try_from(value).map_err(|_| RunError::new("page end exceeds u64")))
        .transpose()?;
    let (_, inputs, skipped) = direct::discover_inputs(&options.path).map_err(RunError::new)?;
    let stems = direct::allocate_input_stems(&inputs).map_err(RunError::new)?;
    for path in skipped {
        warnings("unsupported input", &path.display().to_string());
    }
    let documents = inputs
        .into_iter()
        .zip(stems)
        .enumerate()
        .map(|(order, ((path, kind), stem))| {
            let effective_pages = crate::mineru_api::selected_document_pages_with_limit(
                &path,
                kind,
                start,
                end,
                document_limits.max_input_bytes,
            )
            .map_err(RunError::new)?;
            Ok(RemoteApiDocument {
                path,
                kind,
                stem,
                effective_pages,
                order,
            })
        })
        .collect::<Result<Vec<_>, RunError>>()?;
    let remote_options = RemoteApiOptions {
        backend: options.backend,
        method: options.method,
        effort: options.effort,
        language,
        server_url: options
            .url
            .or_else(|| context.environment.string("MINERU_VL_SERVER")),
        api_key: options
            .api_key
            .or_else(|| context.environment.string("MINERU_VL_API_KEY")),
        start,
        end,
        formula: route.formula_enable,
        table: route.table_enable,
        image_analysis: route.image_analysis,
        client_side_output_generation: false,
        route,
    };
    let failures = crate::mineru_api::run_remote_api_documents_scoped_with_workers_and_policy(
        documents,
        options.output,
        api_url,
        remote_options,
        env,
        Some(events),
        office_workers,
        document_limits,
        resolved.http.max_response_bytes,
        service,
    )
    .await
    .map_err(RunError::new)?;
    if failures.is_empty() {
        Ok(())
    } else {
        Err(RunError::new(format_remote_failures(&failures)))
    }
}

pub(super) fn format_remote_failures(failures: &[crate::RemoteApiFailure]) -> String {
    let details = failures
        .iter()
        .take(16)
        .map(|failure| {
            sanitize_event_text(
                &format!(
                    "task#{} [{}]: {}",
                    failure.task_index,
                    failure.document_stems.join(", "),
                    failure.message
                ),
                TEXT_CAP,
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    let suffix = (failures.len() > 16)
        .then_some("; additional failures truncated")
        .unwrap_or("");
    sanitize_event_text(
        &format!("{} API task(s) failed: {details}{suffix}", failures.len()),
        FAILURE_CAP,
    )
}
