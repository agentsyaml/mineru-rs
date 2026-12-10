use super::archive;

#[doc(hidden)]
pub fn normalize_remote_language(value: &str) -> Result<String, String> {
    match value {
        "en" | "japan" | "chinese_cht" | "latin" => Ok("ch".into()),
        "ch" | "ch_server" | "korean" | "ta" | "te" | "ka" | "th" | "el" | "arabic"
        | "east_slavic" | "cyrillic" | "devanagari" => Ok(value.into()),
        _ => Err(format!("unsupported language: {value}")),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Backend {
    Pipeline,
    VlmEngine,
    VlmHttpClient,
    HybridEngine,
    HybridHttpClient,
}

impl Backend {
    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        match value {
            "pipeline" => Ok(Self::Pipeline),
            "vlm-engine" | "vlm-auto-engine" => Ok(Self::VlmEngine),
            "vlm-http-client" => Ok(Self::VlmHttpClient),
            "hybrid-engine" | "hybrid-auto-engine" => Ok(Self::HybridEngine),
            "hybrid-http-client" => Ok(Self::HybridHttpClient),
            _ => Err(format!("unsupported backend: {value}")),
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Pipeline => "pipeline",
            Self::VlmEngine => "vlm-engine",
            Self::VlmHttpClient => "vlm-http-client",
            Self::HybridEngine => "hybrid-engine",
            Self::HybridHttpClient => "hybrid-http-client",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ParseMethod {
    Auto,
    Txt,
    Ocr,
}
impl ParseMethod {
    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        match value {
            "auto" => Ok(Self::Auto),
            "txt" => Ok(Self::Txt),
            "ocr" => Ok(Self::Ocr),
            _ => Err(format!("unsupported method: {value}")),
        }
    }
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Txt => "txt",
            Self::Ocr => "ocr",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Effort {
    Medium,
    High,
}
impl Effort {
    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        match value {
            "medium" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            _ => Err(format!("unsupported effort: {value}")),
        }
    }
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RemoteOptions {
    pub(crate) lang: String,
    pub(crate) backend: Backend,
    pub(crate) method: ParseMethod,
    pub(crate) effort: Effort,
    pub(crate) formula: bool,
    pub(crate) table: bool,
    pub(crate) image_analysis: bool,
    pub(crate) server_url: Option<String>,
    pub(crate) api_key: Option<String>,
    pub(crate) start: u64,
    pub(crate) end: Option<u64>,
    pub(crate) client_side: bool,
    pub(crate) max_input_bytes: u64,
    pub(crate) archive_limits: archive::ArchiveLimits,
}
impl Default for RemoteOptions {
    fn default() -> Self {
        Self {
            lang: "ch".into(),
            backend: Backend::HybridEngine,
            method: ParseMethod::Auto,
            effort: Effort::Medium,
            formula: true,
            table: true,
            image_analysis: true,
            server_url: None,
            api_key: None,
            start: 0,
            end: None,
            client_side: false,
            max_input_bytes: crate::DocumentLimitPolicy::defaults().max_input_bytes,
            archive_limits: archive::ArchiveLimits::from_document_limits(
                crate::DocumentLimitPolicy::defaults(),
            ),
        }
    }
}

/// Ordered form pairs preserve repeated multipart fields and their canonical order.
pub(crate) fn request_form(options: &RemoteOptions) -> Vec<(String, String)> {
    let mut form = vec![
        ("lang_list".into(), options.lang.clone()),
        ("backend".into(), options.backend.as_str().into()),
        ("effort".into(), options.effort.as_str().into()),
        ("parse_method".into(), options.method.as_str().into()),
        ("formula_enable".into(), options.formula.to_string()),
        ("table_enable".into(), options.table.to_string()),
        ("image_analysis".into(), options.image_analysis.to_string()),
    ];
    form.extend([
        ("return_md".into(), (!options.client_side).to_string()),
        ("return_middle_json".into(), "true".into()),
        ("return_model_output".into(), "true".into()),
        (
            "return_content_list".into(),
            (!options.client_side).to_string(),
        ),
        ("return_images".into(), "true".into()),
        ("response_format_zip".into(), "true".into()),
        ("return_original_file".into(), "true".into()),
        (
            "client_side_output_generation".into(),
            options.client_side.to_string(),
        ),
        ("start_page_id".into(), options.start.to_string()),
        (
            "end_page_id".into(),
            options.end.unwrap_or(99_999).to_string(),
        ),
    ]);
    if let Some(url) = options.server_url.as_deref().filter(|v| !v.is_empty()) {
        form.push(("server_url".into(), url.into()));
    }
    form
}
