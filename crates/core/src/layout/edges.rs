//! Edges, once the nodes are placed: ports, routes (Q8) and labels.
//!
//! Each end becomes a set of cells the route may start or stop at. An end
//! on a node may use any cell of the node's border except the corners, each
//! costing its distance from the middle of its side, so the router picks the
//! side and the cell; a connection point fixes one cell. An end on another
//! edge may join anywhere along that edge's route, and a loose end sits at
//! its fitted point. Edges route in document order, those ending on edges
//! last, so the route they join exists.
//!
//! Routes may run up to [`MARGIN`] cells around the page; the page then
//! grows, and everything moves right and down to make room.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::route::{Area, Bounds, Cell, Dir, GridRouter, Obstacles, Request, Router};
use super::{Settings, Shape, color, text, to_u16};
use crate::parse::PxPoint;
use crate::resolve::model::{self, End, Port, PxRect};
use crate::{
    Align, Diagnostic, DiagnosticCode, Edge, Label, Limits, Marker, Node, NodeKind, Point, Rect,
    Severity, Stroke, Weight,
};

/// The routing work a page may spend, as a multiple of
/// [`Limits::max_router_steps_per_edge`]. Edges past it are drawn straight.
const ROUTE_FACTOR: u64 = 32;

/// Columns and rows routes may use around each side of the page.
const MARGIN: u32 = 2;

/// How far, in cells, an edge label may move from its place on the route.
const LABEL_REACH: i64 = 6;

/// How far, in cells, a loose end or a waypoint inside a box moves to get
/// out of it.
const POINT_REACH: u32 = 3;

/// Where an edge's own points sit in the list of points fitted with the
/// boxes: its waypoints, and its loose ends.
pub(super) struct EdgePoints {
    waypoints: Range<usize>,
    source: Option<usize>,
    target: Option<usize>,
}

impl EdgePoints {
    /// Appends `edge`'s waypoints and loose ends to `points`.
    pub(super) fn collect(edge: &model::Edge, points: &mut Vec<PxPoint>) -> Self {
        let start = points.len();
        points.extend(edge.waypoints.iter().copied());
        let waypoints = start..points.len();
        let mut loose = |end: &End| match end {
            End::Point(point) => {
                points.push(*point);
                Some(points.len() - 1)
            }
            _ => None,
        };
        let source = loose(&edge.source);
        let target = loose(&edge.target);
        Self {
            waypoints,
            source,
            target,
        }
    }
}

/// What the edge stage needs from the node stage.
pub(super) struct Input<'a, 'm> {
    /// The edges to lay out, in document order.
    pub(super) edges: &'a [&'m model::Edge],
    /// Each edge's points, in the same order.
    pub(super) points: &'a [EdgePoints],
    /// Where every fitted point landed, in cells.
    pub(super) cells: &'a [(u64, u64)],
    pub(super) boxes: &'a [Shape<'m>],
    pub(super) box_of: &'a BTreeMap<&'m str, usize>,
    /// Each box's nearest enclosing box.
    pub(super) parents: &'a [Option<usize>],
    /// Each box's rectangle, ghosts included.
    pub(super) rects: &'a [Rect],
    /// Each box's node, `None` for a box that draws nothing.
    pub(super) nodes: &'a [Option<Node>],
    /// The page before edges, in cells.
    pub(super) size: (u64, u64),
    pub(super) max_width: Option<u16>,
    pub(super) settings: &'a Settings,
    pub(super) limits: &'a Limits,
}

/// The edges laid out, and how the page changed to hold them.
pub(super) struct Output {
    /// One per input edge; `None` for an edge left out.
    pub(super) edges: Vec<Option<Edge>>,
    /// How far every node moves right and down.
    pub(super) shift: (u16, u16),
    /// The page's new size.
    pub(super) size: (u64, u64),
}

/// Where an end attaches, in routing cells.
enum Spot {
    /// On a box, at a connection point or anywhere on its border.
    Node(usize, Option<Port>),
    /// At a loose point.
    Cell(Cell),
    /// On another edge's route.
    Path(Vec<Cell>),
}

/// A route found for one edge.
struct Routed {
    cells: Vec<Cell>,
    open: Vec<u32>,
}

/// Lays out every edge of the page.
pub(super) fn lay_out(input: &Input, diagnostics: &mut Vec<Diagnostic>) -> Output {
    let (width, height) = input.size;
    if input.edges.is_empty() {
        return Output {
            edges: Vec::new(),
            shift: (0, 0),
            size: input.size,
        };
    }
    // Room around the page, within u16, the maximum width and the cells
    // limit.
    let room = |side: u64, most: u64| {
        u32::try_from(most.saturating_sub(side) / 2)
            .unwrap_or(MARGIN)
            .min(MARGIN)
    };
    let mut mx = room(
        width,
        input.max_width.map_or(u64::from(u16::MAX), u64::from),
    );
    let mut my = room(height, u64::from(u16::MAX));
    let cells =
        |mx: u32, my: u32| (width + 2 * u64::from(mx)).saturating_mul(height + 2 * u64::from(my));
    if cells(mx, my) > input.limits.max_output_cells {
        (mx, my) = (0, 0);
    }
    // Both fit in u32: the page is within u16 on each side.
    let grid_w = u32::try_from(width).unwrap_or(0) + 2 * mx;
    let grid_h = u32::try_from(height).unwrap_or(0) + 2 * my;
    let mut stage = Stage {
        input,
        obstacles: Obstacles::new(grid_w, grid_h),
        margin: (mx, my),
        router: GridRouter::default(),
        routes: Vec::new(),
    };
    stage.add_nodes();

    let edge_of: BTreeMap<&str, usize> = input
        .edges
        .iter()
        .enumerate()
        .map(|(k, e)| (e.id.as_str(), k))
        .collect();
    stage.routes = (0..input.edges.len()).map(|_| None).collect();
    let joins = |e: &model::Edge| {
        matches!(e.source, End::Edge { .. }) || matches!(e.target, End::Edge { .. })
    };
    let order: Vec<usize> = (0..input.edges.len())
        .filter(|&k| !joins(input.edges[k]))
        .chain((0..input.edges.len()).filter(|&k| joins(input.edges[k])))
        .collect();
    for k in order {
        if let Some(routed) = stage.route(k, &edge_of, diagnostics) {
            if input.edges[k].stroke.is_some() {
                stage.obstacles.mark(&routed.cells);
            }
            stage.routes[k] = Some(routed);
        }
    }

    let labels = stage.labels(diagnostics);
    stage.finish(labels)
}

/// The edge stage's working state.
struct Stage<'a, 'b, 'm> {
    input: &'a Input<'b, 'm>,
    obstacles: Obstacles,
    margin: (u32, u32),
    router: GridRouter,
    routes: Vec<Option<Routed>>,
}

impl Stage<'_, '_, '_> {
    /// A Scene rectangle in routing cells.
    fn bounds(&self, rect: Rect) -> Bounds {
        let (mx, my) = self.margin;
        let x0 = u32::from(rect.x) + mx;
        let y0 = u32::from(rect.y) + my;
        Bounds {
            x0,
            y0,
            x1: x0 + u32::from(rect.width),
            y1: y0 + u32::from(rect.height),
        }
    }

    /// Every box as an obstacle, in paint order, so a box's index is its
    /// node's index in [`Obstacles`].
    fn add_nodes(&mut self) {
        for (i, rect) in self.input.rects.iter().enumerate() {
            let node = self.input.nodes[i].as_ref();
            let solid = node.is_some_and(|n| n.border.is_some() || n.fill.is_some());
            let label = node.and_then(|n| n.label.as_ref());
            // Lines keep off the text; edge labels off the whole rectangle.
            let text = label.and_then(text::painted_bounds).map(|r| self.bounds(r));
            let (separator, header) = match node.map(|n| (n.kind, n.rect)) {
                Some((NodeKind::Swimlane { header }, lane)) => (
                    separator(lane, header).map(|r| self.bounds(r)),
                    (header.width > 0 && header.height > 0).then(|| self.bounds(header)),
                ),
                _ => (None, None),
            };
            let area = Area {
                bounds: self.bounds(*rect),
                separator,
                header,
                parent: self.input.parents[i].and_then(|p| u32::try_from(p).ok()),
            };
            self.obstacles.add(area, solid, text);
            if let Some(label) = label {
                self.obstacles.reserve(self.bounds(label.rect));
            }
        }
    }

    /// The routing cell of a fitted point, inside the grid.
    fn point_cell(&self, index: usize) -> Option<Cell> {
        let &(x, y) = self.input.cells.get(index)?;
        let (mx, my) = self.margin;
        let x = u32::try_from(x).unwrap_or(u32::MAX).saturating_add(mx);
        let y = u32::try_from(y).unwrap_or(u32::MAX).saturating_add(my);
        let last_x = self.obstacles.width().checked_sub(1)?;
        let last_y = self.obstacles.height().checked_sub(1)?;
        self.obstacles.cell(x.min(last_x), y.min(last_y))
    }

    fn spot(
        &self,
        end: &End,
        point: Option<usize>,
        edge_of: &BTreeMap<&str, usize>,
    ) -> Option<Spot> {
        match end {
            End::Vertex { id, port } => {
                let &b = self.input.box_of.get(id.as_str())?;
                Some(Spot::Node(b, *port))
            }
            End::Point(_) => self.point_cell(point?).map(Spot::Cell),
            End::Edge { id } => {
                let route = self.routes.get(*edge_of.get(id.as_str())?)?.as_ref()?;
                Some(Spot::Path(join_cells(&route.cells)))
            }
        }
    }

    /// The nodes whose inside the route may use: around each end.
    fn open(&self, spot: &Spot, out: &mut Vec<u32>) {
        match spot {
            Spot::Node(b, _) => {
                if let Ok(b) = u32::try_from(*b) {
                    out.extend(self.obstacles.ancestors(b));
                }
            }
            Spot::Cell(cell) => out.extend(self.obstacles.containers_at(*cell)),
            Spot::Path(cells) => {
                if let Some(&middle) = cells.get(cells.len() / 2) {
                    out.extend(self.obstacles.containers_at(middle));
                }
            }
        }
    }

    /// The cells an end may use, each with its extra cost. `side` picks one
    /// side of a node, for loops back to the same node.
    fn candidates(&self, spot: &Spot, open: &[u32], side: Option<Side>) -> Vec<(Cell, u32)> {
        match spot {
            Spot::Node(b, port) => {
                let bounds = self.bounds(self.input.rects[*b]);
                let px = self.input.boxes[*b].vertex.bounds;
                let cells: Vec<(u32, u32, u32)> = match (port, side) {
                    (Some(port), _) => fixed_port(bounds, px, *port).into_iter().collect(),
                    (None, Some(side)) => side_cells(bounds, side),
                    (None, None) => Side::ALL
                        .iter()
                        .flat_map(|&side| side_cells(bounds, side))
                        .collect(),
                };
                let mut unique: BTreeMap<Cell, u32> = BTreeMap::new();
                for (x, y, cost) in cells {
                    if let Some(cell) = self.obstacles.cell(x, y) {
                        let entry = unique.entry(cell).or_insert(cost);
                        *entry = (*entry).min(cost);
                    }
                }
                unique.into_iter().collect()
            }
            Spot::Cell(cell) => vec![(self.free_near(*cell, open).unwrap_or(*cell), 0)],
            Spot::Path(cells) => cells.iter().map(|&c| (c, 0)).collect(),
        }
    }

    /// The nearest cell to `cell` a route may enter, within
    /// [`POINT_REACH`]; `cell` itself when it is free.
    fn free_near(&self, cell: Cell, open: &[u32]) -> Option<Cell> {
        let (x, y) = self.obstacles.xy(cell);
        for d in 0..=POINT_REACH {
            for dy in -i64::from(d)..=i64::from(d) {
                let rest = i64::from(d) - dy.abs();
                for dx in [-rest, rest] {
                    let nx = u32::try_from(i64::from(x) + dx).ok();
                    let ny = u32::try_from(i64::from(y) + dy).ok();
                    if let (Some(nx), Some(ny)) = (nx, ny)
                        && let Some(c) = self.obstacles.cell(nx, ny)
                        && self.obstacles.cost(c, open).is_some()
                    {
                        return Some(c);
                    }
                    if rest == 0 {
                        break;
                    }
                }
            }
        }
        None
    }

    /// Routes edge `k`, or reports why it cannot be drawn.
    fn route(
        &mut self,
        k: usize,
        edge_of: &BTreeMap<&str, usize>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<Routed> {
        let edge = self.input.edges[k];
        let points = &self.input.points[k];
        let source = self.spot(&edge.source, points.source, edge_of);
        let target = self.spot(&edge.target, points.target, edge_of);
        let (Some(source), Some(target)) = (source, target) else {
            let on_edge =
                matches!(edge.source, End::Edge { .. }) || matches!(edge.target, End::Edge { .. });
            diagnostics.push(Diagnostic::new(
                Severity::Error,
                DiagnosticCode::EdgeUnrouted,
                Some(&edge.id),
                if on_edge {
                    "it ends on an edge that has no route; skipped"
                } else {
                    "an end has no place on the page; skipped"
                },
            ));
            return None;
        };
        let mut open = Vec::new();
        self.open(&source, &mut open);
        self.open(&target, &mut open);
        open.sort_unstable();
        open.dedup();

        // A loop back to the same node leaves on the right and comes back
        // on top, as draw.io draws it.
        let looped = matches!((&source, &target), (Spot::Node(a, _), Spot::Node(b, _)) if a == b);
        let (from_side, to_side) = if looped {
            (Some(Side::Right), Some(Side::Top))
        } else {
            (None, None)
        };
        let starts = self.candidates(&source, &open, from_side);
        let mut goals = self.candidates(&target, &open, to_side);
        goals.retain(|goal| !starts.iter().any(|start| start.0 == goal.0));
        let via: Vec<Cell> = points
            .waypoints
            .clone()
            .filter_map(|i| self.point_cell(i))
            .filter_map(|cell| self.free_near(cell, &open))
            .collect();

        let per_edge = self.input.limits.max_router_steps_per_edge;
        let budget = u64::from(per_edge)
            .saturating_mul(ROUTE_FACTOR)
            .saturating_sub(self.router.spent());
        let request = Request {
            starts,
            via,
            goals,
            open,
            max_steps: u32::try_from(budget).unwrap_or(u32::MAX).min(per_edge),
        };
        let found =
            if request.starts.is_empty() || request.goals.is_empty() || request.max_steps == 0 {
                None
            } else {
                self.router.route(&request, &self.obstacles)
            };
        let cells = match found {
            Some(cells) => cells,
            None => {
                let Some(cells) = straight(&self.obstacles, &request.starts, &request.goals) else {
                    diagnostics.push(Diagnostic::new(
                        Severity::Error,
                        DiagnosticCode::EdgeUnrouted,
                        Some(&edge.id),
                        "its two ends are the same cell; skipped",
                    ));
                    return None;
                };
                diagnostics.push(Diagnostic::new(
                    Severity::Warning,
                    DiagnosticCode::EdgeUnrouted,
                    Some(&edge.id),
                    "no route around the shapes within the router's work cap; drawn straight",
                ));
                cells
            }
        };
        Some(Routed {
            cells,
            open: request.open,
        })
    }

    /// Places every edge label, in document order. Labels sit on their
    /// route where they can, else in the nearest free cells.
    fn labels(&self, diagnostics: &mut Vec<Diagnostic>) -> Vec<Vec<(Bounds, Label)>> {
        let arrows: BTreeSet<Cell> = self
            .input
            .edges
            .iter()
            .zip(&self.routes)
            .filter_map(|(edge, route)| Some((edge, route.as_ref()?)))
            .flat_map(|(edge, route)| arrow_cells(edge, &route.cells))
            .collect();
        let mut taken: BTreeSet<Cell> = BTreeSet::new();
        let mut out = Vec::with_capacity(self.input.edges.len());
        for (edge, route) in self.input.edges.iter().zip(&self.routes) {
            let mut placed = Vec::new();
            if let Some(route) = route {
                // A label may cover its own line where the line runs
                // straight, and nowhere else a line runs.
                let own: BTreeSet<Cell> = route
                    .cells
                    .windows(3)
                    .filter(|w| {
                        let (a, b, c) = (
                            self.obstacles.xy(w[0]),
                            self.obstacles.xy(w[1]),
                            self.obstacles.xy(w[2]),
                        );
                        (a.0 == b.0) == (b.0 == c.0)
                    })
                    .map(|w| w[1])
                    .collect();
                for label in &edge.labels {
                    match self.place(label, route, &own, &arrows, &taken) {
                        Some((bounds, scene_label)) => {
                            for y in bounds.y0..bounds.y1 {
                                for x in bounds.x0..bounds.x1 {
                                    if let Some(cell) = self.obstacles.cell(x, y) {
                                        taken.insert(cell);
                                    }
                                }
                            }
                            placed.push((bounds, scene_label));
                        }
                        None => diagnostics.push(Diagnostic::new(
                            Severity::Error,
                            DiagnosticCode::LabelDropped,
                            Some(&label.id),
                            "no free cells near its place on the route; left out",
                        )),
                    }
                }
            }
            out.push(placed);
        }
        out
    }

    /// Where one edge label goes, in routing cells, with its lines.
    fn place(
        &self,
        label: &model::EdgeLabel,
        route: &Routed,
        own: &BTreeSet<Cell>,
        arrows: &BTreeSet<Cell>,
        taken: &BTreeSet<Cell>,
    ) -> Option<(Bounds, Label)> {
        let lines = text::scene_lines(&label.label);
        if lines.is_empty() || route.cells.is_empty() {
            return None;
        }
        let w = lines
            .iter()
            .map(|l| text::line_width(l))
            .max()
            .unwrap_or(0)
            .max(1);
        let w = i64::try_from(w).ok()?;
        let h = i64::try_from(lines.len()).ok()?;

        // The anchor: a fraction along the route, then pushed across it
        // and by the offset, in pixels at the base scale.
        let last = route.cells.len() - 1;
        let along = ((label.along + 1.0) / 2.0).clamp(0.0, 1.0);
        let along = if along.is_finite() { along } else { 0.5 };
        let index = round(along * last as f64).clamp(0, i64::try_from(last).ok()?);
        let index = usize::try_from(index).ok()?;
        let (ax, ay) = self.obstacles.xy(route.cells[index]);
        let neighbour = route
            .cells
            .get(index + 1)
            .or_else(|| index.checked_sub(1).map(|i| &route.cells[i]));
        let horizontal = neighbour.is_none_or(|&n| self.obstacles.xy(n).1 == ay);
        let col_px = self.input.settings.px_per_col;
        let row_px = col_px * self.input.settings.aspect;
        let (mut dx, mut dy) = (
            round(label.offset.x / col_px),
            round(label.offset.y / row_px),
        );
        if horizontal {
            dy += round(label.across / row_px);
        } else {
            dx += round(label.across / col_px);
        }
        let x0 = i64::from(ax) + dx - (w - 1) / 2;
        let y0 = i64::from(ay) + dy - (h - 1) / 2;

        let free = |cell: Cell| {
            self.obstacles.cost(cell, &route.open) == Some(0)
                && !self.obstacles.reserved(cell)
                && !arrows.contains(&cell)
                && !taken.contains(&cell)
                && (!self.obstacles.has_line(cell)
                    || (own.contains(&cell) && !self.obstacles.has_turn(cell)))
        };
        let fits = |x0: i64, y0: i64| -> Option<Bounds> {
            let bounds = Bounds {
                x0: u32::try_from(x0).ok()?,
                y0: u32::try_from(y0).ok()?,
                x1: u32::try_from(x0 + w).ok()?,
                y1: u32::try_from(y0 + h).ok()?,
            };
            if bounds.x1 > self.obstacles.width() || bounds.y1 > self.obstacles.height() {
                return None;
            }
            for y in bounds.y0..bounds.y1 {
                for x in bounds.x0..bounds.x1 {
                    if !free(self.obstacles.cell(x, y)?) {
                        return None;
                    }
                }
            }
            Some(bounds)
        };
        let mut shifts: Vec<(i64, i64)> = (-LABEL_REACH..=LABEL_REACH)
            .flat_map(|oy| (-LABEL_REACH..=LABEL_REACH).map(move |ox| (ox, oy)))
            .collect();
        // Nearest first; moving across a horizontal line before along it.
        shifts.sort_by_key(|&(ox, oy)| (ox.abs() + oy.abs(), ox.abs(), oy, ox));
        let bounds = shifts
            .into_iter()
            .find_map(|(ox, oy)| fits(x0 + ox, y0 + oy))?;
        let align = match label.label.align {
            model::Align::Left => Align::Left,
            model::Align::Right => Align::Right,
            model::Align::Center => Align::Center,
        };
        let label = Label {
            rect: Rect::default(),
            lines,
            align,
        };
        Some((bounds, label))
    }

    /// Moves everything into Scene cells: the page grows by the margin
    /// cells that routes or labels use, and only those.
    fn finish(self, labels: Vec<Vec<(Bounds, Label)>>) -> Output {
        let (mx, my) = self.margin;
        let (width, height) = self.input.size;
        let page = (
            mx,
            my,
            mx + u32::try_from(width).unwrap_or(0),
            my + u32::try_from(height).unwrap_or(0),
        );
        let mut used = page;
        let mut widen = |x0: u32, y0: u32, x1: u32, y1: u32| {
            used = (
                used.0.min(x0),
                used.1.min(y0),
                used.2.max(x1),
                used.3.max(y1),
            );
        };
        for route in self.routes.iter().flatten() {
            for &cell in &route.cells {
                let (x, y) = self.obstacles.xy(cell);
                widen(x, y, x + 1, y + 1);
            }
        }
        for (bounds, _) in labels.iter().flatten() {
            widen(bounds.x0, bounds.y0, bounds.x1, bounds.y1);
        }
        let (sx, sy) = (used.0, used.1);
        let point = |cell: Cell| {
            let (x, y) = self.obstacles.xy(cell);
            Point::new(to_u16(u64::from(x - sx)), to_u16(u64::from(y - sy)))
        };
        let edges = self
            .input
            .edges
            .iter()
            .zip(self.routes)
            .zip(labels)
            .map(|((edge, route), labels)| {
                let route = route?;
                let path = corners(&route.cells, &self.obstacles)
                    .into_iter()
                    .map(point)
                    .collect();
                let labels = labels
                    .into_iter()
                    .map(|(b, mut label)| {
                        label.rect = Rect::new(
                            to_u16(u64::from(b.x0 - sx)),
                            to_u16(u64::from(b.y0 - sy)),
                            to_u16(u64::from(b.x1 - b.x0)),
                            to_u16(u64::from(b.y1 - b.y0)),
                        );
                        label
                    })
                    .collect();
                Some(Edge {
                    id: edge.id.clone(),
                    source: end_id(&edge.source),
                    target: end_id(&edge.target),
                    path,
                    stroke: edge.stroke.map(stroke),
                    start: edge.start,
                    end: edge.end,
                    labels,
                })
            })
            .collect();
        Output {
            edges,
            shift: (to_u16(u64::from(mx - sx)), to_u16(u64::from(my - sy))),
            size: (u64::from(used.2 - sx), u64::from(used.3 - sy)),
        }
    }
}

fn round(value: f64) -> i64 {
    if value.is_finite() {
        // Saturating float-to-int conversion is the intent.
        #[expect(clippy::cast_possible_truncation)]
        let rounded = value.round() as i64;
        rounded
    } else {
        0
    }
}

/// An edge line as a Scene stroke.
pub(super) fn stroke(line: model::Line) -> Stroke {
    Stroke {
        color: color::from_paint(line.color),
        weight: if line.width >= 3.0 {
            Weight::Heavy
        } else {
            Weight::Light
        },
        dashed: line.dashed,
    }
}

fn end_id(end: &End) -> Option<String> {
    match end {
        End::Vertex { id, .. } | End::Edge { id } => Some(id.clone()),
        End::Point(_) => None,
    }
}

/// The line between a swimlane's header and its body.
fn separator(lane: Rect, header: Rect) -> Option<Rect> {
    if header.width == 0 || header.height == 0 {
        return None;
    }
    if header.width == lane.width {
        let y = header.y + header.height - 1;
        (header.height < lane.height).then(|| Rect::new(lane.x, y, lane.width, 1))
    } else {
        let x = header.x + header.width - 1;
        (header.width < lane.width).then(|| Rect::new(x, lane.y, 1, lane.height))
    }
}

/// The cells of another edge's route that an edge may join: all but the
/// three cells at each end, so a join stays clear of the ports and
/// arrowheads.
fn join_cells(cells: &[Cell]) -> Vec<Cell> {
    if cells.len() > 6 {
        cells[3..cells.len() - 3].to_vec()
    } else {
        cells.to_vec()
    }
}

/// The cells an edge's arrowheads take: the cell before an attached end,
/// or a loose end itself.
fn arrow_cells(edge: &model::Edge, cells: &[Cell]) -> Vec<Cell> {
    let mut out = Vec::new();
    let n = cells.len();
    if n < 2 {
        return out;
    }
    let attached = |end: &End| !matches!(end, End::Point(_));
    if edge.start == Marker::Arrow {
        out.push(if attached(&edge.source) {
            cells[1]
        } else {
            cells[0]
        });
    }
    if edge.end == Marker::Arrow {
        out.push(if attached(&edge.target) {
            cells[n - 2]
        } else {
            cells[n - 1]
        });
    }
    out
}

/// The first and last cells of a route, and each cell where it turns.
fn corners(cells: &[Cell], obstacles: &Obstacles) -> Vec<Cell> {
    let mut out: Vec<Cell> = Vec::new();
    for (i, &cell) in cells.iter().enumerate() {
        let turns = i > 0 && i + 1 < cells.len() && {
            let (a, b, c) = (
                obstacles.xy(cells[i - 1]),
                obstacles.xy(cell),
                obstacles.xy(cells[i + 1]),
            );
            (a.0 == b.0) != (b.0 == c.0)
        };
        if i == 0 || i + 1 == cells.len() || turns {
            out.push(cell);
        }
    }
    out
}

/// A side of a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Top, Self::Bottom];
}

/// The cells of one side of `b`, corners left out when the side has
/// others, each with its distance from the middle of the side. A box with
/// no cells, drawn from a vertex with no size, offers the cell where it is.
fn side_cells(b: Bounds, side: Side) -> Vec<(u32, u32, u32)> {
    if b.x1 <= b.x0 || b.y1 <= b.y0 {
        return vec![(b.x0, b.y0, 0)];
    }
    let along = |lo: u32, hi: u32| {
        let inner = if hi - lo >= 3 { lo + 1..hi - 1 } else { lo..hi };
        // Twice the distance from the middle, halved, so both middle cells
        // of an even side cost 0.
        inner.map(move |v| (v, (2 * v).abs_diff(lo + hi - 1) / 2))
    };
    match side {
        Side::Top => along(b.x0, b.x1).map(|(x, c)| (x, b.y0, c)).collect(),
        Side::Bottom => along(b.x0, b.x1).map(|(x, c)| (x, b.y1 - 1, c)).collect(),
        Side::Left => along(b.y0, b.y1).map(|(y, c)| (b.x0, y, c)).collect(),
        Side::Right => along(b.y0, b.y1).map(|(y, c)| (b.x1 - 1, y, c)).collect(),
    }
}

/// The border cell for a connection point: on the side nearest the point,
/// at the point's place along that side.
fn fixed_port(b: Bounds, px: PxRect, port: Port) -> Option<(u32, u32, u32)> {
    if b.x1 <= b.x0 || b.y1 <= b.y0 {
        return Some((b.x0, b.y0, 0));
    }
    let fraction = |at: f64, offset: f64, size: f64| {
        let f = if size > 0.0 { at + offset / size } else { 0.5 };
        if f.is_finite() {
            f.clamp(0.0, 1.0)
        } else {
            0.5
        }
    };
    let fx = fraction(port.x, port.dx, px.width);
    let fy = fraction(port.y, port.dy, px.height);
    let distances = [
        (Side::Left, fx * px.width),
        (Side::Right, (1.0 - fx) * px.width),
        (Side::Top, fy * px.height),
        (Side::Bottom, (1.0 - fy) * px.height),
    ];
    let mut side = Side::Left;
    let mut nearest = f64::INFINITY;
    for (s, d) in distances {
        if d < nearest {
            (side, nearest) = (s, d);
        }
    }
    let place = |lo: u32, hi: u32, f: f64| {
        let span = f64::from(hi - lo - 1);
        let v = lo + u32::try_from(round(f * span).max(0)).unwrap_or(0);
        if hi - lo >= 3 {
            v.clamp(lo + 1, hi - 2)
        } else {
            v.min(hi - 1)
        }
    };
    Some(match side {
        Side::Left => (b.x0, place(b.y0, b.y1, fy), 0),
        Side::Right => (b.x1 - 1, place(b.y0, b.y1, fy), 0),
        Side::Top => (place(b.x0, b.x1, fx), b.y0, 0),
        Side::Bottom => (place(b.x0, b.x1, fx), b.y1 - 1, 0),
    })
}

/// The fallback when no route is found: from the closest start to the
/// closest goal, across then down, through whatever is in the way.
fn straight(
    obstacles: &Obstacles,
    starts: &[(Cell, u32)],
    goals: &[(Cell, u32)],
) -> Option<Vec<Cell>> {
    let mut best: Option<(u32, Cell, Cell)> = None;
    for &(s, sc) in starts {
        for &(g, gc) in goals {
            let (a, b) = (obstacles.xy(s), obstacles.xy(g));
            let cost = a.0.abs_diff(b.0) + a.1.abs_diff(b.1) + sc + gc;
            if best.is_none_or(|(c, _, _)| cost < c) {
                best = Some((cost, s, g));
            }
        }
    }
    let (_, start, goal) = best?;
    let (gx, gy) = obstacles.xy(goal);
    let mut cells = vec![start];
    let mut cell = start;
    loop {
        let (x, y) = obstacles.xy(cell);
        let dir = if x < gx {
            Dir::Right
        } else if x > gx {
            Dir::Left
        } else if y < gy {
            Dir::Down
        } else if y > gy {
            Dir::Up
        } else {
            break;
        };
        cell = obstacles.step(cell, dir)?;
        cells.push(cell);
    }
    Some(cells)
}
