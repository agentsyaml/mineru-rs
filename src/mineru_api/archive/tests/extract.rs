use super::*;
use std::path::PathBuf;

use super::super::limits::ratio_exceeded;

use tempfile::NamedTempFile;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

#[test]
fn extracts_directory_stored_deflated_unicode_and_overwrites() {
    let temp = NamedTempFile::new().unwrap();
    let file = temp.reopen().unwrap();
    let mut writer = ZipWriter::new(file);
    writer
        .add_directory(
            "nested/",
            SimpleFileOptions::default().unix_permissions(0o040755),
        )
        .unwrap();
    writer
        .start_file(
            "nested/é.txt",
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )
        .unwrap();
    writer.write_all(b"stored").unwrap();
    writer
        .start_file(
            "new.txt",
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
        )
        .unwrap();
    writer.write_all(b"deflated").unwrap();
    writer.finish().unwrap();
    let archive = DownloadedZip(temp);
    let output = tempfile::tempdir().unwrap();
    std::fs::create_dir(output.path().join("nested")).unwrap();
    std::fs::write(output.path().join("new.txt"), "old").unwrap();
    archive.extract(output.path(), limits()).unwrap();
    assert_eq!(
        std::fs::read(output.path().join("nested/é.txt")).unwrap(),
        b"stored"
    );
    assert_eq!(
        std::fs::read(output.path().join("new.txt")).unwrap(),
        b"deflated"
    );
    assert!(transaction_artifacts(output.path()).is_empty());
}

#[test]
fn ordered_archives_overlay_duplicate_files_and_merge_directories() {
    let output = tempfile::tempdir().unwrap();
    archive(&[
        ("merged/a", b"first", CompressionMethod::Stored),
        ("merged/keep", b"keep", CompressionMethod::Stored),
    ])
    .extract(output.path(), limits())
    .unwrap();
    archive(&[
        ("merged/a", b"second", CompressionMethod::Stored),
        ("merged/b", b"new", CompressionMethod::Stored),
    ])
    .extract(output.path(), limits())
    .unwrap();

    assert_eq!(
        std::fs::read(output.path().join("merged/a")).unwrap(),
        b"second"
    );
    assert_eq!(
        std::fs::read(output.path().join("merged/b")).unwrap(),
        b"new"
    );
    assert_eq!(
        std::fs::read(output.path().join("merged/keep")).unwrap(),
        b"keep"
    );
    assert!(transaction_artifacts(output.path()).is_empty());
}

#[test]
fn extracts_to_a_missing_relative_destination_root() {
    let archive = archive(&[("file", b"contents", CompressionMethod::Stored)]);
    let holder = tempfile::Builder::new()
        .prefix("archive-relative-")
        .tempdir_in(".")
        .unwrap();
    let relative = PathBuf::from(holder.path().file_name().unwrap());
    drop(holder);
    archive.extract(&relative, limits()).unwrap();
    assert_eq!(std::fs::read(relative.join("file")).unwrap(), b"contents");
    std::fs::remove_dir_all(relative).unwrap();
}

#[cfg(windows)]
#[test]
fn preflight_creates_fresh_absolute_output_root() {
    let holder = tempfile::tempdir().unwrap();
    let output = holder.path().join("fresh");
    assert!(output.is_absolute());
    preflight_output_root(&output).unwrap();
    assert!(output.is_dir());
}

#[cfg(target_os = "macos")]
#[test]
fn extracts_through_private_tmp_alias() {
    let output = tempfile::tempdir_in("/tmp").unwrap();
    archive(&[("file", b"contents", CompressionMethod::Stored)])
        .extract(output.path(), limits())
        .unwrap();
    assert_eq!(
        std::fs::read(output.path().join("file")).unwrap(),
        b"contents"
    );
}

#[test]
fn max_entries_boundary_and_plus_one() {
    let entries = [
        ("one", b"a".as_slice(), CompressionMethod::Stored),
        ("two", b"b".as_slice(), CompressionMethod::Stored),
    ];
    let mut exact = limits();
    exact.max_entries = 2;
    exact.scan.max_entries = 2;
    assert!(
        archive(&entries)
            .extract(tempfile::tempdir().unwrap().path(), exact)
            .is_ok()
    );
    let mut over = exact;
    over.max_entries = 1;
    over.scan.max_entries = 1;
    assert!(
        archive(&entries)
            .extract(tempfile::tempdir().unwrap().path(), over)
            .is_err()
    );
}

#[test]
fn max_entry_bytes_boundary_and_plus_one() {
    let archive = archive(&[("file", b"abc", CompressionMethod::Stored)]);
    let mut exact = limits();
    exact.max_entry_bytes = 3;
    assert!(
        archive
            .extract(tempfile::tempdir().unwrap().path(), exact)
            .is_ok()
    );
    exact.max_entry_bytes = 2;
    assert!(
        archive
            .extract(tempfile::tempdir().unwrap().path(), exact)
            .is_err()
    );
}

#[test]
fn max_expanded_bytes_boundary_and_plus_one() {
    let archive = archive(&[
        ("one", b"abc".as_slice(), CompressionMethod::Stored),
        ("two", b"de".as_slice(), CompressionMethod::Stored),
    ]);
    let mut exact = limits();
    exact.max_expanded_bytes = 5;
    assert!(
        archive
            .extract(tempfile::tempdir().unwrap().path(), exact)
            .is_ok()
    );
    exact.max_expanded_bytes = 4;
    assert!(
        archive
            .extract(tempfile::tempdir().unwrap().path(), exact)
            .is_err()
    );
}

#[test]
fn archive_limit_failure_publishes_nothing() {
    let output = sentinel_output();
    let candidate = archive(&[
        ("sentinel", b"new", CompressionMethod::Stored),
        ("new", b"too large", CompressionMethod::Stored),
    ]);
    let mut limited = limits();
    limited.max_expanded_bytes = 3;

    assert!(candidate.extract(output.path(), limited).is_err());
    assert_eq!(
        std::fs::read(output.path().join("sentinel")).unwrap(),
        b"old"
    );
    assert!(!output.path().join("new").exists());
    assert!(transaction_artifacts(output.path()).is_empty());
}

#[test]
fn max_compressed_bytes_boundary_and_plus_one() {
    let archive = archive(&[("file", b"abc", CompressionMethod::Stored)]);
    let mut exact = limits();
    exact.max_compressed_bytes = std::fs::metadata(archive.path()).unwrap().len();
    assert!(
        archive
            .extract(tempfile::tempdir().unwrap().path(), exact)
            .is_ok()
    );
    exact.max_compressed_bytes -= 1;
    assert!(
        archive
            .extract(tempfile::tempdir().unwrap().path(), exact)
            .is_err()
    );
}

#[test]
fn per_entry_ratio_boundary_and_plus_one() {
    let archive = archive(&[("file", &[b'a'; 4096], CompressionMethod::Deflated)]);
    let (_, size, packed) = metadata(&archive);
    let mut exact = limits();
    exact.max_entry_bytes = size;
    exact.max_expanded_bytes = size;
    exact.max_ratio = size.div_ceil(packed);
    let result = archive.extract(tempfile::tempdir().unwrap().path(), exact);
    assert!(result.is_ok(), "{result:?}");
    exact.max_ratio -= 1;
    assert!(
        archive
            .extract(tempfile::tempdir().unwrap().path(), exact)
            .is_err()
    );
}

#[test]
fn ratio_helper_has_exact_boundary_and_plus_one() {
    // Aggregate checks are defense in depth: per-entry checks imply them.
    assert!(!ratio_exceeded(100, 10, 10).unwrap());
    assert!(ratio_exceeded(101, 10, 10).unwrap());
    assert!(ratio_exceeded(1, 0, 10).unwrap());
    assert!(ratio_exceeded(0, 0, 10).unwrap() == false);
}

#[test]
fn truncated_archive_fails_before_sentinel_is_overwritten() {
    let archive = archive(&[("sentinel", b"replacement", CompressionMethod::Stored)]);
    let mut bytes = std::fs::read(archive.path()).unwrap();
    bytes.truncate(bytes.len() - 10);
    std::fs::write(archive.path(), bytes).unwrap();
    let output = sentinel_output();
    assert_sentinel_unchanged(&archive, &output);
}

#[test]
fn scanner_rejection_precedes_destination_creation() {
    let archive = archive(&[("file", b"contents", CompressionMethod::Stored)]);
    let mut bytes = std::fs::read(archive.path()).unwrap();
    bytes.splice(0..0, b"prefix".iter().copied());
    std::fs::write(archive.path(), bytes).unwrap();
    let parent = tempfile::tempdir().unwrap();
    let missing = parent.path().join("missing");
    assert!(archive.extract(&missing, limits()).is_err());
    assert!(!missing.exists());
    let output = sentinel_output();
    assert_sentinel_unchanged(&archive, &output);
}

#[test]
fn corrupt_payload_fails_before_sentinel_is_overwritten() {
    let archive = archive(&[("sentinel", b"replacement", CompressionMethod::Stored)]);
    let mut bytes = std::fs::read(archive.path()).unwrap();
    let position = bytes.windows(11).position(|v| v == b"replacement").unwrap();
    bytes[position] ^= 1;
    std::fs::write(archive.path(), bytes).unwrap();
    let output = sentinel_output();
    assert_sentinel_unchanged(&archive, &output);
}

#[test]
fn forged_size_metadata_fails_before_sentinel_is_overwritten() {
    let archive = archive(&[("sentinel", b"replacement", CompressionMethod::Stored)]);
    let mut bytes = std::fs::read(archive.path()).unwrap();
    patch_u32(&mut bytes, b"PK\x01\x02", 24, 1);
    std::fs::write(archive.path(), bytes).unwrap();
    let output = sentinel_output();
    assert_sentinel_unchanged(&archive, &output);
}

#[test]
fn invalid_or_overflowing_limits_return_errors_without_panicking() {
    let archive = archive(&[("file", b"x", CompressionMethod::Stored)]);
    for invalid in [
        ArchiveLimits {
            max_entries: 0,
            ..limits()
        },
        ArchiveLimits {
            max_compressed_bytes: 0,
            ..limits()
        },
        ArchiveLimits {
            max_expanded_bytes: 0,
            ..limits()
        },
        ArchiveLimits {
            max_entry_bytes: 0,
            ..limits()
        },
        ArchiveLimits {
            max_ratio: 0,
            ..limits()
        },
        ArchiveLimits {
            max_entry_bytes: u64::MAX,
            max_ratio: 2,
            ..limits()
        },
    ] {
        assert!(
            archive
                .extract(tempfile::tempdir().unwrap().path(), invalid)
                .is_err()
        );
    }
}
