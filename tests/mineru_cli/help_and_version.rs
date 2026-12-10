use crate::cli_support::*;

#[test]
#[ignore = "CLI process contract e2e"]
fn help_advertises_mixed_inputs_and_the_local_anydoc_lane() {
    let output = mineru().arg("--help").output().unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("AnyDoc-supported inputs"));
    assert!(help.contains("PDF, image, and Office"));
    assert!(help.contains("--start") && help.contains("--end"));
    assert!(help.contains("--backend") && help.contains("VLM-HTTP"));
    assert_eq!(
        help.lines()
            .map(str::trim)
            .filter(|line| line.starts_with('-'))
            .collect::<Vec<_>>(),
        [
            "-v, --version",
            "-p, --path <PATH>",
            "-o, --output <OUTPUT>",
            "--api-url <API_URL>",
            "--api-key <API_KEY>",
            "-m, --method <METHOD>",
            "-b, --backend <BACKEND>",
            "--effort <EFFORT>",
            "--tier <TIER>",
            "--model-stack <MODEL_STACK>",
            "--official-worker-mode <OFFICIAL_WORKER_MODE>",
            "--official-python <OFFICIAL_PYTHON>",
            "--official-model-dir <OFFICIAL_MODEL_DIR>",
            "--official-config <OFFICIAL_CONFIG>",
            "-l, --lang <LANG>",
            "-u, --url <URL>",
            "-s, --start <START>",
            "-e, --end <END>",
            "-f, --formula <FORMULA>",
            "-t, --table <TABLE>",
            "--image-analysis <IMAGE_ANALYSIS>",
            "--client-side-output-generation <CLIENT_SIDE_OUTPUT_GENERATION>",
            "--max-input-bytes <MAX_INPUT_BYTES>",
            "--max-encoded-document-bytes <MAX_ENCODED_DOCUMENT_BYTES>",
            "--max-output-bytes <MAX_OUTPUT_BYTES>",
            "--log-level <LOG_LEVEL>",
            "--processing-window-size <PROCESSING_WINDOW_SIZE>",
            "--page-concurrency <PAGE_CONCURRENCY>",
            "--concurrency-model <CONCURRENCY_MODEL>",
            "--render-workers <RENDER_WORKERS>",
            "--render-timeout-seconds <RENDER_TIMEOUT_SECONDS>",
            "--max-pdf-bytes <MAX_PDF_BYTES>",
            "--max-pages <MAX_PAGES>",
            "--max-page-pixels <MAX_PAGE_PIXELS>",
            "--max-rendered-image-bytes <MAX_RENDERED_IMAGE_BYTES>",
            "--max-in-flight-image-bytes <MAX_IN_FLIGHT_IMAGE_BYTES>",
            "--max-raw-output-bytes <MAX_RAW_OUTPUT_BYTES>",
            "--max-layout-blocks-per-page <MAX_LAYOUT_BLOCKS_PER_PAGE>",
            "--max-semantic-requests-per-page <MAX_SEMANTIC_REQUESTS_PER_PAGE>",
            "--batch-size <BATCH_SIZE>",
            "--max-encoded-request-bytes <MAX_ENCODED_REQUEST_BYTES>",
            "--max-encoded-batch-bytes <MAX_ENCODED_BATCH_BYTES>",
            "--max-total-asset-bytes <MAX_TOTAL_ASSET_BYTES>",
            "--max-staged-text-bytes <MAX_STAGED_TEXT_BYTES>",
            "--total-deadline-seconds <TOTAL_DEADLINE_SECONDS>",
            "--http-max-concurrency <HTTP_MAX_CONCURRENCY>",
            "--http-timeout-seconds <HTTP_TIMEOUT_SECONDS>",
            "--connect-timeout-seconds <CONNECT_TIMEOUT_SECONDS>",
            "--http-max-keepalive-connections <HTTP_MAX_KEEPALIVE_CONNECTIONS>",
            "--http-keepalive-expiry-seconds <HTTP_KEEPALIVE_EXPIRY_SECONDS>",
            "--http-max-retries <HTTP_MAX_RETRIES>",
            "--http-retry-backoff-factor <HTTP_RETRY_BACKOFF_FACTOR>",
            "--max-remote-image-bytes <MAX_REMOTE_IMAGE_BYTES>",
            "--max-decoded-pixels <MAX_DECODED_PIXELS>",
            "--max-images-per-request <MAX_IMAGES_PER_REQUEST>",
            "--max-redirects <MAX_REDIRECTS>",
            "--http-max-response-bytes <HTTP_MAX_RESPONSE_BYTES>",
            "--temperature-retry[=<true|false>]",
            "--vlm-debug <VLM_DEBUG>",
            "--vlm-text-before-image <VLM_TEXT_BEFORE_IMAGE>",
            "--vlm-allow-truncated-content <VLM_ALLOW_TRUNCATED_CONTENT>",
            "--vlm-allow-remote-images <VLM_ALLOW_REMOTE_IMAGES>",
            "--vlm-allow-private-remote-images <VLM_ALLOW_PRIVATE_REMOTE_IMAGES>",
            "--api-max-concurrent-requests <API_MAX_CONCURRENT_REQUESTS>",
            "--task-result-timeout-seconds <TASK_RESULT_TIMEOUT_SECONDS>",
            "--task-result-download-timeout-seconds <TASK_RESULT_DOWNLOAD_TIMEOUT_SECONDS>",
            "--api-connect-timeout-seconds <API_CONNECT_TIMEOUT_SECONDS>",
            "--api-acquisition-timeout-seconds <API_ACQUISITION_TIMEOUT_SECONDS>",
            "--api-send-timeout-seconds <API_SEND_TIMEOUT_SECONDS>",
            "--api-poll-interval-seconds <API_POLL_INTERVAL_SECONDS>",
            "--archive-max-entries <ARCHIVE_MAX_ENTRIES>",
            "--archive-max-ratio <ARCHIVE_MAX_RATIO>",
            "--zip-scan-central-cap <ZIP_SCAN_CENTRAL_CAP>",
            "--zip-scan-name-cap <ZIP_SCAN_NAME_CAP>",
            "--zip-scan-depth-cap <ZIP_SCAN_DEPTH_CAP>",
            "--zip-scan-total-name-cap <ZIP_SCAN_TOTAL_NAME_CAP>",
            "--zip-scan-total-component-cap <ZIP_SCAN_TOTAL_COMPONENT_CAP>",
            "--ooxml-archive-bytes <OOXML_ARCHIVE_BYTES>",
            "--ooxml-expanded-bytes <OOXML_EXPANDED_BYTES>",
            "--ooxml-xml-entry-bytes <OOXML_XML_ENTRY_BYTES>",
            "--ooxml-xml-total-bytes <OOXML_XML_TOTAL_BYTES>",
            "--ooxml-ratio <OOXML_RATIO>",
            "--ooxml-xml-depth <OOXML_XML_DEPTH>",
            "--ooxml-xml-events <OOXML_XML_EVENTS>",
            "--ooxml-xml-attributes <OOXML_XML_ATTRIBUTES>",
            "--ooxml-xml-namespaces <OOXML_XML_NAMESPACES>",
            "--office-input-bytes <OFFICE_INPUT_BYTES>",
            "--office-output-bytes <OFFICE_OUTPUT_BYTES>",
            "--office-stderr-bytes <OFFICE_STDERR_BYTES>",
            "--office-wall-seconds <OFFICE_WALL_SECONDS>",
            "--office-cpu-seconds <OFFICE_CPU_SECONDS>",
            "--office-nofile <OFFICE_NOFILE>",
            "--office-address-space-bytes <OFFICE_ADDRESS_SPACE_BYTES>",
            "--office-active-process-limit <OFFICE_ACTIVE_PROCESS_LIMIT>",
            "--office-process-memory-bytes <OFFICE_PROCESS_MEMORY_BYTES>",
            "--office-job-memory-bytes <OFFICE_JOB_MEMORY_BYTES>",
            "--office-process-time-seconds <OFFICE_PROCESS_TIME_SECONDS>",
            "--office-job-time-seconds <OFFICE_JOB_TIME_SECONDS>",
            "-h, --help",
        ]
    );
    for values in [
        "[possible values: auto, txt, ocr]",
        "[possible values: vlm-http-client, hybrid-http-client, local]",
        "[possible values: medium, high, xhigh]",
        "[possible values: flash, basic, standard, advanced]",
        "[possible values: per-document, persistent]",
        "[possible values: ch, ch_server, korean, ta, te, ka, th, el, arabic, east_slavic, cyrillic, devanagari, en, japan, chinese_cht, latin]",
        "[possible values: true, false]",
    ] {
        assert!(help.contains(values), "{values}");
    }
    assert!(
        help.contains("--method")
            && help.contains("--log-level")
            && help.contains("--batch-size")
            && !help.contains("--server-url")
            && !help
                .lines()
                .any(|line| line.trim_start().starts_with("--model "))
    );
}

#[test]
fn cli_accepts_local_backend_as_a_distinct_choice() {
    let matches = mineru::command::cli_command()
        .try_get_matches_from([
            "mineru",
            "-p",
            "input.doc",
            "-o",
            "out",
            "--backend",
            "local",
        ])
        .unwrap();
    assert_eq!(
        matches.get_one::<String>("backend").map(String::as_str),
        Some("local")
    );
}

#[test]
#[ignore = "CLI process contract e2e"]
fn help_documents_environment_variables() {
    let output = mineru().arg("--help").output().unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("Environment:"));
    assert!(help.contains("MINERU_VL_SERVER"));
    assert!(help.contains("MINERU_VL_MODEL_NAME"));
    assert!(help.contains("MINERU_VL_API_KEY"));
    assert!(!help.contains("MINERU_OFFICIAL_WORKER_MODE"));
    assert!(help.contains("preferred over --api-key"));
}

#[test]
fn help_styles_render_ansi_only_when_color_is_enabled() {
    // Forced color (TTY-equivalent): the styled help carries ANSI escapes and the
    // uv-style layered palette (bold bright-green usage, cyan section headers,
    // bright-green flag names, italic gray placeholders).
    let mut colored = mineru::command::cli_command().color(clap::ColorChoice::Always);
    let ansi = colored.render_long_help().ansi().to_string();
    assert!(
        ansi.contains("\x1b["),
        "colored help must contain ANSI escapes"
    );
    assert!(
        ansi.contains("\x1b[1m\x1b[92m"),
        "bold bright-green usage style: {ansi:?}"
    );
    assert!(
        ansi.contains("\x1b[1m\x1b[96m"),
        "bold cyan section-header style: {ansi:?}"
    );
    assert!(
        ansi.contains("\x1b[92m"),
        "bright-green flag-name style: {ansi:?}"
    );
    assert!(
        ansi.contains("\x1b[3m\x1b[90m"),
        "italic gray placeholder style: {ansi:?}"
    );
    assert!(ansi.contains("--path"), "flag names must survive styling");

    // Plain sink (piped output / ColorChoice::Never): no escape sequences at all.
    let mut plain = mineru::command::cli_command().color(clap::ColorChoice::Never);
    let rendered = plain.render_long_help().to_string();
    assert!(
        !rendered.contains("\x1b["),
        "plain help must not contain ANSI escapes: {rendered:?}"
    );
    assert!(rendered.contains("-p, --path <PATH>"));
    // The help must keep pointing at the full usage documentation.
    assert!(rendered.contains("docs/usage.md"));
}

#[tokio::test]
#[ignore = "CLI process contract e2e"]
async fn api_key_flag_parses_and_warns_without_network() {
    // Parse-only: a missing input path is a runtime failure (exit 1), never a clap
    // parse failure (exit 2), proving `--api-key` is accepted without any network.
    let mut cmd = mineru();
    cmd.args(["-p", "x", "-o", "y", "--api-key", "secret"]);
    let result = command(cmd).await;
    assert_ne!(result.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains(
        "warning: --api-key is visible in the process list and shell history; prefer MINERU_VL_API_KEY"
    ));
}

#[test]
#[ignore = "CLI process contract e2e"]
fn version_flags_are_exact_and_need_no_inputs() {
    let expected = format!("mineru {}\n", env!("CARGO_PKG_VERSION"));
    for flag in ["-v", "--version"] {
        let output = mineru().arg(flag).output().unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
        assert!(output.stderr.is_empty());
    }
}
