use super::artifacts::{paths, read_artifacts};
use super::downloaded::prepare_and_publish_downloaded;
use super::middle::parse_middle;
use super::publish::generate_and_publish;
use crate::{
    DocumentKind, NormalizedBbox, OfficeWorkers, OfficialPdfOptions, ProgressCallback,
    ProgressEvent, RasterWorkers,
};
use std::path::Path;
use std::sync::{Arc, Mutex, atomic::AtomicBool};
use std::time::Instant;
fn route() -> OfficialPdfOptions {
    OfficialPdfOptions {
        max_pages: 1,
        max_layout_blocks_per_page: 1,
        ..Default::default()
    }
}
fn middle() -> Vec<u8> {
    br#"{"pdf_info":[{"page_idx":0,"page_size":[200,100],"preproc_blocks":[{"type":"text","bbox":[20,10,150,80]}],"discarded_blocks":[]}]}"#.to_vec()
}
fn write_artifacts(root: &Path, stem: &str, kind: DocumentKind, origin: &[u8]) {
    let (middle_path, origin_path, _) = paths(stem, kind).unwrap();
    std::fs::create_dir_all(root.join(middle_path.parent().unwrap())).unwrap();
    std::fs::write(root.join(middle_path), middle()).unwrap();
    std::fs::write(root.join(origin_path), origin).unwrap();
}
fn docx() -> Vec<u8> {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("_rels/.rels", options).unwrap();
    zip.write_all(br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#).unwrap();
    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#).unwrap();
    zip.finish().unwrap().into_inner()
}
#[test]
fn strict_middle_shape_and_caps() {
    let pages = parse_middle(&middle(), &route()).unwrap();
    assert_eq!(pages.len(), 1);
    assert_eq!(
        pages[0].blocks[0].bbox,
        NormalizedBbox::new(0.1, 0.1, 0.75, 0.8).unwrap()
    );
    for value in [br#"{}"#.as_slice(), br#"{"pdf_info":[]}"#, br#"{"pdf_info":[{"page_index":0,"page_size":[1,1],"preproc_blocks":[],"discarded_blocks":[]}]}"#, br#"{"pdf_info":[{"page_idx":0,"page_size":[0,1],"preproc_blocks":[],"discarded_blocks":[]}]}"#] { assert!(parse_middle(value, &route()).is_err()); }
    let mut over = route();
    over.max_layout_blocks_per_page = 0;
    assert!(parse_middle(&middle(), &over).is_err());
}
#[test]
fn strict_page_block_and_bbox_boundaries() {
    let one = middle();
    let mut r = route();
    assert!(parse_middle(&one, &r).is_ok());
    let two = br#"{"pdf_info":[{"page_idx":0,"page_size":[1,1],"preproc_blocks":[],"discarded_blocks":[]},{"page_idx":1,"page_size":[1,1],"preproc_blocks":[],"discarded_blocks":[]}]}"#;
    assert!(parse_middle(two, &r).is_err());
    r.max_layout_blocks_per_page = 2;
    let split = br#"{"pdf_info":[{"page_idx":0,"page_size":[1,1],"preproc_blocks":[{"type":"text","bbox":[0,0,1,1]}],"discarded_blocks":[{"type":"text","bbox":[0,0,1,1]}]}]}"#;
    assert!(parse_middle(split, &r).is_ok());
    let over = br#"{"pdf_info":[{"page_idx":0,"page_size":[1,1],"preproc_blocks":[{"type":"text","bbox":[0,0,1,1]},{"type":"text","bbox":[0,0,1,1]}],"discarded_blocks":[{"type":"bad","bbox":null}]}]}"#;
    assert!(parse_middle(over, &r).is_err());
    for bbox in [
        r#"{"left":0,"top":0,"right":1,"bottom":1}"#,
        "[0,0,1]",
        "[0,0,\"x\",1]",
        "[0,0,1e999,1]",
        "[-1,0,1,1]",
        "[1,0,0,1]",
        "[0,1,1,0]",
        "[0,0,0,1]",
        "[0,0,1,0]",
        "[0,0,2,1]",
        "[0,0,1,2]",
    ] {
        let value = format!(
            r#"{{"pdf_info":[{{"page_idx":0,"page_size":[1,1],"preproc_blocks":[{{"type":"text","bbox":{bbox}}}],"discarded_blocks":[]}}]}}"#
        );
        assert!(parse_middle(value.as_bytes(), &route()).is_err(), "{bbox}");
    }
    let bad_size = br#"{"pdf_info":[{"page_idx":0,"page_size":[1e-100,1],"preproc_blocks":[],"discarded_blocks":[]}]}"#;
    assert!(parse_middle(bad_size, &route()).is_err());
}
#[test]
fn artifact_reads_are_capped_and_safe() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("doc/vlm");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("doc_middle.json"), middle()).unwrap();
    std::fs::write(dir.join("doc_origin.pdf"), b"x").unwrap();
    let mut r = route();
    r.max_staged_text_bytes = middle().len();
    r.max_pdf_bytes = 1;
    assert!(read_artifacts(root.path(), "doc", DocumentKind::Pdf, &r, 10 * 1024 * 1024).is_ok());
    r.max_pdf_bytes = 0;
    assert!(read_artifacts(root.path(), "doc", DocumentKind::Pdf, &r, 10 * 1024 * 1024).is_err());
    r.max_pdf_bytes = 1;
    r.max_staged_text_bytes = middle().len() - 1;
    assert!(read_artifacts(root.path(), "doc", DocumentKind::Pdf, &r, 10 * 1024 * 1024).is_err());
}
#[test]
fn generates_pdf_and_office_mode_layouts() {
    let root = tempfile::tempdir().unwrap();
    let source = include_bytes!("../../../tests/fixtures/pdf/minimal.pdf");
    let route = route();
    for (stem, kind, mode) in [
        ("doc", DocumentKind::Pdf, "vlm"),
        ("office", DocumentKind::Docx, "office"),
    ] {
        let dir = root.path().join(stem).join(mode);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{stem}_middle.json")), middle()).unwrap();
        std::fs::write(dir.join(format!("{stem}_origin.{}", kind.suffix())), source).unwrap();
        let artifacts = read_artifacts(root.path(), stem, kind, &route, 10 * 1024 * 1024).unwrap();
        let path = generate_and_publish(
            root.path(),
            stem,
            kind,
            &artifacts.origin,
            &artifacts.middle,
            &route,
            10 * 1024 * 1024,
            Instant::now() + std::time::Duration::from_secs(2),
            None,
            None,
        )
        .unwrap();
        assert_eq!(path, dir.join(format!("{stem}_layout.pdf")));
        assert_eq!(lopdf::Document::load(&path).unwrap().get_pages().len(), 1);
        assert!(!std::fs::read_dir(&dir).unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".mineru-extract-")
        }));
    }
    assert!(!root.path().join("office/vlm/office_layout.pdf").exists());
}
#[tokio::test]
async fn publishes_downloaded_image_origin() {
    let root = tempfile::tempdir().unwrap();
    let mut png = Vec::new();
    image::DynamicImage::new_rgba8(1, 1)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    write_artifacts(root.path(), "img", DocumentKind::Png, &png);
    let office = OfficeWorkers::with_test_executable(std::env::current_exe().unwrap());
    let raster = RasterWorkers::default();
    let path = prepare_and_publish_downloaded(
        root.path(),
        "img",
        DocumentKind::Png,
        &route(),
        &office,
        &raster,
        None,
        10 * 1024 * 1024,
        crate::command::service::OoxmlLimits::default_resolved(),
        None,
        None,
    )
    .await
    .unwrap();
    assert_eq!(lopdf::Document::load(path).unwrap().get_pages().len(), 1);
    office.drain().await;
    raster.drain().await;
}

#[tokio::test]
async fn cancelled_downloaded_preview_does_not_publish() {
    let root = tempfile::tempdir().unwrap();
    write_artifacts(
        root.path(),
        "doc",
        DocumentKind::Pdf,
        include_bytes!("../../../tests/fixtures/pdf/minimal.pdf"),
    );
    let office = OfficeWorkers::with_executable("unused".into());
    let raster = RasterWorkers::default();
    let cancellation = Arc::new(AtomicBool::new(true));

    assert_eq!(
        prepare_and_publish_downloaded(
            root.path(),
            "doc",
            DocumentKind::Pdf,
            &route(),
            &office,
            &raster,
            None,
            10 * 1024 * 1024,
            crate::command::service::OoxmlLimits::default_resolved(),
            Some(cancellation),
            None,
        )
        .await
        .unwrap_err(),
        "operation cancelled"
    );
    assert!(!root.path().join("doc/vlm/doc_layout.pdf").exists());
    office.drain().await;
    raster.drain().await;
}

#[tokio::test]
async fn publishes_downloaded_office_origin_and_emits_warning() {
    let root = tempfile::tempdir().unwrap();
    write_artifacts(root.path(), "office", DocumentKind::Docx, &docx());
    let events = Arc::new(Mutex::new(Vec::new()));
    let callback = {
        let events = events.clone();
        Arc::new(move |event| events.lock().unwrap().push(event)) as ProgressCallback
    };
    let office = OfficeWorkers::with_test_executable(std::env::current_exe().unwrap());
    let raster = RasterWorkers::default();
    let path = prepare_and_publish_downloaded(
        root.path(),
        "office",
        DocumentKind::Docx,
        &route(),
        &office,
        &raster,
        Some(callback),
        10 * 1024 * 1024,
        crate::command::service::OoxmlLimits::default_resolved(),
        None,
        None,
    )
    .await
    .unwrap();
    assert_eq!(lopdf::Document::load(path).unwrap().get_pages().len(), 1);
    assert_eq!(
        *events.lock().unwrap(),
        vec![ProgressEvent::OfficeWarning {
            document: "office".into(),
            message: "simultaneous stderr\\n".into(),
        }]
    );
    office.drain().await;
    raster.drain().await;
}
#[tokio::test]
async fn expired_or_bad_downloaded_artifacts_do_not_publish() {
    let root = tempfile::tempdir().unwrap();
    write_artifacts(root.path(), "bad", DocumentKind::Png, b"not a PNG");
    let office = OfficeWorkers::with_test_executable(std::env::current_exe().unwrap());
    let raster = RasterWorkers::default();
    let mut expired = route();
    expired.total_deadline = std::time::Duration::ZERO;
    assert_eq!(
        prepare_and_publish_downloaded(
            root.path(),
            "bad",
            DocumentKind::Png,
            &expired,
            &office,
            &raster,
            None,
            10 * 1024 * 1024,
            crate::command::service::OoxmlLimits::default_resolved(),
            None,
            None,
        )
        .await
        .unwrap_err(),
        "preview deadline expired"
    );
    assert_eq!(
        prepare_and_publish_downloaded(
            root.path(),
            "bad",
            DocumentKind::Png,
            &route(),
            &office,
            &raster,
            None,
            10 * 1024 * 1024,
            crate::command::service::OoxmlLimits::default_resolved(),
            None,
            None,
        )
        .await
        .unwrap_err(),
        "invalid image"
    );
    assert!(!root.path().join("bad/vlm/bad_layout.pdf").exists());
    office.drain().await;
    raster.drain().await;
}
#[cfg(unix)]
#[test]
fn artifact_symlinks_are_rejected() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let dir = root.path().join("doc/vlm");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(outside.path().join("middle"), middle()).unwrap();
    std::fs::write(outside.path().join("origin"), b"x").unwrap();
    symlink(outside.path().join("middle"), dir.join("doc_middle.json")).unwrap();
    std::fs::write(dir.join("doc_origin.pdf"), b"x").unwrap();
    assert!(
        read_artifacts(
            root.path(),
            "doc",
            DocumentKind::Pdf,
            &route(),
            10 * 1024 * 1024
        )
        .is_err()
    );
    std::fs::remove_file(dir.join("doc_middle.json")).unwrap();
    std::fs::write(dir.join("doc_middle.json"), middle()).unwrap();
    std::fs::remove_file(dir.join("doc_origin.pdf")).unwrap();
    symlink(outside.path().join("origin"), dir.join("doc_origin.pdf")).unwrap();
    assert!(
        read_artifacts(
            root.path(),
            "doc",
            DocumentKind::Pdf,
            &route(),
            10 * 1024 * 1024
        )
        .is_err()
    );
    assert_eq!(std::fs::read(outside.path().join("origin")).unwrap(), b"x");
}
