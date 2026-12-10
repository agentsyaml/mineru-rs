use bytes::Bytes;
use serde_json::{Value, json};

use crate::VlmResult;

use super::errors::protocol;

const TEMPERATURE_RETRY_STEP: f32 = 0.2;
const TEMPERATURE_RETRY_MAX: f32 = 1.0;
const MAX_TEMPERATURE_RETRIES: usize = 5;
// Retry-only sampling floors: widen restrictive values without inventing omitted fields or
// replacing server-specific unlimited top_k values (0 and negative values).
pub(super) const TEMPERATURE_RETRY_MIN_TOP_K: i64 = 40;
pub(super) const TEMPERATURE_RETRY_MIN_TOP_P: f64 = 0.9;
// This bounds only the repetition quality heuristic's UTF-8-safe prefix and scratch table;
// it does not change the response/HTTP byte cap. Repetition after this prefix may be missed.
pub(super) const MAX_REPEATED_FRAGMENT_SCAN_BYTES: usize = 16 * 1024;
const MIN_REPEATED_FRAGMENT_CHARS: usize = 8;
const REPEATED_FRAGMENT_COUNT: usize = 3;
const MIN_REPEATED_TOKEN_CHARS: usize = 8;
const REPEATED_TOKEN_COUNT: usize = 6;
const MIN_REPEATED_LINE_CHARS: usize = 8;
const REPEATED_LINE_COUNT: usize = 4;

/// Conservative quality guard for official buffered completions. Short text is
/// deliberately exempt: only whitespace, replacement characters, non-whitespace controls, or
/// repetitions crossing the documented thresholds fail.
pub(super) fn quality_failure(text: &str, stage: &str) -> Option<&'static str> {
    if stage != "layout" && text.trim().is_empty() {
        return Some("blank");
    }
    if text.contains('\u{FFFD}') {
        return Some("replacement-character");
    }
    if text
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
    {
        return Some("control-character");
    }
    if repeated_whole_fragment(text) || repeated_tokens(text) || repeated_lines(text) {
        return Some("repetition");
    }
    None
}

pub(super) fn repeated_whole_fragment(text: &str) -> bool {
    let trimmed = text.trim();
    let mut scan_len = trimmed.len().min(MAX_REPEATED_FRAGMENT_SCAN_BYTES);
    while !trimmed.is_char_boundary(scan_len) {
        scan_len -= 1;
    }
    let bytes = &trimmed.as_bytes()[..scan_len];
    if bytes.len() < MIN_REPEATED_FRAGMENT_CHARS * REPEATED_FRAGMENT_COUNT {
        return false;
    }
    let mut prefix = [0usize; MAX_REPEATED_FRAGMENT_SCAN_BYTES];
    for index in 1..bytes.len() {
        let mut length = prefix[index - 1];
        while length > 0 && bytes[index] != bytes[length] {
            length = prefix[length - 1];
        }
        if bytes[index] == bytes[length] {
            length += 1;
        }
        prefix[index] = length;
    }
    let period = bytes.len() - prefix[bytes.len() - 1];
    trimmed.is_char_boundary(period)
        && trimmed[..period].chars().count() >= MIN_REPEATED_FRAGMENT_CHARS
        && bytes.len() / period >= REPEATED_FRAGMENT_COUNT
}

pub(super) fn stage_warning(stage: Option<&'static str>, warning: String) -> String {
    match stage {
        Some(stage) => format!("stage={stage} {warning}"),
        None => warning,
    }
}

fn repeated_tokens(text: &str) -> bool {
    let mut previous = None;
    let mut run = 0;
    for token in text.split_whitespace() {
        let long_enough = token.chars().count() >= MIN_REPEATED_TOKEN_CHARS;
        if long_enough && previous == Some(token) {
            run += 1;
        } else {
            run = usize::from(long_enough);
        }
        if run >= REPEATED_TOKEN_COUNT {
            return true;
        }
        previous = long_enough.then_some(token);
    }
    false
}

fn repeated_lines(text: &str) -> bool {
    let mut previous = None;
    let mut run = 0;
    for line in text.lines() {
        let line = line.trim();
        let long_enough = line.chars().count() >= MIN_REPEATED_LINE_CHARS;
        if long_enough && previous == Some(line) {
            run += 1;
        } else {
            run = usize::from(long_enough);
        }
        if run >= REPEATED_LINE_COUNT {
            return true;
        }
        previous = long_enough.then_some(line);
    }
    false
}

pub(super) fn body_temperature(body: &Bytes) -> Option<f32> {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|body| body.get("temperature").and_then(Value::as_f64))
        .map(|temperature| temperature as f32)
        .filter(|temperature| temperature.is_finite())
}

pub(super) fn next_retry_temperature(base: f32, retries_used: usize) -> Option<f32> {
    if !(0.0..TEMPERATURE_RETRY_MAX).contains(&base) || retries_used >= MAX_TEMPERATURE_RETRIES {
        return None;
    }
    let current = (base + retries_used as f32 * TEMPERATURE_RETRY_STEP).min(TEMPERATURE_RETRY_MAX);
    if current >= TEMPERATURE_RETRY_MAX {
        return None;
    }
    let step = retries_used.saturating_add(1) as f32 * TEMPERATURE_RETRY_STEP;
    Some((base + step).min(TEMPERATURE_RETRY_MAX)).filter(|temperature| *temperature > current)
}

pub(super) fn replace_temperature(body: Bytes, temperature: f32) -> VlmResult<Bytes> {
    let mut value: Value = serde_json::from_slice(&body)
        .map_err(|_| protocol("chat", "request JSON serialization failed"))?;
    value["temperature"] = json!(temperature);
    widen_sampling_for_retry(&mut value);
    serde_json::to_vec(&value)
        .map(Bytes::from)
        .map_err(|_| protocol("chat", "request JSON serialization failed"))
}

fn widen_sampling_for_retry(body: &mut Value) {
    if let Some(top_k) = body.get("top_k").and_then(Value::as_i64)
        && top_k > 0
        && top_k < TEMPERATURE_RETRY_MIN_TOP_K
    {
        body["top_k"] = json!(TEMPERATURE_RETRY_MIN_TOP_K);
    }
    if let Some(top_p) = body.get("top_p").and_then(Value::as_f64)
        && top_p < TEMPERATURE_RETRY_MIN_TOP_P
    {
        body["top_p"] = json!(TEMPERATURE_RETRY_MIN_TOP_P);
    }
}
