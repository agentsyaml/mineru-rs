mod frames;
#[cfg(unix)]
mod lifecycle;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use serde_json::Value;

use super::super::{
    OfficialPersistentWorker, OfficialRequest, OfficialSessionConfig, PACKAGE_VERSION,
    PERSISTENT_PROTOCOL, SCHEMA_VERSION,
};
use super::protocol::persistent_capabilities;

#[cfg(unix)]
fn shell_quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

#[cfg(unix)]
fn persistent_fixture(root: &Path, mode: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;

    let script = root.join("persistent-worker");
    let log = root.join("requests.log");
    let starts = root.join("starts");
    let pids = root.join("pids");
    let marker = root.join("marker");
    let body = r##"#!/bin/sh
MODE=__MODE__
LOG=__LOG__
STARTS=__STARTS__
PIDS=__PIDS__
MARKER=__MARKER__

read -r startup || exit 3
printf '%s' "$startup" > "$MARKER"
starts=0
if [ -f "$STARTS" ]; then starts=$(cat "$STARTS"); fi
starts=$((starts + 1))
printf '%s' "$starts" > "$STARTS"

if [ "$MODE" = bad-handshake ]; then
    printf '%s\n' '{"type":"handshake","protocol":"wrong"}'
    exit 0
fi
printf '%s\n' '{"type":"handshake","protocol":"mineru-rs-official-worker/2","status":"ready","package_version":"4.4.3","schema_version":"2.0","max_in_flight":1,"capabilities":{"tiers":["flash","basic","standard","advanced"],"ocr_modes":["auto","txt","ocr"],"input_formats":["pdf","png","jpeg","jpg","jp2","webp","gif","bmp","tiff"],"bundle_name":"hybrid-v4","cancellation":"process-terminate"}}'

requests=0
while IFS= read -r request; do
    requests=$((requests + 1))
    id=$(printf '%s' "$request" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
    sequence=$(printf '%s' "$request" | sed -n 's/.*"sequence":\([0-9]*\).*/\1/p')
    bundle=$(printf '%s' "$request" | sed -n 's/.*"bundle_path":"\([^"]*\)".*/\1/p')
    printf '%s %s %s\n' "$$" "$id" "$sequence" >> "$LOG"
    printf '%s\n' "$$" > "$PIDS"

    if [ "$MODE" = crash-once ] && [ "$starts" -eq 1 ]; then
        exit 7
    fi
    if [ "$MODE" = hang-first ] && [ "$requests" -eq 1 ] && [ "$starts" -eq 1 ]; then
        sleep 30 &
        background=$!
        printf '%s %s\n' "$$" "$background" > "$PIDS"
        while :; do sleep 1; done
    fi
    if [ "$MODE" = oversize ]; then
        i=0
        while [ "$i" -lt 70000 ]; do printf x; i=$((i + 1)); done
        printf '\n'
        exit 0
    fi
    if [ "$MODE" = bad-result ]; then
        id=wrong-request
    fi
    if [ "$MODE" = stderr-error-once ] && [ "$requests" -eq 1 ]; then
        printf '%s\n' 'first-request-stderr' >&2
        printf '%s\n' "{\"type\":\"result\",\"protocol\":\"mineru-rs-official-worker/2\",\"request_id\":\"$id\",\"sequence\":$sequence,\"status\":\"error\",\"package_version\":\"4.4.3\",\"schema_version\":\"2.0\",\"bundle_name\":\"hybrid-v4\",\"error\":\"document failed\"}"
        continue
    fi
    mkdir -p "$bundle"
    printf 'request-%s\n' "$sequence" > "$bundle/markdown.md"
    printf '%s\n' "{\"type\":\"result\",\"protocol\":\"mineru-rs-official-worker/2\",\"request_id\":\"$id\",\"sequence\":$sequence,\"status\":\"ok\",\"package_version\":\"4.4.3\",\"schema_version\":\"2.0\",\"bundle_name\":\"hybrid-v4\"}"
done
"##
        .replace("__MODE__", &shell_quote(Path::new(mode)))
        .replace("__LOG__", &shell_quote(&log))
        .replace("__STARTS__", &shell_quote(&starts))
        .replace("__PIDS__", &shell_quote(&pids))
        .replace("__MARKER__", &shell_quote(&marker));
    std::fs::write(&script, body).unwrap();
    let mut permissions = std::fs::metadata(&script).unwrap().permissions();
    permissions.set_mode(0o700);
    std::fs::set_permissions(&script, permissions).unwrap();
    (script, log, starts, pids, marker)
}

#[cfg(unix)]
fn persistent_config(root: &Path) -> OfficialSessionConfig {
    OfficialSessionConfig::new(
        Some(root.join("models")),
        Some(root.join("config.toml")),
        Some("test-key".into()),
        Some("test-model".into()),
    )
    .unwrap()
}

#[cfg(unix)]
fn persistent_request(
    root: &Path,
    config: &OfficialSessionConfig,
    request_id: &str,
    tier: &str,
) -> OfficialRequest {
    // Any tier may carry a remote VLM URL now; standard tests exercise the
    // URL-forwarding path directly.
    let vlm_server_url = Some("http://vlm.example/v1".to_owned());
    let mut request = OfficialRequest::new(
        tier.into(),
        "auto".into(),
        false,
        None,
        vlm_server_url,
        config.vlm_api_key.clone(),
        config.vlm_model.clone(),
        config.model_base_dir.clone(),
        config.config.clone(),
        1024,
        PathBuf::new(),
        PathBuf::new(),
    );
    request.request_id = request_id.into();
    let _ = root;
    request
}

#[cfg(unix)]
async fn wait_for_file(path: &Path) {
    // Generous so a loaded machine cannot fail the fixture handshake; the
    // assertion still catches a worker that never starts.
    let deadline = Instant::now() + Duration::from_secs(60);
    while !path.exists() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(path.exists(), "fixture did not create {}", path.display());
}

#[cfg(unix)]
async fn assert_pids_dead(path: &Path) {
    wait_for_file(path).await;
    let pids = std::fs::read_to_string(path)
        .unwrap()
        .split_whitespace()
        .map(|pid| pid.parse::<libc::pid_t>().unwrap())
        .collect::<Vec<_>>();
    let deadline = Instant::now() + Duration::from_secs(2);
    while pids.iter().any(|pid| unsafe { libc::kill(*pid, 0) == 0 }) && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        pids.iter().all(|pid| unsafe { libc::kill(*pid, 0) != 0 }),
        "persistent worker descendant survived: {pids:?}"
    );
}
