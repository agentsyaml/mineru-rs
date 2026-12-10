//! HTTP contract tests for the VLM client.
//!
//! The binary stays named `vlm_http_contract` (CI runs `--test vlm_http_contract`);
//! the test cases are grouped by topic in the sibling modules of this directory.

mod batch;
mod discovery;
mod images;
mod protocol;
mod retries;
mod streaming;
mod support;
