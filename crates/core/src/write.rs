//! The text and ANSI writers: a [`Grid`] as a string.

use std::fmt::Write as _;

use crate::{Color, Grid, GridCell, Modifiers};

/// How many colours the ANSI writer may use.
///
/// # Examples
///
/// ```
/// use drawtui_core::{AnsiColor, Color, ColorDepth};
///
/// let red = Color::Rgb(255, 0, 0);
/// assert_eq!(ColorDepth::TrueColor.reduce(red), AnsiColor::Rgb(255, 0, 0));
/// assert_eq!(ColorDepth::Ansi256.reduce(red), AnsiColor::Indexed(196));
/// assert_eq!(ColorDepth::Ansi16.reduce(red), AnsiColor::Standard(9));
/// assert_eq!(ColorDepth::None.reduce(red), AnsiColor::Default);
/// ```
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

impl ColorDepth {
    /// `color` as a terminal of this depth shows it: unchanged in
    /// [`TrueColor`](Self::TrueColor), the nearest palette colour in
    /// [`Ansi256`](Self::Ansi256) and [`Ansi16`](Self::Ansi16), and
    /// [`AnsiColor::Default`] in [`None`](Self::None).
    ///
    /// [`write_ansi`] reduces every colour this way, so another writer, such
    /// as a widget, that uses it shows the same colours. An
    /// [`Adaptive`](Color::Adaptive) colour gives its dark version, the
    /// default theme's; a Grid from [`raster`](crate::raster) never holds one.
    #[must_use]
    pub fn reduce(self, color: Color) -> AnsiColor {
        let (r, g, b) = match color {
            Color::Rgb(r, g, b) => (r, g, b),
            Color::Adaptive { dark, .. } => dark,
            _ => return AnsiColor::Default,
        };
        match self {
            Self::None => AnsiColor::Default,
            Self::Ansi16 => AnsiColor::Standard(to_16(r, g, b)),
            Self::Ansi256 => AnsiColor::Indexed(to_256(r, g, b)),
            Self::TrueColor => AnsiColor::Rgb(r, g, b),
        }
    }
}

/// A colour as a terminal shows it, from [`ColorDepth::reduce`].
///
/// # Examples
///
/// A writer of its own turns each variant into a terminal's colour code:
///
/// ```
/// use drawtui_core::{AnsiColor, Color, ColorDepth};
///
/// fn foreground(color: AnsiColor) -> String {
///     match color {
///         AnsiColor::Standard(n) if n < 8 => format!("\x1b[{}m", 30 + n),
///         AnsiColor::Standard(n) => format!("\x1b[{}m", 90 + n - 8),
///         AnsiColor::Indexed(n) => format!("\x1b[38;5;{n}m"),
///         AnsiColor::Rgb(r, g, b) => format!("\x1b[38;2;{r};{g};{b}m"),
///         _ => "\x1b[39m".to_owned(), // the terminal's own colour
///     }
/// }
/// let red = ColorDepth::Ansi256.reduce(Color::Rgb(255, 0, 0));
/// assert_eq!(foreground(red), "\x1b[38;5;196m");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AnsiColor {
    /// The terminal's own foreground or background.
    Default,
    /// One of the 16 standard colours: black, red, green, yellow, blue,
    /// magenta, cyan and white from 0 to 7, then their bright versions from
    /// 8 to 15.
    Standard(u8),
    /// A colour of the 256-colour palette, from 16 to 255. The first 16 are
    /// never picked, because terminals change them.
    Indexed(u8),
    /// A 24-bit colour.
    Rgb(u8, u8, u8),
}

/// The grid as plain text: one line per row, with no escape sequences and
/// no trailing spaces.
///
/// # Examples
///
/// ```
/// use drawtui_core::{Grid, write_text};
///
/// let mut grid = Grid::new(4, 2);
/// for (x, symbol) in [(0, "h"), (1, "i")] {
///     grid.get_mut(x, 0).expect("inside the grid").symbol = symbol.into();
/// }
/// assert_eq!(write_text(&grid), "hi\n\n");
/// ```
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
///
/// # Examples
///
/// ```
/// use drawtui_core::{Color, ColorDepth, Grid, Modifiers, write_ansi};
///
/// let mut grid = Grid::new(1, 1);
/// let cell = grid.get_mut(0, 0).expect("inside the grid");
/// cell.symbol = "X".into();
/// cell.fg = Color::Rgb(255, 0, 0);
/// cell.modifiers = Modifiers::BOLD;
/// assert_eq!(write_ansi(&grid, ColorDepth::TrueColor), "\x1b[0;1;38;2;255;0;0mX\x1b[0m\n");
/// assert_eq!(write_ansi(&grid, ColorDepth::Ansi16), "\x1b[0;1;91mX\x1b[0m\n");
/// // With no colours, the modifiers stay.
/// assert_eq!(write_ansi(&grid, ColorDepth::None), "\x1b[0;1mX\x1b[0m\n");
/// ```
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
    // 30 to 37 set a standard foreground, 38 an extended one; backgrounds
    // are the same plus 10, and bright standard colours plus 60.
    let base: u8 = if background { 40 } else { 30 };
    // Writing to a String cannot fail.
    let _ = match depth.reduce(color) {
        AnsiColor::Rgb(r, g, b) => write!(out, ";{};2;{r};{g};{b}", base + 8),
        AnsiColor::Indexed(n) => write!(out, ";{};5;{n}", base + 8),
        AnsiColor::Standard(n) if n < 8 => write!(out, ";{}", base + n),
        AnsiColor::Standard(n) => write!(out, ";{}", base + 60 + (n - 8)),
        AnsiColor::Default => Ok(()),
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
    fn reduce_follows_the_depth() {
        let red = Color::Rgb(250, 10, 10);
        assert_eq!(
            ColorDepth::TrueColor.reduce(red),
            AnsiColor::Rgb(250, 10, 10)
        );
        assert_eq!(ColorDepth::Ansi256.reduce(red), AnsiColor::Indexed(196));
        assert_eq!(ColorDepth::Ansi16.reduce(red), AnsiColor::Standard(9));
        assert_eq!(ColorDepth::None.reduce(red), AnsiColor::Default);
        assert_eq!(
            ColorDepth::TrueColor.reduce(Color::Default),
            AnsiColor::Default
        );
        let adaptive = Color::Adaptive {
            light: (1, 2, 3),
            dark: (4, 5, 6),
        };
        assert_eq!(
            ColorDepth::TrueColor.reduce(adaptive),
            AnsiColor::Rgb(4, 5, 6)
        );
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
