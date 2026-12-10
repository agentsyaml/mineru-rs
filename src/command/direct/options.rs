use super::*;

#[derive(Debug)]
pub(crate) struct DirectOptions {
    pub input: PathBuf,
    pub output: PathBuf,
    pub local_backend: bool,
    pub base_url: Option<String>,
    pub server_option_label: &'static str,
    pub model: Option<String>,
    pub api_key: Option<String>,
    pub official_hybrid: bool,
    /// An explicit CLI/environment override; `None` selects after batch preflight.
    pub official_worker_mode: Option<super::OfficialWorkerMode>,
    /// `--tier flash|basic|standard|advanced` (1:1 upstream tier); `None` derives
    /// from the compatibility `--effort` alias.
    pub tier: Option<String>,
    /// Legacy `--effort medium|high|xhigh`; mapped medium->standard,
    /// high/xhigh->advanced when `tier` is not set explicitly.
    pub effort: String,
    /// `--method auto|txt|ocr`, forwarded as the upstream ocr_mode.
    pub method: String,
    pub model_stack: String,
    pub model_stack_explicit: bool,
    pub official_python: Option<PathBuf>,
    pub official_model_dir: Option<PathBuf>,
    pub official_config: Option<PathBuf>,
    pub page_start: Option<usize>,
    pub page_end: Option<usize>,
    /// `Some` forces the boolean from a surface that owns it (the legacy `--no-*` flags).
    /// `None` means the value was already resolved with strict default -> env -> CLI precedence
    /// through `CoreOverrides` and must not be re-applied.
    pub no_formula: Option<bool>,
    pub no_table: Option<bool>,
    pub no_image_analysis: Option<bool>,
    pub document_limits: crate::DocumentLimitPolicy,
}
