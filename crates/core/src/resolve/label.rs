//! Labels: `%name%` placeholders, then HTML or plain text to styled lines,
//! and where the lines sit.

use super::color::AdaptiveColors;
use super::html;
use super::model::{Align, Label, SpanStyle, TextLine, VerticalAlign};
use super::style::{CellStyle, parse_number};

/// Builds a cell's label, or `None` when no text would show.
///
/// HTML labels are `html=1`; draw.io turns their line feeds into `<br>`
/// before rendering them. Other labels are plain text, broken at line
/// feeds.
pub(crate) fn build(
    text: &str,
    style: &CellStyle,
    base: &SpanStyle,
    mode: AdaptiveColors,
) -> Option<Label> {
    if style.flag("noLabel") {
        return None;
    }
    let html = style.get("html").and_then(parse_number) == Some(1.0);
    let lines = if html {
        html::lines(&text.replace('\n', "<br>"), base, mode)
    } else {
        html::plain_lines(&text.replace("\r\n", "\n"), base)
    };
    let shows = lines.iter().any(|line| match line {
        TextLine::Rule => true,
        TextLine::Spans(spans) => spans.iter().any(|s| !s.text.trim().is_empty()),
    });
    if !shows {
        return None;
    }
    Some(Label {
        lines,
        align: match style.get("align") {
            Some("left") => Align::Left,
            Some("right") => Align::Right,
            _ => Align::Center,
        },
        vertical_align: match style.get("verticalAlign") {
            Some("top") => VerticalAlign::Top,
            Some("bottom") => VerticalAlign::Bottom,
            _ => VerticalAlign::Middle,
        },
        wrap: style.get("whiteSpace") == Some("wrap"),
    })
}

/// Replaces each `%name%` in `text` as draw.io's `Graph.replacePlaceholders`
/// does: `lookup` gives the value, or `None` to keep the placeholder as
/// written. `%label%` and `%tooltip%` are never replaced, and a `%` before a
/// placeholder escapes it: `%%name%` shows `%name%`.
pub(crate) fn replace_placeholders(text: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut from = 0;
    while let Some(found) = text[from..].find('%') {
        let start = from + found;
        let Some(end) = placeholder_end(text, start) else {
            from = start + 1;
            continue;
        };
        from = end;
        let written = &text[start..end];
        if written == "%label%" || written == "%tooltip%" {
            // Left in the text, and not counted as replaced for the escape
            // check below, as in draw.io.
            continue;
        }
        let value = if start > last && text.as_bytes()[start - 1] == b'%' {
            Some(written[1..].to_owned())
        } else {
            lookup(&text[start + 1..end - 1])
        };
        out.push_str(&text[last..start]);
        out.push_str(value.as_deref().unwrap_or(written));
        last = end;
    }
    out.push_str(&text[last..]);
    out
}

/// The end of the placeholder starting at the `%` at `start`, matching
/// draw.io's pattern `%(date\{[^{}\n\r  ]*\}|[^%\{\}"'=;]+)%`.
fn placeholder_end(text: &str, start: usize) -> Option<usize> {
    let rest = &text[start + 1..];
    if let Some(format) = rest.strip_prefix("date{") {
        let len = format
            .find(['{', '}', '\n', '\r', '\u{2028}', '\u{2029}'])
            .unwrap_or(format.len());
        if format[len..].starts_with("}%") {
            return Some(start + 1 + "date{".len() + len + 2);
        }
    }
    let len = rest
        .find(['%', '{', '}', '"', '\'', '=', ';'])
        .unwrap_or(rest.len());
    (len > 0 && rest[len..].starts_with('%')).then_some(start + 1 + len + 1)
}

/// The value of draw.io's page variables: `page`, `pagenumber` and
/// `pagecount`, the last two also with `+ n` or `- n`. Dates and times need
/// a clock, which the core does not read, so they stay as written.
pub(crate) fn page_variable(name: &str, page: &str, number: usize, count: usize) -> Option<String> {
    if name == "page" {
        return Some(page.to_owned());
    }
    let (base, rest) = match name.strip_prefix("pagenumber") {
        Some(rest) => (number, rest),
        None => (count, name.strip_prefix("pagecount")?),
    };
    let base = i64::try_from(base).ok()?;
    let rest = rest.trim_start();
    if rest.is_empty() {
        return Some(base.to_string());
    }
    let (sign, digits) = match rest.as_bytes()[0] {
        b'+' => (1, &rest[1..]),
        b'-' => (-1, &rest[1..]),
        _ => return None,
    };
    let digits = digits.trim_start();
    let len = digits.bytes().take_while(u8::is_ascii_digit).count();
    let n: i64 = digits[..len].parse().ok()?;
    base.checked_add(sign * n).map(|v| v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::Style;
    use crate::resolve::model::{SpanKind, TextSpan};
    use crate::resolve::style::Stylesheet;

    fn style(text: &str) -> CellStyle {
        CellStyle::merge(Stylesheet::bundled(), &Style::parse(text), false)
    }

    fn texts(label: &Label) -> Vec<String> {
        label
            .lines
            .iter()
            .map(|line| match line {
                TextLine::Rule => "---".to_owned(),
                TextLine::Spans(spans) => spans.iter().map(|s| s.text.as_str()).collect(),
            })
            .collect()
    }

    fn build_plain(text: &str, style_text: &str) -> Option<Label> {
        build(
            text,
            &style(style_text),
            &SpanStyle::default(),
            AdaptiveColors::Auto,
        )
    }

    #[test]
    fn html_and_plain_labels() {
        let label = build_plain("<b>a</b>\nb", "html=1").unwrap();
        assert_eq!(texts(&label), ["a", "b"]);
        let label = build_plain("<b>a</b>\r\nb", "").unwrap();
        assert_eq!(texts(&label), ["<b>a</b>", "b"]);
        assert!(build_plain("<b>a</b>", "html=true").is_some_and(|l| texts(&l) == ["<b>a</b>"]));
    }

    #[test]
    fn empty_labels_are_none() {
        for text in ["", "   ", "<br><div></div>", "&nbsp;"] {
            assert!(build_plain(text, "html=1").is_none(), "{text:?}");
        }
        assert!(build_plain("a", "noLabel=1").is_none());
        assert!(build_plain("<hr>", "html=1").is_some());
    }

    #[test]
    fn alignment_and_wrap() {
        let label = build_plain("a", "").unwrap();
        assert_eq!(
            (label.align, label.vertical_align, label.wrap),
            (Align::Center, VerticalAlign::Middle, false)
        );
        let label = build_plain("a", "text;whiteSpace=wrap").unwrap();
        assert_eq!(
            (label.align, label.vertical_align, label.wrap),
            (Align::Left, VerticalAlign::Top, true)
        );
        let label = build_plain("a", "align=right;verticalAlign=bottom").unwrap();
        assert_eq!(
            (label.align, label.vertical_align),
            (Align::Right, VerticalAlign::Bottom)
        );
    }

    #[test]
    fn base_style_reaches_every_span() {
        let base = SpanStyle {
            modifiers: crate::grid::Modifiers::BOLD,
            ..SpanStyle::default()
        };
        let label = build("x", &style(""), &base, AdaptiveColors::Auto).unwrap();
        assert_eq!(
            label.lines,
            [TextLine::Spans(vec![TextSpan {
                text: "x".into(),
                style: base,
                kind: SpanKind::Text,
            }])]
        );
    }

    fn lookup(name: &str) -> Option<String> {
        match name {
            "name" => Some("API".into()),
            "my key" => Some("spaced".into()),
            "date{yyyy}" => Some("2026".into()),
            "empty" => Some(String::new()),
            _ => None,
        }
    }

    #[test]
    fn placeholders() {
        // Expected values from draw.io's own loop and pattern, run in Node.js
        // with the same lookup.
        let cases = [
            ("%name% v2", "API v2"),
            ("%my key%", "spaced"),
            ("%unknown%", "%unknown%"),
            ("%label% %tooltip%", "%label% %tooltip%"),
            ("%%name%", "%name%"),
            ("50% %name%", "50% %name%"),
            ("%name%%name%", "APIAPI"),
            ("%empty%!", "!"),
            ("%a=b%", "%a=b%"),
            ("%date{yyyy}%", "2026"),
            ("%date{y}y}%", "%date{y}y}%"),
            ("%", "%"),
            ("%%", "%%"),
            ("é%name%é", "éAPIé"),
            ("%label%name%", "%label%name%"),
            ("%label%%name%", "%label%name%"),
            ("%tooltip%%%name%", "%tooltip%%name%"),
        ];
        for (text, expected) in cases {
            assert_eq!(replace_placeholders(text, lookup), expected, "{text:?}");
        }
    }

    #[test]
    fn page_variables() {
        let var = |name| page_variable(name, "Overview", 2, 5);
        assert_eq!(var("page").as_deref(), Some("Overview"));
        assert_eq!(var("pagenumber").as_deref(), Some("2"));
        assert_eq!(var("pagecount").as_deref(), Some("5"));
        assert_eq!(var("pagenumber + 1").as_deref(), Some("3"));
        assert_eq!(var("pagecount-10").as_deref(), Some("-5"));
        assert_eq!(var("pagenumberx"), None);
        assert_eq!(var("pagenumber+"), None);
        assert_eq!(var("date"), None);
        assert_eq!(var("pagecount+99999999999999999999"), None);
    }
}
