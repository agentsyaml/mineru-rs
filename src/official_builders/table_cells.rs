use super::*;

pub(crate) fn parse_row(row: &str) -> Option<ParsedRow> {
    let tags = html_tags(row)?;
    let root = tags.first()?;
    if !row[..root.start].trim().is_empty()
        || root.kind != HtmlTagKind::Open
        || root.name != "tr"
        || root.self_closing
    {
        return None;
    }
    let mut stack: Vec<(String, usize, usize)> = Vec::new();
    let mut cells = Vec::new();
    let mut active_cell = None;
    let mut close_start = None;
    for tag in tags {
        match tag.kind {
            HtmlTagKind::Other => {}
            HtmlTagKind::Open => {
                if !tag.self_closing {
                    if matches!(tag.name.as_str(), "td" | "th") && stack.len() == 1 {
                        if active_cell.is_some() {
                            return None;
                        }
                        let open = &row[tag.start..tag.end];
                        active_cell = Some((
                            tag.start,
                            tag.end,
                            span_attribute(open, "colspan")?,
                            span_attribute(open, "rowspan")?,
                        ));
                    }
                    stack.push((tag.name, tag.start, tag.end));
                }
            }
            HtmlTagKind::Close => {
                let (name, start, open_end) = stack.pop()?;
                if name != tag.name {
                    return None;
                }
                if matches!(name.as_str(), "td" | "th") {
                    let (cell_start, _, colspan, rowspan) = active_cell.take()?;
                    cells.push(ParsedCell {
                        start: cell_start,
                        open_end,
                        content_end: tag.start,
                        end: tag.end,
                        colspan,
                        rowspan,
                    });
                }
                if name == "tr" {
                    if !stack.is_empty() || !row[tag.end..].trim().is_empty() {
                        return None;
                    }
                    close_start = Some(tag.start);
                    break;
                }
                let _ = start;
            }
        }
    }
    Some(ParsedRow {
        cells,
        close_start: close_start?,
    })
}

pub(crate) fn span_attribute(open: &str, wanted: &str) -> Option<usize> {
    let (range, value) = html_attribute(open, wanted)?;
    match (range.start == open.len(), value) {
        (true, _) => Some(1),
        (false, Some(value)) => value
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|value| *value > 0),
        (false, None) => None,
    }
}

pub(crate) fn html_attribute<'a>(
    open: &'a str,
    wanted: &str,
) -> Option<(std::ops::Range<usize>, Option<&'a str>)> {
    let bytes = open.as_bytes();
    let mut index = 1;
    while bytes
        .get(index)
        .is_some_and(|byte| !byte.is_ascii_whitespace() && *byte != b'>' && *byte != b'/')
    {
        index += 1;
    }
    while index < bytes.len() {
        while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
            index += 1;
        }
        if matches!(bytes.get(index), None | Some(b'>' | b'/')) {
            break;
        }
        let start = index;
        while bytes
            .get(index)
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'-' | b'_'))
        {
            index += 1;
        }
        if start == index {
            return None;
        }
        let name = &open[start..index];
        while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
            index += 1;
        }
        let value = if bytes.get(index) == Some(&b'=') {
            index += 1;
            while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
                index += 1;
            }
            let value_start = index;
            if matches!(bytes.get(index), Some(b'\'' | b'\"')) {
                let quote = bytes[index];
                index += 1;
                let quoted_start = index;
                while bytes.get(index) != Some(&quote) {
                    index += 1;
                    if index >= bytes.len() {
                        return None;
                    }
                }
                let result = &open[quoted_start..index];
                index += 1;
                Some(result)
            } else {
                while bytes
                    .get(index)
                    .is_some_and(|byte| !byte.is_ascii_whitespace() && *byte != b'>')
                {
                    index += 1;
                }
                Some(&open[value_start..index])
            }
        } else {
            None
        };
        if name.eq_ignore_ascii_case(wanted) {
            return Some((start..index, value));
        }
    }
    Some((open.len()..open.len(), None))
}

pub(crate) fn rewrite_span(cell: &str, name: &str, value: usize) -> Option<String> {
    let tag = html_tags(cell)?.first()?.clone();
    let open = &cell[..tag.end];
    let (range, existing) = html_attribute(open, name)?;
    let mut output = cell.to_owned();
    if existing.is_some() {
        let value_start = open[range.clone()]
            .find('=')
            .map(|offset| range.start + offset + 1)?;
        let mut start = value_start;
        while output
            .as_bytes()
            .get(start)
            .is_some_and(u8::is_ascii_whitespace)
        {
            start += 1;
        }
        let quote = output
            .as_bytes()
            .get(start)
            .copied()
            .filter(|byte| matches!(byte, b'\'' | b'\"'));
        start += usize::from(quote.is_some());
        let mut end = start;
        while output.as_bytes().get(end).is_some_and(|byte| match quote {
            Some(delimiter) => *byte != delimiter,
            None => !byte.is_ascii_whitespace() && *byte != b'>',
        }) {
            end += 1;
        }
        output.replace_range(start..end, &value.to_string());
    } else {
        output.insert_str(tag.end - 1, &format!(" {name}=\"{value}\""));
    }
    Some(output)
}

pub(crate) fn remove_span(cell: &str, name: &str) -> Option<String> {
    let tag = html_tags(cell)?.first()?.clone();
    let (range, existing) = html_attribute(&cell[..tag.end], name)?;
    if existing.is_none() {
        return Some(cell.into());
    }
    let mut output = cell.to_owned();
    let start = if range.start > 0 && output.as_bytes()[range.start - 1].is_ascii_whitespace() {
        range.start - 1
    } else {
        range.start
    };
    output.replace_range(start..range.end, "");
    Some(output)
}

pub(crate) fn row_cell_content(row: &TableRow, cell_index: usize) -> Option<String> {
    let cell = parse_row(&row.raw)?.cells.get(cell_index)?.clone();
    Some(row.raw[cell.open_end..cell.content_end].into())
}

pub(crate) fn replace_cell_content(
    row: &mut TableRow,
    cell_index: usize,
    content: &str,
) -> Option<()> {
    let cell = parse_row(&row.raw)?.cells.get(cell_index)?.clone();
    row.raw
        .replace_range(cell.open_end..cell.content_end, content);
    Some(())
}

pub(crate) fn set_row_cell_span(
    row: &mut TableRow,
    cell_index: usize,
    name: &str,
    value: usize,
) -> Option<()> {
    let cell = parse_row(&row.raw)?.cells.get(cell_index)?.clone();
    let replacement = if value == 1 {
        remove_span(&row.raw[cell.start..cell.end], name)?
    } else {
        rewrite_span(&row.raw[cell.start..cell.end], name, value)?
    };
    row.raw.replace_range(cell.start..cell.end, &replacement);
    Some(())
}

pub(crate) fn cell_text(content: &str) -> String {
    let Some(tags) = html_tags(content) else {
        return html_unescape(content);
    };
    let mut output = String::new();
    let mut cursor = 0;
    for tag in tags {
        output.push_str(&content[cursor..tag.start]);
        cursor = tag.end;
    }
    output.push_str(&content[cursor..]);
    html_unescape(&output)
}

pub(crate) fn full_to_half(value: &str) -> String {
    value
        .chars()
        .map(|character| match character {
            '！'..='～' => char::from_u32(character as u32 - 0xfee0).expect("full-width ASCII"),
            _ => character,
        })
        .collect()
}

pub(crate) fn cell_has_semantic_content(row: &TableRow, cell_index: usize) -> Option<bool> {
    let content = row_cell_content(row, cell_index)?;
    if !cell_text(&content).trim().is_empty() {
        return Some(true);
    }
    Some(html_tags(&content)?.iter().any(|tag| {
        tag.kind == HtmlTagKind::Open
            && matches!(
                tag.name.as_str(),
                "img" | "svg" | "math" | "eq" | "table" | "figure" | "object" | "embed" | "canvas"
            )
    }))
}
