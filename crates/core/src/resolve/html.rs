//! HTML labels to lines of styled text, shown as markdown would show them
//! (Q4): headings bold on their own line, `- ` and `1. ` before list items,
//! `> ` before quoted lines, a rule for `<hr>`, one line per table row.
//!
//! A small, forgiving reader for the HTML that draw.io's editor writes. A tag
//! it does not know is dropped and its text kept; unclosed tags close at the
//! end; stray end tags are ignored. It is iterative, so deep nesting cannot
//! overflow a Wasm stack. Control characters never reach the output, so a
//! label cannot send escape sequences to a terminal.

use std::borrow::Cow;

use super::color::{AdaptiveColors, parse_html_paint};
use super::model::{SpanKind, SpanStyle, TextLine, TextSpan};
use crate::grid::Modifiers;

/// Turns an HTML label into lines. `base` is the cell's own font style and
/// colour, which tags add to.
pub(crate) fn lines(html: &str, base: &SpanStyle, mode: AdaptiveColors) -> Vec<TextLine> {
    let mut builder = Builder::new(base, mode);
    let mut tokens = Tokens {
        rest: html,
        raw_text_of: None,
    };
    while let Some(token) = tokens.next() {
        match token {
            Token::Text(text) => builder.text(&decode_entities(text)),
            Token::Start { name, attributes } => {
                if matches!(name.as_str(), "script" | "style") {
                    tokens.raw_text_of = Some(name.clone());
                }
                builder.start(name, &attributes);
            }
            Token::End(name) => builder.end(&name),
        }
    }
    builder.finish()
}

/// Turns a plain-text label into lines: one per line break, no styling but
/// the cell's own.
pub(crate) fn plain_lines(text: &str, base: &SpanStyle) -> Vec<TextLine> {
    text.split('\n')
        .map(|line| {
            let text: String = line
                .chars()
                .filter_map(|c| match c {
                    '\t' => Some(' '),
                    c if c.is_control() => None,
                    c => Some(c),
                })
                .collect();
            let text = text.trim_end_matches(' ');
            if text.is_empty() {
                TextLine::Spans(Vec::new())
            } else {
                TextLine::Spans(vec![TextSpan {
                    text: text.to_owned(),
                    style: base.clone(),
                    kind: SpanKind::Text,
                }])
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Tokens

#[derive(Debug, PartialEq)]
enum Token<'a> {
    Text(&'a str),
    Start {
        name: String,
        attributes: Vec<(String, String)>,
    },
    End(String),
}

struct Tokens<'a> {
    rest: &'a str,
    /// Set after `<script>` or `<style>`: their text is skipped up to the
    /// matching end tag.
    raw_text_of: Option<String>,
}

impl<'a> Tokens<'a> {
    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            if self.rest.is_empty() {
                return None;
            }
            if let Some(name) = self.raw_text_of.take() {
                let end = find_ascii_ci(self.rest, &format!("</{name}")).unwrap_or(self.rest.len());
                self.rest = &self.rest[end..];
                continue;
            }
            let bytes = self.rest.as_bytes();
            if bytes[0] != b'<' {
                let end = self.rest.find('<').unwrap_or(self.rest.len());
                return Some(Token::Text(self.advance(end)));
            }
            if self.rest.starts_with("<!--") {
                let end = self.rest[4..]
                    .find("-->")
                    .map_or(self.rest.len(), |i| i + 7);
                self.advance(end);
                continue;
            }
            match bytes.get(1) {
                Some(b'/') if bytes.get(2).is_some_and(u8::is_ascii_alphabetic) => {
                    let name = tag_name(&self.rest[2..]);
                    self.skip_past_gt();
                    return Some(Token::End(name));
                }
                Some(b'!' | b'?' | b'/') => {
                    self.skip_past_gt();
                }
                Some(c) if c.is_ascii_alphabetic() => return Some(self.start_tag()),
                // A `<` that starts no tag is text.
                _ => return Some(Token::Text(self.advance(1))),
            }
        }
    }

    fn advance(&mut self, len: usize) -> &'a str {
        let (taken, rest) = self.rest.split_at(len);
        self.rest = rest;
        taken
    }

    fn skip_past_gt(&mut self) {
        let end = self.rest.find('>').map_or(self.rest.len(), |i| i + 1);
        self.advance(end);
    }

    /// Reads `<name attr="value" attr=value attr>`. Every split is at an
    /// ASCII byte, so always on a character boundary.
    fn start_tag(&mut self) -> Token<'a> {
        let name = tag_name(&self.rest[1..]);
        let bytes = self.rest.as_bytes();
        let mut i = 1 + name.len();
        let mut attributes = Vec::new();
        loop {
            while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
                i += 1;
            }
            match bytes.get(i) {
                None => break,
                Some(b'>') => {
                    i += 1;
                    break;
                }
                _ => {}
            }
            let start = i;
            // A name may start with `=`; it ends at whitespace, `/`, `>`, or
            // an `=` after its first character.
            i += 1;
            while i < bytes.len()
                && !matches!(bytes[i], b'=' | b'>' | b'/')
                && !bytes[i].is_ascii_whitespace()
            {
                i += 1;
            }
            let key = self.rest[start..i].to_ascii_lowercase();
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let mut value = "";
            if bytes.get(i) == Some(&b'=') {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                match bytes.get(i) {
                    Some(&quote @ (b'"' | b'\'')) => {
                        let from = i + 1;
                        let len = bytes[from..]
                            .iter()
                            .position(|&b| b == quote)
                            .unwrap_or(bytes.len() - from);
                        value = &self.rest[from..from + len];
                        i = (from + len + 1).min(bytes.len());
                    }
                    _ => {
                        let from = i;
                        while i < bytes.len() && bytes[i] != b'>' && !bytes[i].is_ascii_whitespace()
                        {
                            i += 1;
                        }
                        value = &self.rest[from..i];
                    }
                }
            }
            attributes.push((key, decode_entities(value).into_owned()));
        }
        self.advance(i);
        Token::Start { name, attributes }
    }
}

/// The tag name at the start of `text`, lowercased.
fn tag_name(text: &str) -> String {
    let len = text
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b':'))
        .count();
    text[..len].to_ascii_lowercase()
}

/// The byte offset of `needle`, an ASCII string, in `haystack`, ignoring
/// ASCII case.
fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    haystack
        .as_bytes()
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

// ---------------------------------------------------------------------------
// Entities

/// Decodes `&name;`, `&#nn;` and `&#xhh;`. Unknown names are kept as
/// written, as browsers do.
pub(crate) fn decode_entities(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        match entity(rest) {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// The character an entity at the start of `text` stands for, and the
/// entity's length.
fn entity(text: &str) -> Option<(char, usize)> {
    let body = &text[1..];
    if let Some(number) = body.strip_prefix('#') {
        let (digits, radix, prefix) = match number.strip_prefix(['x', 'X']) {
            Some(hex) => (hex, 16, 3),
            None => (number, 10, 2),
        };
        let len = digits
            .bytes()
            .take_while(|&b| char::from(b).is_digit(radix))
            .count();
        if len == 0 {
            return None;
        }
        // An out-of-range number, a surrogate or NUL becomes U+FFFD.
        let c = u32::from_str_radix(&digits[..len], radix)
            .ok()
            .and_then(char::from_u32)
            .filter(|&c| c != '\0')
            .unwrap_or('\u{fffd}');
        let mut used = prefix + len;
        if text[used..].starts_with(';') {
            used += 1;
        }
        return Some((c, used));
    }
    let len = body.bytes().take_while(u8::is_ascii_alphanumeric).count();
    if len == 0 || body.as_bytes().get(len) != Some(&b';') {
        return None;
    }
    let name = &body[..len];
    let i = ENTITIES.binary_search_by(|(n, _)| (*n).cmp(name)).ok()?;
    Some((ENTITIES[i].1, len + 2))
}

// ---------------------------------------------------------------------------
// Lines

/// What an element does to the lines around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Inline,
    Block,
    List,
    Item,
    Quote,
    Pre,
    Row,
    Cell,
}

fn kind_of(name: &str) -> Kind {
    match name {
        "ul" | "ol" | "dir" | "menu" => Kind::List,
        "li" => Kind::Item,
        "blockquote" => Kind::Quote,
        "pre" | "listing" | "xmp" => Kind::Pre,
        "tr" => Kind::Row,
        "td" | "th" => Kind::Cell,
        "address" | "article" | "aside" | "caption" | "center" | "dd" | "details" | "dialog"
        | "div" | "dl" | "dt" | "fieldset" | "figcaption" | "figure" | "footer" | "form" | "h1"
        | "h2" | "h3" | "h4" | "h5" | "h6" | "header" | "hgroup" | "legend" | "main" | "nav"
        | "p" | "section" | "summary" | "table" | "tbody" | "tfoot" | "thead" => Kind::Block,
        _ => Kind::Inline,
    }
}

/// Elements that never have content or an end tag.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "keygen", "link", "meta", "param",
    "source", "track", "wbr",
];

struct Frame {
    name: String,
    kind: Kind,
    style: SpanStyle,
}

/// Text written before each line inside a quote or a list item.
enum Prefix {
    Quote,
    /// The item's marker on its first line, spaces as wide on the others.
    Item {
        marker: String,
        used: bool,
    },
}

struct List {
    ordered: bool,
    next: i64,
}

struct Builder {
    mode: AdaptiveColors,
    base: SpanStyle,
    lines: Vec<TextLine>,
    spans: Vec<TextSpan>,
    /// The current line has its prefixes.
    started: bool,
    /// The current line has text after its prefixes.
    content: bool,
    /// A collapsed run of whitespace, written before the next word with the
    /// style it had.
    pending_space: Option<SpanStyle>,
    frames: Vec<Frame>,
    prefixes: Vec<Prefix>,
    lists: Vec<List>,
    /// Cells so far in each open table row.
    rows: Vec<u32>,
    /// Open `<pre>` elements: whitespace is kept inside them.
    pre: u32,
}

impl Builder {
    fn new(base: &SpanStyle, mode: AdaptiveColors) -> Self {
        Self {
            mode,
            base: base.clone(),
            lines: Vec::new(),
            spans: Vec::new(),
            started: false,
            content: false,
            pending_space: None,
            frames: Vec::new(),
            prefixes: Vec::new(),
            lists: Vec::new(),
            rows: Vec::new(),
            pre: 0,
        }
    }

    fn style(&self) -> &SpanStyle {
        self.frames.last().map_or(&self.base, |f| &f.style)
    }

    fn finish(mut self) -> Vec<TextLine> {
        while let Some(frame) = self.frames.pop() {
            self.close(&frame);
        }
        if self.started {
            self.flush_line();
        }
        self.lines
    }

    fn text(&mut self, text: &str) {
        let style = self.style().clone();
        for c in text.chars() {
            if self.pre > 0 {
                match c {
                    '\n' => self.line_break(),
                    '\t' => self.push_str("    ", &style),
                    c if c.is_control() => {}
                    c => self.push_char(c, &style),
                }
            } else if matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c') {
                if self.content && self.pending_space.is_none() {
                    self.pending_space = Some(style.clone());
                }
            } else if !c.is_control() {
                self.push_char(c, &style);
            }
        }
    }

    /// Writes a word that stands for an element, such as `[image]`.
    fn inline_text(&mut self, text: &str) {
        let style = self.style().clone();
        self.push_str(text, &style);
    }

    fn push_char(&mut self, c: char, style: &SpanStyle) {
        let mut buf = [0; 4];
        self.push_str(c.encode_utf8(&mut buf), style);
    }

    /// Appends content to the current line, after its prefixes and any
    /// pending space.
    fn push_str(&mut self, text: &str, style: &SpanStyle) {
        self.start_line();
        if let Some(space) = self.pending_space.take() {
            self.append(" ", &space, SpanKind::Text);
        }
        self.append(text, style, SpanKind::Text);
        self.content = true;
    }

    fn append(&mut self, text: &str, style: &SpanStyle, kind: SpanKind) {
        if let Some(last) = self.spans.last_mut()
            && last.kind == SpanKind::Text
            && kind == SpanKind::Text
            && last.style == *style
        {
            last.text.push_str(text);
            return;
        }
        self.spans.push(TextSpan {
            text: text.to_owned(),
            style: style.clone(),
            kind,
        });
    }

    fn start_line(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        let mut prefix = String::new();
        for p in &mut self.prefixes {
            match p {
                Prefix::Quote => prefix.push_str("> "),
                Prefix::Item { marker, used: true } => {
                    prefix.extend(std::iter::repeat_n(' ', marker.chars().count()));
                }
                Prefix::Item { marker, used } => {
                    prefix.push_str(marker);
                    *used = true;
                }
            }
        }
        if !prefix.is_empty() {
            let base = self.base.clone();
            self.append(&prefix, &base, SpanKind::Text);
        }
    }

    fn flush_line(&mut self) {
        let mut spans = std::mem::take(&mut self.spans);
        while let Some(last) = spans.last_mut() {
            let trimmed = last.text.trim_end_matches(' ').len();
            last.text.truncate(trimmed);
            if last.text.is_empty() {
                spans.pop();
            } else {
                break;
            }
        }
        self.lines.push(TextLine::Spans(spans));
        self.started = false;
        self.content = false;
        self.pending_space = None;
    }

    /// Ends the current line if it has anything, so a block starts on its
    /// own line.
    fn block_boundary(&mut self) {
        if self.started {
            self.flush_line();
        }
    }

    /// `<br>`: ends the current line, empty or not.
    fn line_break(&mut self) {
        self.start_line();
        self.flush_line();
    }

    fn cell_separator(&mut self) {
        self.start_line();
        self.pending_space = None;
        let base = self.base.clone();
        self.append(" │ ", &base, SpanKind::CellSeparator);
        // Whitespace at the start of the next cell is dropped.
        self.content = false;
    }

    fn start(&mut self, name: String, attributes: &[(String, String)]) {
        let attribute = |key: &str| {
            attributes
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        };
        match name.as_str() {
            "br" => return self.line_break(),
            "hr" => {
                self.block_boundary();
                self.lines.push(TextLine::Rule);
                return;
            }
            "img" => return self.inline_text("[image]"),
            n if VOID.contains(&n) => return,
            "li" => self.close_implied(&["li"], &["ul", "ol", "dir", "menu"]),
            "tr" => self.close_implied(&["tr", "td", "th"], &["table"]),
            "td" | "th" => self.close_implied(&["td", "th"], &["tr", "table"]),
            "p" => self.close_implied(&["p"], &[]),
            _ => {}
        }

        let mut style = self.style().clone();
        match name.as_str() {
            "b" | "strong" | "th" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                style.modifiers |= Modifiers::BOLD;
            }
            "i" | "em" | "cite" | "dfn" | "var" | "address" => {
                style.modifiers |= Modifiers::ITALIC;
            }
            "u" | "ins" => style.modifiers |= Modifiers::UNDERLINE,
            "s" | "strike" | "del" => style.modifiers |= Modifiers::STRIKETHROUGH,
            "a" => {
                style.modifiers |= Modifiers::UNDERLINE;
                if let Some(href) = attribute("href") {
                    style.link = Some(href.to_owned());
                }
            }
            "font" => {
                if let Some(color) = attribute("color").and_then(|c| parse_html_paint(c, self.mode))
                {
                    style.color = color;
                }
            }
            _ => {}
        }
        if let Some(css) = attribute("style") {
            apply_css(&mut style, css, self.mode);
        }

        let kind = kind_of(&name);
        match kind {
            Kind::Inline => {}
            Kind::Cell => {
                if let Some(cells) = self.rows.last_mut() {
                    *cells += 1;
                    if *cells > 1 {
                        self.cell_separator();
                    }
                }
            }
            Kind::Block | Kind::List | Kind::Item | Kind::Quote | Kind::Pre | Kind::Row => {
                self.block_boundary();
            }
        }
        match kind {
            Kind::List => {
                let start = attribute("start").and_then(|s| s.trim().parse().ok());
                self.lists.push(List {
                    ordered: name == "ol",
                    next: start.unwrap_or(1),
                });
            }
            Kind::Item => {
                let marker = match self.lists.last_mut() {
                    Some(list) if list.ordered => {
                        if let Some(value) = attribute("value").and_then(|v| v.trim().parse().ok())
                        {
                            list.next = value;
                        }
                        let marker = format!("{}. ", list.next);
                        list.next = list.next.saturating_add(1);
                        marker
                    }
                    _ => "- ".to_owned(),
                };
                self.prefixes.push(Prefix::Item {
                    marker,
                    used: false,
                });
            }
            Kind::Quote => self.prefixes.push(Prefix::Quote),
            Kind::Pre => self.pre += 1,
            Kind::Row => self.rows.push(0),
            Kind::Inline | Kind::Block | Kind::Cell => {}
        }
        self.frames.push(Frame { name, kind, style });
    }

    fn end(&mut self, name: &str) {
        if name == "br" {
            // Browsers read `</br>` as `<br>`.
            return self.line_break();
        }
        if let Some(pos) = self.frames.iter().rposition(|f| f.name == name) {
            while self.frames.len() > pos {
                if let Some(frame) = self.frames.pop() {
                    self.close(&frame);
                }
            }
        }
    }

    /// Closes the nearest open element named in `names`, as HTML's implied
    /// end tags do, unless an element named in `stops` comes first.
    fn close_implied(&mut self, names: &[&str], stops: &[&str]) {
        for (pos, frame) in self.frames.iter().enumerate().rev() {
            if names.contains(&frame.name.as_str()) {
                while self.frames.len() > pos {
                    if let Some(frame) = self.frames.pop() {
                        self.close(&frame);
                    }
                }
                return;
            }
            if stops.contains(&frame.name.as_str())
                || (stops.is_empty() && frame.kind != Kind::Inline)
            {
                return;
            }
        }
    }

    fn close(&mut self, frame: &Frame) {
        match frame.kind {
            Kind::Inline | Kind::Cell => {}
            Kind::Block => self.block_boundary(),
            Kind::List => {
                self.block_boundary();
                self.lists.pop();
            }
            Kind::Item => {
                // An empty item still shows its marker.
                if matches!(self.prefixes.last(), Some(Prefix::Item { used: false, .. })) {
                    self.line_break();
                } else {
                    self.block_boundary();
                }
                self.prefixes.pop();
            }
            Kind::Quote => {
                self.block_boundary();
                self.prefixes.pop();
            }
            Kind::Pre => {
                self.block_boundary();
                self.pre = self.pre.saturating_sub(1);
            }
            Kind::Row => {
                self.block_boundary();
                self.rows.pop();
            }
        }
    }
}

/// Applies the declarations of a `style` attribute that a terminal can show.
fn apply_css(style: &mut SpanStyle, css: &str, mode: AdaptiveColors) {
    for declaration in css.split(';') {
        let Some((property, value)) = declaration.split_once(':') else {
            continue;
        };
        let property = property.trim().to_ascii_lowercase();
        let mut value = value.trim();
        if let Some(stripped) = value
            .len()
            .checked_sub("!important".len())
            .filter(|&i| value.is_char_boundary(i) && value[i..].eq_ignore_ascii_case("!important"))
            .map(|i| value[..i].trim_end())
        {
            value = stripped;
        }
        let lower = value.to_ascii_lowercase();
        match property.as_str() {
            "color" => {
                if let Some(color) = parse_html_paint(value, mode) {
                    style.color = color;
                }
            }
            "font-weight" => {
                let bold = match lower.as_str() {
                    "bold" | "bolder" => Some(true),
                    "normal" | "lighter" => Some(false),
                    n => n.parse::<f64>().ok().map(|weight| weight >= 600.0),
                };
                match bold {
                    Some(true) => style.modifiers |= Modifiers::BOLD,
                    Some(false) => style.modifiers = style.modifiers.difference(Modifiers::BOLD),
                    None => {}
                }
            }
            "font-style" => {
                if lower == "italic" || lower.starts_with("oblique") {
                    style.modifiers |= Modifiers::ITALIC;
                } else if lower == "normal" {
                    style.modifiers = style.modifiers.difference(Modifiers::ITALIC);
                }
            }
            // A decoration also shows on the element's children, which
            // cannot turn it off, so `none` changes nothing.
            "text-decoration" | "text-decoration-line" => {
                for word in lower.split_whitespace() {
                    match word {
                        "underline" => style.modifiers |= Modifiers::UNDERLINE,
                        "line-through" => style.modifiers |= Modifiers::STRIKETHROUGH,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

/// The HTML 4 named entities, plus `apos`, sorted by name.
const ENTITIES: &[(&str, char)] = &[
    ("AElig", '\u{c6}'),
    ("Aacute", '\u{c1}'),
    ("Acirc", '\u{c2}'),
    ("Agrave", '\u{c0}'),
    ("Alpha", '\u{391}'),
    ("Aring", '\u{c5}'),
    ("Atilde", '\u{c3}'),
    ("Auml", '\u{c4}'),
    ("Beta", '\u{392}'),
    ("Ccedil", '\u{c7}'),
    ("Chi", '\u{3a7}'),
    ("Dagger", '\u{2021}'),
    ("Delta", '\u{394}'),
    ("ETH", '\u{d0}'),
    ("Eacute", '\u{c9}'),
    ("Ecirc", '\u{ca}'),
    ("Egrave", '\u{c8}'),
    ("Epsilon", '\u{395}'),
    ("Eta", '\u{397}'),
    ("Euml", '\u{cb}'),
    ("Gamma", '\u{393}'),
    ("Iacute", '\u{cd}'),
    ("Icirc", '\u{ce}'),
    ("Igrave", '\u{cc}'),
    ("Iota", '\u{399}'),
    ("Iuml", '\u{cf}'),
    ("Kappa", '\u{39a}'),
    ("Lambda", '\u{39b}'),
    ("Mu", '\u{39c}'),
    ("Ntilde", '\u{d1}'),
    ("Nu", '\u{39d}'),
    ("OElig", '\u{152}'),
    ("Oacute", '\u{d3}'),
    ("Ocirc", '\u{d4}'),
    ("Ograve", '\u{d2}'),
    ("Omega", '\u{3a9}'),
    ("Omicron", '\u{39f}'),
    ("Oslash", '\u{d8}'),
    ("Otilde", '\u{d5}'),
    ("Ouml", '\u{d6}'),
    ("Phi", '\u{3a6}'),
    ("Pi", '\u{3a0}'),
    ("Prime", '\u{2033}'),
    ("Psi", '\u{3a8}'),
    ("Rho", '\u{3a1}'),
    ("Scaron", '\u{160}'),
    ("Sigma", '\u{3a3}'),
    ("THORN", '\u{de}'),
    ("Tau", '\u{3a4}'),
    ("Theta", '\u{398}'),
    ("Uacute", '\u{da}'),
    ("Ucirc", '\u{db}'),
    ("Ugrave", '\u{d9}'),
    ("Upsilon", '\u{3a5}'),
    ("Uuml", '\u{dc}'),
    ("Xi", '\u{39e}'),
    ("Yacute", '\u{dd}'),
    ("Yuml", '\u{178}'),
    ("Zeta", '\u{396}'),
    ("aacute", '\u{e1}'),
    ("acirc", '\u{e2}'),
    ("acute", '\u{b4}'),
    ("aelig", '\u{e6}'),
    ("agrave", '\u{e0}'),
    ("alefsym", '\u{2135}'),
    ("alpha", '\u{3b1}'),
    ("amp", '\u{26}'),
    ("and", '\u{2227}'),
    ("ang", '\u{2220}'),
    ("apos", '\u{27}'),
    ("aring", '\u{e5}'),
    ("asymp", '\u{2248}'),
    ("atilde", '\u{e3}'),
    ("auml", '\u{e4}'),
    ("bdquo", '\u{201e}'),
    ("beta", '\u{3b2}'),
    ("brvbar", '\u{a6}'),
    ("bull", '\u{2022}'),
    ("cap", '\u{2229}'),
    ("ccedil", '\u{e7}'),
    ("cedil", '\u{b8}'),
    ("cent", '\u{a2}'),
    ("chi", '\u{3c7}'),
    ("circ", '\u{2c6}'),
    ("clubs", '\u{2663}'),
    ("cong", '\u{2245}'),
    ("copy", '\u{a9}'),
    ("crarr", '\u{21b5}'),
    ("cup", '\u{222a}'),
    ("curren", '\u{a4}'),
    ("dArr", '\u{21d3}'),
    ("dagger", '\u{2020}'),
    ("darr", '\u{2193}'),
    ("deg", '\u{b0}'),
    ("delta", '\u{3b4}'),
    ("diams", '\u{2666}'),
    ("divide", '\u{f7}'),
    ("eacute", '\u{e9}'),
    ("ecirc", '\u{ea}'),
    ("egrave", '\u{e8}'),
    ("empty", '\u{2205}'),
    ("emsp", '\u{2003}'),
    ("ensp", '\u{2002}'),
    ("epsilon", '\u{3b5}'),
    ("equiv", '\u{2261}'),
    ("eta", '\u{3b7}'),
    ("eth", '\u{f0}'),
    ("euml", '\u{eb}'),
    ("euro", '\u{20ac}'),
    ("exist", '\u{2203}'),
    ("fnof", '\u{192}'),
    ("forall", '\u{2200}'),
    ("frac12", '\u{bd}'),
    ("frac14", '\u{bc}'),
    ("frac34", '\u{be}'),
    ("frasl", '\u{2044}'),
    ("gamma", '\u{3b3}'),
    ("ge", '\u{2265}'),
    ("gt", '\u{3e}'),
    ("hArr", '\u{21d4}'),
    ("harr", '\u{2194}'),
    ("hearts", '\u{2665}'),
    ("hellip", '\u{2026}'),
    ("iacute", '\u{ed}'),
    ("icirc", '\u{ee}'),
    ("iexcl", '\u{a1}'),
    ("igrave", '\u{ec}'),
    ("image", '\u{2111}'),
    ("infin", '\u{221e}'),
    ("int", '\u{222b}'),
    ("iota", '\u{3b9}'),
    ("iquest", '\u{bf}'),
    ("isin", '\u{2208}'),
    ("iuml", '\u{ef}'),
    ("kappa", '\u{3ba}'),
    ("lArr", '\u{21d0}'),
    ("lambda", '\u{3bb}'),
    ("lang", '\u{2329}'),
    ("laquo", '\u{ab}'),
    ("larr", '\u{2190}'),
    ("lceil", '\u{2308}'),
    ("ldquo", '\u{201c}'),
    ("le", '\u{2264}'),
    ("lfloor", '\u{230a}'),
    ("lowast", '\u{2217}'),
    ("loz", '\u{25ca}'),
    ("lrm", '\u{200e}'),
    ("lsaquo", '\u{2039}'),
    ("lsquo", '\u{2018}'),
    ("lt", '\u{3c}'),
    ("macr", '\u{af}'),
    ("mdash", '\u{2014}'),
    ("micro", '\u{b5}'),
    ("middot", '\u{b7}'),
    ("minus", '\u{2212}'),
    ("mu", '\u{3bc}'),
    ("nabla", '\u{2207}'),
    ("nbsp", '\u{a0}'),
    ("ndash", '\u{2013}'),
    ("ne", '\u{2260}'),
    ("ni", '\u{220b}'),
    ("not", '\u{ac}'),
    ("notin", '\u{2209}'),
    ("nsub", '\u{2284}'),
    ("ntilde", '\u{f1}'),
    ("nu", '\u{3bd}'),
    ("oacute", '\u{f3}'),
    ("ocirc", '\u{f4}'),
    ("oelig", '\u{153}'),
    ("ograve", '\u{f2}'),
    ("oline", '\u{203e}'),
    ("omega", '\u{3c9}'),
    ("omicron", '\u{3bf}'),
    ("oplus", '\u{2295}'),
    ("or", '\u{2228}'),
    ("ordf", '\u{aa}'),
    ("ordm", '\u{ba}'),
    ("oslash", '\u{f8}'),
    ("otilde", '\u{f5}'),
    ("otimes", '\u{2297}'),
    ("ouml", '\u{f6}'),
    ("para", '\u{b6}'),
    ("part", '\u{2202}'),
    ("permil", '\u{2030}'),
    ("perp", '\u{22a5}'),
    ("phi", '\u{3c6}'),
    ("pi", '\u{3c0}'),
    ("piv", '\u{3d6}'),
    ("plusmn", '\u{b1}'),
    ("pound", '\u{a3}'),
    ("prime", '\u{2032}'),
    ("prod", '\u{220f}'),
    ("prop", '\u{221d}'),
    ("psi", '\u{3c8}'),
    ("quot", '\u{22}'),
    ("rArr", '\u{21d2}'),
    ("radic", '\u{221a}'),
    ("rang", '\u{232a}'),
    ("raquo", '\u{bb}'),
    ("rarr", '\u{2192}'),
    ("rceil", '\u{2309}'),
    ("rdquo", '\u{201d}'),
    ("real", '\u{211c}'),
    ("reg", '\u{ae}'),
    ("rfloor", '\u{230b}'),
    ("rho", '\u{3c1}'),
    ("rlm", '\u{200f}'),
    ("rsaquo", '\u{203a}'),
    ("rsquo", '\u{2019}'),
    ("sbquo", '\u{201a}'),
    ("scaron", '\u{161}'),
    ("sdot", '\u{22c5}'),
    ("sect", '\u{a7}'),
    ("shy", '\u{ad}'),
    ("sigma", '\u{3c3}'),
    ("sigmaf", '\u{3c2}'),
    ("sim", '\u{223c}'),
    ("spades", '\u{2660}'),
    ("sub", '\u{2282}'),
    ("sube", '\u{2286}'),
    ("sum", '\u{2211}'),
    ("sup", '\u{2283}'),
    ("sup1", '\u{b9}'),
    ("sup2", '\u{b2}'),
    ("sup3", '\u{b3}'),
    ("supe", '\u{2287}'),
    ("szlig", '\u{df}'),
    ("tau", '\u{3c4}'),
    ("there4", '\u{2234}'),
    ("theta", '\u{3b8}'),
    ("thetasym", '\u{3d1}'),
    ("thinsp", '\u{2009}'),
    ("thorn", '\u{fe}'),
    ("tilde", '\u{2dc}'),
    ("times", '\u{d7}'),
    ("trade", '\u{2122}'),
    ("uArr", '\u{21d1}'),
    ("uacute", '\u{fa}'),
    ("uarr", '\u{2191}'),
    ("ucirc", '\u{fb}'),
    ("ugrave", '\u{f9}'),
    ("uml", '\u{a8}'),
    ("upsih", '\u{3d2}'),
    ("upsilon", '\u{3c5}'),
    ("uuml", '\u{fc}'),
    ("weierp", '\u{2118}'),
    ("xi", '\u{3be}'),
    ("yacute", '\u{fd}'),
    ("yen", '\u{a5}'),
    ("yuml", '\u{ff}'),
    ("zeta", '\u{3b6}'),
    ("zwj", '\u{200d}'),
    ("zwnj", '\u{200c}'),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::color::{Paint, Rgb};

    /// Renders lines as text, marking spans: `*bold*`, `/italic/`,
    /// `_underline_`, `~strike~`, `{#rrggbb:text}` for colour (light side),
    /// `[text](link)`, `|` for a cell separator and `---` for a rule.
    fn show(lines: &[TextLine]) -> Vec<String> {
        lines
            .iter()
            .map(|line| match line {
                TextLine::Rule => "---".to_owned(),
                TextLine::Spans(spans) => spans.iter().map(show_span).collect(),
            })
            .collect()
    }

    fn show_span(span: &TextSpan) -> String {
        if span.kind == SpanKind::CellSeparator {
            return "|".to_owned();
        }
        let mut text = span.text.clone();
        let m = span.style.modifiers;
        for (flag, mark) in [
            (Modifiers::STRIKETHROUGH, "~"),
            (Modifiers::UNDERLINE, "_"),
            (Modifiers::ITALIC, "/"),
            (Modifiers::BOLD, "*"),
        ] {
            if m.contains(flag) {
                text = format!("{mark}{text}{mark}");
            }
        }
        if let Paint::Rgb { light, .. } = span.style.color {
            text = format!("{{{light}:{text}}}");
        }
        if let Some(link) = &span.style.link {
            text = format!("[{text}]({link})");
        }
        text
    }

    fn html(input: &str) -> Vec<String> {
        show(&lines(input, &SpanStyle::default(), AdaptiveColors::None))
    }

    #[test]
    fn plain_text_collapses_whitespace() {
        assert_eq!(html("  a \t b\n c  "), ["a b c"]);
        assert_eq!(html(""), Vec::<String>::new());
    }

    #[test]
    fn emphasis_tags() {
        assert_eq!(html("<b>b</b> <strong>s</strong>"), ["*b* *s*"]);
        assert_eq!(html("<i>i</i><em>e</em>"), ["/ie/"]);
        assert_eq!(html("<u>u</u>"), ["_u_"]);
        assert_eq!(html("<s>s</s><strike>k</strike><del>d</del>"), ["~skd~"]);
        assert_eq!(html("<B>upper</B>"), ["*upper*"]);
    }

    #[test]
    fn colour_from_font_and_style() {
        assert_eq!(
            html(r##"<font color="#ff0000">red</font>"##),
            ["{#ff0000:red}"]
        );
        assert_eq!(
            html(r#"<span style="color: rgb(0, 0, 255);">blue</span>"#),
            ["{#0000ff:blue}"]
        );
        assert_eq!(html(r#"<font color="banana">plain</font>"#), ["plain"]);
    }

    #[test]
    fn colour_follows_the_adaptive_mode() {
        let lines = lines(
            r##"<font color="#dae8fc">x</font>"##,
            &SpanStyle::default(),
            AdaptiveColors::Auto,
        );
        let TextLine::Spans(spans) = &lines[0] else {
            panic!("{lines:?}")
        };
        assert_eq!(
            spans[0].style.color,
            Paint::Rgb {
                light: Rgb::new(0xda, 0xe8, 0xfc),
                dark: Rgb::new(0x1d, 0x29, 0x3b),
            }
        );
    }

    #[test]
    fn css_emphasis() {
        assert_eq!(
            html(
                r#"<span style="font-weight: bold">b</span><span style="font-weight:700">7</span>"#
            ),
            ["*b7*"]
        );
        assert_eq!(
            html(r#"<b><span style="font-weight: normal">n</span></b>"#),
            ["n"]
        );
        assert_eq!(
            html(r#"<span style="font-style: italic">i</span>"#),
            ["/i/"]
        );
        assert_eq!(
            html(r#"<i><span style="font-style:normal">n</span></i>"#),
            ["n"]
        );
        assert_eq!(
            html(r#"<span style="text-decoration: underline line-through">x</span>"#),
            ["_~x~_"]
        );
        assert_eq!(
            html(r#"<u><span style="text-decoration: none">x</span></u>"#),
            ["_x_"]
        );
        assert_eq!(
            html(r#"<span style="COLOR: red !important">x</span>"#),
            ["{#ff0000:x}"]
        );
    }

    #[test]
    fn links_are_underlined_and_kept() {
        assert_eq!(
            html(r#"<a href="https://example.com">site</a>"#),
            ["[_site_](https://example.com)"]
        );
    }

    #[test]
    fn headings_take_their_own_line_in_bold() {
        assert_eq!(
            html("before<h1>Title</h1>after"),
            ["before", "*Title*", "after"]
        );
        assert_eq!(html("<h6>six</h6>"), ["*six*"]);
    }

    #[test]
    fn unordered_lists() {
        assert_eq!(html("<ul><li>a</li><li>b</li></ul>"), ["- a", "- b"]);
        assert_eq!(
            html("<ul><li>a<ul><li>b</li></ul></li><li>c</li></ul>"),
            ["- a", "  - b", "- c"]
        );
        assert_eq!(html("<ul><li>no end<li>tags</ul>"), ["- no end", "- tags"]);
        assert_eq!(html("<ul><li></li></ul>"), ["-"]);
        assert_eq!(html("<ul><li>one<br>two</li></ul>"), ["- one", "  two"]);
    }

    #[test]
    fn ordered_lists() {
        assert_eq!(html("<ol><li>a</li><li>b</li></ol>"), ["1. a", "2. b"]);
        assert_eq!(
            html(r#"<ol start="9"><li>a</li><li>b</li></ol>"#),
            ["9. a", "10. b"]
        );
        assert_eq!(
            html(r#"<ol><li value="4">a</li><li>b</li></ol>"#),
            ["4. a", "5. b"]
        );
        assert_eq!(
            html("<ol><li>a<ol><li>b</li></ol></li></ol>"),
            ["1. a", "   1. b"]
        );
    }

    #[test]
    fn blockquotes() {
        assert_eq!(html("<blockquote>a<br>b</blockquote>"), ["> a", "> b"]);
        assert_eq!(
            html("<blockquote><blockquote>deep</blockquote></blockquote>"),
            ["> > deep"]
        );
    }

    #[test]
    fn rules() {
        assert_eq!(html("a<hr>b"), ["a", "---", "b"]);
    }

    #[test]
    fn line_breaks_divs_and_paragraphs() {
        assert_eq!(html("a<br>b"), ["a", "b"]);
        assert_eq!(html("a<br>"), ["a"]);
        assert_eq!(html("a<br><br>"), ["a", ""]);
        assert_eq!(html("<br>a"), ["", "a"]);
        assert_eq!(html("a</br>b"), ["a", "b"]);
        assert_eq!(
            html("Title<div><br></div><div>Body</div>"),
            ["Title", "", "Body"]
        );
        assert_eq!(html("<div>a</div><div>b</div>"), ["a", "b"]);
        assert_eq!(html("<p>a</p><p>b</p>"), ["a", "b"]);
        assert_eq!(html("<p>a<p>b"), ["a", "b"]);
        assert_eq!(html("<div>a</div><br>b"), ["a", "", "b"]);
    }

    #[test]
    fn code_and_pre() {
        assert_eq!(html("<code>a  b</code>"), ["a b"]);
        assert_eq!(html("<pre>a  b\tc</pre>"), ["a  b    c"]);
        assert_eq!(html("x<pre>  y  </pre>z"), ["x", "  y", "z"]);
    }

    #[test]
    fn tables_give_one_line_per_row() {
        assert_eq!(
            html("<table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td> 2 </td></tr></table>"),
            ["*A*|*B*", "1|2"]
        );
        assert_eq!(html("<table><tr><td>a<td>b<tr><td>c</table>"), ["a|b", "c"]);
    }

    #[test]
    fn images_become_a_placeholder() {
        assert_eq!(html(r#"see <img src="x.png"> here"#), ["see [image] here"]);
    }

    #[test]
    fn unknown_tags_keep_their_text() {
        assert_eq!(html("<custom attr=1>kept</custom>"), ["kept"]);
        assert_eq!(html("<span>a</span><font>b</font>"), ["ab"]);
    }

    #[test]
    fn script_style_and_comments_are_dropped() {
        assert_eq!(html("a<script>alert('<b>')</script>b"), ["ab"]);
        assert_eq!(html("a<STYLE>p { color: red }</style>b"), ["ab"]);
        assert_eq!(html("a<!-- <b>x</b> -->b<!-- unterminated"), ["ab"]);
        assert_eq!(html("a<!DOCTYPE html>b<?xml?>c"), ["abc"]);
    }

    #[test]
    fn malformed_markup() {
        assert_eq!(html("a < b"), ["a < b"]);
        assert_eq!(html("<b>unclosed"), ["*unclosed*"]);
        assert_eq!(html("stray</b> end"), ["stray end"]);
        assert_eq!(html("<b>x</i>y</b>"), ["*xy*"]);
        assert_eq!(html("<b"), Vec::<String>::new());
        assert_eq!(html(r##"<font color="#f00>x"##), Vec::<String>::new());
        assert_eq!(html("</>a</ x>b"), ["ab"]);
        assert_eq!(html("<a =x href=y>z</a>"), ["[_z_](y)"]);
    }

    #[test]
    fn attributes_in_every_quoting() {
        assert_eq!(
            html(
                r#"<font color=red>a</font><font color='blue'>b</font><font COLOR = "lime">c</font>"#
            ),
            ["{#ff0000:a}{#0000ff:b}{#00ff00:c}"]
        );
        assert_eq!(html(r#"<a href="a&amp;b">x</a>"#), ["[_x_](a&b)"]);
    }

    #[test]
    fn entities() {
        assert_eq!(
            html("a&amp;b &lt;c&gt; &quot;d&quot; &apos;e&apos;"),
            ["a&b <c> \"d\" 'e'"]
        );
        assert_eq!(html("x&nbsp;&nbsp;y"), ["x\u{a0}\u{a0}y"]);
        assert_eq!(html("&eacute;&Eacute;&euro;&hellip;&rarr;"), ["éÉ€…→"]);
        assert_eq!(html("&#65;&#x42;&#X43;&#68"), ["ABCD"]);
        assert_eq!(
            html("&#0;&#xD800;&#99999999999;"),
            ["\u{fffd}\u{fffd}\u{fffd}"]
        );
        assert_eq!(
            html("&unknown; &amp &; &#; &#x;"),
            ["&unknown; &amp &; &#; &#x;"]
        );
    }

    #[test]
    fn entity_table_is_sorted_for_the_search() {
        assert!(ENTITIES.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(ENTITIES.len(), 253);
    }

    #[test]
    fn control_characters_never_reach_the_output() {
        assert_eq!(html("a\u{1b}[2Jb\u{7}c\u{9b}d"), ["a[2Jbcd"]);
        assert_eq!(html("<pre>a\u{1b}b</pre>"), ["ab"]);
        let plain = plain_lines("x\u{1b}[31my\tz", &SpanStyle::default());
        assert_eq!(show(&plain), ["x[31my z"]);
    }

    #[test]
    fn base_style_applies_to_everything() {
        let base = SpanStyle {
            modifiers: Modifiers::ITALIC,
            ..SpanStyle::default()
        };
        let lines = lines("<ul><li>a</li></ul><b>b</b>", &base, AdaptiveColors::None);
        assert_eq!(show(&lines), ["/- a/", "*/b/*"]);
    }

    #[test]
    fn deep_nesting_does_not_recurse() {
        let depth = 100_000;
        let input = format!(
            "{}x{}",
            "<b><div>".repeat(depth),
            "</div></b>".repeat(depth)
        );
        assert_eq!(html(&input), ["*x*"]);
    }

    #[test]
    fn plain_lines_split_at_line_breaks() {
        let lines = plain_lines("a <b>\n\nc  ", &SpanStyle::default());
        assert_eq!(show(&lines), ["a <b>", "", "c"]);
    }
}
