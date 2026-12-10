use super::super::InputDocument;
use bytes::Bytes;
use futures_util::stream;
use reqwest::multipart::Part;
use std::path::Path;
use tokio::io::AsyncReadExt;

pub async fn upload_part(document: &InputDocument, max_input_bytes: u64) -> Result<Part, String> {
    let (file, length) = open_upload(&document.path, max_input_bytes).await?;
    let stream = exact_upload_stream(file, length);
    let filename = format!("{}.{}", document.stem, document.suffix);
    Part::stream_with_length(reqwest::Body::wrap_stream(stream), length)
        .file_name(filename)
        .mime_str(mime_for(&document.path))
        .map_err(|_| "invalid upload MIME type".into())
}

pub async fn open_upload(
    path: &Path,
    max_input_bytes: u64,
) -> Result<(tokio::fs::File, u64), String> {
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|_| "unable to open upload file".to_string())?;
    let metadata = file
        .metadata()
        .await
        .map_err(|_| "unable to inspect upload file".to_string())?;
    if !metadata.is_file() {
        return Err("upload input is not a regular file".into());
    }
    let length = metadata.len();
    if length > max_input_bytes {
        return Err(format!(
            "upload file exceeds configured input limit of {max_input_bytes} bytes"
        ));
    }
    Ok((file, length))
}

pub fn exact_upload_stream(
    file: tokio::fs::File,
    length: u64,
) -> impl futures_util::Stream<Item = Result<Bytes, std::io::Error>> {
    stream::unfold((file, length), |(mut file, remaining)| async move {
        if remaining == 0 {
            let mut probe = [0; 1];
            return match file.read(&mut probe).await {
                Ok(0) => None,
                Ok(_) => Some((
                    Err(std::io::Error::other("upload file grew during read")),
                    (file, 0),
                )),
                Err(error) => Some((Err(error), (file, 0))),
            };
        }
        let mut buffer = vec![0; usize::try_from(remaining.min(64 * 1024)).unwrap_or(64 * 1024)];
        match file.read(&mut buffer).await {
            Ok(0) => Some((
                Err(std::io::Error::other("upload file shrank during read")),
                (file, 0),
            )),
            Ok(read) => {
                buffer.truncate(read);
                let read = u64::try_from(read).expect("read length fits u64");
                Some((Ok(Bytes::from(buffer)), (file, remaining - read)))
            }
            Err(error) => Some((Err(error), (file, 0))),
        }
    })
}
pub fn mime_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "jp2" => "image/jp2",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tiff" | "tif" => "image/tiff",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        _ => "application/octet-stream",
    }
}
