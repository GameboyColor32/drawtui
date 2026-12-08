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
//! The pipeline is only partly written: [`convert`] decodes, parses and
//! resolves every page and reports what it found as diagnostics, but layout
//! is still to come, so each page's Scene is empty and [`raster`] returns a
//! blank grid.
//!
//! Not made or endorsed by draw.io Ltd.

mod decode;
mod diagnostic;
mod dump;
mod error;
mod grid;
mod options;
mod parse;
mod resolve;
mod scene;

pub use diagnostic::{Diagnostic, DiagnosticCode, Severity};
pub use error::{DecodeError, LimitKind};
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
    let file = decode::decode(input, &opts.limits)?;
    let count = file.pages.len();
    let pages = file
        .pages
        .iter()
        .enumerate()
        .map(|(index, page)| {
            let (document, mut diagnostics) = parse::parse(page, &opts.limits);
            let info = resolve::PageInfo {
                name: &page.name,
                index,
                count,
            };
            let (_model, resolved) = resolve::resolve(&document, info);
            diagnostics.extend(resolved);
            PageScene {
                name: page.name.clone(),
                scene: Scene {
                    schema: Scene::SCHEMA,
                    size: Size::default(),
                    background: Color::Default,
                    items: Vec::new(),
                    diagnostics,
                },
            }
        })
        .collect();
    Ok(pages)
}

/// Lists every page's cells as parsed, with their diagnostics: the output of
/// `drawtui dump`.
///
/// Hidden, and outside the semver promise: the text format may change in any
/// release. It returns text rather than the parsed types, so those stay
/// internal (Q11).
///
/// # Errors
///
/// The same as [`convert`].
#[doc(hidden)]
pub fn dump(input: &[u8], opts: &Options) -> Result<String, DecodeError> {
    let file = decode::decode(input, &opts.limits)?;
    let count = file.pages.len();
    let mut out = format!("pages: {count}\n");
    for (index, page) in file.pages.iter().enumerate() {
        let (document, diagnostics) = parse::parse(page, &opts.limits);
        dump::page(&mut out, index, count, page, &document, &diagnostics);
    }
    Ok(out)
}

/// Lists every page as resolved: absolute geometry, merged styles, shapes,
/// styled labels and edge ends, with the diagnostics of parse and resolve.
/// The output of `drawtui dump --model`.
///
/// Hidden, and outside the semver promise, like [`dump`].
///
/// # Errors
///
/// The same as [`convert`].
#[doc(hidden)]
pub fn dump_model(input: &[u8], opts: &Options) -> Result<String, DecodeError> {
    let file = decode::decode(input, &opts.limits)?;
    let count = file.pages.len();
    let mut out = format!("pages: {count}\n");
    for (index, page) in file.pages.iter().enumerate() {
        let (document, mut diagnostics) = parse::parse(page, &opts.limits);
        let info = resolve::PageInfo {
            name: &page.name,
            index,
            count,
        };
        let (model, resolved) = resolve::resolve(&document, info);
        diagnostics.extend(resolved);
        dump::model_page(&mut out, index, count, page, &model, &diagnostics);
    }
    Ok(out)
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
        let opts = Options::default().with_limits(Limits::default().with_max_input_bytes(9));
        assert_eq!(convert(b"<mxfile/>", &opts), Ok(Vec::new()));
        assert_eq!(
            convert(b"<mxfile />", &opts),
            Err(DecodeError::LimitExceeded {
                limit: LimitKind::InputBytes,
                max: 9
            })
        );
    }

    #[test]
    fn convert_gives_one_scene_per_page_with_its_diagnostics() {
        let input = br#"<mxfile><diagram name="A"/><diagram name="B">%</diagram></mxfile>"#;
        let pages = convert(input, &Options::default()).expect("decodes");
        let names: Vec<_> = pages.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["A", "B"]);
        assert!(pages[0].scene.diagnostics.is_empty());
        assert_eq!(
            pages[1].scene.diagnostics[0].code,
            DiagnosticCode::PageUndecodable
        );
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
