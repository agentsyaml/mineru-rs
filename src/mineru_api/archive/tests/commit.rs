use super::*;
use std::{io::Write, path::Path, sync::atomic::Ordering};

#[cfg(unix)]
use std::os::unix::fs::symlink;

use zip::CompressionMethod;

use super::super::{
    files::{create_temp_file, publish_file, write_temp_file},
    output::output_root,
};

#[test]
fn commit_failure_rolls_back_the_complete_overlay() {
    let output = tempfile::tempdir().unwrap();
    std::fs::write(output.path().join("a"), b"old").unwrap();
    std::fs::write(output.path().join("keep"), b"unrelated").unwrap();
    let candidate = archive(&[
        ("nested/deeper/c", b"nested", CompressionMethod::Stored),
        ("a", b"new", CompressionMethod::Stored),
        ("b", b"new", CompressionMethod::Stored),
    ]);

    // Publications 1-3 create nested/deeper and install c; 4-5 back up/install a;
    // publication 6 installs b and then injects the commit failure.
    assert_eq!(
        candidate
            .extract_with_commit_fault(output.path(), limits(), 6, false)
            .unwrap_err(),
        "unable to publish extracted file"
    );
    assert_eq!(std::fs::read(output.path().join("a")).unwrap(), b"old");
    assert!(!output.path().join("b").exists());
    assert_eq!(
        std::fs::read(output.path().join("keep")).unwrap(),
        b"unrelated"
    );
    assert!(!output.path().join("nested").exists());
    assert!(transaction_artifacts(output.path()).is_empty());
}

#[test]
fn rollback_failure_reports_partial_publication() {
    let output = tempfile::tempdir().unwrap();
    std::fs::write(output.path().join("a"), b"old").unwrap();
    std::fs::write(output.path().join("keep"), b"unrelated").unwrap();
    let error = archive(&[
        ("nested/deeper/c", b"nested", CompressionMethod::Stored),
        ("a", b"new", CompressionMethod::Stored),
        ("b", b"new", CompressionMethod::Stored),
    ])
    // The same six publications complete; rollback removes b, a, and c, then the
    // injected restore-a failure occurs before best-effort directory cleanup.
    .extract_with_commit_fault(output.path(), limits(), 6, true)
    .unwrap_err();
    assert_eq!(
        error,
        "partial publication: unable to fully roll back result archive"
    );
    assert!(!output.path().join("a").exists());
    assert!(!output.path().join("b").exists());
    assert!(!output.path().join("nested").exists());
    assert_eq!(
        std::fs::read(output.path().join("keep")).unwrap(),
        b"unrelated"
    );
    let artifacts = transaction_artifacts(output.path());
    assert_eq!(artifacts.len(), 1);
    assert_eq!(
        std::fs::read(output.path().join(&artifacts[0]).join("backup/a")).unwrap(),
        b"old"
    );
}

#[cfg(unix)]
#[test]
fn overwriting_hard_link_replaces_it_without_mutating_peer() {
    let output = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let peer = outside.path().join("peer");
    std::fs::write(&peer, "old").unwrap();
    std::fs::hard_link(&peer, output.path().join("file")).unwrap();
    archive(&[("file", b"new", CompressionMethod::Stored)])
        .extract(output.path(), limits())
        .unwrap();
    assert_eq!(std::fs::read(output.path().join("file")).unwrap(), b"new");
    assert_eq!(std::fs::read(peer).unwrap(), b"old");
}

#[cfg(unix)]
#[test]
fn publish_replaces_raced_link_without_following_it() {
    let output = tempfile::tempdir().unwrap();
    let root = output_root(output.path()).unwrap();
    let outside = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(outside.path(), "outside").unwrap();
    let (temp, mut file) = create_temp_file(&root).unwrap();
    file.write_all(b"new").unwrap();
    drop(file);
    symlink(outside.path(), output.path().join("file")).unwrap();
    publish_file(&root, &temp, std::ffi::OsStr::new("file")).unwrap();
    assert_eq!(std::fs::read(output.path().join("file")).unwrap(), b"new");
    assert_eq!(std::fs::read(outside.path()).unwrap(), b"outside");
}

#[test]
fn write_temp_file_removes_temp_on_writer_and_publish_errors() {
    let output = tempfile::tempdir().unwrap();
    let root = output_root(output.path()).unwrap();
    for publisher in [false, true] {
        let result = write_temp_file(
            &root,
            std::ffi::OsStr::new("file"),
            |file| {
                file.write_all(b"partial").unwrap();
                if publisher {
                    Ok(())
                } else {
                    Err("writer failed".into())
                }
            },
            |_, _, _| Err("publish failed".into()),
        );
        assert!(result.is_err());
        assert!(std::fs::read_dir(output.path()).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".mineru-extract-")
        }));
    }
}

#[test]
fn relative_capability_read_and_write_are_bounded_and_atomic() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("nested")).unwrap();
    std::fs::write(root.path().join("nested/input"), b"abc").unwrap();
    assert_eq!(
        read_relative_capped(root.path(), Path::new("nested/input"), 3).unwrap(),
        b"abc"
    );
    assert!(read_relative_capped(root.path(), Path::new("nested/input"), 2).is_err());
    assert!(read_relative_capped(root.path(), Path::new("nested/input"), 0).is_err());
    std::fs::write(root.path().join("nested/empty"), b"").unwrap();
    assert_eq!(
        read_relative_capped(root.path(), Path::new("nested/empty"), 0).unwrap(),
        b""
    );
    assert!(read_relative_capped(root.path(), Path::new("missing/file"), 1).is_err());
    assert!(!root.path().join("missing").exists());
    write_relative_atomic(root.path(), Path::new("nested/output"), b"one").unwrap();
    write_relative_atomic(root.path(), Path::new("nested/output"), b"two").unwrap();
    assert_eq!(
        std::fs::read(root.path().join("nested/output")).unwrap(),
        b"two"
    );
    assert!(
        !std::fs::read_dir(root.path().join("nested"))
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".mineru-extract-"))
    );
}

#[test]
fn relative_capabilities_never_create_roots_or_accept_unsafe_paths() {
    let holder = tempfile::tempdir().unwrap();
    let missing = holder.path().join("missing-root");
    for path in [
        Path::new("/absolute"),
        Path::new("../parent"),
        Path::new("."),
        Path::new(""),
    ] {
        assert!(read_relative_capped(holder.path(), path, 1).is_err());
        assert!(write_relative_atomic(holder.path(), path, b"x").is_err());
    }
    assert!(read_relative_capped(&missing, Path::new("x"), 1).is_err());
    assert!(write_relative_atomic(&missing, Path::new("x"), b"x").is_err());
    assert!(!missing.exists());
}

#[cfg(unix)]
#[test]
fn relative_capabilities_reject_links_and_replace_final_link() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("dir")).unwrap();
    std::fs::write(outside.path().join("target"), b"outside").unwrap();
    symlink(outside.path(), root.path().join("linkdir")).unwrap();
    symlink(outside.path().join("target"), root.path().join("dir/link")).unwrap();
    assert!(read_relative_capped(root.path(), Path::new("linkdir/target"), 10).is_err());
    assert!(read_relative_capped(root.path(), Path::new("dir/link"), 10).is_err());
    write_relative_atomic(root.path(), Path::new("dir/link"), b"replacement").unwrap();
    assert_eq!(
        std::fs::read(outside.path().join("target")).unwrap(),
        b"outside"
    );
    assert_eq!(
        std::fs::read(root.path().join("dir/link")).unwrap(),
        b"replacement"
    );
    std::fs::create_dir(root.path().join("dir/folder")).unwrap();
    assert!(write_relative_atomic(root.path(), Path::new("dir/folder"), b"x").is_err());
    let _socket = std::os::unix::net::UnixListener::bind(root.path().join("dir/socket")).unwrap();
    assert!(write_relative_atomic(root.path(), Path::new("dir/socket"), b"x").is_err());
    assert!(
        !std::fs::read_dir(root.path().join("dir"))
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".mineru-extract-"))
    );
}

#[test]
fn cancelled_extraction_publishes_nothing() {
    let output = sentinel_output();
    let archive = archive(&[
        ("sentinel", b"new", CompressionMethod::Stored),
        ("new", b"also new", CompressionMethod::Stored),
    ]);
    let cancellation = std::sync::atomic::AtomicBool::new(true);

    assert_eq!(
        archive
            .extract_cancellable(output.path(), limits(), &cancellation, None)
            .unwrap_err(),
        "operation cancelled"
    );
    assert_eq!(
        std::fs::read(output.path().join("sentinel")).unwrap(),
        b"old"
    );
    assert!(!output.path().join("new").exists());
    assert!(transaction_artifacts(output.path()).is_empty());
}

#[test]
fn cancellation_is_rechecked_at_archive_commit() {
    let output = sentinel_output();
    let archive = archive(&[
        ("sentinel", b"new", CompressionMethod::Stored),
        ("new", b"also new", CompressionMethod::Stored),
    ]);
    let cancellation = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let publication_gate = std::sync::Arc::new(std::sync::Mutex::new(()));
    let held = publication_gate.lock().unwrap();
    let (started, wait_started) = std::sync::mpsc::channel();
    let root = output.path().to_path_buf();
    let cancellation_for_worker = std::sync::Arc::clone(&cancellation);
    let gate_for_worker = std::sync::Arc::clone(&publication_gate);
    let worker = std::thread::spawn(move || {
        started.send(()).unwrap();
        archive.extract_cancellable(
            &root,
            limits(),
            &cancellation_for_worker,
            Some(&gate_for_worker),
        )
    });
    wait_started.recv().unwrap();
    cancellation.store(true, Ordering::Release);
    drop(held);

    assert_eq!(worker.join().unwrap().unwrap_err(), "operation cancelled");
    assert_eq!(
        std::fs::read(output.path().join("sentinel")).unwrap(),
        b"old"
    );
    assert!(!output.path().join("new").exists());
}
