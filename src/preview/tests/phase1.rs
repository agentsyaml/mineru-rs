use super::super::objects::number;
use super::*;
use lopdf::Object;

#[test]
fn phase1_indirect_reference_validator_reports_dangling_path_and_id() {
    let mut doc = Document::with_version("1.7");
    let pages = doc.new_object_id();
    let page = doc.new_object_id();
    doc.objects.insert(
        page,
        dictionary! {
            "Type" => "Page", "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
            "Resources" => dictionary! {
                "Font" => dictionary! {
                    "F3" => dictionary! { "DescendantFonts" => vec![Object::Reference((99, 0))] },
                },
            },
        }
        .into(),
    );
    doc.objects.insert(
        pages,
        dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }.into(),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();

    let error = validate_indirect_reference_closure(&bytes).unwrap_err();
    assert!(error.contains("/Root/Pages/Kids[0]/Resources/Font/F3/DescendantFonts[0]"));
    assert!(error.contains("99 0 R"));
}

#[test]
fn phase1_selected_page_preserves_group_variants() {
    let no_group = parsed_pdf(hayro_write_source(&[0], ProofGroup::None, None));
    let proof = selected_page_preview(&no_group, &[0], None).unwrap();
    let page_id = *proof.selected_document.get_pages().get(&1).unwrap();
    assert!(
        proof
            .selected_document
            .get_object(page_id)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Group")
            .is_err()
    );

    let direct = parsed_pdf(hayro_write_source(&[0], ProofGroup::Direct, None));
    let proof = selected_page_preview(&direct, &[0], None).unwrap();
    let page_id = *proof.selected_document.get_pages().get(&1).unwrap();
    let group = proof
        .selected_document
        .get_object(page_id)
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Group")
        .unwrap()
        .as_dict()
        .unwrap();
    assert_eq!(group.get(b"CS").unwrap().as_name().unwrap(), b"DeviceCMYK");
    assert!(!group.get(b"I").unwrap().as_bool().unwrap());
    assert!(group.get(b"K").unwrap().as_bool().unwrap());

    let indirect = parsed_pdf(hayro_write_source(
        &[0],
        ProofGroup::IndirectColorSpace,
        None,
    ));
    let proof = selected_page_preview(&indirect, &[0], None).unwrap();
    let page_id = *proof.selected_document.get_pages().get(&1).unwrap();
    let group = proof
        .selected_document
        .get_object(page_id)
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Group")
        .unwrap()
        .as_dict()
        .unwrap();
    let color_space = group.get(b"CS").unwrap().as_reference().unwrap();
    assert_ne!(color_space, (90, 0));
    assert_eq!(
        proof
            .selected_document
            .get_object(color_space)
            .unwrap()
            .as_name()
            .unwrap(),
        b"DeviceGray"
    );
}

#[test]
fn phase1_selected_page_resolves_inherited_indirect_user_unit() {
    let pdf = parsed_pdf(hayro_write_source(
        &[0],
        ProofGroup::None,
        Some((1.25, true)),
    ));
    let proof = selected_page_preview(&pdf, &[0], None).unwrap();
    let page_id = *proof.selected_document.get_pages().get(&1).unwrap();
    let page = proof
        .selected_document
        .get_object(page_id)
        .unwrap()
        .as_dict()
        .unwrap();
    assert_eq!(
        number(&proof.selected_document, page.get(b"UserUnit").unwrap()).unwrap(),
        1.25
    );
}

#[test]
fn phase1_selected_page_rejects_invalid_user_unit() {
    for value in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let pdf = parsed_pdf(hayro_write_source(
            &[0],
            ProofGroup::None,
            Some((value, true)),
        ));
        assert!(matches!(
            selected_page_preview(&pdf, &[0], None),
            Err(Error::Pdf(message)) if message == "invalid UserUnit"
        ));
    }

    let mut invalid =
        Document::load_mem(&hayro_write_source(&[0], ProofGroup::None, None)).unwrap();
    let page_id = *invalid.get_pages().get(&1).unwrap();
    let parent = invalid
        .get_object(page_id)
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Parent")
        .unwrap()
        .as_reference()
        .unwrap();
    invalid
        .get_object_mut(parent)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set("UserUnit", Object::Name(b"invalid".to_vec()));
    let mut bytes = Vec::new();
    invalid.save_to(&mut bytes).unwrap();
    let pdf = parsed_pdf(bytes);
    assert!(matches!(
        selected_page_preview(&pdf, &[0], None),
        Err(Error::Pdf(message)) if message == "invalid UserUnit"
    ));
}
