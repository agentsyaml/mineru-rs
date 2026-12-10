use super::super::generate_selected_until;
use super::*;
use lopdf::{Dictionary, Stream, dictionary};

#[test]
fn selected_preview_prunes_unselected_source_objects() {
    let mut selected = page();
    selected.page_index = 0;
    let asset = generate(
        &two_page_source(),
        &[selected],
        "preview",
        &Limits::default(),
        1 << 20,
    )
    .unwrap();
    let preview = Document::load_mem(&asset.data).unwrap();
    assert_eq!(preview.get_pages().len(), 1);
    assert!(
        !asset
            .data
            .windows(b"UNSELECTED".len())
            .any(|x| x == b"UNSELECTED")
    );
}

#[test]
fn selected_preview_production_preserves_nested_form_transparency_chain() {
    let mut source = Document::with_version("1.7");
    let pages = source.new_object_id();
    let page_id = source.new_object_id();
    let inner = source.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form", "FormType" => 1,
            "BBox" => vec![0.into(), 0.into(), 20.into(), 20.into()],
            "Resources" => dictionary! {},
            "Group" => dictionary! {
                "Type" => "Group", "S" => "Transparency", "CS" => "DeviceRGB",
            },
        },
        b"0 0 1 rg 0 0 20 20 re f\n".to_vec(),
    ));
    let outer = source.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form", "FormType" => 1,
            "BBox" => vec![0.into(), 0.into(), 20.into(), 20.into()],
            "Resources" => dictionary! {
                "XObject" => dictionary! { "InnerPhase2" => inner },
            },
        },
        b"q /InnerPhase2 Do Q\n".to_vec(),
    ));
    let contents = source.add_object(Stream::new(
        Dictionary::new(),
        b"q /OuterPhase2 Do Q\n".to_vec(),
    ));
    source.objects.insert(
        page_id,
        dictionary! {
            "Type" => "Page", "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
            "Resources" => dictionary! {
                "XObject" => dictionary! { "OuterPhase2" => outer },
            },
            "Contents" => contents,
        }
        .into(),
    );
    source.objects.insert(
        pages,
        dictionary! { "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1 }.into(),
    );
    let catalog = source.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    source.trailer.set("Root", catalog);
    let mut source_bytes = Vec::new();
    source.save_to(&mut source_bytes).unwrap();

    let parsed = pdf::parse_document(source_bytes, &Limits::default()).unwrap();
    let selected = pdf::extract_selected_pages_for_preview(&parsed, &[0]).unwrap();
    let asset = generate_selected_until(
        selected,
        &[page()],
        "nested",
        &Limits::default(),
        1 << 20,
        std::time::Instant::now() + std::time::Duration::from_secs(30),
    )
    .unwrap();
    let preview = Document::load_mem(&asset.data).unwrap();
    let final_page_id = preview.get_pages()[&1];
    let final_page = preview
        .get_object(final_page_id)
        .unwrap()
        .as_dict()
        .unwrap();
    assert!(
        preview
            .get_page_content(final_page_id)
            .windows(b"/OuterPhase2 Do".len())
            .any(|bytes| bytes == b"/OuterPhase2 Do")
    );
    let page_xobjects = final_page
        .get(b"Resources")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"XObject")
        .unwrap()
        .as_dict()
        .unwrap();
    let outer_object =
        resolve_object(&preview, page_xobjects.get(b"OuterPhase2").unwrap()).unwrap();
    let outer = outer_object.as_stream().unwrap();
    assert_eq!(
        outer.dict.get(b"Subtype").unwrap().as_name().unwrap(),
        b"Form"
    );
    assert!(
        outer
            .decompressed_content()
            .unwrap()
            .windows(b"/InnerPhase2 Do".len())
            .any(|bytes| bytes == b"/InnerPhase2 Do")
    );
    let outer_resources_object =
        resolve_object(&preview, outer.dict.get(b"Resources").unwrap()).unwrap();
    let outer_resources = outer_resources_object.as_dict().unwrap();
    let inner_object = resolve_object(
        &preview,
        outer_resources
            .get(b"XObject")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"InnerPhase2")
            .unwrap(),
    )
    .unwrap();
    let inner = inner_object.as_stream().unwrap();
    assert_eq!(
        inner.dict.get(b"Subtype").unwrap().as_name().unwrap(),
        b"Form"
    );
    assert!(
        inner
            .decompressed_content()
            .unwrap()
            .windows(b"0 0 20 20 re f".len())
            .any(|bytes| bytes == b"0 0 20 20 re f")
    );
    let group_object = resolve_object(&preview, inner.dict.get(b"Group").unwrap()).unwrap();
    let group = group_object.as_dict().unwrap();
    assert_eq!(group.get(b"S").unwrap().as_name().unwrap(), b"Transparency");
}
