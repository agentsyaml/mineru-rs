//! Integration tests for the official PDF/office route (`--test official_route`).
//!
//! The target root stays `tests/official_route/main.rs` so Cargo keeps the binary name
//! `official_route`; the cases are grouped by topic in the sibling modules of this directory.

mod limits_and_rollback;
mod overlap_budget;
mod overlap_staging;
mod overlap_support;
mod publish;
mod real_pdf;
mod recovery;
mod support;
mod windows;
