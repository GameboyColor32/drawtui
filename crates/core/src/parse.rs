//! parse: one page's XML to a [`Document`], the cells exactly as written.
//!
//! Reads each `mxCell` with its geometry and points, and the `<object>` or
//! `<UserObject>` wrapper that carries its label and custom properties.
//! Splits style strings but does not interpret them; resolve does.
//!
//! Cells that cannot be placed are dropped with a diagnostic: no id, a
//! duplicate id, a missing parent, a parent cycle, too deep a nesting, or a
//! coordinate beyond the limit. Their descendants go with them.

use std::collections::{HashMap, HashSet};
use std::fmt;

use roxmltree::Node;

use crate::decode::{PageContent, RawPage, parse_xml};
use crate::{Diagnostic, DiagnosticCode, Limits, Severity};

/// A page's content as written, in document order, which is paint order.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Document {
    /// The `<mxGraphModel>` attributes, such as `background`, in order.
    pub(crate) attributes: Vec<(String, String)>,
    /// The cells that survived the checks, in document order.
    pub(crate) cells: Vec<Cell>,
}

/// One `mxCell`, merged with its `<object>` wrapper if it has one.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Cell {
    pub(crate) id: String,
    pub(crate) parent: Option<String>,
    /// The label: `value` on an `mxCell`, `label` on a wrapper. May be HTML.
    pub(crate) value: Option<String>,
    pub(crate) style: Style,
    pub(crate) vertex: bool,
    pub(crate) edge: bool,
    pub(crate) source: Option<String>,
    pub(crate) target: Option<String>,
    /// False for `visible="0"`.
    pub(crate) visible: bool,
    /// True for `collapsed="1"`: a folded container, whose children are
    /// hidden.
    pub(crate) collapsed: bool,
    pub(crate) geometry: Option<Geometry>,
    /// The wrapper's `link`.
    pub(crate) link: Option<String>,
    /// The wrapper's `placeholders="1"`: `%name%` in the label is replaced.
    pub(crate) placeholders: bool,
    /// The wrapper's other attributes, `tooltip` included, in order.
    pub(crate) properties: Vec<(String, String)>,
}

/// An `mxGeometry`, in draw.io pixels.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Geometry {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
    /// For an edge label: `x` and `y` are relative to the edge.
    pub(crate) relative: bool,
    pub(crate) source_point: Option<PxPoint>,
    pub(crate) target_point: Option<PxPoint>,
    /// Waypoints the author placed.
    pub(crate) points: Vec<PxPoint>,
    pub(crate) offset: Option<PxPoint>,
}

/// A point in draw.io pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct PxPoint {
    pub(crate) x: f64,
    pub(crate) y: f64,
}

/// A style string, split but not interpreted, in order.
#[derive(Debug, PartialEq)]
pub(crate) struct Style {
    /// False when the string starts with `;`, which tells draw.io to start
    /// from an empty style instead of the default vertex or edge style.
    pub(crate) defaults: bool,
    pub(crate) entries: Vec<StyleEntry>,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            defaults: true,
            entries: Vec::new(),
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum StyleEntry {
    /// A token without `=`: a named style such as `text` or `ellipse`.
    Named(String),
    /// A `key=value` token.
    Pair(String, String),
}

impl Style {
    /// Splits on `;`. A token without `=` is a named style, wherever it is;
    /// others split at their first `=`, since values such as data URIs may
    /// hold more.
    pub(crate) fn parse(style: &str) -> Self {
        let entries = style
            .split(';')
            .map(str::trim)
            .filter(|token| !token.is_empty())
            .map(|token| match token.split_once('=') {
                Some((key, value)) => {
                    StyleEntry::Pair(key.trim().to_owned(), value.trim().to_owned())
                }
                None => StyleEntry::Named(token.to_owned()),
            })
            .collect();
        Self {
            defaults: !style.starts_with(';'),
            entries,
        }
    }
}

impl fmt::Display for Style {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, entry) in self.entries.iter().enumerate() {
            if i > 0 || !self.defaults {
                f.write_str("; ")?;
            }
            match entry {
                StyleEntry::Named(name) => f.write_str(name)?,
                StyleEntry::Pair(key, value) => write!(f, "{key}={value}")?,
            }
        }
        Ok(())
    }
}

/// Parses one decoded page. Never fails: a page that cannot be read is empty,
/// with a diagnostic.
pub(crate) fn parse(page: &RawPage<'_>, limits: &Limits) -> (Document, Vec<Diagnostic>) {
    let mut reader = Reader {
        limits,
        diagnostics: Vec::new(),
        skipped: HashSet::new(),
    };
    let text = match &page.content {
        PageContent::Empty => return (Document::default(), reader.diagnostics),
        PageContent::Undecodable(reason) => {
            reader.page_error(DiagnosticCode::PageUndecodable, reason.clone());
            return (Document::default(), reader.diagnostics);
        }
        PageContent::Xml(text) => text,
    };
    let xml = match parse_xml(text, limits) {
        Ok(xml) => xml,
        Err(roxmltree::Error::NodesLimitReached) => {
            reader.page_error(
                DiagnosticCode::LimitExceeded,
                format!(
                    "page has more than {} XML nodes; skipped",
                    limits.max_xml_nodes
                ),
            );
            return (Document::default(), reader.diagnostics);
        }
        Err(err) => {
            reader.page_error(
                DiagnosticCode::PageUndecodable,
                format!("page XML is invalid: {err}"),
            );
            return (Document::default(), reader.diagnostics);
        }
    };
    let model = xml.root_element();
    if !model.has_tag_name("mxGraphModel") {
        reader.page_error(
            DiagnosticCode::PageUndecodable,
            format!(
                "page is a <{}>, not an <mxGraphModel>",
                model.tag_name().name()
            ),
        );
        return (Document::default(), reader.diagnostics);
    }

    let attributes = model
        .attributes()
        .map(|a| (a.name().to_owned(), a.value().to_owned()))
        .collect();
    let mut cells = Vec::new();
    let mut seen: u32 = 0;
    let mut over_limit: u64 = 0;
    let root = model.children().find(|n| n.has_tag_name("root"));
    for node in root
        .iter()
        .flat_map(Node::children)
        .filter(Node::is_element)
    {
        let (wrapper, cell) = match node.tag_name().name() {
            "mxCell" => (None, Some(node)),
            "object" | "UserObject" => (
                Some(node),
                node.children().find(|n| n.has_tag_name("mxCell")),
            ),
            _ => continue,
        };
        if seen >= limits.max_cells_per_page {
            over_limit += 1;
            continue;
        }
        seen += 1;
        if let Some(cell) = reader.cell(wrapper, cell) {
            cells.push(cell);
        }
    }
    if over_limit > 0 {
        reader.page_error(
            DiagnosticCode::LimitExceeded,
            format!(
                "page has more than {} cells; {over_limit} skipped",
                limits.max_cells_per_page
            ),
        );
    }
    let cells = reader.check_tree(cells);
    (Document { attributes, cells }, reader.diagnostics)
}

struct Reader<'l> {
    limits: &'l Limits,
    diagnostics: Vec<Diagnostic>,
    /// Ids of cells dropped while reading, so their children can say why.
    skipped: HashSet<String>,
}

impl Reader<'_> {
    fn page_error(&mut self, code: DiagnosticCode, message: String) {
        self.diagnostics
            .push(Diagnostic::new(Severity::Error, code, None, message));
    }

    fn cell_diagnostic(
        &mut self,
        severity: Severity,
        code: DiagnosticCode,
        id: &str,
        message: String,
    ) {
        self.diagnostics
            .push(Diagnostic::new(severity, code, Some(id), message));
    }

    fn cell(&mut self, wrapper: Option<Node<'_, '_>>, cell: Option<Node<'_, '_>>) -> Option<Cell> {
        let Some(id) = wrapper.or(cell).and_then(|n| n.attribute("id")) else {
            self.page_error(
                DiagnosticCode::MissingId,
                "a cell has no id; skipped".to_owned(),
            );
            return None;
        };
        let attr = |name: &str| cell.and_then(|c| c.attribute(name));
        let owned = |name: &str| attr(name).map(str::to_owned);

        let mut parsed = Cell {
            id: id.to_owned(),
            parent: owned("parent"),
            value: match wrapper {
                Some(w) => w.attribute("label").map(str::to_owned),
                None => owned("value"),
            },
            style: attr("style").map(Style::parse).unwrap_or_default(),
            vertex: attr("vertex") == Some("1"),
            edge: attr("edge") == Some("1"),
            source: owned("source"),
            target: owned("target"),
            visible: attr("visible") != Some("0"),
            collapsed: attr("collapsed") == Some("1"),
            ..Cell::default()
        };
        if let Some(w) = wrapper {
            for a in w.attributes() {
                match a.name() {
                    "id" | "label" => {}
                    "link" => parsed.link = Some(a.value().to_owned()),
                    "placeholders" => parsed.placeholders = a.value() == "1",
                    name => parsed
                        .properties
                        .push((name.to_owned(), a.value().to_owned())),
                }
            }
        }
        if let Some(node) = cell.and_then(|c| c.children().find(|n| n.has_tag_name("mxGeometry"))) {
            let Some(geometry) = self.geometry(node, id) else {
                self.skipped.insert(id.to_owned());
                return None;
            };
            parsed.geometry = Some(geometry);
        }
        Some(parsed)
    }

    /// `None` when a coordinate is beyond the limit, which drops the cell.
    fn geometry(&mut self, node: Node<'_, '_>, id: &str) -> Option<Geometry> {
        let mut geometry = Geometry {
            x: self.number(node, "x", id)?,
            y: self.number(node, "y", id)?,
            width: self.number(node, "width", id)?,
            height: self.number(node, "height", id)?,
            relative: node.attribute("relative") == Some("1"),
            ..Geometry::default()
        };
        for child in node.children().filter(Node::is_element) {
            match (child.tag_name().name(), child.attribute("as")) {
                ("mxPoint", Some("sourcePoint")) => {
                    geometry.source_point = Some(self.point(child, id)?)
                }
                ("mxPoint", Some("targetPoint")) => {
                    geometry.target_point = Some(self.point(child, id)?)
                }
                ("mxPoint", Some("offset")) => geometry.offset = Some(self.point(child, id)?),
                ("Array", Some("points")) => {
                    for point in child.children().filter(|n| n.has_tag_name("mxPoint")) {
                        geometry.points.push(self.point(point, id)?);
                    }
                }
                _ => {}
            }
        }
        Some(geometry)
    }

    fn point(&mut self, node: Node<'_, '_>, id: &str) -> Option<PxPoint> {
        Some(PxPoint {
            x: self.number(node, "x", id)?,
            y: self.number(node, "y", id)?,
        })
    }

    /// A missing number is 0, as in draw.io. An unreadable one is 0 with a
    /// warning; one beyond the coordinate limit drops the cell.
    fn number(&mut self, node: Node<'_, '_>, name: &str, id: &str) -> Option<f64> {
        let Some(raw) = node.attribute(name) else {
            return Some(0.0);
        };
        match raw.trim().parse::<f64>() {
            Ok(value) if value.is_finite() => {
                if value.abs() <= self.limits.max_coordinate {
                    Some(value)
                } else {
                    let message = format!(
                        "{name}={raw} is beyond the coordinate limit of {}; skipped",
                        self.limits.max_coordinate
                    );
                    self.cell_diagnostic(
                        Severity::Error,
                        DiagnosticCode::LimitExceeded,
                        id,
                        message,
                    );
                    None
                }
            }
            _ => {
                let message = format!("{name}={raw:?} is not a number; read as 0");
                self.cell_diagnostic(
                    Severity::Warning,
                    DiagnosticCode::InvalidNumber,
                    id,
                    message,
                );
                Some(0.0)
            }
        }
    }

    /// Keeps the cells whose parent chain reaches a root within the depth
    /// limit, in document order. Iterative, so a long chain cannot overflow a
    /// Wasm stack.
    fn check_tree(&mut self, cells: Vec<Cell>) -> Vec<Cell> {
        #[derive(Clone, Copy)]
        enum Status {
            Unvisited,
            Visiting,
            Kept(u32),
            Dropped,
        }

        let mut drops: Vec<Option<(DiagnosticCode, String)>> =
            (0..cells.len()).map(|_| None).collect();
        let mut index: HashMap<&str, usize> = HashMap::with_capacity(cells.len());
        for (i, cell) in cells.iter().enumerate() {
            if index.contains_key(cell.id.as_str()) {
                drops[i] = Some((
                    DiagnosticCode::DuplicateId,
                    "an earlier cell has the same id; skipped".to_owned(),
                ));
            } else {
                index.insert(&cell.id, i);
            }
        }
        let mut status: Vec<Status> = drops
            .iter()
            .map(|d| {
                if d.is_some() {
                    Status::Dropped
                } else {
                    Status::Unvisited
                }
            })
            .collect();

        let max_depth = self.limits.max_depth;
        let mut path = Vec::new();
        for start in 0..cells.len() {
            if !matches!(status[start], Status::Unvisited) {
                continue;
            }
            // Walk up until a cell whose fate is known. `above` is the depth
            // of the parent of the last cell on `path`, or None if that
            // parent was dropped.
            let mut current = start;
            let mut above: Option<u32>;
            loop {
                match status[current] {
                    Status::Kept(depth) => {
                        above = Some(depth);
                        break;
                    }
                    Status::Dropped => {
                        above = None;
                        break;
                    }
                    Status::Visiting => {
                        let from = path.iter().position(|&c| c == current).unwrap_or(0);
                        for &c in &path[from..] {
                            status[c] = Status::Dropped;
                            drops[c] = Some((
                                DiagnosticCode::ParentCycle,
                                "its chain of parents loops back to it; skipped".to_owned(),
                            ));
                        }
                        path.truncate(from);
                        above = None;
                        break;
                    }
                    Status::Unvisited => match cells[current].parent.as_deref() {
                        None => {
                            status[current] = Status::Kept(0);
                            above = Some(0);
                            break;
                        }
                        Some(parent) => match index.get(parent) {
                            Some(&p) => {
                                status[current] = Status::Visiting;
                                path.push(current);
                                current = p;
                            }
                            None => {
                                let how = if self.skipped.contains(parent) {
                                    "was skipped"
                                } else {
                                    "does not exist"
                                };
                                status[current] = Status::Dropped;
                                drops[current] = Some((
                                    DiagnosticCode::MissingParent,
                                    format!("parent {parent:?} {how}; skipped"),
                                ));
                                above = None;
                                break;
                            }
                        },
                    },
                }
            }
            while let Some(c) = path.pop() {
                above = match above {
                    Some(depth) if depth < max_depth => {
                        status[c] = Status::Kept(depth + 1);
                        Some(depth + 1)
                    }
                    Some(_) => {
                        status[c] = Status::Dropped;
                        drops[c] = Some((
                            DiagnosticCode::LimitExceeded,
                            format!("nested more than {max_depth} levels deep; skipped"),
                        ));
                        None
                    }
                    None => {
                        status[c] = Status::Dropped;
                        let parent = cells[c].parent.as_deref().unwrap_or_default();
                        drops[c] = Some((
                            DiagnosticCode::MissingParent,
                            format!("parent {parent:?} was skipped; skipped"),
                        ));
                        None
                    }
                };
            }
        }

        drop(index);
        let mut kept = Vec::with_capacity(cells.len());
        for (cell, drop) in cells.into_iter().zip(drops) {
            match drop {
                Some((code, message)) => {
                    self.cell_diagnostic(Severity::Error, code, &cell.id, message)
                }
                None => kept.push(cell),
            }
        }
        kept
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::*;

    fn page(xml: &str) -> RawPage<'_> {
        RawPage {
            id: None,
            name: "P".to_owned(),
            content: PageContent::Xml(Cow::Borrowed(xml)),
        }
    }

    fn model(cells: &str) -> String {
        format!("<mxGraphModel><root>{cells}</root></mxGraphModel>")
    }

    fn run(cells: &str, limits: &Limits) -> (Vec<String>, Vec<String>) {
        let xml = model(cells);
        let (doc, diagnostics) = parse(&page(&xml), limits);
        (
            doc.cells.into_iter().map(|c| c.id).collect(),
            diagnostics.iter().map(ToString::to_string).collect(),
        )
    }

    const BASE: &str = r#"<mxCell id="0"/><mxCell id="1" parent="0"/>"#;

    #[test]
    fn style_splits_named_and_pairs() {
        let style = Style::parse(" text;html=1;; image=data:x,a=b ;ellipse");
        assert_eq!(
            style.entries,
            [
                StyleEntry::Named("text".into()),
                StyleEntry::Pair("html".into(), "1".into()),
                StyleEntry::Pair("image".into(), "data:x,a=b".into()),
                StyleEntry::Named("ellipse".into()),
            ]
        );
        assert_eq!(style.to_string(), "text; html=1; image=data:x,a=b; ellipse");
        assert!(style.defaults);
        assert!(Style::parse("").entries.is_empty());
        assert!(Style::parse("").defaults);
    }

    #[test]
    fn leading_semicolon_drops_the_defaults() {
        let style = Style::parse(";rounded=1");
        assert!(!style.defaults);
        assert_eq!(style.to_string(), "; rounded=1");
        assert!(
            Style::parse(" ;x=1").defaults,
            "only a first character counts"
        );
    }

    #[test]
    fn reads_a_vertex_with_geometry() {
        let xml = model(&format!(
            r#"{BASE}<mxCell id="2" value="Hi" style="rounded=1" vertex="1" parent="1" visible="0" collapsed="1">
                 <mxGeometry x="10" y="-20.5" width="120" height="60" as="geometry"/>
               </mxCell>"#
        ));
        let (doc, diagnostics) = parse(&page(&xml), &Limits::default());
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let cell = &doc.cells[2];
        assert_eq!(cell.value.as_deref(), Some("Hi"));
        assert!(cell.vertex && !cell.edge && !cell.visible && cell.collapsed);
        let g = cell.geometry.as_ref().unwrap();
        assert_eq!((g.x, g.y, g.width, g.height), (10.0, -20.5, 120.0, 60.0));
    }

    #[test]
    fn reads_edge_points() {
        let xml = model(&format!(
            r#"{BASE}<mxCell id="e" edge="1" parent="1" source="a" target="b">
                 <mxGeometry relative="1" as="geometry">
                   <mxPoint x="1" y="2" as="sourcePoint"/>
                   <mxPoint x="3" y="4" as="targetPoint"/>
                   <Array as="points"><mxPoint x="5" y="6"/><mxPoint x="7"/></Array>
                   <mxPoint x="-8" y="9" as="offset"/>
                 </mxGeometry>
               </mxCell>"#
        ));
        let (doc, _) = parse(&page(&xml), &Limits::default());
        let cell = &doc.cells[2];
        assert!(cell.edge);
        assert_eq!(
            (cell.source.as_deref(), cell.target.as_deref()),
            (Some("a"), Some("b"))
        );
        let g = cell.geometry.as_ref().unwrap();
        assert!(g.relative);
        let p = |x, y| PxPoint { x, y };
        assert_eq!(g.source_point, Some(p(1.0, 2.0)));
        assert_eq!(g.target_point, Some(p(3.0, 4.0)));
        assert_eq!(g.points, [p(5.0, 6.0), p(7.0, 0.0)]);
        assert_eq!(g.offset, Some(p(-8.0, 9.0)));
    }

    #[test]
    fn object_wrapper_carries_label_and_properties() {
        let xml = model(&format!(
            r#"{BASE}<object id="2" label="%owner%" owner="Ana" link="https://x" placeholders="1" tooltip="t">
                 <mxCell style="text" vertex="1" parent="1"/>
               </object>
               <UserObject id="3" label="u"><mxCell vertex="1" parent="1"/></UserObject>"#
        ));
        let (doc, diagnostics) = parse(&page(&xml), &Limits::default());
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let cell = &doc.cells[2];
        assert_eq!(cell.id, "2");
        assert_eq!(cell.value.as_deref(), Some("%owner%"));
        assert_eq!(cell.link.as_deref(), Some("https://x"));
        assert!(cell.placeholders);
        assert_eq!(
            cell.properties,
            [
                ("owner".into(), "Ana".into()),
                ("tooltip".into(), "t".into())
            ]
        );
        assert_eq!(doc.cells[3].value.as_deref(), Some("u"));
    }

    #[test]
    fn broken_tree_cells_are_dropped_with_their_descendants() {
        let cells = format!(
            r#"{BASE}
            <mxCell id="ok" parent="1"/>
            <mxCell id="ok" parent="1"/>
            <mxCell id="orphan" parent="nowhere"/>
            <mxCell id="orphan-child" parent="orphan"/>
            <mxCell id="a" parent="b"/><mxCell id="b" parent="a"/>
            <mxCell id="a-child" parent="a"/>
            <mxCell id="self" parent="self"/>
            <mxCell parent="1"/>"#
        );
        let (ids, diagnostics) = run(&cells, &Limits::default());
        assert_eq!(ids, ["0", "1", "ok"]);
        assert_eq!(
            diagnostics,
            [
                "error[missing-id]: a cell has no id; skipped",
                "error[duplicate-id] cell ok: an earlier cell has the same id; skipped",
                r#"error[missing-parent] cell orphan: parent "nowhere" does not exist; skipped"#,
                r#"error[missing-parent] cell orphan-child: parent "orphan" was skipped; skipped"#,
                "error[parent-cycle] cell a: its chain of parents loops back to it; skipped",
                "error[parent-cycle] cell b: its chain of parents loops back to it; skipped",
                r#"error[missing-parent] cell a-child: parent "a" was skipped; skipped"#,
                "error[parent-cycle] cell self: its chain of parents loops back to it; skipped",
            ]
        );
    }

    #[test]
    fn children_may_come_before_their_parents() {
        let cells = r#"<mxCell id="2" parent="1"/><mxCell id="1" parent="0"/><mxCell id="0"/>"#;
        let (ids, diagnostics) = run(cells, &Limits::default());
        assert_eq!(ids, ["2", "1", "0"]);
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn depth_limit() {
        let cells = format!(r#"{BASE}<mxCell id="2" parent="1"/><mxCell id="3" parent="2"/>"#);
        let (ids, diagnostics) = run(&cells, &Limits::default().with_max_depth(2));
        assert_eq!(ids, ["0", "1", "2"]);
        assert_eq!(
            diagnostics,
            ["error[limit-exceeded] cell 3: nested more than 2 levels deep; skipped"]
        );
    }

    #[test]
    fn long_chains_do_not_recurse() {
        let mut cells = String::from(r#"<mxCell id="0"/>"#);
        for i in 1..20_000 {
            cells.push_str(&format!(r#"<mxCell id="{i}" parent="{}"/>"#, i - 1));
        }
        let limits = Limits::default().with_max_depth(u32::MAX);
        let (ids, diagnostics) = run(&cells, &limits);
        assert_eq!(ids.len(), 20_000);
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn numbers() {
        let cells = format!(
            r#"{BASE}
            <mxCell id="bad" parent="1"><mxGeometry x="abc" y="NaN" as="geometry"/></mxCell>
            <mxCell id="far" parent="1"><mxGeometry x="2e6" as="geometry"/></mxCell>
            <mxCell id="far-child" parent="far"/>"#
        );
        let (ids, diagnostics) = run(&cells, &Limits::default());
        assert_eq!(ids, ["0", "1", "bad"]);
        assert_eq!(
            diagnostics,
            [
                r#"warning[invalid-number] cell bad: x="abc" is not a number; read as 0"#,
                r#"warning[invalid-number] cell bad: y="NaN" is not a number; read as 0"#,
                "error[limit-exceeded] cell far: x=2e6 is beyond the coordinate limit of 1000000; skipped",
                r#"error[missing-parent] cell far-child: parent "far" was skipped; skipped"#,
            ]
        );
    }

    #[test]
    fn cell_limit_skips_the_rest_with_one_diagnostic() {
        let cells = format!(r#"{BASE}<mxCell id="2" parent="1"/><mxCell id="3" parent="1"/>"#);
        let (ids, diagnostics) = run(&cells, &Limits::default().with_max_cells_per_page(3));
        assert_eq!(ids, ["0", "1", "2"]);
        assert_eq!(
            diagnostics,
            ["error[limit-exceeded]: page has more than 3 cells; 1 skipped"]
        );
    }

    #[test]
    fn unreadable_pages_are_empty_with_a_diagnostic() {
        let cases = [
            (
                PageContent::Undecodable("bad base64".into()),
                "error[page-undecodable]: bad base64",
            ),
            (
                PageContent::Xml("<mxGraphModel>".into()),
                "error[page-undecodable]: page XML is invalid",
            ),
            (
                PageContent::Xml("<svg/>".into()),
                "error[page-undecodable]: page is a <svg>, not an <mxGraphModel>",
            ),
        ];
        for (content, expected) in cases {
            let page = RawPage {
                id: None,
                name: "P".into(),
                content,
            };
            let (doc, diagnostics) = parse(&page, &Limits::default());
            assert_eq!(doc, Document::default());
            assert_eq!(diagnostics.len(), 1);
            assert!(
                diagnostics[0].to_string().starts_with(expected),
                "{}",
                diagnostics[0]
            );
        }
    }
}
