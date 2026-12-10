use super::*;
use serde_json::{Value, json};

#[test]
fn stage_zero_fixture_has_closed_reference_schema_without_an_origin() {
    let model: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/official/arxiv_2410.21169v5/vlm/2410.21169v5_model.json"
    ))
    .unwrap();
    let middle: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/official/arxiv_2410.21169v5/vlm/2410.21169v5_middle.json"
    ))
    .unwrap();
    let flat: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/official/arxiv_2410.21169v5/vlm/2410.21169v5_content_list.json"
    ))
    .unwrap();
    let v2: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/official/arxiv_2410.21169v5/vlm/2410.21169v5_content_list_v2.json"
    ))
    .unwrap();
    let markdown =
        include_str!("../../../tests/fixtures/official/arxiv_2410.21169v5/vlm/2410.21169v5.md");

    assert_eq!(model.as_array().unwrap().len(), 3);
    assert_eq!(middle["_backend"], "vlm");
    assert_eq!(middle["_version_name"], "3.4.5");
    assert_eq!(middle["pdf_info"].as_array().unwrap().len(), 3);
    assert_eq!(middle["pdf_info"][1]["preproc_blocks"][0]["type"], "table");
    assert_eq!(middle["pdf_info"][1]["preproc_blocks"][5]["type"], "list");
    assert_eq!(flat[8]["type"], "table");
    assert_eq!(v2[1][0]["content"]["table_type"], "complex_table");
    assert!(markdown.contains("# 3 Methodology and Taxonomy"));
    assert!(!markdown.contains("Document Parsing Unveiled: Techniques"));

    let image_paths = [
        "cc9d646c918053bb628e661ed5772ce1ec4682952a90dc8e687eff8cb42f5df2.jpg",
        "c87758e60fb7ba943d6d429071e045b3ea6c5305534d4799a5797960ea34699e.jpg",
    ];
    for path in image_paths {
        assert!(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/official/arxiv_2410.21169v5/vlm/images")
                .join(path)
                .is_file()
        );
        assert!(middle.to_string().contains(path));
    }
    fn image_references(value: &Value, output: &mut Vec<String>) {
        match value {
            Value::Array(values) => {
                for value in values {
                    image_references(value, output);
                }
            }
            Value::Object(values) => {
                for (key, value) in values {
                    if matches!(key.as_str(), "image_path" | "img_path" | "path")
                        && value.as_str().is_some_and(|value| value.ends_with(".jpg"))
                    {
                        output.push(value.as_str().unwrap().into());
                    }
                    image_references(value, output);
                }
            }
            _ => {}
        }
    }
    let mut references = Vec::new();
    for value in [&middle, &flat, &v2] {
        image_references(value, &mut references);
    }
    assert!(!references.is_empty());
    for reference in references {
        assert!(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/official/arxiv_2410.21169v5/vlm/images")
                .join(reference.rsplit('/').next().unwrap())
                .is_file()
        );
    }
    assert!(
        std::fs::read_dir(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/official/arxiv_2410.21169v5/vlm")
        )
        .unwrap()
        .all(|entry| !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("origin"))
    );
}

#[test]
fn finalizes_adjacent_pages_as_one_document() {
    let refs = build_all(
        vec![
            page_at(
                0,
                vec![
                    block("ref_text", [0.1, 0.1, 0.9, 0.2], Some("[1] first")),
                    block("list", [0.1, 0.1, 0.9, 0.2], None),
                ],
            ),
            page_at(
                1,
                vec![
                    block("ref_text", [0.1, 0.1, 0.9, 0.2], Some("[2] second")),
                    block("list", [0.1, 0.1, 0.9, 0.2], None),
                ],
            ),
        ],
        true,
        true,
    )
    .unwrap();
    assert_eq!(
        refs.middle_json["pdf_info"][0]["para_blocks"][0]["blocks"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let list_tombstone = &refs.middle_json["pdf_info"][1]["para_blocks"][0];
    assert_eq!(list_tombstone["type"], "list");
    assert_eq!(list_tombstone["blocks"], json!([]));
    assert_eq!(list_tombstone["lines_deleted"], true);
    assert!(list_tombstone.get("cross_page").is_none());
    assert_eq!(
        refs.middle_json["pdf_info"][0]["para_blocks"][0]["blocks"][1]["lines"][0]["spans"][0]["cross_page"],
        true
    );

    // The route serializes these records after releasing page RGB.  Re-read them
    // before finalization to cover the document-scope staging seam specifically.
    let staged = vec![
        prepare_official_page_until(
            page_at(
                2,
                vec![
                    block("ref_text", [0.1, 0.1, 0.9, 0.2], Some("[3] third")),
                    block("list", [0.1, 0.1, 0.9, 0.2], None),
                ],
            ),
            usize::MAX,
            usize::MAX,
            None,
        )
        .unwrap(),
        prepare_official_page_until(
            page_at(
                3,
                vec![
                    block("ref_text", [0.1, 0.1, 0.9, 0.2], Some("[4] fourth")),
                    block("list", [0.1, 0.1, 0.9, 0.2], None),
                ],
            ),
            usize::MAX,
            usize::MAX,
            None,
        )
        .unwrap(),
    ];
    let pages = staged
        .into_iter()
        .map(|prepared| {
            serde_json::from_slice(&serde_json::to_vec(&prepared.page).unwrap()).unwrap()
        })
        .collect();
    let canonical = finalize_official_document_until(pages, true, true, None).unwrap();
    assert_eq!(
        canonical[0].middle_json["pdf_info"][0]["para_blocks"][0]["blocks"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        canonical[1].middle_json["pdf_info"][0]["para_blocks"][0]["type"],
        "list"
    );
    assert_eq!(
        canonical[1].middle_json["pdf_info"][0]["para_blocks"][0]["lines_deleted"],
        true
    );

    let first = page_at(
        0,
        vec![block(
            "table",
            [0.1, 0.7, 0.9, 0.9],
            Some("<table><tr><td>a</td></tr></table>"),
        )],
    );
    let second = page_at(
        1,
        vec![
            block("table_caption", [0.1, 0.05, 0.9, 0.09], Some("(continued)")),
            block(
                "table",
                [0.1, 0.1, 0.9, 0.3],
                Some("<table><tr><td>b</td></tr></table>"),
            ),
        ],
    );
    let merged = build_all(vec![first, second], true, true).unwrap();
    assert_eq!(merged.middle_json["pdf_info"][0]["page_idx"], 0);
    assert_eq!(merged.middle_json["pdf_info"][1]["page_idx"], 1);
    assert!(
        merged.middle_json["pdf_info"][0]["para_blocks"][0]["blocks"][0]["lines"][0]["spans"]
            [0]["html"]
            .as_str()
            .unwrap()
            .contains("<td>b</td>")
    );
    assert_eq!(
        merged.middle_json["pdf_info"][1]["para_blocks"][0]["type"],
        "table"
    );
    assert!(
        !merged.middle_json["pdf_info"][1]["para_blocks"][0]["blocks"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        merged.middle_json["pdf_info"][1]["para_blocks"][0]["blocks"][0]["lines_deleted"],
        true
    );
    assert!(
        merged.middle_json["pdf_info"][1]["para_blocks"][0]
            .get("angle")
            .is_none()
    );

    let no_table_merge = build_all(
        vec![
            page_at(
                0,
                vec![block(
                    "table",
                    [0.1, 0.7, 0.9, 0.9],
                    Some("<table>a</table>"),
                )],
            ),
            page_at(
                1,
                vec![
                    block("table_caption", [0.1, 0.05, 0.9, 0.09], Some("continued")),
                    block("table", [0.1, 0.1, 0.9, 0.3], Some("<table>b</table>")),
                ],
            ),
        ],
        true,
        false,
    )
    .unwrap();
    assert_eq!(
        no_table_merge.middle_json["pdf_info"][1]["para_blocks"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn reference_list_continues_past_an_emptied_page() {
    let refs = build_all(
        vec![
            page_at(
                0,
                vec![
                    block("ref_text", [0.1, 0.1, 0.9, 0.2], Some("[1] first")),
                    block("list", [0.1, 0.1, 0.9, 0.2], None),
                ],
            ),
            page_at(
                1,
                vec![
                    block("ref_text", [0.1, 0.1, 0.9, 0.2], Some("[2] second")),
                    block("list", [0.1, 0.1, 0.9, 0.2], None),
                ],
            ),
            page_at(
                2,
                vec![
                    block("ref_text", [0.1, 0.1, 0.9, 0.2], Some("[3] third")),
                    block("list", [0.1, 0.1, 0.9, 0.2], None),
                ],
            ),
        ],
        true,
        true,
    )
    .unwrap();
    assert_eq!(
        refs.middle_json["pdf_info"][0]["para_blocks"][0]["blocks"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    for page in 1..=2 {
        assert_eq!(
            refs.middle_json["pdf_info"][page]["para_blocks"][0]["type"],
            "list"
        );
        assert_eq!(
            refs.middle_json["pdf_info"][page]["para_blocks"][0]["blocks"],
            json!([])
        );
        assert_eq!(
            refs.middle_json["pdf_info"][page]["para_blocks"][0]["lines_deleted"],
            true
        );
    }
}

#[test]
fn table_continues_past_an_emptied_page() {
    let continuation = |content| {
        vec![
            block("table_caption", [0.1, 0.05, 0.9, 0.09], Some("(continued)")),
            block("table", [0.1, 0.1, 0.9, 0.3], Some(content)),
        ]
    };
    let tables = build_all(
        vec![
            page_at(
                0,
                vec![block(
                    "table",
                    [0.1, 0.7, 0.9, 0.9],
                    Some("<table><tr><td>a</td></tr></table>"),
                )],
            ),
            page_at(1, continuation("<table><tr><td>b</td></tr></table>")),
            page_at(2, continuation("<table><tr><td>c</td></tr></table>")),
        ],
        true,
        true,
    )
    .unwrap();
    let html =
        tables.middle_json["pdf_info"][0]["para_blocks"][0]["blocks"][0]["lines"][0]["spans"]
            [0]["html"]
            .as_str()
            .unwrap();
    assert!(
        html.contains("<td>a</td>") && html.contains("<td>b</td>") && html.contains("<td>c</td>")
    );
    for page in 1..=2 {
        assert_eq!(
            tables.middle_json["pdf_info"][page]["para_blocks"][0]["type"],
            "table"
        );
        assert!(
            !tables.middle_json["pdf_info"][page]["para_blocks"][0]["blocks"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            tables.middle_json["pdf_info"][page]["para_blocks"][0]["blocks"][0]["lines_deleted"],
            true
        );
        assert!(
            tables.middle_json["pdf_info"][page]["preproc_blocks"][0]["blocks"][0]["lines"]
                .as_array()
                .is_some_and(|lines| !lines.is_empty())
        );
    }
}

#[test]
fn caption_fallback_and_empty_list_marker_follow_magic_model() {
    let built = build_all(
        vec![page(vec![
            block("table_caption", [0.1, 0.1, 0.5, 0.15], Some("Table")),
            block("text", [0.5, 0.1, 0.9, 0.15], Some(" one")),
            block("table", [0.1, 0.16, 0.9, 0.4], Some("<table>x</table>")),
            block("list", [0.1, 0.5, 0.9, 0.6], None),
        ])],
        true,
        true,
    )
    .unwrap();
    let blocks = built.middle_json["pdf_info"][0]["preproc_blocks"]
        .as_array()
        .unwrap();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0]["blocks"].as_array().unwrap().len(), 3);
    assert_eq!(blocks[0]["blocks"][1]["type"], "table_caption");
}
