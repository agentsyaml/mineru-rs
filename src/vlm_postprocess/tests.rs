use super::clean::clean_block;
use super::containers::post_process;
use super::equations::{clean_text, formulas, normalize_equation};
use super::tables::otsl_html;
use crate::{BlockKind, ContentBlock, NormalizedBbox};
use serde_json::{Map, Value};

fn block(kind: &str, content: &str) -> ContentBlock {
    ContentBlock {
        kind: BlockKind::new(kind),
        bbox: NormalizedBbox::new(0., 0., 1., 1.).unwrap(),
        angle: None,
        content: Some(content.into()),
        merge_previous: false,
        metadata: Map::new(),
    }
}

fn boxed(
    kind: &str,
    content: Option<&str>,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
) -> ContentBlock {
    ContentBlock {
        kind: BlockKind::new(kind),
        bbox: NormalizedBbox::new(left, top, right, bottom).unwrap(),
        angle: None,
        content: content.map(str::to_owned),
        merge_previous: false,
        metadata: Map::new(),
    }
}

#[test]
fn class_output_variants_keep_their_semantics() {
    let mut table = block(
        BlockKind::IMAGE,
        "<|class_start|>\npure_table\n<|class_end|><|content_start|><fcel>A<lcel><|content_end|>",
    );
    let response = table.content.clone().unwrap();
    clean_block(&mut table, response);
    assert_eq!(table.kind.as_str(), BlockKind::TABLE);
    assert_eq!(
        table.content.as_deref(),
        Some("<table><tr><td colspan=\"2\">A</td></tr></table>")
    );

    let mut formula = block(
        BlockKind::IMAGE,
        "<|class_start|>pure_formula<|class_end|><|content_start|>\\[x\\]<|content_end|>",
    );
    let response = formula.content.clone().unwrap();
    clean_block(&mut formula, response);
    assert_eq!(formula.kind.as_str(), BlockKind::EQUATION);
    assert_eq!(formula.content.as_deref(), Some("x"));

    let mut chart = block(
        BlockKind::CHART,
        "<|CLASS_START|>chart<|CLASS_END|>\nsub-class: Bar Chart\n<content>January: 4</content>",
    );
    let response = chart.content.clone().unwrap();
    clean_block(&mut chart, response);
    assert_eq!(chart.kind.as_str(), BlockKind::CHART);
    assert_eq!(chart.content.as_deref(), Some("January: 4"));
    assert_eq!(chart.metadata["sub_type"], "Bar Chart");

    let mut image = block(
        BlockKind::IMAGE,
        "<|class_start|>natural_image<|class_end|>\ncaption: A red kite\n<content>Bird\nabove water</content>",
    );
    let response = image.content.clone().unwrap();
    clean_block(&mut image, response);
    assert_eq!(image.kind.as_str(), BlockKind::IMAGE);
    assert_eq!(image.content.as_deref(), Some("Bird\nabove water"));
    assert_eq!(image.metadata["caption"], "A red kite");
}

#[test]
fn otsl_images_and_table_formula_are_normalized() {
    let mut b = block(
        BlockKind::TABLE,
        "<fcel>A & B<lcel><nl><fcel>[ABCD] \\(x\\)",
    );
    b.metadata.insert(
        "_table_image_token_map".into(),
        serde_json::json!({"[ABCD]":"data:image/png;base64,x"}),
    );
    let response = b.content.clone().unwrap();
    clean_block(&mut b, response);
    assert_eq!(
        b.content.unwrap(),
        "<table><tr><td colspan=\"2\">A &amp; B</td></tr><tr><td><img src=\"data:image/png;base64,x\"/> <eq>x</eq></td></tr></table>"
    );
}

#[test]
fn otsl_hidden_cells_produce_real_row_and_col_spans() {
    assert_eq!(
        otsl_html("<fcel>A<lcel><nl><ucel><xcel>"),
        "<table><tr><td colspan=\"2\" rowspan=\"2\">A</td></tr><tr></tr></table>"
    );
}

#[test]
fn table_formula_regex_matches_literal_latex_delimiters() {
    assert_eq!(formulas(r"\(x\) \[x\]"), "<eq>x</eq> <eq>x</eq>");
}

#[test]
fn equations_and_text_are_cleaned_without_changing_ambiguous_math() {
    assert_eq!(normalize_equation(r"$$\left(x\right]$$"), r"\left(x\right]");
    assert_eq!(normalize_equation(r"\[\left(x\]"), r"\left(x\right.");
    assert_eq!(normalize_equation(r"\frac{a}{b"), r"\frac{a}b");
    assert_eq!(
        clean_text(r"Use \[\timesX ___ = y\] now."),
        r"Use \(\times X\) ___ \(= y\) now."
    );
    assert_eq!(clean_text(r"Range \[1-3\] stays."), r"Range \[1-3\] stays.");
    assert_eq!(
        clean_text(r"Keep \(\int\) intact."),
        r"Keep \(\int\) intact."
    );
    assert_eq!(
        clean_text(r"中文😀 \(甲 ___ 乙🚀\) 结束"),
        r"中文😀 \(甲\) ___ \(乙🚀\) 结束"
    );
}

#[test]
fn containers_follow_real_children_without_promoting_empty_equation_blocks() {
    let mut blocks = vec![
        boxed(BlockKind::EQUATION_BLOCK, None, 0., 0., 1., 1.),
        boxed(BlockKind::EQUATION, Some(r"\(a\)"), 0., 0., 0.4, 1.),
        boxed(BlockKind::EQUATION, Some(r"\(b\)"), 0.5, 0., 1., 1.),
        boxed(BlockKind::EQUATION_BLOCK, None, 0., 0., 0.1, 0.1),
    ];
    post_process(&mut blocks);
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].kind.as_str(), BlockKind::EQUATION);
    assert_eq!(
        blocks[0].content.as_deref(),
        Some(r"\begin{array}{l} a \\ b \end{array}")
    );
    assert_eq!(blocks[1].kind.as_str(), BlockKind::EQUATION_BLOCK);
}

#[test]
fn page_removes_absorbed_and_keeps_semantic_equation_blocks() {
    let mut absorbed = block(BlockKind::IMAGE, "gone");
    absorbed
        .metadata
        .insert("_absorbed_by_table".into(), Value::from(0));
    let mut blocks = vec![
        block(BlockKind::EQUATION_BLOCK, r"\(x\)"),
        block(BlockKind::LIST_ITEM, "- item"),
        absorbed,
    ];
    post_process(&mut blocks);
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].kind.as_str(), BlockKind::EQUATION);
    assert_eq!(blocks[0].content.as_deref(), Some("x"));
    assert_eq!(blocks[1].kind.as_str(), BlockKind::TEXT);
}
