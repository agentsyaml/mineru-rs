use super::*;

use regex::Regex;

pub(crate) fn output_html(html: &str) -> String {
    let source = Regex::new(r#"(?i)(src\s*=\s*[\"'])([^\"']+)([\"'])"#).expect("constant regex");
    let html = Regex::new(r"(?s)<eq>(.*?)</eq>")
        .expect("constant regex")
        .replace_all(html, |capture: &regex::Captures<'_>| {
            format!(" ${}$ ", html_unescape(&capture[1]))
        })
        .into_owned();
    source
        .replace_all(&html, |capture: &regex::Captures<'_>| {
            let value = &capture[2];
            if value.to_ascii_lowercase().starts_with("data:") {
                capture[0].to_owned()
            } else {
                format!("{}images/{}{}", &capture[1], value, &capture[3])
            }
        })
        .into_owned()
}

pub(crate) fn html_unescape(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let bytes = value.as_bytes();
    let mut copied = 0;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'&' {
            index += value[index..]
                .chars()
                .next()
                .expect("valid UTF-8")
                .len_utf8();
            continue;
        }
        let Some((end, decoded)) = html_reference(&value[index..]) else {
            index += 1;
            continue;
        };
        output.push_str(&value[copied..index]);
        output.push_str(&decoded);
        index += end;
        copied = index;
    }
    if copied == 0 {
        value.into()
    } else {
        output.push_str(&value[copied..]);
        output
    }
}

pub(crate) fn html_reference(value: &str) -> Option<(usize, String)> {
    let bytes = value.as_bytes();
    debug_assert_eq!(bytes.first(), Some(&b'&'));
    if bytes.get(1) == Some(&b'#') {
        let (radix, mut index) = if matches!(bytes.get(2), Some(b'x' | b'X')) {
            (16, 3)
        } else {
            (10, 2)
        };
        let digits = index;
        while bytes.get(index).is_some_and(|byte| {
            if radix == 16 {
                byte.is_ascii_hexdigit()
            } else {
                byte.is_ascii_digit()
            }
        }) {
            index += 1;
        }
        if index == digits {
            return None;
        }
        let number = u32::from_str_radix(&value[digits..index], radix).unwrap_or(u32::MAX);
        if bytes.get(index) == Some(&b';') {
            index += 1;
        }
        return Some((index, python_numeric_reference(number)));
    }

    let mut end = 1;
    while end < bytes.len()
        && end <= 32
        && !matches!(
            bytes[end],
            b'\t' | b'\n' | 0x0c | b' ' | b'<' | b'&' | b'#' | b';'
        )
    {
        end += 1;
    }
    if end == 1 {
        return None;
    }
    let semicolon = bytes.get(end) == Some(&b';');
    if semicolon {
        end += 1;
    }
    let name = &value[1..end - usize::from(semicolon)];
    if semicolon {
        return named_entity(name).map(|decoded| (end, decoded.into()));
    }
    for prefix_len in (1..=name.len()).rev() {
        let prefix = &name[..prefix_len];
        if legacy_entity(prefix)
            && let Some(decoded) = named_entity(prefix)
        {
            return Some((1 + name.len(), format!("{decoded}{}", &name[prefix_len..])));
        }
    }
    None
}

pub(crate) fn named_entity(name: &str) -> Option<&'static str> {
    // html-escape carries the WHATWG names but its generated table loses these
    // multi-codepoint values. Keep the source table's complete replacements.
    let combined = match name {
        "acE" => Some("\u{223e}\u{0333}"),
        "bne" => Some("=\u{20e5}"),
        "bnequiv" => Some("\u{2261}\u{20e5}"),
        "caps" => Some("\u{2229}\u{fe00}"),
        "cups" => Some("\u{222a}\u{fe00}"),
        "fjlig" => Some("fj"),
        "gesl" => Some("\u{22db}\u{fe00}"),
        "gvertneqq" | "gvnE" => Some("\u{2269}\u{fe00}"),
        "lates" => Some("\u{2aad}\u{fe00}"),
        "lesg" => Some("\u{22da}\u{fe00}"),
        "lvertneqq" | "lvnE" => Some("\u{2268}\u{fe00}"),
        "nang" => Some("\u{2220}\u{20d2}"),
        "napE" => Some("\u{2a70}\u{0338}"),
        "napid" => Some("\u{224b}\u{0338}"),
        "nbump" | "NotHumpDownHump" => Some("\u{224e}\u{0338}"),
        "nbumpe" | "NotHumpEqual" => Some("\u{224f}\u{0338}"),
        "ncongdot" => Some("\u{2a6d}\u{0338}"),
        "nedot" => Some("\u{2250}\u{0338}"),
        "nesim" | "NotEqualTilde" => Some("\u{2242}\u{0338}"),
        "ngE" | "ngeqq" | "NotGreaterFullEqual" => Some("\u{2267}\u{0338}"),
        "ngeqslant" | "nges" | "NotGreaterSlantEqual" => Some("\u{2a7e}\u{0338}"),
        "nGg" => Some("\u{22d9}\u{0338}"),
        "nGt" => Some("\u{226b}\u{20d2}"),
        "nGtv" | "NotGreaterGreater" => Some("\u{226b}\u{0338}"),
        "nlE" | "nleqq" => Some("\u{2266}\u{0338}"),
        "nleqslant" | "nles" | "NotLessSlantEqual" => Some("\u{2a7d}\u{0338}"),
        "nLl" => Some("\u{22d8}\u{0338}"),
        "nLt" => Some("\u{226a}\u{20d2}"),
        "nLtv" | "NotLessLess" => Some("\u{226a}\u{0338}"),
        "notindot" => Some("\u{22f5}\u{0338}"),
        "notinE" => Some("\u{22f9}\u{0338}"),
        "NotLeftTriangleBar" => Some("\u{29cf}\u{0338}"),
        "NotNestedGreaterGreater" => Some("\u{2aa2}\u{0338}"),
        "NotNestedLessLess" => Some("\u{2aa1}\u{0338}"),
        "NotPrecedesEqual" | "npre" | "npreceq" => Some("\u{2aaf}\u{0338}"),
        "NotRightTriangleBar" => Some("\u{29d0}\u{0338}"),
        "NotSquareSubset" => Some("\u{228f}\u{0338}"),
        "NotSquareSuperset" => Some("\u{2290}\u{0338}"),
        "NotSubset" | "nsubset" | "vnsub" => Some("\u{2282}\u{20d2}"),
        "NotSucceedsEqual" | "nsce" | "nsucceq" => Some("\u{2ab0}\u{0338}"),
        "NotSucceedsTilde" => Some("\u{227f}\u{0338}"),
        "NotSuperset" | "nsupset" | "vnsup" => Some("\u{2283}\u{20d2}"),
        "nparsl" => Some("\u{2afd}\u{20e5}"),
        "npart" => Some("\u{2202}\u{0338}"),
        "nrarrc" => Some("\u{2933}\u{0338}"),
        "nrarrw" => Some("\u{219d}\u{0338}"),
        "nsubE" | "nsubseteqq" => Some("\u{2ac5}\u{0338}"),
        "nsupE" | "nsupseteqq" => Some("\u{2ac6}\u{0338}"),
        "nvap" => Some("\u{224d}\u{20d2}"),
        "nvge" => Some("\u{2265}\u{20d2}"),
        "nvgt" => Some(">\u{20d2}"),
        "nvle" => Some("\u{2264}\u{20d2}"),
        "nvlt" => Some("<\u{20d2}"),
        "nvltrie" => Some("\u{22b4}\u{20d2}"),
        "nvrtrie" => Some("\u{22b5}\u{20d2}"),
        "nvsim" => Some("\u{223c}\u{20d2}"),
        "race" => Some("\u{223d}\u{0331}"),
        "smtes" => Some("\u{2aac}\u{fe00}"),
        "sqcaps" => Some("\u{2293}\u{fe00}"),
        "sqcups" => Some("\u{2294}\u{fe00}"),
        "ThickSpace" => Some("\u{205f}\u{200a}"),
        "varsubsetneq" | "vsubne" => Some("\u{228a}\u{fe00}"),
        "varsubsetneqq" | "vsubnE" => Some("\u{2acb}\u{fe00}"),
        "varsupsetneq" | "vsupne" => Some("\u{228b}\u{fe00}"),
        "varsupsetneqq" | "vsupnE" => Some("\u{2acc}\u{fe00}"),
        _ => None,
    };
    if combined.is_some() {
        return combined;
    }
    html_escape::NAMED_ENTITIES
        .binary_search_by(|(candidate, _)| candidate.cmp(&name.as_bytes()))
        .ok()
        .map(|index| html_escape::NAMED_ENTITIES[index].1)
}

pub(crate) fn legacy_entity(name: &str) -> bool {
    const LEGACY: &[&str] = &[
        "AElig", "AMP", "Aacute", "Acirc", "Agrave", "Aring", "Atilde", "Auml", "COPY", "Ccedil",
        "ETH", "Eacute", "Ecirc", "Egrave", "Euml", "GT", "Iacute", "Icirc", "Igrave", "Iuml",
        "LT", "Ntilde", "Oacute", "Ocirc", "Ograve", "Oslash", "Otilde", "Ouml", "QUOT", "REG",
        "THORN", "Uacute", "Ucirc", "Ugrave", "Uuml", "Yacute", "aacute", "acirc", "acute",
        "aelig", "agrave", "amp", "aring", "atilde", "auml", "brvbar", "ccedil", "cedil", "cent",
        "copy", "curren", "deg", "divide", "eacute", "ecirc", "egrave", "eth", "euml", "frac12",
        "frac14", "frac34", "gt", "iacute", "icirc", "iexcl", "igrave", "iquest", "iuml", "laquo",
        "lt", "macr", "micro", "middot", "nbsp", "not", "ntilde", "oacute", "ocirc", "ograve",
        "ordf", "ordm", "oslash", "otilde", "ouml", "para", "plusmn", "pound", "quot", "raquo",
        "reg", "sect", "shy", "sup1", "sup2", "sup3", "szlig", "thorn", "times", "uacute", "ucirc",
        "ugrave", "uml", "uuml", "yacute", "yen", "yuml",
    ];
    LEGACY.binary_search(&name).is_ok()
}

pub(crate) fn python_numeric_reference(number: u32) -> String {
    let c1 = [
        (0x80, '€'),
        (0x81, '\u{81}'),
        (0x82, '‚'),
        (0x83, 'ƒ'),
        (0x84, '„'),
        (0x85, '…'),
        (0x86, '†'),
        (0x87, '‡'),
        (0x88, 'ˆ'),
        (0x89, '‰'),
        (0x8a, 'Š'),
        (0x8b, '‹'),
        (0x8c, 'Œ'),
        (0x8d, '\u{8d}'),
        (0x8e, 'Ž'),
        (0x8f, '\u{8f}'),
        (0x90, '\u{90}'),
        (0x91, '‘'),
        (0x92, '’'),
        (0x93, '“'),
        (0x94, '”'),
        (0x95, '•'),
        (0x96, '–'),
        (0x97, '—'),
        (0x98, '˜'),
        (0x99, '™'),
        (0x9a, 'š'),
        (0x9b, '›'),
        (0x9c, 'œ'),
        (0x9d, '\u{9d}'),
        (0x9e, 'ž'),
        (0x9f, 'Ÿ'),
    ];
    if let Some((_, character)) = c1.iter().find(|(code, _)| *code == number) {
        return character.to_string();
    }
    if number == 0 || (0xd800..=0xdfff).contains(&number) || number > 0x10ffff {
        return "�".into();
    }
    if matches!(number, 1..=8 | 11 | 14..=31 | 127..=159)
        || (0xfdd0..=0xfdef).contains(&number)
        || number & 0xffff == 0xfffe
        || number & 0xffff == 0xffff
    {
        return String::new();
    }
    char::from_u32(number)
        .expect("checked Unicode scalar")
        .to_string()
}

pub(crate) fn clean_text_content(content: &str) -> String {
    if content.matches("\\[").count() == content.matches("\\]").count() && content.contains("\\[") {
        Regex::new(r"\\\[(.*?)\\\]")
            .expect("constant regex")
            .replace_all(content, "[$1]")
            .into_owned()
    } else {
        content.into()
    }
}

pub(crate) fn text_spans(content: String) -> Vec<Span> {
    let content = clean_text_content(&content);
    if content.matches("\\(").count() != content.matches("\\)").count() || !content.contains("\\(")
    {
        return vec![Span::Text(content)];
    }
    let expression = Regex::new(r"\\\((.+?)\\\)").expect("constant regex");
    let mut spans = Vec::new();
    let mut end = 0;
    for matched in expression.captures_iter(&content) {
        let whole = matched.get(0).expect("whole match");
        let before = &content[end..whole.start()];
        if !before.trim().is_empty() {
            spans.push(Span::Text(before.into()));
        }
        spans.push(Span::InlineEquation(matched[1].trim().into()));
        end = whole.end();
    }
    let after = &content[end..];
    if !after.trim().is_empty() {
        spans.push(Span::Text(after.into()));
    }
    if spans.is_empty() {
        vec![Span::Text(content)]
    } else {
        spans
    }
}

pub(crate) fn equation_content(content: &str) -> String {
    let content = content.trim();
    content
        .strip_prefix("\\[")
        .and_then(|content| content.strip_suffix("\\]"))
        .unwrap_or(content)
        .trim_end()
        .into()
}

pub(crate) fn code_content(content: &str) -> String {
    let lines: Vec<_> = content.lines().collect();
    let start = usize::from(lines.first().is_some_and(|line| line.starts_with("```")));
    let end = lines.len() - usize::from(lines.last().is_some_and(|line| line.trim().eq("```")));
    lines
        .get(start..end.max(start))
        .unwrap_or_default()
        .join("\n")
        .trim()
        .into()
}
