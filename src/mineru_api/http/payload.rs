use super::super::SubmitResponse;
use crate::error::sanitize_vlm_error_bytes;
use serde_json::Value;

pub const DIAG_BODY_CAP: usize = 64 * 1024;
pub fn checked_body_len(body_len: usize, chunk_len: usize) -> Result<usize, String> {
    body_len
        .checked_add(chunk_len)
        .ok_or_else(|| "response body exceeds limit".into())
}
pub fn safe_json(value: &Value) -> String {
    sanitize_vlm_error_bytes(value.to_string().as_bytes(), DIAG_BODY_CAP)
}
pub fn submit_response(value: &Value) -> Result<SubmitResponse, String> {
    let string = |name: &str| {
        value
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("invalid submission payload: missing {name}"))
    };
    Ok(SubmitResponse {
        task_id: string("task_id")?,
        status_url: string("status_url")?,
        result_url: string("result_url")?,
        file_names: value
            .get("file_names")
            .and_then(Value::as_array)
            .filter(|v| v.iter().all(Value::is_string))
            .map(|v| {
                v.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        queued_ahead: value.get("queued_ahead").and_then(Value::as_i64),
    })
}
