//! The Scene: a page in terminal cells, element by element.
//!
//! Every coordinate is in cells, with the origin at the top left.

use crate::Diagnostic;
use crate::grid::Modifiers;

/// One page of the file, converted.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct PageScene {
    /// The page name as draw.io shows it on its tab.
    pub name: String,
    /// The page's content.
    pub scene: Scene,
}

/// A page laid out on the cell grid: what [`raster`](crate::raster) paints,
/// and what hit-testing and JSON read.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Scene {
    /// Version of the JSON shape; equals [`Scene::SCHEMA`] for this release.
    pub schema: u32,
    /// Columns and rows the page needs.
    pub size: Size,
    /// The page background.
    pub background: Color,
    /// Nodes and edges in paint order, which is draw.io's document order.
    pub items: Vec<Item>,
    /// What was approximated or left out, and why.
    pub diagnostics: Vec<Diagnostic>,
}

impl Scene {
    /// The current JSON schema version, bumped whenever the shape breaks.
    pub const SCHEMA: u32 = 1;
}

/// A width and height in cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Size {
    /// Columns.
    pub width: u16,
    /// Rows.
    pub height: u16,
}

impl Size {
    /// A size of `width` columns and `height` rows.
    #[must_use]
    pub const fn new(width: u16, height: u16) -> Self {
        Self { width, height }
    }
}

/// A cell position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Point {
    /// Column.
    pub x: u16,
    /// Row.
    pub y: u16,
}

impl Point {
    /// The cell at column `x`, row `y`.
    #[must_use]
    pub const fn new(x: u16, y: u16) -> Self {
        Self { x, y }
    }
}

/// A rectangle of cells, borders included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Rect {
    /// Leftmost column.
    pub x: u16,
    /// Top row.
    pub y: u16,
    /// Columns.
    pub width: u16,
    /// Rows.
    pub height: u16,
}

impl Rect {
    /// A rectangle with its top-left cell at `x`, `y`.
    #[must_use]
    pub const fn new(x: u16, y: u16, width: u16, height: u16) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// A diagram element in the Scene.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "type", rename_all = "kebab-case")
)]
#[non_exhaustive]
pub enum Item {
    /// A vertex: a box, a text, a container.
    Node(Node),
    /// A connection between nodes.
    Edge(Edge),
}

impl Item {
    /// The draw.io cell id this item came from.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Node(node) => &node.id,
            Self::Edge(edge) => &edge.id,
        }
    }
}

/// A vertex, drawn as a rectangle of cells.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Node {
    /// The draw.io `mxCell` id.
    pub id: String,
    /// How the node is drawn.
    pub kind: NodeKind,
    /// Where the node is, border included.
    pub rect: Rect,
    /// The border, if drawn.
    pub border: Option<Stroke>,
    /// The fill colour, if any.
    pub fill: Option<Color>,
    /// The label, placed inside the node.
    pub label: Option<Label>,
    /// The original draw.io shape, such as `rhombus`, kept after a fallback.
    pub source_shape: String,
    /// The cell's link. Data only: never followed.
    pub link: Option<String>,
    /// Custom properties from an `<object>` wrapper, in document order.
    #[cfg_attr(feature = "serde", serde(with = "crate::json::properties"))]
    pub properties: Vec<(String, String)>,
}

/// How a node is drawn (Q5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "type", rename_all = "kebab-case")
)]
#[non_exhaustive]
pub enum NodeKind {
    /// A rectangle with square corners. Every unsupported shape becomes one.
    Rect,
    /// A rectangle with rounded corners; ellipses become one.
    Rounded,
    /// A label with no border.
    Text,
    /// A dashed rectangle standing in for an image, which is never fetched.
    ImagePlaceholder,
    /// A rectangle drawn around its children.
    Container,
    /// A container with its title in a header.
    Swimlane {
        /// The header, borders included: across the top, or down the left
        /// side for a vertical lane. The label sits inside it.
        header: Rect,
    },
}

/// A connection, routed as an orthogonal polyline.
///
/// An end attached to a node lies on that node's border, and one attached
/// to another edge lies on that edge's path; there the line meets the border
/// or path in a junction glyph, or stops one cell short for an arrowhead,
/// which takes the cell before the end. A loose end carries its arrowhead
/// itself.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Edge {
    /// The draw.io `mxCell` id.
    pub id: String,
    /// The id of the node, or edge, the edge starts at; `None` for a loose
    /// end.
    pub source: Option<String>,
    /// The id of the node, or edge, the edge ends at; `None` for a loose end.
    pub target: Option<String>,
    /// The route from start to end, in cells: the first point, each corner,
    /// then the last point. Consecutive points share a row or a column.
    pub path: Vec<Point>,
    /// How the line is drawn; `None` for an edge whose line is hidden
    /// (`strokeColor=none`) but whose labels show.
    pub stroke: Option<Stroke>,
    /// The marker at the start of the path.
    pub start: Marker,
    /// The marker at the end of the path.
    pub end: Marker,
    /// The edge's own label, then its label children, placed along the
    /// route. A label with no free room near its place is left out with a
    /// diagnostic.
    pub labels: Vec<Label>,
}

/// The marker at one end of an edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "kebab-case")
)]
#[non_exhaustive]
pub enum Marker {
    /// No marker.
    #[default]
    None,
    /// An arrowhead. Every draw.io arrow type except `none` draws this one.
    Arrow,
}

/// A label: lines of styled text inside a rectangle.
///
/// Layout wraps the lines to the rectangle's width and places the rectangle
/// for the vertical alignment. A line wider than the rectangle, or lines
/// beyond its height, are cut by [`raster`](crate::raster) with the glyph
/// profile's truncation marker; the Scene keeps the full text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Label {
    /// The cells the text occupies: the full width of the space for it, and
    /// as many rows as there are lines, or as fit.
    pub rect: Rect,
    /// Lines from top to bottom; list markers are part of the text.
    pub lines: Vec<Vec<Span>>,
    /// Where each line sits within the rectangle's width.
    pub align: Align,
}

/// Horizontal alignment of a label's lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "kebab-case")
)]
#[non_exhaustive]
pub enum Align {
    /// Against the left edge.
    Left,
    /// Centred, as draw.io does by default.
    #[default]
    Center,
    /// Against the right edge.
    Right,
}

/// A run of text with one style.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Span {
    /// The text. Empty for a [`SpanKind::Rule`]; `|` for a
    /// [`SpanKind::Separator`].
    pub text: String,
    /// Its style.
    pub style: TextStyle,
    /// Text, or a line drawn in the glyph profile's characters.
    pub kind: SpanKind,
}

/// What a span draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "kebab-case")
)]
#[non_exhaustive]
pub enum SpanKind {
    /// Its text.
    #[default]
    Text,
    /// A horizontal line across the label, from an HTML `<hr>`. Alone on
    /// its line.
    Rule,
    /// The one-cell vertical line between two table cells.
    Separator,
}

/// How a span of text looks.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct TextStyle {
    /// Bold, italic, underline and strikethrough.
    pub modifiers: Modifiers,
    /// The text colour.
    pub fg: Color,
    /// The link target, for text from an `<a>`. Data only: never followed.
    pub link: Option<String>,
}

/// How a border or edge line is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Stroke {
    /// The line colour.
    pub color: Color,
    /// Light or heavy.
    pub weight: Weight,
    /// Whether the line is dashed.
    pub dashed: bool,
}

/// Line thickness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "kebab-case")
)]
#[non_exhaustive]
pub enum Weight {
    /// A normal line.
    #[default]
    Light,
    /// A thick line, for a `strokeWidth` of 3 or more.
    Heavy,
}

/// A colour, kept exact until an exporter reduces it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum Color {
    /// The terminal's own foreground or background.
    #[default]
    Default,
    /// An explicit colour.
    Rgb(u8, u8, u8),
    /// A colour with a different version for dark backgrounds, as the page's
    /// adaptive colours setting gives it (Q10). [`raster`](crate::raster)
    /// picks one for [`RasterOptions::theme`](crate::RasterOptions::theme),
    /// so a [`Grid`](crate::Grid) never holds this variant.
    Adaptive {
        /// The colour on a light background, as drawn in draw.io.
        light: (u8, u8, u8),
        /// The colour on a dark background.
        dark: (u8, u8, u8),
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_id_reads_either_kind() {
        let node = Node {
            id: "7".into(),
            kind: NodeKind::Rect,
            rect: Rect::new(0, 0, 4, 3),
            border: Some(Stroke::default()),
            fill: None,
            label: None,
            source_shape: "rect".into(),
            link: None,
            properties: Vec::new(),
        };
        let edge = Edge {
            id: "8".into(),
            source: Some("7".into()),
            target: None,
            path: vec![Point::new(3, 1), Point::new(9, 1)],
            stroke: Some(Stroke::default()),
            start: Marker::None,
            end: Marker::Arrow,
            labels: Vec::new(),
        };
        assert_eq!(Item::Node(node).id(), "7");
        assert_eq!(Item::Edge(edge).id(), "8");
    }
}
