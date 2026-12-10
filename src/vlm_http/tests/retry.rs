use std::time::{Duration, SystemTime};

use crate::vlm_http::retry::{retry_after_hint, retry_backoff};

#[test]
fn retry_backoff_follows_the_configured_factor_without_a_fixed_cap() {
    // Default factor 0.5: exponential waits 0.5, 1, 2, 4 seconds.
    assert_eq!(retry_backoff(0, 0.5), Duration::from_millis(500));
    assert_eq!(retry_backoff(1, 0.5), Duration::from_secs(1));
    assert_eq!(retry_backoff(2, 0.5), Duration::from_secs(2));
    assert_eq!(retry_backoff(3, 0.5), Duration::from_secs(4));
    // The removed 60 s ceiling: a large configured factor yields waits above 60 s.
    assert!(retry_backoff(7, 2.0) > Duration::from_secs(60));
    // A zero factor waits immediately; extreme exponents stay overflow-safe.
    assert!(retry_backoff(0, 0.0).is_zero());
    assert_eq!(retry_backoff(usize::MAX, 0.5), Duration::MAX);
}

#[test]
fn server_retry_after_hint_is_capped_while_operator_backoff_is_not() {
    // A hostile/buggy server hint is capped at 5 minutes.
    assert_eq!(retry_after_hint("3600"), Some(Duration::from_secs(300)));
    assert_eq!(retry_after_hint("120"), Some(Duration::from_secs(120)));
    // HTTP-date hints are capped the same way.
    let far_future = httpdate::fmt_http_date(SystemTime::now() + Duration::from_secs(7200));
    assert_eq!(
        retry_after_hint(&far_future),
        Some(Duration::from_secs(300))
    );
    // The operator factor remains uncapped above the server-hint ceiling.
    assert!(retry_backoff(8, 2.0) > Duration::from_secs(300));
}
