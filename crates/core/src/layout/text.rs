//! Label text in cells: Model labels to Scene spans, their widths, and
//! wrapping by grapheme cluster and display width.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use super::color;
use crate::resolve::model::{self, TextLine};
use crate::{Align, Label, Rect, Span, SpanKind, TextStyle};

/// The display width of `text` in cells.
pub(crate) fn width(text: &str) -> usize {
    text.graphemes(true).map(grapheme_width).sum()
}

/// The display width of one grapheme cluster. A cluster that `unicode-width`
/// counts as 0 cells, such as a lone combining mark, still takes one, so
/// every grapheme is visible.
pub(crate) fn grapheme_width(grapheme: &str) -> usize {
    grapheme.width().max(1)
}

/// A label's lines as Scene spans, before wrapping. A table cell separator
/// becomes a space, a [`SpanKind::Separator`] and a space; a rule becomes a
/// line holding one [`SpanKind::Rule`].
pub(crate) fn scene_lines(label: &model::Label) -> Vec<Vec<Span>> {
    label
        .lines
        .iter()
        .map(|line| match line {
            TextLine::Rule => vec![Span {
                text: String::new(),
                style: TextStyle::default(),
                kind: SpanKind::Rule,
            }],
            TextLine::Spans(spans) => {
                let mut out: Vec<Span> = Vec::with_capacity(spans.len());
                for span in spans {
                    let style = TextStyle {
                        modifiers: span.style.modifiers,
                        fg: color::from_paint(span.style.color),
                        link: span.style.link.clone(),
                    };
                    match span.kind {
                        model::SpanKind::Text => push_text(&mut out, &span.text, &style),
                        model::SpanKind::CellSeparator => {
                            push_text(&mut out, " ", &TextStyle::default());
                            out.push(Span {
                                text: "|".to_owned(),
                                style: TextStyle::default(),
                                kind: SpanKind::Separator,
                            });
                            push_text(&mut out, " ", &TextStyle::default());
                        }
                    }
                }
                out
            }
        })
        .collect()
}

/// A line of plain text in the default style, such as `[image]`.
pub(crate) fn plain_line(text: &str) -> Vec<Span> {
    vec![Span {
        text: text.to_owned(),
        style: TextStyle::default(),
        kind: SpanKind::Text,
    }]
}

/// Appends `text` to the last span when it has the same style, else as a new
/// span.
fn push_text(out: &mut Vec<Span>, text: &str, style: &TextStyle) {
    if text.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(last) if last.kind == SpanKind::Text && last.style == *style => {
            last.text.push_str(text);
        }
        _ => out.push(Span {
            text: text.to_owned(),
            style: style.clone(),
            kind: SpanKind::Text,
        }),
    }
}

/// The widths of the truncation markers raster may end a cut line with:
/// `…` in the Unicode profile, `...` in the others.
const MARKER_WIDTHS: [usize; 2] = [1, 3];

/// The cells a label's painted text covers, as one rectangle: every row it
/// paints, from the leftmost line's first cell to the rightmost line's last.
/// It follows `paint_label` in `raster`: each line aligned in the label's
/// width, a rule across all of it, and a cut line as its graphemes that fit
/// plus a truncation marker, in any profile. `None` when nothing would be
/// painted.
pub(crate) fn painted_bounds(label: &Label) -> Option<Rect> {
    let rect = label.rect;
    let room = usize::from(rect.width);
    let shown = label.lines.len().min(usize::from(rect.height));
    let aligned = |content: usize| {
        let offset = match label.align {
            Align::Left => 0,
            Align::Right => room - content,
            _ => (room - content) / 2,
        };
        (offset, offset + content)
    };
    let (mut x0, mut x1) = (room, 0);
    let mut cover = |(lo, hi): (usize, usize)| {
        if hi > lo {
            x0 = x0.min(lo);
            x1 = x1.max(hi);
        }
    };
    for (row, line) in label.lines.iter().take(shown).enumerate() {
        let more_below = row + 1 == shown && label.lines.len() > shown;
        let width = line_width(line);
        if line.iter().any(|span| span.kind == SpanKind::Rule) {
            cover((0, room));
        } else if more_below || width > room {
            for marker in MARKER_WIDTHS {
                let text = fitted_width(line, room.saturating_sub(marker));
                cover(aligned(text + marker.min(room)));
            }
        } else {
            cover(aligned(width));
        }
    }
    if x1 <= x0 {
        return None;
    }
    let cells = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
    Some(Rect::new(
        rect.x.saturating_add(cells(x0)),
        rect.y,
        cells(x1 - x0),
        cells(shown),
    ))
}

/// The cells of `line` that fit in `room`, as `paint_label` in `raster`
/// fills them: whole graphemes and separators from the start, stopping at
/// the first that does not fit.
fn fitted_width(line: &[Span], room: usize) -> usize {
    let mut used = 0;
    for span in line {
        if span.kind == SpanKind::Separator {
            if used + 1 > room {
                return used;
            }
            used += 1;
            continue;
        }
        for grapheme in span.text.graphemes(true) {
            let width = grapheme_width(grapheme);
            if used + width > room {
                return used;
            }
            used += width;
        }
    }
    used
}

/// The width of a line.
pub(crate) fn line_width(line: &[Span]) -> usize {
    line.iter()
        .map(|span| match span.kind {
            SpanKind::Rule => 1,
            SpanKind::Separator => 1,
            _ => width(&span.text),
        })
        .sum()
}

/// The widest line, and the widest word: the room a label needs unwrapped,
/// and the least it needs wrapped.
pub(crate) fn measure(lines: &[Vec<Span>]) -> (usize, usize) {
    let mut widest_line = 0;
    let mut widest_word = 0;
    for line in lines {
        widest_line = widest_line.max(line_width(line));
        for token in tokens(line) {
            if !token.space {
                widest_word = widest_word.max(token.width);
            }
        }
    }
    (widest_line, widest_word)
}

/// One grapheme cluster and the span it came from.
#[derive(Clone, Copy)]
struct Piece<'a> {
    text: &'a str,
    span: usize,
}

/// A word, or a run of spaces, across spans.
struct Token<'a> {
    pieces: Vec<Piece<'a>>,
    width: usize,
    space: bool,
}

/// Splits a line into words and runs of spaces. A separator is a word of its
/// own.
fn tokens(line: &[Span]) -> Vec<Token<'_>> {
    let mut out: Vec<Token<'_>> = Vec::new();
    for (index, span) in line.iter().enumerate() {
        if span.kind != SpanKind::Text {
            out.push(Token {
                pieces: vec![Piece {
                    text: &span.text,
                    span: index,
                }],
                width: 1,
                space: false,
            });
            // A following word must not join the separator.
            out.push(Token {
                pieces: Vec::new(),
                width: 0,
                space: true,
            });
            continue;
        }
        for grapheme in span.text.graphemes(true) {
            let space = grapheme.chars().all(char::is_whitespace);
            let piece = Piece {
                text: grapheme,
                span: index,
            };
            let width = grapheme_width(grapheme);
            match out.last_mut() {
                Some(token) if token.space == space => {
                    token.pieces.push(piece);
                    token.width += width;
                }
                _ => out.push(Token {
                    pieces: vec![piece],
                    width,
                    space,
                }),
            }
        }
    }
    out
}

/// Builds lines of spans from pieces, merging neighbours from the same span.
struct LineBuilder<'a> {
    source: &'a [Span],
    lines: Vec<Vec<Span>>,
    current: Vec<Span>,
    current_span: Option<usize>,
    width: usize,
}

impl<'a> LineBuilder<'a> {
    fn new(source: &'a [Span]) -> Self {
        Self {
            source,
            lines: Vec::new(),
            current: Vec::new(),
            current_span: None,
            width: 0,
        }
    }

    fn push(&mut self, piece: Piece<'_>, width: usize) {
        let source = &self.source[piece.span];
        match self.current.last_mut() {
            Some(last)
                if self.current_span == Some(piece.span) && source.kind == SpanKind::Text =>
            {
                last.text.push_str(piece.text);
            }
            _ => {
                self.current.push(Span {
                    text: piece.text.to_owned(),
                    style: source.style.clone(),
                    kind: source.kind,
                });
                self.current_span = Some(piece.span);
            }
        }
        self.width += width;
    }

    fn push_token(&mut self, token: &Token<'_>) {
        for piece in &token.pieces {
            let width = if self.source[piece.span].kind == SpanKind::Text {
                grapheme_width(piece.text)
            } else {
                1
            };
            self.push(*piece, width);
        }
    }

    fn break_line(&mut self) {
        self.lines.push(std::mem::take(&mut self.current));
        self.current_span = None;
        self.width = 0;
    }

    fn finish(mut self) -> Vec<Vec<Span>> {
        self.lines.push(self.current);
        self.lines
    }
}

/// Wraps `lines` to `max` cells. Words move to the next line whole; a word
/// wider than a line is broken between grapheme clusters when `break_words`
/// is set, else left whole on its own line for the raster to cut. Spaces at
/// a break are dropped, and a line's leading spaces, such as a nested list's
/// indent, are kept when they fit.
pub(crate) fn wrap(lines: &[Vec<Span>], max: usize, break_words: bool) -> Vec<Vec<Span>> {
    let max = max.max(1);
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        if line.iter().any(|span| span.kind == SpanKind::Rule) || line_width(line) <= max {
            out.push(line.clone());
            continue;
        }
        let mut builder = LineBuilder::new(line);
        let mut pending_space: Option<Token<'_>> = None;
        let mut at_start = true;
        for token in tokens(line) {
            if token.space {
                pending_space = Some(token);
                continue;
            }
            let space = pending_space.take();
            let space_width = space.as_ref().map_or(0, |s| s.width);
            let keep_space = builder.width > 0 || at_start;
            let used = builder.width + if keep_space { space_width } else { 0 };
            if used + token.width <= max {
                if keep_space && let Some(space) = &space {
                    builder.push_token(space);
                }
            } else if builder.width > 0 {
                builder.break_line();
            }
            at_start = false;
            if builder.width + token.width <= max || !break_words {
                builder.push_token(&token);
                continue;
            }
            // Wider than a whole line: break it between graphemes.
            for piece in &token.pieces {
                let width = grapheme_width(piece.text);
                if builder.width > 0 && builder.width + width > max {
                    builder.break_line();
                }
                builder.push(*piece, width);
            }
        }
        out.extend(builder.finish());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Modifiers};

    fn text_line(text: &str) -> Vec<Span> {
        plain_line(text)
    }

    fn texts(lines: &[Vec<Span>]) -> Vec<String> {
        lines
            .iter()
            .map(|line| line.iter().map(|s| s.text.as_str()).collect())
            .collect()
    }

    #[test]
    fn widths_count_cells() {
        assert_eq!(width("abc"), 3);
        assert_eq!(width("日本"), 4);
        assert_eq!(width("e\u{301}"), 1);
        assert_eq!(width("\u{301}"), 1);
        assert_eq!(width("👩‍💻"), 2);
    }

    #[test]
    fn measure_gives_the_widest_line_and_word() {
        let lines = [text_line("Authentication service"), text_line("v2")];
        assert_eq!(measure(&lines), (22, 14));
    }

    #[test]
    fn wrap_moves_words_and_drops_spaces_at_breaks() {
        let lines = [text_line("Authentication service is up")];
        assert_eq!(
            texts(&wrap(&lines, 14, true)),
            ["Authentication", "service is up"]
        );
        assert_eq!(
            texts(&wrap(&lines, 100, true)),
            ["Authentication service is up"]
        );
    }

    #[test]
    fn wrap_breaks_long_words_between_graphemes() {
        let lines = [text_line("abcdefg hi")];
        assert_eq!(texts(&wrap(&lines, 3, true)), ["abc", "def", "g", "hi"]);
        let lines = [text_line("日本語")];
        assert_eq!(texts(&wrap(&lines, 3, true)), ["日", "本", "語"]);
        // A grapheme wider than the line still goes somewhere.
        assert_eq!(texts(&wrap(&lines, 1, true)), ["日", "本", "語"]);
    }

    #[test]
    fn wrap_keeps_a_leading_indent() {
        let lines = [text_line("  - two.a and more")];
        assert_eq!(texts(&wrap(&lines, 10, true)), ["  - two.a", "and more"]);
    }

    #[test]
    fn wrap_keeps_styles_across_breaks() {
        let bold = TextStyle {
            modifiers: Modifiers::BOLD,
            fg: Color::Rgb(1, 2, 3),
            link: None,
        };
        let line = vec![
            Span {
                text: "plain ".into(),
                style: TextStyle::default(),
                kind: SpanKind::Text,
            },
            Span {
                text: "bold words".into(),
                style: bold.clone(),
                kind: SpanKind::Text,
            },
        ];
        let wrapped = wrap(&[line], 10, true);
        assert_eq!(texts(&wrapped), ["plain bold", "words"]);
        assert_eq!(wrapped[0][1].style, bold);
        assert_eq!(wrapped[1][0].style, bold);
    }

    #[test]
    fn separators_and_rules() {
        let label = model::Label {
            lines: vec![
                TextLine::Spans(vec![
                    model::TextSpan {
                        text: "Key".into(),
                        style: model::SpanStyle::default(),
                        kind: model::SpanKind::Text,
                    },
                    model::TextSpan {
                        text: " │ ".into(),
                        style: model::SpanStyle::default(),
                        kind: model::SpanKind::CellSeparator,
                    },
                    model::TextSpan {
                        text: "Value".into(),
                        style: model::SpanStyle::default(),
                        kind: model::SpanKind::Text,
                    },
                ]),
                TextLine::Rule,
            ],
            align: model::Align::Center,
            vertical_align: model::VerticalAlign::Middle,
            wrap: false,
        };
        let lines = scene_lines(&label);
        assert_eq!(texts(&lines), ["Key | Value", ""]);
        assert_eq!(lines[0][1].kind, SpanKind::Separator);
        assert_eq!(lines[1][0].kind, SpanKind::Rule);
        assert_eq!(measure(&lines), (11, 5));
        assert_eq!(texts(&wrap(&lines, 6, true)), ["Key |", "Value", ""]);
        let lines = [text_line("abcdefg hi")];
        assert_eq!(texts(&wrap(&lines, 3, false)), ["abcdefg", "hi"]);
    }
}
