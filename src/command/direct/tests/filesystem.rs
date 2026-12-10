use super::*;

#[cfg(feature = "legacy-office")]
use crate::command::direct::local_text::write_text_profile;

#[test]
fn directory_identity_distinguishes_handles() {
    let temp = tempfile::tempdir().unwrap();
    let sibling = temp.path().join("sibling");
    std::fs::create_dir(&sibling).unwrap();
    let first = open_dir(&absolute(temp.path()).unwrap()).unwrap();
    let second = open_dir(&absolute(temp.path()).unwrap()).unwrap();
    let sibling = open_dir(&absolute(&sibling).unwrap()).unwrap();
    assert!(same_dir(&first, &second).unwrap());
    assert!(!same_dir(&first, &sibling).unwrap());
}

#[test]
fn output_chain_rejects_equal_or_nested_input_but_allows_outside() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("input");
    let nested = input.join("nested");
    let output = temp.path().join("output");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::create_dir(&output).unwrap();
    let input_dir = open_dir(&absolute(&input).unwrap()).unwrap();

    assert!(output_chain(&output, "a", Some(&input_dir), "vlm").is_ok());
    assert!(output_chain(&input, "a", Some(&input_dir), "vlm").is_err());
    assert!(output_chain(&nested, "a", Some(&input_dir), "vlm").is_err());
}

#[cfg(feature = "legacy-office")]
#[test]
fn local_text_profile_replaces_markdown_without_leaving_temps() {
    let temp = tempfile::tempdir().unwrap();
    let root = absolute(temp.path()).unwrap();
    write_text_profile(&root, "doc", "office", b"old").unwrap();
    write_text_profile(&root, "doc", "office", b"new").unwrap();
    assert_eq!(
        std::fs::read(root.join("doc/office/doc.md")).unwrap(),
        b"new"
    );
    assert!(
        !std::fs::read_dir(root.join("doc/office"))
            .unwrap()
            .map(Result::unwrap)
            .any(|entry| entry
                .file_name()
                .to_string_lossy()
                .starts_with(".mineru-text-"))
    );
}

#[cfg(all(feature = "legacy-office", windows))]
#[test]
fn windows_text_profile_replaces_an_existing_target() {
    let temp = tempfile::tempdir().unwrap();
    let root = absolute(temp.path()).unwrap();
    write_text_profile(&root, "doc", "office", b"old").unwrap();
    write_text_profile(&root, "doc", "office", b"new").unwrap();
    assert_eq!(
        std::fs::read(root.join("doc/office/doc.md")).unwrap(),
        b"new"
    );
}

#[cfg(all(feature = "legacy-office", unix))]
#[test]
fn local_text_write_failure_preserves_previous_markdown() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let root = absolute(temp.path()).unwrap();
    write_text_profile(&root, "doc", "office", b"old").unwrap();
    let profile = root.join("doc/office");
    let mut permissions = std::fs::metadata(&profile).unwrap().permissions();
    permissions.set_mode(0o500);
    std::fs::set_permissions(&profile, permissions).unwrap();
    let result = write_text_profile(&root, "doc", "office", b"new");
    let mut restore = std::fs::metadata(&profile).unwrap().permissions();
    restore.set_mode(0o700);
    std::fs::set_permissions(&profile, restore).unwrap();

    if result.is_err() {
        assert_eq!(std::fs::read(profile.join("doc.md")).unwrap(), b"old");
    } else {
        // Privileged test runners may bypass the directory permission used to force the
        // temporary-file write failure; the successful atomic path is covered above.
        assert_eq!(std::fs::read(profile.join("doc.md")).unwrap(), b"new");
    }
}

#[test]
fn output_chain_rejects_filesystem_anchor_input_before_traversal() {
    let temp = tempfile::tempdir().unwrap();
    let path = absolute(temp.path()).unwrap();
    let (anchor, _) = anchor_and_names(&path).unwrap();
    let anchor_dir = open_dir(&anchor).unwrap();
    assert!(output_chain(&path, "a", Some(&anchor_dir), "vlm").is_err());
}

#[cfg(windows)]
#[test]
fn windows_paths_accept_filesystem_roots_only() {
    assert!(absolute(Path::new(r"C:\input\file.pdf")).is_ok());
    assert!(absolute(Path::new(r"\\server\share\input\file.pdf")).is_ok());
    assert!(
        anchor_and_names(Path::new(r"\\server\share"))
            .unwrap()
            .1
            .is_empty()
    );
    assert!(absolute(Path::new(r"C:input\file.pdf")).is_err());
    assert!(absolute(Path::new(r"\\?\C:\input\file.pdf")).is_err());
    assert!(absolute(Path::new(r"\\.\device")).is_err());
}

#[cfg(windows)]
#[test]
fn output_chain_rejects_junction_redirect_into_input() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("input");
    let output = temp.path().join("output");
    let junction = output.join("redirect");
    std::fs::create_dir(&input).unwrap();
    std::fs::create_dir(&output).unwrap();
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&junction)
        .arg(&input)
        .status()
        .unwrap();
    assert!(status.success(), "mklink /J failed: {status}");

    let rejected = output_chain(&junction, "a", None, "vlm").is_err();
    std::fs::remove_dir(&junction).unwrap();
    assert!(rejected);
}

#[cfg(unix)]
#[test]
fn nofollow_snapshot_and_output_chain_reject_links() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("input");
    std::fs::create_dir(&input).unwrap();
    let target = input.join("target.pdf");
    std::fs::write(&target, b"x").unwrap();
    let leaf = input.join("leaf.pdf");
    std::fs::write(&leaf, b"x").unwrap();
    std::fs::remove_file(&leaf).unwrap();
    symlink(&target, &leaf).unwrap();
    assert!(snapshot_pdf(&leaf, 10, 10).is_err());

    let output = temp.path().join("out");
    std::fs::create_dir(&output).unwrap();
    symlink(&input, output.join("a")).unwrap();
    assert!(output_chain(&output, "a", None, "vlm").is_err());
}
