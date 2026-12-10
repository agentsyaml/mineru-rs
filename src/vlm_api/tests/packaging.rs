use super::fixtures::far_deadline;
use super::serving::package_fixture;
use super::serving::selected;
use super::*;

#[test]
pub(crate) fn packaging_zip_is_exact_sorted_and_origin_is_opt_in() {
    let (root, stem, compact) = package_fixture();
    let output = root.path().join("result.zip");
    zip_result(
        root.path(),
        &stem,
        DocumentKind::Pdf,
        &compact,
        &output,
        &selected(true),
        &OfficialPdfOptions::default(),
        far_deadline(),
    )
    .unwrap();
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&output).unwrap()).unwrap();
    let names: Vec<_> = (0..archive.len())
        .map(|i| archive.by_index(i).unwrap().name().unwrap().into_owned())
        .collect();
    assert_eq!(
        names,
        vec![
            "Report/vlm/Report.md",
            "Report/vlm/Report_middle.json",
            "Report/vlm/Report_model.json",
            "Report/vlm/Report_content_list.json",
            "Report/vlm/Report_content_list_v2.json",
            "Report/vlm/images/a.jpg",
            "Report/vlm/images/z.png"
        ]
    );
    let mut with_origin = selected(true);
    with_origin.origin = true;
    zip_result(
        root.path(),
        &stem,
        DocumentKind::Pdf,
        &compact,
        &output,
        &with_origin,
        &OfficialPdfOptions::default(),
        far_deadline(),
    )
    .unwrap();
    assert!(
        zip::ZipArchive::new(std::fs::File::open(output).unwrap())
            .unwrap()
            .by_name("Report/vlm/Report_origin.pdf")
            .is_ok()
    );
}

#[test]
pub(crate) fn packaging_targets_and_origins_follow_document_kind() {
    for (kind, origin_name, target) in [
        (DocumentKind::Pdf, "selected.pdf", "vlm"),
        (DocumentKind::Jpeg, "upload.jpeg", "vlm"),
        (DocumentKind::Docx, "upload.docx", "office"),
    ] {
        let (root, stem, compact) = package_fixture();
        if target == "office" {
            std::fs::rename(
                root.path().join(&stem).join("vlm"),
                root.path().join(&stem).join(target),
            )
            .unwrap();
        }
        let origin = if kind == DocumentKind::Pdf {
            compact
        } else {
            root.path().join(origin_name)
        };
        std::fs::write(&origin, b"origin").unwrap();
        let output = root.path().join("result.zip");
        let selectors = Selectors {
            origin: true,
            ..selected(true)
        };
        zip_result(
            root.path(),
            &stem,
            kind,
            &origin,
            &output,
            &selectors,
            &OfficialPdfOptions::default(),
            far_deadline(),
        )
        .unwrap();
        let mut zip = zip::ZipArchive::new(std::fs::File::open(output).unwrap()).unwrap();
        assert!(
            zip.by_name(&format!("{stem}/{target}/{stem}_origin.{}", kind.suffix()))
                .is_ok()
        );
        if target == "office" {
            assert!(
                (0..zip.len()).all(|i| !zip.by_index(i).unwrap().name().unwrap().contains("/vlm/"))
            );
        }
    }
}

#[test]
pub(crate) fn packaging_reads_the_exact_nested_origin_path() {
    let (root, stem, _) = package_fixture();
    let nested = root.path().join("transaction/origin.pdf");
    std::fs::create_dir_all(nested.parent().unwrap()).unwrap();
    std::fs::write(&nested, b"nested").unwrap();
    std::fs::write(root.path().join("origin.pdf"), b"root collision").unwrap();
    let output = root.path().join("result.zip");
    let selectors = Selectors {
        origin: true,
        ..selected(true)
    };
    zip_result(
        root.path(),
        &stem,
        DocumentKind::Pdf,
        &nested,
        &output,
        &selectors,
        &OfficialPdfOptions::default(),
        far_deadline(),
    )
    .unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(output).unwrap()).unwrap();
    let mut origin = Vec::new();
    zip.by_name("Report/vlm/Report_origin.pdf")
        .unwrap()
        .read_to_end(&mut origin)
        .unwrap();
    assert_eq!(origin, b"nested");
}

#[cfg(unix)]
#[test]
pub(crate) fn packaging_rejects_origin_with_symlinked_parent() {
    use std::os::unix::fs::symlink;
    let (root, stem, _) = package_fixture();
    let actual = root.path().join("actual");
    std::fs::create_dir(&actual).unwrap();
    std::fs::write(actual.join("origin.pdf"), b"origin").unwrap();
    symlink("actual", root.path().join("linked")).unwrap();
    let output = root.path().join("result.zip");
    let selectors = Selectors {
        origin: true,
        ..selected(true)
    };
    assert!(
        zip_result(
            root.path(),
            &stem,
            DocumentKind::Pdf,
            &root.path().join("linked/origin.pdf"),
            &output,
            &selectors,
            &OfficialPdfOptions::default(),
            far_deadline()
        )
        .is_err()
    );
    assert!(!output.exists() && !root.path().join("result.zip.partial").exists());
}

#[test]
pub(crate) fn packaging_json_shape_escaping_and_exact_cap() {
    let (root, stem, _) = package_fixture();
    let output = root.path().join("result.json");
    let mut selectors = selected(false);
    selectors.origin = true;
    json_result(
        root.path(),
        &stem,
        DocumentKind::Pdf,
        &output,
        &selectors,
        &OfficialPdfOptions::default(),
        far_deadline(),
    )
    .unwrap();
    let bytes = std::fs::read(&output).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["backend"], "vlm-http-client");
    assert_eq!(value["version"], env!("CARGO_PKG_VERSION"));
    let result = &value["results"][&stem];
    assert_eq!(result["md_content"], "<md>&\n");
    assert_eq!(result["content_list"], "[1]");
    assert!(result.get("Report_content_list_v2.json").is_none());
    assert_eq!(result["images"]["a.jpg"], "data:image/jpeg;base64,YQ==");
    let raw = String::from_utf8(bytes.clone()).unwrap();
    assert!(raw.find("\"a.jpg\"").unwrap() < raw.find("\"z.png\"").unwrap());
    assert!(
        !raw.contains("origin.pdf")
            && !raw.contains("layout.pdf")
            && !raw.contains("content_list_v2")
    );
    let mut route = OfficialPdfOptions::default();
    route.max_staged_text_bytes = bytes.len();
    json_result(
        root.path(),
        &stem,
        DocumentKind::Pdf,
        &output,
        &selected(false),
        &route,
        far_deadline(),
    )
    .unwrap();
    route.max_staged_text_bytes -= 1;
    std::fs::remove_file(&output).unwrap();
    assert!(
        json_result(
            root.path(),
            &stem,
            DocumentKind::Pdf,
            &output,
            &selected(false),
            &route,
            far_deadline()
        )
        .is_err()
    );
    assert!(!output.exists() && !root.path().join("result.json.partial").exists());
}

#[test]
pub(crate) fn packaging_all_false_json_is_empty_and_images_fail_closed() {
    let (root, stem, _) = package_fixture();
    let output = root.path().join("result.json");
    let none = Selectors {
        md: false,
        middle: false,
        model: false,
        content: false,
        images: false,
        origin: false,
        zip: false,
    };
    json_result(
        root.path(),
        &stem,
        DocumentKind::Pdf,
        &output,
        &none,
        &OfficialPdfOptions::default(),
        far_deadline(),
    )
    .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(output).unwrap()).unwrap()["results"]
            [&stem],
        json!({})
    );
    let (root, stem, _) = package_fixture();
    std::fs::remove_dir_all(root.path().join(&stem).join("vlm/images")).unwrap();
    let output = root.path().join("selected-empty.json");
    let mut selected_empty = none;
    selected_empty.images = true;
    json_result(
        root.path(),
        &stem,
        DocumentKind::Pdf,
        &output,
        &selected_empty,
        &OfficialPdfOptions::default(),
        far_deadline(),
    )
    .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(output).unwrap()).unwrap()["results"]
            [&stem],
        json!({"images":{}})
    );
    let (root, stem, _) = package_fixture();
    std::fs::create_dir(root.path().join(&stem).join("vlm/images/nested")).unwrap();
    assert!(package_files(root.path(), &stem, DocumentKind::Pdf, &none, far_deadline()).is_ok());
    let mut images = none;
    images.images = true;
    assert!(
        package_files(
            root.path(),
            &stem,
            DocumentKind::Pdf,
            &images,
            far_deadline()
        )
        .is_err()
    );
}

#[test]
pub(crate) fn packaging_keeps_image_descriptors_closed_until_consumed() {
    let (root, stem, _) = package_fixture();
    let images = root.path().join(&stem).join("vlm/images");
    for index in 0..256 {
        std::fs::write(images.join(format!("{index:03}.png")), b"x").unwrap();
    }
    let mut only_images = selected(false);
    only_images.md = false;
    only_images.middle = false;
    only_images.model = false;
    only_images.content = false;
    let files = package_files(
        root.path(),
        &stem,
        DocumentKind::Pdf,
        &only_images,
        far_deadline(),
    )
    .unwrap();
    assert_eq!(files.len(), 258);
    assert!(files.iter().all(|artifact| artifact.file.is_none()));
    assert!(files.iter().all(|artifact| artifact.image_source.is_some()));
}

#[cfg(unix)]
#[test]
pub(crate) fn packaging_rejects_image_symlinks_and_non_utf8_names() {
    use std::os::unix::{ffi::OsStringExt, fs::symlink, net::UnixListener};
    let (root, stem, _) = package_fixture();
    let images = root.path().join(&stem).join("vlm/images");
    symlink("a.jpg", images.join("link.png")).unwrap();
    assert!(
        package_files(
            root.path(),
            &stem,
            DocumentKind::Pdf,
            &selected(false),
            far_deadline()
        )
        .is_err()
    );

    let (root, stem, _) = package_fixture();
    let vlm = root.path().join(&stem).join("vlm");
    std::fs::rename(vlm.join("images"), vlm.join("real-images")).unwrap();
    symlink("real-images", vlm.join("images")).unwrap();
    assert!(
        package_files(
            root.path(),
            &stem,
            DocumentKind::Pdf,
            &selected(false),
            far_deadline()
        )
        .is_err()
    );

    let (root, stem, _) = package_fixture();
    let images = root.path().join(&stem).join("vlm/images");
    if std::fs::write(
        images.join(std::ffi::OsString::from_vec(b"bad-\xff.png".to_vec())),
        b"x",
    )
    .is_ok()
    {
        assert!(
            package_files(
                root.path(),
                &stem,
                DocumentKind::Pdf,
                &selected(false),
                far_deadline()
            )
            .is_err()
        );
    } // macOS's UTF-8-normalizing volume rejects this fixture.

    let (root, stem, _) = package_fixture();
    let socket = root.path().join(&stem).join("vlm/images/socket");
    let _listener = UnixListener::bind(socket).unwrap();
    assert!(
        package_files(
            root.path(),
            &stem,
            DocumentKind::Pdf,
            &selected(false),
            far_deadline()
        )
        .is_err()
    );
}
