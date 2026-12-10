use crate::helpers::contract;
use serde_json::json;
use std::collections::HashSet;

#[test]
fn protocol_is_independently_implementable() {
    let c = contract();
    let p = &c["protocol"];
    assert_eq!(p["protocol_version"], 2);
    assert_eq!(
        p["protocol_version_source"],
        "mineru/cli/api_protocol.py:2-4"
    );
    let endpoints = p["endpoints"].as_array().unwrap();
    let actual: HashSet<_> = endpoints
        .iter()
        .map(|e| (e["method"].as_str().unwrap(), e["path"].as_str().unwrap()))
        .collect();
    assert_eq!(
        actual,
        HashSet::from([
            ("POST", "/file_parse"),
            ("POST", "/tasks"),
            ("GET", "/tasks/{task_id}"),
            ("GET", "/tasks/{task_id}/result"),
            ("GET", "/health")
        ])
    );
    assert_eq!(actual.len(), endpoints.len());
    assert_eq!(p["health"]["required"]["status"], "healthy");
    assert_eq!(p["health"]["required"]["protocol_version"], 2);
    assert_eq!(
        p["health"]["required"]["max_concurrent_requests"],
        "positive integer"
    );
    assert_eq!(p["health"]["required"]["processing_window_size"], "integer");
    assert_eq!(
        p["health"]["processing_window_normalization"],
        "max(1, processing_window_size)"
    );
    assert_eq!(p["multipart"]["required_files_field"], "files");
    assert_eq!(
        p["multipart"]["defaults"],
        json!({
            "lang_list": ["ch"], "backend": "hybrid-engine", "effort": "medium",
            "parse_method": "auto", "formula_enable": true, "table_enable": true,
            "image_analysis": true, "server_url": null, "return_md": true,
            "return_middle_json": false, "return_model_output": false,
            "return_content_list": false, "return_images": false,
            "response_format_zip": false, "return_original_file": false,
            "client_side_output_generation": false, "start_page_id": 0, "end_page_id": 99999
        })
    );
    assert_eq!(
        p["multipart"]["none_mapping"],
        json!({"end_page_id": 99999, "server_url": "omitted"})
    );
    assert_eq!(
        p["multipart"]["return_original_file"],
        "effective only when response_format_zip=true"
    );
    assert_eq!(
        p["multipart"]["client_side_output_generation_mutation"],
        json!({"return_md": false, "return_middle_json": true, "return_model_output": true, "return_content_list": false, "return_images": true})
    );
    assert_eq!(
        p["multipart"]["source"],
        "mineru/cli/api_request.py:92-254; mineru/cli/backend_options.py:11; mineru/cli/api_client.py:805-848"
    );
    assert_eq!(
        p["public_http_client_security"]["reject_when"],
        "publicly bound and not explicitly allowed, with backend ending -http-client or nonblank server_url after strip"
    );
    assert_eq!(p["public_http_client_security"]["status_code"], 400);
    assert_eq!(
        p["public_http_client_security"]["bypass_when"],
        "non-public bind or explicit allow"
    );
    assert_eq!(
        p["public_http_client_security"]["source"],
        "mineru/cli/api_request.py:214-225; mineru/cli/public_http_client_policy.py:27-37"
    );
    assert_eq!(
        p["canonical_client_submission"]["caller_selected"],
        json!([
            "lang",
            "backend",
            "method",
            "formula_enable",
            "table_enable",
            "image_analysis",
            "server_url",
            "start_page_id",
            "end_page_id",
            "effort",
            "client_side_output_generation"
        ])
    );
    assert_eq!(
        p["canonical_client_submission"]["mappings"],
        json!({"lang": "lang_list=[lang]", "method": "parse_method"})
    );
    assert_eq!(
        p["canonical_client_submission"]["always"],
        json!({"return_middle_json": true, "return_model_output": true, "return_images": true, "response_format_zip": true, "return_original_file": true, "client_side_output_generation": "caller-selected bool serialized"})
    );
    assert_eq!(
        p["canonical_client_submission"]["conditional"],
        json!({"return_md": "!client_side_output_generation", "return_content_list": "!client_side_output_generation"})
    );
    assert_eq!(
        p["canonical_client_submission"]["source"],
        "mineru/cli/client.py:667-702; mineru/cli/api_client.py:805-848"
    );
    assert_eq!(
        p["sync_zip"]["headers_only_when_zip"],
        json!([
            "X-MinerU-Task-Id",
            "X-MinerU-Task-Status",
            "X-MinerU-Task-Status-Url",
            "X-MinerU-Task-Result-Url"
        ])
    );
    assert_eq!(p["sync_zip"]["source"], "mineru/cli/fast_api.py:695-722");
    assert_eq!(
        p["task_payload"]["fields"],
        json!([
            "task_id",
            "status",
            "backend",
            "file_names",
            "created_at",
            "started_at",
            "completed_at",
            "error",
            "status_url",
            "result_url"
        ])
    );
    assert_eq!(
        p["task_payload"]["optional"],
        json!({"queued_ahead": "integer when supplied"})
    );
    assert_eq!(
        p["task_payload"]["source"],
        "mineru/cli/fast_api.py:173-196; mineru/cli/api_client.py:900-933"
    );
    assert_eq!(p["async_submission"]["method"], "POST");
    assert_eq!(p["async_submission"]["path"], "/tasks");
    assert_eq!(p["async_submission"]["status_code"], 202);
    assert_eq!(
        p["async_submission"]["response"],
        "status payload plus message=Task submitted successfully"
    );
    assert_eq!(
        p["async_submission"]["client_requires"],
        json!(["string task_id", "string status_url", "string result_url"])
    );
    assert_eq!(
        p["async_submission"]["file_names"],
        "tuple only for list[str], otherwise empty"
    );
    assert_eq!(
        p["async_submission"]["queued_ahead"],
        "non-integer becomes None"
    );
    assert_eq!(
        p["async_submission"]["source"],
        "mineru/cli/fast_api.py:685-692,1276-1293; mineru/cli/api_client.py:864-933"
    );
    assert_eq!(
        p["task_concurrency"]["formula"],
        "min(client, server, task_count)"
    );
    assert_eq!(p["task_concurrency"]["macos_server"], 1);
    assert_eq!(
        p["task_concurrency"]["local"],
        "temporary local API uses server health limit directly"
    );
    assert_eq!(
        p["task_concurrency"]["remote"],
        "explicit API uses min(client limit, server health limit)"
    );
    assert_eq!(
        p["task_concurrency"]["source"],
        "mineru/cli/client.py:950-984; mineru/cli/router.py:807-824"
    );
    assert_eq!(
        p["task_planning"]["pipeline"],
        json!([
            "sort by effective pages descending with original-order ties",
            "oversized document is a singleton",
            "place only in eligible existing bins",
            "choose least total pages then smallest bin index",
            "reindex after packing"
        ])
    );
    assert_eq!(p["task_planning"]["vlm_hybrid"], "one document per task");
    assert_eq!(p["task_planning"]["source"], "mineru/cli/client.py:609-664");
    assert_eq!(
        p["tty_live_renderer"]["enabled_when"],
        "explicit api_url and stderr is a TTY"
    );
    assert_eq!(
        p["tty_live_renderer"]["disabled_when"],
        "no explicit api_url or non-TTY stderr"
    );
    assert_eq!(
        p["tty_live_renderer"]["source"],
        "mineru/cli/client.py:292-301"
    );
    assert_eq!(p["status"]["active"], json!(["pending", "processing"]));
    assert_eq!(p["status"]["success"], "completed");
    assert_eq!(
        p["status"]["failure"],
        "any other returned status immediately errors"
    );
    assert_eq!(
        p["status"]["queued_ahead"],
        "retained only if integer while active; renderer shows ahead only while pending"
    );
    assert_eq!(
        p["status"]["source"],
        "mineru/cli/api_client.py:936-991; mineru/cli/client.py:292-301"
    );
    assert_eq!(
        p["zip_safety"]["reject"],
        json!([
            "absolute paths",
            ".. path components",
            "destination escapes"
        ])
    );
    assert_eq!(
        p["zip_safety"]["source"],
        "mineru/cli/api_client.py:994-1065"
    );
    assert_eq!(
        p["health"]["source"],
        "mineru/cli/api_client.py:729-758; mineru/cli/fast_api.py:1377-1392"
    );
    assert_eq!(p["processing_window"]["default_pages"], 64);
    assert_eq!(
        p["processing_window"]["invalid"],
        "invalid integer falls back; minimum 1"
    );
    assert_eq!(
        p["processing_window"]["operation"],
        "sequential contiguous windows within one document; each window performs one ordered batch extraction operation"
    );
    assert_eq!(
        p["processing_window"]["vlm"],
        "batch_two_step_extract per window"
    );
    assert_eq!(
        p["processing_window"]["hybrid"],
        "medium batch_extract_with_layout or high batch_two_step_extract per window"
    );
    assert_eq!(
        p["processing_window"]["distinct_from"],
        "model batch ratio and API task concurrency"
    );
    assert_eq!(
        p["processing_window"]["source"],
        "mineru/utils/config_reader.py:158-174; mineru/backend/vlm/vlm_analyze.py:446-500,546-599; mineru/backend/hybrid/hybrid_analyze.py:924-1060,1132-1275"
    );
}
