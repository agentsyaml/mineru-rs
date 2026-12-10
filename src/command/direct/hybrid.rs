use super::*;

/// Resolves the effective upstream parse tier: an explicit `--tier` wins over
/// the `--effort` compatibility alias (medium -> standard,
/// high/xhigh -> advanced).
pub(super) fn request_tier(options: &DirectOptions) -> &str {
    if let Some(tier) = &options.tier {
        return tier;
    }
    effort_tier(&options.effort)
}

/// Maps the CLI effort knob onto the MinerU 4.4.3 parse tier: "medium" maps to
/// "standard"; "high"/"xhigh" map to "advanced".
fn effort_tier(effort: &str) -> &'static str {
    match effort {
        "high" | "xhigh" => "advanced",
        _ => "standard",
    }
}

pub(super) fn validate_official_hybrid_input(
    kind: DocumentKind,
    route: &OfficialPdfOptions,
    bytes: &[u8],
) -> Result<(), DirectError> {
    if kind == DocumentKind::Pdf {
        return validate_official_page_selection(kind, route, bytes);
    }
    // Upstream rejects a page range for non-PDF sources (page_range_invalid);
    // fail fast here instead of silently ignoring the selection.
    if route.start_page != 0 || route.end_page.is_some() {
        return Err(err(
            "page ranges are only supported for PDF input; images use full-document parsing",
        ));
    }
    crate::input_prepare::preflight_image(bytes, kind, route).map_err(err)
}

pub(super) fn validate_official_page_selection(
    kind: DocumentKind,
    route: &OfficialPdfOptions,
    bytes: &[u8],
) -> Result<(), DirectError> {
    if kind != DocumentKind::Pdf {
        return Ok(());
    }
    let document = lopdf::Document::load_mem(bytes).map_err(|_| err("invalid official PDF"))?;
    if document.is_encrypted() || document.was_encrypted() {
        return Err(err("encrypted PDFs are unsupported"));
    }
    let pages = document.get_pages().len();
    if pages == 0 {
        return Err(err("official PDF has no pages"));
    }
    let selected = match route.end_page {
        Some(end) => {
            if route.start_page > end {
                return Err(err("invalid official page range"));
            }
            if route.start_page >= pages || end >= pages {
                return Err(err(format!(
                    "official page range {}-{} is outside PDF with {pages} page(s)",
                    route.start_page, end
                )));
            }
            end.checked_sub(route.start_page)
                .and_then(|count| count.checked_add(1))
                .ok_or_else(|| err("invalid official page range"))?
        }
        None => {
            if route.start_page >= pages {
                return Err(err(format!(
                    "official page start {} is outside PDF with {pages} page(s)",
                    route.start_page
                )));
            }
            pages - route.start_page
        }
    };
    if selected > route.max_pages {
        return Err(Box::new(crate::VlmError::LimitExceeded {
            resource: "pages",
            limit: route.max_pages as u64,
            actual: selected as u64,
        }));
    }
    Ok(())
}

pub(super) fn official_page_range(
    kind: DocumentKind,
    route: &OfficialPdfOptions,
) -> Result<Option<String>, DirectError> {
    if kind != DocumentKind::Pdf || (route.start_page == 0 && route.end_page.is_none()) {
        return Ok(None);
    }
    let start = route
        .start_page
        .checked_add(1)
        .ok_or_else(|| err("official page start exceeds usize"))?;
    let Some(end) = route.end_page else {
        // Upstream page-range syntax rejects "~" and negative pages; an open
        // end is expressed with the reverse-relative last page "r1".
        return Ok(Some(format!("{start}-r1")));
    };
    let end = end
        .checked_add(1)
        .ok_or_else(|| err("official page end exceeds usize"))?;
    if start == end {
        Ok(Some(start.to_string()))
    } else {
        Ok(Some(format!("{start}-{end}")))
    }
}

#[derive(Debug)]
pub(super) struct OfficialHybridConfig {
    #[allow(dead_code)]
    pub(super) python: Option<PathBuf>,
    pub(super) model_base_dir: Option<PathBuf>,
    pub(super) config: Option<PathBuf>,
    pub(super) server_url: Option<String>,
    pub(super) api_key: Option<String>,
    pub(super) model_name: Option<String>,
}

fn official_text(env: &super::Environment, name: &str) -> Result<Option<String>, DirectError> {
    let Some(value) = env.os(name) else {
        return Ok(None);
    };
    value
        .into_string()
        .map(Some)
        .map_err(|_| err(format!("{name} must be valid UTF-8")))
}

fn official_path(
    explicit: Option<&Path>,
    environment: Option<String>,
    name: &str,
) -> Result<Option<PathBuf>, DirectError> {
    let path = explicit
        .map(Path::to_owned)
        .or_else(|| environment.map(PathBuf::from));
    let Some(path) = path else { return Ok(None) };
    if !path.is_absolute() || path.to_string_lossy().chars().any(char::is_control) {
        return Err(err(format!(
            "{name} path must be absolute and contain no controls"
        )));
    }
    Ok(Some(path))
}

pub(super) fn resolve_official_hybrid(
    options: &DirectOptions,
    env: &super::Environment,
) -> Result<OfficialHybridConfig, DirectError> {
    // ponytail: the current API has no model-stack option; engine selection happens
    // through MINERU_CONFIG (model.small_backend / model.vlm.engine).
    if options.model_stack_explicit || options.model_stack != "auto" {
        return Err(err(
            "model_stack is not supported by MinerU 4.4.3; configure model.small_backend / model.vlm.engine via MINERU_CONFIG",
        ));
    }
    // Removed environment knobs (MINERU_MODEL_STACK, MINERU_OFFICIAL_WORKER_MODE)
    // fail closed in command::run_core for every lane, before this point.
    let python = official_path(
        options.official_python.as_deref(),
        official_text(env, "MINERU_OFFICIAL_PYTHON")?,
        "official Python executable",
    )?;
    let model_base_dir = official_path(
        options.official_model_dir.as_deref(),
        official_text(env, "MINERU_MODEL_BASE_DIR")?,
        "official model directory",
    )?;
    let config = official_path(
        options.official_config.as_deref(),
        official_text(env, "MINERU_CONFIG")?,
        "official config",
    )?;
    let server_url = clean(
        options
            .base_url
            .clone()
            .or(official_text(env, "MINERU_VL_SERVER")?),
        "--url",
    )?;
    // Upstream honours a remote VLM at any tier (tier.py skips local VLM
    // modules for standard+server_url); only the URL syntax is validated here.
    super::validate_hybrid_server_url(server_url.as_deref()).map_err(err)?;
    Ok(OfficialHybridConfig {
        python,
        model_base_dir,
        config,
        server_url,
        api_key: clean(
            options
                .api_key
                .clone()
                .or(official_text(env, "MINERU_VL_API_KEY")?),
            "--api-key",
        )?,
        model_name: clean(
            official_text(env, "MINERU_VL_MODEL_NAME")?,
            "MINERU_VL_MODEL_NAME",
        )?,
    })
}
