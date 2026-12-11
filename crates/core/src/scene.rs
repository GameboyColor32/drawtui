//! The Scene: a page in terminal cells, element by element.
//!
//! Every coordinate is in cells, with the origin at the top left.

use crate::Diagnostic;
use crate::grid::Modifiers;

/// One page of the file, converted.
///
/// # Examples
///
/// ```
/// use drawtui_core::{Options, convert};
///
/// let input = br#"<mxfile><diagram name="Overview"/><diagram name="Detail"/></mxfile>"#;
/// let pages = convert(input, &Options::default())?;
/// assert_eq!(pages[1].name, "Detail");
/// assert!(pages[1].scene.items.is_empty());
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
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
///
/// # Examples
///
/// ```
/// use drawtui_core::{Item, Options, Scene, Size, convert};
///
/// // `input` holds two boxes, "a" and "b", and an edge "e" from a to b.
/// # let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
/// #   <mxCell id="a" value="API" vertex="1" parent="1">
/// #     <mxGeometry width="80" height="40" as="geometry"/></mxCell>
/// #   <mxCell id="b" value="DB" vertex="1" parent="1">
/// #     <mxGeometry x="160" width="80" height="40" as="geometry"/></mxCell>
/// #   <mxCell id="e" edge="1" parent="1" source="a" target="b">
/// #     <mxGeometry relative="1" as="geometry"/></mxCell>
/// # </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let scene = &pages[0].scene;
/// assert_eq!(scene.schema, Scene::SCHEMA);
/// assert_eq!(scene.size, Size::new(30, 3));
/// let ids: Vec<&str> = scene.items.iter().map(Item::id).collect();
/// assert_eq!(ids, ["a", "b", "e"]);
/// assert!(scene.diagnostics.is_empty());
///
/// // With the `serde` feature, a Scene is what `drawtui --format json` writes.
/// #[cfg(feature = "serde")]
/// {
///     let json = serde_json::to_value(scene).expect("a Scene serializes");
///     assert_eq!(json["items"][2]["type"], "edge");
/// }
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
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
///
/// # Examples
///
/// ```
/// use drawtui_core::Size;
///
/// let terminal = Size::new(80, 24);
/// let page = Size::new(30, 3);
/// assert!(page.width <= terminal.width && page.height <= terminal.height);
/// assert_eq!(Size::default(), Size::new(0, 0));
/// ```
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
///
/// # Examples
///
/// ```
/// use drawtui_core::Point;
///
/// let point = Point::new(3, 1);
/// assert_eq!((point.x, point.y), (3, 1));
/// assert_eq!(Point::default(), Point::new(0, 0));
/// ```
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
///
/// # Examples
///
/// ```
/// use drawtui_core::Rect;
///
/// // Columns 2 to 11 and rows 1 to 3.
/// let rect = Rect::new(2, 1, 10, 3);
/// assert_eq!((rect.x + rect.width, rect.y + rect.height), (12, 4));
/// ```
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
///
/// # Examples
///
/// Matching needs a wildcard arm, since later releases may add kinds:
///
/// ```
/// use drawtui_core::{Item, Options, convert};
///
/// // `input` holds two boxes, "a" and "b", and an edge "e" from a to b.
/// # let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
/// #   <mxCell id="a" value="API" vertex="1" parent="1">
/// #     <mxGeometry width="80" height="40" as="geometry"/></mxCell>
/// #   <mxCell id="b" value="DB" vertex="1" parent="1">
/// #     <mxGeometry x="160" width="80" height="40" as="geometry"/></mxCell>
/// #   <mxCell id="e" edge="1" parent="1" source="a" target="b">
/// #     <mxGeometry relative="1" as="geometry"/></mxCell>
/// # </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let mut summary = Vec::new();
/// for item in &pages[0].scene.items {
///     match item {
///         Item::Node(node) => summary.push(format!("node {}", node.id)),
///         Item::Edge(edge) => summary.push(format!("edge {}", edge.id)),
///         _ => summary.push(format!("other {}", item.id())),
///     }
/// }
/// assert_eq!(summary, ["node a", "node b", "edge e"]);
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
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
///
/// # Examples
///
/// A rhombus in an `<object>` wrapper, with a link and a custom property:
///
/// ```
/// use drawtui_core::{Item, NodeKind, Options, Rect, convert};
///
/// let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
///   <object id="d" label="Ok?" link="https://example.com" owner="ops">
///     <mxCell style="shape=rhombus;" vertex="1" parent="1">
///       <mxGeometry width="80" height="40" as="geometry"/>
///     </mxCell>
///   </object>
/// </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let Item::Node(node) = &pages[0].scene.items[0] else { panic!("a node") };
/// assert_eq!(node.id, "d");
/// assert_eq!(node.kind, NodeKind::Rect);
/// assert_eq!(node.source_shape, "rhombus");
/// assert_eq!(node.rect, Rect::new(0, 0, 10, 3));
/// assert_eq!(node.link.as_deref(), Some("https://example.com"));
/// assert_eq!(node.properties, [("owner".to_owned(), "ops".to_owned())]);
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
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
///
/// # Examples
///
/// ```
/// use drawtui_core::{Item, NodeKind, Options, convert};
///
/// let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
///   <mxCell id="e" value="Ellipse" style="ellipse;" vertex="1" parent="1">
///     <mxGeometry width="80" height="40" as="geometry"/>
///   </mxCell>
///   <mxCell id="s" value="Lane" style="swimlane;" vertex="1" parent="1">
///     <mxGeometry x="160" width="160" height="120" as="geometry"/>
///   </mxCell>
/// </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let nodes: Vec<_> = pages[0]
///     .scene
///     .items
///     .iter()
///     .filter_map(|item| if let Item::Node(node) = item { Some(node) } else { None })
///     .collect();
/// // Ellipses become rounded rectangles.
/// assert_eq!(nodes[0].kind, NodeKind::Rounded);
/// match nodes[1].kind {
///     NodeKind::Swimlane { header } => assert_eq!(header.y, nodes[1].rect.y),
///     other => panic!("expected a swimlane, got {other:?}"),
/// }
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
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
///
/// # Examples
///
/// ```
/// use drawtui_core::{Item, Marker, Options, Point, convert};
///
/// // `input` holds two boxes, "a" and "b", and an edge "e" from a to b.
/// # let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
/// #   <mxCell id="a" value="API" vertex="1" parent="1">
/// #     <mxGeometry width="80" height="40" as="geometry"/></mxCell>
/// #   <mxCell id="b" value="DB" vertex="1" parent="1">
/// #     <mxGeometry x="160" width="80" height="40" as="geometry"/></mxCell>
/// #   <mxCell id="e" edge="1" parent="1" source="a" target="b">
/// #     <mxGeometry relative="1" as="geometry"/></mxCell>
/// # </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let Item::Edge(edge) = &pages[0].scene.items[2] else { panic!("an edge") };
/// assert_eq!(edge.source.as_deref(), Some("a"));
/// assert_eq!(edge.target.as_deref(), Some("b"));
/// // From the right border of a to the left border of b.
/// assert_eq!(edge.path, [Point::new(9, 1), Point::new(20, 1)]);
/// assert_eq!((edge.start, edge.end), (Marker::None, Marker::Arrow));
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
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
///
/// # Examples
///
/// ```
/// use drawtui_core::{Item, Marker, Options, convert};
///
/// let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
///   <mxCell id="e" style="startArrow=diamond;endArrow=none;" edge="1" parent="1">
///     <mxGeometry relative="1" as="geometry">
///       <mxPoint x="0" y="0" as="sourcePoint"/><mxPoint x="160" y="0" as="targetPoint"/>
///     </mxGeometry>
///   </mxCell>
/// </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let Item::Edge(edge) = &pages[0].scene.items[0] else { panic!("an edge") };
/// // Every arrow type but `none` draws the one arrowhead.
/// assert_eq!((edge.start, edge.end), (Marker::Arrow, Marker::None));
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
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
///
/// # Examples
///
/// ```
/// use drawtui_core::{Align, Item, Options, convert};
///
/// // An HTML label: <b>API</b><br>v2
/// let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
///   <mxCell id="a" value="&lt;b&gt;API&lt;/b&gt;&lt;br&gt;v2" style="html=1;" vertex="1" parent="1">
///     <mxGeometry width="80" height="60" as="geometry"/>
///   </mxCell>
/// </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let Item::Node(node) = &pages[0].scene.items[0] else { panic!("a node") };
/// let label = node.label.as_ref().expect("the box has a label");
/// let lines: Vec<String> = label
///     .lines
///     .iter()
///     .map(|line| line.iter().map(|span| span.text.as_str()).collect())
///     .collect();
/// assert_eq!(lines, ["API", "v2"]);
/// assert_eq!(label.align, Align::Center);
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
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
///
/// # Examples
///
/// ```
/// use drawtui_core::{Align, Item, Options, convert};
///
/// let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
///   <mxCell id="a" value="Notes" style="align=left;" vertex="1" parent="1">
///     <mxGeometry width="120" height="40" as="geometry"/>
///   </mxCell>
/// </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let Item::Node(node) = &pages[0].scene.items[0] else { panic!("a node") };
/// assert_eq!(node.label.as_ref().map(|label| label.align), Some(Align::Left));
/// assert_eq!(Align::default(), Align::Center);
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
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
///
/// # Examples
///
/// ```
/// use drawtui_core::{Item, Modifiers, Options, SpanKind, convert};
///
/// // An HTML label: <b>API</b> v2
/// let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
///   <mxCell id="a" value="&lt;b&gt;API&lt;/b&gt; v2" style="html=1;" vertex="1" parent="1">
///     <mxGeometry width="80" height="40" as="geometry"/>
///   </mxCell>
/// </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let Item::Node(node) = &pages[0].scene.items[0] else { panic!("a node") };
/// let spans = &node.label.as_ref().expect("a label").lines[0];
/// assert_eq!(spans[0].text, "API");
/// assert!(spans[0].style.modifiers.contains(Modifiers::BOLD));
/// assert_eq!(spans[0].kind, SpanKind::Text);
/// assert_eq!(spans[1].text, " v2");
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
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
///
/// # Examples
///
/// ```
/// use drawtui_core::{Item, Options, SpanKind, convert};
///
/// // An HTML label: Title<hr>Body
/// let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
///   <mxCell id="a" value="Title&lt;hr&gt;Body" style="html=1;" vertex="1" parent="1">
///     <mxGeometry width="80" height="60" as="geometry"/>
///   </mxCell>
/// </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let Item::Node(node) = &pages[0].scene.items[0] else { panic!("a node") };
/// let label = node.label.as_ref().expect("a label");
/// let kinds: Vec<SpanKind> = label.lines.iter().map(|line| line[0].kind).collect();
/// assert_eq!(kinds, [SpanKind::Text, SpanKind::Rule, SpanKind::Text]);
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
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
///
/// # Examples
///
/// ```
/// use drawtui_core::{Item, Modifiers, Options, convert};
///
/// // An HTML label: <i><a href="https://example.com/docs">docs</a></i>
/// let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
///   <mxCell id="a" style="html=1;" vertex="1" parent="1"
///     value="&lt;i&gt;&lt;a href=&quot;https://example.com/docs&quot;&gt;docs&lt;/a&gt;&lt;/i&gt;">
///     <mxGeometry width="80" height="40" as="geometry"/>
///   </mxCell>
/// </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let Item::Node(node) = &pages[0].scene.items[0] else { panic!("a node") };
/// let style = &node.label.as_ref().expect("a label").lines[0][0].style;
/// assert!(style.modifiers.contains(Modifiers::ITALIC));
/// assert_eq!(style.link.as_deref(), Some("https://example.com/docs"));
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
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
///
/// # Examples
///
/// ```
/// use drawtui_core::{Item, Options, Weight, convert};
///
/// let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
///   <mxCell id="a" value="A" style="strokeWidth=3;dashed=1;" vertex="1" parent="1">
///     <mxGeometry width="80" height="40" as="geometry"/>
///   </mxCell>
///   <mxCell id="b" value="B" style="strokeColor=none;" vertex="1" parent="1">
///     <mxGeometry x="160" width="80" height="40" as="geometry"/>
///   </mxCell>
/// </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let borders: Vec<_> = pages[0]
///     .scene
///     .items
///     .iter()
///     .filter_map(|item| if let Item::Node(node) = item { Some(node.border) } else { None })
///     .collect();
/// let heavy = borders[0].expect("a has a border");
/// assert_eq!((heavy.weight, heavy.dashed), (Weight::Heavy, true));
/// assert_eq!(borders[1], None);
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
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
///
/// # Examples
///
/// ```
/// use drawtui_core::{Options, RasterOptions, convert, raster, write_text};
///
/// let input = br#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
///   <mxCell id="a" value="Heavy" style="strokeWidth=3;" vertex="1" parent="1">
///     <mxGeometry width="80" height="40" as="geometry"/>
///   </mxCell>
/// </root></mxGraphModel>"#;
/// let pages = convert(input, &Options::default())?;
/// let grid = raster(&pages[0].scene, &RasterOptions::default());
/// assert_eq!(write_text(&grid), "┏━━━━━━━━┓\n┃ Heavy  ┃\n┗━━━━━━━━┛\n");
/// # Ok::<(), drawtui_core::DecodeError>(())
/// ```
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
///
/// # Examples
///
/// ```
/// use drawtui_core::Color;
///
/// // The colour to draw on a dark background, or None for the terminal's own.
/// fn on_dark(color: Color) -> Option<(u8, u8, u8)> {
///     match color {
///         Color::Rgb(r, g, b) => Some((r, g, b)),
///         Color::Adaptive { dark, .. } => Some(dark),
///         _ => None,
///     }
/// }
/// let pair = Color::Adaptive { light: (0, 0, 0), dark: (255, 255, 255) };
/// assert_eq!(on_dark(pair), Some((255, 255, 255)));
/// assert_eq!(on_dark(Color::Default), None);
///
/// // With the `serde` feature, colours are strings in JSON.
/// #[cfg(feature = "serde")]
/// assert_eq!(serde_json::to_value(Color::Rgb(255, 0, 0)).ok(), Some("#ff0000".into()));
/// ```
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
