//! Process-level integration tests for the `mineru-api` server binary.
//!
//! The binary stays named `mineru_api_server` (CI runs `--test mineru_api_server`);
//! the cases are grouped by topic in the sibling modules of this directory.

#[cfg(feature = "office")]
mod client_e2e;
mod drain;
mod lifecycle;
mod mock;
#[cfg(unix)]
mod signals;
mod support;
