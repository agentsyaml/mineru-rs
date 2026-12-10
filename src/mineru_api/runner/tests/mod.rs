use super::core::{run_core, run_core_owned};
use super::run::run_documents_scoped_with_workers;
use super::stage::task_label;
use crate::mineru_api::{InputDocument, RemoteEnv, RemoteOptions};
use crate::{OfficeWorkers, ProgressCallback, ProgressEvent, RasterWorkers};
use axum::{
    Router,
    body::Bytes,
    extract::{Path as AxumPath, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
};
use serde_json::{Value, json};
use std::{
    io::{Cursor, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use zip::{ZipWriter, write::SimpleFileOptions};

#[derive(Clone)]
struct TestState {
    events: Arc<Mutex<Vec<String>>>,
    posts: Arc<AtomicUsize>,
    zip: Arc<Vec<u8>>,
    window: usize,
}

async fn test_server(state: TestState) -> String {
    async fn health(State(state): State<TestState>) -> impl IntoResponse {
        state.events.lock().unwrap().push("health".into());
        axum::Json(
            json!({"status":"healthy","protocol_version":2,"max_concurrent_requests":2,"processing_window_size":state.window}),
        )
    }
    async fn task(
        State(state): State<TestState>,
        headers: HeaderMap,
        body: Bytes,
    ) -> impl IntoResponse {
        let index = state.posts.fetch_add(1, Ordering::SeqCst) + 1;
        state
            .events
            .lock()
            .unwrap()
            .push(format!("task:{index}:{}", String::from_utf8_lossy(&body)));
        let base = format!("http://{}", headers.get("host").unwrap().to_str().unwrap());
        (
            StatusCode::ACCEPTED,
            axum::Json(
                json!({"task_id":index.to_string(),"status_url":format!("{base}/status/{index}"),"result_url":format!("{base}/result/{index}")}),
            ),
        )
    }
    async fn status(AxumPath(_): AxumPath<usize>) -> axum::Json<Value> {
        axum::Json(json!({"status":"completed"}))
    }
    async fn result(
        State(state): State<TestState>,
        AxumPath(_): AxumPath<usize>,
    ) -> impl IntoResponse {
        ([("content-type", "application/zip")], (*state.zip).clone())
    }
    let app = Router::new()
        .route("/health", get(health))
        .route("/tasks", post(task))
        .route("/status/{id}", get(status))
        .route("/result/{id}", get(result))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(axum::serve(listener, app).into_future());
    format!("http://{address}")
}

fn zip_file(name: &str, bytes: &[u8]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(
        name,
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
    )
    .unwrap();
    zip.write_all(bytes).unwrap();
    zip.finish().unwrap().into_inner()
}
fn preview_zips(artifacts: &[(&str, bool)]) -> Vec<u8> {
    let mut png = Vec::new();
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(1, 1, image::Rgb([255; 3])))
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for &(stem, malformed) in artifacts {
        let middle = if malformed {
            b"{}".as_slice()
        } else {
            br#"{"pdf_info":[{"page_idx":0,"page_size":[200,100],"preproc_blocks":[{"type":"text","bbox":[20,10,150,80]}],"discarded_blocks":[]}]}"#.as_slice()
        };
        for (name, bytes) in [
            (format!("{stem}/vlm/{stem}_middle.json"), middle),
            (format!("{stem}/vlm/{stem}_origin.png"), png.as_slice()),
        ] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
    }
    zip.finish().unwrap().into_inner()
}

fn preview_zip(stem: &str, malformed: bool) -> Vec<u8> {
    preview_zips(&[(stem, malformed)])
}

fn document(path: PathBuf, stem: &str, pages: usize, order: usize) -> InputDocument {
    InputDocument {
        path,
        suffix: "png".into(),
        stem: stem.into(),
        effective_pages: pages,
        order,
    }
}

fn env() -> RemoteEnv {
    RemoteEnv {
        max_concurrent_requests: 2,
        result_timeout_seconds: 2.,
        download_timeout_seconds: 2.,
    }
}

fn service() -> crate::command::service::ResolvedService {
    crate::command::service::resolve_service(
        &(|_| None),
        &crate::command::service::ServiceOverrides::default(),
        crate::DocumentLimitPolicy::defaults(),
    )
    .unwrap()
}

async fn assert_workers_draining(office: &OfficeWorkers, raster: &RasterWorkers) {
    assert!(matches!(
        office
            .convert("docx", Bytes::from_static(b"x"), Duration::from_secs(1))
            .await,
        Err(crate::OfficeConvertError::Draining)
    ));
    assert_eq!(
        raster.test_admission().await,
        Err("image preparation workers are draining".into())
    );
}

mod labels;
mod scoped;
mod waves;
mod workers;
