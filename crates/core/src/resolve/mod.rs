//! resolve: a parsed page to a [`Model`], the diagram as draw.io means it.
//!
//! - Styles merge over draw.io's bundled stylesheet ([`style`]).
//! - Geometry becomes absolute, through groups, containers and layers, as
//!   draw.io's `mxGraphView.updateCellState` computes it.
//! - Hidden layers, `visible=0` cells and the children of collapsed cells
//!   are left out with their descendants, as draw.io leaves them out.
//! - Vertices are classified (Q5), labels become styled lines (Q4), colours
//!   get their dark-mode values (Q10).
//! - Edge ends follow draw.io's `getVisibleTerminal`: an end inside a
//!   collapsed container attaches to the container.
//!
//! Like parse, it never fails: what v1 cannot draw is reported as a
//! diagnostic. Walks are iterative, so a deep tree cannot overflow a Wasm
//! stack.

mod color;
mod html;
mod label;
pub(crate) mod model;
mod style;

use std::collections::HashMap;

use crate::grid::Modifiers;
use crate::parse::{Cell, Document, PxPoint};
use crate::{Diagnostic, DiagnosticCode, Marker, Severity};

use color::{AdaptiveColors, Paint, parse_paint};
pub(crate) use model::Model;
use model::{Edge, EdgeLabel, End, Item, Line, Port, PxRect, SpanStyle, Vertex, VertexKind};
use style::{CellStyle, Stylesheet};

/// Where a page sits in its file, for the `%page%`, `%pagenumber%` and
/// `%pagecount%` placeholders.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PageInfo<'a> {
    pub(crate) name: &'a str,
    /// From 0.
    pub(crate) index: usize,
    pub(crate) count: usize,
}

/// Resolves one parsed page.
pub(crate) fn resolve(doc: &Document, page: PageInfo<'_>) -> (Model, Vec<Diagnostic>) {
    let attribute = |name: &str| {
        doc.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    };
    let mode = AdaptiveColors::from_attribute(attribute("adaptiveColors"));
    let mut resolver = Resolver::new(doc, page, mode);
    let background =
        attribute("background").and_then(|value| resolver.paint_value(None, "background", value));
    resolver.ignored.math = attribute("math") == Some("1");
    resolver.ignored.page_shadow = attribute("shadow") == Some("1");
    resolver.walk();
    let items = resolver.items();
    let mut diagnostics = resolver.diagnostics;
    resolver.ignored.report(&mut diagnostics);
    let model = Model {
        adaptive: mode,
        background,
        items,
    };
    (model, diagnostics)
}

/// What resolve knows of a cell once its ancestors are done.
#[derive(Debug, Default, Clone)]
struct State {
    /// Drawn, as far as visibility goes: the cell and every ancestor are
    /// visible, and no ancestor is collapsed.
    shown: bool,
    /// The absolute position its children are placed from.
    origin: PxPoint,
    /// Merged, for vertices and edges.
    style: Option<CellStyle>,
    /// For a vertex placed along its parent edge: that edge. Such a vertex
    /// is the edge's label.
    on_edge: Option<usize>,
    /// Placed from an edge label, whose position is only known after
    /// layout.
    floating: bool,
    /// The nearest vertex above it that is drawn as a vertex.
    container: Option<usize>,
}

struct Resolver<'d> {
    doc: &'d Document,
    page: PageInfo<'d>,
    mode: AdaptiveColors,
    sheet: &'static Stylesheet,
    index: HashMap<&'d str, usize>,
    parent: Vec<Option<usize>>,
    children: Vec<Vec<usize>>,
    /// Every cell, parents before children, siblings in document order.
    order: Vec<usize>,
    states: Vec<State>,
    diagnostics: Vec<Diagnostic>,
    ignored: Ignored,
}

impl<'d> Resolver<'d> {
    fn new(doc: &'d Document, page: PageInfo<'d>, mode: AdaptiveColors) -> Self {
        let cells = &doc.cells;
        let index: HashMap<&str, usize> = cells
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id.as_str(), i))
            .collect();
        // parse kept only cells whose parents exist and form no cycle.
        let parent: Vec<Option<usize>> = cells
            .iter()
            .map(|c| c.parent.as_deref().and_then(|p| index.get(p).copied()))
            .collect();
        let mut children = vec![Vec::new(); cells.len()];
        let mut roots = Vec::new();
        for (i, p) in parent.iter().enumerate() {
            match p {
                Some(p) => children[*p].push(i),
                None => roots.push(i),
            }
        }
        // Pre-order, iteratively: draw.io's paint order.
        let mut order = Vec::with_capacity(cells.len());
        let mut stack: Vec<usize> = roots.into_iter().rev().collect();
        while let Some(i) = stack.pop() {
            order.push(i);
            stack.extend(children[i].iter().rev());
        }
        Self {
            doc,
            page,
            mode,
            sheet: Stylesheet::bundled(),
            index,
            parent,
            children,
            order,
            states: vec![State::default(); cells.len()],
            diagnostics: Vec::new(),
            ignored: Ignored::default(),
        }
    }

    fn cell(&self, i: usize) -> &'d Cell {
        &self.doc.cells[i]
    }

    /// Fills `states`, parents first.
    fn walk(&mut self) {
        for k in 0..self.order.len() {
            let i = self.order[k];
            let cell = self.cell(i);
            let p = self.parent[i];
            let parent = p.map(|p| (self.cell(p), &self.states[p]));
            let mut state = State {
                shown: cell.visible && parent.is_none_or(|(pc, ps)| ps.shown && !pc.collapsed),
                origin: parent.map(|(_, ps)| ps.origin).unwrap_or_default(),
                floating: parent.is_some_and(|(_, ps)| ps.floating || ps.on_edge.is_some()),
                container: p.and_then(|p| {
                    let (pc, ps) = (self.cell(p), &self.states[p]);
                    if pc.vertex && ps.on_edge.is_none() {
                        Some(p)
                    } else {
                        ps.container
                    }
                }),
                ..State::default()
            };
            if let (Some(geo), false) = (&cell.geometry, cell.edge) {
                let offset = geo.offset.unwrap_or_default();
                match parent {
                    Some((pc, _)) if geo.relative && pc.edge => state.on_edge = p,
                    Some((pc, _)) if geo.relative => {
                        let (w, h) = pc
                            .geometry
                            .as_ref()
                            .map_or((0.0, 0.0), |g| (g.width, g.height));
                        state.origin.x += geo.x * w + offset.x;
                        state.origin.y += geo.y * h + offset.y;
                    }
                    _ => {
                        state.origin.x += geo.x;
                        state.origin.y += geo.y;
                    }
                }
            }
            if cell.vertex || cell.edge {
                let mut style = CellStyle::merge(self.sheet, &cell.style, cell.edge);
                let parent_style = p.and_then(|p| self.states[p].style.as_ref());
                style.inherit_from(parent_style);
                state.style = Some(style);
            }
            self.states[i] = state;
        }
    }

    /// Builds the drawn vertices and edges in paint order.
    fn items(&mut self) -> Vec<Item> {
        let mut items = Vec::new();
        for k in 0..self.order.len() {
            let i = self.order[k];
            let cell = self.cell(i);
            let state = &self.states[i];
            if !state.shown || !(cell.vertex || cell.edge) {
                continue;
            }
            if state.floating {
                self.cell_error(
                    i,
                    DiagnosticCode::UnsupportedParent,
                    "it sits inside an edge label, which v1 cannot place; skipped".to_owned(),
                );
                continue;
            }
            if cell.vertex {
                if state.on_edge.is_none() {
                    let vertex = self.vertex(i);
                    items.push(Item::Vertex(vertex));
                }
            } else if let Some(edge) = self.edge(i) {
                items.push(Item::Edge(edge));
            }
        }
        items
    }

    fn style(&self, i: usize) -> &CellStyle {
        // Set for every vertex and edge by `walk`.
        static EMPTY: CellStyle = CellStyle::EMPTY;
        self.states[i].style.as_ref().unwrap_or(&EMPTY)
    }

    fn vertex(&mut self, i: usize) -> Vertex {
        let cell = self.cell(i);
        let style = self.style(i).clone();
        let (width, height) = cell
            .geometry
            .as_ref()
            .map_or((0.0, 0.0), |g| (g.width, g.height));
        let origin = self.states[i].origin;
        let shape = style.get("shape").unwrap_or("rect").to_owned();
        let mut stroke = self.line(i, &style);
        if shape == "tableRow" {
            // Rows are drawn by their cells.
            stroke = None;
        }
        let fill = self.paint(i, &style, "fillColor");
        let kind = self.classify(i, &style, &shape, stroke.is_some() || fill.is_some());
        let label = self.label(i, &style);
        self.ignored.count(&style, kind, label.is_some(), false);
        Vertex {
            id: cell.id.clone(),
            parent: self.states[i].container.map(|c| self.cell(c).id.clone()),
            bounds: PxRect {
                x: origin.x,
                y: origin.y,
                width,
                height,
            },
            kind,
            shape,
            stroke,
            fill,
            label,
            link: cell.link.clone(),
            properties: cell.properties.clone(),
        }
    }

    fn classify(&mut self, i: usize, style: &CellStyle, shape: &str, painted: bool) -> VertexKind {
        if shape == "swimlane" {
            return VertexKind::Swimlane {
                start_size: self.number(i, style, "startSize", 40.0),
                horizontal: !matches!(style.get("horizontal").map(str::trim), Some("0" | "false")),
            };
        }
        if shape == "image" || style.get("image").is_some_and(|v| !v.trim().is_empty()) {
            return VertexKind::Image;
        }
        if shape == "table" || style.flag("container") {
            return VertexKind::Container;
        }
        match shape {
            "label" | "rect" | "rectangle" | "partialRectangle" | "tableRow" | "ellipse" => {
                if !painted {
                    VertexKind::Text
                } else if shape == "ellipse" || style.flag("rounded") {
                    VertexKind::Rounded
                } else {
                    VertexKind::Rect
                }
            }
            _ => {
                self.cell_diagnostic(
                    i,
                    Severity::Warning,
                    DiagnosticCode::ShapeFallback,
                    format!("{shape} drawn as a rectangle"),
                );
                VertexKind::Fallback
            }
        }
    }

    fn edge(&mut self, i: usize) -> Option<Edge> {
        let cell = self.cell(i);
        let style = self.style(i).clone();
        let origin = self.states[i].origin;
        let at = |p: PxPoint| PxPoint {
            x: origin.x + p.x,
            y: origin.y + p.y,
        };
        let geometry = cell.geometry.as_ref();
        let exit = self.port(i, &style, "exit");
        let entry = self.port(i, &style, "entry");
        let source = self.end(
            i,
            "source",
            cell.source.as_deref(),
            geometry.and_then(|g| g.source_point).map(at),
            exit,
        );
        let target = self.end(
            i,
            "target",
            cell.target.as_deref(),
            geometry.and_then(|g| g.target_point).map(at),
            entry,
        );
        let (source, target) = (source?, target?);

        let mut labels = Vec::new();
        if let Some(label) = self.label(i, &style) {
            let relative = geometry.is_some_and(|g| g.relative);
            labels.push(EdgeLabel {
                id: cell.id.clone(),
                label,
                along: if relative {
                    geometry.map_or(0.0, |g| g.x)
                } else {
                    0.0
                },
                across: if relative {
                    geometry.map_or(0.0, |g| g.y)
                } else {
                    0.0
                },
                offset: geometry.and_then(|g| g.offset).unwrap_or_default(),
            });
        }
        for c in self.children[i].clone() {
            let child = self.cell(c);
            if !(child.vertex && self.states[c].shown && self.states[c].on_edge == Some(i)) {
                continue;
            }
            let child_style = self.style(c).clone();
            let label = self.label(c, &child_style);
            self.ignored
                .count(&child_style, VertexKind::Text, label.is_some(), false);
            if let (Some(label), Some(g)) = (label, &child.geometry) {
                labels.push(EdgeLabel {
                    id: child.id.clone(),
                    label,
                    along: g.x,
                    across: g.y,
                    offset: g.offset.unwrap_or_default(),
                });
            }
        }

        self.ignored
            .count(&style, VertexKind::Rect, !labels.is_empty(), true);
        let marker = |key: &str| match style.get(key).map(str::trim) {
            None | Some("") => Marker::None,
            Some(_) => Marker::Arrow,
        };
        Some(Edge {
            id: cell.id.clone(),
            parent: self.states[i].container.map(|c| self.cell(c).id.clone()),
            source,
            target,
            waypoints: geometry
                .map_or_else(Vec::new, |g| g.points.iter().copied().map(at).collect()),
            stroke: self.line(i, &style),
            start: marker("startArrow"),
            end: marker("endArrow"),
            labels,
            link: cell.link.clone(),
            properties: cell.properties.clone(),
        })
    }

    /// Resolves one end of edge `i`. `None` when the edge cannot be drawn,
    /// as draw.io does not draw an edge with an end on a hidden cell and no
    /// point to fall back on.
    fn end(
        &mut self,
        i: usize,
        which: &str,
        terminal: Option<&str>,
        point: Option<PxPoint>,
        port: Option<Port>,
    ) -> Option<End> {
        let Some(id) = terminal else {
            return point.map(End::Point);
        };
        let Some(&t) = self.index.get(id) else {
            let (severity, outcome) = match point {
                Some(_) => (Severity::Warning, "drawn loose"),
                None => (Severity::Error, "skipped"),
            };
            self.cell_diagnostic(
                i,
                severity,
                DiagnosticCode::MissingTerminal,
                format!("{which} {id:?} is not on the page; {outcome}"),
            );
            return point.map(End::Point);
        };
        match self.visible_terminal(t) {
            Some(v) if self.cell(v).edge => Some(End::Edge {
                id: self.cell(v).id.clone(),
            }),
            Some(v) => Some(End::Vertex {
                id: self.cell(v).id.clone(),
                port: if v == t { port } else { None },
            }),
            None => point.map(End::Point),
        }
    }

    /// The cell an edge end attaches to, as draw.io's
    /// `mxGraphView.getVisibleTerminal` finds it: the terminal, or its
    /// highest collapsed ancestor, or for a hidden terminal its nearest
    /// visible ancestor. `None` when that is a layer, the root, or a cell
    /// that is not drawn.
    fn visible_terminal(&self, terminal: usize) -> Option<usize> {
        let mut best = terminal;
        let mut current = Some(terminal);
        while let Some(c) = current {
            if !self.cell(best).visible || self.cell(c).collapsed {
                best = c;
            }
            current = self.parent[c];
        }
        let parent = self.parent[best]?;
        self.parent[parent]?;
        let cell = self.cell(best);
        let state = &self.states[best];
        let drawn =
            state.shown && !state.floating && state.on_edge.is_none() && (cell.vertex || cell.edge);
        drawn.then_some(best)
    }

    /// A fixed connection point, from `exitX`, `exitY`, `exitDx` and
    /// `exitDy` (or the `entry` keys). Both fractions must be set.
    fn port(&mut self, i: usize, style: &CellStyle, prefix: &str) -> Option<Port> {
        let x_key = format!("{prefix}X");
        let y_key = format!("{prefix}Y");
        if style.get(&x_key).is_none() || style.get(&y_key).is_none() {
            return None;
        }
        Some(Port {
            x: self.number(i, style, &x_key, 0.0),
            y: self.number(i, style, &y_key, 0.0),
            dx: self.number(i, style, &format!("{prefix}Dx"), 0.0),
            dy: self.number(i, style, &format!("{prefix}Dy"), 0.0),
        })
    }

    fn line(&mut self, i: usize, style: &CellStyle) -> Option<Line> {
        let color = self.paint(i, style, "strokeColor")?;
        Some(Line {
            color,
            width: self.number(i, style, "strokeWidth", 1.0),
            dashed: style.flag("dashed"),
        })
    }

    fn label(&mut self, i: usize, style: &CellStyle) -> Option<model::Label> {
        let cell = self.cell(i);
        let text = cell.value.as_deref()?;
        let text = if cell.placeholders {
            label::replace_placeholders(text, |name| self.placeholder(i, name))
        } else {
            text.to_owned()
        };
        let font_style = match style.number("fontStyle") {
            // Whole bits only, as draw.io reads them.
            Some(Ok(bits)) if bits >= 0.0 && bits < f64::from(u32::MAX) => bits as u32,
            _ => 0,
        };
        let base = SpanStyle {
            modifiers: Modifiers::from_font_style(font_style),
            color: self.paint(i, style, "fontColor").unwrap_or(Paint::Default),
            link: None,
        };
        label::build(&text, style, &base, self.mode)
    }

    /// The value of `%name%` in cell `i`'s label, as draw.io finds it: the
    /// cell's id or size, a property of the cell or its nearest ancestor
    /// that has it, then the page variables.
    fn placeholder(&self, i: usize, name: &str) -> Option<String> {
        let cell = self.cell(i);
        match name {
            "id" => return Some(cell.id.clone()),
            "width" | "height" if cell.vertex => {
                let g = cell.geometry.as_ref()?;
                let value = if name == "width" { g.width } else { g.height };
                return Some(value.to_string());
            }
            _ => {}
        }
        if !name.contains('{') {
            let mut current = Some(i);
            while let Some(c) = current {
                let cell = self.cell(c);
                if name == "link" && cell.link.is_some() {
                    return cell.link.clone();
                }
                if let Some((_, value)) = cell.properties.iter().find(|(k, _)| k == name) {
                    return Some(value.clone());
                }
                current = self.parent[c];
            }
        }
        label::page_variable(name, self.page.name, self.page.index + 1, self.page.count)
    }

    /// The colour of `key`, or `None` for no colour. A value that is not a
    /// colour is drawn in the default colour, with a warning.
    fn paint(&mut self, i: usize, style: &CellStyle, key: &str) -> Option<Paint> {
        let value = style.get(key)?;
        self.paint_value(Some(i), key, value)
    }

    fn paint_value(&mut self, i: Option<usize>, key: &str, value: &str) -> Option<Paint> {
        // draw.io's own colour keywords, which follow other cells.
        if matches!(value, "swimlane" | "indicated" | "inherit") {
            return Some(Paint::Default);
        }
        match parse_paint(value, self.mode) {
            Ok(paint) => paint,
            Err(()) => {
                let message =
                    format!("{key}={value:?} is not a colour; drawn in the default colour");
                match i {
                    Some(i) => self.cell_diagnostic(
                        i,
                        Severity::Warning,
                        DiagnosticCode::InvalidColor,
                        message,
                    ),
                    None => self.diagnostics.push(Diagnostic::new(
                        Severity::Warning,
                        DiagnosticCode::InvalidColor,
                        None,
                        message,
                    )),
                }
                Some(Paint::Default)
            }
        }
    }

    /// `key` as a number, or `default` when unset. A value that does not
    /// start with a number is read as `default`, with a warning.
    fn number(&mut self, i: usize, style: &CellStyle, key: &str, default: f64) -> f64 {
        match style.number(key) {
            None => default,
            Some(Ok(value)) => value,
            Some(Err(raw)) => {
                let message = format!("{key}={raw:?} is not a number; read as {default}");
                self.cell_diagnostic(i, Severity::Warning, DiagnosticCode::InvalidNumber, message);
                default
            }
        }
    }

    fn cell_diagnostic(
        &mut self,
        i: usize,
        severity: Severity,
        code: DiagnosticCode,
        message: String,
    ) {
        let id = self.cell(i).id.as_str();
        self.diagnostics
            .push(Diagnostic::new(severity, code, Some(id), message));
    }

    fn cell_error(&mut self, i: usize, code: DiagnosticCode, message: String) {
        self.cell_diagnostic(i, Severity::Error, code, message);
    }
}

/// Style properties v1 ignores, counted per page and reported once each.
#[derive(Debug, Default)]
struct Ignored {
    rotated: u32,
    flipped: u32,
    gradient: u32,
    shadow: u32,
    transparent: u32,
    sketch: u32,
    glass: u32,
    curved: u32,
    page_shadow: bool,
    math: bool,
}

impl Ignored {
    /// Counts what `style` asks for that v1 ignores. `horizontal=0` turns a
    /// label on its side, so it counts as a rotation when there is a label,
    /// except in a swimlane, whose title v1 lays horizontally by design.
    fn count(&mut self, style: &CellStyle, kind: VertexKind, labelled: bool, edge: bool) {
        let nonzero = |key: &str| style.number(key).is_some_and(|n| n.is_ok_and(|n| n != 0.0));
        let vertical_text = labelled
            && !matches!(kind, VertexKind::Swimlane { .. })
            && matches!(style.get("horizontal").map(str::trim), Some("0" | "false"));
        if nonzero("rotation") || vertical_text {
            self.rotated += 1;
        }
        if style.flag("flipH") || style.flag("flipV") {
            self.flipped += 1;
        }
        // Named styles such as `text` write `gradientColor=none`.
        let gradient = style.get("gradientColor").is_some_and(|value| {
            parse_paint(value, AdaptiveColors::None).is_ok_and(|paint| paint.is_some())
        });
        if gradient {
            self.gradient += 1;
        }
        if style.flag("shadow") {
            self.shadow += 1;
        }
        let opacities = ["opacity", "fillOpacity", "strokeOpacity", "textOpacity"];
        if opacities.iter().any(|key| {
            style
                .number(key)
                .is_some_and(|n| n.is_ok_and(|n| n < 100.0))
        }) {
            self.transparent += 1;
        }
        if style.flag("sketch") {
            self.sketch += 1;
        }
        if style.flag("glass") {
            self.glass += 1;
        }
        if edge && style.flag("curved") {
            self.curved += 1;
        }
    }

    fn report(&self, diagnostics: &mut Vec<Diagnostic>) {
        let mut warn = |code: DiagnosticCode, message: String| {
            diagnostics.push(Diagnostic::new(Severity::Warning, code, None, message));
        };
        let cells = |n: u32, one: &str, many: &str| {
            if n == 1 {
                format!("1 cell {one}")
            } else {
                format!("{n} cells {many}")
            }
        };
        if self.rotated > 0 {
            let what = cells(self.rotated, "is rotated", "are rotated");
            warn(
                DiagnosticCode::RotationIgnored,
                format!("{what}; drawn unrotated"),
            );
        }
        let counted = [
            (self.flipped, "is flipped", "are flipped", "drawn unflipped"),
            (
                self.gradient,
                "has a gradient",
                "have a gradient",
                "filled with its first colour",
            ),
            (
                self.shadow,
                "has a shadow",
                "have a shadow",
                "drawn without it",
            ),
            (
                self.transparent,
                "is partly transparent",
                "are partly transparent",
                "drawn opaque",
            ),
            (
                self.sketch,
                "uses the sketch style",
                "use the sketch style",
                "drawn plain",
            ),
            (
                self.glass,
                "has the glass effect",
                "have the glass effect",
                "drawn without it",
            ),
            (
                self.curved,
                "is a curved edge",
                "are curved edges",
                "drawn with straight segments",
            ),
        ];
        for (n, one, many, outcome) in counted {
            if n > 0 {
                let what = cells(n, one, many);
                warn(
                    DiagnosticCode::PropertyIgnored,
                    format!("{what}; {outcome}"),
                );
            }
        }
        if self.page_shadow {
            warn(
                DiagnosticCode::PropertyIgnored,
                "the page draws shadows; drawn without them".to_owned(),
            );
        }
        if self.math {
            warn(
                DiagnosticCode::PropertyIgnored,
                "the page typesets math; formulas show as their source".to_owned(),
            );
        }
    }
}

#[cfg(test)]
mod tests;
