use super::lookup_map;
use crate::ConcurrencyModel;
use crate::command::env::*;
use std::time::Duration;

#[test]
fn resolve_core_prefers_cli_over_environment_over_defaults() {
    let env = lookup_map(&[
        ("MINERU_PROCESSING_WINDOW_SIZE", "8"),
        ("MINERU_OFFICIAL_PAGE_CONCURRENCY", "16"),
        ("MINERU_PDF_RENDER_THREADS", "5"),
        ("MINERU_PDF_RENDER_TIMEOUT", "120"),
        ("MINERU_BATCH_SIZE", "4"),
        ("MINERU_VLM_HTTP_CONCURRENCY", "32"),
        ("MINERU_VLM_HTTP_TIMEOUT", "90"),
        ("MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR", "0.75"),
        ("MINERU_MAX_LAYOUT_BLOCKS_PER_PAGE", "300"),
    ]);
    let cli = CoreOverrides {
        processing_window_size: Some(16),
        page_concurrency: Some(24),
        render_workers: Some(6),
        render_timeout: Some(Duration::from_secs(240)),
        batch_size: Some(8),
        http_max_concurrency: Some(64),
        http_timeout: Some(Duration::from_secs(180)),
        http_retry_backoff_factor: Some(0.125),
        ..Default::default()
    };
    let resolved = resolve_core(&env, &cli).unwrap();
    assert_eq!(resolved.route.processing_window_size, 16);
    assert_eq!(resolved.page_concurrency, 24);
    assert_eq!(resolved.route.render_workers, 6);
    assert_eq!(resolved.route.render_timeout, Duration::from_secs(240));
    assert_eq!(resolved.route.max_requests_per_batch, 8);
    assert_eq!(resolved.http.max_concurrency, 64);
    assert_eq!(resolved.http.http_timeout, Duration::from_secs(180));
    assert_eq!(resolved.http.retry_backoff_factor, 0.125);
    // Neither the environment nor the CLI configured a model: the default is classic.
    assert_eq!(resolved.concurrency_model, ConcurrencyModel::Classic);
    // Environment still feeds the knobs the CLI did not configure.
    assert_eq!(resolved.route.max_layout_blocks_per_page, 300);
    assert_eq!(resolved.http.max_keepalive_connections, 20);
    assert_eq!(resolved.route.max_pdf_bytes, 1024 * 1024 * 1024);
}

#[test]
fn resolve_core_explicit_classic_override_resolves_classic() {
    let env = lookup_map(&[("MINERU_OFFICIAL_CONCURRENCY_MODEL", "classic")]);
    let resolved = resolve_core(&env, &CoreOverrides::default()).unwrap();
    assert_eq!(resolved.concurrency_model, ConcurrencyModel::Classic);
    let cli = CoreOverrides {
        concurrency_model: Some(ConcurrencyModel::Classic),
        ..Default::default()
    };
    let resolved = resolve_core(|_| None, &cli).unwrap();
    assert_eq!(resolved.concurrency_model, ConcurrencyModel::Classic);
}

#[test]
fn temperature_retry_resolves_without_mutating_http_config() {
    let environment = lookup_map(&[("MINERU_VLM_TEMPERATURE_RETRY", "true")]);
    assert!(resolve_temperature_retry(&environment, &CoreOverrides::default()).unwrap());
    let cli = CoreOverrides {
        temperature_retry: Some(false),
        ..Default::default()
    };
    assert!(!resolve_temperature_retry(&environment, &cli).unwrap());
    assert!(!resolve_temperature_retry(&|_| None, &CoreOverrides::default()).unwrap());
    assert!(
        resolve_temperature_retry(
            &lookup_map(&[("MINERU_VLM_TEMPERATURE_RETRY", "bad")]),
            &CoreOverrides::default()
        )
        .is_err()
    );
}

#[test]
fn resolve_core_rejects_malformed_environment_even_without_cli() {
    let env = lookup_map(&[("MINERU_PDF_RENDER_TIMEOUT", "1e3")]);
    let error = resolve_core(&env, &CoreOverrides::default()).unwrap_err();
    assert!(error.contains("MINERU_PDF_RENDER_TIMEOUT"), "{error}");
}

/// Renders one resolved knob as its source string for table comparisons.
fn render_knob(resolved: &ResolvedCore, name: &str) -> String {
    let route = &resolved.route;
    match name {
        "MINERU_PROCESSING_WINDOW_SIZE" => route.processing_window_size.to_string(),
        "MINERU_OFFICIAL_PAGE_CONCURRENCY" => resolved.page_concurrency.to_string(),
        "MINERU_OFFICIAL_CONCURRENCY_MODEL" => match resolved.concurrency_model {
            ConcurrencyModel::Classic => "classic".to_owned(),
            ConcurrencyModel::TwoPhase => "two-phase".to_owned(),
        },
        "MINERU_PDF_RENDER_THREADS" => route.render_workers.to_string(),
        "MINERU_PDF_RENDER_TIMEOUT" => route.render_timeout.as_secs().to_string(),
        "MINERU_MAX_PDF_BYTES" => route.max_pdf_bytes.to_string(),
        "MINERU_MAX_PAGES" => route.max_pages.to_string(),
        "MINERU_MAX_PAGE_PIXELS" => route.max_page_pixels.to_string(),
        "MINERU_MAX_RENDERED_IMAGE_BYTES" => route.max_rendered_image_bytes.to_string(),
        "MINERU_MAX_IN_FLIGHT_IMAGE_BYTES" => route.max_in_flight_image_bytes.to_string(),
        "MINERU_MAX_RAW_OUTPUT_BYTES" => route.max_raw_output_bytes.to_string(),
        "MINERU_MAX_LAYOUT_BLOCKS_PER_PAGE" => route.max_layout_blocks_per_page.to_string(),
        "MINERU_MAX_SEMANTIC_REQUESTS_PER_PAGE" => route.max_semantic_requests_per_page.to_string(),
        "MINERU_BATCH_SIZE" => route.max_requests_per_batch.to_string(),
        "MINERU_MAX_ENCODED_REQUEST_BYTES" => route.max_encoded_request_bytes.to_string(),
        "MINERU_MAX_ENCODED_BATCH_BYTES" => route.max_encoded_batch_bytes.to_string(),
        "MINERU_MAX_TOTAL_ASSET_BYTES" => route.max_total_asset_bytes.to_string(),
        "MINERU_MAX_STAGED_TEXT_BYTES" => route.max_staged_text_bytes.to_string(),
        "MINERU_TOTAL_DEADLINE_SECONDS" => route.total_deadline.as_secs().to_string(),
        "MINERU_VLM_HTTP_CONCURRENCY" => resolved.http.max_concurrency.to_string(),
        "MINERU_VLM_HTTP_TIMEOUT" => resolved.http.http_timeout.as_secs().to_string(),
        "MINERU_VLM_CONNECT_TIMEOUT" => resolved.http.connect_timeout.as_secs().to_string(),
        "MINERU_VLM_HTTP_MAX_KEEPALIVE_CONNECTIONS" => {
            resolved.http.max_keepalive_connections.to_string()
        }
        "MINERU_VLM_HTTP_KEEPALIVE_EXPIRY" => resolved.http.keepalive_expiry.as_secs().to_string(),
        "MINERU_VLM_HTTP_MAX_RETRIES" => resolved.http.max_retries.to_string(),
        "MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR" => resolved.http.retry_backoff_factor.to_string(),
        "MINERU_VLM_MAX_IMAGE_BYTES" => resolved.http.max_image_bytes.to_string(),
        "MINERU_VLM_MAX_DECODED_PIXELS" => resolved.http.max_decoded_pixels.to_string(),
        "MINERU_VLM_MAX_IMAGES_PER_REQUEST" => resolved.http.max_images_per_request.to_string(),
        "MINERU_VLM_MAX_REDIRECTS" => resolved.http.max_redirects.to_string(),
        "MINERU_VLM_HTTP_MAX_RESPONSE_BYTES" => resolved.http.max_response_bytes.to_string(),
        _ => unreachable!("unexpected knob {name}"),
    }
}

/// One table-driven test proving precedence `compiled default -> frozen environment ->
/// explicit CLI` and strict malformed-env failure for every newly introduced knob. The
/// expected default string is rendered from the resolved no-config policy so the table
/// cannot drift from the compiled defaults.
#[test]
fn every_core_knob_obeys_default_env_cli_precedence_and_strictness() {
    const TABLE: &[(&str, &str, &str)] = &[
        ("MINERU_PROCESSING_WINDOW_SIZE", "8", "16"),
        ("MINERU_OFFICIAL_PAGE_CONCURRENCY", "9", "24"),
        ("MINERU_OFFICIAL_CONCURRENCY_MODEL", "two-phase", "classic"),
        ("MINERU_PDF_RENDER_THREADS", "5", "6"),
        ("MINERU_PDF_RENDER_TIMEOUT", "120", "240"),
        ("MINERU_MAX_PDF_BYTES", "700", "900"),
        ("MINERU_MAX_PAGES", "999", "1001"),
        ("MINERU_MAX_PAGE_PIXELS", "42", "43"),
        ("MINERU_MAX_RENDERED_IMAGE_BYTES", "44", "45"),
        ("MINERU_MAX_IN_FLIGHT_IMAGE_BYTES", "46", "47"),
        ("MINERU_MAX_RAW_OUTPUT_BYTES", "48", "49"),
        ("MINERU_MAX_LAYOUT_BLOCKS_PER_PAGE", "300", "512"),
        ("MINERU_MAX_SEMANTIC_REQUESTS_PER_PAGE", "129", "130"),
        ("MINERU_BATCH_SIZE", "4", "8"),
        ("MINERU_MAX_ENCODED_REQUEST_BYTES", "131", "132"),
        ("MINERU_MAX_ENCODED_BATCH_BYTES", "133", "134"),
        ("MINERU_MAX_TOTAL_ASSET_BYTES", "135", "136"),
        ("MINERU_MAX_STAGED_TEXT_BYTES", "137", "138"),
        ("MINERU_TOTAL_DEADLINE_SECONDS", "3600", "7200"),
        ("MINERU_VLM_HTTP_CONCURRENCY", "32", "64"),
        ("MINERU_VLM_HTTP_TIMEOUT", "90", "180"),
        ("MINERU_VLM_CONNECT_TIMEOUT", "11", "12"),
        ("MINERU_VLM_HTTP_MAX_KEEPALIVE_CONNECTIONS", "21", "22"),
        ("MINERU_VLM_HTTP_KEEPALIVE_EXPIRY", "15", "25"),
        ("MINERU_VLM_HTTP_MAX_RETRIES", "0", "1"),
        ("MINERU_VLM_HTTP_RETRY_BACKOFF_FACTOR", "0.75", "0.125"),
        ("MINERU_VLM_MAX_IMAGE_BYTES", "139", "140"),
        ("MINERU_VLM_MAX_DECODED_PIXELS", "141", "142"),
        ("MINERU_VLM_MAX_IMAGES_PER_REQUEST", "16", "32"),
        ("MINERU_VLM_MAX_REDIRECTS", "0", "2"),
        ("MINERU_VLM_HTTP_MAX_RESPONSE_BYTES", "143", "144"),
    ];
    let defaults = resolve_core(|_| None, &CoreOverrides::default()).unwrap();
    for (name, env_value, cli_value) in TABLE {
        let env_entry = [(*name, *env_value)];
        let cli_entry = [(*name, *cli_value)];
        let bad_entry = [(*name, "bad")];
        let env_only = lookup_map(&env_entry);
        let cli_only = lookup_map(&cli_entry);
        let cli = parse_core_overrides(&cli_only).unwrap();
        // Compiled default wins when nothing is configured.
        assert_eq!(
            render_knob(
                &resolve_core(|_| None, &CoreOverrides::default()).unwrap(),
                name
            ),
            render_knob(&defaults, name),
            "{name} default"
        );
        // Frozen environment wins over the compiled default.
        assert_eq!(
            render_knob(
                &resolve_core(&env_only, &CoreOverrides::default()).unwrap(),
                name
            ),
            *env_value,
            "{name} environment"
        );
        // Explicit CLI wins over the frozen environment.
        assert_eq!(
            render_knob(&resolve_core(&env_only, &cli).unwrap(), name),
            *cli_value,
            "{name} CLI over environment"
        );
        // Malformed environment values fail before any work.
        let malformed = lookup_map(&bad_entry);
        let error = resolve_core(&malformed, &CoreOverrides::default()).unwrap_err();
        assert!(error.contains(name), "{name}: {error}");
    }
}

#[test]
fn resolve_core_rejects_zero_batch_and_zero_concurrency() {
    for overrides in [
        CoreOverrides {
            batch_size: Some(0),
            ..Default::default()
        },
        CoreOverrides {
            http_max_concurrency: Some(0),
            ..Default::default()
        },
    ] {
        assert!(resolve_core(|_| None, &overrides).is_err());
    }
}

#[test]
fn resolve_core_accepts_values_above_old_ceilings_without_allocation() {
    let cli = CoreOverrides {
        render_workers: Some(1024),
        render_timeout: Some(Duration::from_secs(u64::MAX)),
        processing_window_size: Some(usize::MAX),
        max_pdf_bytes: Some(usize::MAX),
        max_pages: Some(usize::MAX),
        max_page_pixels: Some(u64::MAX),
        max_rendered_image_bytes: Some(usize::MAX),
        max_in_flight_image_bytes: Some(usize::MAX),
        max_raw_output_bytes: Some(usize::MAX),
        max_layout_blocks_per_page: Some(usize::MAX),
        max_semantic_requests_per_page: Some(usize::MAX),
        batch_size: Some(usize::MAX),
        max_encoded_request_bytes: Some(usize::MAX),
        max_encoded_batch_bytes: Some(usize::MAX),
        max_total_asset_bytes: Some(usize::MAX),
        max_staged_text_bytes: Some(usize::MAX),
        total_deadline: Some(Duration::from_secs(u64::MAX)),
        http_max_concurrency: Some(tokio::sync::Semaphore::MAX_PERMITS),
        http_timeout: Some(Duration::from_secs(u64::MAX)),
        connect_timeout: Some(Duration::from_secs(u64::MAX)),
        http_max_keepalive_connections: Some(usize::MAX),
        http_keepalive_expiry: Some(Duration::from_secs(u64::MAX)),
        http_max_retries: Some(usize::MAX),
        http_retry_backoff_factor: Some(f32::MAX),
        max_remote_image_bytes: Some(usize::MAX),
        max_decoded_pixels: Some(u64::MAX),
        max_images_per_request: Some(usize::MAX),
        max_redirects: Some(usize::MAX),
        http_max_response_bytes: Some(usize::MAX),
        ..Default::default()
    };
    let resolved = resolve_core(|_| None, &cli).unwrap();
    assert_eq!(resolved.route.processing_window_size, usize::MAX);
    assert_eq!(resolved.route.render_workers, 1024);
    assert_eq!(
        resolved.http.max_concurrency,
        tokio::sync::Semaphore::MAX_PERMITS
    );
    // Anything above the tokio semaphore capacity is a capacity error, not a silent clamp.
    assert!(
        resolve_core(
            |_| None,
            &CoreOverrides {
                http_max_concurrency: Some(tokio::sync::Semaphore::MAX_PERMITS + 1),
                ..Default::default()
            }
        )
        .is_err()
    );
    // Explicit page concurrency above the semaphore capacity likewise fails at resolution.
    assert!(
        resolve_core(
            |_| None,
            &CoreOverrides {
                page_concurrency: Some(usize::MAX),
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(
        resolve_core(
            |_| None,
            &CoreOverrides {
                page_concurrency: Some(tokio::sync::Semaphore::MAX_PERMITS),
                ..Default::default()
            }
        )
        .is_ok()
    );
}

#[test]
fn boolean_core_knobs_obey_default_env_cli_precedence_and_strictness() {
    for (env_name, cli_value) in [
        ("MINERU_FORMULA_ENABLE", true),
        ("MINERU_TABLE_ENABLE", false),
        ("MINERU_IMAGE_ANALYSIS_ENABLE", true),
        ("MINERU_VL_DEBUG_ENABLE", true),
    ] {
        let env_entry = [(env_name, if cli_value { "true" } else { "false" })];
        let bad_entry = [(env_name, " yes")];
        let env_only = lookup_map(&env_entry);
        let cli = parse_core_overrides(&lookup_map(&[(
            env_name,
            if cli_value { "false" } else { "true" },
        )]))
        .unwrap();
        // Compiled default applies when nothing is configured.
        let default = resolve_core(|_| None, &CoreOverrides::default()).unwrap();
        // Environment beats the compiled default; CLI beats the environment.
        let env_resolved = resolve_core(&env_only, &CoreOverrides::default()).unwrap();
        let cli_resolved = resolve_core(&env_only, &cli).unwrap();
        let route = |resolved: &ResolvedCore| resolved.route.clone();
        let boolean_of = |resolved: &ResolvedCore| match env_name {
            "MINERU_FORMULA_ENABLE" => route(resolved).formula_enable,
            "MINERU_TABLE_ENABLE" => route(resolved).table_enable,
            "MINERU_IMAGE_ANALYSIS_ENABLE" => route(resolved).image_analysis,
            _ => resolved.http.debug,
        };
        match env_name {
            "MINERU_FORMULA_ENABLE" => assert!(route(&default).formula_enable),
            "MINERU_TABLE_ENABLE" => assert!(route(&default).table_enable),
            "MINERU_IMAGE_ANALYSIS_ENABLE" => assert!(route(&default).image_analysis),
            _ => assert!(!default.http.debug),
        }
        assert_eq!(
            boolean_of(&env_resolved),
            cli_value,
            "{env_name} environment"
        );
        assert_eq!(boolean_of(&cli_resolved), !cli_value, "{env_name} CLI");
        // Malformed environment values fail before any work instead of silently being false.
        let malformed = lookup_map(&bad_entry);
        let error = resolve_core(&malformed, &CoreOverrides::default()).unwrap_err();
        assert!(error.contains(env_name), "{env_name}: {error}");
    }
}
