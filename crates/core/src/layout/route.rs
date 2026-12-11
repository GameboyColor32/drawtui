//! Edge routing (Q8): A* on the cell grid, behind the [`Router`] trait.
//!
//! [`Obstacles`] records what covers each cell: the topmost node, node
//! labels, and the lines of the edges routed so far. A route is a chain of
//! steps to a neighbouring cell. Each step costs 1, plus [`BEND`] for a turn,
//! [`CROSS`] for crossing another edge, [`SHARE`] for running along one,
//! [`BORDER`] for crossing the border of a container an end sits in, and
//! [`NEAR`] for running next to a box, so lines keep to the middle of a gap,
//! except between two waypoints, where the author has put the line.
//! Boxes and the text of labels block, except the inside of those
//! containers. A swimlane's header counts as its border: a route crossing
//! it beside its title pays [`BORDER`] once, for its outer edge, as for a
//! wall, and one running along it pays for every cell.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

/// The cost of a turn.
pub(crate) const BEND: u32 = 3;
/// The cost of crossing another edge's line.
pub(crate) const CROSS: u32 = 10;
/// The cost of running along another edge's line, which then looks like one.
pub(crate) const SHARE: u32 = 20;
/// The cost of each cell of a container's border the route takes.
pub(crate) const BORDER: u32 = 20;
/// The cost of a cell next to a box, a label or a container's border.
pub(crate) const NEAR: u32 = 1;

/// Line bits in [`Obstacles`]: a line passes horizontally or vertically.
const HORIZONTAL: u8 = 1;
const VERTICAL: u8 = 2;

/// A cell of the routing grid, as its index.
pub(crate) type Cell = usize;

/// A step to a neighbouring cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    pub(crate) const ALL: [Self; 4] = [Self::Up, Self::Down, Self::Left, Self::Right];

    const fn index(self) -> u64 {
        match self {
            Self::Up => 0,
            Self::Down => 1,
            Self::Left => 2,
            Self::Right => 3,
        }
    }

    pub(crate) const fn horizontal(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    pub(crate) const fn opposite(self) -> Self {
        match self {
            Self::Up => Self::Down,
            Self::Down => Self::Up,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// A rectangle of the routing grid: `x0..x1` by `y0..y1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Bounds {
    pub(crate) x0: u32,
    pub(crate) y0: u32,
    pub(crate) x1: u32,
    pub(crate) y1: u32,
}

impl Bounds {
    pub(crate) const fn contains(&self, x: u32, y: u32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }

    /// Whether `(x, y)` is one of the rectangle's outermost cells.
    pub(crate) const fn on_edge(&self, x: u32, y: u32) -> bool {
        self.contains(x, y)
            && (x == self.x0 || x + 1 == self.x1 || y == self.y0 || y + 1 == self.y1)
    }
}

/// A node as an obstacle.
#[derive(Debug, Clone)]
pub(crate) struct Area {
    pub(crate) bounds: Bounds,
    /// The line between a swimlane's header and its body, which is crossed
    /// like a border.
    pub(crate) separator: Option<Bounds>,
    /// A swimlane's header, its title row and separator included, which is
    /// crossed like a border too.
    pub(crate) header: Option<Bounds>,
    /// The nearest enclosing node, by draw.io's tree.
    pub(crate) parent: Option<u32>,
}

impl Area {
    fn on_border(&self, x: u32, y: u32) -> bool {
        self.bounds.on_edge(x, y)
            || self.separator.is_some_and(|s| s.contains(x, y))
            || self.header.is_some_and(|h| h.contains(x, y))
    }

    /// Whether a step `dir` into `(x, y)` goes across the header, toward or
    /// away from the body, inside the lane's outer edge.
    fn across_header(&self, x: u32, y: u32, dir: Dir) -> bool {
        let Some(header) = self.header else {
            return false;
        };
        if !header.contains(x, y) || self.bounds.on_edge(x, y) {
            return false;
        }
        // A header as wide as its lane is on top, so crossing it is vertical.
        let on_top = header.x1 - header.x0 == self.bounds.x1 - self.bounds.x0;
        on_top != dir.horizontal()
    }
}

/// What covers each cell of the routing grid.
pub(crate) struct Obstacles {
    width: u32,
    height: u32,
    /// The topmost node covering each cell, plus one; 0 for none.
    top: Vec<u32>,
    /// Whether a node label's text covers each cell.
    label: Vec<bool>,
    /// Whether each cell is in a node label's rectangle, text or not, where
    /// no edge label goes.
    reserved: Vec<bool>,
    /// The lines of the edges routed so far through each cell.
    lines: Vec<u8>,
    areas: Vec<Area>,
    /// Whether each node encloses another, so its inside can hold an end.
    container: Vec<bool>,
}

impl Obstacles {
    pub(crate) fn new(width: u32, height: u32) -> Self {
        let cells = width as usize * height as usize;
        Self {
            width,
            height,
            top: vec![0; cells],
            label: vec![false; cells],
            reserved: vec![false; cells],
            lines: vec![0; cells],
            areas: Vec::new(),
            container: Vec::new(),
        }
    }

    pub(crate) const fn width(&self) -> u32 {
        self.width
    }

    pub(crate) const fn height(&self) -> u32 {
        self.height
    }

    /// Adds a node, in paint order, and returns its index. A `solid` node
    /// covers its whole rectangle; a borderless, unfilled one only its
    /// label's text, `label`.
    pub(crate) fn add(&mut self, area: Area, solid: bool, label: Option<Bounds>) -> u32 {
        let index = u32::try_from(self.areas.len()).unwrap_or(u32::MAX);
        if solid {
            for cell in self.cells_in(area.bounds) {
                self.top[cell] = index.saturating_add(1);
            }
        }
        if let Some(label) = label {
            for cell in self.cells_in(label) {
                self.label[cell] = true;
            }
        }
        if let Some(parent) = area.parent.and_then(|p| self.container.get_mut(p as usize)) {
            *parent = true;
        }
        self.areas.push(area);
        self.container.push(false);
        index
    }

    fn cells_in(&self, bounds: Bounds) -> impl Iterator<Item = Cell> + use<> {
        let (width, height) = (self.width, self.height);
        let x1 = bounds.x1.min(width);
        let y1 = bounds.y1.min(height);
        let x0 = bounds.x0;
        (bounds.y0..y1)
            .flat_map(move |y| (x0..x1).map(move |x| y as usize * width as usize + x as usize))
    }

    /// Keeps edge labels out of `bounds`: a node label's rectangle, beyond
    /// its text.
    pub(crate) fn reserve(&mut self, bounds: Bounds) {
        for cell in self.cells_in(bounds) {
            self.reserved[cell] = true;
        }
    }

    /// Whether an edge label must keep out of `cell`.
    pub(crate) fn reserved(&self, cell: Cell) -> bool {
        self.reserved[cell]
    }

    pub(crate) fn cell(&self, x: u32, y: u32) -> Option<Cell> {
        (x < self.width && y < self.height).then(|| y as usize * self.width as usize + x as usize)
    }

    pub(crate) fn xy(&self, cell: Cell) -> (u32, u32) {
        let width = self.width.max(1) as usize;
        // Both fit: the cell is inside a grid of u32 sides.
        let x = u32::try_from(cell % width).unwrap_or(u32::MAX);
        let y = u32::try_from(cell / width).unwrap_or(u32::MAX);
        (x, y)
    }

    pub(crate) fn step(&self, cell: Cell, dir: Dir) -> Option<Cell> {
        let (x, y) = self.xy(cell);
        match dir {
            Dir::Up => y.checked_sub(1).and_then(|y| self.cell(x, y)),
            Dir::Down => self.cell(x, y + 1),
            Dir::Left => x.checked_sub(1).and_then(|x| self.cell(x, y)),
            Dir::Right => self.cell(x + 1, y),
        }
    }

    /// The enclosing nodes of `node`, nearest first.
    pub(crate) fn ancestors(&self, node: u32) -> Vec<u32> {
        let mut chain = Vec::new();
        let mut current = self.areas.get(node as usize).and_then(|a| a.parent);
        // A parent always comes before its child, so the chain ends.
        while let Some(parent) = current {
            if chain.len() > self.areas.len() {
                break;
            }
            chain.push(parent);
            current = self.areas.get(parent as usize).and_then(|a| a.parent);
        }
        chain
    }

    /// The nodes whose inside holds `cell`: the topmost node there, if it
    /// encloses others, and its ancestors. A cell inside a box that encloses
    /// nothing is blocked, and stays so.
    pub(crate) fn containers_at(&self, cell: Cell) -> Vec<u32> {
        let Some(node) = self.top.get(cell).and_then(|&t| t.checked_sub(1)) else {
            return Vec::new();
        };
        let (x, y) = self.xy(cell);
        if !self.container[node as usize] || self.areas[node as usize].on_border(x, y) {
            return self.ancestors(node);
        }
        let mut chain = vec![node];
        chain.extend(self.ancestors(node));
        chain
    }

    /// The extra cost of entering `cell`, or `None` when it is blocked. The
    /// inside of an `open` node is free, and its border costs [`BORDER`].
    pub(crate) fn cost(&self, cell: Cell, open: &[u32]) -> Option<u32> {
        if self.label[cell] {
            return None;
        }
        let Some(node) = self.top[cell].checked_sub(1) else {
            return Some(0);
        };
        if !open.contains(&node) {
            return None;
        }
        let (x, y) = self.xy(cell);
        Some(if self.areas[node as usize].on_border(x, y) {
            BORDER
        } else {
            0
        })
    }

    /// [`cost`](Self::cost), plus [`NEAR`] when a neighbour is blocked or a
    /// container's border.
    fn cost_near(&self, cell: Cell, open: &[u32]) -> Option<u32> {
        let cost = self.cost(cell, open)?;
        let near = Dir::ALL.iter().any(|&d| {
            self.step(cell, d)
                .is_some_and(|n| self.cost(n, open).is_none_or(|c| c >= BORDER))
        });
        Some(cost + if near { NEAR } else { 0 })
    }

    /// The extra cost of a step `dir` into `cell`: [`cost_near`](Self::cost_near),
    /// or [`cost`](Self::cost) without `near`, less [`BORDER`] for a step
    /// across an open swimlane's header, so that crossing a header costs its
    /// outer edge only.
    fn step_cost(&self, cell: Cell, dir: Dir, open: &[u32], near: bool) -> Option<u32> {
        let cost = if near {
            self.cost_near(cell, open)?
        } else {
            self.cost(cell, open)?
        };
        let (x, y) = self.xy(cell);
        let across = self.top[cell]
            .checked_sub(1)
            .is_some_and(|node| self.areas[node as usize].across_header(x, y, dir));
        Some(if across {
            cost.saturating_sub(BORDER)
        } else {
            cost
        })
    }

    /// Whether a routed line passes through `cell`.
    pub(crate) fn has_line(&self, cell: Cell) -> bool {
        self.lines[cell] != 0
    }

    /// Whether lines pass through `cell` both across and up and down: a
    /// corner, a junction or a crossing.
    pub(crate) fn has_turn(&self, cell: Cell) -> bool {
        self.lines[cell] == HORIZONTAL | VERTICAL
    }

    /// The cost of entering `cell` moving `dir`, from the lines already
    /// there.
    fn line_cost(&self, cell: Cell, dir: Dir) -> u32 {
        let bits = self.lines[cell];
        let along = if dir.horizontal() {
            HORIZONTAL
        } else {
            VERTICAL
        };
        if bits & along != 0 {
            SHARE
        } else if bits != 0 {
            CROSS
        } else {
            0
        }
    }

    /// Records a routed line, so later routes avoid it.
    pub(crate) fn mark(&mut self, path: &[Cell]) {
        for pair in path.windows(2) {
            let (a, b) = (self.xy(pair[0]), self.xy(pair[1]));
            let bit = if a.1 == b.1 { HORIZONTAL } else { VERTICAL };
            self.lines[pair[0]] |= bit;
            self.lines[pair[1]] |= bit;
        }
    }
}

/// One edge to route: where it may start and end, each place with an extra
/// cost, and the cells it must pass through on the way.
#[derive(Debug, Clone, Default)]
pub(crate) struct Request {
    pub(crate) starts: Vec<(Cell, u32)>,
    pub(crate) via: Vec<Cell>,
    pub(crate) goals: Vec<(Cell, u32)>,
    /// Nodes whose inside the route may use: those around its ends.
    pub(crate) open: Vec<u32>,
    /// Most cells the search may expand, over all its legs.
    pub(crate) max_steps: u32,
}

/// Computes edge routes. One implementation per
/// [`RouterKind`](crate::RouterKind).
pub(crate) trait Router {
    /// The route's cells, from a start to a goal, or `None` when no route
    /// is found within the request's work cap.
    fn route(&mut self, request: &Request, obstacles: &Obstacles) -> Option<Vec<Cell>>;

    /// The work spent so far, over every request, in the unit of
    /// [`Request::max_steps`].
    fn spent(&self) -> u64;
}

/// The grid router: A* through each via cell in turn.
#[derive(Debug, Default)]
pub(crate) struct GridRouter {
    spent: u64,
}

/// A search state: a cell, and the direction it was entered in (4 for
/// none, at a start).
type State = u64;

const NO_PARENT: State = State::MAX;

fn state(cell: Cell, dir: Option<Dir>) -> State {
    cell as u64 * 5 + dir.map_or(4, Dir::index)
}

fn cell_of(state: State) -> Cell {
    usize::try_from(state / 5).unwrap_or(usize::MAX)
}

fn dir_of(state: State) -> Option<Dir> {
    match state % 5 {
        0 => Some(Dir::Up),
        1 => Some(Dir::Down),
        2 => Some(Dir::Left),
        3 => Some(Dir::Right),
        _ => None,
    }
}

impl Router for GridRouter {
    fn spent(&self) -> u64 {
        self.spent
    }

    fn route(&mut self, request: &Request, obstacles: &Obstacles) -> Option<Vec<Cell>> {
        let mut steps = 0_u32;
        let path = self.legs(request, obstacles, &mut steps);
        self.spent += u64::from(steps);
        path
    }
}

impl GridRouter {
    fn legs(&self, request: &Request, obstacles: &Obstacles, steps: &mut u32) -> Option<Vec<Cell>> {
        let mut path: Vec<Cell> = Vec::new();
        let mut starts: Vec<(Cell, Option<Dir>, u32)> = request
            .starts
            .iter()
            .map(|&(c, cost)| (c, None, cost))
            .collect();
        let legs = request
            .via
            .iter()
            .map(|&via| vec![(via, 0)])
            .chain(std::iter::once(request.goals.clone()));
        for (leg, goals) in legs.enumerate() {
            // From one waypoint to the next, the line goes where the author
            // put it, not to the middle of a gap.
            let near = leg == 0 || leg >= request.via.len();
            // A via cell the route already stands on needs no leg.
            if let [(here, _, _)] = starts[..]
                && goals.iter().any(|&(goal, _)| goal == here)
                && !path.is_empty()
            {
                continue;
            }
            let goals: BTreeMap<Cell, u32> = goals.into_iter().collect();
            let (cells, dir) = search(
                obstacles,
                &starts,
                &goals,
                &request.open,
                near,
                steps,
                request.max_steps,
            )?;
            let skip = usize::from(!path.is_empty());
            path.extend(cells.iter().skip(skip));
            starts = vec![(*path.last()?, dir, 0)];
        }
        cut_loops(&mut path);
        Some(path)
    }
}

/// Cuts every loop out of `path`: where it comes back to a cell it passed,
/// the cells between the two visits go, so the line never crosses itself.
/// Legs through waypoints can loop when one arrives at a waypoint from the
/// side the next must leave by.
fn cut_loops(path: &mut Vec<Cell>) {
    let mut seen: HashMap<Cell, usize> = HashMap::new();
    let mut kept: Vec<Cell> = Vec::with_capacity(path.len());
    for &cell in path.iter() {
        if let Some(&at) = seen.get(&cell) {
            for gone in kept.drain(at + 1..) {
                seen.remove(&gone);
            }
        } else {
            seen.insert(cell, kept.len());
            kept.push(cell);
        }
    }
    *path = kept;
}

/// One leg of A*: the cheapest path from any start to any goal, and the
/// direction it arrives in. Goal cells may be entered even when blocked,
/// but are never passed through. `near` adds [`NEAR`] next to boxes.
fn search(
    obstacles: &Obstacles,
    starts: &[(Cell, Option<Dir>, u32)],
    goals: &BTreeMap<Cell, u32>,
    open: &[u32],
    near: bool,
    steps: &mut u32,
    max_steps: u32,
) -> Option<(Vec<Cell>, Option<Dir>)> {
    // The heuristic: steps to the rectangle around the goals, never more
    // than the true cost, since every step costs at least 1.
    let mut target = (u32::MAX, u32::MAX, 0_u32, 0_u32);
    for &goal in goals.keys() {
        let (x, y) = obstacles.xy(goal);
        target = (
            target.0.min(x),
            target.1.min(y),
            target.2.max(x),
            target.3.max(y),
        );
    }
    let h = |cell: Cell| {
        let (x, y) = obstacles.xy(cell);
        let dx = target.0.saturating_sub(x) + x.saturating_sub(target.2);
        let dy = target.1.saturating_sub(y) + y.saturating_sub(target.3);
        dx + dy
    };
    let mut best: HashMap<State, (u32, State)> = HashMap::new();
    let mut heap = BinaryHeap::new();
    for &(cell, dir, cost) in starts {
        let s = state(cell, dir);
        if best.get(&s).is_none_or(|&(g, _)| cost < g) {
            best.insert(s, (cost, NO_PARENT));
            heap.push(Reverse((cost.saturating_add(h(cell)), h(cell), s)));
        }
    }
    while let Some(Reverse((f, _, s))) = heap.pop() {
        let (g, parent) = best[&s];
        let cell = cell_of(s);
        if g.saturating_add(h(cell)) < f {
            continue; // A cheaper way here was found after this was queued.
        }
        *steps += 1;
        if *steps > max_steps {
            return None;
        }
        if parent != NO_PARENT && goals.contains_key(&cell) {
            let mut cells = vec![cell];
            let mut current = parent;
            while current != NO_PARENT {
                cells.push(cell_of(current));
                current = best[&current].1;
            }
            cells.reverse();
            return Some((cells, dir_of(s)));
        }
        let dir = dir_of(s);
        for next_dir in Dir::ALL {
            if dir == Some(next_dir.opposite()) {
                continue;
            }
            let Some(next) = obstacles.step(cell, next_dir) else {
                continue;
            };
            let extra = match goals.get(&next) {
                Some(&cost) => cost,
                None => match obstacles.step_cost(next, next_dir, open, near) {
                    Some(cost) => cost + obstacles.line_cost(next, next_dir),
                    None => continue,
                },
            };
            let bend = if dir.is_some_and(|d| d != next_dir) {
                BEND
            } else {
                0
            };
            let g2 = g.saturating_add(1 + bend).saturating_add(extra);
            let s2 = state(next, Some(next_dir));
            if best.get(&s2).is_none_or(|&(old, _)| g2 < old) {
                best.insert(s2, (g2, s));
                let h2 = h(next);
                heap.push(Reverse((g2.saturating_add(h2), h2, s2)));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn bounds(x0: u32, y0: u32, x1: u32, y1: u32) -> Bounds {
        Bounds { x0, y0, x1, y1 }
    }

    fn area(b: Bounds) -> Area {
        Area {
            bounds: b,
            separator: None,
            header: None,
            parent: None,
        }
    }

    fn xy(obstacles: &Obstacles, path: &[Cell]) -> Vec<(u32, u32)> {
        path.iter().map(|&c| obstacles.xy(c)).collect()
    }

    fn request(obstacles: &Obstacles, from: (u32, u32), to: (u32, u32)) -> Request {
        Request {
            starts: vec![(obstacles.cell(from.0, from.1).unwrap(), 0)],
            via: Vec::new(),
            goals: vec![(obstacles.cell(to.0, to.1).unwrap(), 0)],
            open: Vec::new(),
            max_steps: 10_000,
        }
    }

    #[test]
    fn goes_around_a_box() {
        let mut obstacles = Obstacles::new(9, 5);
        obstacles.add(area(bounds(3, 0, 6, 4)), true, None);
        let path = GridRouter::default()
            .route(&request(&obstacles, (0, 1), (8, 1)), &obstacles)
            .unwrap();
        let cells = xy(&obstacles, &path);
        assert!(
            cells
                .iter()
                .all(|&(x, y)| !bounds(3, 0, 6, 4).contains(x, y))
        );
        assert_eq!(cells.first(), Some(&(0, 1)));
        assert_eq!(cells.last(), Some(&(8, 1)));
        // Straight down, across below the box and up: two turns.
        let turns = cells
            .windows(3)
            .filter(|w| (w[0].0 == w[1].0) != (w[1].0 == w[2].0))
            .count();
        assert_eq!(turns, 2);
        assert_eq!(path.len(), 15);
    }

    #[test]
    fn prefers_crossing_to_sharing_and_straight_to_bent() {
        let mut obstacles = Obstacles::new(7, 7);
        // A vertical line down column 3.
        let line: Vec<Cell> = (0..7).map(|y| obstacles.cell(3, y).unwrap()).collect();
        obstacles.mark(&line);
        let path = GridRouter::default()
            .route(&request(&obstacles, (0, 3), (6, 3)), &obstacles)
            .unwrap();
        assert_eq!(
            xy(&obstacles, &path),
            (0..7).map(|x| (x, 3)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn passes_through_via_cells_in_order() {
        let obstacles = Obstacles::new(6, 6);
        let mut req = request(&obstacles, (0, 0), (5, 0));
        req.via = vec![obstacles.cell(2, 4).unwrap()];
        let path = GridRouter::default().route(&req, &obstacles).unwrap();
        let cells = xy(&obstacles, &path);
        assert!(cells.contains(&(2, 4)));
        assert_eq!(cells.first(), Some(&(0, 0)));
        assert_eq!(cells.last(), Some(&(5, 0)));
    }

    #[test]
    fn the_inside_of_an_open_container_is_free() {
        let mut obstacles = Obstacles::new(12, 7);
        let outer = obstacles.add(area(bounds(2, 1, 10, 6)), true, None);
        let mut req = request(&obstacles, (0, 3), (5, 3));
        assert!(GridRouter::default().route(&req, &obstacles).is_none());
        req.open = vec![outer];
        let path = GridRouter::default().route(&req, &obstacles).unwrap();
        // Straight in, through the border once.
        assert_eq!(path.len(), 6);
    }

    #[test]
    fn the_work_cap_stops_the_search() {
        let mut obstacles = Obstacles::new(50, 50);
        // A wall with no gap: the search tries every cell before failing.
        obstacles.add(area(bounds(25, 0, 26, 50)), true, None);
        let mut req = request(&obstacles, (0, 0), (49, 0));
        req.max_steps = 100;
        assert!(GridRouter::default().route(&req, &obstacles).is_none());
    }

    /// A 12 by 10 lane at (2, 2) with a 3-row header on top, its title
    /// `title` on the left of the header's middle row.
    fn lane_with_header(title: bool) -> (Obstacles, u32) {
        let mut obstacles = Obstacles::new(16, 14);
        let lane = obstacles.add(
            Area {
                separator: Some(bounds(2, 4, 14, 5)),
                header: Some(bounds(2, 2, 14, 5)),
                ..area(bounds(2, 2, 14, 12))
            },
            true,
            title.then(|| bounds(3, 3, 7, 4)),
        );
        (obstacles, lane)
    }

    #[test]
    fn a_route_crosses_a_header_beside_its_title_as_it_would_a_wall() {
        let (obstacles, lane) = lane_with_header(true);
        // From the body straight up, past the title on the left, rather
        // than out through a side wall.
        let mut req = request(&obstacles, (10, 8), (10, 0));
        req.open = vec![lane];
        let path = GridRouter::default()
            .route(&req, &obstacles)
            .expect("a route");
        let cells = xy(&obstacles, &path);
        assert!(cells.iter().all(|&(x, _)| x == 10), "{cells:?}");
    }

    #[test]
    fn a_route_does_not_run_along_a_header() {
        let (obstacles, lane) = lane_with_header(false);
        // To beyond the right wall, level with the header's middle row:
        // along that row would be short, but costs a border per cell, so the
        // route leaves through the wall beside the body instead.
        let mut req = request(&obstacles, (4, 8), (15, 3));
        req.open = vec![lane];
        let path = GridRouter::default()
            .route(&req, &obstacles)
            .expect("a route");
        let cells = xy(&obstacles, &path);
        assert!(
            cells
                .iter()
                .all(|&(x, y)| !((3..13).contains(&x) && (3..5).contains(&y))),
            "{cells:?}"
        );
    }

    #[test]
    fn a_route_between_waypoints_in_line_keeps_to_their_line() {
        // Two waypoints in the row under a long box, where every cell costs
        // NEAR: dropping a row would be cheaper with it, but the author put
        // the line there.
        let mut obstacles = Obstacles::new(40, 7);
        obstacles.add(area(bounds(2, 0, 38, 2)), true, None);
        let mut req = request(&obstacles, (3, 6), (36, 6));
        req.via = vec![
            obstacles.cell(3, 2).unwrap(),
            obstacles.cell(36, 2).unwrap(),
        ];
        let path = GridRouter::default().route(&req, &obstacles).unwrap();
        let cells = xy(&obstacles, &path);
        assert!(
            cells.iter().all(|&(x, y)| y != 3 || x == 3 || x == 36),
            "{cells:?}"
        );
    }

    #[test]
    fn cut_loops_removes_every_return_to_a_cell() {
        let mut path = vec![1, 2, 3, 4, 2, 5];
        cut_loops(&mut path);
        assert_eq!(path, [1, 2, 5]);
        // A spike out and back, and loops inside loops.
        let mut path = vec![1, 2, 1, 3, 4, 5, 4, 6, 3, 7];
        cut_loops(&mut path);
        assert_eq!(path, [1, 3, 7]);
    }

    #[test]
    fn a_route_through_waypoints_never_crosses_itself() {
        // The goal lies on the way to the waypoint: the leg back to it would
        // loop round and cross the first leg.
        let obstacles = Obstacles::new(6, 3);
        let mut req = request(&obstacles, (0, 1), (2, 1));
        req.via = vec![obstacles.cell(4, 1).unwrap()];
        let path = GridRouter::default().route(&req, &obstacles).unwrap();
        let unique: BTreeSet<Cell> = path.iter().copied().collect();
        assert_eq!(unique.len(), path.len(), "{:?}", xy(&obstacles, &path));
        assert_eq!(path.last(), obstacles.cell(2, 1).as_ref());
    }

    #[test]
    fn labels_block() {
        let mut obstacles = Obstacles::new(5, 3);
        obstacles.add(area(bounds(2, 0, 3, 3)), false, Some(bounds(2, 0, 3, 3)));
        assert!(
            GridRouter::default()
                .route(&request(&obstacles, (0, 1), (4, 1)), &obstacles)
                .is_none()
        );
    }
}
