//! The Grid: one glyph, colour pair and owner per cell.

use std::ops::{BitOr, BitOrAssign};

use crate::Color;

/// A rasterised page, row by row.
///
/// Exporters that only need what each cell shows read this: the text and
/// ANSI writers, PNG, and the widget's painting.
///
/// # Examples
///
/// ```
/// use drawtui_core::Grid;
///
/// let mut grid = Grid::new(3, 2);
/// grid.get_mut(2, 1).expect("inside the grid").symbol = "x".into();
/// // Row-major: column 2 of row 1 is at index 1 * 3 + 2.
/// assert_eq!(grid.cells[5].symbol, "x");
/// assert!(grid.get(3, 0).is_none());
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Grid {
    /// Columns.
    pub width: u16,
    /// Rows.
    pub height: u16,
    /// `width * height` cells in row-major order: the cell at `x`, `y` is at
    /// index `y * width + x`.
    pub cells: Vec<GridCell>,
}

impl Grid {
    /// A grid of blank cells.
    ///
    /// Allocates `width * height` cells; [`convert`](crate::convert) keeps a
    /// Scene within [`Limits::max_output_cells`](crate::Limits::max_output_cells).
    #[must_use]
    pub fn new(width: u16, height: u16) -> Self {
        let len = usize::from(width) * usize::from(height);
        Self {
            width,
            height,
            cells: vec![GridCell::default(); len],
        }
    }

    /// The cell at column `x`, row `y`, or `None` outside the grid.
    #[must_use]
    pub fn get(&self, x: u16, y: u16) -> Option<&GridCell> {
        self.index(x, y).and_then(|i| self.cells.get(i))
    }

    /// The cell at column `x`, row `y` for writing, or `None` outside the grid.
    #[must_use]
    pub fn get_mut(&mut self, x: u16, y: u16) -> Option<&mut GridCell> {
        self.index(x, y).and_then(|i| self.cells.get_mut(i))
    }

    fn index(&self, x: u16, y: u16) -> Option<usize> {
        (x < self.width && y < self.height)
            .then(|| usize::from(y) * usize::from(self.width) + usize::from(x))
    }
}

/// What one cell shows, and which Scene item painted it.
///
/// # Examples
///
/// The owner leads from a cell back to the diagram element:
///
/// ```
/// use drawtui_core::{Options, RasterOptions, convert, raster};
///
/// let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
///   <mxCell id="api" value="API" vertex="1" parent="1">
///     <mxGeometry width="80" height="40" as="geometry"/>
///   </mxCell>
/// </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let scene = &pages[0].scene;
/// let grid = raster(scene, &RasterOptions::default());
/// let corner = grid.get(0, 0).expect("inside the grid");
/// assert_eq!(corner.symbol, "┌");
/// let owner = corner.owner.expect("the box painted it");
/// assert_eq!(scene.items[owner as usize].id(), "api");
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct GridCell {
    /// One grapheme; `""` on the second half of a wide one. A blank cell
    /// holds a space.
    pub symbol: String,
    /// The glyph colour.
    pub fg: Color,
    /// The cell background.
    pub bg: Color,
    /// Bold, italic, underline and strikethrough.
    pub modifiers: Modifiers,
    /// Index into the Scene's `items` of the item that painted this cell, for
    /// hit-testing (Q15).
    pub owner: Option<u32>,
}

impl Default for GridCell {
    fn default() -> Self {
        Self {
            symbol: " ".to_owned(),
            fg: Color::Default,
            bg: Color::Default,
            modifiers: Modifiers::NONE,
            owner: None,
        }
    }
}

/// A set of text modifiers.
///
/// The bits match draw.io's `fontStyle`: 1 bold, 2 italic, 4 underline,
/// 8 strikethrough.
///
/// # Examples
///
/// ```
/// use drawtui_core::Modifiers;
///
/// let style = Modifiers::BOLD | Modifiers::UNDERLINE;
/// assert!(style.contains(Modifiers::BOLD));
/// assert!(!style.contains(Modifiers::ITALIC));
/// assert_eq!(style.difference(Modifiers::BOLD), Modifiers::UNDERLINE);
/// assert!(Modifiers::default().is_empty());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub struct Modifiers(u8);

impl Modifiers {
    /// No modifier.
    pub const NONE: Self = Self(0);
    /// Bold.
    pub const BOLD: Self = Self(1);
    /// Italic.
    pub const ITALIC: Self = Self(1 << 1);
    /// Underline.
    pub const UNDERLINE: Self = Self(1 << 2);
    /// Strikethrough.
    pub const STRIKETHROUGH: Self = Self(1 << 3);

    /// Whether every modifier in `other` is set.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether no modifier is set.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The modifiers set in either.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The modifiers set in `self` but not in `other`.
    #[must_use]
    pub const fn difference(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// The modifiers of a draw.io `fontStyle` value. Its other bits, such as
    /// 16 for vertical text, are dropped.
    pub(crate) const fn from_font_style(bits: u32) -> Self {
        // Masked to the low four bits, so the cast keeps every one.
        Self((bits & 0b1111) as u8)
    }
}

impl BitOr for Modifiers {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

impl BitOrAssign for Modifiers {
    fn bitor_assign(&mut self, rhs: Self) {
        *self = self.union(rhs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_grid_is_blank() {
        let grid = Grid::new(3, 2);
        assert_eq!(grid.cells.len(), 6);
        assert!(grid.cells.iter().all(|c| *c == GridCell::default()));
        assert_eq!(GridCell::default().symbol, " ");
    }

    #[test]
    fn get_is_row_major_and_bounded() {
        let mut grid = Grid::new(3, 2);
        grid.get_mut(2, 1).expect("in bounds").symbol = "x".into();
        assert_eq!(grid.cells[5].symbol, "x");
        assert_eq!(grid.get(2, 1).map(|c| c.symbol.as_str()), Some("x"));
        assert!(grid.get(3, 0).is_none());
        assert!(grid.get(0, 2).is_none());
    }

    #[test]
    fn empty_grid() {
        let grid = Grid::new(0, 5);
        assert!(grid.cells.is_empty());
        assert!(grid.get(0, 0).is_none());
    }

    #[test]
    fn modifier_bits_match_drawio_font_style() {
        let bits = [
            (Modifiers::BOLD, 1),
            (Modifiers::ITALIC, 2),
            (Modifiers::UNDERLINE, 4),
            (Modifiers::STRIKETHROUGH, 8),
        ];
        for (modifier, bit) in bits {
            assert_eq!(modifier.0, bit);
        }
    }

    #[test]
    fn modifier_set_operations() {
        let mut m = Modifiers::BOLD | Modifiers::UNDERLINE;
        assert!(m.contains(Modifiers::BOLD));
        assert!(!m.contains(Modifiers::ITALIC));
        assert!(m.contains(Modifiers::NONE));
        m |= Modifiers::ITALIC;
        assert!(m.contains(Modifiers::BOLD | Modifiers::ITALIC));
        assert!(Modifiers::NONE.is_empty());
        assert!(!m.is_empty());
        let m = m.difference(Modifiers::BOLD | Modifiers::STRIKETHROUGH);
        assert_eq!(m, Modifiers::ITALIC | Modifiers::UNDERLINE);
    }

    #[test]
    fn font_style_keeps_the_four_modifier_bits() {
        assert_eq!(Modifiers::from_font_style(0), Modifiers::NONE);
        assert_eq!(
            Modifiers::from_font_style(1 | 4 | 16 | 256),
            Modifiers::BOLD | Modifiers::UNDERLINE
        );
    }
}
