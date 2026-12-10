use std::{future::Future, time::Duration};

use futures_util::StreamExt;
use reqwest::{Client, Response, StatusCode};
use tempfile::NamedTempFile;
use tokio::io::AsyncWriteExt;

use super::{ArchiveLimits, DownloadedZip};
use crate::error::sanitize_vlm_error_bytes;

const DIAG_BODY_CAP: usize = 64 * 1024;

pub(in crate::mineru_api) async fn download(
    client: &Client,
    result_url: &str,
    task: &str,
    timeout: Duration,
    limits: ArchiveLimits,
) -> Result<DownloadedZip, String> {
    let limits = limits.validate()?;
    let task = sanitize_vlm_error_bytes(
        serde_json::to_string(task).unwrap_or_default().as_bytes(),
        DIAG_BODY_CAP,
    );
    if timeout.is_zero() {
        return Err(format!("{task} result download timed out"));
    }
    let deadline = tokio::time::Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| format!("{task} result download timed out"))?;
    let response = tokio::time::timeout_at(deadline, client.get(result_url).send())
        .await
        .map_err(|_| format!("{task} result download timed out"))?
        .map_err(|_| format!("{task} result download failed"))?;
    if response.status() != StatusCode::OK {
        return Err(http_error(&task, response, deadline).await);
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !content_type
        .to_ascii_lowercase()
        .contains("application/zip")
    {
        return Err(format!(
            "{task} result download has unexpected Content-Type"
        ));
    }
    let temp = NamedTempFile::new().map_err(|_| "unable to create result archive".to_string())?;
    let mut file = tokio::fs::File::from_std(
        temp.reopen()
            .map_err(|_| "unable to open result archive".to_string())?,
    );
    let mut stream = response.bytes_stream();
    let mut total = 0_u64;
    while let Some(chunk) = tokio::time::timeout_at(deadline, stream.next())
        .await
        .map_err(|_| format!("{task} result download timed out"))?
    {
        let chunk = match chunk {
            Ok(chunk) => chunk,
            Err(_) => return Err(format!("{task} result download body failed")),
        };
        total = total
            .checked_add(
                u64::try_from(chunk.len())
                    .map_err(|_| "result archive exceeds compressed size limit")?,
            )
            .filter(|size| *size <= limits.max_compressed_bytes)
            .ok_or_else(|| "result archive exceeds compressed size limit".to_string())?;
        download_io(&task, deadline, file.write_all(&chunk)).await?;
    }
    download_io(&task, deadline, file.flush()).await?;
    Ok(DownloadedZip(temp))
}

pub(super) async fn download_io<T, F>(
    task: &str,
    deadline: tokio::time::Instant,
    operation: F,
) -> Result<T, String>
where
    F: Future<Output = std::io::Result<T>>,
{
    tokio::time::timeout_at(deadline, operation)
        .await
        .map_err(|_| format!("{task} result download timed out"))?
        .map_err(|_| "unable to write result archive".to_string())
}

async fn http_error(task: &str, response: Response, deadline: tokio::time::Instant) -> String {
    let status = response.status();
    let mut stream = response.bytes_stream();
    let mut body = Vec::new();
    loop {
        let next = tokio::time::timeout_at(deadline, stream.next())
            .await
            .map_err(|_| format!("{task} result download timed out"));
        let chunk = match next {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(error) => return error,
        };
        let chunk = match chunk {
            Ok(chunk) => chunk,
            Err(_) => return format!("{task} result download body failed"),
        };
        let remain = DIAG_BODY_CAP.saturating_sub(body.len());
        body.extend_from_slice(&chunk[..chunk.len().min(remain)]);
        if body.len() >= DIAG_BODY_CAP {
            break;
        }
    }
    format!(
        "{task} result download HTTP {status}: {}",
        sanitize_vlm_error_bytes(&body, DIAG_BODY_CAP)
    )
}
