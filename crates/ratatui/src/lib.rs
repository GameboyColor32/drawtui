//! `SceneView`, a ratatui widget that shows a drawtui scene: it scrolls on both
//! axes and reports which diagram element is under a cell (Q15).
//!
//! The widget borrows a [`Scene`] and the [`Grid`] that
//! [`raster`](drawtui_core::raster) painted from it. Convert and raster once,
//! when the file loads; each frame then copies only the visible window of the
//! Grid into the buffer. The scroll position lives in a [`SceneViewState`],
//! which also remembers where the view was drawn, so a mouse position can be
//! turned into the diagram element under it with [`SceneView::item_at`].
//!
//! ```
//! use drawtui_core::{Options, RasterOptions, convert, raster};
//! use drawtui_ratatui::{SceneView, SceneViewState};
//! use ratatui_core::buffer::Buffer;
//! use ratatui_core::layout::{Position, Rect};
//! use ratatui_core::widgets::StatefulWidget;
//!
//! let input = br#"<mxGraphModel><root>
//!   <mxCell id="0"/><mxCell id="1" parent="0"/>
//!   <mxCell id="client" value="Client" vertex="1" parent="1">
//!     <mxGeometry x="0" y="0" width="80" height="40" as="geometry"/>
//!   </mxCell>
//!   <mxCell id="api" value="API" vertex="1" parent="1">
//!     <mxGeometry x="400" y="0" width="80" height="40" as="geometry"/>
//!   </mxCell>
//! </root></mxGraphModel>"#;
//! let pages = convert(input, &Options::default())?;
//! let scene = &pages[0].scene;
//! let grid = raster(scene, &RasterOptions::default());
//!
//! // In an app: frame.render_stateful_widget(view, area, &mut state).
//! let view = SceneView::new(scene, &grid);
//! let mut state = SceneViewState::default();
//! let area = Rect::new(0, 0, 12, 3);
//! let mut buf = Buffer::empty(area);
//! view.render(area, &mut buf, &mut state);
//! let id_at = |state: &SceneViewState, x, y| {
//!     view.item_at(state, Position::new(x, y)).map(|item| item.id())
//! };
//! assert_eq!(id_at(&state, 2, 1), Some("client"));
//!
//! // Scrolled to the right edge, the same cell shows the other box.
//! state.scroll_right(grid.width);
//! view.render(area, &mut buf, &mut state);
//! assert_eq!(id_at(&state, 10, 1), Some("api"));
//! # Ok::<(), drawtui_core::DecodeError>(())
//! ```
//!
//! Not made or endorsed by draw.io Ltd.

use drawtui_core::{AnsiColor, ColorDepth, Grid, GridCell, Item, Modifiers, Scene};
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::{Position, Rect, Size};
use ratatui_core::style::{Color, Modifier, Style};
use ratatui_core::widgets::StatefulWidget;

#[cfg(test)]
mod tests;

/// Shows a window of a [`Grid`], scrolled on both axes.
///
/// Render it with a [`SceneViewState`]. The Grid's top-left cell at the
/// state's offset goes in the top-left cell of the area. A Grid smaller than
/// the area sits in its top-left corner; the rest of the area gets only the
/// base style.
///
/// Colours are reduced to the colour depth as
/// [`write_ansi`](drawtui_core::write_ansi) reduces them.
/// [`Color::Default`](drawtui_core::Color::Default) leaves the colour already
/// in the buffer, so the host's own colours show through.
///
/// # Examples
///
/// ```
/// use drawtui_core::{ColorDepth, Options, RasterOptions, convert, raster};
/// use drawtui_ratatui::{SceneView, SceneViewState};
/// use ratatui_core::buffer::Buffer;
/// use ratatui_core::layout::Rect;
/// use ratatui_core::style::{Color, Style};
/// use ratatui_core::widgets::StatefulWidget;
///
/// # let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
/// #   <mxCell id="api" value="API" vertex="1" parent="1">
/// #     <mxGeometry width="80" height="40" as="geometry"/>
/// #   </mxCell>
/// # </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let scene = &pages[0].scene;
/// let grid = raster(scene, &RasterOptions::default());
/// let view = SceneView::new(scene, &grid)
///     .with_color_depth(ColorDepth::Ansi256)
///     .with_style(Style::new().bg(Color::Black));
///
/// let area = Rect::new(0, 0, 20, 5);
/// let mut buf = Buffer::empty(area);
/// view.render(area, &mut buf, &mut SceneViewState::default());
/// assert_eq!(buf[(0, 0)].symbol(), "┌");
/// // Past the drawing's 10 by 3 cells, the area has only the base style.
/// assert_eq!(buf[(19, 4)].symbol(), " ");
/// assert_eq!(buf[(19, 4)].bg, Color::Black);
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
#[derive(Debug, Clone, Copy)]
#[must_use]
#[non_exhaustive]
pub struct SceneView<'a> {
    scene: &'a Scene,
    grid: &'a Grid,
    depth: ColorDepth,
    style: Style,
}

impl<'a> SceneView<'a> {
    /// A view of `grid`, which [`raster`](drawtui_core::raster) painted from
    /// `scene`. The Scene is read only by [`item_at`](Self::item_at).
    pub fn new(scene: &'a Scene, grid: &'a Grid) -> Self {
        Self {
            scene,
            grid,
            depth: ColorDepth::TrueColor,
            style: Style::new(),
        }
    }

    /// Reduces colours to what the terminal shows; true colour by default.
    /// [`ColorDepth::None`] draws no colour, but keeps bold, italic,
    /// underline and strikethrough.
    pub fn with_color_depth(mut self, depth: ColorDepth) -> Self {
        self.depth = depth;
        self
    }

    /// The base style, set on the whole area before the drawing. Default
    /// colours in the Grid show its colours.
    pub fn with_style(mut self, style: impl Into<Style>) -> Self {
        self.style = style.into();
        self
    }

    /// The diagram element drawn at `position`, a cell of the terminal, as
    /// of the last render with `state`; `None` outside the drawing or over
    /// empty page.
    ///
    /// Pass a mouse event's column and row to find what the pointer is over.
    #[must_use]
    pub fn item_at(&self, state: &SceneViewState, position: Position) -> Option<&'a Item> {
        let cell = state.cell_at(position)?;
        let owner = self.grid.get(cell.x, cell.y)?.owner?;
        self.scene.items.get(usize::try_from(owner).ok()?)
    }

    fn cell_style(&self, cell: &GridCell) -> Style {
        let mut style = Style::new().add_modifier(modifier(cell.modifiers));
        if let Some(fg) = color(self.depth.reduce(cell.fg)) {
            style = style.fg(fg);
        }
        if let Some(bg) = color(self.depth.reduce(cell.bg)) {
            style = style.bg(bg);
        }
        style
    }
}

impl StatefulWidget for SceneView<'_> {
    type State = SceneViewState;

    fn render(self, area: Rect, buf: &mut Buffer, state: &mut SceneViewState) {
        let area = area.intersection(buf.area);
        state.viewport = area;
        state.content = Size::new(self.grid.width, self.grid.height);
        let max = state.max_offset();
        state.offset = Position::new(state.offset.x.min(max.x), state.offset.y.min(max.y));
        buf.set_style(area, self.style);

        let Position { x: left, y: top } = state.offset;
        // The offset is at most the Grid's size, so these do not underflow.
        let columns = area.width.min(self.grid.width - left);
        let rows = area.height.min(self.grid.height - top);
        for dy in 0..rows {
            for dx in 0..columns {
                let (x, y) = (left + dx, top + dy);
                let Some(cell) = self.grid.get(x, y) else {
                    continue;
                };
                // A wide glyph needs its second cell. Where the window cuts
                // one in half, at either edge, its visible half shows blank.
                let wide = x
                    .checked_add(1)
                    .and_then(|next| self.grid.get(next, y))
                    .is_some_and(|next| next.symbol.is_empty());
                let symbol = if cell.symbol.is_empty() || (wide && dx + 1 == columns) {
                    " "
                } else {
                    &cell.symbol
                };
                if let Some(target) = buf.cell_mut((area.x + dx, area.y + dy)) {
                    target.set_symbol(symbol).set_style(self.cell_style(cell));
                }
            }
        }
    }
}

/// The scroll position of a [`SceneView`], and where it was last drawn.
///
/// Scrolling stops at the edges of the drawing, as of the last render: the
/// furthest offset shows the Grid's last column and row at the area's right
/// and bottom edges. Render once before scrolling.
///
/// # Examples
///
/// ```
/// use drawtui_core::{Options, RasterOptions, convert, raster};
/// use drawtui_ratatui::{SceneView, SceneViewState};
/// use ratatui_core::buffer::Buffer;
/// use ratatui_core::layout::{Position, Rect};
/// use ratatui_core::widgets::StatefulWidget;
///
/// # let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
/// #   <mxCell id="api" value="API" vertex="1" parent="1">
/// #     <mxGeometry width="80" height="40" as="geometry"/>
/// #   </mxCell>
/// # </root></mxGraphModel>"#;
/// # let pages = convert(input, &Options::default())?;
/// # let scene = &pages[0].scene;
/// let grid = raster(scene, &RasterOptions::default());
/// assert_eq!((grid.width, grid.height), (10, 3));
///
/// // An 8 by 2 view of a 10 by 3 drawing scrolls 2 columns and 1 row.
/// let view = SceneView::new(scene, &grid);
/// let mut state = SceneViewState::default();
/// let area = Rect::new(0, 0, 8, 2);
/// view.render(area, &mut Buffer::empty(area), &mut state);
/// assert_eq!(state.max_offset(), Position::new(2, 1));
///
/// state.scroll_right(100);
/// state.scroll_down(100);
/// assert_eq!(state.offset(), Position::new(2, 1));
/// // The view's top-left cell now shows that cell of the Grid.
/// assert_eq!(state.cell_at(Position::new(0, 0)), Some(Position::new(2, 1)));
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub struct SceneViewState {
    offset: Position,
    viewport: Rect,
    content: Size,
}

impl SceneViewState {
    /// The Grid cell shown in the view's top-left corner.
    #[must_use]
    pub const fn offset(&self) -> Position {
        self.offset
    }

    /// Scrolls so the Grid cell `offset` is in the top-left corner. Kept as
    /// given until the next render, which brings it back within
    /// [`max_offset`](Self::max_offset).
    pub fn set_offset(&mut self, offset: Position) {
        self.offset = offset;
    }

    /// The furthest offset, as of the last render: where the Grid's last
    /// column and row reach the view's right and bottom edges. Zero on an
    /// axis where the Grid fits.
    #[must_use]
    pub const fn max_offset(&self) -> Position {
        Position::new(
            self.content.width.saturating_sub(self.viewport.width),
            self.content.height.saturating_sub(self.viewport.height),
        )
    }

    /// The area of the last render, cut to the buffer.
    #[must_use]
    pub const fn viewport(&self) -> Rect {
        self.viewport
    }

    /// The Grid's size at the last render.
    #[must_use]
    pub const fn content_size(&self) -> Size {
        self.content
    }

    /// Scrolls up by `rows`, stopping at the top.
    pub fn scroll_up(&mut self, rows: u16) {
        self.offset.y = self.offset.y.min(self.max_offset().y).saturating_sub(rows);
    }

    /// Scrolls down by `rows`, stopping where the last row is in view.
    pub fn scroll_down(&mut self, rows: u16) {
        self.offset.y = self.offset.y.saturating_add(rows).min(self.max_offset().y);
    }

    /// Scrolls left by `columns`, stopping at the left edge.
    pub fn scroll_left(&mut self, columns: u16) {
        self.offset.x = self
            .offset
            .x
            .min(self.max_offset().x)
            .saturating_sub(columns);
    }

    /// Scrolls right by `columns`, stopping where the last column is in view.
    pub fn scroll_right(&mut self, columns: u16) {
        self.offset.x = self
            .offset
            .x
            .saturating_add(columns)
            .min(self.max_offset().x);
    }

    /// The Grid cell shown at `position`, a cell of the terminal, as of the
    /// last render; `None` outside the view, or past the drawing's edge where
    /// the Grid is smaller than the view.
    #[must_use]
    pub fn cell_at(&self, position: Position) -> Option<Position> {
        if !self.viewport.contains(position) {
            return None;
        }
        let x = self
            .offset
            .x
            .checked_add(position.x - self.viewport.x)
            .filter(|&x| x < self.content.width)?;
        let y = self
            .offset
            .y
            .checked_add(position.y - self.viewport.y)
            .filter(|&y| y < self.content.height)?;
        Some(Position::new(x, y))
    }
}

/// A reduced colour as ratatui writes it; `None` for the terminal's own.
fn color(color: AnsiColor) -> Option<Color> {
    // The order of the 16 standard colours, which ratatui names.
    const STANDARD: [Color; 16] = [
        Color::Black,
        Color::Red,
        Color::Green,
        Color::Yellow,
        Color::Blue,
        Color::Magenta,
        Color::Cyan,
        Color::Gray,
        Color::DarkGray,
        Color::LightRed,
        Color::LightGreen,
        Color::LightYellow,
        Color::LightBlue,
        Color::LightMagenta,
        Color::LightCyan,
        Color::White,
    ];
    match color {
        AnsiColor::Rgb(r, g, b) => Some(Color::Rgb(r, g, b)),
        AnsiColor::Indexed(n) => Some(Color::Indexed(n)),
        AnsiColor::Standard(n) => STANDARD.get(usize::from(n)).copied(),
        _ => None,
    }
}

fn modifier(modifiers: Modifiers) -> Modifier {
    [
        (Modifiers::BOLD, Modifier::BOLD),
        (Modifiers::ITALIC, Modifier::ITALIC),
        (Modifiers::UNDERLINE, Modifier::UNDERLINED),
        (Modifiers::STRIKETHROUGH, Modifier::CROSSED_OUT),
    ]
    .into_iter()
    .filter(|&(ours, _)| modifiers.contains(ours))
    .fold(Modifier::empty(), |all, (_, theirs)| all | theirs)
}
