use crate::{TaskWorkLease, official_output::OfficialOutputStage};
use axum::{Json, Router, extract::State, routing::post};
use bytes::Bytes;
use lopdf::{Document, Object, Stream, dictionary};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tokio::sync::{Notify, Semaphore};

pub(super) use super::concurrency::{OfficialPageConcurrency, effective_page_concurrency};
pub(super) use super::deadline::RouteDeadline;
pub(super) use super::error::map;
pub(super) use super::plan::WindowPlanMode;
pub(super) use super::plan::{plan_window, retain_window, split_image_slot_caps};
pub(super) use super::render::{RenderRole, RenderTestInfo, WindowRenderTestHook};
pub(super) use super::render::{
    effective_render_workers, observe_route_render, render_with_timeout,
    scope_available_render_parallelism, scope_window_render_test_hook, window_render_test_hook,
};
pub(super) use super::staging::admitted_commit;

mod deadline;
mod degraded;
mod failure;
mod hooks;
mod planner;
mod prefetch;

fn route_pdf(pages: usize) -> Bytes {
    route_pdf_sized(&vec![(1.0, 1.0); pages])
}

fn route_pdf_sized(sizes: &[(f32, f32)]) -> Bytes {
    let mut pdf = Document::with_version("1.5");
    let tree = pdf.new_object_id();
    let ids: Vec<_> = (0..sizes.len()).map(|_| pdf.new_object_id()).collect();
    for (id, (width, height)) in ids.iter().zip(sizes) {
        let contents = pdf.add_object(Stream::new(dictionary! {}, Vec::new()));
        pdf.objects.insert(*id, Object::Dictionary(dictionary! {
            "Type" => "Page", "Parent" => tree,
            "MediaBox" => vec![0.into(), 0.into(), (*width).into(), (*height).into()], "Contents" => contents,
        }));
    }
    pdf.objects.insert(tree, Object::Dictionary(dictionary! {
        "Type" => "Pages", "Kids" => ids.into_iter().map(Object::Reference).collect::<Vec<_>>(), "Count" => sizes.len() as i64,
    }));
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    pdf.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    pdf.save_to(&mut bytes).unwrap();
    bytes.into()
}

async fn route_client(app: Router) -> crate::MinerUVlmClient {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    crate::MinerUVlmClient::connect(
        crate::VlmHttpConfig {
            server_url: Some(format!("http://{address}").parse().unwrap()),
            model_name: Some("mock".into()),
            skip_model_name_checking: true,
            max_retries: 0,
            max_concurrency: 2,
            ..Default::default()
        },
        crate::MinerUVlmConfig {
            layout_image_size: (8, 8),
            ..Default::default()
        },
    )
    .await
    .unwrap()
}

fn route_options() -> crate::OfficialPdfOptions {
    crate::OfficialPdfOptions {
        processing_window_size: 1,
        max_in_flight_image_bytes: 1024 * 1024,
        max_rendered_image_bytes: 1024 * 1024,
        max_raw_output_bytes: 1024 * 1024,
        max_encoded_document_bytes: 1024 * 1024,
        max_encoded_request_bytes: 1024 * 1024,
        max_encoded_batch_bytes: 1024 * 1024,
        ..Default::default()
    }
}

#[test]
fn native_input_and_pdf_failures_are_not_vlm_protocol_failures() {
    assert!(matches!(
        map(crate::Error::InvalidInput("bad input".into())),
        crate::VlmError::InvalidInput(_)
    ));
    assert!(matches!(
        map(crate::Error::Pdf("bad PDF".into())),
        crate::VlmError::Pdf(_)
    ));
}

fn render_test_hook(
    before: impl Fn(
        RenderTestInfo,
    ) -> std::pin::Pin<Box<dyn Future<Output = crate::VlmResult<()>> + Send>>
    + Send
    + Sync
    + 'static,
    after: impl Fn(RenderTestInfo, usize) + Send + Sync + 'static,
    on_drop: impl Fn(RenderTestInfo) + Send + Sync + 'static,
) -> Arc<WindowRenderTestHook> {
    Arc::new(WindowRenderTestHook {
        before: Arc::new(before),
        after: Arc::new(after),
        on_drop: Arc::new(on_drop),
    })
}
