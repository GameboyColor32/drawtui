//! Settings for `convert` and `raster`.
//!
//! Every type here is `#[non_exhaustive]`: start from `Default` and change
//! what you need with the `with_*` setters or by assigning a field.

/// Settings for [`convert`](crate::convert).
///
/// # Examples
///
/// ```
/// use drawtui_core::{LayoutOptions, Limits, Options};
///
/// let opts = Options::default()
///     .with_limits(Limits::default().with_max_pages(8))
///     .with_layout(LayoutOptions::default().with_max_width(Some(100)));
/// assert_eq!(opts.limits.max_pages, 8);
/// assert_eq!(opts.layout.max_width, Some(100));
/// ```
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub struct Options {
    /// Caps on input size and work, on by default.
    pub limits: Limits,
    /// How the diagram is fitted onto the cell grid.
    pub layout: LayoutOptions,
}

impl Options {
    /// Replaces the limits.
    #[must_use]
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Replaces the layout settings.
    #[must_use]
    pub fn with_layout(mut self, layout: LayoutOptions) -> Self {
        self.layout = layout;
        self
    }
}

/// Caps that keep a hostile or huge file from exhausting memory or time.
///
/// Size limits fail the decode; per-cell limits skip the cell with a
/// diagnostic. The defaults are provisional: each is revisited when the stage
/// that enforces it lands.
///
/// # Examples
///
/// ```
/// use drawtui_core::{DecodeError, LimitKind, Limits, Options, convert};
///
/// let opts = Options::default().with_limits(Limits::default().with_max_input_bytes(1024));
/// let large = vec![b' '; 2048];
/// assert_eq!(
///     convert(&large, &opts),
///     Err(DecodeError::LimitExceeded { limit: LimitKind::InputBytes, max: 1024 })
/// );
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Limits {
    /// Largest accepted input, in bytes.
    pub max_input_bytes: u64,
    /// Largest total size of all pages once decompressed, in bytes.
    pub max_decompressed_bytes: u64,
    /// Most pages read from one file.
    pub max_pages: u32,
    /// Most cells read from one page.
    pub max_cells_per_page: u32,
    /// Deepest chain of parents a cell may have.
    pub max_depth: u32,
    /// Largest absolute coordinate, in draw.io pixels.
    pub max_coordinate: f64,
    /// Most cells (columns times rows) in one page's output.
    pub max_output_cells: u64,
    /// Most search steps the router may spend on one edge (Q8). A page may
    /// spend 32 times this in all. An edge with no route within either is
    /// drawn straight, with an `edge-unrouted` diagnostic.
    pub max_router_steps_per_edge: u32,
    /// Most XML nodes (elements, attributes' text, text runs) in the file, or
    /// in one decompressed page.
    pub max_xml_nodes: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_input_bytes: 32 * 1024 * 1024,
            max_decompressed_bytes: 128 * 1024 * 1024,
            max_pages: 256,
            max_cells_per_page: 100_000,
            max_depth: 64,
            max_coordinate: 1_000_000.0,
            max_output_cells: 2_000_000,
            max_router_steps_per_edge: 100_000,
            max_xml_nodes: 2_000_000,
        }
    }
}

impl Limits {
    /// Sets [`max_input_bytes`](Self::max_input_bytes).
    #[must_use]
    pub fn with_max_input_bytes(mut self, value: u64) -> Self {
        self.max_input_bytes = value;
        self
    }

    /// Sets [`max_decompressed_bytes`](Self::max_decompressed_bytes).
    #[must_use]
    pub fn with_max_decompressed_bytes(mut self, value: u64) -> Self {
        self.max_decompressed_bytes = value;
        self
    }

    /// Sets [`max_pages`](Self::max_pages).
    #[must_use]
    pub fn with_max_pages(mut self, value: u32) -> Self {
        self.max_pages = value;
        self
    }

    /// Sets [`max_cells_per_page`](Self::max_cells_per_page).
    #[must_use]
    pub fn with_max_cells_per_page(mut self, value: u32) -> Self {
        self.max_cells_per_page = value;
        self
    }

    /// Sets [`max_depth`](Self::max_depth).
    #[must_use]
    pub fn with_max_depth(mut self, value: u32) -> Self {
        self.max_depth = value;
        self
    }

    /// Sets [`max_coordinate`](Self::max_coordinate).
    #[must_use]
    pub fn with_max_coordinate(mut self, value: f64) -> Self {
        self.max_coordinate = value;
        self
    }

    /// Sets [`max_output_cells`](Self::max_output_cells).
    #[must_use]
    pub fn with_max_output_cells(mut self, value: u64) -> Self {
        self.max_output_cells = value;
        self
    }

    /// Sets [`max_router_steps_per_edge`](Self::max_router_steps_per_edge).
    #[must_use]
    pub fn with_max_router_steps_per_edge(mut self, value: u32) -> Self {
        self.max_router_steps_per_edge = value;
        self
    }

    /// Sets [`max_xml_nodes`](Self::max_xml_nodes).
    #[must_use]
    pub fn with_max_xml_nodes(mut self, value: u32) -> Self {
        self.max_xml_nodes = value;
        self
    }
}

/// How the diagram is fitted onto the cell grid.
///
/// # Examples
///
/// ```
/// use drawtui_core::{LayoutOptions, Options, convert};
///
/// // Two boxes 800 pixels apart.
/// let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
///   <mxCell id="a" value="A" vertex="1" parent="1">
///     <mxGeometry width="80" height="40" as="geometry"/>
///   </mxCell>
///   <mxCell id="b" value="B" vertex="1" parent="1">
///     <mxGeometry x="880" width="80" height="40" as="geometry"/>
///   </mxCell>
/// </root></mxGraphModel>"#;
/// let wide = convert(input, &Options::default())?;
/// let layout = LayoutOptions::default().with_max_width(Some(40));
/// let narrow = convert(input, &Options::default().with_layout(layout))?;
/// assert!(wide[0].scene.size.width > 40);
/// assert!(narrow[0].scene.size.width <= 40);
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct LayoutOptions {
    /// Compress (default) or a uniform scale (Q6).
    pub fit: Fit,
    /// Which router computes edge paths (Q8).
    pub router: RouterKind,
    /// Cell height divided by cell width. Default 2.0.
    pub cell_aspect: f32,
    /// Boundaries closer than this many pixels merge. Default 5.0.
    pub snap_px: f32,
    /// Widest output allowed, in columns. Off by default (Q7).
    pub max_width: Option<u16>,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self {
            fit: Fit::default(),
            router: RouterKind::default(),
            cell_aspect: 2.0,
            snap_px: 5.0,
            max_width: None,
        }
    }
}

impl LayoutOptions {
    /// Sets [`fit`](Self::fit).
    #[must_use]
    pub fn with_fit(mut self, fit: Fit) -> Self {
        self.fit = fit;
        self
    }

    /// Sets [`router`](Self::router).
    #[must_use]
    pub fn with_router(mut self, router: RouterKind) -> Self {
        self.router = router;
        self
    }

    /// Sets [`cell_aspect`](Self::cell_aspect).
    #[must_use]
    pub fn with_cell_aspect(mut self, cell_aspect: f32) -> Self {
        self.cell_aspect = cell_aspect;
        self
    }

    /// Sets [`snap_px`](Self::snap_px).
    #[must_use]
    pub fn with_snap_px(mut self, snap_px: f32) -> Self {
        self.snap_px = snap_px;
        self
    }

    /// Sets [`max_width`](Self::max_width).
    #[must_use]
    pub fn with_max_width(mut self, max_width: Option<u16>) -> Self {
        self.max_width = max_width;
        self
    }
}

/// How pixel geometry maps to cells (Q6).
///
/// # Examples
///
/// ```
/// use drawtui_core::{Fit, LayoutOptions, Options, convert};
///
/// let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
///   <mxCell id="a" value="Authentication service" vertex="1" parent="1">
///     <mxGeometry width="80" height="40" as="geometry"/>
///   </mxCell>
/// </root></mxGraphModel>"#;
/// let compress = convert(input, &Options::default())?;
/// let layout = LayoutOptions::default().with_fit(Fit::Scale { px_per_col: 8.0 });
/// let scale = convert(input, &Options::default().with_layout(layout))?;
/// // Compress widens the box for its label; the scale keeps 80 / 8 columns.
/// assert_eq!(compress[0].scene.size.width, 26);
/// assert_eq!(scale[0].scene.size.width, 10);
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[non_exhaustive]
pub enum Fit {
    /// Only the columns and rows that need room for text grow, so order and
    /// alignment stay as drawn.
    #[default]
    Compress,
    /// One uniform scale; labels that do not fit are wrapped, then truncated.
    Scale {
        /// Pixels per column; rows use this times the cell aspect.
        px_per_col: f32,
    },
}

/// Which router computes edge paths (Q8).
///
/// # Examples
///
/// ```
/// use drawtui_core::{LayoutOptions, RouterKind};
///
/// // The grid router is the default, and the only one so far.
/// let layout = LayoutOptions::default().with_router(RouterKind::Grid);
/// assert_eq!(layout, LayoutOptions::default());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum RouterKind {
    /// Orthogonal A* search on the cell grid.
    #[default]
    Grid,
}

/// Settings for [`raster`](crate::raster).
///
/// # Examples
///
/// ```
/// use drawtui_core::{GlyphProfile, RasterOptions, Theme};
///
/// let opts = RasterOptions::default()
///     .with_glyphs(GlyphProfile::Ascii)
///     .with_theme(Theme::Light);
/// assert_eq!((opts.glyphs, opts.theme), (GlyphProfile::Ascii, Theme::Light));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct RasterOptions {
    /// Which characters draw lines, corners and arrowheads.
    pub glyphs: GlyphProfile,
    /// Whether the terminal background is dark or light (Q10).
    pub theme: Theme,
}

impl RasterOptions {
    /// Sets [`glyphs`](Self::glyphs).
    #[must_use]
    pub fn with_glyphs(mut self, glyphs: GlyphProfile) -> Self {
        self.glyphs = glyphs;
        self
    }

    /// Sets [`theme`](Self::theme).
    #[must_use]
    pub fn with_theme(mut self, theme: Theme) -> Self {
        self.theme = theme;
        self
    }
}

/// The set of characters the raster may use.
///
/// # Examples
///
/// ```
/// use drawtui_core::{GlyphProfile, Options, RasterOptions, convert, raster, write_text};
///
/// // `input` holds two boxes, API and DB, and an edge from API to DB.
/// # let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
/// #   <mxCell id="a" value="API" vertex="1" parent="1">
/// #     <mxGeometry width="80" height="40" as="geometry"/></mxCell>
/// #   <mxCell id="b" value="DB" vertex="1" parent="1">
/// #     <mxGeometry x="160" width="80" height="40" as="geometry"/></mxCell>
/// #   <mxCell id="e" edge="1" parent="1" source="a" target="b">
/// #     <mxGeometry relative="1" as="geometry"/></mxCell>
/// # </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let middle_row = |glyphs| {
///     let grid = raster(&pages[0].scene, &RasterOptions::default().with_glyphs(glyphs));
///     write_text(&grid).lines().nth(1).map(str::to_owned)
/// };
/// assert_eq!(middle_row(GlyphProfile::Ascii).as_deref(), Some("|  API   +--------->|   DB   |"));
/// assert_eq!(middle_row(GlyphProfile::Unicode).as_deref(), Some("│  API   ├─────────▶│   DB   │"));
/// assert_eq!(middle_row(GlyphProfile::Latin1Box).as_deref(), Some("│  API   ├─────────>│   DB   │"));
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum GlyphProfile {
    /// Plain ASCII: `-`, `|`, `+`, `>`.
    Ascii,
    /// Box drawing and arrows: `─`, `│`, `┌`, `▶`.
    #[default]
    Unicode,
    /// Box drawing with ASCII arrowheads, for fonts with only Latin-1 and box
    /// drawing.
    Latin1Box,
}

/// The terminal's background, which decides how dark-mode colours apply (Q10).
///
/// # Examples
///
/// ```
/// use drawtui_core::{Color, Options, RasterOptions, Theme, convert, raster};
///
/// let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
///   <mxCell id="a" value="A" style="fillColor=light-dark(#fff2cc,#4d3a00);" vertex="1" parent="1">
///     <mxGeometry width="80" height="40" as="geometry"/>
///   </mxCell>
/// </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let fill = |theme| {
///     let grid = raster(&pages[0].scene, &RasterOptions::default().with_theme(theme));
///     grid.get(1, 1).map(|cell| cell.bg)
/// };
/// assert_eq!(fill(Theme::Light), Some(Color::Rgb(0xff, 0xf2, 0xcc)));
/// assert_eq!(fill(Theme::Dark), Some(Color::Rgb(0x4d, 0x3a, 0x00)));
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum Theme {
    /// A dark background.
    #[default]
    Dark,
    /// A light background.
    Light,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_defaults_match_the_architecture() {
        let layout = LayoutOptions::default();
        assert_eq!(layout.fit, Fit::Compress);
        assert_eq!(layout.router, RouterKind::Grid);
        assert_eq!(layout.cell_aspect, 2.0);
        assert_eq!(layout.snap_px, 5.0);
        assert_eq!(layout.max_width, None);
    }

    #[test]
    fn raster_defaults() {
        let raster = RasterOptions::default();
        assert_eq!(raster.glyphs, GlyphProfile::Unicode);
        assert_eq!(raster.theme, Theme::Dark);
    }

    #[test]
    fn setters_change_only_their_field() {
        let opts = Options::default().with_limits(Limits::default().with_max_pages(3));
        assert_eq!(opts.limits.max_pages, 3);
        assert_eq!(
            opts.limits.max_input_bytes,
            Limits::default().max_input_bytes
        );
        assert_eq!(opts.layout, LayoutOptions::default());
    }
}
