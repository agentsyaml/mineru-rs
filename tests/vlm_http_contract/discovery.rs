use crate::support::{client, completion, serve};
use axum::{
    Json, Router,
    extract::{OriginalUri, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{any, get, post},
};
use mineru::{VlmError, VlmHeader, VlmHttpClient, VlmHttpConfig, VlmRequest};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use tokio::net::TcpListener;

#[derive(Clone)]
struct StateData {
    models: Arc<AtomicUsize>,
    requests: Arc<tokio::sync::Mutex<Vec<Value>>>,
}

async fn models(State(state): State<StateData>) -> Json<Value> {
    state.models.fetch_add(1, Ordering::Relaxed);
    Json(json!({"data":[{"id":"GPT-test"}]}))
}
async fn chat(State(state): State<StateData>, Json(request): Json<Value>) -> impl IntoResponse {
    state.requests.lock().await.push(request);
    (
        StatusCode::OK,
        Json(json!({"choices":[{"finish_reason":"stop","message":{"content":null}}]})),
    )
}

#[tokio::test]
async fn public_client_validates_model_and_handles_null_content() {
    let state = StateData {
        models: Arc::new(AtomicUsize::new(0)),
        requests: Arc::new(tokio::sync::Mutex::new(vec![])),
    };
    let app = Router::new()
        .route("/proxy/v1/models", get(models))
        .route("/proxy/v1/chat/completions", post(chat))
        .with_state(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = VlmHttpClient::connect(VlmHttpConfig {
        server_url: Some(format!("http://{address}/proxy/").parse().unwrap()),
        model_name: Some("GPT-test".into()),
        prompt: Some("default".into()),
        ..Default::default()
    })
    .await
    .unwrap();
    assert_eq!(state.models.load(Ordering::Relaxed), 1);
    assert_eq!(client.predict(VlmRequest::default()).await.unwrap(), "");
    let request = state.requests.lock().await.pop().unwrap();
    assert_eq!(request["messages"][1]["content"][0]["text"], "default");
    assert!(request.get("skip_special_tokens").is_none());
    assert!(request.get("top_k").is_none());
    assert!(request.get("repetition_penalty").is_none());
}

#[tokio::test]
async fn explicit_model_name_validation_respects_skip_flag() {
    let checks = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route(
        "/v1/models",
        get({
            let checks = checks.clone();
            move || {
                let checks = checks.clone();
                async move {
                    checks.fetch_add(1, Ordering::Relaxed);
                    Json(json!({"data":[{"id":"other"}]}))
                }
            }
        }),
    );
    let root = serve(app).await;
    let config = |skip_model_name_checking| VlmHttpConfig {
        server_url: Some(root.parse().unwrap()),
        model_name: Some("requested".into()),
        skip_model_name_checking,
        max_retries: 0,
        ..Default::default()
    };
    assert!(matches!(
        VlmHttpClient::connect(config(false)).await,
        Err(VlmError::InvalidConfig(_))
    ));
    assert_eq!(checks.load(Ordering::Relaxed), 1);
    VlmHttpClient::connect(config(true)).await.unwrap();
    assert_eq!(checks.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn discovery_trims_deduplicates_and_sorts_candidate_diagnostics() {
    let app = Router::new().route(
        "/v1/models",
        get(|| async {
            Json(json!({"data":[
                {"id":" zeta "},
                {"id":"alpha"},
                {"id":"zeta"},
                {"id":"  "}
            ]}))
        }),
    );
    let error = VlmHttpClient::connect(VlmHttpConfig {
        server_url: Some(serve(app).await.parse().unwrap()),
        model_name: None,
        max_retries: 0,
        ..Default::default()
    })
    .await
    .unwrap_err()
    .to_string();
    assert!(error.contains("alpha, zeta"));
}

#[tokio::test]
async fn routes_are_source_faithful_and_server_urls_are_safe() {
    let seen = Arc::new(tokio::sync::Mutex::new(Vec::new()));
    let app = Router::new().fallback(any({
        let seen = seen.clone();
        move |uri: OriginalUri| {
            let seen = seen.clone();
            async move {
                seen.lock().await.push(uri.0.path().to_owned());
                completion("ok")
            }
        }
    }));
    let root = serve(app).await;
    for (base, expected) in [
        (root.clone(), "/v1/chat/completions"),
        (format!("{root}/"), "/v1/chat/completions"),
        (format!("{root}/proxy"), "/proxy/v1/chat/completions"),
        (format!("{root}/proxy/"), "/proxy/v1/chat/completions"),
        (format!("{root}/v1/"), "/v1/chat/completions"),
    ] {
        assert_eq!(
            client(base)
                .await
                .predict(VlmRequest::default())
                .await
                .unwrap(),
            "ok"
        );
        assert_eq!(seen.lock().await.pop().unwrap(), expected);
    }
    for bad in [
        "http://user@localhost:1",
        "http://localhost:1/?query",
        "http://localhost:1/#fragment",
    ] {
        assert!(matches!(
            VlmHttpClient::connect(VlmHttpConfig {
                server_url: Some(bad.parse().unwrap()),
                ..Default::default()
            })
            .await,
            Err(VlmError::InvalidConfig(_))
        ));
    }
}

#[tokio::test]
async fn discovery_headers_and_auth_apply_to_models_and_chat() {
    let seen = Arc::new(tokio::sync::Mutex::new(Vec::<(String, HeaderMap)>::new()));
    let app = Router::new().fallback(any({
        let seen = seen.clone();
        move |uri: OriginalUri, headers: HeaderMap| {
            let seen = seen.clone();
            async move {
                seen.lock().await.push((uri.0.path().into(), headers));
                if uri.0.path().ends_with("models") {
                    Json(json!({"data":[{"id":"model"}]})).into_response()
                } else {
                    completion("ok").into_response()
                }
            }
        }
    }));
    let root = serve(app).await;
    let config = VlmHttpConfig {
        server_url: Some(root.parse().unwrap()),
        model_name: None,
        headers: vec![
            VlmHeader::new("X-Contract", "yes").unwrap(),
            VlmHeader::new("Authorization", "configured").unwrap(),
        ],
        max_retries: 0,
        ..Default::default()
    };
    let c = VlmHttpClient::connect(config).await.unwrap();
    c.predict(VlmRequest::default()).await.unwrap();
    {
        let seen = seen.lock().await;
        assert_eq!(seen.len(), 2);
        for (_, headers) in seen.iter() {
            assert_eq!(headers["x-contract"], "yes");
            assert_eq!(headers["authorization"], "configured");
        }
    }
    let skipped = client(format!("{root}/skip")).await;
    skipped.predict(VlmRequest::default()).await.unwrap();
    assert_eq!(
        seen.lock().await.len(),
        3,
        "explicit skip must avoid model discovery"
    );
}
