use serde_json::{Value, json};
use std::process::Command;

#[cfg(unix)]
pub(crate) fn persistent_capabilities() -> Value {
    json!({
        "tiers": ["flash", "basic", "standard", "advanced"],
        "ocr_modes": ["auto", "txt", "ocr"],
        "input_formats": ["pdf", "png", "jpeg", "jpg", "jp2", "webp", "gif", "bmp", "tiff"],
        "bundle_name": "hybrid-v4",
        "cancellation": "process-terminate",
    })
}

#[cfg(unix)]
pub(crate) fn persistent_start(root: &std::path::Path, capabilities: Value) -> Value {
    json!({
        "type": "start",
        "protocol": "mineru-rs-official-worker/2",
        "package_version": "4.4.3",
        "schema_version": "2.0",
        "model_base_dir": root.join("models").to_str().unwrap(),
        "config": root.join("config.toml").to_str().unwrap(),
        "vlm_api_key": "persistent-key",
        "vlm_model": "persistent-model",
        "capabilities": capabilities,
    })
}

#[cfg(unix)]
pub(crate) fn persistent_request(
    root: &std::path::Path,
    request_id: &str,
    sequence: usize,
    tier: &str,
    page_range: Option<&str>,
) -> Value {
    let mut request = json!({
        "type": "request",
        "protocol": "mineru-rs-official-worker/2",
        "request_id": request_id,
        "sequence": sequence,
        "package_version": "4.4.3",
        "schema_version": "2.0",
        "tier": tier,
        "ocr_mode": "auto",
        "image_analysis": false,
        "vlm_server_url": json!("http://vlm.example/v1"),
        "vlm_api_key": "persistent-key",
        "vlm_model": "persistent-model",
        "model_base_dir": root.join("models").to_str().unwrap(),
        "config": root.join("config.toml").to_str().unwrap(),
        "bundle_name": "hybrid-v4",
        "input_path": root.join(format!("input-{sequence}.pdf")).to_str().unwrap(),
        "bundle_path": root.join(format!("bundle-{sequence}")).to_str().unwrap(),
        "max_bundle_bytes": 1024,
    });
    if let Some(page_range) = page_range {
        request["page_range"] = json!(page_range);
    }
    request
}

#[cfg(unix)]
pub(crate) fn run_persistent(python: &std::path::Path, frames: &[Value]) -> std::process::Output {
    use std::io::Write;

    let shim = std::fs::canonicalize("python/mineru_official_worker.py").unwrap();
    let mut child = Command::new(python)
        .args([shim.to_str().unwrap(), "--persistent"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for frame in frames {
        if serde_json::to_writer(&mut stdin, frame).is_err() || stdin.write_all(b"\n").is_err() {
            break;
        }
    }
    drop(stdin);
    child.wait_with_output().unwrap()
}

#[cfg(unix)]
pub(crate) fn persistent_stdout_frames(output: &std::process::Output) -> Vec<Value> {
    String::from_utf8(output.stdout.clone())
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}
