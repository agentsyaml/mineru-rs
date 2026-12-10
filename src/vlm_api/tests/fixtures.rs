use super::*;

#[test]
pub(crate) fn legacy_service_config_still_constructs_without_official_runtime() {
    let config =
        ServiceConfig::new(1, PathBuf::new(), OfficialPdfOptions::default(), None, None).unwrap();
    let _builder = ServiceBuilder::new(config);
}

#[tokio::test]
pub(crate) async fn disabled_official_health_advertises_no_capabilities() {
    let Json(health) = official_v1_health().await;
    assert_eq!(health.status, "ok");
    assert_eq!(health.version, "4.4.3");
    assert!(health.features.task_output_formats.is_empty());
    assert!(health.features.sources.is_empty());
    assert!(health.runtime.is_none());
}

pub(crate) fn nested_fixture() -> Vec<u8> {
    let mut doc = lopdf::Document::with_version("1.5");
    let root = doc.new_object_id();
    let nested = doc.new_object_id();
    let pages: Vec<_> = (0..3).map(|_| doc.new_object_id()).collect();
    let font = doc.add_object(
        dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
    );
    let resources = doc.add_object(dictionary! { "Font" => dictionary! { "F" => font } });
    for (i, page) in pages.iter().copied().enumerate() {
        let marker = ["UNIQUE_DELETED", "SELECTED_GREEN", "SELECTED_BLUE"][i];
        let color = [("1 0 0", "deleted"), ("0 1 0", "green"), ("0 0 1", "blue")][i].0;
        let content = format!("% {marker}\n{color} rg\nBT /F 18 Tf 20 40 Td ({marker}) Tj ET\n");
        let stream = doc.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
        doc.objects.insert(
            page,
            dictionary! { "Type" => "Page", "Parent" => nested, "Contents" => stream }.into(),
        );
    }
    doc.objects.insert(nested, dictionary! { "Type" => "Pages", "Parent" => root, "Kids" => pages.iter().copied().map(Object::Reference).collect::<Vec<_>>(), "Count" => 3, "CropBox" => vec![10.into(), 20.into(), 110.into(), 220.into()], "Rotate" => 90 }.into());
    doc.objects.insert(root, dictionary! { "Type" => "Pages", "Kids" => vec![nested.into()], "Count" => 3, "Resources" => resources, "MediaBox" => vec![0.into(), 0.into(), 200.into(), 300.into()] }.into());
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}
pub(crate) fn far_deadline() -> Instant {
    Instant::now() + Duration::from_secs(30)
}
pub(crate) fn effective(doc: &lopdf::Document, page: lopdf::ObjectId, key: &[u8]) -> Object {
    inherited_page_value(doc, page, key).unwrap().unwrap()
}
