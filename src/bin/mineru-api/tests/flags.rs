use super::super::*;
use super::{args, configured};

#[test]
fn vlm_transport_boolean_flags_override_the_frozen_environment() {
    let cli = args(&[
        "--vlm-debug=false",
        "--vlm-text-before-image=false",
        "--vlm-allow-truncated-content=false",
        "--vlm-allow-remote-images=false",
        "--vlm-allow-private-remote-images=false",
    ]);
    let env = configured(
        &[
            ("MINERU_VL_DEBUG_ENABLE", "true"),
            ("MINERU_VLM_TEXT_BEFORE_IMAGE", "true"),
            ("MINERU_VLM_ALLOW_TRUNCATED_CONTENT", "true"),
            ("MINERU_VLM_ALLOW_REMOTE_IMAGES", "true"),
            ("MINERU_VLM_ALLOW_PRIVATE_REMOTE_IMAGES", "true"),
        ],
        &cli,
    )
    .unwrap();
    assert!(!env.http.debug);
    assert!(!env.service.vlm_text_before_image);
    assert!(!env.service.vlm_allow_truncated_content);
    assert!(!env.service.vlm_allow_remote_images);
    assert!(!env.service.vlm_allow_private_remote_images);

    // Omitted flags fall back to the frozen environment spelling (strict true/false).
    let env = configured(
        &[
            ("MINERU_VL_DEBUG_ENABLE", "true"),
            ("MINERU_VLM_TEXT_BEFORE_IMAGE", "false"),
            ("MINERU_VLM_ALLOW_REMOTE_IMAGES", "false"),
        ],
        &args(&[]),
    )
    .unwrap();
    assert!(env.http.debug);
    assert!(!env.service.vlm_text_before_image);
    assert!(!env.service.vlm_allow_remote_images);

    // Strict boolean flags: a bare flag or a malformed value is a CLI parse error.
    assert!(Args::try_parse_from(["mineru-api", "--vlm-debug"]).is_err());
    assert!(Args::try_parse_from(["mineru-api", "--vlm-allow-remote-images", "1"]).is_err());
    // Malformed environment values fail before work.
    assert!(configured(&[("MINERU_VLM_TEXT_BEFORE_IMAGE", "yes")], &args(&[])).is_err());
}

#[test]
fn vlm_transport_boolean_flags_appear_in_help() {
    let help = <Args as clap::CommandFactory>::command()
        .render_help()
        .to_string();
    for flag in [
        "--vlm-debug",
        "--vlm-text-before-image",
        "--vlm-allow-truncated-content",
        "--vlm-allow-remote-images",
        "--vlm-allow-private-remote-images",
    ] {
        assert!(help.contains(flag), "{flag}: {help}");
    }
}

#[test]
fn client_only_env_names_are_never_read() {
    // Task result/download timing and archive caps are client-only; the service ignores them
    // even when malformed.
    let env = configured(
        &[
            ("MINERU_TASK_RESULT_TIMEOUT_SECONDS", "not-a-number"),
            ("MINERU_TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS", "0"),
            ("MINERU_ARCHIVE_MAX_ENTRIES", "0"),
            ("MINERU_API_CONNECT_TIMEOUT_SECONDS", "bad"),
        ],
        &args(&[]),
    )
    .unwrap();
    assert_eq!(env.service.remote_concurrency, 3);
}

#[test]
fn startup_snapshot_carries_vlm_transport_identity_into_the_frozen_http_config() {
    // The worker's base VlmHttpConfig is resolved once at startup from the frozen snapshot,
    // credentials included; it is never re-read from the ambient environment per task.
    let env = configured(
        &[
            ("MINERU_VL_SERVER", "http://vlm.internal:9000/"),
            ("MINERU_VL_MODEL_NAME", "frozen-model"),
            ("MINERU_VL_API_KEY", "frozen-key"),
            ("MINERU_VLM_END_TOKEN", "frozen-end"),
            ("MINERU_VLM_TEMPERATURE_RETRY", "true"),
        ],
        &args(&[]),
    )
    .unwrap();
    assert_eq!(
        env.http.server_url.as_ref().map(|u| u.as_str()),
        Some("http://vlm.internal:9000/")
    );
    assert_eq!(env.http.model_name.as_deref(), Some("frozen-model"));
    assert_eq!(env.http.api_key.as_deref(), Some("frozen-key"));
    assert_eq!(env.http.end_token, "frozen-end");
    assert!(env.temperature_retry);
}

#[test]
fn public_bind_flags_are_strict_and_override_environment() {
    // Explicit CLI values override the frozen environment, matching the default -> env ->
    // explicit CLI precedence of every other server knob.
    let cli = args(&[
        "--public-bind-exposed=false",
        "--allow-public-http-client=false",
    ]);
    let env = configured(
        &[
            ("MINERU_API_PUBLIC_BIND_EXPOSED", "true"),
            ("MINERU_API_ALLOW_PUBLIC_HTTP_CLIENT", "on"),
        ],
        &cli,
    )
    .unwrap();
    assert!(!env.public_bind_exposed && !env.allow_public_http_client);

    let cli = args(&[
        "--public-bind-exposed",
        "true",
        "--allow-public-http-client",
        "true",
    ]);
    let env = configured(
        &[
            ("MINERU_API_PUBLIC_BIND_EXPOSED", "false"),
            ("MINERU_API_ALLOW_PUBLIC_HTTP_CLIENT", "false"),
        ],
        &cli,
    )
    .unwrap();
    assert!(env.public_bind_exposed && env.allow_public_http_client);

    // Omitted flags fall back to the frozen environment spelling.
    let env = configured(
        &[
            ("MINERU_API_PUBLIC_BIND_EXPOSED", "YES"),
            ("MINERU_API_ALLOW_PUBLIC_HTTP_CLIENT", "1"),
        ],
        &args(&[]),
    )
    .unwrap();
    assert!(env.public_bind_exposed && env.allow_public_http_client);

    // Strict boolean parsing: a bare flag or a malformed value is a CLI parse error.
    assert!(Args::try_parse_from(["mineru-api", "--public-bind-exposed"]).is_err());
    assert!(Args::try_parse_from(["mineru-api", "--public-bind-exposed", "1"]).is_err());
}

#[test]
fn public_bind_flags_appear_in_help() {
    let help = <Args as clap::CommandFactory>::command()
        .render_help()
        .to_string();
    assert!(help.contains("--public-bind-exposed"), "{help}");
    assert!(help.contains("--allow-public-http-client"), "{help}");
}
