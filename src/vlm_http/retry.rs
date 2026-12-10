use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime},
};

/// Ceiling for a server-provided `Retry-After` hint (seconds). The hint is server-controlled, not
/// operator-configurable, so it is capped to keep deadline-free paths (e.g. `/v1/models`
/// discovery) from stalling for hours on a hostile or buggy server. The operator's own
/// `retry_backoff` factor remains uncapped.
const RETRY_AFTER_HINT_CAP_SECS: u64 = 300;
pub(super) fn retry_after_hint(value: &str) -> Option<Duration> {
    if let Ok(n) = value.parse::<u64>() {
        return Some(Duration::from_secs(n.min(RETRY_AFTER_HINT_CAP_SECS)));
    }
    httpdate::parse_http_date(value)
        .ok()
        .and_then(|t| t.duration_since(SystemTime::now()).ok())
        .map(|wait| wait.min(Duration::from_secs(RETRY_AFTER_HINT_CAP_SECS)))
}
pub(super) fn retry_after(r: &reqwest::Response) -> Option<Duration> {
    let s = r
        .headers()
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?;
    retry_after_hint(s)
}
/// Exponential backoff from the configured factor with no fixed cap. The exponent is bounded to
/// keep the float arithmetic finite, and a non-finite/overflowing result maps to the largest
/// representable wait rather than panicking in `Duration::from_secs_f32`.
pub(super) fn retry_backoff(attempt: usize, f: f32) -> Duration {
    let exponent = u32::try_from(attempt).unwrap_or(u32::MAX).min(128);
    let seconds = f.max(0.0) * 2f32.powi(exponent as i32);
    if seconds.is_finite() {
        Duration::try_from_secs_f32(seconds).unwrap_or(Duration::MAX)
    } else {
        Duration::MAX
    }
}
static RETRY_JITTER_COUNTER: AtomicU64 = AtomicU64::new(0);
/// Deterministic jitter multiplier in [0.5, 1.0). Every retry consumes a step of a global
/// counter, so requests failing in lockstep do not all sleep the same backoff duration.
fn retry_jitter() -> f32 {
    let step = RETRY_JITTER_COUNTER.fetch_add(1, Ordering::Relaxed);
    // Scramble the counter so early lockstep retries spread immediately instead of by ~0.1%.
    let spread = step.wrapping_mul(2654435761).rotate_left(17) % 500;
    (500 + spread) as f32 / 1000.0
}
pub(super) async fn retry_wait(attempt: usize, f: f32, hint: Option<Duration>) {
    let backoff = match hint {
        // Server-provided `Retry-After` hints are already per-request and need no jitter.
        Some(wait) => wait,
        None => retry_backoff(attempt, f).mul_f32(retry_jitter()),
    };
    tokio::time::sleep(backoff).await
}
