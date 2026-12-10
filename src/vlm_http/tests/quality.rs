use bytes::Bytes;
use serde_json::Value;

use crate::vlm_http::quality::{
    MAX_REPEATED_FRAGMENT_SCAN_BYTES, next_retry_temperature, quality_failure,
    repeated_whole_fragment, replace_temperature,
};

#[test]
fn official_quality_guard_uses_conservative_fixed_thresholds() {
    assert_eq!(quality_failure(" \n\t\r", "semantic"), Some("blank"));
    assert_eq!(quality_failure(" \n\t\r", "layout"), None);
    assert_eq!(quality_failure("short", "semantic"), None);
    assert_eq!(quality_failure("valid\ntext\tvalue", "semantic"), None);
    assert_eq!(
        quality_failure("replacement\u{FFFD}", "semantic"),
        Some("replacement-character")
    );
    assert_eq!(
        quality_failure("clean\u{0001}text", "semantic"),
        Some("control-character")
    );

    // Repetition requires either three whole fragments of at least eight characters, six
    // identical tokens of at least eight characters, or four identical lines of at least eight
    // characters. Four ordinary repeated JSON fields stay below the token/line thresholds.
    assert_eq!(
        quality_failure("abcdefghabcdefghabcdefgh", "semantic"),
        Some("repetition")
    );
    assert_eq!(
        quality_failure(
            "repeatme repeatme repeatme repeatme repeatme repeatme",
            "semantic",
        ),
        Some("repetition")
    );
    assert_eq!(
        quality_failure("same line\nsame line\nsame line\nsame line", "semantic",),
        Some("repetition")
    );
    assert_eq!(
        quality_failure(
            r#"{"type":"text","type":"text","type":"text","type":"text"}"#,
            "semantic",
        ),
        None
    );
    assert_eq!(
        quality_failure("abcdefghabcdefghabcdefghabcd", "semantic"),
        Some("repetition")
    );
}

#[test]
fn whole_fragment_quality_scan_is_bounded_to_a_fixed_prefix() {
    let repeated = "abcdefgh".repeat(MAX_REPEATED_FRAGMENT_SCAN_BYTES / "abcdefgh".len());
    let text = format!("{repeated}suffix outside the scan window");

    assert!(text.len() > MAX_REPEATED_FRAGMENT_SCAN_BYTES);
    assert!(repeated_whole_fragment(&text));
}

#[test]
fn temperature_retry_sequence_is_fixed_and_capped() {
    let temperatures = (0..6)
        .filter_map(|retries| next_retry_temperature(0.0, retries))
        .collect::<Vec<_>>();
    assert_eq!(temperatures, [0.2, 0.4, 0.6, 0.8, 1.0]);
    assert_eq!(next_retry_temperature(0.0, 5), None);
    assert_eq!(next_retry_temperature(0.9, 0), Some(1.0));
    assert_eq!(next_retry_temperature(1.0, 0), None);
}

#[test]
fn temperature_replacement_preserves_the_buffered_request() {
    let body = Bytes::from_static(br#"{"temperature":0.0,"messages":[]}"#);
    let replaced = replace_temperature(body.clone(), 0.2).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["temperature"],
        0.0
    );
    let temperature = serde_json::from_slice::<Value>(&replaced).unwrap()["temperature"]
        .as_f64()
        .unwrap();
    assert!((temperature - 0.2).abs() < 0.000_001);
}
