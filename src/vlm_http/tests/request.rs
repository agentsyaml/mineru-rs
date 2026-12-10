use crate::{SamplingParams, VlmHttpConfig, vlm_http::request::build_body};

#[test]
fn shared_body_builder_keeps_official_and_public_protocol_fields_aligned() {
    let body = build_body(
        &VlmHttpConfig {
            sampling_params: Some(SamplingParams {
                top_k: Some(2),
                max_new_tokens: Some(7),
                ..Default::default()
            }),
            ..Default::default()
        },
        "model",
        Some("prompt".into()),
        None,
        Some(3),
        false,
        vec![],
    );
    assert_eq!(body["messages"][1]["content"][0]["text"], "prompt");
    assert_eq!(body["skip_special_tokens"], false);
    assert_eq!(body["top_k"], 2);
    assert_eq!(body["max_tokens"], 7);
    assert_eq!(body["priority"], 3);
}

#[test]
fn shared_body_builder_omits_vllm_only_fields_for_gpt_models() {
    // OpenAI-compatible endpoints reject unknown fields, so a gpt-prefixed model name
    // must not receive skip_special_tokens/top_k/repetition_penalty. The max_tokens
    // duplication is intentional: it covers both vLLM and OpenAI field namings.
    let body = build_body(
        &VlmHttpConfig {
            sampling_params: Some(SamplingParams {
                top_k: Some(2),
                repetition_penalty: Some(1.1),
                max_new_tokens: Some(7),
                ..Default::default()
            }),
            ..Default::default()
        },
        "gpt-4o-mini",
        Some("prompt".into()),
        None,
        None,
        false,
        vec![],
    );
    assert!(body.get("skip_special_tokens").is_none());
    assert!(body.get("top_k").is_none());
    assert!(body.get("repetition_penalty").is_none());
    assert_eq!(body["max_tokens"], 7);
    assert_eq!(body["max_completion_tokens"], 7);
}
