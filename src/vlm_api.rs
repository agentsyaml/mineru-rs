//! Deliberately small protocol-2 task service.
use crate::{
    ConcurrencyModel, MinerUVlmClient, MinerUVlmConfig, OfficeWorkers, OfficialOutputManifest,
    OfficialPdfOptions, ProgressCallback, ProgressEvent, VlmHttpConfig,
    input_prepare::{DocumentKind, RasterWorkers, prepare_with_warning_and_ooxml},
};
use axum::{
    Json, Router,
    body::Body,
    extract::{
        DefaultBodyLimit, FromRequestParts, Multipart, Path, State,
        multipart::{MultipartError, MultipartRejection},
    },
    http::{StatusCode, header},
    middleware::{Next, from_fn_with_state},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use bytes::Bytes;
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use futures_util::{FutureExt, stream};
use serde_json::json;
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path as FsPath, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tempfile::TempDir;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, oneshot},
    task::JoinSet,
};

#[cfg(test)]
#[path = "vlm_api_official_policy_tests.rs"]
mod official_policy_tests;

#[cfg(test)]
const FILE_CAP: u64 = 1024 * 1024 * 1024;
#[cfg(test)]
const BODY_CAP: usize = 1024 * 1024 * 1024 + 1024 * 1024;
#[cfg(test)]
const TEXT_CAP: usize = 64 * 1024;
#[cfg(test)]
const TEXT_TOTAL_CAP: usize = 256 * 1024;
#[cfg(test)]
const RETENTION: Duration = Duration::from_secs(24 * 60 * 60);
#[cfg(test)]
const CLEANUP_INTERVAL: Duration = Duration::from_secs(300);
const REQUEST_DEADLINE_EXPIRED: &str = "request deadline expired";

mod app;
mod artifacts;
mod compact;
mod config;
mod forms;
mod handlers;
mod packaging;
mod policy;
mod records;
mod serve;
mod state;
mod task;
mod workers;
pub(crate) use app::*;
pub(crate) use artifacts::*;
pub(crate) use compact::*;
pub use config::*;
pub(crate) use forms::*;
pub(crate) use handlers::*;
pub(crate) use packaging::*;
pub(crate) use policy::*;
pub(crate) use records::*;
pub use serve::*;
pub(crate) use state::*;
pub(crate) use task::*;
pub(crate) use workers::*;

#[cfg(test)]
mod tests;
