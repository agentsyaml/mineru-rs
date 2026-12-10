use crate::{BlockKind, ContentBlock};
use regex::Regex;

pub(super) fn replace_table_images(block: &ContentBlock, mut value: String) -> String {
    if block.kind.as_str() != BlockKind::TABLE {
        return value;
    }
    if let Some(map) = block
        .metadata
        .get("_table_image_token_map")
        .and_then(|v| v.as_object())
    {
        for (token, url) in map {
            if let Some(url) = url.as_str() {
                value = value.replace(token, &format!(r#"<img src="{}"/>"#, escape_attr(url)));
            }
        }
    }
    value
}

pub(super) fn otsl_html(value: &str) -> String {
    if !["<nl>", "<fcel>", "<ecel>", "<lcel>", "<ucel>", "<xcel>"]
        .iter()
        .any(|token| value.contains(token))
    {
        return value.to_owned();
    }
    let token = Regex::new(r"(?i)<(nl|fcel|ecel|lcel|ucel|xcel)>")
        .expect("fixed OTSL token regex is valid");
    let mut rows: Vec<Vec<Cell>> = vec![Vec::new()];
    let mut last = 0;
    let mut current: Option<(usize, usize)> = None;
    for hit in token.captures_iter(value) {
        let matched = hit.get(0).expect("OTSL token has a full match");
        let before = value[last..matched.start()].trim();
        if let Some((row, column)) = current.take() {
            rows[row][column].text.push_str(before);
        } else if !before.is_empty() && rows.last().expect("OTSL has a row").is_empty() {
            rows.last_mut()
                .expect("OTSL has a row")
                .push(Cell::new(before.to_owned()));
        }

        match hit[1].to_ascii_lowercase().as_str() {
            "nl" => rows.push(Vec::new()),
            "fcel" => {
                let row = rows.len() - 1;
                let column = rows[row].len();
                rows[row].push(Cell::new(String::new()));
                current = Some((row, column));
            }
            "ecel" => rows
                .last_mut()
                .expect("OTSL has a row")
                .push(Cell::new(String::new())),
            "lcel" => extend_left(&mut rows),
            "ucel" => extend_up(&mut rows),
            "xcel" => extend_both(&mut rows),
            _ => unreachable!("OTSL regex only matches known tokens"),
        }
        last = matched.end();
    }
    if let Some((row, column)) = current {
        rows[row][column].text.push_str(value[last..].trim());
    }
    rows.retain(|row| !row.is_empty());
    if rows.is_empty() {
        return value.to_owned();
    }
    let body = rows
        .into_iter()
        .map(|row| {
            format!(
                "<tr>{}</tr>",
                row.into_iter().map(Cell::html).collect::<String>()
            )
        })
        .collect::<String>();
    format!("<table>{body}</table>")
}

#[derive(Default)]
struct Cell {
    text: String,
    colspan: usize,
    rowspan: usize,
    hidden: bool,
    anchor: Option<(usize, usize)>,
}
impl Cell {
    fn new(text: String) -> Self {
        Self {
            text,
            colspan: 1,
            rowspan: 1,
            hidden: false,
            anchor: None,
        }
    }
    fn hidden(anchor: Option<(usize, usize)>) -> Self {
        Self {
            hidden: true,
            anchor,
            ..Self::default()
        }
    }
    fn html(self) -> String {
        if self.hidden {
            return String::new();
        }
        let col = if self.colspan > 1 {
            format!(r#" colspan="{}""#, self.colspan)
        } else {
            String::new()
        };
        let row = if self.rowspan > 1 {
            format!(r#" rowspan="{}""#, self.rowspan)
        } else {
            String::new()
        };
        format!("<td{col}{row}>{}</td>", escape_cell(&self.text))
    }
}

fn owner_at(rows: &[Vec<Cell>], row: usize, column: usize) -> Option<(usize, usize)> {
    let cell = rows.get(row)?.get(column)?;
    if cell.hidden {
        cell.anchor
    } else {
        Some((row, column))
    }
}

fn extend_colspan(rows: &mut [Vec<Cell>], anchor: (usize, usize)) {
    rows[anchor.0][anchor.1].colspan += 1;
}

fn extend_rowspan(rows: &mut [Vec<Cell>], anchor: (usize, usize)) {
    rows[anchor.0][anchor.1].rowspan += 1;
}

fn extend_left(rows: &mut [Vec<Cell>]) {
    let row = rows.len() - 1;
    let column = rows[row].len();
    let anchor = column
        .checked_sub(1)
        .and_then(|column| owner_at(rows, row, column));
    if let Some(anchor) = anchor {
        extend_colspan(rows, anchor);
    }
    rows[row].push(Cell::hidden(anchor));
}

fn extend_up(rows: &mut [Vec<Cell>]) {
    let row = rows.len() - 1;
    let column = rows[row].len();
    let anchor = row
        .checked_sub(1)
        .and_then(|row| owner_at(rows, row, column));
    if let Some(anchor) = anchor {
        extend_rowspan(rows, anchor);
    }
    rows[row].push(Cell::hidden(anchor));
}

fn extend_both(rows: &mut [Vec<Cell>]) {
    let row = rows.len() - 1;
    let column = rows[row].len();
    let left = column
        .checked_sub(1)
        .and_then(|column| owner_at(rows, row, column));
    let up = row
        .checked_sub(1)
        .and_then(|row| owner_at(rows, row, column));
    let anchor = match (left, up) {
        (Some(left), Some(up)) if left == up => Some(left),
        (Some(left), None) => {
            extend_colspan(rows, left);
            Some(left)
        }
        (None, Some(up)) => {
            extend_rowspan(rows, up);
            Some(up)
        }
        (Some(_), Some(up)) => Some(up),
        (None, None) => None,
    };
    rows[row].push(Cell::hidden(anchor));
}

fn escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

fn escape_cell(value: &str) -> String {
    let image = Regex::new(r#"<img src="data:[^"]*"/>"#).expect("fixed image tag regex is valid");
    let mut out = String::new();
    let mut at = 0;
    for found in image.find_iter(value) {
        out.push_str(&escape_attr(&value[at..found.start()]));
        out.push_str(found.as_str());
        at = found.end();
    }
    out.push_str(&escape_attr(&value[at..]));
    out
}
