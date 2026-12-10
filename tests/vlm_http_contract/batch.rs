use crate::support::{completion, serve};
use axum::{Json, Router, http::StatusCode, response::IntoResponse, routing::post};
use futures_util::StreamExt;
use mineru::{VlmHttpClient, VlmHttpConfig, VlmRequest};
use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[tokio::test]
async fn batches_preserve_order_and_fail_fast() {
    let hits = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route(
        "/v1/chat/completions",
        post({
            let hits = hits.clone();
            move |Json(v): Json<Value>| {
                let hits = hits.clone();
                async move {
                    hits.fetch_add(1, Ordering::Relaxed);
                    let text = v["messages"][1]["content"]
                        .as_array()
                        .unwrap()
                        .last()
                        .unwrap()["text"]
                        .as_str()
                        .unwrap();
                    if text == "bad" {
                        (StatusCode::BAD_REQUEST, "bad").into_response()
                    } else {
                        completion(text).into_response()
                    }
                }
            }
        }),
    );
    let c = VlmHttpClient::connect(VlmHttpConfig {
        server_url: Some(serve(app).await.parse().unwrap()),
        model_name: Some("x".into()),
        skip_model_name_checking: true,
        max_concurrency: 1,
        max_retries: 0,
        ..Default::default()
    })
    .await
    .unwrap();
    let requests = |texts: &[&str]| {
        texts
            .iter()
            .map(|x| VlmRequest {
                prompt: Some((*x).into()),
                ..Default::default()
            })
            .collect()
    };
    assert_eq!(
        c.batch_predict(requests(&["one", "two"])).await.unwrap(),
        ["one", "two"]
    );
    let mut completed = c
        .aio_batch_predict_as_iter(requests(&["three", "four"]), None)
        .await
        .unwrap();
    assert_eq!(completed.next().await.unwrap().unwrap().0, 0);
    assert_eq!(completed.next().await.unwrap().unwrap().0, 1);
    let mut failed = c
        .aio_batch_predict_as_iter(requests(&["bad", "later"]), None)
        .await
        .unwrap();
    assert!(failed.next().await.unwrap().is_err());
    assert!(failed.next().await.is_none());
    assert_eq!(c.batch_predict(vec![]).await.unwrap(), Vec::<String>::new());
}

#[tokio::test]
async fn batch_iterator_is_as_completed_bounded_and_fail_fast() {
    let active = Arc::new(AtomicUsize::new(0));
    let maximum = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route(
        "/v1/chat/completions",
        post({
            let active = active.clone();
            let maximum = maximum.clone();
            move |Json(v): Json<Value>| {
                let active = active.clone();
                let maximum = maximum.clone();
                async move {
                    let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                    maximum.fetch_max(now, Ordering::SeqCst);
                    let text = v["messages"][1]["content"]
                        .as_array()
                        .unwrap()
                        .last()
                        .unwrap()["text"]
                        .as_str()
                        .unwrap()
                        .to_owned();
                    if text == "slow" {
                        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                    }
                    active.fetch_sub(1, Ordering::SeqCst);
                    if text == "bad" {
                        (StatusCode::BAD_REQUEST, "bad").into_response()
                    } else {
                        completion(text).into_response()
                    }
                }
            }
        }),
    );
    let c = VlmHttpClient::connect(VlmHttpConfig {
        server_url: Some(serve(app).await.parse().unwrap()),
        model_name: Some("x".into()),
        skip_model_name_checking: true,
        max_concurrency: 2,
        max_retries: 0,
        ..Default::default()
    })
    .await
    .unwrap();
    let request = |prompt: &str| VlmRequest {
        prompt: Some(prompt.into()),
        ..Default::default()
    };
    let mut stream = c
        .aio_batch_predict_as_iter(
            vec![request("slow"), request("fast"), request("third")],
            None,
        )
        .await
        .unwrap();
    assert_eq!(stream.next().await.unwrap().unwrap().0, 1);
    assert_eq!(stream.next().await.unwrap().unwrap().0, 2);
    assert_eq!(stream.next().await.unwrap().unwrap().0, 0);
    assert!(maximum.load(Ordering::SeqCst) <= 2);
    let mut failed = c
        .aio_batch_predict_as_iter(vec![request("bad"), request("later")], None)
        .await
        .unwrap();
    match failed.next().await.unwrap() {
        Err(_) => {}
        Ok((1, text)) => {
            assert_eq!(text, "later");
            assert!(failed.next().await.unwrap().is_err());
        }
        Ok((index, _)) => panic!("unexpected successful index {index}"),
    }
    assert!(failed.next().await.is_none());
}
