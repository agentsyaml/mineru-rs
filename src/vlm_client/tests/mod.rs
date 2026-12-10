use super::SemanticSchedulerHook;
use super::common::*;
use crate::*;

use crate::vlm_http::ByteBudget;
use axum::{Json, Router, extract::State, http::StatusCode, response::IntoResponse, routing::post};
use image::{DynamicImage, RgbImage};
use serde_json::{Map, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
    mpsc as std_mpsc,
};
use std::time::Instant;
use tokio::{
    net::TcpListener,
    sync::{Barrier, Mutex, Notify, Semaphore, mpsc},
    time::{Duration, sleep, timeout},
};

mod batch_semantics;
mod fixtures;
mod official_budgets;
mod official_degrade;
mod official_failure;
mod official_shared_budget;
mod official_snapshot;
mod order_support;
mod post_process;
mod preprocess;
mod semantic_pipeline;
mod support;
mod two_phase_budget;
mod two_phase_encoding;
mod two_phase_parity;
mod window_support;
