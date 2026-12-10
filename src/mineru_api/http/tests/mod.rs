use super::super::archive::ArchiveLimits;
use super::super::*;
use super::*;
use axum::{
    Json, Router,
    body::Body,
    extract::Path as AxumPath,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect},
    routing::{get, post},
};
use bytes::Bytes;
use futures_util::{StreamExt, stream};
use reqwest::Client;
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

mod download;
mod health;
mod poll;
mod redirect;
mod submit;
mod upload;
mod urls;

async fn server(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(axum::serve(listener, app).into_future());
    format!("http://{address}")
}
async fn submit_json(mut body: Value) -> Result<SubmitResponse, String> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    for (name, path) in [("status_url", "/status"), ("result_url", "/result")] {
        if body
            .get(name)
            .and_then(Value::as_str)
            .is_some_and(|v| !v.is_empty())
        {
            body[name] = json!(format!("{base}{path}"));
        }
    }
    tokio::spawn(
        axum::serve(
            listener,
            Router::new().route(
                "/tasks",
                post(move || {
                    let body = body.clone();
                    async move { (StatusCode::ACCEPTED, Json(body)) }
                }),
            ),
        )
        .into_future(),
    );
    MineruApiClient::new(&base)
        .unwrap()
        .submit(&RemoteOptions::default(), &[])
        .await
}
fn download_env(seconds: f64) -> RemoteEnv {
    RemoteEnv {
        max_concurrent_requests: 1,
        result_timeout_seconds: 1.,
        download_timeout_seconds: seconds,
    }
}
