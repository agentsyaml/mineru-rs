use super::*;
use crate::NormalizedBbox;
use image::RgbImage;
use serde_json::json;

#[test]
fn fixture_shapes_come_from_grouped_table_list_equation_and_chrome() {
    let mut text = block("text", [0.1, 0.5, 0.9, 0.6], Some("one \\( x \\)"));
    text.merge_prev = Some(false);
    let mut reference = block("ref_text", [0.1, 0.6, 0.9, 0.7], Some("two"));
    reference.merge_prev = Some(true);
    let built = build_all(
        vec![page(vec![
            block("header", [0.1, 0.01, 0.9, 0.05], Some("chrome")),
            block("table_caption", [0.1, 0.1, 0.9, 0.15], Some("Table 1")),
            block(
                "table",
                [0.1, 0.16, 0.9, 0.4],
                Some("<table><tr><td>x</td></tr></table>"),
            ),
            text,
            reference,
            block("list", [0.1, 0.5, 0.9, 0.7], None),
            block("equation", [0.1, 0.72, 0.9, 0.8], Some("\\[ x = y \\]")),
            block("image", [0.1, 0.81, 0.9, 0.86], Some("diagram")),
            block("image_caption", [0.1, 0.87, 0.9, 0.89], Some("Fig. 1")),
            block("page_footnote", [0.1, 0.9, 0.9, 0.95], Some("foot")),
        ])],
        true,
        true,
    )
    .unwrap();
    let info = &built.middle_json["pdf_info"][0];
    assert_eq!(info["preproc_blocks"][0]["type"], "table");
    assert_eq!(
        info["preproc_blocks"][0]["blocks"][0]["type"],
        "table_caption"
    );
    assert_eq!(info["preproc_blocks"][0]["blocks"][1]["type"], "table_body");
    assert_eq!(info["preproc_blocks"][1]["type"], "list");
    assert_eq!(
        info["preproc_blocks"][1]["blocks"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(info["preproc_blocks"][2]["type"], "interline_equation");
    assert_eq!(info["discarded_blocks"].as_array().unwrap().len(), 2);
    assert_eq!(built.content_list[0]["type"], "table");
    assert_eq!(built.content_list[1]["type"], "list");
    assert_eq!(built.content_list[2]["type"], "equation");
    assert_eq!(built.content_list[3]["image_caption"], json!(["Fig. 1"]));
    assert_eq!(
        built.content_list_v2[0][0]["content"]["html"],
        "<table><tr><td>x</td></tr></table>"
    );
    assert_eq!(
        built.content_list_v2[0][1]["content"]["list_type"],
        "text_list"
    );
    assert_eq!(
        built.content_list_v2[0][3]["content"]["image_caption"],
        json!([{"type":"text","content":"Fig. 1"}])
    );
    assert!(built.markdown.contains("Table 1\n\n<table"));
    assert!(built.markdown.contains("one $x$  \ntwo"));
    assert!(built.markdown.contains("$$\n x = y\n$$"));
    assert!(!built.markdown.contains("chrome"));
}

#[test]
fn presentation_flags_only_change_markdown_fallbacks() {
    let blocks = vec![
        block(
            "table",
            [0.1, 0.1, 0.9, 0.4],
            Some("<table><tr><td>x</td></tr></table>"),
        ),
        block("equation", [0.1, 0.5, 0.9, 0.6], Some("\\[ x \\]")),
    ];
    let enabled = build_all(vec![page(blocks.clone())], true, true).unwrap();
    let disabled = build_all(vec![page(blocks)], false, false).unwrap();
    assert_eq!(enabled.content_list, disabled.content_list);
    assert_eq!(enabled.content_list_v2, disabled.content_list_v2);
    assert!(enabled.markdown.contains("<table"));
    assert!(enabled.markdown.contains("$$\n x\n$$"));
    assert_eq!(disabled.markdown.matches("![](images/").count(), 2);
}

#[test]
fn rejects_every_malformed_carrier_and_orphan_relation() {
    let valid = block("text", [0.1, 0.1, 0.9, 0.9], Some("x"));
    let mut bad_bbox = valid.clone();
    bad_bbox.bbox = Some(NormalizedBbox {
        left: f32::NAN,
        top: 0.0,
        right: 1.0,
        bottom: 1.0,
    });
    let mut missing_angle = valid.clone();
    missing_angle.angle = None;
    let mut missing_bbox = valid.clone();
    missing_bbox.bbox = None;
    let invalid_pages = vec![
        OfficialBuildPage {
            render_scale: 0.0,
            ..page(vec![valid.clone()])
        },
        OfficialBuildPage {
            render_scale: f32::NAN,
            ..page(vec![valid.clone()])
        },
        OfficialBuildPage {
            page_size_points: [0.0, 100.0],
            ..page(vec![valid.clone()])
        },
        OfficialBuildPage {
            rgb: RgbImage::new(99, 100),
            ..page(vec![valid.clone()])
        },
    ];
    for invalid in invalid_pages {
        assert!(build_all(vec![invalid], true, true).is_err());
    }
    assert!(build_all(vec![page(vec![bad_bbox])], true, true).is_err());
    assert!(build_all(vec![page(vec![missing_angle])], true, true).is_err());
    assert!(build_all(vec![page(vec![missing_bbox])], true, true).is_err());
    assert!(
        build_all(
            vec![page(vec![block("unknown", [0.1, 0.1, 0.9, 0.9], None)])],
            true,
            true
        )
        .is_err()
    );
    let orphan = build_all(
        vec![page(vec![block(
            "caption",
            [0.1, 0.1, 0.9, 0.2],
            Some("orphan"),
        )])],
        true,
        true,
    )
    .unwrap();
    assert_eq!(
        orphan.middle_json["pdf_info"][0]["para_blocks"][0]["type"],
        "text"
    );
    assert!(
        build_all(
            vec![page(vec![block(
                "list",
                [0.1, 0.1, 0.9, 0.2],
                Some("lost")
            )])],
            true,
            true
        )
        .is_err()
    );
    assert!(
        build_all(
            vec![page(vec![block("equation", [0.1, 0.1, 0.9, 0.2], None)])],
            true,
            true
        )
        .is_ok()
    );

    let reversed = block("text", [0.9, 0.8, 0.1, 0.2], Some("x"));
    let built = build_all(vec![page(vec![reversed])], true, true).unwrap();
    assert_eq!(
        built.middle_json["pdf_info"][0]["preproc_blocks"][0]["bbox"],
        json!([10, 20, 90, 80])
    );
}

#[test]
fn accepts_every_layout_type_without_inventing_suppressed_content() {
    let blocks = ["formula_number", "index", "list_item", "equation_block"]
        .into_iter()
        .map(|kind| block(kind, [0.1, 0.1, 0.9, 0.2], None))
        .collect();
    let built = build_all(vec![page(blocks)], false, false).unwrap();
    assert!(!built.middle_json.to_string().contains("recognized"));
}
