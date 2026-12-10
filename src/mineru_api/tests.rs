use super::*;
use crate::{OfficialPdfOptions, VlmHttpConfig};
use axum::{
    Json, Router,
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::json;
use std::{fs, time::Duration};
use tokio::sync::oneshot;

#[tokio::test]
#[ignore = "full VLM/API service composition integration e2e"]
async fn p3b_private_client_composes_with_vlm_api_service() {
    async fn chat(Json(request): Json<serde_json::Value>) -> Response {
        let content = if request.to_string().contains("Layout Detection") {
            "<|box_start|>0 0 1000 1000<|box_end|><|ref_start|>text<|ref_end|><|rotate_up|>"
        } else {
            "recognized"
        };
        Json(json!({"choices":[{"finish_reason":"stop","message":{"content":content}}]}))
            .into_response()
    }

    let model_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let model_url = format!("http://{}", model_listener.local_addr().unwrap());
    let (model_stop, model_stopped) = oneshot::channel();
    let model_task = tokio::spawn(async move {
        axum::serve(
            model_listener,
            Router::new().route("/v1/chat/completions", post(chat)),
        )
        .with_graceful_shutdown(async move {
            let _ = model_stopped.await;
        })
        .await
    });

    let root = tempfile::tempdir().unwrap();
    let service_output = root.path().join("tasks");
    let service_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let service_url = format!("http://{}", service_listener.local_addr().unwrap());
    let (service_stop, service_stopped) = oneshot::channel();
    let service_config = crate::vlm_api::ServiceConfig::new(
        1,
        service_output.clone(),
        OfficialPdfOptions::default(),
        None,
        None,
    )
    .unwrap()
    .test_http(VlmHttpConfig {
        model_name: Some("mock".into()),
        skip_model_name_checking: true,
        max_retries: 0,
        http_timeout: Duration::from_secs(5),
        connect_timeout: Duration::from_secs(1),
        ..Default::default()
    });
    let service_task = tokio::spawn(crate::vlm_api::serve(
        service_listener,
        service_config,
        async move {
            let _ = service_stopped.await;
        },
    ));

    let input = root.path().join("input.pdf");
    fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/pdf/minimal.pdf"
        ),
        &input,
    )
    .unwrap();
    let options = RemoteOptions {
        backend: Backend::VlmHttpClient,
        server_url: Some(model_url),
        end: Some(0),
        ..Default::default()
    };
    let document = InputDocument {
        path: input,
        suffix: "pdf".into(),
        stem: "input".into(),
        effective_pages: 1,
        order: 0,
    };
    let client = http::MineruApiClient::new(&service_url).unwrap();
    let health = tokio::time::timeout(Duration::from_secs(5), client.health())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            health.max_concurrent_requests,
            health.processing_window_size
        ),
        (1, 64)
    );
    let submitted =
        tokio::time::timeout(Duration::from_secs(5), client.submit(&options, &[document]))
            .await
            .unwrap()
            .unwrap();
    let env = RemoteEnv {
        max_concurrent_requests: health.max_concurrent_requests,
        result_timeout_seconds: 10.0,
        download_timeout_seconds: 10.0,
    };
    tokio::time::timeout(
        Duration::from_secs(12),
        client.poll(&submitted.status_url, env, None),
    )
    .await
    .unwrap()
    .unwrap();
    let archive = tokio::time::timeout(
        Duration::from_secs(12),
        client.download_result_zip(
            &submitted.result_url,
            &submitted.task_id,
            env,
            archive::ArchiveLimits::default(),
        ),
    )
    .await
    .unwrap()
    .unwrap();
    let extracted = root.path().join("extracted");
    archive
        .extract(&extracted, archive::ArchiveLimits::default())
        .unwrap();

    assert_eq!(
        fs::read_dir(&extracted)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>(),
        ["input"]
    );
    let vlm = extracted.join("input/vlm");
    let mut files = fs::read_dir(&vlm)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect::<Vec<_>>();
    files.sort();
    assert_eq!(
        files,
        [
            "input.md",
            "input_content_list.json",
            "input_content_list_v2.json",
            "input_middle.json",
            "input_model.json",
            "input_origin.pdf"
        ]
    );
    assert!(
        !["layout", "staging", "upload", "partial"]
            .iter()
            .any(|name| extracted.join(name).exists())
    );
    assert!(!fs::read(vlm.join("input.md")).unwrap().is_empty());
    for name in [
        "input_middle.json",
        "input_model.json",
        "input_content_list.json",
        "input_content_list_v2.json",
    ] {
        let _: serde_json::Value =
            serde_json::from_slice(&fs::read(vlm.join(name)).unwrap()).unwrap();
    }
    assert_eq!(
        lopdf::Document::load(vlm.join("input_origin.pdf"))
            .unwrap()
            .get_pages()
            .len(),
        1
    );

    service_stop.send(()).unwrap();
    assert!(
        tokio::time::timeout(Duration::from_secs(5), service_task)
            .await
            .unwrap()
            .unwrap()
            .is_ok()
    );
    assert_eq!(fs::read_dir(&service_output).unwrap().count(), 0);
    model_stop.send(()).unwrap();
    assert!(
        tokio::time::timeout(Duration::from_secs(5), model_task)
            .await
            .unwrap()
            .unwrap()
            .is_ok()
    );
}

#[test]
fn domain_form_health_and_env_are_exact() {
    for (name, backend) in [
        ("pipeline", Backend::Pipeline),
        ("vlm-engine", Backend::VlmEngine),
        ("vlm-http-client", Backend::VlmHttpClient),
        ("hybrid-engine", Backend::HybridEngine),
        ("hybrid-http-client", Backend::HybridHttpClient),
        ("vlm-auto-engine", Backend::VlmEngine),
        ("hybrid-auto-engine", Backend::HybridEngine),
    ] {
        assert_eq!(Backend::parse(name), Ok(backend));
    }
    assert_eq!(Backend::Pipeline.as_str(), "pipeline");
    assert_eq!(Backend::VlmEngine.as_str(), "vlm-engine");
    assert_eq!(Backend::VlmHttpClient.as_str(), "vlm-http-client");
    assert_eq!(Backend::HybridEngine.as_str(), "hybrid-engine");
    assert_eq!(Backend::HybridHttpClient.as_str(), "hybrid-http-client");
    assert!(Backend::parse("no").is_err());
    for (name, method) in [
        ("auto", ParseMethod::Auto),
        ("txt", ParseMethod::Txt),
        ("ocr", ParseMethod::Ocr),
    ] {
        assert_eq!(ParseMethod::parse(name), Ok(method));
    }
    assert_eq!(ParseMethod::Auto.as_str(), "auto");
    assert_eq!(ParseMethod::Txt.as_str(), "txt");
    assert_eq!(ParseMethod::Ocr.as_str(), "ocr");
    assert!(ParseMethod::parse("x").is_err());
    assert_eq!(Effort::parse("medium"), Ok(Effort::Medium));
    assert_eq!(Effort::parse("high"), Ok(Effort::High));
    assert_eq!(Effort::Medium.as_str(), "medium");
    assert_eq!(Effort::High.as_str(), "high");
    assert!(Effort::parse("low").is_err());
    assert_eq!(
        RemoteOptions::default(),
        RemoteOptions {
            lang: "ch".into(),
            backend: Backend::HybridEngine,
            method: ParseMethod::Auto,
            effort: Effort::Medium,
            formula: true,
            table: true,
            image_analysis: true,
            server_url: None,
            api_key: None,
            start: 0,
            end: None,
            client_side: false,
            max_input_bytes: crate::DocumentLimitPolicy::defaults().max_input_bytes,
            archive_limits: archive::ArchiveLimits::from_document_limits(
                crate::DocumentLimitPolicy::defaults(),
            ),
        }
    );
    let mut o = RemoteOptions {
        lang: "en".into(),
        server_url: Some(" ".into()),
        client_side: false,
        ..Default::default()
    };
    assert_eq!(normalize_api_url("https://api.test///"), "https://api.test");
    assert_eq!(
        request_form(&o),
        vec![
            ("lang_list", "en"),
            ("backend", "hybrid-engine"),
            ("effort", "medium"),
            ("parse_method", "auto"),
            ("formula_enable", "true"),
            ("table_enable", "true"),
            ("image_analysis", "true"),
            ("return_md", "true"),
            ("return_middle_json", "true"),
            ("return_model_output", "true"),
            ("return_content_list", "true"),
            ("return_images", "true"),
            ("response_format_zip", "true"),
            ("return_original_file", "true"),
            ("client_side_output_generation", "false"),
            ("start_page_id", "0"),
            ("end_page_id", "99999"),
            ("server_url", " ")
        ]
        .into_iter()
        .map(|(a, b)| (a.into(), b.into()))
        .collect::<Vec<_>>()
    );
    o.server_url = None;
    o.client_side = true;
    let true_form = request_form(&o);
    assert_eq!(
        true_form
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("lang_list", "en"),
            ("backend", "hybrid-engine"),
            ("effort", "medium"),
            ("parse_method", "auto"),
            ("formula_enable", "true"),
            ("table_enable", "true"),
            ("image_analysis", "true"),
            ("return_md", "false"),
            ("return_middle_json", "true"),
            ("return_model_output", "true"),
            ("return_content_list", "false"),
            ("return_images", "true"),
            ("response_format_zip", "true"),
            ("return_original_file", "true"),
            ("client_side_output_generation", "true"),
            ("start_page_id", "0"),
            ("end_page_id", "99999")
        ]
    );
    let health = validate_health("https://api.test", &json!({"status":"healthy","protocol_version":2,"max_concurrent_requests":2,"processing_window_size":0})).unwrap();
    assert_eq!(health.base_url, "https://api.test");
    assert_eq!(health.processing_window_size, 1);
    assert_eq!(validate_health("x", &json!({"status":"healthy","protocol_version":2,"max_concurrent_requests":2,"processing_window_size":-3})).unwrap().processing_window_size, 1);
    for bad in [
        json!({}),
        json!({"status":"healthy","protocol_version":true,"max_concurrent_requests":2,"processing_window_size":1}),
        json!({"status":"healthy","protocol_version":2,"max_concurrent_requests":0,"processing_window_size":1}),
        json!({"status":"healthy","protocol_version":2,"max_concurrent_requests":2,"processing_window_size":true}),
    ] {
        assert!(validate_health("x", &bad).is_err());
    }
}
