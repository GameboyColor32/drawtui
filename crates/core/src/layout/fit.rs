//! One axis of the fit (Q6): pixel boundaries to cell positions.
//!
//! The boundaries of every box are sorted and snapped into stops; each gap
//! between two stops is a band, as wide as the gap once scaled and at least
//! one cell. A box spans a run of bands, and when it needs more cells than
//! they give, the shortfall is spread over them, narrowest boxes first. The
//! position of a boundary depends only on the boundary, so order, alignment
//! and containment survive.
//!
//! Points, such as edge waypoints, map in proportion within their band. A
//! point in empty space on this axis, outside every box, is also a boundary,
//! so it gets a band of its own between the boxes around it.

use std::cmp::Ordering;

/// A box's extent on one axis, and the cells it needs there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Extent {
    /// The low boundary, in pixels.
    pub(crate) lo: f64,
    /// The high boundary, in pixels; at least `lo`.
    pub(crate) hi: f64,
    /// The fewest cells the box may take.
    pub(crate) need: u64,
    /// The extent of the nearest enclosing box, by index.
    pub(crate) parent: Option<usize>,
}

impl Extent {
    /// An extent with no parent, linked later.
    pub(crate) const fn new(lo: f64, hi: f64, need: u64) -> Self {
        Self {
            lo,
            hi,
            need,
            parent: None,
        }
    }
}

/// How pixels become cells before growth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Scale {
    /// Pixels per cell; each band is at least one cell.
    PxPerCell(f64),
    /// Every band one cell: the most compact layout that keeps the order.
    OneCellPerBand,
}

/// Where each extent landed: a half-open range of cells per extent, the
/// cell of each point, and the cells the axis takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fitted {
    pub(crate) ranges: Vec<(u64, u64)>,
    pub(crate) points: Vec<u64>,
    pub(crate) total: u64,
}

/// Fits `extents` and `points` on one axis. Boundaries closer than `snap`
/// pixels to the first boundary of their stop merge into it, with two
/// exceptions. A box's high boundary never merges into the stop of its own
/// low boundary, so every box with a positive size spans at least one band.
/// And a boundary strictly inside an enclosing box never merges into that
/// box's boundaries, so a child near its container's edge keeps its border
/// inside the container's. Boundaries at the same value always share a
/// stop.
///
/// A swimlane's header band needs no such rule: its separator is drawn on
/// the band's last cell, so a child starting at the band's end is already
/// clear of it.
pub(crate) fn fit(extents: &[Extent], points: &[f64], snap: f64, scale: Scale) -> Fitted {
    // Points in empty space become boundaries of zero width, after the
    // extents.
    let covered = coverage(extents);
    let lone: Vec<Extent> = points
        .iter()
        .filter(|&&v| !inside(&covered, v))
        .map(|&v| Extent::new(v, v, 0))
        .collect();
    let all: Vec<Extent> = extents.iter().chain(&lone).copied().collect();
    let extents = &all[..];
    // (value, is_high, extent), with low boundaries before high ones at the
    // same value.
    let mut bounds: Vec<(f64, bool, usize)> = Vec::with_capacity(extents.len() * 2);
    for (i, e) in extents.iter().enumerate() {
        bounds.push((e.lo, false, i));
        bounds.push((e.hi.max(e.lo), true, i));
    }
    bounds.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));

    let mut stops: Vec<f64> = Vec::new();
    let mut low_stop = vec![usize::MAX; extents.len()];
    let mut high_stop = vec![0; extents.len()];
    let mut nesting = Nesting::new(extents);
    let mut i = 0;
    while i < bounds.len() {
        let value = bounds[i].0;
        let mut j = i;
        while j < bounds.len() && bounds[j].0.total_cmp(&value) == Ordering::Equal {
            j += 1;
        }
        let group = &bounds[i..j];
        let current = stops.len().checked_sub(1);
        let new_stop = match current {
            None => true,
            Some(c) => {
                value - stops[c] > snap
                    || group.iter().any(|&(_, high, e)| high && low_stop[e] == c)
                    || group.iter().any(|&(_, _, e)| nesting.apart(e, value, c))
            }
        };
        if new_stop {
            stops.push(value);
        }
        let stop = stops.len() - 1;
        for &(_, high, e) in group {
            if high {
                high_stop[e] = stop;
            } else {
                low_stop[e] = stop;
            }
            nesting.add(e, value, stop);
        }
        i = j;
    }

    // Natural band widths, rounded cumulatively so proportions hold over many
    // bands, and at least one cell each.
    let bands = stops.len().saturating_sub(1);
    let mut widths = Fenwick::new(bands);
    let mut previous = 0_u64;
    for (k, pair) in stops.windows(2).enumerate() {
        let width = match scale {
            Scale::OneCellPerBand => 1,
            Scale::PxPerCell(px) => {
                let end = cells((pair[1] - stops[0]) / px).max(previous + 1);
                let width = end - previous;
                previous = end;
                width
            }
        };
        widths.add(k, k + 1, width);
    }

    // Narrowest first, so a container grows only for what its children did
    // not already give it.
    let mut order: Vec<usize> = (0..extents.len()).collect();
    let natural: Vec<u64> = (0..extents.len())
        .map(|e| widths.sum(low_stop[e], high_stop[e]))
        .collect();
    order.sort_by_key(|&e| (natural[e], e));
    for e in order {
        let (lo, hi) = (low_stop[e], high_stop[e]);
        let span = (hi - lo) as u64;
        if span == 0 {
            continue;
        }
        let have = widths.sum(lo, hi);
        let need = extents[e].need;
        if need > have {
            let short = need - have;
            widths.add(lo, hi, short / span);
            let rest = (short % span) as usize;
            if rest > 0 {
                widths.add(lo, lo + rest, 1);
            }
        }
    }

    let mut position = Vec::with_capacity(stops.len());
    for k in 0..stops.len() {
        position.push(widths.sum(0, k));
    }
    let boxes = extents.len() - lone.len();
    let ranges = (0..boxes)
        .map(|e| (position[low_stop[e]], position[high_stop[e]]))
        .collect();
    let points = points
        .iter()
        .map(|&v| map_point(&stops, &position, v))
        .collect();
    Fitted {
        ranges,
        points,
        total: position.last().copied().unwrap_or(0),
    }
}

/// Which boundaries of nested boxes the stop being built holds, so that a
/// boundary inside an enclosing box keeps out of that box's stop. Each mark
/// is the latest stop that set it: stops only grow, so a mark left by an
/// earlier stop never matches the current one, and nothing needs clearing.
struct Nesting<'a> {
    extents: &'a [Extent],
    /// The latest stop holding a boundary of each extent.
    own: Vec<usize>,
    /// The latest stop holding a boundary of an enclosed box that lies
    /// strictly inside each extent.
    inner: Vec<usize>,
}

impl<'a> Nesting<'a> {
    fn new(extents: &'a [Extent]) -> Self {
        let none = vec![usize::MAX; extents.len()];
        Self {
            extents,
            own: none.clone(),
            inner: none,
        }
    }

    /// The extents enclosing `e`, nearest first. The walk is bounded, as a
    /// guard against a cycle.
    fn ancestors(&self, e: usize) -> impl Iterator<Item = usize> + '_ {
        let count = self.extents.len();
        let mut current = self.extents[e].parent;
        let mut steps = 0;
        std::iter::from_fn(move || {
            let a = current.filter(|&a| a < count && steps < count)?;
            steps += 1;
            current = self.extents[a].parent;
            Some(a)
        })
    }

    /// Whether `e`'s boundary at `value` must start a stop of its own rather
    /// than join stop `c`, whose boundaries are all below `value`.
    fn apart(&self, e: usize, value: f64, c: usize) -> bool {
        // Stop c holds the boundary of a box inside e, strictly inside e.
        if self.inner[e] == c {
            return true;
        }
        // `value` is strictly inside an enclosing box whose low boundary
        // stop c holds: its high boundary is beyond `value`.
        self.ancestors(e)
            .any(|a| self.own[a] == c && value < self.extents[a].hi)
    }

    /// Records that `e`'s boundary at `value` joined `stop`.
    fn add(&mut self, e: usize, value: f64, stop: usize) {
        self.own[e] = stop;
        let mut current = self.extents[e].parent;
        for _ in 0..self.extents.len() {
            let Some(a) = current.filter(|&a| a < self.extents.len()) else {
                break;
            };
            let enclosing = self.extents[a];
            if enclosing.lo < value && value < enclosing.hi {
                self.inner[a] = stop;
            }
            current = enclosing.parent;
        }
    }
}

/// The parts of the axis inside some extent, as sorted disjoint open
/// intervals.
fn coverage(extents: &[Extent]) -> Vec<(f64, f64)> {
    let mut spans: Vec<(f64, f64)> = extents
        .iter()
        .filter(|e| e.hi > e.lo)
        .map(|e| (e.lo, e.hi))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(spans.len());
    for (lo, hi) in spans {
        match merged.last_mut() {
            Some(last) if lo < last.1 => last.1 = last.1.max(hi),
            _ => merged.push((lo, hi)),
        }
    }
    merged
}

/// Whether `v` is strictly inside one of the `covered` intervals.
fn inside(covered: &[(f64, f64)], v: f64) -> bool {
    let i = covered.partition_point(|&(lo, _)| lo < v);
    i > 0 && v < covered[i - 1].1
}

/// The cell holding `v`: in proportion within its band, or the first cell
/// past the band's start when `v` is a stop.
fn map_point(stops: &[f64], position: &[u64], v: f64) -> u64 {
    let k = stops.partition_point(|&s| s <= v);
    if k == 0 {
        return position.first().copied().unwrap_or(0);
    }
    if k == stops.len() {
        return position[k - 1];
    }
    let (s0, s1) = (stops[k - 1], stops[k]);
    let (p0, p1) = (position[k - 1], position[k]);
    let fraction = if s1 > s0 { (v - s0) / (s1 - s0) } else { 0.0 };
    // Within the band: at most its last cell.
    (p0 + cells_floor(fraction * (p1 - p0) as f64)).min(p1.saturating_sub(1).max(p0))
}

/// Rounds a non-negative number of cells down, saturating.
fn cells_floor(value: f64) -> u64 {
    if value.is_finite() && value > 0.0 {
        // Saturating float-to-int conversion is the intent.
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let floored = value.floor() as u64;
        floored
    } else {
        0
    }
}

/// Rounds a non-negative number of cells, saturating.
fn cells(value: f64) -> u64 {
    if value.is_finite() && value > 0.0 {
        // Saturating float-to-int conversion is the intent.
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let rounded = value.round() as u64;
        rounded
    } else {
        0
    }
}

/// Band widths with range add and range sum in O(log n), so growing a box
/// costs the same however many bands it spans. Two Fenwick trees, the usual
/// construction; every sum fits in a u64 by far, since a band holds at most
/// the cells the whole page may take.
struct Fenwick {
    b1: Vec<u64>,
    b2: Vec<u64>,
}

impl Fenwick {
    fn new(len: usize) -> Self {
        Self {
            b1: vec![0; len + 1],
            b2: vec![0; len + 1],
        }
    }

    fn update(tree: &mut [u64], index: usize, value: u64) {
        let mut i = index + 1;
        while i < tree.len() {
            tree[i] = tree[i].wrapping_add(value);
            i += i.isolate_lowest_one();
        }
    }

    fn prefix_raw(tree: &[u64], index: usize) -> u64 {
        let mut i = index;
        let mut sum = 0_u64;
        while i > 0 {
            sum = sum.wrapping_add(tree[i]);
            i -= i.isolate_lowest_one();
        }
        sum
    }

    /// Adds `value` to every band in `lo..hi`.
    fn add(&mut self, lo: usize, hi: usize, value: u64) {
        if lo >= hi || value == 0 {
            return;
        }
        // Wrapping arithmetic: the trees hold terms that cancel out in
        // `prefix`, and intermediate terms may wrap.
        Self::update(&mut self.b1, lo, value);
        Self::update(&mut self.b1, hi, value.wrapping_neg());
        Self::update(&mut self.b2, lo, value.wrapping_mul(lo as u64));
        Self::update(
            &mut self.b2,
            hi,
            value.wrapping_neg().wrapping_mul(hi as u64),
        );
    }

    /// The sum of bands `0..end`.
    fn prefix(&self, end: usize) -> u64 {
        Self::prefix_raw(&self.b1, end)
            .wrapping_mul(end as u64)
            .wrapping_sub(Self::prefix_raw(&self.b2, end))
    }

    /// The sum of bands `lo..hi`.
    fn sum(&self, lo: usize, hi: usize) -> u64 {
        if lo >= hi {
            0
        } else {
            self.prefix(hi).wrapping_sub(self.prefix(lo))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extent(lo: f64, hi: f64, need: u64) -> Extent {
        Extent::new(lo, hi, need)
    }

    fn child(lo: f64, hi: f64, need: u64, parent: usize) -> Extent {
        Extent {
            parent: Some(parent),
            ..Extent::new(lo, hi, need)
        }
    }

    const EIGHT: Scale = Scale::PxPerCell(8.0);

    fn boxes(extents: &[Extent], snap: f64, scale: Scale) -> Fitted {
        fit(extents, &[], snap, scale)
    }

    #[test]
    fn fenwick_adds_and_sums_ranges() {
        let mut tree = Fenwick::new(6);
        tree.add(0, 6, 1);
        tree.add(2, 4, 5);
        assert_eq!(tree.sum(0, 6), 16);
        assert_eq!(tree.sum(2, 3), 6);
        assert_eq!(tree.sum(4, 6), 2);
        assert_eq!(tree.sum(3, 3), 0);
    }

    #[test]
    fn boxes_scale_without_needs() {
        let fitted = boxes(
            &[extent(40.0, 160.0, 0), extent(200.0, 320.0, 0)],
            5.0,
            EIGHT,
        );
        assert_eq!(fitted.ranges, [(0, 15), (20, 35)]);
        assert_eq!(fitted.total, 35);
    }

    #[test]
    fn close_boundaries_snap_together() {
        let fitted = boxes(&[extent(0.0, 80.0, 0), extent(3.0, 82.0, 0)], 5.0, EIGHT);
        assert_eq!(fitted.ranges, [(0, 10), (0, 10)]);
    }

    #[test]
    fn a_child_near_its_containers_edges_stays_inside_them() {
        // 3 px in from the left and 4 px in from the right: within the snap
        // of the container's edges, but a child's edges keep their own band.
        let fitted = boxes(
            &[extent(0.0, 240.0, 0), child(3.0, 236.0, 0, 0)],
            5.0,
            EIGHT,
        );
        let [(outer_lo, outer_hi), (inner_lo, inner_hi)] = fitted.ranges[..] else {
            panic!("two ranges");
        };
        assert!(outer_lo < inner_lo, "{:?}", fitted.ranges);
        assert!(inner_hi < outer_hi, "{:?}", fitted.ranges);
        // The same holds for a grandchild near its grandparent's edge.
        let fitted = boxes(
            &[
                extent(0.0, 240.0, 0),
                child(100.0, 237.0, 0, 0),
                child(200.0, 234.0, 0, 1),
            ],
            5.0,
            EIGHT,
        );
        let ends: Vec<u64> = fitted.ranges.iter().map(|r| r.1).collect();
        assert!(ends[2] < ends[1] && ends[1] < ends[0], "{ends:?}");
    }

    #[test]
    fn flush_and_outside_edges_still_merge() {
        // A child flush with its container shares its edge, as before.
        let fitted = boxes(
            &[extent(0.0, 240.0, 0), child(0.0, 240.0, 0, 0)],
            5.0,
            EIGHT,
        );
        assert_eq!(fitted.ranges, [(0, 30), (0, 30)]);
        // A child sticking out by 3 px is not inside, so its edge snaps to
        // the container's.
        let fitted = boxes(
            &[extent(0.0, 240.0, 0), child(-3.0, 120.0, 0, 0)],
            5.0,
            EIGHT,
        );
        assert_eq!(fitted.ranges[0].0, fitted.ranges[1].0);
        // Boxes that are not nested snap as before.
        let fitted = boxes(&[extent(0.0, 80.0, 0), extent(3.0, 82.0, 0)], 5.0, EIGHT);
        assert_eq!(fitted.ranges, [(0, 10), (0, 10)]);
    }

    #[test]
    fn a_header_line_still_snaps() {
        // A lane with a 30 px header band, which has no parent, and a child
        // 2 px below the header line: the child starts where the band ends,
        // one cell below the separator drawn on the band's last cell.
        let fitted = boxes(
            &[
                extent(0.0, 240.0, 0),
                extent(0.0, 30.0, 0),
                child(32.0, 120.0, 0, 0),
            ],
            5.0,
            EIGHT,
        );
        assert_eq!(fitted.ranges[1].1, fitted.ranges[2].0);
    }

    #[test]
    fn a_narrow_box_keeps_one_band() {
        let fitted = boxes(&[extent(0.0, 2.0, 0), extent(0.0, 80.0, 0)], 5.0, EIGHT);
        assert_eq!(fitted.ranges[0], (0, 1));
        assert_eq!(fitted.ranges[1].0, 0);
        assert!(fitted.ranges[1].1 >= 10);
    }

    #[test]
    fn only_the_bands_under_a_need_grow() {
        // Three boxes in a row; the middle one needs 18 cells, not 10.
        let fitted = boxes(
            &[
                extent(0.0, 80.0, 0),
                extent(120.0, 200.0, 18),
                extent(240.0, 320.0, 0),
            ],
            5.0,
            EIGHT,
        );
        assert_eq!(fitted.ranges, [(0, 10), (15, 33), (38, 48)]);
    }

    #[test]
    fn a_container_grows_only_for_what_its_children_lack() {
        let fitted = boxes(
            &[
                extent(0.0, 200.0, 30),  // container: 25 cells, needs 30
                extent(40.0, 120.0, 20), // child: 10 cells, needs 20
            ],
            5.0,
            EIGHT,
        );
        // The child grows to 20 first, which already makes the container 35.
        assert_eq!(fitted.ranges, [(0, 35), (5, 25)]);
    }

    #[test]
    fn a_shortfall_spreads_evenly_from_the_left() {
        let fitted = boxes(
            &[
                extent(0.0, 8.0, 0),
                extent(8.0, 16.0, 0),
                extent(0.0, 16.0, 7),
            ],
            5.0,
            EIGHT,
        );
        assert_eq!(fitted.ranges, [(0, 4), (4, 7), (0, 7)]);
    }

    #[test]
    fn one_cell_per_band() {
        let fitted = boxes(
            &[extent(0.0, 1000.0, 0), extent(400.0, 600.0, 4)],
            5.0,
            Scale::OneCellPerBand,
        );
        assert_eq!(fitted.ranges, [(0, 6), (1, 5)]);
    }

    #[test]
    fn rounding_is_cumulative() {
        // Ten 12 px bands at 8 px per cell: 15 cells in all, not 10 × 2.
        let extents: Vec<Extent> = (0..10)
            .map(|i| extent(f64::from(i) * 12.0, f64::from(i + 1) * 12.0, 0))
            .collect();
        assert_eq!(boxes(&extents, 5.0, EIGHT).total, 15);
    }

    #[test]
    fn points_between_boxes_get_their_own_band() {
        // A waypoint halfway between two boxes, and one in the middle of the
        // second box.
        let fitted = fit(
            &[extent(0.0, 80.0, 0), extent(160.0, 240.0, 3)],
            &[120.0, 200.0, 160.0],
            5.0,
            EIGHT,
        );
        assert_eq!(fitted.ranges, [(0, 10), (20, 30)]);
        // Its own stop, between the boxes; in proportion inside the box; on
        // the box's edge.
        assert_eq!(fitted.points, [15, 25, 20]);
        // A point outside every box widens the axis to reach it.
        let fitted = fit(&[extent(0.0, 80.0, 0)], &[-16.0, 160.0], 5.0, EIGHT);
        assert_eq!(fitted.ranges, [(2, 12)]);
        assert_eq!(fitted.points, [0, 22]);
        assert_eq!(fitted.total, 22);
    }

    #[test]
    fn a_point_inside_a_grown_box_keeps_its_place() {
        // Three rows for a 40 px box; its middle stays its middle row.
        let fitted = fit(
            &[extent(160.0, 200.0, 3)],
            &[180.0],
            5.0,
            Scale::PxPerCell(16.0),
        );
        assert_eq!(fitted.ranges, [(0, 3)]);
        assert_eq!(fitted.points, [1]);
    }

    #[test]
    fn nothing_to_fit() {
        assert_eq!(
            fit(&[], &[], 5.0, EIGHT),
            Fitted {
                ranges: Vec::new(),
                points: Vec::new(),
                total: 0
            }
        );
    }
}
