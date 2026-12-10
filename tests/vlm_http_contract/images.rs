use crate::support::{client, completion, serve};
use axum::{
    Router,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use mineru::{VlmError, VlmHttpClient, VlmHttpConfig, VlmImageInput, VlmRequest};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[tokio::test]
async fn image_inputs_are_rejected_before_transport() {
    let client = VlmHttpClient::connect(VlmHttpConfig {
        server_url: Some("http://127.0.0.1:9".parse().unwrap()),
        model_name: Some("x".into()),
        skip_model_name_checking: true,
        max_image_bytes: 3,
        ..Default::default()
    })
    .await
    .unwrap();
    let request = VlmRequest {
        images: vec![VlmImageInput::Base64 {
            data: "QUJDRA==".into(),
            media_type: None,
        }],
        ..Default::default()
    };
    assert!(matches!(
        client.predict(request).await,
        Err(VlmError::LimitExceeded { .. })
    ));
    let request = VlmRequest {
        images: vec![VlmImageInput::RemoteUrl(
            "http://127.0.0.1/x".parse().unwrap(),
        )],
        ..Default::default()
    };
    assert!(matches!(
        client.predict(request).await,
        Err(VlmError::InvalidImageInput(_))
    ));
}

#[tokio::test]
async fn image_admission_limits_mime_and_remote_policy_precede_transport() {
    let c = VlmHttpClient::connect(VlmHttpConfig {
        server_url: Some("http://127.0.0.1:9".parse().unwrap()),
        model_name: Some("x".into()),
        skip_model_name_checking: true,
        max_image_bytes: 3,
        ..Default::default()
    })
    .await
    .unwrap();
    for image in [
        VlmImageInput::Base64 {
            data: "QUJDRA==".into(),
            media_type: None,
        },
        VlmImageInput::DataUrl("data:image/png;base64,QUJDRA==".into()),
    ] {
        assert!(matches!(
            c.predict(VlmRequest {
                images: vec![image],
                ..Default::default()
            })
            .await,
            Err(VlmError::LimitExceeded { .. })
        ));
    }
    let path = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(path.path(), b"four").unwrap();
    assert!(matches!(
        c.predict(VlmRequest {
            images: vec![VlmImageInput::Path(path.path().into())],
            ..Default::default()
        })
        .await,
        Err(VlmError::LimitExceeded { .. })
    ));
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL9VQAAAABJRU5ErkJggg==";
    let normal = client("http://127.0.0.1:9".into()).await;
    assert!(matches!(
        normal
            .predict(VlmRequest {
                images: vec![VlmImageInput::Base64 {
                    data: png.into(),
                    media_type: Some("image/jpeg".into())
                }],
                ..Default::default()
            })
            .await,
        Err(VlmError::InvalidImageInput(_))
    ));
    for url in ["http://127.0.0.1/x", "http://192.0.2.1/x"] {
        assert!(matches!(
            normal
                .predict(VlmRequest {
                    images: vec![VlmImageInput::RemoteUrl(url.parse().unwrap())],
                    ..Default::default()
                })
                .await,
            Err(VlmError::InvalidImageInput(_))
        ));
    }
}

#[tokio::test]
async fn remote_images_allow_private_cap_bytes_and_revalidate_redirects() {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0\x90wS\xde\0\0\0\x0cIDAT\x08\x99c\xf8\xcf\xc0\0\0\x03\x01\x01\0\x18\xdd\x8d\xb1\0\0\0\0IEND\xaeB`\x82";
    let image_hits = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route("/v1/chat/completions", post(|| async { completion("ok") }))
        .route(
            "/image",
            get({
                let image_hits = image_hits.clone();
                move || {
                    let image_hits = image_hits.clone();
                    async move {
                        image_hits.fetch_add(1, Ordering::Relaxed);
                        ([("content-type", "image/png")], PNG).into_response()
                    }
                }
            }),
        )
        .route(
            "/redirect",
            get(|| async { (StatusCode::FOUND, [("location", "/image")]) }),
        )
        .route("/large", get(|| async { vec![0_u8; 128] }));
    let root = serve(app).await;
    let make = |max_image_bytes| VlmHttpConfig {
        server_url: Some(root.parse().unwrap()),
        model_name: Some("x".into()),
        skip_model_name_checking: true,
        allow_remote_images: true,
        allow_private_remote_images: true,
        max_image_bytes,
        max_retries: 0,
        ..Default::default()
    };
    let c = VlmHttpClient::connect(make(1024)).await.unwrap();
    c.predict(VlmRequest {
        images: vec![VlmImageInput::RemoteUrl(
            format!("{root}/redirect").parse().unwrap(),
        )],
        ..Default::default()
    })
    .await
    .unwrap();
    assert_eq!(image_hits.load(Ordering::Relaxed), 1);
    let capped = VlmHttpClient::connect(make(3)).await.unwrap();
    assert!(matches!(
        capped
            .predict(VlmRequest {
                images: vec![VlmImageInput::RemoteUrl(
                    format!("{root}/large").parse().unwrap()
                )],
                ..Default::default()
            })
            .await,
        Err(VlmError::LimitExceeded {
            resource: "image bytes",
            ..
        })
    ));
    let no_hops = VlmHttpClient::connect(VlmHttpConfig {
        max_redirects: 0,
        ..make(1024)
    })
    .await
    .unwrap();
    assert!(matches!(
        no_hops
            .predict(VlmRequest {
                images: vec![VlmImageInput::RemoteUrl(
                    format!("{root}/redirect").parse().unwrap()
                )],
                ..Default::default()
            })
            .await,
        Err(VlmError::Redirect(_))
    ));
}
