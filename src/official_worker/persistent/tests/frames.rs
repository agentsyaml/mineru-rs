use super::*;

#[test]
fn sdk_persistent_frames_keep_startup_and_request_vlm_values_separate() {
    use super::super::protocol::{
        persistent_capabilities, persistent_request_frame, persistent_start_frame,
    };
    let config = OfficialSessionConfig::new(
        None,
        None,
        Some("startup-key".into()),
        Some("startup-model".into()),
    )
    .unwrap();
    let request = OfficialRequest::new(
        "flash".into(),
        "auto".into(),
        true,
        Some("1,3-5,9".into()),
        Some("https://request/v1".into()),
        Some("startup-key".into()),
        Some("startup-model".into()),
        None,
        None,
        1024,
        PathBuf::from("input.csv"),
        PathBuf::from("bundle"),
    );
    assert!(config.matches_request(&request).is_ok());
    let startup = persistent_start_frame(&config);
    let request_frame = persistent_request_frame(&request, &config, 1);
    assert_eq!(startup["vlm_api_key"], "startup-key");
    assert_eq!(startup["vlm_model"], "startup-model");
    assert_eq!(request_frame["vlm_api_key"], "startup-key");
    assert_eq!(request_frame["vlm_model"], "startup-model");
    assert_eq!(request_frame["vlm_server_url"], "https://request/v1");
    assert_eq!(request_frame["page_range"], "1,3-5,9");
    assert_eq!(startup["capabilities"], persistent_capabilities(&config));

    let sdk = OfficialSessionConfig::for_official_sdk(None, None).unwrap();
    let mut sdk_request = OfficialRequest::new(
        "flash".into(),
        "auto".into(),
        true,
        None,
        None,
        Some("request-key".into()),
        Some("request-model".into()),
        None,
        None,
        1024,
        PathBuf::from("input.csv"),
        PathBuf::from("bundle"),
    );
    sdk_request.official_vlm_config = Some(
        serde_json::json!({"engine":"auto","server_url":"","api_key":"request-key","model":"request-model","http_timeout":600,"max_concurrency":100}),
    );
    sdk_request.source_context = Some(
        serde_json::json!({"source_uri":null,"local_resource_root":null,"transport_encoding":null}),
    );
    assert!(sdk.matches_request(&sdk_request).is_ok());
    let sdk_start = persistent_start_frame(&sdk);
    let sdk_frame = persistent_request_frame(&sdk_request, &sdk, 1);
    assert!(sdk_start["vlm_api_key"].is_null());
    assert_eq!(sdk_frame["vlm_api_key"], "request-key");
    assert_eq!(sdk_frame["official_vlm_config"]["max_concurrency"], 100);
    assert!(sdk_frame["source_context"]["local_resource_root"].is_null());
    let formats = serde_json::json!([
        "pdf", "png", "jpg", "jpeg", "webp", "gif", "bmp", "tiff", "jp2", "doc", "docx", "ppt",
        "pptx", "xls", "xlsx", "rtf", "odt", "ods", "odp", "html", "htm", "shtml", "mhtml", "mht",
        "csv", "tsv", "epub", "ofd"
    ]);
    assert_eq!(persistent_capabilities(&sdk)["input_formats"], formats);
    assert_eq!(sdk_start["capabilities"]["input_formats"], formats);
}
