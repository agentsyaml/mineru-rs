use super::*;
use image::GenericImageView;
use serde_json::json;
use std::collections::BTreeMap;

#[test]
fn table_merge_keeps_partial_or_unflagged_incoming_rows() {
    let previous = table_node("<table><tr><td>a</td><td>b</td></tr></table>", 100, None);
    let none = table_node(
        "<table><tr><td>c</td><td>d</td></tr></table>",
        100,
        Some(json!([0, 0])),
    );
    let partial = table_node(
        "<table><tr><td>c</td><td>d</td></tr></table>",
        100,
        Some(json!([1, 0])),
    );
    let no_flags = table_node("<table><tr><td>c</td><td>d</td></tr></table>", 100, None);
    assert!(
        merged_table_html(&previous, &none)
            .unwrap()
            .contains("<td>c</td><td>d</td>")
    );
    let html = merged_table_html(&previous, &partial).unwrap();
    assert!(html.contains("<td>ac</td><td>b</td>") && html.contains("<td></td><td>d</td>"));
    assert!(
        merged_table_html(&previous, &no_flags)
            .unwrap()
            .contains("<td>c</td><td>d</td>")
    );
}

#[test]
fn table_merge_rejects_bad_structure_without_mutating_inputs() {
    let previous = table_node(
        "<table><tr><td colspan=\"2\">a</td></tr></table>",
        100,
        None,
    );
    let current = table_node("<table><tr><td>a</td><td>b</td></tr></table>", 100, None);
    let malformed = table_node("<table><tr><td>broken</tr></table>", 100, None);
    let narrow = table_node("<table><tr><td colspan=\"2\">b</td></tr></table>", 80, None);
    assert!(merged_table_html(&previous, &current).is_some());
    assert!(merged_table_html(&previous, &malformed).is_none());
    assert!(merged_table_html(&previous, &narrow).is_none());
    assert_eq!(
        body_data(&previous).2.unwrap(),
        "<table><tr><td colspan=\"2\">a</td></tr></table>"
    );
    for invalid in [
        "<table><tr><td>a</td></tr></table><table><tr><td>b</td></tr></table>",
        "text<table><tr><td>a</td></tr></table>",
        "<table><tr><td>a</td></tr>",
    ] {
        assert!(TableDocument::parse(invalid).is_none());
    }
}

#[test]
fn table_headers_entities_and_continuation_markers_follow_pinned_rules() {
    let previous = table_node(
        "<table><thead><tr><th colspan=\"2\">A</th></tr></thead><tbody><tr><td>a</td><td>b</td></tr></tbody></table>",
        100,
        None,
    );
    let current = table_node(
        "<table><thead><tr><th colspan=\"2\">A</th></tr></thead><tbody><tr><td>c</td><td>d</td></tr></tbody></table>",
        100,
        None,
    );
    let html = merged_table_html(&previous, &current).unwrap();
    assert_eq!(html.matches("<th colspan=\"2\">A</th>").count(), 1);
    assert!(html.contains("<td>c</td><td>d</td>"));
    assert!(is_continuation_text("Table 1 (cont’d)"));
    for marker in [
        "(续)",
        "(续表)",
        "(续上表)",
        "(continued)",
        "(cont.)",
        "(…continued)",
        "continued",
        "续表",
    ] {
        assert!(
            is_continuation_text(&format!("Table 1 {marker}")),
            "{marker}"
        );
    }
    assert!(!is_continuation_text("continuation"));
    assert!(!is_continuation_text("discontinued"));
    assert_eq!(
        output_html("<eq>&#x3B1; &amp; &nbsp;</eq>"),
        " $α & \u{a0}$ "
    );
    assert_eq!(
        html_unescape("&NotEqualTilde; &#128; &#x1f642; &frac34;"),
        "≂̸ € 🙂 ¾"
    );
}

#[test]
fn html_unescape_uses_python_numeric_recovery() {
    assert_eq!(
        html_unescape("&copy &#x80; &#0; &#xD800; &#x110000; &NotEqualTilde;"),
        "© € � � � ≂\u{338}"
    );
    assert_eq!(
        html_unescape("&notit &notit; &AMPx &ThickSpace; &#13; &#1; &#xFDD0; &acE;"),
        "¬it &notit; &x \u{205f}\u{200a} \r   ∾\u{333}"
    );
    assert_eq!(
        html_unescape("&#129; &#141; &#157;"),
        "\u{81} \u{8d} \u{9d}"
    );
}

#[test]
fn table_document_keeps_source_fragments_and_tbody_append_slot() {
    let previous = table_node(
        "<table data-root=\"x\"><!--lead--><thead data-head=\"y\"><tr data-h=\"1\"><th>H</th></tr></thead><!--between--><tbody id=\"body\"><!--before--><tr data-old=\"1\"><td>old</td></tr><!--tail--></tbody><!--after--></table>",
        100,
        None,
    );
    let current = table_node(
        "<table><thead><tr><th>H</th></tr></thead><tbody><tr data-new=\"1\"><td>new</td></tr></tbody></table>",
        100,
        None,
    );
    let html = merged_table_html(&previous, &current).unwrap();
    assert!(html.starts_with("<table data-root=\"x\"><!--lead--><thead data-head=\"y\">"));
    assert!(html.contains("<!--before--><tr data-old=\"1\"><td>old</td></tr><!--tail--><tr data-new=\"1\"><td>new</td></tr></tbody><!--after-->"));
    assert!(
        merged_table_html(
            &previous,
            &table_node(
                "<table><tr><td><table><tr><td>nested</td></tr></table></td></tr></table>",
                100,
                None
            )
        )
        .is_none()
    );
}

#[test]
fn table_state_uses_strict_visual_and_boundary_metrics() {
    let strict_previous = build_table_state(
        "<table><tr><th>Ａ&nbsp;B</th><th>C</th></tr><tr><td>old</td><td>1</td></tr></table>",
    )
    .unwrap();
    let strict_current = build_table_state(
        "<table><tr><th>A\u{a0}B</th><th>C</th></tr><tr><td>new</td><td>2</td></tr></table>",
    )
    .unwrap();
    assert_eq!(
        detect_table_headers(&strict_previous, &strict_current)
            .unwrap()
            .0,
        1
    );

    let visual_previous = build_table_state(
        "<table><tr><th colspan=\"2\">H</th></tr><tr><td>a</td><td>b</td></tr></table>",
    )
    .unwrap();
    let visual_current =
        build_table_state("<table><tr><th>H</th></tr><tr><td>c</td><td>d</td></tr></table>")
            .unwrap();
    assert_eq!(
        detect_table_headers(&visual_previous, &visual_current)
            .unwrap()
            .0,
        1
    );

    let rowspan = build_table_state("<table><tr><th rowspan=\"2\">A</th><th>B</th></tr><tr><th rowspan=\"2\">C</th></tr><tr><th>D</th></tr><tr><td>x</td><td>y</td></tr></table>").unwrap();
    assert_eq!(expand_header_rowspans(&rowspan.rows, 1), Some(3));
    assert!(
        merged_table_html(
            &table_node("<table><tr><th>H</th></tr></table>", 100, None),
            &table_node("<table><tr><th>H</th></tr></table>", 100, None),
        )
        .is_some()
    );

    let previous = build_table_state(
        "<table><tr><td rowspan=\"2\">A</td><td>B</td></tr><tr><td>C</td></tr></table>",
    )
    .unwrap();
    let actual = build_table_state("<table><tr><td>D</td></tr></table>").unwrap();
    let rendered =
        build_table_state("<table><tr><td colspan=\"2\">D</td><td>E</td></tr></table>").unwrap();
    assert!(rows_match(&previous, &actual).unwrap());
    assert!(rows_match(&previous, &rendered).unwrap());
    assert!(compatible_tables(&strict_previous, &strict_current).unwrap());
}

#[test]
fn table_rowspan_tail_clipping_and_semantic_cell_carry_follow_source() {
    let carried = merged_table_html(
        &table_node("<table><tr><td>A</td><td>B</td></tr></table>", 100, None),
        &table_node(
            "<table><tr><td rowspan=\"2\"></td><td>C</td></tr><tr><td>D</td></tr></table>",
            100,
            Some(json!([0, 1])),
        ),
    )
    .unwrap();
    assert!(carried.contains("<td>A</td><td>BC</td>"));
    assert!(
        carried.contains("<tr><td></td><td>D</td></tr>"),
        "{carried}"
    );

    let clipped = merged_table_html(
        &table_node(
            "<table><tr><td rowspan=\"2\">A</td><td>B</td></tr></table>",
            100,
            None,
        ),
        &table_node(
            "<table><tr><td rowspan=\"2\"></td><td>C</td></tr><tr><td>D</td></tr></table>",
            100,
            None,
        ),
    )
    .unwrap();
    assert!(clipped.contains("<tr><td>C</td></tr>"));
    assert_eq!(clipped.matches("rowspan=\"2\"").count(), 1);
}

#[test]
fn subtype_cell_merge_and_vector_gates_match_source() {
    let mut table = block(
        "table",
        [0.1, 0.1, 0.9, 0.3],
        Some("<table><tr><td>x</td></tr></table>"),
    );
    table.extra.insert("cell_merge".into(), json!([]));
    let mut image = block("image", [0.1, 0.4, 0.3, 0.6], None);
    image.sub_type = Some(String::new());
    let mut chart = block("chart", [0.4, 0.4, 0.6, 0.6], None);
    chart.sub_type = Some("bar".into());
    let mut image_block = block("image_block", [0.7, 0.4, 0.9, 0.6], None);
    image_block.sub_type = Some("ignored".into());
    let built = build_all(
        vec![page(vec![table, image, chart, image_block])],
        true,
        true,
    )
    .unwrap();
    let blocks = &built.middle_json["pdf_info"][0]["preproc_blocks"];
    assert!(blocks[0].get("cell_merge").is_none());
    assert!(blocks[1].get("sub_type").is_none());
    assert_eq!(blocks[2]["sub_type"], "bar");
    assert!(blocks[3].get("sub_type").is_none());

    let mut truthy = block(
        "table",
        [0.1, 0.1, 0.9, 0.3],
        Some("<table><tr><td>x</td></tr></table>"),
    );
    truthy.extra.insert("cell_merge".into(), json!([0]));
    let truthy = build_all(vec![page(vec![truthy])], true, true).unwrap();
    assert_eq!(
        truthy.middle_json["pdf_info"][0]["preproc_blocks"][0]["cell_merge"],
        json!([0])
    );
    assert_eq!(
        truthy.middle_json["pdf_info"][0]["preproc_blocks"][0]["blocks"][0]["cell_merge"],
        json!([0])
    );

    let mut assets = BTreeMap::new();
    let output = inline_images(
        "src=\"data:image/wmf;base64,AAAA\" src=\"data:image/emf;base64,BBBB\"",
        &mut assets,
        usize::MAX,
    )
    .unwrap();
    assert!(!output.contains("data:image/"));
    assert_eq!(assets.len(), 1);
    let vector = assets.values().next().unwrap();
    assert_eq!(vector.media_type, "image/jpeg");
    assert_eq!(
        image::load_from_memory(&vector.data).unwrap().dimensions(),
        (320, 180)
    );
}

#[test]
fn table_body_headers_and_rowspan_are_skipped_like_source() {
    let previous = table_node(
        "<table><tbody><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></tbody></table>",
        100,
        None,
    );
    let current = table_node(
        "<table><tbody><tr><th rowspan=\"2\">A</th><th>B</th></tr><tr><th>B2</th></tr><tr><td>3</td><td>4</td></tr></tbody></table>",
        100,
        None,
    );
    // Visual fallback accepts the first repeated row despite its rowspan;
    // expansion drops the covered second header row too.
    let merged = merged_table_html(&previous, &current).unwrap();
    assert!(merged.contains("<td>3</td><td>4</td>"));
    assert!(!merged.contains("B2"));
}
