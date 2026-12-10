#![cfg(feature = "office")]

use crate::cli_support::*;
use crate::mock_support::*;
use crate::office_fixtures;
use axum::http::header;
use axum::{
    Json, Router,
    extract::{Multipart, Path as AxumPath, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use image::ImageFormat;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

#[cfg(feature = "office")]
#[tokio::test]
#[ignore = "full CLI/API/PDF process e2e"]
async fn api_mode_mixed_inputs_use_exact_forms_waves_and_layouts() {
    async fn health(State(state): State<Arc<Mutex<ApiState>>>) -> Json<Value> {
        state.lock().unwrap().health += 1;
        Json(
            json!({"status":"healthy","protocol_version":2,"max_concurrent_requests":2,"processing_window_size":1}),
        )
    }
    async fn submit(
        State(state): State<Arc<Mutex<ApiState>>>,
        mut multipart: Multipart,
    ) -> (StatusCode, Json<Value>) {
        let mut parts = Vec::new();
        while let Some(field) = multipart.next_field().await.unwrap() {
            let part = MultipartPart {
                name: field.name().unwrap().to_owned(),
                filename: field.file_name().map(str::to_owned),
                content_type: field.content_type().map(str::to_owned),
                bytes: field.bytes().await.unwrap().to_vec(),
            };
            parts.push(part);
        }
        let file = parts.iter().find(|part| part.name == "files").unwrap();
        let id = file
            .filename
            .as_deref()
            .unwrap()
            .split('.')
            .next()
            .unwrap()
            .to_owned();
        let mut state = state.lock().unwrap();
        if id == "c" {
            state.third_after_layouts = state.output.join("a/vlm/a_layout.pdf").is_file()
                && state.output.join("b/vlm/b_layout.pdf").is_file();
        }
        state.tasks.push((id.clone(), parts));
        let base = state.base.clone();
        (
            StatusCode::ACCEPTED,
            Json(
                json!({"task_id":format!("{base}/task/{id}"),"status_url":format!("{base}/status/{id}"),"result_url":format!("{base}/result/{id}")}),
            ),
        )
    }
    async fn status(
        State(state): State<Arc<Mutex<ApiState>>>,
        AxumPath(id): AxumPath<String>,
    ) -> Json<Value> {
        let mut state = state.lock().unwrap();
        let count = state.statuses.entry(id.clone()).or_default();
        *count += 1;
        Json(json!({"status":"completed"}))
    }
    async fn result(
        State(state): State<Arc<Mutex<ApiState>>>,
        AxumPath(id): AxumPath<String>,
    ) -> axum::response::Response {
        let (barrier, archive) = {
            let mut state = state.lock().unwrap();
            state.results += 1;
            (state.barrier.clone(), state.archives[&id].clone())
        };
        if matches!(id.as_str(), "a" | "b")
            && tokio::time::timeout(std::time::Duration::from_secs(15), barrier.wait())
                .await
                .is_err()
        {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        ([(header::CONTENT_TYPE, "application/zip")], archive).into_response()
    }

    let input = tempfile::tempdir().unwrap();
    let output_root = tempfile::tempdir().unwrap();
    let output = output_root.path().join("absent-output");
    let pdf = std::fs::read("tests/fixtures/pdf/minimal.pdf").unwrap();
    let png = encoded_image(ImageFormat::Png);
    let docx = office_fixtures::docx();
    std::fs::write(input.path().join("a.pdf"), &pdf).unwrap();
    std::fs::write(input.path().join("b.png"), &png).unwrap();
    std::fs::write(input.path().join("c.docx"), &docx).unwrap();
    let archives = Arc::new(std::collections::BTreeMap::from([
        ("a".into(), result_zip("a", "vlm", "pdf", &pdf)),
        ("b".into(), result_zip("b", "vlm", "png", &png)),
        ("c".into(), result_zip("c", "office", "docx", &docx)),
    ]));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let state = Arc::new(Mutex::new(ApiState {
        base: base.clone(),
        output: output.clone(),
        barrier: Arc::new(tokio::sync::Barrier::new(2)),
        archives,
        health: 0,
        tasks: Vec::new(),
        statuses: std::collections::BTreeMap::new(),
        results: 0,
        third_after_layouts: false,
    }));
    let app = Router::new()
        .route("/health", get(health))
        .route("/tasks", post(submit))
        .route("/status/{id}", get(status))
        .route("/result/{id}", get(result))
        .with_state(state.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let _ = env!("CARGO_BIN_EXE_mineru-office-convert");
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(input.path())
        .args(["-o"])
        .arg(&output)
        .args([
            "--api-url",
            &format!("{base}///"),
            "--url",
            "http://model.example/v1/",
            "--method",
            "ocr",
            "--effort",
            "high",
            "--lang",
            "en",
            "--formula",
            "false",
            "--table",
            "false",
            "--image-analysis",
            "false",
            "--start",
            "0",
            "--end",
            "0",
        ])
        .env("MINERU_API_MAX_CONCURRENT_REQUESTS", "3")
        .env("MINERU_TASK_RESULT_TIMEOUT_SECONDS", "30")
        .env("MINERU_TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS", "30")
        .env("MINERU_VL_SERVER", "http://poison.invalid");
    let run = command(cmd).await;
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(run.stdout.is_empty());
    let stderr = String::from_utf8(run.stderr).unwrap();
    let events: Vec<_> = unstamped(stderr.as_bytes())
        .into_iter()
        .filter(|line| line.contains("task#1 [a]"))
        .collect();
    assert_eq!(
        events,
        [
            "api submitted: task#1 [a]",
            "api downloading: task#1 [a]",
            "api extracting: task#1 [a]",
            "api completed: task#1 [a]"
        ]
    );
    assert!(!stderr.contains("api warning:") && !stderr.contains("api failed:"));
    let observed = state.lock().unwrap();
    assert_eq!(
        (observed.health, observed.tasks.len(), observed.results),
        (1, 3, 3)
    );
    assert!(observed.third_after_layouts);
    assert!(observed.statuses.values().all(|count| *count == 1));
    drop(observed);
    let expected = [
        ("a", "a.pdf", "application/pdf", &pdf, "vlm", "pdf"),
        ("b", "b.png", "image/png", &png, "vlm", "png"),
        (
            "c",
            "c.docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            &docx,
            "office",
            "docx",
        ),
    ];
    let mut tasks = state.lock().unwrap().tasks.clone();
    tasks.sort_by(|left, right| left.0.cmp(&right.0));
    for ((stem, parts), (_, filename, mime, bytes, kind, extension)) in tasks.iter().zip(expected) {
        assert_eq!(parts.len(), 19);
        let expected_parts = [
            ("lang_list", "ch"),
            ("backend", "vlm-http-client"),
            ("effort", "high"),
            ("parse_method", "ocr"),
            ("formula_enable", "false"),
            ("table_enable", "false"),
            ("image_analysis", "false"),
            ("return_md", "true"),
            ("return_middle_json", "true"),
            ("return_model_output", "true"),
            ("return_content_list", "true"),
            ("return_images", "true"),
            ("response_format_zip", "true"),
            ("return_original_file", "true"),
            ("client_side_output_generation", "false"),
            ("start_page_id", "0"),
            ("end_page_id", "0"),
            ("server_url", "http://model.example/v1/"),
        ];
        for (part, (name, value)) in parts[..18].iter().zip(expected_parts) {
            assert_eq!(
                (part.name.as_str(), part.bytes.as_slice()),
                (name, value.as_bytes())
            );
        }
        let file = &parts[18];
        assert_eq!(
            (
                file.name.as_str(),
                file.filename.as_deref(),
                file.content_type.as_deref(),
                file.bytes.as_slice()
            ),
            ("files", Some(filename), Some(mime), bytes.as_slice())
        );
        assert_eq!(stem, &filename[..1]);
        let root = output.join(stem).join(kind);
        assert_eq!(
            std::fs::read(root.join(format!("{stem}_origin.{extension}"))).unwrap(),
            bytes.as_slice()
        );
        assert!(root.join(format!("{stem}_middle.json")).is_file());
        assert_eq!(
            lopdf::Document::load(root.join(format!("{stem}_layout.pdf")))
                .unwrap()
                .get_pages()
                .len(),
            1
        );
    }
    assert!(!output.read_dir().unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".mineru-extract-")
    }));
}

#[tokio::test]
#[ignore = "CLI process contract e2e"]
async fn api_mode_sorts_typed_failures_without_generic_duplicate() {
    struct FailureState {
        barrier: Arc<tokio::sync::Barrier>,
        replied: Arc<tokio::sync::Notify>,
        health: usize,
        stems: Vec<String>,
        replies: Vec<String>,
        statuses: usize,
        results: usize,
    }
    async fn health(State(state): State<Arc<Mutex<FailureState>>>) -> Json<Value> {
        state.lock().unwrap().health += 1;
        Json(
            json!({"status":"healthy","protocol_version":2,"max_concurrent_requests":3,"processing_window_size":1}),
        )
    }
    async fn submit(
        State(state): State<Arc<Mutex<FailureState>>>,
        mut multipart: Multipart,
    ) -> (StatusCode, String) {
        let mut files = Vec::new();
        while let Some(field) = multipart.next_field().await.unwrap() {
            let name = field.name().unwrap().to_owned();
            let filename = field.file_name().map(str::to_owned);
            let _ = field.bytes().await.unwrap();
            if name == "files" {
                files.push(filename.unwrap());
            }
        }
        assert_eq!(files.len(), 1);
        let stem = files.pop().unwrap().split('.').next().unwrap().to_owned();
        let (barrier, replied) = {
            let mut state = state.lock().unwrap();
            state.stems.push(stem.clone());
            (state.barrier.clone(), state.replied.clone())
        };
        if tokio::time::timeout(std::time::Duration::from_secs(15), barrier.wait())
            .await
            .is_err()
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, "barrier timeout".into());
        }
        if stem == "a"
            && tokio::time::timeout(std::time::Duration::from_secs(15), replied.notified())
                .await
                .is_err()
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, "reply timeout".into());
        }
        state.lock().unwrap().replies.push(stem.clone());
        if stem != "a" {
            replied.notify_one();
        }
        (StatusCode::BAD_REQUEST, format!("failure-{stem}"))
    }
    async fn status(
        State(state): State<Arc<Mutex<FailureState>>>,
        AxumPath(_): AxumPath<String>,
    ) -> StatusCode {
        state.lock().unwrap().statuses += 1;
        StatusCode::INTERNAL_SERVER_ERROR
    }
    async fn result(
        State(state): State<Arc<Mutex<FailureState>>>,
        AxumPath(_): AxumPath<String>,
    ) -> StatusCode {
        state.lock().unwrap().results += 1;
        StatusCode::INTERNAL_SERVER_ERROR
    }

    let input = tempfile::tempdir().unwrap();
    let output_root = tempfile::tempdir().unwrap();
    let output = output_root.path().join("absent-output");
    std::fs::copy("tests/fixtures/pdf/minimal.pdf", input.path().join("a.pdf")).unwrap();
    std::fs::write(input.path().join("b.png"), encoded_image(ImageFormat::Png)).unwrap();
    std::fs::write(input.path().join("c.docx"), office_fixtures::docx()).unwrap();
    let state = Arc::new(Mutex::new(FailureState {
        barrier: Arc::new(tokio::sync::Barrier::new(3)),
        replied: Arc::new(tokio::sync::Notify::new()),
        health: 0,
        stems: Vec::new(),
        replies: Vec::new(),
        statuses: 0,
        results: 0,
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new()
        .route("/health", get(health))
        .route("/tasks", post(submit))
        .route("/status/{id}", get(status))
        .route("/result/{id}", get(result))
        .with_state(state.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut cmd = mineru();
    cmd.args(["-p"])
        .arg(input.path())
        .args(["-o"])
        .arg(&output)
        .args(["--api-url", &base])
        .env("MINERU_API_MAX_CONCURRENT_REQUESTS", "3")
        .env("MINERU_TASK_RESULT_TIMEOUT_SECONDS", "30")
        .env("MINERU_TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS", "30");
    let run = command(cmd).await;
    assert!(!run.status.success());
    assert!(run.stdout.is_empty());
    let stderr = String::from_utf8(run.stderr).unwrap();
    let lines = unstamped(stderr.as_bytes());
    assert_eq!(
        lines,
        [
            "api failed: task#1 [a]: task submission HTTP 400 Bad Request: failure-a",
            "api failed: task#2 [b]: task submission HTTP 400 Bad Request: failure-b",
            "api failed: task#3 [c]: task submission HTTP 400 Bad Request: failure-c",
        ]
    );
    assert!(!lines.iter().any(|line| line.starts_with("failed:")));
    assert!(!stderr.contains("api submitted:") && !stderr.contains("api completed:"));
    assert!(!stderr.contains("document started:") && !stderr.contains("document completed:"));
    let observed = state.lock().unwrap();
    assert_eq!(observed.health, 1);
    let mut stems = observed.stems.clone();
    stems.sort();
    assert_eq!(stems, ["a", "b", "c"]);
    assert_ne!(observed.replies.first().map(String::as_str), Some("a"));
    assert_eq!((observed.statuses, observed.results), (0, 0));
    drop(observed);
    assert!(output.is_dir());
    assert!(output.read_dir().unwrap().next().is_none());
}
