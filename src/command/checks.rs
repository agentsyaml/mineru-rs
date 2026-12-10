use super::{OFFICIAL_WORKER_MODE_DIRECT_ONLY, OfficialWorkerMode, RunOptions};
use std::path::Path;

pub(super) fn behaviorless_warning(options: &RunOptions) -> Option<String> {
    let mut selected = Vec::new();
    if options.method != "auto" {
        selected.push(format!("method={}", options.method));
    }
    if options.effort != "medium" {
        selected.push(format!("effort={}", options.effort));
    }
    if options.lang != "ch" {
        selected.push(format!("lang={}", options.lang));
    }
    if options.client_side_output_generation {
        selected.push("client-side-output-generation=true".into());
    }
    (!selected.is_empty()).then(|| selected.join(", "))
}

pub(super) fn resolve_official_worker_mode(
    options: &RunOptions,
    direct_hybrid: bool,
) -> Result<Option<OfficialWorkerMode>, String> {
    if let Some(mode) = options.official_worker_mode {
        return direct_hybrid
            .then_some(Some(mode))
            .ok_or_else(|| OFFICIAL_WORKER_MODE_DIRECT_ONLY.to_owned());
    }
    Ok(None)
}

/// Validates a supplied Hybrid VLM URL against the same rules upstream
/// `VlmConfig._normalize_server_url` enforces (scheme, host, no credentials,
/// query, fragment, whitespace, or invalid port). The trailing `/v1`
/// normalization itself stays upstream's job and is deliberately not duplicated.
/// A missing URL is valid: upstream supports a remote VLM at any tier, and the
/// local engine is used when none is supplied.
pub(crate) fn validate_hybrid_server_url(value: Option<&str>) -> Result<(), String> {
    let Some(value) = value else {
        return Ok(());
    };
    const INVALID: &str =
        "Hybrid VLM URL must be an HTTP(S) service URL without credentials, query or fragment";
    if value.chars().any(char::is_whitespace) {
        return Err(INVALID.into());
    }
    let parsed = value.parse::<url::Url>().map_err(|_| INVALID.to_owned())?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err(INVALID.into());
    }
    // Parsing the port rejects out-of-range values exactly like urlsplit's
    // `.port` accessor does upstream (url::Url::parse fails on invalid ports).
    let _ = parsed.port();
    // Upstream requires the username/password to be absent, so an empty
    // userinfo ("http://@host/") is invalid there even though the url crate
    // reports an empty rather than missing username.
    let has_empty_userinfo = value
        .split_once("://")
        .and_then(|(_, rest)| rest.split(['/', '?', '#']).next())
        .is_some_and(|authority| authority.contains('@'));
    if parsed.host_str().is_none()
        || has_empty_userinfo
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        // Upstream tests query/fragment for falsiness, so a bare "?" or "#"
        // normalizes away instead of being rejected.
        || parsed.query().is_some_and(|query| !query.is_empty())
        || parsed.fragment().is_some_and(|fragment| !fragment.is_empty())
    {
        return Err(INVALID.into());
    }
    Ok(())
}

pub(super) fn has_pdf_input(path: &Path) -> bool {
    let is_pdf = |path: &Path| {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
    };
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.is_file() {
        return is_pdf(path);
    }
    meta.is_dir()
        && std::fs::read_dir(path).is_ok_and(|entries| {
            entries.filter_map(Result::ok).any(|entry| {
                std::fs::symlink_metadata(entry.path()).is_ok_and(|meta| meta.is_file())
                    && is_pdf(&entry.path())
            })
        })
}
