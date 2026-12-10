use regex::Regex;

const TABLE_FORMULA: &str = r"(?s)\x5c\((.*?)\x5c\)|\x5c\[(.*?)\x5c\]";

pub(super) fn formulas(value: &str) -> String {
    Regex::new(TABLE_FORMULA)
        .expect("fixed table formula regex is valid")
        .replace_all(value, |captures: &regex::Captures<'_>| {
            format!(
                "<eq>{}</eq>",
                captures
                    .get(1)
                    .or_else(|| captures.get(2))
                    .expect("formula match has a body")
                    .as_str()
                    .trim()
            )
        })
        .into_owned()
}

pub(super) fn outer_equation_delimiter(value: &str) -> Option<&str> {
    for (open, close) in [("$$", "$$"), (r"\[", r"\]"), (r"\(", r"\)")] {
        if value.len() >= open.len() + close.len()
            && value.starts_with(open)
            && value.ends_with(close)
        {
            return Some(&value[open.len()..value.len() - close.len()]);
        }
    }
    None
}

pub(super) fn normalize_equation(value: &str) -> String {
    let mut value = value.trim();
    while let Some(inner) = outer_equation_delimiter(value) {
        value = inner.trim();
    }
    let value = normalize_left_right(value);
    remove_unmatched_braces(&value)
}

fn normalize_left_right(value: &str) -> String {
    let begin = Regex::new(r"\\begin\s*\{")
        .expect("fixed equation begin regex is valid")
        .find_iter(value)
        .count();
    let end = Regex::new(r"\\end\s*\{")
        .expect("fixed equation end regex is valid")
        .find_iter(value)
        .count();
    if begin != end {
        return value.to_owned();
    }

    let commands =
        Regex::new(r"\\(?:left|right)\b").expect("fixed equation command regex is valid");
    let mut output = String::new();
    let mut last = 0;
    let mut open: usize = 0;
    for command in commands.find_iter(value) {
        output.push_str(&value[last..command.start()]);
        if command.as_str() == r"\right" && open == 0 {
            output.push_str(r"\left.");
        }
        output.push_str(command.as_str());
        if command.as_str() == r"\left" {
            open += 1;
        } else {
            open = open.saturating_sub(1);
        }
        last = command.end();
    }
    output.push_str(&value[last..]);
    output.push_str(&r"\right.".repeat(open));
    output
}

fn remove_unmatched_braces(value: &str) -> String {
    let mut remove = vec![false; value.len()];
    let mut opens = Vec::new();
    let mut slashes = 0;
    for (index, character) in value.char_indices() {
        if character == '\\' {
            slashes += 1;
            continue;
        }
        let escaped = slashes % 2 == 1;
        slashes = 0;
        match character {
            '{' if !escaped => opens.push(index),
            '}' if !escaped => {
                if opens.pop().is_none() {
                    remove[index] = true;
                }
            }
            _ => {}
        }
    }
    for index in opens {
        remove[index] = true;
    }
    value
        .char_indices()
        .filter_map(|(index, character)| (!remove[index]).then_some(character))
        .collect()
}

pub(super) fn clean_text(value: &str) -> String {
    let value = display_to_inline(value);
    let value = fix_inline_macro_spacing(&value);
    move_blank_underscores(&value)
}

fn display_to_inline(value: &str) -> String {
    let Some(start) = value.find(r"\[") else {
        return value.to_owned();
    };
    let body = &value[start + 2..];
    let Some(end) = body.find(r"\]") else {
        return value.to_owned();
    };
    if body[end + 2..].contains(r"\]") || value[start + 2..].contains(r"\[") {
        return value.to_owned();
    }
    let inner = body[..end].trim();
    let range_only = !inner.is_empty()
        && inner.chars().all(|character| {
            character.is_ascii_digit() || character.is_whitespace() || ",.-".contains(character)
        });
    if inner.is_empty()
        || range_only
        || inner.contains(['\n', '\r', '&', '$'])
        || [r"\\", r"\begin", r"\end", r"\tag", r"\label"]
            .iter()
            .any(|needle| inner.contains(needle))
    {
        return value.to_owned();
    }
    format!(r"{}\({}\){}", &value[..start], inner, &body[end + 2..])
}

fn fix_inline_macro_spacing(value: &str) -> String {
    let inline = Regex::new(r"(?s)\\\((.*?)\\\)").expect("fixed inline math regex is valid");
    let macro_suffix = Regex::new(r"\\(?:cong|to|times|subset|in)([A-Za-z])([^A-Za-z]|$)")
        .expect("fixed macro spacing regex is valid");
    inline
        .replace_all(value, |captures: &regex::Captures<'_>| {
            let inner = captures.get(1).expect("inline math has a body").as_str();
            let spaced = macro_suffix.replace_all(inner, |suffix: &regex::Captures<'_>| {
                let matched = suffix.get(0).expect("macro suffix has a match").as_str();
                let letter = suffix.get(1).expect("macro suffix has a letter").as_str();
                let boundary = suffix.get(2).expect("macro suffix has a boundary").as_str();
                let complete = &matched[..matched.len() - boundary.len()];
                if matches!(complete, r"\top" | r"\int" | r"\inf") {
                    matched.to_owned()
                } else {
                    format!(
                        "{} {letter}{boundary}",
                        &complete[..complete.len() - letter.len()]
                    )
                }
            });
            format!(r"\({spaced}\)")
        })
        .into_owned()
}

fn move_blank_underscores(value: &str) -> String {
    let inline = Regex::new(r"(?s)\\\((.*?)\\\)").expect("fixed inline math regex is valid");
    let blank = Regex::new(r"_{3,}").expect("fixed blank regex is valid");
    inline
        .replace_all(value, |captures: &regex::Captures<'_>| {
            let inner = captures.get(1).expect("inline math has a body").as_str();
            let blanks: Vec<_> = blank
                .find_iter(inner)
                .filter(|found| {
                    inner[..found.start()]
                        .chars()
                        .next_back()
                        .is_none_or(char::is_whitespace)
                        && inner[found.end()..]
                            .chars()
                            .next()
                            .is_none_or(char::is_whitespace)
                })
                .map(|found| (found.start(), found.end()))
                .collect();
            if blanks.is_empty()
                || inner[..blanks[0].0].trim().is_empty()
                || inner[blanks.last().expect("nonempty blanks").1..]
                    .trim()
                    .is_empty()
            {
                return captures
                    .get(0)
                    .expect("inline math has a match")
                    .as_str()
                    .to_owned();
            }

            let mut pieces = Vec::new();
            let mut last = 0;
            for (start, end) in blanks {
                if !inner[last..start].trim().is_empty() {
                    pieces.push(format!(r"\({}\)", inner[last..start].trim()));
                }
                pieces.push(inner[start..end].to_owned());
                last = end;
            }
            if !inner[last..].trim().is_empty() {
                pieces.push(format!(r"\({}\)", inner[last..].trim()));
            }
            pieces.join(" ")
        })
        .into_owned()
}
