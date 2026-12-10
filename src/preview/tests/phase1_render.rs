use super::super::objects::number;
use super::*;

#[test]
fn phase1_selected_page_render_matches_all_rotations() {
    let source = parsed_pdf(hayro_write_source(
        &[0, 90, 180, 270],
        ProofGroup::None,
        Some((1.25, true)),
    ));
    let proof = selected_page_preview(&source, &[0, 1, 2, 3], None).unwrap();
    let selected = parsed_pdf(proof.asset.data.to_vec());
    assert_eq!(pdf::page_count(&selected), 4);
    for index in 0..4 {
        assert_eq!(
            rendered_page(&source, index),
            rendered_page(&selected, index)
        );
    }
}

#[test]
fn phase1_selected_page_preserves_text_vectors_and_overlay() {
    let source = parsed_pdf(hayro_write_source(
        &[90, 0, 180],
        ProofGroup::None,
        Some((1.25, true)),
    ));
    let proof = selected_page_preview(&source, &[0], Some(&[page()])).unwrap();
    let preview = Document::load_mem(&proof.asset.data).unwrap();
    assert_eq!(preview.get_pages().len(), 1);
    let text = preview.extract_text(&[1]).unwrap();
    assert!(text.contains("PAGE_ZERO_TEXT"));
    assert!(text.contains('1'));
    assert!(!text.contains("PAGE_ONE_TEXT"));
    assert!(!text.contains("PAGE_OMITTED_TEXT"));
    let page_id = *preview.get_pages().get(&1).unwrap();
    let page = preview.get_object(page_id).unwrap().as_dict().unwrap();
    assert!(page.get(b"Group").is_err());
    assert_eq!(
        number(&preview, page.get(b"UserUnit").unwrap()).unwrap(),
        1.25
    );
    let content = preview.get_page_content(page_id);
    let vector = b"30 70 m 120 70 l 120 140 l h S";
    assert!(content.windows(vector.len()).any(|bytes| bytes == vector));
    let contents = page.get(b"Contents").unwrap().as_array().unwrap();
    let overlay = resolve_object(&preview, &contents[1]).unwrap();
    let overlay = String::from_utf8(overlay.as_stream().unwrap().content.clone()).unwrap();
    assert!(overlay.contains("/MinerUPreviewAlpha gs"));
    assert!(overlay.contains("/MinerUPreviewHelvetica 10 Tf"));
    assert!(overlay.contains("1 0 0 rg (1) Tj ET"));
    assert!(overlay.contains("15.000 20.000 m 15.000 155.000 l 105.000 155.000 l"));
    let resources = page.get(b"Resources").unwrap().as_dict().unwrap();
    assert!(
        resources
            .get(b"Font")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"F1")
            .is_ok()
    );
    let overlay_font = resources
        .get(b"Font")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"MinerUPreviewHelvetica")
        .unwrap();
    assert!(matches!(overlay_font, Object::Reference(_)));
    assert_eq!(
        resolve_object(&preview, overlay_font)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"BaseFont")
            .unwrap()
            .as_name()
            .unwrap(),
        b"Helvetica"
    );
    assert!(
        resources
            .get(b"ExtGState")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"SourceVectorGS")
            .is_ok()
    );
    let source_vector_state = resolve_object(
        &preview,
        resources
            .get(b"ExtGState")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"SourceVectorGS")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        source_vector_state
            .as_dict()
            .unwrap()
            .get(b"LW")
            .unwrap()
            .as_i64()
            .unwrap(),
        2
    );
    let alpha = resolve_object(
        &preview,
        resources
            .get(b"ExtGState")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"MinerUPreviewAlpha")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        number(&preview, alpha.as_dict().unwrap().get(b"ca").unwrap()).unwrap(),
        0.3
    );
}

#[test]
fn phase1_selected_page_preserves_requested_order() {
    let source = parsed_pdf(hayro_write_source(&[0, 90, 180], ProofGroup::None, None));
    let mut second = page();
    second.page_index = 1;
    let proof = selected_page_preview(&source, &[1, 0], Some(&[second, page()])).unwrap();
    let preview = Document::load_mem(&proof.asset.data).unwrap();
    assert_eq!(preview.get_pages().len(), 2);
    assert!(
        preview
            .extract_text(&[1])
            .unwrap()
            .contains("PAGE_ONE_TEXT")
    );
    assert!(
        preview
            .extract_text(&[2])
            .unwrap()
            .contains("PAGE_ZERO_TEXT")
    );
    assert!(
        !preview
            .objects
            .values()
            .filter_map(|object| object.as_stream().ok())
            .filter_map(|stream| stream.decompressed_content().ok())
            .any(|content| content
                .windows(17)
                .any(|bytes| bytes == b"PAGE_OMITTED_TEXT"))
    );
}

#[test]
#[ignore = "Phase 1 benchmark requires MINERU_HAYRO_WRITE_BENCH_PDF"]
fn phase1_hayro_write_selected_page_benchmark() {
    let Ok(path) = std::env::var("MINERU_HAYRO_WRITE_BENCH_PDF") else {
        return;
    };
    let count = std::env::var("MINERU_HAYRO_WRITE_BENCH_PAGES")
        .map(|value| value.parse::<usize>().unwrap())
        .unwrap_or(200);
    assert!(count > 0);
    let source_pdf = pdf::parse_document(std::fs::read(path).unwrap(), &Limits::default()).unwrap();
    assert!(pdf::page_count(&source_pdf) >= count);
    let page_indices = (0..count).collect::<Vec<_>>();
    let overlay_pages = std::env::var_os("MINERU_HAYRO_WRITE_BENCH_NO_OVERLAY")
        .is_none()
        .then(|| {
            page_indices
                .iter()
                .map(|index| {
                    let mut result = page();
                    result.page_index = *index;
                    result
                })
                .collect::<Vec<_>>()
        });
    let proof =
        selected_page_preview(&source_pdf, &page_indices, overlay_pages.as_deref()).unwrap();
    let reread = Document::load_mem(&proof.asset.data).unwrap();
    assert_eq!(reread.get_pages().len(), count);
    assert_eq!(proof.selected_document.get_pages().len(), count);
    assert!(!proof.extracted_pdf.is_empty());
    for index in 0..count {
        assert_eq!(
            first_page_stream(&reread, index as u32 + 1),
            pdf::page_stream_for_preview_test(&source_pdf, index).unwrap()
        );
    }
    if let Ok(path) = std::env::var("MINERU_HAYRO_WRITE_BENCH_EXTRACTED_OUTPUT") {
        std::fs::write(path, &proof.extracted_pdf).unwrap();
    }
    if let Ok(path) = std::env::var("MINERU_HAYRO_WRITE_BENCH_OUTPUT") {
        std::fs::write(path, &proof.asset.data).unwrap();
    }
}
