//! The bundled font, and text glyphs drawn from its outlines.
//!
//! `fonts/DroidSansMono.ttf` is a verbatim copy of Droid Sans Mono from the
//! Android Open Source Project, `platform/frameworks/base`,
//! `data/fonts/DroidSansMono.ttf` at commit `82ef167` (2015-06-14), SHA-256
//! `db19a1fdaba41cc4a2fec0330e5c15e71c6dd68a3ef074f4f28268828b45c862`. It is
//! Copyright The Android Open Source Project and licensed under the Apache
//! License 2.0; `fonts/NOTICE` is that directory's notice, with the licence
//! text. The font has one weight and no italic, so bold and italic are made
//! from the regular outlines.

use ab_glyph::{Font as _, FontRef, OutlineCurve, Point, point};
use ab_glyph_rasterizer::Rasterizer;

use crate::mask::Mask;

const DATA: &[u8] = include_bytes!("../fonts/DroidSansMono.ttf");

// From the font's `post` and `OS/2` tables, in font units, which ab_glyph
// does not expose. Positions are the top of the stroke, above the baseline.
const UNDERLINE_POSITION: f32 = -154.0;
const UNDERLINE_THICKNESS: f32 = 102.0;
const STRIKEOUT_POSITION: f32 = 498.0;
const STRIKEOUT_SIZE: f32 = 102.0;
const X_HEIGHT: f32 = 1098.0;
const CAP_HEIGHT: f32 = 1462.0;

/// How far a faux italic leans: pixels right per pixel up, about 11°.
const SLANT: f32 = 0.2;

/// The font, scaled to fit one cell.
pub(crate) struct Face {
    font: FontRef<'static>,
    /// Pixels per font unit.
    scale: f32,
    /// Where a glyph's advance starts in its cell, in pixels.
    left: f32,
    /// The baseline, in whole pixels from the top of the cell.
    pub(crate) baseline: i32,
    /// The top of capital letters, from the top of the cell.
    pub(crate) cap_top: i32,
    /// The underline's top row and thickness.
    pub(crate) underline: (i32, i32),
    /// The strikethrough's top row and thickness.
    pub(crate) strikeout: (i32, i32),
}

impl Face {
    /// The font scaled so a glyph's advance and the line's height fit a
    /// `width` by `height` cell, centred in it.
    pub(crate) fn new(width: u16, height: u16) -> Self {
        // The bytes are compiled in, and a test parses them.
        let font = FontRef::try_from_slice(DATA).expect("the bundled font parses");
        let advance = font.h_advance_unscaled(font.glyph_id('0'));
        let ascent = font.ascent_unscaled();
        let line = ascent - font.descent_unscaled();
        let (width, height) = (f32::from(width), f32::from(height));
        let scale = (width / advance).min(height / line);
        let top = (height - line * scale) / 2.0;
        let baseline = round(top + ascent * scale);
        let thickness = |size: f32| round(size * scale).max(1);
        let underline = (
            (baseline - round(UNDERLINE_POSITION * scale)).min(round(height) - 1),
            thickness(UNDERLINE_THICKNESS),
        );
        let strikeout = (
            baseline - round(STRIKEOUT_POSITION * scale),
            thickness(STRIKEOUT_SIZE),
        );
        Self {
            font,
            scale,
            left: (width - advance * scale) / 2.0,
            baseline,
            cap_top: baseline - round(CAP_HEIGHT * scale),
            underline,
            strikeout,
        }
    }

    /// Whether the font has a glyph for `c`.
    pub(crate) fn has(&self, c: char) -> bool {
        self.font.glyph_id(c).0 != 0
    }

    /// Draws `c` into `mask`, its advance starting `x` pixels from the left,
    /// leaning if `italic`. Does nothing if the font has no such glyph.
    pub(crate) fn draw(&self, mask: &mut Mask, c: char, x: f32, italic: bool) {
        let id = self.font.glyph_id(c);
        if id.0 == 0 {
            return;
        }
        // A glyph with no outline, such as a space, draws nothing.
        let Some(outline) = self.font.outline(id) else {
            return;
        };
        let baseline = f32_from(self.baseline);
        // Lean around the middle of the lowercase letters, so a slanted
        // glyph stays centred in its cell.
        let pivot = X_HEIGHT * self.scale / 2.0;
        let place = |p: Point| {
            let up = p.y * self.scale;
            let lean = if italic { (up - pivot) * SLANT } else { 0.0 };
            point(x + self.left + p.x * self.scale + lean, baseline - up)
        };

        // Draw into a buffer that holds the whole glyph, then copy what
        // lands in the mask: the rasterizer must not be drawn past its edges.
        let b = outline.bounds;
        let corners = [
            place(b.min),
            place(point(b.max.x, b.min.y)),
            place(point(b.min.x, b.max.y)),
            place(b.max),
        ];
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for c in corners {
            x0 = x0.min(c.x);
            y0 = y0.min(c.y);
            x1 = x1.max(c.x);
            y1 = y1.max(c.y);
        }
        let (x0, y0) = (x0.floor(), y0.floor());
        let (w, h) = (to_usize(x1.ceil() - x0), to_usize(y1.ceil() - y0));
        if w == 0 || h == 0 {
            return;
        }
        let origin = point(x0, y0);
        let at = |p: &Point| place(*p) - origin;
        let mut raster = Rasterizer::new(w, h);
        for curve in &outline.curves {
            match curve {
                OutlineCurve::Line(a, b) => raster.draw_line(at(a), at(b)),
                OutlineCurve::Quad(a, b, c) => raster.draw_quad(at(a), at(b), at(c)),
                OutlineCurve::Cubic(a, b, c, d) => raster.draw_cubic(at(a), at(b), at(c), at(d)),
            }
        }
        let (left, top) = (round(x0), round(y0));
        raster.for_each_pixel_2d(|px, py, coverage| {
            let alpha = (coverage.min(1.0) * 255.0).round();
            // Clamped to 0..=255, so the cast is exact.
            let alpha = alpha as u8;
            let (px, py) = (i32::try_from(px), i32::try_from(py));
            if let (Ok(px), Ok(py)) = (px, py) {
                mask.add(left + px, top + py, alpha);
            }
        });
    }
}

/// `value` rounded to whole pixels. Cells are at most a few hundred pixels,
/// far inside `i32`.
fn round(value: f32) -> i32 {
    value.round() as i32
}

/// A small pixel count as `f32`, exactly.
fn f32_from(value: i32) -> f32 {
    value as f32
}

/// A non-negative pixel count as `usize`; negative counts are 0.
fn to_usize(value: f32) -> usize {
    value.max(0.0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_font_is_monospaced_with_the_expected_metrics() {
        let font = FontRef::try_from_slice(DATA).expect("parses");
        assert_eq!(font.units_per_em(), Some(2048.0));
        assert_eq!(font.ascent_unscaled(), 1900.0);
        assert_eq!(font.descent_unscaled(), -500.0);
        for c in (' '..='~').chain(['é', 'ß', 'Ж', 'λ', '€', '…', '•']) {
            let id = font.glyph_id(c);
            assert_ne!(id.0, 0, "{c:?} has a glyph");
            assert_eq!(font.h_advance_unscaled(id), 1229.0, "{c:?}");
        }
    }

    #[test]
    fn the_default_cell_fits_the_line() {
        let face = Face::new(10, 20);
        // 10 / 1229 pixels per unit puts the baseline 15.7 pixels down.
        assert_eq!(face.baseline, 16);
        assert_eq!(face.underline, (17, 1));
        assert_eq!(face.strikeout, (12, 1));
        assert_eq!(face.cap_top, 4);
    }

    #[test]
    fn glyphs_land_inside_their_cell() {
        let face = Face::new(10, 20);
        let mut mask = Mask::new(10, 20);
        face.draw(&mut mask, 'H', 0.0, false);
        // H stands on the baseline and reaches the cap height.
        let row_has_ink = |y: usize| (0..10).any(|x| mask.get(x, y) > 128);
        assert!(row_has_ink(15));
        assert!(!row_has_ink(16));
        assert!(row_has_ink(5));
        assert!(!row_has_ink(3));
        // Its two stems, and space on either side.
        assert!(mask.get(0, 10) < 64);
        assert!(mask.get(9, 10) < 64);
    }

    #[test]
    fn italic_leans_right() {
        let face = Face::new(10, 20);
        let ink_x = |italic: bool, y: usize| {
            let mut mask = Mask::new(10, 20);
            face.draw(&mut mask, 'l', 0.0, italic);
            (0..10).filter(|&x| mask.get(x, y) > 128).min()
        };
        assert!(ink_x(true, 4) > ink_x(false, 4));
        assert!(ink_x(true, 15) < ink_x(false, 15));
    }

    #[test]
    fn missing_glyphs_draw_nothing() {
        let face = Face::new(10, 20);
        assert!(!face.has('漢'));
        assert!(!face.has('─'));
        let mut mask = Mask::new(10, 20);
        face.draw(&mut mask, '漢', 0.0, false);
        face.draw(&mut mask, ' ', 0.0, false);
        assert!(mask.alpha.iter().all(|&a| a == 0));
    }
}
