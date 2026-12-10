use super::super::{
    Cli, RunOptions,
    cli_overrides::{cli_core_overrides, cli_service_overrides},
    env,
};
use clap::Parser;
use std::{ffi::OsString, path::PathBuf};

#[test]
fn cli_maps_all_run_options() {
    let cli = Cli::try_parse_from([
        "mineru",
        "-p",
        "a",
        "-o",
        "b",
        "--api-url",
        "http://api",
        "--api-key",
        "secret",
        "--method",
        "ocr",
        "--effort",
        "high",
        "--lang",
        "en",
        "--url",
        "http://model",
        "--start",
        "2",
        "--end",
        "4",
        "--formula",
        "false",
        "--table",
        "false",
        "--image-analysis",
        "false",
        "--client-side-output-generation",
        "true",
        "--max-input-bytes",
        "1_024",
        "--max-encoded-document-bytes",
        "2_048",
        "--max-output-bytes",
        "4_096",
    ])
    .unwrap();
    assert_eq!(cli.max_input_bytes.as_deref(), Some("1_024"));
    assert_eq!(cli.max_encoded_document_bytes.as_deref(), Some("2_048"));
    assert_eq!(cli.max_output_bytes.as_deref(), Some("4_096"));
    let options = RunOptions::from(cli);
    assert_eq!(options.path, PathBuf::from("a"));
    assert_eq!(options.output, PathBuf::from("b"));
    assert_eq!(options.api_url.as_deref(), Some("http://api"));
    assert_eq!(options.api_key.as_deref(), Some("secret"));
    assert_eq!(options.method, "ocr");
    assert_eq!(options.backend, "vlm-http-client");
    assert_eq!(options.effort, "high");
    assert_eq!(options.lang, "en");
    assert_eq!(options.url.as_deref(), Some("http://model"));
    assert_eq!((options.start, options.end), (2, Some(4)));
    assert!(!options.formula && !options.table && !options.image_analysis);
    assert!(options.client_side_output_generation);
}

#[test]
fn cli_requires_path_and_output_and_rejects_unknown_flags() {
    assert!(Cli::try_parse_from(["mineru"]).is_err());
    assert!(Cli::try_parse_from(["mineru", "-p", "a"]).is_err());
    assert!(Cli::try_parse_from(["mineru", "-o", "b"]).is_err());
    // The current surface rejects unknown spellings but accepts the real boolean options.
    assert!(Cli::try_parse_from(["mineru", "-p", "a", "-o", "b", "--bogus"]).is_err());
    assert!(Cli::try_parse_from(["mineru", "-p", "a", "-o", "b", "--formula", "false"]).is_ok());
    assert!(Cli::try_parse_from(["mineru", "-p", "a", "-o", "b", "--vlm-debug", "true"]).is_ok());
    assert!(Cli::try_parse_from(["mineru", "-p", "a", "-o", "b", "--temperature-retry"]).is_ok());
}

#[test]
fn temperature_retry_cli_forms_preserve_environment_precedence() {
    let bare =
        Cli::try_parse_from(["mineru", "-p", "a", "-o", "b", "--temperature-retry"]).unwrap();
    assert_eq!(
        cli_core_overrides(&bare).unwrap().temperature_retry,
        Some(true)
    );

    let disabled =
        Cli::try_parse_from(["mineru", "-p", "a", "-o", "b", "--temperature-retry=false"]).unwrap();
    assert_eq!(
        cli_core_overrides(&disabled).unwrap().temperature_retry,
        Some(false)
    );

    let absent = Cli::try_parse_from(["mineru", "-p", "a", "-o", "b"]).unwrap();
    let absent = cli_core_overrides(&absent).unwrap();
    assert_eq!(absent.temperature_retry, None);
    let environment =
        |name: &str| (name == "MINERU_VLM_TEMPERATURE_RETRY").then(|| OsString::from("true"));
    assert!(env::resolve_temperature_retry(&environment, &absent).unwrap());
    assert!(
        !env::resolve_temperature_retry(&environment, &cli_core_overrides(&disabled).unwrap())
            .unwrap()
    );
}

#[test]
fn cli_core_overrides_maps_every_flag_and_applies_batch() {
    let cli = Cli::try_parse_from([
        "mineru",
        "-p",
        "a",
        "-o",
        "b",
        "--processing-window-size",
        "32",
        "--page-concurrency",
        "12",
        "--concurrency-model",
        "classic",
        "--render-workers",
        "8",
        "--render-timeout-seconds",
        "120",
        "--max-pdf-bytes",
        "9",
        "--max-pages",
        "10",
        "--max-page-pixels",
        "11",
        "--max-rendered-image-bytes",
        "12",
        "--max-in-flight-image-bytes",
        "13",
        "--max-raw-output-bytes",
        "14",
        "--max-layout-blocks-per-page",
        "15",
        "--max-semantic-requests-per-page",
        "16",
        "--batch-size",
        "17",
        "--max-encoded-request-bytes",
        "18",
        "--max-encoded-batch-bytes",
        "19",
        "--max-total-asset-bytes",
        "20",
        "--max-staged-text-bytes",
        "21",
        "--total-deadline-seconds",
        "22",
        "--http-max-concurrency",
        "23",
        "--http-timeout-seconds",
        "24",
        "--connect-timeout-seconds",
        "25",
        "--http-max-keepalive-connections",
        "26",
        "--http-keepalive-expiry-seconds",
        "27",
        "--http-max-retries",
        "28",
        "--http-retry-backoff-factor",
        "0.5",
        "--max-remote-image-bytes",
        "29",
        "--max-decoded-pixels",
        "30",
        "--max-images-per-request",
        "31",
        "--max-redirects",
        "32",
        "--http-max-response-bytes",
        "33",
        "--temperature-retry",
    ])
    .unwrap();
    let core = cli_core_overrides(&cli).unwrap();
    assert_eq!(core.processing_window_size, Some(32));
    assert_eq!(core.page_concurrency, Some(12));
    assert_eq!(
        core.concurrency_model,
        Some(crate::ConcurrencyModel::Classic)
    );
    assert_eq!(core.render_workers, Some(8));
    assert_eq!(core.max_layout_blocks_per_page, Some(15));
    assert_eq!(core.max_semantic_requests_per_page, Some(16));
    assert_eq!(core.batch_size, Some(17));
    assert_eq!(core.http_max_concurrency, Some(23));
    assert_eq!(core.http_retry_backoff_factor, Some(0.5));
    assert_eq!(core.max_decoded_pixels, Some(30));
    assert_eq!(core.temperature_retry, Some(true));
    // The batch flag genuinely feeds the inference admission field.
    let resolved = env::resolve_core(|_| None, &core).unwrap();
    assert_eq!(resolved.route.max_requests_per_batch, 17);
    // The concurrency-model flag is honored and, when combined with the environment, the CLI
    // wins over the environment (CLI > env > default).
    assert_eq!(resolved.concurrency_model, crate::ConcurrencyModel::Classic);
    let resolved = env::resolve_core(
        |name| (name == "MINERU_OFFICIAL_CONCURRENCY_MODEL").then(|| OsString::from("classic")),
        &env::CoreOverrides {
            concurrency_model: Some(crate::ConcurrencyModel::TwoPhase),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        resolved.concurrency_model,
        crate::ConcurrencyModel::TwoPhase
    );
    // Malformed CLI values fail before any work.
    let cli = Cli::try_parse_from([
        "mineru",
        "-p",
        "a",
        "-o",
        "b",
        "--processing-window-size",
        "0",
    ])
    .unwrap();
    let error = cli_core_overrides(&cli).unwrap_err();
    assert!(error.contains("MINERU_PROCESSING_WINDOW_SIZE"), "{error}");
    // The concurrency-model flag is strict: a value outside classic/two-phase fails.
    let cli = Cli::try_parse_from([
        "mineru",
        "-p",
        "a",
        "-o",
        "b",
        "--concurrency-model",
        "banana",
    ])
    .unwrap();
    let error = cli_core_overrides(&cli).unwrap_err();
    assert!(
        error.contains("MINERU_OFFICIAL_CONCURRENCY_MODEL"),
        "{error}"
    );
}

#[test]
fn cli_service_overrides_maps_every_flag_and_applies_strictly() {
    let cli = Cli::try_parse_from([
        "mineru",
        "-p",
        "a",
        "-o",
        "b",
        "--vlm-text-before-image",
        "true",
        "--vlm-allow-remote-images",
        "false",
        "--api-max-concurrent-requests",
        "12",
        "--task-result-timeout-seconds",
        "13",
        "--task-result-download-timeout-seconds",
        "14",
        "--api-connect-timeout-seconds",
        "15",
        "--api-acquisition-timeout-seconds",
        "16",
        "--api-send-timeout-seconds",
        "17",
        "--api-poll-interval-seconds",
        "18",
        "--archive-max-entries",
        "19",
        "--archive-max-ratio",
        "20",
        "--zip-scan-central-cap",
        "21",
        "--zip-scan-name-cap",
        "22",
        "--zip-scan-depth-cap",
        "23",
        "--zip-scan-total-name-cap",
        "24",
        "--zip-scan-total-component-cap",
        "25",
        "--ooxml-archive-bytes",
        "26",
        "--ooxml-expanded-bytes",
        "27",
        "--ooxml-xml-entry-bytes",
        "28",
        "--ooxml-xml-total-bytes",
        "29",
        "--ooxml-ratio",
        "30",
        "--ooxml-xml-depth",
        "31",
        "--ooxml-xml-events",
        "32",
        "--ooxml-xml-attributes",
        "33",
        "--ooxml-xml-namespaces",
        "34",
        "--office-input-bytes",
        "35",
        "--office-output-bytes",
        "36",
        "--office-stderr-bytes",
        "37",
        "--office-wall-seconds",
        "38",
        "--office-cpu-seconds",
        "39",
        "--office-nofile",
        "40",
        "--office-address-space-bytes",
        "41",
        "--office-active-process-limit",
        "42",
        "--office-process-memory-bytes",
        "43",
        "--office-job-memory-bytes",
        "44",
        "--office-process-time-seconds",
        "45",
        "--office-job-time-seconds",
        "46",
    ])
    .unwrap();
    let service = cli_service_overrides(&cli).unwrap();
    assert_eq!(service.vlm_text_before_image, Some(true));
    assert_eq!(service.vlm_allow_remote_images, Some(false));
    assert_eq!(service.api_max_concurrent_requests, Some(12));
    assert_eq!(service.archive_max_entries, Some(19));
    assert_eq!(service.zip_depth_cap, Some(23));
    assert_eq!(service.ooxml_xml_events, Some(32));
    assert_eq!(service.office_input_bytes, Some(35));
    assert_eq!(service.office_active_process_limit, Some(42));
    assert_eq!(service.office_job_time_seconds, Some(46));
    // Strict malformed CLI values fail before any work.
    let cli = Cli::try_parse_from(["mineru", "-p", "a", "-o", "b", "--office-wall-seconds", "0"])
        .unwrap();
    let error = cli_service_overrides(&cli).unwrap_err();
    assert!(error.contains("MINERU_OFFICE_WALL_SECONDS"), "{error}");
}
