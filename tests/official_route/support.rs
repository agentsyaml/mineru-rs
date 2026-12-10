use axum::{Json, Router, extract::DefaultBodyLimit, routing::post};
use bytes::Bytes;
use lopdf::{Document, Object, Stream, dictionary};
use mineru::{MinerUVlmClient, MinerUVlmConfig, OfficialPdfOptions, VlmHttpConfig};
use serde_json::{Value, json};
use tokio::sync::oneshot;

pub(crate) fn tiny_pdf(pages: usize) -> Bytes {
    let mut pdf = Document::with_version("1.5");
    let page_tree = pdf.new_object_id();
    let page_ids: Vec<_> = (0..pages).map(|_| pdf.new_object_id()).collect();
    for page in &page_ids {
        let contents = pdf.add_object(Stream::new(dictionary! {}, Vec::new()));
        pdf.objects.insert(
            *page,
            Object::Dictionary(dictionary! {
                "Type" => "Page", "Parent" => page_tree,
                "MediaBox" => vec![0.into(), 0.into(), 1.into(), 1.into()],
                "Contents" => contents,
            }),
        );
    }
    pdf.objects.insert(page_tree, Object::Dictionary(dictionary! {
        "Type" => "Pages", "Kids" => page_ids.into_iter().map(Object::Reference).collect::<Vec<_>>(), "Count" => pages as i64,
    }));
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => page_tree });
    pdf.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    pdf.save_to(&mut bytes).unwrap();
    Bytes::from(bytes)
}

pub(crate) async fn configured_client(app: Router, max_concurrency: usize) -> MinerUVlmClient {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    MinerUVlmClient::connect(
        VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            max_concurrency,
            ..Default::default()
        },
        MinerUVlmConfig {
            layout_image_size: (8, 8),
            ..Default::default()
        },
    )
    .await
    .unwrap()
}

pub(crate) async fn configured_temperature_retry_client(app: Router) -> MinerUVlmClient {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    MinerUVlmClient::connect_with_temperature_retry(
        VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            max_concurrency: 2,
            ..Default::default()
        },
        MinerUVlmConfig {
            layout_image_size: (8, 8),
            ..Default::default()
        },
        true,
    )
    .await
    .unwrap()
}

pub(crate) fn route_options(window: usize) -> OfficialPdfOptions {
    OfficialPdfOptions {
        processing_window_size: window,
        max_in_flight_image_bytes: 1024 * 1024,
        max_rendered_image_bytes: 1024 * 1024,
        max_raw_output_bytes: 1024 * 1024,
        max_encoded_document_bytes: 1024 * 1024,
        max_encoded_request_bytes: 1024 * 1024,
        max_encoded_batch_bytes: 1024 * 1024,
        ..Default::default()
    }
}

pub(crate) fn empty_completion() -> Json<Value> {
    Json(json!({"choices":[{"finish_reason":"stop","message":{"content":""}}]}))
}

pub(crate) async fn client() -> MinerUVlmClient {
    let app = Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            Json(json!({"choices":[{"finish_reason":"stop","message":{"content":""}}]}))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    MinerUVlmClient::connect(
        VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 3, // production default; retries absorb transient Windows connection resets
            ..Default::default()
        },
        MinerUVlmConfig::default(),
    )
    .await
    .unwrap()
}

pub(crate) async fn client_with_reply(reply: String) -> MinerUVlmClient {
    let app = Router::new().route(
        "/v1/chat/completions",
        post(move || {
            let reply = reply.clone();
            async move {
                Json(json!({"choices":[{"finish_reason":"stop","message":{"content":reply}}]}))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    MinerUVlmClient::connect(
        VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 3, // production default; retries absorb transient Windows connection resets
            ..Default::default()
        },
        MinerUVlmConfig::default(),
    )
    .await
    .unwrap()
}

pub(crate) async fn production_client() -> (
    MinerUVlmClient,
    oneshot::Sender<()>,
    tokio::task::JoinHandle<()>,
) {
    let app = Router::new()
        .route(
            "/v1/chat/completions",
            post(|_: Bytes| async { empty_completion() }),
        )
        .layer(DefaultBodyLimit::disable());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel();
    let server = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = stopped.await;
            })
            .await
            .unwrap();
    });
    let client = MinerUVlmClient::connect(
        VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            api_key: None,
            skip_model_name_checking: true,
            max_retries: 3, // production default; retries absorb transient Windows connection resets
            max_concurrency: 8,
            ..Default::default()
        },
        MinerUVlmConfig::default(),
    )
    .await
    .unwrap();
    (client, stop, server)
}

pub(crate) fn malformed_local_contents() -> Bytes {
    let mut document = Document::load_mem(include_bytes!("../fixtures/pdf/minimal.pdf")).unwrap();
    let page = *document.get_pages().get(&1).unwrap();
    document
        .get_object_mut(page)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set("Contents", Object::Integer(1));
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    Bytes::from(bytes)
}

/// A PDF whose pages have per-page MediaBox sizes, so a page can exceed one RGB half-slot while
/// staying under the full in-flight image cap.
pub(crate) fn sized_pdf(sizes: &[(f32, f32)]) -> Bytes {
    let mut pdf = Document::with_version("1.5");
    let page_tree = pdf.new_object_id();
    let page_ids: Vec<_> = (0..sizes.len()).map(|_| pdf.new_object_id()).collect();
    for (page, (width, height)) in page_ids.iter().zip(sizes) {
        let contents = pdf.add_object(Stream::new(dictionary! {}, Vec::new()));
        pdf.objects.insert(
            *page,
            Object::Dictionary(dictionary! {
                "Type" => "Page", "Parent" => page_tree,
                "MediaBox" => vec![0.into(), 0.into(), (*width).into(), (*height).into()],
                "Contents" => contents,
            }),
        );
    }
    pdf.objects.insert(page_tree, Object::Dictionary(dictionary! {
        "Type" => "Pages", "Kids" => page_ids.into_iter().map(Object::Reference).collect::<Vec<_>>(), "Count" => sizes.len() as i64,
    }));
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => page_tree });
    pdf.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    pdf.save_to(&mut bytes).unwrap();
    Bytes::from(bytes)
}

pub(crate) fn published_page_indexes(
    manifest: &mineru::OfficialOutputManifest,
    stem: &str,
) -> Vec<u64> {
    let middle: Value = serde_json::from_slice(
        &std::fs::read(manifest.vlm_dir.join(format!("{stem}_middle.json"))).unwrap(),
    )
    .unwrap();
    middle["pdf_info"]
        .as_array()
        .unwrap()
        .iter()
        .map(|page| page["page_idx"].as_u64().unwrap())
        .collect()
}
