use super::{
    CommandCallback, HYBRID_HTTP_CLIENT_UNSUPPORTED, RunContext, RunError, RunOptions,
    RunOverrides,
    api::run_api,
    checks::{behaviorless_warning, has_pdf_input, resolve_official_worker_mode},
    direct, env,
    local::{
        local_core_overrides, local_helper_isolation_error, local_service_overrides,
        local_vlm_environment_name,
    },
    rejection::{
        hybrid_direct_transport_error, remote_local_service_transport_error,
        remote_local_transport_error,
    },
    remote_only_service_error, server_owned_error, service,
};
use crate::normalize_remote_language;

pub(super) async fn run_core(
    options: RunOptions,
    context: &RunContext,
    overrides: RunOverrides,
    events: CommandCallback,
    warnings: direct::WarningCallback,
) -> Result<(), RunError> {
    if options.api_url.is_some() && options.backend == "hybrid-http-client" {
        return Err(RunError::new(HYBRID_HTTP_CLIENT_UNSUPPORTED));
    }
    // Removed upstream knobs fail closed on every lane, so a leftover operator
    // environment cannot silently change behavior off the direct-Hybrid path.
    if context.environment.string("MINERU_MODEL_STACK").is_some() {
        return Err(RunError::new(
            "MINERU_MODEL_STACK is no longer supported; configure model.small_backend / model.vlm.engine via MINERU_CONFIG",
        ));
    }
    if context
        .environment
        .string("MINERU_OFFICIAL_WORKER_MODE")
        .is_some()
    {
        return Err(RunError::new(
            "MINERU_OFFICIAL_WORKER_MODE is no longer supported; use --official-worker-mode",
        ));
    }
    let direct_hybrid = options.api_url.is_none() && options.backend == "hybrid-http-client";
    // --tier is the upstream 4.4.3 vocabulary for the official lane only; every
    // other lane would otherwise accept and ignore it.
    if let Some(tier) = options.tier.as_deref()
        && !direct_hybrid
    {
        return Err(RunError::new(format!(
            "--tier {tier} applies only to direct backend=hybrid-http-client"
        )));
    }
    let official_worker_mode =
        resolve_official_worker_mode(&options, direct_hybrid).map_err(RunError::new)?;
    if options.api_url.is_none() && options.backend == "hybrid-http-client" {
        if options.client_side_output_generation_explicit || options.client_side_output_generation {
            return Err(RunError::new(
                "direct Hybrid does not support client-side output generation",
            ));
        }
        if let Some(message) =
            hybrid_direct_transport_error(&overrides.core, &overrides.service, &context.environment)
        {
            return Err(RunError::new(message));
        }
    }
    let local_backend = options.api_url.is_none() && options.backend == "local";
    if options.api_url.is_some()
        && (overrides
            .document_limits
            .max_encoded_document_bytes
            .is_some()
            || context
                .environment
                .os("MINERU_MAX_ENCODED_DOCUMENT_BYTES")
                .is_some())
    {
        return Err(RunError::new(
            "max encoded document bytes cannot configure a remote server; configure the server",
        ));
    }
    if options.api_url.is_some()
        && let Some(message) = remote_local_transport_error(&overrides.core, &context.environment)
    {
        return Err(RunError::new(message));
    }
    if options.api_url.is_some()
        && let Some(message) =
            remote_local_service_transport_error(&overrides.service, &context.environment)
    {
        return Err(RunError::new(message));
    }
    let document_limits = crate::DocumentLimitPolicy::resolve(&overrides.document_limits, |name| {
        context.environment.os(name)
    })
    .map_err(RunError::new)?;
    let mut resolved = if local_backend {
        env::resolve_core(
            |name| {
                (!local_vlm_environment_name(name))
                    .then(|| context.environment.os(name))
                    .flatten()
            },
            &local_core_overrides(&overrides.core),
        )
    } else {
        env::resolve_core(|name| context.environment.os(name), &overrides.core)
    }
    .map_err(RunError::new)?;
    // Remote-only Phase-1B controls cannot act in direct mode; server request caps are owned by
    // the task-service CLI and cannot act from this client at all. No behaviorless configuration.
    if options.api_url.is_none()
        && let Some(message) = remote_only_service_error(&overrides.service, &context.environment)
    {
        return Err(RunError::new(message));
    }
    if let Some(message) = server_owned_error(&overrides.service, &context.environment) {
        return Err(RunError::new(message));
    }
    if options.api_url.is_none()
        && options.backend == "local"
        && let Some(message) =
            local_helper_isolation_error(&overrides.service, &context.environment)
    {
        return Err(RunError::new(message));
    }
    let service = if local_backend {
        service::resolve_service(
            &(|name| {
                (!local_vlm_environment_name(name))
                    .then(|| context.environment.os(name))
                    .flatten()
            }),
            &local_service_overrides(&overrides.service),
            document_limits,
        )
    } else {
        service::resolve_service(
            &(|name| context.environment.os(name)),
            &overrides.service,
            document_limits,
        )
    }
    .map_err(RunError::new)?;
    // Resolved local VLM transport booleans feed the HTTP config with the same strict
    // default -> environment -> CLI precedence as every other transport knob.
    resolved.http.text_before_image = service.vlm_text_before_image;
    resolved.http.allow_truncated_content = service.vlm_allow_truncated_content;
    resolved.http.allow_remote_images = service.vlm_allow_remote_images;
    resolved.http.allow_private_remote_images = service.vlm_allow_private_remote_images;
    let office_workers = context.office_workers_with_policy(service.office, service.ooxml);
    if !matches!(options.method.as_str(), "auto" | "txt" | "ocr") {
        return Err(RunError::new(format!(
            "unsupported method: {}",
            options.method
        )));
    }
    if !matches!(
        options.tier.as_deref(),
        None | Some("flash") | Some("basic") | Some("standard") | Some("advanced")
    ) {
        return Err(RunError::new(format!(
            "unsupported tier: {}",
            options.tier.as_deref().unwrap_or_default()
        )));
    }
    if !matches!(
        options.backend.as_str(),
        "vlm-http-client" | "hybrid-http-client" | "local"
    ) {
        return Err(RunError::new(format!(
            "unsupported backend: {}",
            options.backend
        )));
    }
    if options.api_url.is_some() && options.backend == "local" {
        return Err(RunError::new(
            "backend=local is only supported in direct CLI mode; the API backend choices are unchanged",
        ));
    }
    // Hybrid tiers: medium -> standard, high/xhigh -> advanced (MinerU 4.4.3 parse tiers).
    let supported_effort = if options.backend == "hybrid-http-client" {
        matches!(options.effort.as_str(), "medium" | "high" | "xhigh")
    } else {
        matches!(options.effort.as_str(), "medium" | "high")
    };
    if !supported_effort {
        return Err(RunError::new(format!(
            "unsupported effort: {}",
            options.effort
        )));
    }
    let language = normalize_remote_language(&options.lang).map_err(RunError::new)?;
    if options.backend == "hybrid-http-client" && options.api_url.is_none() {
        // The current parse API has no language parameter; only the default is accepted.
        if language != "ch" {
            return Err(RunError::new(
                "official MinerU does not accept a language parameter",
            ));
        }
        if !resolved.route.formula_enable || !resolved.route.table_enable {
            return Err(RunError::new(
                "direct Hybrid does not support formula=false or table=false",
            ));
        }
        // A remote VLM URL is valid at any tier; --url syntax is validated in
        // direct::resolve_official_hybrid (mirroring upstream VlmConfig).
    }
    if options.api_url.is_none()
        && options.end.is_some_and(|end| end < options.start)
        && has_pdf_input(&options.path)
    {
        return Err(RunError::new("--end must not be less than --start"));
    }
    if options.api_url.is_none()
        && options.backend != "hybrid-http-client"
        && let Some(message) = behaviorless_warning(&options)
    {
        warnings("ignored direct options", &message);
    }
    if let Some(api_url) = options.api_url.clone() {
        run_api(
            options,
            api_url,
            language,
            document_limits,
            resolved,
            service,
            office_workers,
            context,
            events,
            warnings,
        )
        .await
    } else {
        direct::run_with_scoped_events(
            direct::DirectOptions {
                input: options.path,
                output: options.output,
                local_backend: options.backend == "local",
                base_url: options.url,
                server_option_label: "--url",
                model: None,
                api_key: options.api_key.clone(),
                official_hybrid: options.backend == "hybrid-http-client",
                official_worker_mode,
                tier: options.tier.clone(),
                effort: options.effort.clone(),
                method: options.method.clone(),
                model_stack: options.model_stack.clone(),
                model_stack_explicit: options.model_stack_explicit,
                official_python: options.official_python.clone(),
                official_model_dir: options.official_model_dir.clone(),
                official_config: options.official_config.clone(),
                page_start: Some(options.start),
                page_end: options.end,
                // Formula/table/image-analysis resolve through CoreOverrides with strict
                // default -> frozen environment -> explicit CLI precedence, so the canonical
                // runner does not re-apply option-derived booleans.
                no_formula: None,
                no_table: None,
                no_image_analysis: None,
                document_limits,
            },
            office_workers,
            context.environment.clone(),
            overrides,
            service,
            Some(events),
            Some(warnings),
        )
        .await
        .map_err(RunError::new)
    }
}
