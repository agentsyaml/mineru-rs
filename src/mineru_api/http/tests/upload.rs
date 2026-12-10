use super::*;

async fn collect_upload(path: &Path, cap: u64) -> Result<Vec<u8>, String> {
    let (file, length) = open_upload(path, cap).await?;
    let mut stream = Box::pin(exact_upload_stream(file, length));
    let mut output = Vec::new();
    while let Some(chunk) = stream.next().await {
        output.extend_from_slice(&chunk.map_err(|error| error.to_string())?);
    }
    Ok(output)
}

#[tokio::test]
async fn exact_upload_stream_admits_exact_and_rejects_plus_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.pdf");
    std::fs::write(&path, b"abcd").unwrap();
    assert_eq!(collect_upload(&path, 4).await.unwrap(), b"abcd");
    assert_eq!(
        open_upload(&path, 3).await.unwrap_err(),
        "upload file exceeds configured input limit of 3 bytes"
    );
}

#[tokio::test]
async fn exact_upload_stream_keeps_open_descriptor_and_detects_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.pdf");
    std::fs::write(&path, b"old").unwrap();
    let (file, length) = open_upload(&path, 3).await.unwrap();
    std::fs::rename(&path, dir.path().join("old.pdf")).unwrap();
    std::fs::write(&path, b"new").unwrap();
    let bytes = exact_upload_stream(file, length).collect::<Vec<_>>().await;
    assert_eq!(bytes[0].as_ref().unwrap().as_ref(), b"old");

    let (file, length) = open_upload(&path, 3).await.unwrap();
    std::fs::write(&path, b"grow").unwrap();
    let values = exact_upload_stream(file, length).collect::<Vec<_>>().await;
    assert_eq!(
        values.last().unwrap().as_ref().unwrap_err().to_string(),
        "upload file grew during read"
    );

    std::fs::write(&path, b"long").unwrap();
    let (file, length) = open_upload(&path, 4).await.unwrap();
    std::fs::write(&path, b"x").unwrap();
    let values = exact_upload_stream(file, length).collect::<Vec<_>>().await;
    assert_eq!(
        values.last().unwrap().as_ref().unwrap_err().to_string(),
        "upload file shrank during read"
    );
}
#[tokio::test]
async fn submit_writes_ordered_multipart_parts() {
    use axum::{
        body::to_bytes,
        extract::{Request, State},
        routing::post,
    };
    use std::{path::PathBuf, sync::Mutex};
    let captured = Arc::new(Mutex::new(Vec::<(String, Vec<u8>)>::new()));
    let state = captured.clone();
    let app =
        Router::new()
            .route(
                "/tasks",
                post(
                    |State(state): State<Arc<Mutex<Vec<(String, Vec<u8>)>>>>,
                     request: Request| async move {
                        let base = format!(
                            "http://{}",
                            request.headers().get("host").unwrap().to_str().unwrap()
                        );
                        let content_type = request
                            .headers()
                            .get("content-type")
                            .unwrap()
                            .to_str()
                            .unwrap()
                            .to_owned();
                        let body = to_bytes(request.into_body(), 1024 * 1024)
                            .await
                            .unwrap()
                            .to_vec();
                        state.lock().unwrap().push((content_type, body));
                        (
                            StatusCode::ACCEPTED,
                            Json(json!({"task_id":"","status_url":format!("{base}/status"),"result_url":format!("{base}/result")})),
                        )
                    },
                ),
            )
            .with_state(state);
    let base = server(app).await;
    let directory = tempfile::tempdir().unwrap();
    let mut documents = Vec::new();
    let expected = [
        ("pdf", "application/pdf"),
        ("png", "image/png"),
        ("jpeg", "image/jpeg"),
        ("jp2", "image/jp2"),
        ("webp", "image/webp"),
        ("gif", "image/gif"),
        ("bmp", "image/bmp"),
        ("jpg", "image/jpeg"),
        ("tiff", "image/tiff"),
        (
            "docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        ),
        (
            "pptx",
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        ),
        (
            "xlsx",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ),
    ];
    for (index, (suffix, _)) in expected.iter().enumerate() {
        let path = directory.path().join(format!("source.{suffix}"));
        std::fs::write(&path, format!("bytes-{suffix}")).unwrap();
        documents.push(InputDocument {
            path: PathBuf::from(&path),
            suffix: (*suffix).into(),
            stem: format!("normalized-{index}"),
            effective_pages: 1,
            order: index,
        });
    }
    MineruApiClient::new(&base)
        .unwrap()
        .submit(&RemoteOptions::default(), &documents)
        .await
        .unwrap();
    let (content_type, body) = captured.lock().unwrap().pop().unwrap();
    let boundary = content_type
        .strip_prefix("multipart/form-data; boundary=")
        .unwrap();
    let delimiter = format!("--{boundary}\r\n");
    let body = String::from_utf8(body).unwrap();
    let body = body
        .strip_suffix(&format!("\r\n--{boundary}--\r\n"))
        .unwrap();
    let parts: Vec<_> = body
        .split(&delimiter)
        .skip(1)
        .map(|part| part.strip_suffix("\r\n").unwrap_or(part))
        .take_while(|part| *part != format!("--{boundary}--\r\n"))
        .collect();
    assert_eq!(
        parts.len(),
        request_form(&RemoteOptions::default()).len() + 12
    );
    for ((key, value), part) in request_form(&RemoteOptions::default()).iter().zip(&parts) {
        assert_eq!(
            *part,
            format!("Content-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}")
        );
    }
    for ((index, (suffix, mime)), part) in expected
        .iter()
        .enumerate()
        .zip(&parts[request_form(&RemoteOptions::default()).len()..])
    {
        assert_eq!(
            *part,
            format!(
                "Content-Disposition: form-data; name=\"files\"; filename=\"normalized-{index}.{suffix}\"\r\nContent-Type: {mime}\r\n\r\nbytes-{suffix}"
            )
        );
    }
}
