use super::{
    OfficialOutputStage, OfficialOutputTarget, OutputTree, canonical_stem, create_private_stage,
    install_stage_in, remove_private_stage,
};
use crate::VlmError;
use bytes::Bytes;
use std::path::Path;

#[test]
fn canonical_stem_preserves_unicode_and_replaces_only_unsafe_chars() {
    // Chinese plus CJK punctuation survives unchanged.
    assert_eq!(
        canonical_stem("文档《报告》·2026").unwrap(),
        "文档《报告》·2026"
    );
    assert_eq!(
        canonical_stem("日本語-フォルダ_名").unwrap(),
        "日本語-フォルダ_名"
    );
    assert_eq!(canonical_stem("foo bar.pdf").unwrap(), "foo bar.pdf");
    // Separators and Windows-reserved characters are replaced.
    assert_eq!(canonical_stem("../office").unwrap(), ".._office");
    assert_eq!(canonical_stem("a\\b/c?d").unwrap(), "a_b_c_d");
    assert_eq!(canonical_stem("a\u{0}b\u{7f}c").unwrap(), "a_b_c");
    // Trailing dots/spaces are trimmed; dot-only and empty stems fall back.
    assert_eq!(canonical_stem("报告. ").unwrap(), "报告");
    assert_eq!(canonical_stem("...").unwrap(), "document");
    assert_eq!(canonical_stem("..").unwrap(), "document");
    assert_eq!(canonical_stem(".").unwrap(), "document");
    assert_eq!(canonical_stem("").unwrap(), "document");
    // Windows device names stay rejected.
    for device in ["CON", "com1", "nul.txt", "PRN", "lpt9"] {
        assert!(canonical_stem(device).is_err(), "{device}");
    }
    // canonical_stem is idempotent for accepted stems (round-trip gate).
    for stem in ["文档《报告》", "报告", ".._office", "a_b_c", "日本語"] {
        let once = canonical_stem(stem).unwrap();
        assert_eq!(canonical_stem(&once).unwrap(), once);
    }
}

#[cfg(windows)]
#[test]
fn windows_root_anchors_are_separated_from_relative_traversal() {
    use super::windows_root_anchor;
    use std::path::PathBuf;

    assert_eq!(
        windows_root_anchor(Path::new(r"C:\output\nested")).unwrap(),
        (PathBuf::from(r"C:\"), 2)
    );
    assert_eq!(
        windows_root_anchor(Path::new(r"\\server\share\output")).unwrap(),
        (PathBuf::from(r"\\server\share\"), 2)
    );
    assert!(windows_root_anchor(Path::new(r"C:output")).is_err());
    assert!(windows_root_anchor(Path::new(r"\\.\C:\output")).is_err());
    assert!(windows_root_anchor(Path::new(r"\\?\C:\output")).is_err());
}

#[cfg(windows)]
#[test]
fn stage_begin_rejects_junction_in_root_ancestor() {
    let temp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let junction = temp.path().join("junction");
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&junction)
        .arg(outside.path())
        .status()
        .expect("run mklink");
    assert!(status.success(), "mklink /J failed: {status}");

    let rejected = match OfficialOutputStage::begin(
        &junction.join("nested/root"),
        "document",
        OfficialOutputTarget::Vlm,
        u64::MAX,
        u64::MAX,
        None,
    ) {
        Err(_) => true,
        Ok(stage) => {
            stage.cleanup();
            false
        }
    };
    assert!(
        !outside.path().join("nested").exists(),
        "output traversal mutated the junction target"
    );
    std::fs::remove_dir(&junction).expect("remove junction");
    assert!(rejected, "output root traversed a directory junction");
}

#[cfg(target_os = "macos")]
#[test]
fn macos_tmp_alias_is_opened_through_private_tmp() {
    assert!(super::open_or_create_root(Path::new("/tmp")).is_ok());
}

#[test]
fn install_restores_non_directory_target_when_backup_open_fails() {
    let temp = tempfile::tempdir().expect("temporary root");
    let tree =
        OutputTree::open(temp.path(), "document", OfficialOutputTarget::Vlm).expect("output tree");
    let (parent_name, parent, stage) = create_private_stage(&tree.directory).expect("stage");
    stage.create("new").expect("stage file");
    tree.directory.create("vlm").expect("old target file");

    assert!(install_stage_in(&parent, "stage".as_ref(), &tree.directory, "vlm".as_ref()).is_err());
    assert!(tree.directory.open("vlm").is_ok(), "old file was restored");
    drop(stage);
    remove_private_stage(&tree.directory, &parent_name, parent);
}

#[test]
fn origin_budget_is_exact_and_rejects_plus_one_without_publication() {
    let temp = tempfile::tempdir().unwrap();
    let stage = OfficialOutputStage::begin(
        temp.path(),
        "document",
        OfficialOutputTarget::Vlm,
        3,
        u64::MAX,
        Some((Bytes::from_static(b"abc"), "png")),
    )
    .unwrap();
    assert_eq!(
        stage
            .stage
            .as_ref()
            .unwrap()
            .open("document_origin.png")
            .unwrap()
            .metadata()
            .unwrap()
            .len(),
        3
    );
    stage.cleanup();
    assert!(
        OfficialOutputStage::begin(
            temp.path(),
            "document",
            OfficialOutputTarget::Vlm,
            2,
            u64::MAX,
            Some((Bytes::from_static(b"abc"), "png"))
        )
        .is_err()
    );
    assert!(!temp.path().join("document/vlm").exists());
}

#[test]
fn output_totals_remain_u64_across_files() {
    let temp = tempfile::tempdir().unwrap();
    let mut stage = OfficialOutputStage::begin(
        temp.path(),
        "document",
        OfficialOutputTarget::Vlm,
        u64::from(u32::MAX) + 2,
        u64::from(u32::MAX) + 2,
        None,
    )
    .unwrap();
    stage.asset_bytes = u64::from(u32::MAX);
    stage.write_origin(Bytes::from_static(b"a"), "one").unwrap();
    assert_eq!(stage.asset_bytes, u64::from(u32::MAX) + 1);
    assert!(matches!(
        stage.write_origin(Bytes::from_static(b"bc"), "two"),
        Err(VlmError::LimitExceeded {
            limit,
            actual,
            ..
        }) if limit == u64::from(u32::MAX) + 2 && actual == u64::from(u32::MAX) + 3
    ));
    stage.cleanup();
}

#[test]
fn commit_replaces_same_target_without_private_artifacts() {
    let temp = tempfile::tempdir().unwrap();
    for contents in [b"first".as_slice(), b"second".as_slice()] {
        let mut stage = OfficialOutputStage::begin(
            temp.path(),
            "document",
            OfficialOutputTarget::Vlm,
            u64::MAX,
            u64::MAX,
            None,
        )
        .unwrap();
        stage.pages.push(0);
        stage.preview_pages.push(0);
        stage.preview_written = true;
        let parts = stage.parts().unwrap();
        for (suffix, bytes) in [
            ("middle.json", b"{}".as_slice()),
            ("model.json", b"{}".as_slice()),
            ("content.json", b"[]".as_slice()),
            ("v2.json", b"{}".as_slice()),
            ("markdown.md", contents),
        ] {
            super::write_bytes_in(parts, format!("{:020}-{suffix}", 0), bytes).unwrap();
        }
        super::write_bytes_in(stage.stage().unwrap(), "document_layout.pdf", b"pdf").unwrap();
        stage
            .assemble(std::time::Instant::now() + std::time::Duration::from_secs(5))
            .unwrap();
        assert!(stage.stage().unwrap().symlink_metadata("parts").is_err());
        let committed = stage.commit().unwrap();
        assert!(!committed.cleanup.failed());
        let manifest = committed.manifest;
        assert_eq!(
            std::fs::read(manifest.vlm_dir.join("document.md")).unwrap(),
            contents
        );
        assert!(!manifest.vlm_dir.join("parts").exists());
    }
    let document = temp.path().join("document");
    let private = std::fs::read_dir(&document)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .filter(|name| name.to_string_lossy().starts_with(".vlm-"))
        .collect::<Vec<_>>();
    assert!(
        private.is_empty(),
        "private official-output artifacts remain: {private:?}"
    );
}

#[test]
fn commit_keeps_publication_when_private_cleanup_fails() {
    let temp = tempfile::tempdir().unwrap();
    let stage = OfficialOutputStage::begin(
        temp.path(),
        "document",
        OfficialOutputTarget::Vlm,
        u64::MAX,
        u64::MAX,
        None,
    )
    .unwrap();
    stage.staging_parent().unwrap().create("marker").unwrap();
    stage.stage().unwrap().create("published").unwrap();

    let committed = stage.commit().unwrap();
    assert!(committed.cleanup.failed());
    assert!(committed.manifest.vlm_dir.join("published").is_file());
}

#[test]
fn stage_begin_creates_a_missing_nested_root() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("missing/nested/root");
    let stage = OfficialOutputStage::begin(
        &root,
        "document",
        OfficialOutputTarget::Vlm,
        u64::MAX,
        u64::MAX,
        None,
    )
    .unwrap();

    assert!(root.join("document").is_dir());
    stage.cleanup();
}

#[cfg(unix)]
#[test]
fn stage_begin_rejects_symlinked_roots_and_stems() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let linked_root = temp.path().join("linked-root");
    symlink(outside.path(), &linked_root).unwrap();
    assert!(
        OfficialOutputStage::begin(
            &linked_root,
            "document",
            OfficialOutputTarget::Vlm,
            u64::MAX,
            u64::MAX,
            None,
        )
        .is_err()
    );

    let root = temp.path().join("root");
    std::fs::create_dir(&root).unwrap();
    symlink(outside.path(), root.join("document")).unwrap();
    assert!(
        OfficialOutputStage::begin(
            &root,
            "document",
            OfficialOutputTarget::Vlm,
            u64::MAX,
            u64::MAX,
            None,
        )
        .is_err()
    );
}
