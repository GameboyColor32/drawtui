//! Draws a drawtui [`Grid`] as a PNG image.
//!
//! Each cell of the Grid becomes a block of
//! [`cell_width`](PngOptions::cell_width) by
//! [`cell_height`](PngOptions::cell_height) pixels. Text is drawn in Droid
//! Sans Mono, which this crate bundles, with bold and italic made from its
//! one regular weight. Box drawing, block elements, braille, arrows and
//! drawtui's arrowheads are drawn as shapes instead, so lines join from cell
//! to cell whatever the font holds. Any other character the font lacks, such
//! as CJK or emoji, shows as a hollow box.
//!
//! ```
//! use drawtui_core::{Options, RasterOptions, convert, raster};
//! use drawtui_png::{PngOptions, write_png};
//!
//! let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
//!   <mxCell id="2" value="API" vertex="1" parent="1">
//!     <mxGeometry width="80" height="40" as="geometry"/>
//!   </mxCell>
//! </root></mxGraphModel>"#;
//! let pages = convert(input, &Options::default())?;
//! let grid = raster(&pages[0].scene, &RasterOptions::default());
//! let mut png = Vec::new();
//! write_png(&grid, &PngOptions::default(), &mut png)?;
//! assert!(png.starts_with(b"\x89PNG"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! The font is Copyright The Android Open Source Project and licensed under
//! the Apache License 2.0; see `fonts/NOTICE`.
//!
//! Not made or endorsed by draw.io Ltd.

mod font;
mod mask;
mod paint;
mod shapes;

use std::io::{self, Write};

use drawtui_core::{Grid, Theme};

/// The largest cell, in pixels on either axis, [`write_png`] accepts.
pub const MAX_CELL: u16 = 256;

/// Settings for [`write_png`].
///
/// # Examples
///
/// ```
/// use drawtui_core::Theme;
/// use drawtui_png::PngOptions;
///
/// let opts = PngOptions::for_theme(Theme::Light).with_cell_size(8, 16);
/// assert_eq!((opts.cell_width, opts.cell_height), (8, 16));
/// assert_eq!((opts.foreground, opts.background), ((0, 0, 0), (255, 255, 255)));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PngOptions {
    /// Width of one cell in pixels, from 1 to [`MAX_CELL`]. Default 10.
    pub cell_width: u16,
    /// Height of one cell in pixels, from 1 to [`MAX_CELL`]. Default 20:
    /// twice the width, as the layout assumes
    /// ([`LayoutOptions::cell_aspect`](drawtui_core::LayoutOptions::cell_aspect)).
    pub cell_height: u16,
    /// The colour of [`Color::Default`](drawtui_core::Color::Default) glyphs:
    /// the terminal's foreground.
    pub foreground: (u8, u8, u8),
    /// The colour of [`Color::Default`](drawtui_core::Color::Default)
    /// backgrounds: the terminal's background.
    pub background: (u8, u8, u8),
}

impl Default for PngOptions {
    /// Dark colours, as [`Theme::Dark`], the default theme, assumes.
    fn default() -> Self {
        Self::for_theme(Theme::default())
    }
}

impl PngOptions {
    /// The default settings, with colours for `theme`: draw.io's dark mode
    /// background, `#121212`, and its light grey text, `#ededed`, for
    /// [`Theme::Dark`]; black on white for [`Theme::Light`]. Draw a Grid
    /// rastered for the same theme.
    #[must_use]
    pub fn for_theme(theme: Theme) -> Self {
        let (foreground, background) = match theme {
            Theme::Light => ((0, 0, 0), (255, 255, 255)),
            _ => ((0xed, 0xed, 0xed), (0x12, 0x12, 0x12)),
        };
        Self {
            cell_width: 10,
            cell_height: 20,
            foreground,
            background,
        }
    }

    /// Sets [`cell_width`](Self::cell_width) and
    /// [`cell_height`](Self::cell_height).
    #[must_use]
    pub fn with_cell_size(mut self, width: u16, height: u16) -> Self {
        self.cell_width = width;
        self.cell_height = height;
        self
    }

    /// Sets [`foreground`](Self::foreground) and
    /// [`background`](Self::background).
    #[must_use]
    pub fn with_colors(mut self, foreground: (u8, u8, u8), background: (u8, u8, u8)) -> Self {
        self.foreground = foreground;
        self.background = background;
        self
    }
}

/// Writes `grid` to `out` as an 8-bit RGB PNG image, `grid.width` cells
/// wide and `grid.height` cells tall. A Grid with no cells gives an image of
/// one blank cell, since a PNG cannot be empty.
///
/// The image is drawn and compressed one row of cells at a time, so memory
/// stays proportional to its width, not its area. The same Grid and options
/// give the same bytes on every platform.
///
/// # Errors
///
/// [`io::ErrorKind::InvalidInput`] when a cell size is 0 or above
/// [`MAX_CELL`]; otherwise whatever writing to `out` returns.
///
/// # Examples
///
/// ```
/// use std::io::ErrorKind;
///
/// use drawtui_core::Grid;
/// use drawtui_png::{PngOptions, write_png};
///
/// let grid = Grid::new(3, 2);
/// let mut png = Vec::new();
/// write_png(&grid, &PngOptions::default(), &mut png)?;
/// // The header gives the size: 3 cells of 10 pixels by 2 cells of 20.
/// assert_eq!(png[16..24], [0, 0, 0, 30, 0, 0, 0, 40]);
///
/// let tiny = PngOptions::default().with_cell_size(0, 20);
/// let err = write_png(&grid, &tiny, &mut Vec::new()).unwrap_err();
/// assert_eq!(err.kind(), ErrorKind::InvalidInput);
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn write_png<W: Write>(grid: &Grid, opts: &PngOptions, out: W) -> io::Result<()> {
    let sizes = [opts.cell_width, opts.cell_height];
    if sizes.iter().any(|&size| size == 0 || size > MAX_CELL) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("cell sizes must be from 1 to {MAX_CELL} pixels"),
        ));
    }
    let (columns, rows) = if grid.width == 0 || grid.height == 0 {
        (1, 1)
    } else {
        (grid.width, grid.height)
    };
    // At most 65,535 cells of 256 pixels: well inside u32.
    let width = u32::from(columns) * u32::from(opts.cell_width);
    let height = u32::from(rows) * u32::from(opts.cell_height);

    let mut encoder = png::Encoder::new(out, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header().map_err(io_error)?;
    let mut stream = writer.stream_writer().map_err(io_error)?;

    let mut painter = paint::Painter::new(opts);
    let stride = usize::from(columns) * usize::from(opts.cell_width) * 3;
    let mut strip = vec![0; stride * usize::from(opts.cell_height)];
    for y in 0..rows {
        painter.paint_row(grid, y, columns, &mut strip);
        stream.write_all(&strip)?;
    }
    // The stream ends the image data, then the writer ends the file.
    stream.finish().map_err(io_error)?;
    writer.finish().map_err(io_error)
}

fn io_error(err: png::EncodingError) -> io::Error {
    match err {
        png::EncodingError::IoError(err) => err,
        other => io::Error::other(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(png: &[u8]) -> (png::OutputInfo, Vec<u8>) {
        let mut reader = png::Decoder::new(io::Cursor::new(png))
            .read_info()
            .expect("a PNG header");
        let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
        let info = reader.next_frame(&mut pixels).expect("a frame");
        pixels.truncate(info.buffer_size());
        (info, pixels)
    }

    #[test]
    fn the_image_is_the_grid_in_cells() {
        let grid = Grid::new(7, 3);
        let mut png = Vec::new();
        write_png(&grid, &PngOptions::default(), &mut png).expect("writes");
        let (info, pixels) = decode(&png);
        assert_eq!((info.width, info.height), (70, 60));
        assert_eq!(info.color_type, png::ColorType::Rgb);
        assert!(pixels.chunks(3).all(|p| p == [0x12, 0x12, 0x12]));
    }

    #[test]
    fn cell_size_scales_the_image() {
        let grid = Grid::new(2, 2);
        let mut png = Vec::new();
        let opts = PngOptions::for_theme(Theme::Light).with_cell_size(16, 32);
        write_png(&grid, &opts, &mut png).expect("writes");
        let (info, pixels) = decode(&png);
        assert_eq!((info.width, info.height), (32, 64));
        assert!(pixels.iter().all(|&byte| byte == 255));
    }

    #[test]
    fn an_empty_grid_gives_one_blank_cell() {
        let mut png = Vec::new();
        write_png(&Grid::new(0, 4), &PngOptions::default(), &mut png).expect("writes");
        let (info, _) = decode(&png);
        assert_eq!((info.width, info.height), (10, 20));
    }

    #[test]
    fn cell_sizes_out_of_range_are_refused() {
        for (w, h) in [(0, 20), (10, 0), (MAX_CELL + 1, 20)] {
            let opts = PngOptions::default().with_cell_size(w, h);
            let err = write_png(&Grid::new(1, 1), &opts, Vec::new()).expect_err("refused");
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn write_errors_come_back() {
        struct Full;
        impl Write for Full {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::new(io::ErrorKind::StorageFull, "full"))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let err = write_png(&Grid::new(1, 1), &PngOptions::default(), Full).expect_err("fails");
        assert_eq!(err.kind(), io::ErrorKind::StorageFull);
    }
}
