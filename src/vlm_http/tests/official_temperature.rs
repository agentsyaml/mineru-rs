use std::time::Duration;

use bytes::Bytes;
use serde_json::Value;

use crate::{
    SamplingParams, VlmRequest,
    vlm_http::quality::{
        TEMPERATURE_RETRY_MIN_TOP_K, TEMPERATURE_RETRY_MIN_TOP_P, replace_temperature,
    },
};

use super::{
    official_reply, official_request, official_request_with_sampling, official_sequence_client,
    official_test_client,
};

#[tokio::test]
async fn official_budgeted_surfaces_collected_warnings() {
    let body =
        r#"{"choices":[{"finish_reason":"content_filter","message":{"content":"partial"}}]}"#
            .to_string();
    let client = official_test_client(body, 1024).await;
    let (text, _raw, warnings) = client
        .predict_official_budgeted(
            VlmRequest::default(),
            client.config.max_response_bytes,
            None,
            tokio::time::Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap();
    assert_eq!(text, "partial");
    assert!(warnings.iter().any(|w| w.contains("content_filter")));
}

#[tokio::test]
async fn official_temperature_retry_is_opt_in_and_keeps_the_first_body() {
    let (client, requests) = official_sequence_client(vec![official_reply("usable")], false).await;
    let (text, _, warnings) = client
        .predict_official_budgeted(
            official_request(0.0),
            1024,
            None,
            tokio::time::Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap();
    assert_eq!(text, "usable");
    assert!(warnings.is_empty());
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["temperature"], 0.0);
}

#[tokio::test]
async fn official_temperature_retry_widens_sampling_only_on_retry() {
    let (client, requests) =
        official_sequence_client(vec![official_reply(""), official_reply("usable")], true).await;
    client
        .predict_official_budgeted(
            official_request(0.0),
            1024,
            None,
            tokio::time::Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap();
    {
        let requests = requests.lock().unwrap();
        assert_eq!(requests[0]["top_k"], 1);
        assert!((requests[0]["top_p"].as_f64().unwrap() - 0.01).abs() < 0.000_001);
        assert_eq!(requests[1]["top_k"], TEMPERATURE_RETRY_MIN_TOP_K);
        assert!(
            (requests[1]["top_p"].as_f64().unwrap() - TEMPERATURE_RETRY_MIN_TOP_P).abs()
                < 0.000_001
        );
    }

    let (client, requests) =
        official_sequence_client(vec![official_reply(""), official_reply("usable")], true).await;
    client
        .predict_official_budgeted(
            official_request_with_sampling(SamplingParams {
                temperature: Some(0.0),
                top_p: Some(0.95),
                top_k: Some(80),
                ..Default::default()
            }),
            1024,
            None,
            tokio::time::Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap();
    let requests = requests.lock().unwrap();
    assert_eq!(requests[0]["top_k"], 80);
    assert_eq!(requests[1]["top_k"], 80);
    assert!((requests[0]["top_p"].as_f64().unwrap() - 0.95).abs() < 0.000_001);
    assert!((requests[1]["top_p"].as_f64().unwrap() - 0.95).abs() < 0.000_001);
}

#[test]
fn temperature_retry_does_not_add_unlimited_sampling_fields() {
    let missing = replace_temperature(
        Bytes::from_static(br#"{"temperature":0.0,"messages":[]}"#),
        0.2,
    )
    .unwrap();
    let missing: Value = serde_json::from_slice(&missing).unwrap();
    assert!(missing.get("top_k").is_none());
    assert!(missing.get("top_p").is_none());

    let unlimited =
        replace_temperature(Bytes::from_static(br#"{"temperature":0.0,"top_k":0}"#), 0.2).unwrap();
    let unlimited: Value = serde_json::from_slice(&unlimited).unwrap();
    assert_eq!(unlimited["top_k"], 0);
    assert!(unlimited.get("top_p").is_none());
}

#[tokio::test]
async fn official_layout_blank_response_is_accepted_without_a_temperature_retry() {
    let (client, requests) = official_sequence_client(vec![official_reply("")], true).await;
    let (text, _, warnings) = client
        .predict_official_budgeted_with_stage(
            official_request(0.0),
            1024,
            None,
            tokio::time::Instant::now() + Duration::from_secs(2),
            "layout",
        )
        .await
        .unwrap();
    assert_eq!(text, "");
    assert!(warnings.is_empty());
    assert_eq!(requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn official_semantic_blank_response_still_retries_when_enabled() {
    let (client, requests) =
        official_sequence_client(vec![official_reply(""), official_reply("usable")], true).await;
    let (text, _, warnings) = client
        .predict_official_budgeted_with_stage(
            official_request(0.0),
            1024,
            None,
            tokio::time::Instant::now() + Duration::from_secs(2),
            "semantic",
        )
        .await
        .unwrap();
    assert_eq!(text, "usable");
    assert_eq!(requests.lock().unwrap().len(), 2);
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("stage=semantic"))
    );
}
