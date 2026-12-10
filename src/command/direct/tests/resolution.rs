use super::*;

#[test]
fn boolean_route_resolution_is_strict_default_env_cli() {
    // Strict env beats the compiled default; the legacy `--no-*` force only when present.
    let env_values = HashMap::from([
        ("MINERU_FORMULA_ENABLE", OsString::from("false")),
        ("MINERU_TABLE_ENABLE", OsString::from("TrUe")),
    ]);
    let env = crate::command::Environment::from_values(env_values);
    let options = DirectOptions {
        no_formula: None,
        no_table: None,
        no_image_analysis: None,
        ..test_options()
    };
    let resolved = resolved_route(&options, &env, &crate::command::RunOverrides::default())
        .expect("strict booleans resolve");
    assert!(!resolved.route.formula_enable);
    assert!(resolved.route.table_enable);
    assert!(resolved.route.image_analysis);

    // An explicit legacy `--no-*` value is the surface's CLI and wins over env.
    let forced = DirectOptions {
        no_formula: Some(true),
        ..test_options()
    };
    let resolved = resolved_route(&forced, &env, &crate::command::RunOverrides::default())
        .expect("strict booleans resolve");
    assert!(!resolved.route.formula_enable);
}

#[cfg(unix)]
#[test]
fn boolean_route_env_rejects_non_utf8_values() {
    use std::os::unix::ffi::OsStringExt;

    let env = crate::command::Environment::from_values(HashMap::from([(
        "MINERU_FORMULA_ENABLE",
        OsString::from_vec(vec![0xff]),
    )]));
    let options = DirectOptions {
        no_formula: None,
        ..test_options()
    };
    let error = resolved_route(&options, &env, &crate::command::RunOverrides::default())
        .expect_err("non-UTF-8 boolean fails before work");
    assert!(
        error.to_string().contains("MINERU_FORMULA_ENABLE"),
        "{error}"
    );
}

#[test]
fn strict_core_resolution_errors_before_work() {
    // Malformed or zero-where-invalid frozen environment values fail resolution instead of
    // falling back silently.
    let env = crate::command::Environment::from_values(HashMap::from([(
        "MINERU_PDF_RENDER_TIMEOUT",
        OsString::from("1e3"),
    )]));
    let error =
        crate::command::env::resolve_core(|name| env.os(name), &Default::default()).unwrap_err();
    assert!(error.contains("MINERU_PDF_RENDER_TIMEOUT"), "{error}");
    let env = crate::command::Environment::from_values(HashMap::from([(
        "MINERU_PROCESSING_WINDOW_SIZE",
        OsString::from("0"),
    )]));
    assert!(crate::command::env::resolve_core(|name| env.os(name), &Default::default()).is_err());
}

#[test]
fn document_limits_derive_resident_caps_but_never_shrink_explicit_values() {
    // A small output budget derives small resident caps.
    let policy = crate::DocumentLimitPolicy::new(4, 4, 1024).unwrap();
    // (raw = staged = 1024/4 = 256, assets = 1024, encoded = 4)

    // Compiled defaults are legitimately capped by the aggregate derivation.
    let mut route = OfficialPdfOptions::default();
    let core = crate::command::env::CoreOverrides::default();
    apply_document_limits(&mut route, policy, &core).unwrap();
    assert_eq!(route.max_raw_output_bytes, 256);
    assert_eq!(route.max_staged_text_bytes, 256);
    assert_eq!(route.max_total_asset_bytes, 1024);
    assert_eq!(route.max_encoded_document_bytes, 4);
    assert_eq!(
        route.max_encoded_document_bytes,
        policy.max_encoded_document_bytes as usize
    );

    // An explicit resident value the derivation would shrink is an error, not a silent min().
    // The route already carries the applied explicit value, mirroring the resolved flow.
    let core = crate::command::env::CoreOverrides {
        max_raw_output_bytes: Some(1 << 20),
        ..Default::default()
    };
    let route = OfficialPdfOptions {
        max_raw_output_bytes: 1 << 20,
        ..OfficialPdfOptions::default()
    };
    let error = apply_document_limits(&mut route.clone(), policy, &core).unwrap_err();
    assert!(
        error.to_string().contains("MINERU_MAX_RAW_OUTPUT_BYTES"),
        "{error}"
    );

    // An explicit value that fits the derived budget is preserved exactly.
    let core = crate::command::env::CoreOverrides {
        max_staged_text_bytes: Some(128),
        ..Default::default()
    };
    let mut route = OfficialPdfOptions {
        max_staged_text_bytes: 128,
        ..OfficialPdfOptions::default()
    };
    apply_document_limits(&mut route, policy, &core).unwrap();
    assert_eq!(route.max_staged_text_bytes, 128);
}
