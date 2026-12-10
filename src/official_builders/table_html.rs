#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HtmlTagKind {
    Open,
    Close,
    Other,
}

#[derive(Clone)]
pub(crate) struct HtmlTag {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) kind: HtmlTagKind,
    pub(super) name: String,
    pub(super) self_closing: bool,
}

pub(crate) fn html_tags(html: &str) -> Option<Vec<HtmlTag>> {
    let bytes = html.as_bytes();
    let mut tags = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'<' {
            index += html[index..].chars().next()?.len_utf8();
            continue;
        }
        let start = index;
        if bytes.get(index + 1..index + 4) == Some(b"!--") {
            let end = html[index + 4..].find("-->")? + index + 7;
            tags.push(HtmlTag {
                start,
                end,
                kind: HtmlTagKind::Other,
                name: String::new(),
                self_closing: true,
            });
            index = end;
            continue;
        }
        let mut end = index + 1;
        let mut quote = None;
        while end < bytes.len() {
            match (quote, bytes[end]) {
                (Some(delimiter), byte) if byte == delimiter => quote = None,
                (None, b'\'' | b'\"') => quote = Some(bytes[end]),
                (None, b'>') => break,
                _ => {}
            }
            end += 1;
        }
        if end == bytes.len() {
            return None;
        }
        let mut cursor = index + 1;
        while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
            cursor += 1;
        }
        if matches!(bytes.get(cursor), Some(b'!' | b'?')) {
            tags.push(HtmlTag {
                start,
                end: end + 1,
                kind: HtmlTagKind::Other,
                name: String::new(),
                self_closing: true,
            });
            index = end + 1;
            continue;
        }
        let close = bytes.get(cursor) == Some(&b'/');
        cursor += usize::from(close);
        while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
            cursor += 1;
        }
        let name_start = cursor;
        while bytes
            .get(cursor)
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'-' | b'_'))
        {
            cursor += 1;
        }
        if cursor == name_start {
            return None;
        }
        let name = html[name_start..cursor].to_ascii_lowercase();
        let self_closing = !close && (is_void_tag(&name) || html[..end].trim_end().ends_with('/'));
        tags.push(HtmlTag {
            start,
            end: end + 1,
            kind: if close {
                HtmlTagKind::Close
            } else {
                HtmlTagKind::Open
            },
            name,
            self_closing,
        });
        index = end + 1;
    }
    Some(tags)
}

pub(crate) fn is_void_tag(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

#[derive(Clone)]
pub(crate) struct TableDocument {
    pub(super) source: String,
    pub(super) row_ranges: Vec<(usize, usize)>,
    pub(super) insertion: usize,
}

impl TableDocument {
    pub(super) fn parse(source: &str) -> Option<Self> {
        let tags = html_tags(source)?;
        let root = tags.first()?;
        if !source[..root.start].trim().is_empty()
            || root.kind != HtmlTagKind::Open
            || root.name != "table"
            || root.self_closing
        {
            return None;
        }
        let mut stack: Vec<(String, usize)> = Vec::new();
        let mut rows = Vec::new();
        let mut first_tbody = None;
        let mut insertion = None;
        let mut table_close = None;
        let mut table_end = None;
        for tag in tags.iter() {
            match tag.kind {
                HtmlTagKind::Other => {}
                HtmlTagKind::Open => {
                    if tag.name == "table" && !stack.is_empty() {
                        return None;
                    }
                    if !tag.self_closing {
                        if tag.name == "tbody" && first_tbody.is_none() {
                            first_tbody = Some(tag.start);
                        }
                        stack.push((tag.name.clone(), tag.start));
                    }
                }
                HtmlTagKind::Close => {
                    let (name, opened) = stack.pop()?;
                    if name != tag.name {
                        return None;
                    }
                    if name == "tr" {
                        rows.push((opened, tag.end));
                    }
                    if name == "tbody" && Some(opened) == first_tbody {
                        insertion = Some(tag.start);
                    }
                    if name == "table" {
                        if !stack.is_empty() {
                            return None;
                        }
                        table_close = Some(tag.start);
                        table_end = Some(tag.end);
                        break;
                    }
                }
            }
        }
        let table_end = table_end?;
        if !source[table_end..].trim().is_empty() || rows.is_empty() {
            return None;
        }
        rows.sort_unstable_by_key(|(start, _)| *start);
        Some(Self {
            source: source.into(),
            row_ranges: rows,
            insertion: insertion.unwrap_or(table_close?),
        })
    }

    pub(super) fn serialize(&self, rows: &[TableRow]) -> Option<String> {
        if rows.len() < self.row_ranges.len() {
            return None;
        }
        let mut output = String::with_capacity(self.source.len());
        let mut cursor = 0;
        let mut inserted = false;
        let append = |output: &mut String| {
            for row in &rows[self.row_ranges.len()..] {
                if !row.deleted {
                    output.push_str(&row.raw);
                }
            }
        };
        for (index, (start, end)) in self.row_ranges.iter().copied().enumerate() {
            if !inserted && self.insertion <= start {
                output.push_str(&self.source[cursor..self.insertion]);
                append(&mut output);
                output.push_str(&self.source[self.insertion..start]);
                cursor = start;
                inserted = true;
            }
            output.push_str(&self.source[cursor..start]);
            if !rows[index].deleted {
                output.push_str(&rows[index].raw);
            }
            cursor = end;
        }
        if !inserted {
            output.push_str(&self.source[cursor..self.insertion]);
            append(&mut output);
            cursor = self.insertion;
        }
        output.push_str(&self.source[cursor..]);
        Some(output)
    }
}

#[derive(Clone)]
pub(crate) struct TableRow {
    pub(super) raw: String,
    pub(super) deleted: bool,
}

#[derive(Clone)]
pub(crate) struct ParsedCell {
    pub(super) start: usize,
    pub(super) open_end: usize,
    pub(super) content_end: usize,
    pub(super) end: usize,
    pub(super) colspan: usize,
    pub(super) rowspan: usize,
}

pub(crate) struct ParsedRow {
    pub(super) cells: Vec<ParsedCell>,
    pub(super) close_start: usize,
}
