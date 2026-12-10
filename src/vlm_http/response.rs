use serde_json::Value;

use crate::VlmResult;

use super::errors::protocol;

pub(super) fn completion_text(
    mut response: Value,
    allow_truncated_content: bool,
    end_token: &str,
    warnings: &mut Vec<String>,
    degrade: bool,
) -> VlmResult<String> {
    // `degrade` is true only on the official budgeted path (which has a warning sink). The
    // legacy predict/complete path stays strict so a malformed reply surfaces as a protocol
    // error instead of a silently empty string.
    if response.get("error").is_some()
        || response.get("object").and_then(Value::as_str) == Some("error")
    {
        let server_message = response
            .get("error")
            .and_then(|error| error.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("no error message");
        if degrade {
            warnings.push(format!(
                "VLM returned an error object in a successful chat response: {server_message}"
            ));
            return Ok(String::new());
        }
        return Err(protocol("chat", "error object in successful response"));
    }
    // Number of tokens the model generated (from the response `usage` block),
    // surfaced in warnings when a reply is malformed or truncated.
    let generated_tokens = completion_tokens(&response);
    let Some(choice) = response
        .get_mut("choices")
        .and_then(Value::as_array_mut)
        .and_then(|choices| choices.first_mut())
    else {
        if degrade {
            warnings.push("VLM chat response is missing choices".into());
            return Ok(String::new());
        }
        return Err(protocol("chat", "missing choices"));
    };
    match choice.get("finish_reason").and_then(Value::as_str) {
        Some("stop") => {}
        Some(finish) if finish == "length" && allow_truncated_content => {}
        Some(finish) => {
            if degrade {
                warnings.push(format!(
                    "VLM chat finish reason is unexpected: {finish} (generated {generated_tokens} tokens); \
                     a length-limited reply is truncated: raise the server max_tokens or check the model for repetitive output"
                ));
            } else {
                return Err(protocol("chat", "unexpected finish reason"));
            }
        }
        None => {
            if degrade {
                warnings.push(format!(
                    "VLM chat response is missing finish_reason (generated {generated_tokens} tokens); \
                     the server did not return a standard OpenAI chat completion"
                ));
            } else {
                return Err(protocol("chat", "missing finish reason"));
            }
        }
    }
    let Some(content) = choice
        .get_mut("message")
        .and_then(|message| message.get_mut("content"))
    else {
        if degrade {
            warnings.push(format!(
                "VLM chat response has no content (generated {generated_tokens} tokens)"
            ));
            return Ok(String::new());
        }
        return Err(protocol("chat", "missing string content"));
    };
    match std::mem::replace(content, Value::Null) {
        Value::String(text) => Ok(strip_end(text, end_token)),
        Value::Null => {
            if degrade {
                warnings.push(format!(
                    "VLM chat response content is empty (generated {generated_tokens} tokens)"
                ));
            }
            Ok(String::new())
        }
        _ => {
            if degrade {
                warnings.push(format!(
                    "VLM chat response content is not a string (generated {generated_tokens} tokens)"
                ));
                Ok(String::new())
            } else {
                Err(protocol("chat", "missing string content"))
            }
        }
    }
}
/// Extracts the number of generated tokens from an OpenAI chat completion
/// response's `usage` block, for surfacing in truncation warnings.
fn completion_tokens(response: &Value) -> u64 {
    response
        .get("usage")
        .and_then(|usage| usage.get("completion_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0)
}
pub(super) fn strip_end(mut text: String, token: &str) -> String {
    if !token.is_empty() && text.ends_with(token) {
        text.truncate(text.len() - token.len());
    }
    text
}
