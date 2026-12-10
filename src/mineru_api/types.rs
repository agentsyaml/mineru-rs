use crate::input_prepare::DocumentKind;
use std::path::PathBuf;

#[doc(hidden)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemoteApiDocument {
    pub path: PathBuf,
    pub kind: DocumentKind,
    pub stem: String,
    pub effective_pages: usize,
    pub order: usize,
}
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct RemoteApiOptions {
    pub backend: String,
    pub method: String,
    pub effort: String,
    pub language: String,
    pub server_url: Option<String>,
    pub api_key: Option<String>,
    pub start: u64,
    pub end: Option<u64>,
    pub formula: bool,
    pub table: bool,
    pub image_analysis: bool,
    pub client_side_output_generation: bool,
    pub route: crate::OfficialPdfOptions,
}
impl Default for RemoteApiOptions {
    fn default() -> Self {
        Self {
            backend: "vlm-http-client".into(),
            method: "auto".into(),
            effort: "medium".into(),
            language: "ch".into(),
            server_url: None,
            api_key: None,
            start: 0,
            end: None,
            formula: true,
            table: true,
            image_analysis: true,
            client_side_output_generation: false,
            route: crate::OfficialPdfOptions::default(),
        }
    }
}
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RemoteApiEnv {
    pub max_concurrent_requests: usize,
    pub result_timeout_seconds: f64,
    pub download_timeout_seconds: f64,
}
#[doc(hidden)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemoteApiFailure {
    pub task_index: usize,
    pub document_stems: Vec<String>,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct InputDocument {
    pub(crate) path: PathBuf,
    pub(crate) suffix: String,
    pub(crate) stem: String,
    pub(crate) effective_pages: usize,
    pub(crate) order: usize,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PlannedTask {
    pub(crate) index: usize,
    pub(crate) documents: Vec<InputDocument>,
    pub(crate) total_pages: usize,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SubmitResponse {
    pub(crate) task_id: String,
    pub(crate) status_url: String,
    pub(crate) result_url: String,
    pub(crate) file_names: Vec<String>,
    pub(crate) queued_ahead: Option<i64>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct StatusSnapshot {
    pub(crate) status: String,
    pub(crate) queued_ahead: Option<i64>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct TaskFailure {
    pub(crate) task_index: usize,
    pub(crate) document_stems: Vec<String>,
    pub(crate) message: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RemoteEnv {
    pub(crate) max_concurrent_requests: usize,
    pub(crate) result_timeout_seconds: f64,
    pub(crate) download_timeout_seconds: f64,
}
impl From<RemoteApiEnv> for RemoteEnv {
    fn from(v: RemoteApiEnv) -> Self {
        Self {
            max_concurrent_requests: v.max_concurrent_requests,
            result_timeout_seconds: v.result_timeout_seconds,
            download_timeout_seconds: v.download_timeout_seconds,
        }
    }
}
