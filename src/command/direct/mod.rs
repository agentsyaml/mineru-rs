//! Shared direct VLM runner for the canonical command.
use crate::{
    ConcurrencyModel, MinerUVlmClient, MinerUVlmConfig, OfficeWorkers, OfficialPdfOptions,
    ProgressCallback, ProgressEvent, RasterWorkers, VlmHeader, VlmHttpConfig, canonical_stem,
    input_prepare::{DocumentKind, prepare_with_warning_and_ooxml},
    official_worker::{
        OfficialPersistentWorker, OfficialRequest, OfficialSessionConfig, OfficialWorker,
    },
};
#[cfg(unix)]
use cap_fs_ext::MetadataExt;
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use std::{
    collections::HashSet,
    ffi::OsString,
    io::Read,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Component, Path, PathBuf},
    sync::Arc,
    time::Instant,
};
#[cfg(feature = "legacy-office")]
use std::{
    io::Write,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use super::{
    CommandCallback, CommandEvent, CommandScope, DocumentId, Environment, OfficialWorkerMode,
    RunOverrides, emit_command, env, local_core_overrides, local_vlm_environment_name,
    scoped_progress, service, validate_hybrid_server_url,
};

mod client;
mod core;
mod events;
mod hybrid;
mod hybrid_run;
mod input;
mod limits;
mod local_text;
mod options;
mod output;
mod paths;
mod preflight;
mod route;
mod run;
#[cfg(test)]
mod tests;

use self::{
    client::ensure_vlm_client,
    core::{DirectError, clean, err},
    events::{cleanup_warning_callback, document_events, emit_event, emit_warning},
    hybrid::{
        OfficialHybridConfig, official_page_range, request_tier, resolve_official_hybrid,
        validate_official_hybrid_input,
    },
    hybrid_run::run_official_hybrid_documents,
    input::snapshot,
    limits::apply_document_limits,
    output::{official_image_or_pdf, output_chain, output_target},
    paths::{absolute, anchor_and_names, open_dir, same_dir},
    preflight::{feature_unavailable_message, format_failures, preflight_limit_message},
    route::resolved_route,
};
#[cfg(feature = "legacy-office")]
use self::{
    local_text::{extract_text_and_write_local, native_output_bytes, write_native_text},
    preflight::legacy_message_once,
};

pub(super) use self::{
    events::WarningCallback,
    input::{allocate_input_stems, discover_inputs},
    options::DirectOptions,
    run::run_with_scoped_events,
};
