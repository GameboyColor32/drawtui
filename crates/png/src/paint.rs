//! Painting a Grid into pixels, one row of cells at a time.

use std::collections::HashMap;

use drawtui_core::{Color, Grid, Modifiers};

use crate::PngOptions;
use crate::font::Face;
use crate::mask::Mask;
use crate::shapes::{self, Geometry};

/// What decides a cell's mask, besides its symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Look {
    bold: bool,
    italic: bool,
    underline: bool,
    strikethrough: bool,
    /// The glyph spans this cell and the next.
    wide: bool,
}

/// Paints Grid cells, keeping each mask it draws for the next cell that
/// shows the same thing.
pub(crate) struct Painter {
    face: Face,
    geometry: Geometry,
    cell_width: usize,
    cell_height: usize,
    foreground: (u8, u8, u8),
    background: (u8, u8, u8),
    /// Whether the default background is dark, which picks a version of an
    /// adaptive colour.
    dark: bool,
    masks: HashMap<String, Vec<(Look, Mask)>>,
}

impl Painter {
    pub(crate) fn new(opts: &PngOptions) -> Self {
        let (r, g, b) = opts.background;
        let brightness = 299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b);
        Self {
            face: Face::new(opts.cell_width, opts.cell_height),
            geometry: Geometry::new(opts.cell_width, opts.cell_height),
            cell_width: usize::from(opts.cell_width),
            cell_height: usize::from(opts.cell_height),
            foreground: opts.foreground,
            background: opts.background,
            dark: brightness <= 128_000,
            masks: HashMap::new(),
        }
    }

    /// Paints row `y` of `grid` into `strip`: `cell_height` rows of RGB
    /// pixels, `columns` cells wide. Cells the Grid lacks show the default
    /// background.
    pub(crate) fn paint_row(&mut self, grid: &Grid, y: u16, columns: u16, strip: &mut [u8]) {
        let stride = usize::from(columns) * self.cell_width * 3;
        // Every background first, so a wide glyph's second cell does not
        // paint over it.
        for x in 0..columns {
            let bg = grid
                .get(x, y)
                .map_or(self.background, |cell| self.rgb(cell.bg, false));
            for row in strip.chunks_exact_mut(stride) {
                let start = usize::from(x) * self.cell_width * 3;
                let (pixels, _) = row[start..start + self.cell_width * 3].as_chunks_mut::<3>();
                pixels.fill([bg.0, bg.1, bg.2]);
            }
        }
        for x in 0..columns {
            let Some(cell) = grid.get(x, y) else { continue };
            let look = Look {
                bold: cell.modifiers.contains(Modifiers::BOLD),
                italic: cell.modifiers.contains(Modifiers::ITALIC),
                underline: cell.modifiers.contains(Modifiers::UNDERLINE),
                strikethrough: cell.modifiers.contains(Modifiers::STRIKETHROUGH),
                wide: x + 1 < columns
                    && grid
                        .get(x + 1, y)
                        .is_some_and(|next| next.symbol.is_empty()),
            };
            let blank = cell.symbol.is_empty() || cell.symbol == " ";
            if blank && !look.underline && !look.strikethrough {
                continue;
            }
            let fg = self.rgb(cell.fg, true);
            let left = usize::from(x) * self.cell_width;
            let mask = self.mask(&cell.symbol, look);
            for (py, row) in strip.chunks_exact_mut(stride).enumerate() {
                let coverage = &mask.alpha[py * mask.width..(py + 1) * mask.width];
                let (pixels, _) = row[left * 3..].as_chunks_mut::<3>();
                for (pixel, &alpha) in pixels.iter_mut().zip(coverage) {
                    if alpha > 0 {
                        pixel[0] = blend(pixel[0], fg.0, alpha);
                        pixel[1] = blend(pixel[1], fg.1, alpha);
                        pixel[2] = blend(pixel[2], fg.2, alpha);
                    }
                }
            }
        }
    }

    /// The mask for `symbol` drawn as `look` says, drawn once and kept.
    fn mask(&mut self, symbol: &str, look: Look) -> &Mask {
        let found = self
            .masks
            .get(symbol)
            .and_then(|drawn| drawn.iter().position(|(l, _)| *l == look));
        let index = match found {
            Some(index) => index,
            None => {
                let mask = self.draw(symbol, look);
                let drawn = self.masks.entry(symbol.to_owned()).or_default();
                drawn.push((look, mask));
                drawn.len() - 1
            }
        };
        &self.masks[symbol][index].1
    }

    /// Draws one cell's glyph and its lines: a shape, a glyph of the font
    /// with any combining marks after it, or a hollow box for a character
    /// that is neither.
    fn draw(&self, symbol: &str, look: Look) -> Mask {
        let width = self.cell_width * if look.wide { 2 } else { 1 };
        let mut mask = Mask::new(width, self.cell_height);
        let mut chars = symbol.chars();
        if let Some(first) = chars.next().filter(|&c| c != ' ') {
            if shapes::draw(&mut mask, first, &self.geometry) {
                // Shapes ignore bold and italic, so lines keep their weight.
            } else if self.face.has(first) {
                // A glyph of the font in a wide cell sits in its middle.
                let x = if look.wide {
                    to_f32(self.cell_width) / 2.0
                } else {
                    0.0
                };
                self.face.draw(&mut mask, first, x, look.italic);
                for mark in chars.filter(|&c| is_combining(c)) {
                    self.face.draw(&mut mask, mark, x, look.italic);
                }
                if look.bold {
                    mask.embolden((self.cell_width / 10).max(1));
                }
            } else {
                shapes::missing(
                    &mut mask,
                    self.face.cap_top,
                    self.face.baseline - 1,
                    &self.geometry,
                );
            }
        }
        let width = i32::try_from(width).unwrap_or(i32::MAX);
        for (on, (top, thickness)) in [
            (look.underline, self.face.underline),
            (look.strikethrough, self.face.strikeout),
        ] {
            if on {
                mask.fill(0, top, width, top + thickness);
            }
        }
        mask
    }

    /// The colour to paint, with `Default` as the image's foreground or
    /// background.
    fn rgb(&self, color: Color, foreground: bool) -> (u8, u8, u8) {
        match color {
            Color::Rgb(r, g, b) => (r, g, b),
            // A Grid from raster never holds one, but a hand-made one may.
            Color::Adaptive { light, dark } => {
                if self.dark {
                    dark
                } else {
                    light
                }
            }
            _ if foreground => self.foreground,
            _ => self.background,
        }
    }
}

/// `fg` over `bg`, `alpha` of 255 opaque.
fn blend(bg: u8, fg: u8, alpha: u8) -> u8 {
    let (bg, fg, alpha) = (u32::from(bg), u32::from(fg), u32::from(alpha));
    let mixed = (bg * (255 - alpha) + fg * alpha + 127) / 255;
    // A weighted mean of two bytes is a byte.
    mixed as u8
}

/// Whether `c` is a combining mark, drawn over the character before it.
fn is_combining(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F
    )
}

/// A cell size in pixels as `f32`, exactly.
fn to_f32(value: usize) -> f32 {
    // Cell sizes are at most MAX_CELL, far below 2^24.
    value as f32
}

#[cfg(test)]
mod tests {
    use drawtui_core::GridCell;

    use super::*;

    fn painted(grid: &Grid, opts: &PngOptions) -> Vec<u8> {
        let mut painter = Painter::new(opts);
        let row_bytes = usize::from(grid.width) * usize::from(opts.cell_width) * 3;
        let mut strip = vec![0; row_bytes * usize::from(opts.cell_height)];
        painter.paint_row(grid, 0, grid.width, &mut strip);
        strip
    }

    fn cell(symbol: &str) -> GridCell {
        let mut cell = GridCell::default();
        cell.symbol = symbol.into();
        cell
    }

    fn pixel(strip: &[u8], width: usize, x: usize, y: usize) -> (u8, u8, u8) {
        let i = (y * width + x) * 3;
        (strip[i], strip[i + 1], strip[i + 2])
    }

    #[test]
    fn blend_is_exact_at_the_ends() {
        assert_eq!(blend(10, 200, 0), 10);
        assert_eq!(blend(10, 200, 255), 200);
        assert_eq!(blend(0, 255, 128), 128);
    }

    #[test]
    fn default_colours_come_from_the_options() {
        let opts = PngOptions::default().with_colors((1, 2, 3), (4, 5, 6));
        let mut grid = Grid::new(2, 1);
        grid.cells[0] = cell("█");
        grid.cells[1].bg = Color::Rgb(7, 8, 9);
        let strip = painted(&grid, &opts);
        assert_eq!(pixel(&strip, 20, 3, 10), (1, 2, 3));
        assert_eq!(pixel(&strip, 20, 13, 10), (7, 8, 9));
        let blank = painted(&Grid::new(1, 1), &opts);
        assert_eq!(pixel(&blank, 10, 0, 0), (4, 5, 6));
    }

    #[test]
    fn adaptive_colours_follow_the_background() {
        let mut grid = Grid::new(1, 1);
        grid.cells[0].bg = Color::Adaptive {
            light: (250, 250, 250),
            dark: (5, 5, 5),
        };
        let dark = painted(&grid, &PngOptions::default());
        assert_eq!(pixel(&dark, 10, 0, 0), (5, 5, 5));
        let light = painted(&grid, &PngOptions::for_theme(drawtui_core::Theme::Light));
        assert_eq!(pixel(&light, 10, 0, 0), (250, 250, 250));
    }

    #[test]
    fn wide_glyphs_span_two_cells() {
        let mut grid = Grid::new(3, 1);
        grid.cells[0] = cell("漢");
        grid.cells[1] = cell("");
        grid.cells[2] = cell("x");
        let opts = PngOptions::default();
        let strip = painted(&grid, &opts);
        let fg = opts.foreground;
        // A hollow box across both cells, since the font has no CJK.
        assert_eq!(pixel(&strip, 30, 1, 4), fg);
        assert_eq!(pixel(&strip, 30, 18, 4), fg);
        assert_eq!(pixel(&strip, 30, 10, 10), opts.background);
    }

    #[test]
    fn underline_and_strikethrough_cross_spaces() {
        let mut grid = Grid::new(1, 1);
        grid.cells[0].modifiers = Modifiers::UNDERLINE | Modifiers::STRIKETHROUGH;
        let opts = PngOptions::default();
        let strip = painted(&grid, &opts);
        for x in 0..10 {
            assert_eq!(pixel(&strip, 10, x, 17), opts.foreground);
            assert_eq!(pixel(&strip, 10, x, 12), opts.foreground);
            assert_eq!(pixel(&strip, 10, x, 14), opts.background);
        }
    }

    #[test]
    fn bold_adds_ink() {
        let ink = |modifiers: Modifiers| {
            let mut grid = Grid::new(1, 1);
            grid.cells[0] = cell("l");
            grid.cells[0].modifiers = modifiers;
            painted(&grid, &PngOptions::default())
                .chunks(3)
                .filter(|p| p[0] > 128)
                .count()
        };
        assert!(ink(Modifiers::BOLD) > ink(Modifiers::NONE));
    }

    #[test]
    fn combining_marks_draw_over_their_letter() {
        // Ink above the lowercase letters, in rows 3 to 6.
        let accent = |symbol: &str| {
            let mut grid = Grid::new(1, 1);
            grid.cells[0] = cell(symbol);
            painted(&grid, &PngOptions::default())[3 * 30..7 * 30]
                .chunks(3)
                .filter(|p| p[0] > 128)
                .count()
        };
        assert_eq!(accent("e"), 0);
        assert!(accent("e\u{301}") > 0);
        assert!(accent("é") > 0);
    }
}
