use super::*;

#[tokio::test]
async fn route_partial_render_failure_degrades_to_placeholder_and_continues() {
    async fn handler(Json(_): Json<Value>) -> Json<Value> {
        Json(json!({"choices":[{"finish_reason":"stop","message":{"content":""}}]}))
    }
    let client = route_client(Router::new().route("/v1/chat/completions", post(handler))).await;
    let events = Arc::new(Mutex::new(Vec::new()));
    let callback: crate::ProgressCallback = {
        let events = Arc::clone(&events);
        Arc::new(move |event| events.lock().unwrap().push(event))
    };
    let worker_hook = Arc::new(crate::pdf::PageRenderTestHook::new(
        |index| {
            if index == 1 {
                Err(crate::Error::Pdf("injected page render failure".into()))
            } else {
                Ok(())
            }
        },
        |_, _| {},
    ));
    let mut options = route_options();
    options.processing_window_size = 3;
    let pdf = route_pdf(3);
    let output = tempfile::tempdir().unwrap();
    let output_root = output.path().to_path_buf();
    let manifest = tokio::time::timeout(
        Duration::from_secs(30),
        scope_window_render_test_hook(
            render_test_hook(|_| Box::pin(async { Ok(()) }), |_, _| {}, |_| {}),
            crate::pdf::scope_page_render_test_hook(worker_hook, async move {
                client
                    .parse_and_write_prepared_pdf_with_events(
                        crate::input_prepare::PreparedPdf {
                            bytes: pdf.clone(),
                            kind: crate::input_prepare::DocumentKind::Pdf,
                            original: pdf,
                        },
                        options,
                        &output_root,
                        "partial",
                        Some(callback),
                    )
                    .await
            }),
        ),
    )
    .await
    .expect("route timed out")
    .expect("route");

    // Every source page index stays in the manifest; the failed page is an empty placeholder.
    let middle: Value = serde_json::from_slice(
        &std::fs::read(manifest.vlm_dir.join("partial_middle.json")).expect("middle"),
    )
    .expect("middle JSON");
    let pages = middle["pdf_info"].as_array().expect("pdf_info");
    assert_eq!(
        pages
            .iter()
            .map(|page| page["page_idx"].as_u64().expect("page index"))
            .collect::<Vec<_>>(),
        vec![0, 1, 2],
    );
    let messages: Vec<_> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            crate::ProgressEvent::VlmWarning { message } => Some(message.clone()),
            _ => None,
        })
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message.contains("page 1 failed")),
        "{messages:?}"
    );
}

#[tokio::test]
async fn route_unrenderable_page_is_skipped_with_warning_and_others_continue() {
    async fn handler(Json(_): Json<Value>) -> Json<Value> {
        Json(json!({"choices":[{"finish_reason":"stop","message":{"content":""}}]}))
    }
    let client = route_client(Router::new().route("/v1/chat/completions", post(handler))).await;
    let events = Arc::new(Mutex::new(Vec::new()));
    let callback: crate::ProgressCallback = {
        let events = Arc::clone(&events);
        Arc::new(move |event| events.lock().unwrap().push(event))
    };
    // Page 1 is 1,000,000 x 1 pt: even at 200 DPI its viewport exceeds Hayro's u16 limit,
    // so it is unrenderable and must be skipped with a warning rather than failing the
    // document; pages 0 and 2 still render.
    let pdf = route_pdf_sized(&[(1.0, 1.0), (1_000_000.0, 1.0), (1.0, 1.0)]);
    let mut options = route_options();
    options.processing_window_size = 3;
    let output = tempfile::tempdir().unwrap();
    let output_root = output.path().to_path_buf();
    let manifest = tokio::time::timeout(
        Duration::from_secs(30),
        scope_window_render_test_hook(
            render_test_hook(|_| Box::pin(async { Ok(()) }), |_, _| {}, |_| {}),
            async move {
                client
                    .parse_and_write_prepared_pdf_with_events(
                        crate::input_prepare::PreparedPdf {
                            bytes: pdf.clone(),
                            kind: crate::input_prepare::DocumentKind::Pdf,
                            original: pdf,
                        },
                        options,
                        &output_root,
                        "skipped",
                        Some(callback),
                    )
                    .await
            },
        ),
    )
    .await
    .expect("route timed out")
    .expect("route");

    let middle: Value = serde_json::from_slice(
        &std::fs::read(manifest.vlm_dir.join("skipped_middle.json")).expect("middle"),
    )
    .expect("middle JSON");
    let pages = middle["pdf_info"].as_array().expect("pdf_info");
    assert_eq!(
        pages
            .iter()
            .map(|page| page["page_idx"].as_u64().expect("page index"))
            .collect::<Vec<_>>(),
        vec![0, 2],
        "the unrenderable page is dropped, the rest continue",
    );
    let messages: Vec<_> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            crate::ProgressEvent::VlmWarning { message } => Some(message.clone()),
            _ => None,
        })
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message.contains("page 1 skipped")),
        "{messages:?}"
    );
}

#[tokio::test]
async fn route_entire_window_unrenderable_is_a_hard_error() {
    async fn handler(Json(_): Json<Value>) -> Json<Value> {
        Json(json!({"choices":[{"finish_reason":"stop","message":{"content":""}}]}))
    }
    let client = route_client(Router::new().route("/v1/chat/completions", post(handler))).await;
    // Every page is unrenderable (viewport beyond Hayro's u16 limit): the window must still
    // hard-error instead of producing an empty placeholder document.
    let pdf = route_pdf_sized(&[(1_000_000.0, 1.0)]);
    let output = tempfile::tempdir().unwrap();
    let output_root = output.path().to_path_buf();
    let result = tokio::time::timeout(
        Duration::from_secs(30),
        scope_window_render_test_hook(
            render_test_hook(|_| Box::pin(async { Ok(()) }), |_, _| {}, |_| {}),
            async move {
                client
                    .parse_and_write_official_pdf(
                        crate::PdfInput::Bytes(pdf),
                        route_options(),
                        &output_root,
                        "whole-skip",
                    )
                    .await
            },
        ),
    )
    .await
    .expect("route timed out");

    assert!(matches!(
        result,
        Err(crate::VlmError::Pdf(message)) if message.contains("u16 limit")
    ));
    assert!(!output.path().join("whole-skip/vlm").exists());
}

#[tokio::test]
async fn route_whole_window_render_failure_is_a_hard_error() {
    async fn handler(Json(_): Json<Value>) -> Json<Value> {
        Json(json!({"choices":[{"finish_reason":"stop","message":{"content":""}}]}))
    }
    let client = route_client(Router::new().route("/v1/chat/completions", post(handler))).await;
    let worker_hook = Arc::new(crate::pdf::PageRenderTestHook::new(
        |_| Err(crate::Error::Pdf("injected window render failure".into())),
        |_, _| {},
    ));
    let output = tempfile::tempdir().unwrap();
    let output_root = output.path().to_path_buf();
    let pdf = route_pdf(1);
    let result = tokio::time::timeout(
        Duration::from_secs(30),
        scope_window_render_test_hook(
            render_test_hook(|_| Box::pin(async { Ok(()) }), |_, _| {}, |_| {}),
            crate::pdf::scope_page_render_test_hook(worker_hook, async move {
                client
                    .parse_and_write_official_pdf(
                        crate::PdfInput::Bytes(pdf),
                        route_options(),
                        &output_root,
                        "whole-fail",
                    )
                    .await
            }),
        ),
    )
    .await
    .expect("route timed out");

    assert!(matches!(
        result,
        Err(crate::VlmError::Pdf(message)) if message == "injected window render failure"
    ));
    assert!(!output.path().join("whole-fail/vlm").exists());
}
