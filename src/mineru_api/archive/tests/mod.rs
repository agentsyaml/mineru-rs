use super::*;
use std::{
    io::{self, Write},
    path::Path,
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

use reqwest::Client;
use tempfile::NamedTempFile;
use tokio::io::AsyncWriteExt;
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use super::download::download_io;
use crate::mineru_api::zip_scan::ScanLimits;

mod commit;
mod extract;
mod paths;

struct PendingWriter;
impl tokio::io::AsyncWrite for PendingWriter {
    fn poll_write(self: Pin<&mut Self>, _: &mut Context<'_>, _: &[u8]) -> Poll<io::Result<usize>> {
        Poll::Pending
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Pending
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Pending
    }
}

#[tokio::test]
async fn download_write_and_flush_share_the_deadline() {
    let mut writer = PendingWriter;
    let deadline = tokio::time::Instant::now() + Duration::from_millis(10);
    assert_eq!(
        download_io("\"task\"", deadline, writer.write_all(b"x"))
            .await
            .unwrap_err(),
        "\"task\" result download timed out"
    );
    assert_eq!(
        download_io("\"task\"", deadline, writer.flush())
            .await
            .unwrap_err(),
        "\"task\" result download timed out"
    );
}

#[tokio::test]
async fn download_rejects_zero_and_overflowing_deadlines() {
    let client = Client::new();
    for timeout in [Duration::ZERO, Duration::MAX] {
        assert_eq!(
            download(
                &client,
                "http://127.0.0.1:1/result",
                "task",
                timeout,
                limits()
            )
            .await
            .unwrap_err(),
            "\"task\" result download timed out"
        );
    }
}

fn limits() -> ArchiveLimits {
    ArchiveLimits {
        max_entries: 8,
        max_compressed_bytes: 1024,
        max_expanded_bytes: 64,
        max_entry_bytes: 32,
        max_ratio: 100,
        scan: ScanLimits::production(8),
    }
}
fn archive(entries: &[(&str, &[u8], CompressionMethod)]) -> DownloadedZip {
    let temp = NamedTempFile::new().unwrap();
    let file = temp.reopen().unwrap();
    let mut writer = ZipWriter::new(file);
    for (name, bytes, method) in entries {
        writer
            .start_file(
                *name,
                SimpleFileOptions::default().compression_method(*method),
            )
            .unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap();
    DownloadedZip(temp)
}

fn metadata(archive: &DownloadedZip) -> (u64, u64, u64) {
    let length = std::fs::metadata(archive.path()).unwrap().len();
    let mut zip = ZipArchive::new(archive.reopen().unwrap()).unwrap();
    let file = zip.by_index(0).unwrap();
    (length, file.size(), file.compressed_size())
}

fn sentinel_output() -> tempfile::TempDir {
    let output = tempfile::tempdir().unwrap();
    std::fs::write(output.path().join("sentinel"), "old").unwrap();
    output
}

fn assert_sentinel_unchanged(archive: &DownloadedZip, output: &tempfile::TempDir) {
    assert!(archive.extract(output.path(), limits()).is_err());
    assert_eq!(
        std::fs::read(output.path().join("sentinel")).unwrap(),
        b"old"
    );
}

fn transaction_artifacts(path: &Path) -> Vec<std::ffi::OsString> {
    std::fs::read_dir(path)
        .unwrap()
        .filter_map(|entry| {
            let name = entry.unwrap().file_name();
            name.to_string_lossy()
                .starts_with(".mineru-archive-")
                .then_some(name)
        })
        .collect()
}

fn patch_u32(bytes: &mut [u8], signature: &[u8; 4], offset: usize, value: u32) {
    let position = bytes
        .windows(4)
        .position(|window| window == signature)
        .unwrap();
    bytes[position + offset..position + offset + 4].copy_from_slice(&value.to_le_bytes());
}
