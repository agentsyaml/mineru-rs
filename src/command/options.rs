use super::{FAILURE_CAP, env, service};
use crate::sanitize_event_text;
use std::path::PathBuf;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RunOptions {
    pub path: PathBuf,
    pub output: PathBuf,
    pub api_url: Option<String>,
    pub api_key: Option<String>,
    pub method: String,
    pub backend: String,
    /// Explicit upstream tier (`--tier flash|basic|standard|advanced`); `None`
    /// derives from the `--effort` compatibility alias.
    pub tier: Option<String>,
    pub effort: String,
    pub model_stack: String,
    /// Whether `model_stack` was explicitly supplied by the caller. The official MinerU 4.4.3
    /// lane rejects any non-default value; the legacy 3.4.5 builders still honor it.
    pub model_stack_explicit: bool,
    pub official_worker_mode: Option<OfficialWorkerMode>,
    pub official_python: Option<PathBuf>,
    pub official_model_dir: Option<PathBuf>,
    pub official_config: Option<PathBuf>,
    pub lang: String,
    pub url: Option<String>,
    pub start: usize,
    pub end: Option<usize>,
    pub formula: bool,
    pub table: bool,
    pub image_analysis: bool,
    pub client_side_output_generation: bool,
    pub client_side_output_generation_explicit: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OfficialWorkerMode {
    PerDocument,
    Persistent,
}

impl OfficialWorkerMode {
    pub(super) fn parse(value: &str) -> Result<Self, String> {
        match value {
            "per-document" => Ok(Self::PerDocument),
            "persistent" => Ok(Self::Persistent),
            _ => Err(format!(
                "--official-worker-mode must be per-document or persistent, got {value}"
            )),
        }
    }
}

impl RunOptions {
    pub fn new(path: impl Into<PathBuf>, output: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            output: output.into(),
            api_url: None,
            api_key: None,
            method: "auto".into(),
            backend: "vlm-http-client".into(),
            tier: None,
            effort: "medium".into(),
            model_stack: "auto".into(),
            model_stack_explicit: false,
            official_worker_mode: None,
            official_python: None,
            official_model_dir: None,
            official_config: None,
            lang: "ch".into(),
            url: None,
            start: 0,
            end: None,
            formula: true,
            table: true,
            image_analysis: true,
            client_side_output_generation: false,
            client_side_output_generation_explicit: false,
        }
    }
}

/// Crate-private resolved CLI override seam. Public entry points (`run`, `run_with_context`)
/// use default overrides; the canonical CLI builds this from its Clap surface.
#[derive(Clone, Debug, Default)]
pub(crate) struct RunOverrides {
    pub document_limits: crate::DocumentLimitOverrides,
    pub core: env::CoreOverrides,
    pub service: service::ServiceOverrides,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RunReport {
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("{0}")]
pub struct RunError(String);

impl RunError {
    pub(super) fn new(error: impl std::fmt::Display) -> Self {
        Self(sanitize_event_text(&error.to_string(), FAILURE_CAP))
    }
}
