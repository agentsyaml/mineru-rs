use super::*;
use std::collections::BTreeMap;

#[test]
fn malformed_single_line_code_fence_has_empty_body() {
    assert_eq!(code_content("```"), "");
}

#[test]
fn inline_matcher_keeps_python_substring_carriers() {
    let uri = "data:image/png;base64,YQ==";
    let mut assets = BTreeMap::new();
    let output = inline_images(
        &format!("prose src=\"{uri}\" data-src=\"{uri}\""),
        &mut assets,
        usize::MAX,
    )
    .unwrap();
    assert_eq!(assets.len(), 1);
    assert!(!output.contains(uri));
    let garbage = "data:image/png;base64,%%%";
    assert_eq!(
        inline_images("src=\"data:image/png;base64,%%%\"", &mut assets, usize::MAX).unwrap(),
        format!("src=\"{}.png\"", sha(garbage.as_bytes()))
    );
}

#[test]
fn source_markdown_and_colspan_repairs_are_preserved() {
    assert_eq!(markdown_text("Ｈｅｌｌｏ *x*"), "Hello \\*x\\*");
    assert_eq!(markdown_text("  # heading "), "  # heading ");
    let mut rows = vec![TableRow {
        raw: "<tr><td>a</td><td>b</td></tr>".into(),
        deleted: false,
    }];
    let structure = TableRow {
        raw: "<tr><td colspan=\"2\">a</td><td colspan=\"2\">b</td></tr>".into(),
        deleted: false,
    };
    let matching = rows[0].clone();
    adjust_colspans(&mut rows, 0, &[2], &structure, &matching, 4).unwrap();
    assert_eq!(rows[0].raw.matches("colspan=\"2\"").count(), 2);

    let mut rows = vec![TableRow {
        raw: "<tr><td>a</td><td>b</td></tr>".into(),
        deleted: false,
    }];
    let structure = TableRow {
        raw: "<tr><td colspan=\"2\">a</td><td>b</td><td>c</td></tr>".into(),
        deleted: false,
    };
    let matching = rows[0].clone();
    adjust_colspans(&mut rows, 0, &[2], &structure, &matching, 4).unwrap();
    assert_eq!(rows[0].raw, "<tr><td>a</td><td>b</td></tr>");

    let mut code = table_node("<table></table>", 100, None);
    let Node::Visual { body, .. } = &mut code else {
        unreachable!()
    };
    body.kind = "code_body".into();
    body.guess_lang = Some("rust".into());
    body.lines = vec![Line {
        bbox: [0; 4],
        spans: vec![Span::Text("let x = *raw*;".into())],
    }];
    assert_eq!(
        code_markdown(body, Some("code")),
        "```rust\nlet x = *raw*;\n```"
    );
    body.lines[0].spans = vec![Span::Text("<x>".into())];
    assert_eq!(
        code_markdown(body, Some("algorithm")),
        "<div class=\"mineru-algorithm\" style=\"white-space: pre-wrap; font-family:monospace;\">\n&lt;x&gt;\n</div>"
    );
}

#[test]
fn paragraph_and_code_rendering_follow_source_escaping_rules() {
    let text = |content: &str| Block {
        kind: "text".into(),
        bbox: [0; 4],
        angle: 0,
        lines: vec![Line {
            bbox: [0; 4],
            spans: vec![Span::Text(content.into())],
        }],
        index: 0,
        merge_prev: None,
        sub_type: None,
        guess_lang: None,
        image_path: None,
        cell_merge: None,
        cross_page: false,
        lines_deleted: false,
    };
    assert_eq!(render_block(&text("#abc"), true), "#abc");
    assert_eq!(render_block(&text("\t# abc"), true), "\\# abc");
    assert_eq!(
        render_block(&text(r"\* odd \\* even"), true),
        r"\* odd \\\* even"
    );
    let mut caption = text("# caption");
    caption.kind = "caption".into();
    assert_eq!(render_block(&caption, true), "\\# caption");
    assert_eq!(
        markdown_node(
            &Node::List {
                marker: text(""),
                items: vec![text("- item")],
            },
            true,
            true,
        ),
        "- item"
    );
    assert_eq!(render_list_item(&text("# item")), "# item");

    let mut code = text("*x*");
    code.kind = "code_body".into();
    assert_eq!(code_markdown(&code, Some("code")), "```txt\n*x*\n```");

    code.lines = vec![
        Line {
            bbox: [0; 4],
            spans: vec![Span::Text("inter-".into())],
        },
        Line {
            bbox: [0; 4],
            spans: vec![Span::Text("national".into())],
        },
    ];
    assert_eq!(
        code_markdown(&code, Some("code")),
        "```txt\ninternational\n```"
    );
    code.lines[1].spans = vec![Span::Text("National".into())];
    assert_eq!(
        code_markdown(&code, Some("code")),
        "```txt\ninter-National\n```"
    );
    code.lines = vec![
        Line {
            bbox: [0; 4],
            spans: vec![Span::Text("中文".into())],
        },
        Line {
            bbox: [0; 4],
            spans: vec![Span::Text("测试".into())],
        },
    ];
    assert_eq!(code_markdown(&code, Some("code")), "```txt\n中文测试\n```");
    code.lines = vec![Line {
        bbox: [0; 4],
        spans: vec![Span::InlineEquation(" x ".into())],
    }];
    assert_eq!(code_markdown(&code, Some("code")), "```txt\n$ x $\n```");

    code.lines[0].spans = vec![
        Span::Text("Ａ < &".into()),
        Span::InlineEquation("x<y&z".into()),
        Span::InlineEquation("q".into()),
    ];
    assert_eq!(
        code_markdown(&code, Some("algorithm")),
        "<div class=\"mineru-algorithm\" style=\"white-space: pre-wrap; font-family:monospace;\">\nA &lt; &amp;$x&lt;y&amp;z$ $q$\n</div>"
    );
    code.lines[0].spans = vec![Span::Text("text".into()), Span::InlineEquation("x".into())];
    assert_eq!(
        code_markdown(&code, Some("algorithm")),
        "<div class=\"mineru-algorithm\" style=\"white-space: pre-wrap; font-family:monospace;\">\ntext$x$\n</div>"
    );
    code.lines = vec![Line {
        bbox: [0; 4],
        spans: vec![Span::Text(" \t".into())],
    }];
    assert_eq!(code_markdown(&code, Some("algorithm")), "");
    code.lines[0].spans = vec![
        Span::InlineEquation("x ".into()),
        Span::InlineEquation("y".into()),
    ];
    assert_eq!(
        code_markdown(&code, Some("algorithm")),
        "<div class=\"mineru-algorithm\" style=\"white-space: pre-wrap; font-family:monospace;\">\n$x $ $y$\n</div>"
    );
}
