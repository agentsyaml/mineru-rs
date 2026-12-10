use crate::{
    VlmError,
    vlm_http::response::{completion_text, strip_end},
};

#[test]
fn completion_text_degrades_malformed_replies_to_warnings_on_the_official_path() {
    let text = |value, allow| -> (String, Vec<String>) {
        let mut warnings = Vec::new();
        let text = completion_text(value, allow, "", &mut warnings, true).unwrap();
        (text, warnings)
    };
    // Error object: empty content, warning with the server message, no leak of crafted choices.
    let (out, warnings) = text(
        serde_json::json!({"error": {"message": "model overloaded"}}),
        false,
    );
    assert_eq!(out, "");
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("model overloaded"));
    // Missing choices.
    let (out, warnings) = text(serde_json::json!({"choices": []}), false);
    assert_eq!(out, "");
    assert!(warnings[0].contains("missing choices"));
    // Missing finish_reason keeps available content plus a warning with the token count.
    let (out, warnings) = text(
        serde_json::json!({"choices": [{"message": {"content": "x"}}], "usage": {"completion_tokens": 7}}),
        false,
    );
    assert_eq!(out, "x");
    assert!(warnings[0].contains("finish_reason"));
    assert!(warnings[0].contains("7"), "{}", warnings[0]);
    // Unexpected finish reason keeps the available (truncated) content.
    let (out, warnings) = text(
        serde_json::json!({"choices": [{"finish_reason": "content_filter", "message": {"content": "partial"}}]}),
        false,
    );
    assert_eq!(out, "partial");
    assert!(warnings[0].contains("content_filter"));
    // length without allow_truncated_content keeps the truncated content with a warning
    // naming the token count and the remedy...
    let (out, warnings) = text(
        serde_json::json!({"choices": [{"finish_reason": "length", "message": {"content": "cut"}}], "usage": {"completion_tokens": 1234}}),
        false,
    );
    assert_eq!(out, "cut");
    assert!(warnings[0].contains("length"));
    assert!(warnings[0].contains("1234"), "{}", warnings[0]);
    assert!(warnings[0].contains("max_tokens"), "{}", warnings[0]);
    // ...whereas the allowed length+allow_truncated_content case stays warning-free.
    let mut warnings = Vec::new();
    assert_eq!(
            completion_text(
                serde_json::json!({"choices": [{"finish_reason": "length", "message": {"content": "cut"}}]}),
                true,
                "",
                &mut warnings,
                true,
            )
            .unwrap(),
            "cut"
        );
    assert!(warnings.is_empty());
    // Non-string content: empty content plus a warning.
    let (out, warnings) = text(
        serde_json::json!({"choices": [{"finish_reason": "stop", "message": {"content": 7}}]}),
        false,
    );
    assert_eq!(out, "");
    assert!(warnings[0].contains("not a string"));
}

#[test]
fn completion_text_stays_strict_on_the_legacy_path() {
    let mut warnings = Vec::new();
    // Each malformed reply is a protocol error, never a silent empty string.
    for (value, expected) in [
        (
            serde_json::json!({"error": "boom"}),
            "error object in successful response",
        ),
        (serde_json::json!({"choices": []}), "missing choices"),
        (
            serde_json::json!({"choices": [{"message": {"content": "x"}}]}),
            "missing finish reason",
        ),
        (
            serde_json::json!({"choices": [{"finish_reason": "content_filter", "message": {"content": ""}}]}),
            "unexpected finish reason",
        ),
        (
            serde_json::json!({"choices": [{"finish_reason": "stop"}]}),
            "missing string content",
        ),
        (
            serde_json::json!({"choices": [{"finish_reason": "stop", "message": {"content": 7}}]}),
            "missing string content",
        ),
    ] {
        assert!(matches!(
            completion_text(value, false, "", &mut warnings, false),
            Err(VlmError::Protocol { operation: "chat", message }) if message == expected
        ));
    }
    assert!(warnings.is_empty());
    // Valid and null-content replies still return content as before.
    assert_eq!(
            completion_text(
                serde_json::json!({"choices": [{"finish_reason": "stop", "message": {"content": "ok"}}]}),
                false,
                "",
                &mut warnings,
                false,
            )
            .unwrap(),
            "ok"
        );
    assert_eq!(
            completion_text(
                serde_json::json!({"choices": [{"finish_reason": "stop", "message": {"content": null}}]}),
                false,
                "",
                &mut warnings,
                false,
            )
            .unwrap(),
            ""
        );
    assert!(warnings.is_empty());
}

#[test]
fn strip_end_only_uses_the_supplied_config_token() {
    assert_eq!(strip_end("value-END".into(), "-END"), "value");
    assert_eq!(
        strip_end("value<|im_end|>".into(), "-END"),
        "value<|im_end|>"
    );
    assert_eq!(strip_end("value".into(), ""), "value");
}
