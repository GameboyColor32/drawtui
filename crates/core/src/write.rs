//! The text and ANSI writers: a [`Grid`] as a string.

use std::fmt::Write as _;

use crate::{Color, Grid, GridCell, Modifiers};

/// How many colours the ANSI writer may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum ColorDepth {
    /// No colour: bold, italic, underline and strikethrough only, as
    /// `NO_COLOR` asks.
    None,
    /// The 16 standard colours.
    Ansi16,
    /// The 256-colour palette.
    Ansi256,
    /// 24-bit colour.
    #[default]
    TrueColor,
}

/// The grid as plain text: one line per row, with no escape sequences and
/// no trailing spaces.
#[must_use]
pub fn write_text(grid: &Grid) -> String {
    let mut out = String::new();
    for row in rows(grid) {
        let start = out.len();
        for cell in row {
            out.push_str(&cell.symbol);
        }
        let trimmed = out[start..].trim_end_matches(' ').len();
        out.truncate(start + trimmed);
        out.push('\n');
    }
    out
}

/// The grid as text with ANSI SGR escape sequences for colours and
/// modifiers, reduced to `depth`. Each line ends with its styles reset, so a
/// background never bleeds past the drawing.
#[must_use]
pub fn write_ansi(grid: &Grid, depth: ColorDepth) -> String {
    let mut out = String::new();
    let plain = Style::default();
    for row in rows(grid) {
        // Trailing cells that show nothing are left out, as in write_text.
        let end = row
            .iter()
            .rposition(|cell| {
                cell.symbol != " " || cell.bg != Color::Default || !cell.modifiers.is_empty()
            })
            .map_or(0, |i| i + 1);
        let mut current = plain;
        for cell in &row[..end] {
            let mut style = Style::of(cell, depth);
            if cell.symbol == " " {
                style = style.blank(current);
            }
            if style != current {
                style.write_sgr(&mut out, depth);
                current = style;
            }
            out.push_str(&cell.symbol);
        }
        if current != plain {
            out.push_str("\x1b[0m");
        }
        out.push('\n');
    }
    out
}

fn rows(grid: &Grid) -> impl Iterator<Item = &[GridCell]> {
    grid.cells
        .chunks(usize::from(grid.width).max(1))
        .take(usize::from(grid.height))
}

/// What a cell's SGR sequence sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Style {
    fg: Color,
    bg: Color,
    modifiers: Modifiers,
}

impl Style {
    fn of(cell: &GridCell, depth: ColorDepth) -> Self {
        let (fg, bg) = if depth == ColorDepth::None {
            (Color::Default, Color::Default)
        } else {
            (cell.fg, cell.bg)
        };
        Self {
            fg,
            bg,
            modifiers: cell.modifiers,
        }
    }

    /// The style for a space when `current` is active: a space shows no
    /// foreground colour, bold or italic, so it keeps the current ones
    /// rather than switching style between two words.
    fn blank(self, current: Self) -> Self {
        let invisible = Modifiers::BOLD.union(Modifiers::ITALIC);
        Self {
            fg: current.fg,
            bg: self.bg,
            modifiers: self.modifiers.difference(invisible).union(
                current
                    .modifiers
                    .difference(Modifiers::UNDERLINE.union(Modifiers::STRIKETHROUGH)),
            ),
        }
    }

    /// Resets, then sets every attribute, so no state carries over.
    fn write_sgr(self, out: &mut String, depth: ColorDepth) {
        out.push_str("\x1b[0");
        for (modifier, code) in [
            (Modifiers::BOLD, "1"),
            (Modifiers::ITALIC, "3"),
            (Modifiers::UNDERLINE, "4"),
            (Modifiers::STRIKETHROUGH, "9"),
        ] {
            if self.modifiers.contains(modifier) {
                out.push(';');
                out.push_str(code);
            }
        }
        color_code(out, self.fg, depth, false);
        color_code(out, self.bg, depth, true);
        out.push('m');
    }
}

/// Appends `;` and the SGR parameters for `color`, if it is not the default.
fn color_code(out: &mut String, color: Color, depth: ColorDepth, background: bool) {
    let (r, g, b) = match color {
        Color::Rgb(r, g, b) => (r, g, b),
        // A Grid from raster never holds Adaptive; one built by hand shows its
        // dark colour, the default theme's.
        Color::Adaptive { dark, .. } => dark,
        _ => return,
    };
    // Writing to a String cannot fail.
    let _ = match depth {
        ColorDepth::None => Ok(()),
        ColorDepth::TrueColor => {
            write!(out, ";{};2;{r};{g};{b}", if background { 48 } else { 38 })
        }
        ColorDepth::Ansi256 => write!(
            out,
            ";{};5;{}",
            if background { 48 } else { 38 },
            to_256(r, g, b)
        ),
        ColorDepth::Ansi16 => {
            let n = to_16(r, g, b);
            let code = match (n < 8, background) {
                (true, false) => 30 + n,
                (false, false) => 90 + n - 8,
                (true, true) => 40 + n,
                (false, true) => 100 + n - 8,
            };
            write!(out, ";{code}")
        }
    };
}

fn distance(a: (u8, u8, u8), b: (u8, u8, u8)) -> u32 {
    let d = |x: u8, y: u8| u32::from(x.abs_diff(y)).pow(2);
    d(a.0, b.0) + d(a.1, b.1) + d(a.2, b.2)
}

/// The nearest colour of the xterm 256-colour palette's 6×6×6 cube and grey
/// ramp. The first 16 are left out: terminals change them.
fn to_256(r: u8, g: u8, b: u8) -> u8 {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let level = |c: u8| -> u8 {
        let mut best = 0;
        for (i, &l) in LEVELS.iter().enumerate() {
            if c.abs_diff(l) < c.abs_diff(LEVELS[best]) {
                best = i;
            }
        }
        // At most 5.
        u8::try_from(best).unwrap_or(5)
    };
    let (ri, gi, bi) = (level(r), level(g), level(b));
    let cube = (
        LEVELS[usize::from(ri)],
        LEVELS[usize::from(gi)],
        LEVELS[usize::from(bi)],
    );
    let average = (u16::from(r) + u16::from(g) + u16::from(b)) / 3;
    // Greys are 8, 18, ..., 238.
    let step = u8::try_from((average.saturating_sub(3) / 10).min(23)).unwrap_or(23);
    let grey = 8 + 10 * step;
    if distance((r, g, b), (grey, grey, grey)) < distance((r, g, b), cube) {
        232 + step
    } else {
        16 + 36 * ri + 6 * gi + bi
    }
}

/// The nearest of the 16 standard colours, with xterm's default values.
fn to_16(r: u8, g: u8, b: u8) -> u8 {
    const PALETTE: [(u8, u8, u8); 16] = [
        (0, 0, 0),
        (205, 0, 0),
        (0, 205, 0),
        (205, 205, 0),
        (0, 0, 238),
        (205, 0, 205),
        (0, 205, 205),
        (229, 229, 229),
        (127, 127, 127),
        (255, 0, 0),
        (0, 255, 0),
        (255, 255, 0),
        (92, 92, 255),
        (255, 0, 255),
        (0, 255, 255),
        (255, 255, 255),
    ];
    let mut best = 0;
    for (i, &colour) in PALETTE.iter().enumerate() {
        if distance((r, g, b), colour) < distance((r, g, b), PALETTE[best]) {
            best = i;
        }
    }
    u8::try_from(best).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(rows: &[&str]) -> Grid {
        let width = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0);
        let mut grid = Grid::new(
            u16::try_from(width).unwrap(),
            u16::try_from(rows.len()).unwrap(),
        );
        for (y, row) in rows.iter().enumerate() {
            for (x, c) in row.chars().enumerate() {
                let cell = grid
                    .get_mut(u16::try_from(x).unwrap(), u16::try_from(y).unwrap())
                    .unwrap();
                cell.symbol = c.to_string();
            }
        }
        grid
    }

    #[test]
    fn text_trims_trailing_spaces_and_skips_wide_halves() {
        let mut g = grid(&["ab  ", "    ", "日 x"]);
        g.get_mut(1, 2).unwrap().symbol = String::new();
        assert_eq!(write_text(&g), "ab\n\n日x\n");
    }

    #[test]
    fn ansi_sets_styles_only_where_they_change() {
        let mut g = grid(&["abc "]);
        for x in 0..2 {
            let cell = g.get_mut(x, 0).unwrap();
            cell.fg = Color::Rgb(255, 0, 0);
            cell.modifiers = Modifiers::BOLD;
        }
        assert_eq!(
            write_ansi(&g, ColorDepth::TrueColor),
            "\x1b[0;1;38;2;255;0;0mab\x1b[0mc\n"
        );
        assert_eq!(
            write_ansi(&g, ColorDepth::Ansi256),
            "\x1b[0;1;38;5;196mab\x1b[0mc\n"
        );
        assert_eq!(
            write_ansi(&g, ColorDepth::Ansi16),
            "\x1b[0;1;91mab\x1b[0mc\n"
        );
        assert_eq!(write_ansi(&g, ColorDepth::None), "\x1b[0;1mab\x1b[0mc\n");
    }

    #[test]
    fn spaces_between_words_keep_the_style() {
        let mut g = grid(&["a b"]);
        for x in 0..3 {
            let cell = g.get_mut(x, 0).unwrap();
            cell.fg = Color::Rgb(255, 0, 0);
            cell.bg = Color::Rgb(0, 0, 255);
            cell.modifiers = Modifiers::BOLD;
        }
        g.get_mut(1, 0).unwrap().fg = Color::Default;
        assert_eq!(
            write_ansi(&g, ColorDepth::TrueColor),
            "\x1b[0;1;38;2;255;0;0;48;2;0;0;255ma b\x1b[0m\n"
        );
    }

    #[test]
    fn ansi_keeps_trailing_backgrounds() {
        let mut g = grid(&["a  "]);
        g.get_mut(1, 0).unwrap().bg = Color::Rgb(0, 0, 255);
        assert_eq!(
            write_ansi(&g, ColorDepth::TrueColor),
            "a\x1b[0;48;2;0;0;255m \x1b[0m\n"
        );
        assert_eq!(write_ansi(&g, ColorDepth::Ansi16), "a\x1b[0;44m \x1b[0m\n");
    }

    #[test]
    fn palette_reduction() {
        assert_eq!(to_256(255, 0, 0), 196);
        assert_eq!(to_256(0, 0, 0), 16);
        assert_eq!(to_256(255, 255, 255), 231);
        assert_eq!(to_256(128, 128, 128), 244);
        assert_eq!(to_256(0xda, 0xe8, 0xfc), 189);
        assert_eq!(to_16(0, 0, 0), 0);
        assert_eq!(to_16(250, 10, 10), 9);
        assert_eq!(to_16(0xda, 0xe8, 0xfc), 7);
        assert_eq!(to_16(0x1d, 0x29, 0x3b), 0);
    }
}
