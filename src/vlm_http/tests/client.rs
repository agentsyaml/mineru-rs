use std::{
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
};

use reqwest::Client;
use url::Url;

use crate::{
    TaskWorkLease, VlmError, VlmHttpClient, VlmHttpConfig,
    vlm_http::{ByteBudget, network::global, request::model_candidates},
};

#[test]
fn byte_budget_reports_full_cap_and_cumulative_rejection() {
    let budget = ByteBudget::new(8);
    budget.charge(3, "encoded document bytes").unwrap();
    budget.charge(5, "encoded document bytes").unwrap();
    assert!(matches!(
        budget.charge(1, "encoded document bytes"),
        Err(VlmError::LimitExceeded {
            limit: 8,
            actual: 9,
            ..
        })
    ));

    let large = ByteBudget::new(8 * 1024 * 1024 * 1024);
    large
        .charge(4 * 1024 * 1024 * 1024, "encoded document bytes")
        .unwrap();
    assert_eq!(large.remaining(), 4 * 1024 * 1024 * 1024);
}

#[test]
fn vlm_urls_preserve_base_paths_and_normalize_v1() {
    for (base, expected) in [
        ("https://example.com", "https://example.com/v1/models"),
        ("https://example.com/", "https://example.com/v1/models"),
        (
            "https://example.com/proxy",
            "https://example.com/proxy/v1/models",
        ),
        (
            "https://example.com/proxy/",
            "https://example.com/proxy/v1/models",
        ),
        (
            "https://example.com/proxy//",
            "https://example.com/proxy/v1/models",
        ),
        (
            "https://example.com/proxy////",
            "https://example.com/proxy/v1/models",
        ),
        ("https://example.com/v1", "https://example.com/v1/models"),
        ("https://example.com/v1/", "https://example.com/v1/models"),
        ("https://example.com/v1//", "https://example.com/v1/models"),
        (
            "https://example.com/proxy/v1",
            "https://example.com/proxy/v1/models",
        ),
        (
            "https://example.com/proxy/v1/",
            "https://example.com/proxy/v1/models",
        ),
        (
            "https://example.com/v10",
            "https://example.com/v10/v1/models",
        ),
    ] {
        let client = VlmHttpClient {
            config: Arc::new(VlmHttpConfig::default()),
            temperature_retry: false,
            http: Client::new(),
            base: Url::parse(base).unwrap(),
            model: String::new(),
            task_work_lease: TaskWorkLease::default(),
        };
        assert_eq!(client.url("models").unwrap().as_str(), expected, "{base}");
    }
}

#[test]
fn vlm_urls_preserve_encoded_prefix_authority_and_query() {
    let client = VlmHttpClient {
        config: Arc::new(VlmHttpConfig::default()),
        temperature_retry: false,
        http: Client::new(),
        base: Url::parse("https://user:pass@example.com:8443/proxy%2Ftenant?token=a%2Fb").unwrap(),
        model: String::new(),
        task_work_lease: TaskWorkLease::default(),
    };

    assert_eq!(
        client.url("chat/completions").unwrap().as_str(),
        "https://user:pass@example.com:8443/proxy%2Ftenant/v1/chat/completions?token=a%2Fb"
    );
}

#[test]
fn remote_classifier_rejects_special_ranges() {
    for address in [
        "10.0.0.1",
        "100.64.0.1",
        "192.0.2.1",
        "198.18.0.1",
        "203.0.113.1",
        "::",
        "::1",
        "::ffff:192.0.2.1",
        "fc00::1",
        "fe80::1",
        "ff00::1",
        "100::1",
        "64:ff9b:1::1",
        "3fff::1",
        "5f00::1",
        "64:ff9b::1",
        "100:0:0:1::1",
        "2002::1",
        "2001:0::1",
        "2001:10::1",
        "2001:20::1",
        "2001:100::1",
        "2001:1ff:ffff::1",
        "2001:db8::1",
    ] {
        assert!(
            !global(address.parse::<IpAddr>().unwrap()),
            "accepted {address}"
        );
    }
    assert!(global(IpAddr::V4(Ipv4Addr::from([8; 4]))));
}

#[test]
fn candidate_diagnostics_are_bounded_and_stable() {
    let candidates = model_candidates(&["alpha".into(), "beta\nignored".into(), "z".repeat(1024)]);
    assert!(candidates.contains("alpha, beta?ignored"));
    assert!(candidates.len() <= 257);
}
