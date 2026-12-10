//! Internal support for the official MinerU API client.
//!
//! Transport, discovery, archive extraction, and CLI wiring intentionally live in later phases.

pub mod archive;
mod http;
pub(crate) mod ooxml;
pub(crate) mod planning;
mod remote_preview;
mod runner;
pub mod zip_scan;

mod documents;
mod entry;
mod health;
mod options;
mod types;

pub use self::documents::selected_document_pages;
pub use self::options::normalize_remote_language;
pub use self::types::{RemoteApiDocument, RemoteApiEnv, RemoteApiFailure, RemoteApiOptions};

pub(crate) use self::documents::selected_document_pages_with_limit;
pub(crate) use self::entry::run_remote_api_documents_scoped_with_workers_and_policy;
pub(crate) use self::health::{ServerHealth, normalize_api_url, validate_health};
pub(crate) use self::options::{Backend, Effort, ParseMethod, RemoteOptions, request_form};
pub(crate) use self::types::{
    InputDocument, PlannedTask, RemoteEnv, StatusSnapshot, SubmitResponse, TaskFailure,
};

#[cfg(test)]
mod tests;
