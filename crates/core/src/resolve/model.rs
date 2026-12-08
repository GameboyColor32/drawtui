//! The Model: a page as draw.io means it, in pixels.
//!
//! Geometry is absolute, styles are merged with draw.io's defaults, shapes
//! are classified (Q5) and labels are lines of styled text (Q4). Colours keep
//! both their light and dark values, so the theme is chosen only when the
//! Grid is painted (Q10). Internal, like `Document`, so a later release can
//! open it without redesign (Q11).

use crate::Marker;
use crate::grid::Modifiers;
use crate::parse::PxPoint;

pub(crate) use super::color::{AdaptiveColors, Paint};

/// One page, resolved.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Model {
    /// The page's adaptive colours setting, already applied to every
    /// [`Paint`]; kept for reference.
    pub(crate) adaptive: AdaptiveColors,
    /// The page background; `None` leaves the terminal's.
    pub(crate) background: Option<Paint>,
    /// Vertices and edges in paint order: draw.io's tree order, which is
    /// document order in every file draw.io writes.
    pub(crate) items: Vec<Item>,
}

/// A drawn element.
#[derive(Debug, PartialEq)]
pub(crate) enum Item {
    Vertex(Vertex),
    Edge(Edge),
}

/// A rectangle in pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct PxRect {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
}

/// A vertex: a box, a text, a container.
#[derive(Debug, PartialEq)]
pub(crate) struct Vertex {
    pub(crate) id: String,
    /// The nearest drawn vertex above this one in the tree, if any: its
    /// group, container or swimlane.
    pub(crate) parent: Option<String>,
    /// Absolute bounds.
    pub(crate) bounds: PxRect,
    pub(crate) kind: VertexKind,
    /// The draw.io shape, as the style names it, such as `rhombus`.
    pub(crate) shape: String,
    /// The border; `None` when `strokeColor` is `none`.
    pub(crate) stroke: Option<Line>,
    /// `None` when `fillColor` is `none`.
    pub(crate) fill: Option<Paint>,
    pub(crate) label: Option<Label>,
    /// Data only, never followed.
    pub(crate) link: Option<String>,
    /// Custom properties from an `<object>` wrapper, `tooltip` included.
    pub(crate) properties: Vec<(String, String)>,
}

/// How v1 draws a vertex (Q5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum VertexKind {
    /// A rectangle.
    Rect,
    /// A rectangle with rounded corners: `rounded=1`, or an ellipse.
    Rounded,
    /// A label with no border and no fill, such as the `text` style or a
    /// group.
    Text,
    /// A placeholder for an image, which is never fetched.
    Image,
    /// A rectangle drawn around its children: `container=1` or a table.
    Container,
    /// A container with its title in a header `start_size` pixels deep:
    /// along the top when `horizontal`, else along the left side.
    Swimlane { start_size: f64, horizontal: bool },
    /// A shape v1 does not draw, drawn as a rectangle.
    Fallback,
}

impl VertexKind {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Rect => "rect",
            Self::Rounded => "rounded",
            Self::Text => "text",
            Self::Image => "image",
            Self::Container => "container",
            Self::Swimlane { .. } => "swimlane",
            Self::Fallback => "fallback",
        }
    }
}

/// A border or an edge line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Line {
    pub(crate) color: Paint,
    /// `strokeWidth`, in pixels.
    pub(crate) width: f64,
    pub(crate) dashed: bool,
}

/// A connection.
#[derive(Debug, PartialEq)]
pub(crate) struct Edge {
    pub(crate) id: String,
    /// The nearest drawn vertex above this one in the tree, if any.
    pub(crate) parent: Option<String>,
    pub(crate) source: End,
    pub(crate) target: End,
    /// The author's waypoints, absolute.
    pub(crate) waypoints: Vec<PxPoint>,
    /// `None` when `strokeColor` is `none`.
    pub(crate) stroke: Option<Line>,
    pub(crate) start: Marker,
    pub(crate) end: Marker,
    /// The edge's own label, then its label children, in order.
    pub(crate) labels: Vec<EdgeLabel>,
    pub(crate) link: Option<String>,
    pub(crate) properties: Vec<(String, String)>,
}

/// Where an edge ends.
#[derive(Debug, PartialEq)]
pub(crate) enum End {
    /// On a vertex, optionally at a fixed connection point.
    Vertex { id: String, port: Option<Port> },
    /// On another edge; layout joins it to that edge's route.
    Edge { id: String },
    /// A loose end at an absolute point.
    Point(PxPoint),
}

/// A connection point: `exitX`, `exitY`, `exitDx`, `exitDy` for the source,
/// the `entry` keys for the target. `x` and `y` are fractions of the
/// terminal's width and height; `dx` and `dy` are pixels added after.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Port {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) dx: f64,
    pub(crate) dy: f64,
}

/// A label placed along an edge's route, which is only known after layout.
#[derive(Debug, PartialEq)]
pub(crate) struct EdgeLabel {
    /// The edge's id for its own label, else the label cell's.
    pub(crate) id: String,
    pub(crate) label: Label,
    /// Along the route: -1 at the source, 0 in the middle, 1 at the target.
    pub(crate) along: f64,
    /// Pixels away from the route, perpendicular to it.
    pub(crate) across: f64,
    /// Pixels added after, from the geometry's `offset`.
    pub(crate) offset: PxPoint,
}

/// A label: lines of styled text and where they sit.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Label {
    pub(crate) lines: Vec<TextLine>,
    pub(crate) align: Align,
    pub(crate) vertical_align: VerticalAlign,
    /// `whiteSpace=wrap`: lines wrap to the width of the shape.
    pub(crate) wrap: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VerticalAlign {
    Top,
    Middle,
    Bottom,
}

/// One line of a label.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum TextLine {
    Spans(Vec<TextSpan>),
    /// A horizontal rule across the label, from `<hr>`.
    Rule,
}

/// A run of text with one style.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TextSpan {
    pub(crate) text: String,
    pub(crate) style: SpanStyle,
    pub(crate) kind: SpanKind,
}

/// What a span is, where the glyph profile matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SpanKind {
    Text,
    /// The line between two table cells, ` │ ` (` | ` in ASCII).
    CellSeparator,
}

/// How a span looks.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SpanStyle {
    pub(crate) modifiers: Modifiers,
    pub(crate) color: Paint,
    /// From an `<a>`; data only, never followed.
    pub(crate) link: Option<String>,
}

impl Default for SpanStyle {
    fn default() -> Self {
        Self {
            modifiers: Modifiers::NONE,
            color: Paint::Default,
            link: None,
        }
    }
}
