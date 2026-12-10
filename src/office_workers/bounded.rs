use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};

pub(super) fn managed_timeout(remaining_route_deadline: Duration, wall: Duration) -> Duration {
    remaining_route_deadline.min(wall)
}
pub(super) enum ReadCapError {
    TooLarge,
    Io,
}
pub(super) struct Stderr {
    pub(super) bytes: Vec<u8>,
}
pub(super) async fn read_stdout_cap(
    reader: &mut (impl AsyncRead + Unpin),
    cap: usize,
) -> Result<Vec<u8>, ReadCapError> {
    let mut bytes = Vec::new();
    let mut buf = [0; 8192];
    loop {
        let n = reader.read(&mut buf).await.map_err(|_| ReadCapError::Io)?;
        if n == 0 {
            return Ok(bytes);
        }
        let next = bytes.len().checked_add(n).ok_or(ReadCapError::TooLarge)?;
        if next > cap {
            return Err(ReadCapError::TooLarge);
        }
        bytes.extend_from_slice(&buf[..n]);
    }
}
pub(super) async fn read_stderr_cap(
    reader: &mut (impl AsyncRead + Unpin),
    cap: usize,
) -> Result<Stderr, ReadCapError> {
    let mut bytes = Vec::new();
    let mut buf = [0; 8192];
    loop {
        let n = reader.read(&mut buf).await.map_err(|_| ReadCapError::Io)?;
        if n == 0 {
            return Ok(Stderr { bytes });
        }
        let keep = cap.saturating_sub(bytes.len()).min(n);
        bytes.extend_from_slice(&buf[..keep]);
    }
}
pub(super) fn sanitize(bytes: &[u8], cap: usize) -> String {
    let mut text = crate::error::sanitize_vlm_error_bytes(bytes, cap)
        .chars()
        .filter(|character| !character.is_control() || matches!(character, '\n' | '\t'))
        .collect::<String>();
    if text.len() > cap {
        let mut end = 0;
        for (start, character) in text.char_indices() {
            let next = start + character.len_utf8();
            if next > cap {
                break;
            }
            end = next;
        }
        text.truncate(end);
    }
    if text.is_empty() {
        "child failed".into()
    } else {
        text
    }
}
