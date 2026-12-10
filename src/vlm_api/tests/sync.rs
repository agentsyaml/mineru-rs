use super::fixtures::far_deadline;
use super::fixtures::nested_fixture;
use super::support::canonical_fields;
use super::support::file_post;
use super::support::form;
use super::support::mixed_form;
use super::support::mixed_sync_form;
use super::support::mock;
use super::support::pdf_form;
use super::support::pdf_limits;
use super::support::post;
use super::support::test_service;
use super::support::test_service_office;
use super::support::tiny_docx;
use super::support::tiny_png;
use super::support::wait_status;
use super::*;

#[tokio::test]
pub(crate) async fn sync_result_stream_owns_input_until_eof_or_drop() {
    async fn fixture(bytes: Vec<u8>) -> (Response, PathBuf, Arc<Semaphore>) {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().to_owned();
        let result = path.join("result.json");
        tokio::fs::write(&result, bytes).await.unwrap();
        let slots = Arc::new(Semaphore::new(1));
        let input = Arc::new(JobInput {
            root,
            _slot: slots.clone().acquire_owned().await.unwrap(),
            deadline: far_deadline(),
            stem: "input".into(),
            canonical_filename: "input.pdf".into(),
            kind: DocumentKind::Pdf,
            upload: path.join("upload.pdf"),
            options: Submit::default(),
        });
        (
            stream_result(
                ResultFile {
                    path: result,
                    content_type: "application/json",
                    keepalive: Some(input),
                },
                None,
            )
            .await,
            path,
            slots,
        )
    }
    let (response, path, slots) = fixture(b"one".to_vec()).await;
    assert!(path.exists() && slots.try_acquire().is_err());
    drop(response);
    assert!(!path.exists() && slots.try_acquire().is_ok());

    let (response, path, slots) = fixture(b"full".to_vec()).await;
    assert!(path.exists() && slots.try_acquire().is_err());
    let bytes = axum::body::to_bytes(response.into_body(), 1024)
        .await
        .unwrap();
    assert_eq!(&bytes[..], b"full");
    assert!(!path.exists() && slots.try_acquire().is_ok());

    let (response, path, slots) = fixture(vec![b'x'; 200_000]).await;
    let mut stream = response.into_body().into_data_stream();
    assert_eq!(stream.next().await.unwrap().unwrap().len(), 65536);
    assert!(path.exists() && slots.try_acquire().is_err());
    drop(stream);
    assert!(!path.exists() && slots.try_acquire().is_ok());
}

#[tokio::test]
#[ignore = "full VLM API lifecycle integration e2e"]
pub(crate) async fn file_parse_pdf_image_office_zip_json_is_recordless() {
    let model = mock(false, false).await;
    let service = test_service_office(
        pdf_limits(),
        OfficeWorkers::with_test_executable(std::env::current_exe().unwrap()),
    )
    .await;
    for (name, bytes) in [
        ("picked.pdf", nested_fixture()),
        ("photo.png", tiny_png()),
        ("letter.docx", tiny_docx()),
    ] {
        for zip in [true, false] {
            let response = file_post(
                &service,
                mixed_sync_form(&model.url, name, bytes.clone(), zip),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(
                response.headers()[header::CONTENT_TYPE],
                if zip {
                    "application/zip"
                } else {
                    "application/json"
                }
            );
            assert!(response.headers().get("location").is_none());
            assert!(
                response
                    .headers()
                    .keys()
                    .all(|name| !name.as_str().starts_with("x-mineru-task"))
            );
            let body = response.bytes().await.unwrap();
            let stem = name.rsplit_once('.').unwrap().0;
            let target = if name.ends_with(".docx") {
                "office"
            } else {
                "vlm"
            };
            if zip {
                let mut archive = zip::ZipArchive::new(std::io::Cursor::new(body)).unwrap();
                assert!((0..archive.len()).all(|index| {
                    archive
                        .by_index(index)
                        .unwrap()
                        .name()
                        .unwrap()
                        .starts_with(&format!("{stem}/{target}/"))
                }));
                assert!(
                    archive
                        .by_name(&format!("{stem}/{target}/{stem}.md"))
                        .is_ok()
                );
                let mut origin = Vec::new();
                archive
                    .by_name(&format!(
                        "{stem}/{target}/{stem}_origin.{}",
                        name.rsplit('.').next().unwrap()
                    ))
                    .unwrap()
                    .read_to_end(&mut origin)
                    .unwrap();
                if name.ends_with(".pdf") {
                    assert_eq!(
                        lopdf::Document::load_mem(&origin)
                            .unwrap()
                            .get_pages()
                            .len(),
                        1
                    );
                } else {
                    assert_eq!(origin, bytes);
                }
            } else {
                let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(value["backend"], "vlm-http-client");
                assert!(value["version"].is_string());
                assert_eq!(
                    value
                        .as_object()
                        .unwrap()
                        .keys()
                        .map(String::as_str)
                        .collect::<std::collections::BTreeSet<_>>(),
                    ["backend", "results", "version"].into_iter().collect()
                );
                let result = value["results"].as_object().unwrap();
                assert_eq!(result.len(), 1);
                assert!(result.contains_key(stem));
                let result = result[stem].as_object().unwrap();
                assert_eq!(
                    result
                        .keys()
                        .map(String::as_str)
                        .collect::<std::collections::BTreeSet<_>>(),
                    [
                        "content_list",
                        "images",
                        "md_content",
                        "middle_json",
                        "model_output"
                    ]
                    .into_iter()
                    .collect()
                );
                for key in [
                    "origin",
                    "layout",
                    "task",
                    "status",
                    "message",
                    "status_url",
                    "result_url",
                ] {
                    assert!(!result.contains_key(key));
                }
            }
            assert_eq!(std::fs::read_dir(&service.output).unwrap().count(), 0);
            let health: serde_json::Value = reqwest::get(format!("{}/health", service.base))
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            assert_eq!(health["task_count"], 0);
        }
    }
    let health: serde_json::Value = reqwest::get(format!("{}/health", service.base))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["task_count"], 0);
    let task: serde_json::Value = post(&service, pdf_form(&model.url, "0", "0"))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(task["task_id"], "local-1");
    wait_status(task["status_url"].as_str().unwrap(), "completed").await;
    service.stop().await;
    let _ = model.stop.send(());
    model.task.await.unwrap();
}

#[tokio::test]
#[ignore = "full VLM API lifecycle integration e2e"]
pub(crate) async fn sync_failure_is_sanitized_and_atomic() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().to_owned();
    for name in [
        "result.zip",
        "result.zip.partial",
        "result.json",
        "result.json.partial",
    ] {
        std::fs::write(path.join(name), b"partial").unwrap();
    }
    std::fs::create_dir(path.join("input")).unwrap();
    let slots = Arc::new(Semaphore::new(1));
    let input = Arc::new(JobInput {
        root,
        _slot: slots.clone().acquire_owned().await.unwrap(),
        deadline: far_deadline(),
        stem: "input".into(),
        canonical_filename: "input.pdf".into(),
        kind: DocumentKind::Pdf,
        upload: path.join("upload.pdf"),
        options: Submit::default(),
    });
    let future_input = input.clone();
    let (sender, receiver) = oneshot::channel();
    finish_sync_worker(
        SyncWorkerGuard::new(input, SyncCompletion::new(sender)),
        async move {
            cleanup_input(&future_input).await;
            Err::<ResultFile, String>(
                "Authorization: Bearer sync-auth-secret https://host/path?key=sync-query-secret"
                    .into(),
            )
        },
    )
    .await;
    let Err((status, detail)) = receiver.await.unwrap() else {
        panic!("sync worker unexpectedly succeeded");
    };
    assert_eq!(status, StatusCode::CONFLICT);
    for secret in [
        "sync-auth-secret",
        "sync-query-secret",
        "Bearer sync-auth-secret",
        "https://host/path?key=sync-query-secret",
    ] {
        assert!(!detail.contains(secret));
    }
    assert!(!path.exists());
    assert!(slots.try_acquire().is_ok());

    let model = mock(false, false).await;
    let service = test_service(pdf_limits(), 1).await;
    let response = file_post(
        &service,
        mixed_sync_form(&model.url, "bad.png", b"not png".to_vec(), true),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert!(response.headers().get(header::LOCATION).is_none());
    assert!(
        response
            .headers()
            .keys()
            .all(|name| !name.as_str().starts_with("x-mineru-task"))
    );
    let value: serde_json::Value = response.json().await.unwrap();
    assert!(!value["detail"].as_str().unwrap().is_empty());
    assert!(!value["detail"].as_str().unwrap().contains("Bearer"));
    assert_eq!(model.state.entered.load(Ordering::SeqCst), 0);
    assert_eq!(std::fs::read_dir(&service.output).unwrap().count(), 0);
    let response = file_post(&service, form(canonical_fields(), vec![])).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    response.bytes().await.unwrap();
    assert_eq!(std::fs::read_dir(&service.output).unwrap().count(), 0);
    let response = file_post(
        &service,
        mixed_sync_form(&model.url, "picked.pdf", nested_fixture(), true),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    response.bytes().await.unwrap();
    assert_eq!(std::fs::read_dir(&service.output).unwrap().count(), 0);
    service.stop().await;
    let _ = model.stop.send(());
    model.task.await.unwrap();
}

#[tokio::test]
#[ignore = "full VLM API lifecycle integration e2e"]
pub(crate) async fn async_pdf_image_office_use_shared_prepared_route() {
    let model = mock(false, false).await;
    let service = test_service_office(
        pdf_limits(),
        OfficeWorkers::with_test_executable(std::env::current_exe().unwrap()),
    )
    .await;
    let inputs = [
        ("picked.pdf", nested_fixture(), "vlm", "pdf"),
        ("photo.png", tiny_png(), "vlm", "png"),
        ("letter.docx", tiny_docx(), "office", "docx"),
    ];
    for (filename, bytes, target, suffix) in inputs {
        let task: serde_json::Value =
            post(&service, mixed_form(&model.url, filename, bytes.clone()))
                .await
                .json()
                .await
                .unwrap();
        wait_status(task["status_url"].as_str().unwrap(), "completed").await;
        let archive = reqwest::get(task["result_url"].as_str().unwrap())
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive)).unwrap();
        let stem = filename.rsplit_once('.').unwrap().0;
        let origin_name = format!("{stem}/{target}/{stem}_origin.{suffix}");
        let mut origin = Vec::new();
        zip.by_name(&origin_name)
            .unwrap()
            .read_to_end(&mut origin)
            .unwrap();
        if suffix == "pdf" {
            assert_eq!(
                lopdf::Document::load_mem(&origin)
                    .unwrap()
                    .get_pages()
                    .len(),
                1
            );
        } else {
            assert_eq!(origin, bytes);
        }
        assert!(
            zip.file_names()
                .filter_map(Result::ok)
                .any(|name| name.starts_with(&format!("{stem}/{target}/")))
        );
    }
    service.stop().await;
    let _ = model.stop.send(());
    model.task.await.unwrap();
}

#[tokio::test]
pub(crate) async fn mixed_content_mismatch_fails_and_cleans() {
    let model = mock(false, false).await;
    let service = test_service(pdf_limits(), 1).await;
    let task: serde_json::Value = post(
        &service,
        mixed_form(&model.url, "bad.png", b"not png".to_vec()),
    )
    .await
    .json()
    .await
    .unwrap();
    wait_status(task["status_url"].as_str().unwrap(), "failed").await;
    assert_eq!(model.state.entered.load(Ordering::SeqCst), 0);
    let root = std::fs::read_dir(&service.output)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(!root.join("result.zip").exists() && !root.join("result.zip.partial").exists());
    assert!(!root.join("bad").exists());
    service.stop().await;
    let _ = model.stop.send(());
    model.task.await.unwrap();
}
