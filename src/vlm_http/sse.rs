use serde_json::Value;

use crate::VlmResult;

use super::errors::{limit, protocol};

#[allow(clippy::too_many_arguments)] // parser state is deliberately local to the stream loop
pub(super) fn sse_line(
    line: &[u8],
    event: &mut Vec<u8>,
    tx: &std::sync::mpsc::Sender<VlmResult<String>>,
    total: &mut usize,
    cap: usize,
    done: &mut bool,
    terminal: &mut bool,
    allow_truncated: bool,
) -> VlmResult<()> {
    if line.is_empty() {
        return sse_event(event, tx, total, cap, done, terminal, allow_truncated);
    }
    if let Some(d) = line.strip_prefix(b"data:") {
        if !event.is_empty() {
            event.push(b'\n')
        }
        event.extend_from_slice(d.strip_prefix(b" ").unwrap_or(d));
    }
    Ok(())
}
pub(super) fn sse_event(
    event: &mut Vec<u8>,
    tx: &std::sync::mpsc::Sender<VlmResult<String>>,
    total: &mut usize,
    cap: usize,
    done: &mut bool,
    terminal: &mut bool,
    allow_truncated: bool,
) -> VlmResult<()> {
    if event.is_empty() {
        return Ok(());
    }
    let data = std::str::from_utf8(event).map_err(|_| protocol("stream", "invalid SSE UTF-8"))?;
    if data == "[DONE]" {
        if !*terminal {
            return Err(protocol("stream", "[DONE] before terminal completion"));
        }
        event.clear();
        *done = true;
        return Ok(());
    }
    if *terminal {
        return Err(protocol("stream", "data after terminal completion"));
    }
    let v: Value =
        serde_json::from_str(data).map_err(|_| protocol("stream", "invalid SSE JSON"))?;
    if v.get("error").is_some() || v.get("object").and_then(Value::as_str) == Some("error") {
        return Err(protocol("stream", "error object in successful response"));
    }
    let choice = v
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(Value::as_object)
        .ok_or_else(|| protocol("stream", "missing choices"))?;
    if let Some(reason) = choice
        .get("finish_reason")
        .filter(|reason| !reason.is_null())
    {
        let reason = reason
            .as_str()
            .ok_or_else(|| protocol("stream", "invalid finish reason"))?;
        if reason != "stop" && !(reason == "length" && allow_truncated) {
            return Err(protocol("stream", "unexpected finish reason"));
        }
        *terminal = true;
    }
    if let Some(s) = choice
        .get("delta")
        .and_then(|delta| delta.get("content"))
        .and_then(Value::as_str)
    {
        *total += s.len();
        if *total > cap {
            return Err(limit("completion", cap, *total));
        }
        let _ = tx.send(Ok(s.into()));
    }
    event.clear();
    Ok(())
}
