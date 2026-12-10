//! Process-level integration tests for the `mineru` CLI.
//!
//! The binary stays named `mineru_cli` (CI runs `--test mineru_cli`); the test
//! cases are grouped by topic in the sibling modules of this directory.

#[path = "../support/legacy_fixtures.rs"]
#[allow(dead_code)]
mod legacy_fixtures;
#[path = "../support/office_fixtures.rs"]
#[allow(dead_code)]
mod office_fixtures;

mod api_mode;
mod api_preflight;
mod cli_support;
mod core_flags;
mod direct_hybrid;
mod direct_hybrid_rejections;
mod help_and_version;
mod legacy_batch;
mod local_backend;
mod mixed_inputs;
mod mock_support;
mod official_shim;
mod official_shims;
mod official_worker_modes;
mod output_and_discovery;
mod persistent_protocol;
mod persistent_session;
mod scheduler;
mod static_options;
