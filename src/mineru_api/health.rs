use serde_json::Value;

pub(crate) fn normalize_api_url(url: &str) -> String {
    url.trim_end_matches('/').into()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ServerHealth {
    pub(crate) base_url: String,
    pub(crate) max_concurrent_requests: usize,
    pub(crate) processing_window_size: usize,
}
pub(crate) fn validate_health(base_url: &str, value: &Value) -> Result<ServerHealth, String> {
    let object = value
        .as_object()
        .ok_or("health payload must be an object")?;
    if object.get("status").and_then(Value::as_str) != Some("healthy") {
        return Err("server is not healthy".into());
    }
    let integer = |name: &str| {
        object
            .get(name)
            .and_then(Value::as_i64)
            .ok_or_else(|| format!("health {name} must be an integer"))
    };
    if integer("protocol_version")? != 2 {
        return Err("unsupported protocol version".into());
    }
    let max = integer("max_concurrent_requests")?;
    if max <= 0 {
        return Err("health max_concurrent_requests must be positive".into());
    }
    let processing_window_size = usize::try_from(integer("processing_window_size")?.max(1))
        .map_err(|_| "health processing_window_size is too large")?;
    Ok(ServerHealth {
        base_url: base_url.into(),
        max_concurrent_requests: usize::try_from(max)
            .map_err(|_| "health max_concurrent_requests is too large")?,
        processing_window_size,
    })
}
