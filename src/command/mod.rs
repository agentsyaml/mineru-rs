//! Shared high-level command execution.

mod api;
mod checks;
mod cli;
mod cli_overrides;
mod cli_run;
mod context;
mod direct;
#[doc(hidden)]
pub mod env;
mod environment;
mod events;
mod execution;
mod local;
mod model_cli;
mod official_cli;
mod options;
mod output;
#[doc(hidden)]
pub mod plain;
mod rejection;
mod rich;
mod runner;
#[doc(hidden)]
pub mod service;
#[cfg(test)]
mod tests;

pub(crate) use checks::validate_hybrid_server_url;
pub use cli::{Cli, cli_command};
pub use cli_run::run_cli;
pub use context::RunContext;
pub(crate) use environment::Environment;
pub(crate) use events::{
    ApiTaskId, CommandCallback, CommandEvent, CommandScope, DocumentId, emit_command,
    scoped_progress,
};
pub(crate) use local::{local_core_overrides, local_vlm_environment_name};
pub(crate) use options::RunOverrides;
pub use options::{OfficialWorkerMode, RunError, RunOptions, RunReport};
pub(crate) use output::RunClock;
pub(crate) use rejection::{remote_only_service_error, server_owned_error};
pub use runner::{run, run_with_context};

const WARNING_CAP: usize = 64;
const TEXT_CAP: usize = 512;
const FAILURE_CAP: usize = 4096;
pub(crate) const HYBRID_HTTP_CLIENT_UNSUPPORTED: &str =
    "backend=hybrid-http-client is direct-only; API mode does not support Hybrid";
const OFFICIAL_WORKER_MODE_DIRECT_ONLY: &str =
    "--official-worker-mode applies only to direct backend=hybrid-http-client";
