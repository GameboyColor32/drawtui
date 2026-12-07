//! Converts draw.io diagrams into terminal drawings.
//!
//! The pipeline is decode, parse, resolve, layout, then raster. Its output is a
//! [`Scene`] of cells and a [`Grid`] of glyphs, read by every exporter.
//! See `docs/architecture.md`.
//!
//! The public surface is [`convert`], [`raster`], their settings and the types
//! they return (Q11). Every public struct and enum is `#[non_exhaustive]`:
//! build settings from `Default` and the `with_*` setters, and add a wildcard
//! arm when matching an enum.
//!
//! ```
//! use drawtui_core::{GlyphProfile, Options, RasterOptions, convert, raster};
//!
//! let input = br#"<mxfile><diagram name="Page-1"/></mxfile>"#;
//! let pages = convert(input, &Options::default())?;
//! let raster_opts = RasterOptions::default().with_glyphs(GlyphProfile::Ascii);
//! for page in &pages {
//!     let grid = raster(&page.scene, &raster_opts);
//!     println!("{}: {}x{} cells", page.name, grid.width, grid.height);
//! }
//! # Ok::<(), drawtui_core::DecodeError>(())
//! ```
//!
//! The pipeline is not written yet: [`convert`] checks the input size and
//! returns no pages, and [`raster`] returns a blank grid.
//!
//! Not made or endorsed by draw.io Ltd.

mod diagnostic;
mod error;
mod grid;
mod options;
mod scene;

pub use diagnostic::{Diagnostic, DiagnosticCode, Severity};
pub use error::DecodeError;
pub use grid::{Grid, GridCell, Modifiers};
pub use options::{
    Fit, GlyphProfile, LayoutOptions, Limits, Options, RasterOptions, RouterKind, Theme,
};
pub use scene::{
    Color, Edge, Item, Label, Marker, Node, NodeKind, PageScene, Point, Rect, Scene, Size, Span,
    Stroke, TextStyle, Weight,
};

/// Converts a `.drawio` or `.drawio.svg` file into one [`Scene`] per page.
///
/// Pure: no I/O, no clock, no randomness. Only undecodable input fails;
/// everything else degrades with a [`Diagnostic`] in the page's Scene.
///
/// # Errors
///
/// [`DecodeError`] when the input is not a draw.io file, or breaks a size
/// limit in `opts.limits`.
pub fn convert(input: &[u8], opts: &Options) -> Result<Vec<PageScene>, DecodeError> {
    let len = u64::try_from(input.len()).unwrap_or(u64::MAX);
    let max = opts.limits.max_input_bytes;
    if len > max {
        return Err(DecodeError::InputTooLarge { len, max });
    }
    Ok(Vec::new())
}

/// Paints a [`Scene`] into a [`Grid`]: one glyph, colour pair and owner per
/// cell.
#[must_use]
pub fn raster(scene: &Scene, opts: &RasterOptions) -> Grid {
    let _ = opts;
    let mut grid = Grid::new(scene.size.width, scene.size.height);
    for cell in &mut grid.cells {
        cell.bg = scene.background;
    }
    grid
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convert_rejects_input_over_the_limit() {
        let opts = Options::default().with_limits(Limits::default().with_max_input_bytes(4));
        assert_eq!(
            convert(b"<mxfile/>", &opts),
            Err(DecodeError::InputTooLarge { len: 9, max: 4 })
        );
        assert_eq!(convert(b"<mx>", &opts), Ok(Vec::new()));
    }

    #[test]
    fn raster_fills_the_scene_size_with_its_background() {
        let scene = Scene {
            schema: Scene::SCHEMA,
            size: Size::new(4, 2),
            background: Color::Rgb(1, 2, 3),
            items: Vec::new(),
            diagnostics: Vec::new(),
        };
        let grid = raster(&scene, &RasterOptions::default());
        assert_eq!((grid.width, grid.height), (4, 2));
        assert_eq!(grid.cells.len(), 8);
        assert!(grid.cells.iter().all(|c| c.bg == Color::Rgb(1, 2, 3)));
    }
}
