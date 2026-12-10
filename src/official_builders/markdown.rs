use super::*;

pub(crate) fn render_block(block: &Block, formula_enable: bool) -> String {
    merge_para_with_text(block, formula_enable, true, false)
}

pub(crate) fn render_list_item(block: &Block) -> String {
    merge_para_with_text(block, true, true, true)
}

pub(crate) fn markdown_text(content: &str) -> String {
    let normalized: String = content
        .chars()
        .map(|c| match c {
            '\u{ff10}'..='\u{ff19}' | '\u{ff21}'..='\u{ff3a}' | '\u{ff41}'..='\u{ff5a}' => {
                char::from_u32(c as u32 - 0xfee0).expect("full-width ASCII")
            }
            _ => c,
        })
        .collect();
    let mut output = String::new();
    let mut backslashes = 0;
    for c in normalized.chars() {
        if matches!(c, '*' | '_' | '`' | '~' | '$') && backslashes % 2 == 0 {
            output.push('\\');
        }
        output.push(c);
        backslashes = if c == '\\' { backslashes + 1 } else { 0 };
    }
    output
}

pub(crate) fn is_cjk(character: char) -> bool {
    matches!(character,
        '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' |
        '\u{3040}'..='\u{309f}' | '\u{30a0}'..='\u{30ff}' | '\u{ac00}'..='\u{d7af}'
    )
}

pub(crate) fn has_following_joinable_span(block: &Block, line_idx: usize, span_idx: usize) -> bool {
    block.lines[line_idx..]
        .iter()
        .enumerate()
        .flat_map(|(offset, line)| line.spans[if offset == 0 { span_idx + 1 } else { 0 }..].iter())
        .any(|span| match span {
            Span::Text(content) => !normalize_full_width(content).trim().is_empty(),
            Span::InlineEquation(content) => !content.trim().is_empty(),
            _ => false,
        })
}

pub(crate) fn escape_leading_block_marker(value: &mut String) {
    let prefix = value
        .char_indices()
        .take_while(|(_, character)| matches!(character, ' ' | '\t'))
        .take(4)
        .last()
        .map_or(0, |(index, character)| index + character.len_utf8());
    if value[..prefix].chars().count() > 3 {
        return;
    }
    let rest = &value[prefix..];
    let marker_len = if rest.starts_with('+') || rest.starts_with('-') {
        1
    } else {
        rest.chars()
            .take_while(|character| *character == '#')
            .count()
    };
    if marker_len > 0 && marker_len <= 6 && rest[marker_len..].starts_with([' ', '\t']) {
        value.insert(prefix, '\\');
    }
}

pub(crate) fn merge_para_with_text(
    block: &Block,
    formula_enable: bool,
    escape_block_marker: bool,
    is_list_child: bool,
) -> String {
    let escape_markdown_text = block.kind != "code_body";
    let aggregate_text: String = block
        .lines
        .iter()
        .flat_map(|line| &line.spans)
        .filter_map(|span| match span {
            Span::Text(content) => Some(normalize_full_width(content)),
            _ => None,
        })
        .collect();
    // ponytail: fastText compatibility ceiling; replace with the bundled source model when exact language classification is required.
    let cjk_block = aggregate_text.chars().any(is_cjk);
    let mut output = String::new();
    for (line_idx, line) in block.lines.iter().enumerate() {
        for (span_idx, span) in line.spans.iter().enumerate() {
            let mut value = match span {
                Span::Text(content) => {
                    let content = normalize_full_width(content);
                    if escape_markdown_text {
                        markdown_text(&content)
                    } else {
                        content
                    }
                }
                Span::InlineEquation(content) => format!("${content}$"),
                Span::InterlineEquation(content) if formula_enable => {
                    format!("\n$$\n{content}\n$$\n")
                }
                Span::InterlineEquation(_) => block
                    .image_path
                    .as_ref()
                    .map(|path| format!("![](images/{path})"))
                    .unwrap_or_default(),
                _ => String::new(),
            };
            value = value.trim().into();
            if value.is_empty() {
                continue;
            }
            let is_last_span = span_idx + 1 == line.spans.len();
            let following = has_following_joinable_span(block, line_idx, span_idx);
            let hyphenated_line_end = matches!(span, Span::Text(_))
                && span_idx + 1 == line.spans.len()
                && value.ends_with(['-', '\u{00ad}', '\u{2010}', '\u{2011}', '\u{2043}'])
                && value
                    [..value.len() - value.chars().last().expect("ends with hyphen").len_utf8()]
                    .split_whitespace()
                    .last()
                    .is_some_and(|word| word.bytes().all(|byte| byte.is_ascii_alphabetic()));
            if cjk_block {
                output.push_str(&value);
                if following && (!is_last_span || matches!(span, Span::InlineEquation(_))) {
                    output.push(' ');
                }
            } else if hyphenated_line_end {
                let next_starts_lowercase = block
                    .lines
                    .get(line_idx + 1)
                    .and_then(|line| line.spans.first())
                    .and_then(|span| match span {
                        Span::Text(content) if !normalize_full_width(content).is_empty() => {
                            normalize_full_width(content).chars().next()
                        }
                        _ => None,
                    })
                    .is_some_and(|character| character.is_ascii_lowercase());
                if next_starts_lowercase {
                    value.pop();
                }
                output.push_str(&value);
            } else {
                output.push_str(&value);
                if following {
                    output.push(' ');
                }
            }
        }
    }
    if escape_block_marker && !is_list_child {
        escape_leading_block_marker(&mut output);
    }
    output
}

pub(crate) fn normalize_full_width(content: &str) -> String {
    content
        .chars()
        .map(|c| match c {
            '\u{ff10}'..='\u{ff19}' | '\u{ff21}'..='\u{ff3a}' | '\u{ff41}'..='\u{ff5a}' => {
                char::from_u32(c as u32 - 0xfee0).expect("full-width ASCII")
            }
            _ => c,
        })
        .collect()
}
