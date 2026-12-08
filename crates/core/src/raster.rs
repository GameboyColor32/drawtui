//! raster: the Scene to the Grid.
//!
//! Paints in layers: every fill in paint order, then every border and edge
//! into a line canvas, which turns the lines meeting in each cell into one
//! junction glyph, then arrowheads, then every label on top. Colours are
//! resolved for the theme here (Q10), so the Grid holds only `Default` and
//! `Rgb`.

use unicode_segmentation::UnicodeSegmentation;

use crate::layout::text;
use crate::{
    Align, Color, Edge, GlyphProfile, Grid, Item, Label, Marker, Modifiers, NodeKind, Point,
    RasterOptions, Rect, Scene, SpanKind, Stroke, Theme, Weight,
};

const UP: u8 = 1;
const DOWN: u8 = 1 << 1;
const LEFT: u8 = 1 << 2;
const RIGHT: u8 = 1 << 3;

/// Paints `scene` into a new grid.
pub(crate) fn raster(scene: &Scene, opts: &RasterOptions) -> Grid {
    let mut grid = Grid::new(scene.size.width, scene.size.height);
    let background = for_theme(scene.background, opts.theme);
    for cell in &mut grid.cells {
        cell.bg = background;
    }
    let owner = |index: usize| u32::try_from(index).ok();

    for (index, item) in scene.items.iter().enumerate() {
        if let Item::Node(node) = item
            && let Some(fill) = node.fill
        {
            let bg = for_theme(fill, opts.theme);
            for i in cells_in(grid.width, grid.height, node.rect) {
                let cell = &mut grid.cells[i];
                " ".clone_into(&mut cell.symbol);
                cell.fg = Color::Default;
                cell.bg = bg;
                cell.modifiers = Modifiers::NONE;
                cell.owner = owner(index);
            }
        }
    }

    let mut canvas = Canvas::new(grid.width, grid.height);
    let pen = |stroke: Stroke, index: usize| Pen {
        stroke,
        color: for_theme(stroke.color, opts.theme),
        owner: owner(index),
    };
    for (index, item) in scene.items.iter().enumerate() {
        match item {
            Item::Node(node) => {
                let Some(stroke) = node.border else { continue };
                let pen = pen(stroke, index);
                canvas.rect(node.rect, &pen, node.kind == NodeKind::Rounded);
                if let NodeKind::Swimlane { header } = node.kind {
                    canvas.header(node.rect, header, &pen);
                }
            }
            Item::Edge(edge) => {
                if let Some(stroke) = edge.stroke {
                    canvas.edge(edge, &pen(stroke, index));
                }
            }
        }
    }
    canvas.paint(&mut grid, opts.glyphs);

    for (index, item) in scene.items.iter().enumerate() {
        if let Item::Edge(edge) = item
            && let Some(stroke) = edge.stroke
        {
            let fg = for_theme(stroke.color, opts.theme);
            for (at, from, to) in arrowheads(edge) {
                let glyph = arrowhead(opts.glyphs, from, to);
                put(
                    &mut grid,
                    at.x,
                    at.y,
                    glyph,
                    fg,
                    Modifiers::NONE,
                    owner(index),
                );
            }
        }
    }

    for (index, item) in scene.items.iter().enumerate() {
        let labels = match item {
            Item::Node(node) => node.label.as_slice(),
            Item::Edge(edge) => &edge.labels,
        };
        for label in labels {
            paint_label(&mut grid, label, owner(index), opts);
        }
    }

    // Default-coloured glyphs on an explicit background take black or white,
    // whichever contrasts more.
    for cell in &mut grid.cells {
        if cell.fg == Color::Default
            && cell.symbol != " "
            && let Color::Rgb(r, g, b) = cell.bg
        {
            cell.fg = contrasting(r, g, b);
        }
    }
    grid
}

/// The colour to show on a `theme` background.
fn for_theme(color: Color, theme: Theme) -> Color {
    match color {
        Color::Adaptive { light, dark } => {
            let (r, g, b) = if theme == Theme::Light { light } else { dark };
            Color::Rgb(r, g, b)
        }
        other => other,
    }
}

/// Black or white, whichever reads better on this colour.
fn contrasting(r: u8, g: u8, b: u8) -> Color {
    let brightness = 299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b);
    if brightness > 128_000 {
        Color::Rgb(0, 0, 0)
    } else {
        Color::Rgb(255, 255, 255)
    }
}

/// The index of every cell of a `width` by `height` grid inside `rect`.
fn cells_in(width: u16, height: u16, rect: Rect) -> impl Iterator<Item = usize> {
    let x_end = rect.x.saturating_add(rect.width).min(width);
    let y_end = rect.y.saturating_add(rect.height).min(height);
    let row = usize::from(width);
    (rect.y..y_end)
        .flat_map(move |y| (rect.x..x_end).map(move |x| usize::from(y) * row + usize::from(x)))
}

/// How a node's lines are drawn.
struct Pen {
    stroke: Stroke,
    color: Color,
    owner: Option<u32>,
}

/// The lines passing through one cell.
#[derive(Clone, Copy, Default)]
struct LineCell {
    /// Which of the four neighbours each line leaves towards.
    dirs: u8,
    heavy: bool,
    /// Whether any solid line passes; dashed only when none does.
    solid: bool,
    rounded: bool,
    color: Color,
    owner: Option<u32>,
}

/// Lines from every border, merged per cell before any glyph is chosen.
struct Canvas {
    width: u16,
    height: u16,
    cells: Vec<LineCell>,
}

impl Canvas {
    fn new(width: u16, height: u16) -> Self {
        Self {
            width,
            height,
            cells: vec![LineCell::default(); usize::from(width) * usize::from(height)],
        }
    }

    fn add(&mut self, x: u16, y: u16, dirs: u8, pen: &Pen, rounded: bool) {
        if x >= self.width || y >= self.height {
            return;
        }
        let cell = &mut self.cells[usize::from(y) * usize::from(self.width) + usize::from(x)];
        cell.dirs |= dirs;
        cell.heavy |= pen.stroke.weight == Weight::Heavy;
        cell.solid |= !pen.stroke.dashed;
        cell.rounded |= rounded;
        cell.color = pen.color;
        cell.owner = pen.owner;
    }

    /// The border of `rect`; a rectangle one cell thin is a line.
    fn rect(&mut self, rect: Rect, pen: &Pen, rounded: bool) {
        if rect.width == 0 || rect.height == 0 {
            return;
        }
        let (x0, y0) = (rect.x, rect.y);
        let x1 = x0.saturating_add(rect.width - 1);
        let y1 = y0.saturating_add(rect.height - 1);
        match (rect.width, rect.height) {
            (1, 1) => {}
            (1, _) => (y0..=y1).for_each(|y| self.add(x0, y, UP | DOWN, pen, false)),
            (_, 1) => (x0..=x1).for_each(|x| self.add(x, y0, LEFT | RIGHT, pen, false)),
            _ => {
                self.add(x0, y0, DOWN | RIGHT, pen, rounded);
                self.add(x1, y0, DOWN | LEFT, pen, rounded);
                self.add(x0, y1, UP | RIGHT, pen, rounded);
                self.add(x1, y1, UP | LEFT, pen, rounded);
                for x in x0 + 1..x1 {
                    self.add(x, y0, LEFT | RIGHT, pen, false);
                    self.add(x, y1, LEFT | RIGHT, pen, false);
                }
                for y in y0 + 1..y1 {
                    self.add(x0, y, UP | DOWN, pen, false);
                    self.add(x1, y, UP | DOWN, pen, false);
                }
            }
        }
    }

    /// The line between a swimlane's header and its body, joined to the
    /// lane's border. None when the header fills the lane.
    fn header(&mut self, lane: Rect, header: Rect, pen: &Pen) {
        if lane.width < 2 || lane.height < 2 || header.width == 0 || header.height == 0 {
            return;
        }
        let x1 = lane.x.saturating_add(lane.width - 1);
        let y1 = lane.y.saturating_add(lane.height - 1);
        if header.width == lane.width {
            let y = header.y.saturating_add(header.height - 1);
            if y > lane.y && y < y1 {
                self.add(lane.x, y, RIGHT, pen, false);
                for x in lane.x + 1..x1 {
                    self.add(x, y, LEFT | RIGHT, pen, false);
                }
                self.add(x1, y, LEFT, pen, false);
            }
        } else {
            let x = header.x.saturating_add(header.width - 1);
            if x > lane.x && x < x1 {
                self.add(x, lane.y, DOWN, pen, false);
                for y in lane.y + 1..y1 {
                    self.add(x, y, UP | DOWN, pen, false);
                }
                self.add(x, y1, UP, pen, false);
            }
        }
    }

    /// An edge's line along its path. At an attached end with an arrowhead
    /// the line stops one cell short, where the arrowhead goes.
    fn edge(&mut self, edge: &Edge, pen: &Pen) {
        let cells = path_cells(&edge.path);
        let skip_start = edge.source.is_some() && edge.start == Marker::Arrow;
        let skip_end = edge.target.is_some() && edge.end == Marker::Arrow;
        let lo = usize::from(skip_start);
        let hi = cells.len().saturating_sub(usize::from(skip_end));
        if hi <= lo {
            return;
        }
        for pair in cells[lo..hi].windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (from_a, from_b) = match (b.x.cmp(&a.x), b.y.cmp(&a.y)) {
                (std::cmp::Ordering::Greater, _) => (RIGHT, LEFT),
                (std::cmp::Ordering::Less, _) => (LEFT, RIGHT),
                (_, std::cmp::Ordering::Greater) => (DOWN, UP),
                _ => (UP, DOWN),
            };
            self.add(a.x, a.y, from_a, pen, false);
            self.add(b.x, b.y, from_b, pen, false);
        }
    }

    fn paint(&self, grid: &mut Grid, profile: GlyphProfile) {
        let width = usize::from(self.width);
        for (i, line) in self.cells.iter().enumerate() {
            if line.dirs == 0 {
                continue;
            }
            let x = i % width;
            let cell = &mut grid.cells[i];
            glyph(profile, line, x).clone_into(&mut cell.symbol);
            cell.fg = line.color;
            cell.modifiers = Modifiers::NONE;
            cell.owner = line.owner;
        }
    }
}

/// The glyph for the lines in a cell. Unicode has no dashed corners or
/// junctions and no heavy rounded corners; those take the light solid glyph.
fn glyph(profile: GlyphProfile, line: &LineCell, x: usize) -> &'static str {
    let dirs = line.dirs;
    let horizontal = dirs & (UP | DOWN) == 0;
    let vertical = dirs & (LEFT | RIGHT) == 0;
    let dashed = !line.solid;
    let heavy = line.heavy;
    if profile == GlyphProfile::Ascii {
        return match (horizontal, vertical, dashed) {
            (true, _, true) if x % 2 == 1 => " ",
            (true, _, _) => "-",
            (_, true, true) => ":",
            (_, true, false) => "|",
            _ => "+",
        };
    }
    if horizontal {
        return match (dashed, heavy) {
            (true, true) => "┅",
            (true, false) => "┄",
            (false, true) => "━",
            (false, false) => "─",
        };
    }
    if vertical {
        return match (dashed, heavy) {
            (true, true) => "┇",
            (true, false) => "┆",
            (false, true) => "┃",
            (false, false) => "│",
        };
    }
    let corner = |light: &'static str, heavy_glyph: &'static str, round: &'static str| {
        if line.rounded {
            round
        } else if heavy {
            heavy_glyph
        } else {
            light
        }
    };
    match dirs {
        d if d == DOWN | RIGHT => corner("┌", "┏", "╭"),
        d if d == DOWN | LEFT => corner("┐", "┓", "╮"),
        d if d == UP | RIGHT => corner("└", "┗", "╰"),
        d if d == UP | LEFT => corner("┘", "┛", "╯"),
        d if d == UP | DOWN | RIGHT => pick(heavy, "├", "┣"),
        d if d == UP | DOWN | LEFT => pick(heavy, "┤", "┫"),
        d if d == DOWN | LEFT | RIGHT => pick(heavy, "┬", "┳"),
        d if d == UP | LEFT | RIGHT => pick(heavy, "┴", "┻"),
        _ => pick(heavy, "┼", "╋"),
    }
}

const fn pick(heavy: bool, light: &'static str, heavy_glyph: &'static str) -> &'static str {
    if heavy { heavy_glyph } else { light }
}

/// Every cell of a path given by its corners, in order. A step that is not
/// along a row or a column goes across, then down or up.
fn path_cells(path: &[Point]) -> Vec<Point> {
    let mut cells: Vec<Point> = Vec::new();
    for &corner in path {
        let Some(&last) = cells.last() else {
            cells.push(corner);
            continue;
        };
        let mut at = last;
        while at.x != corner.x {
            at.x = if corner.x > at.x { at.x + 1 } else { at.x - 1 };
            cells.push(at);
        }
        while at.y != corner.y {
            at.y = if corner.y > at.y { at.y + 1 } else { at.y - 1 };
            cells.push(at);
        }
    }
    cells
}

/// Each arrowhead of an edge: the cell it takes, and two cells whose order
/// gives the way it points. At an attached end it takes the cell before the
/// end and points at the end; a loose end carries it.
fn arrowheads(edge: &Edge) -> Vec<(Point, Point, Point)> {
    let cells = path_cells(&edge.path);
    let n = cells.len();
    let mut out = Vec::new();
    if n < 2 {
        return out;
    }
    if edge.start == Marker::Arrow {
        let at = if edge.source.is_some() {
            cells[1]
        } else {
            cells[0]
        };
        out.push((at, cells[1], cells[0]));
    }
    if edge.end == Marker::Arrow {
        let at = if edge.target.is_some() {
            cells[n - 2]
        } else {
            cells[n - 1]
        };
        out.push((at, cells[n - 2], cells[n - 1]));
    }
    out
}

/// The arrowhead glyph pointing the way from `from` to its neighbour `to`.
fn arrowhead(profile: GlyphProfile, from: Point, to: Point) -> &'static str {
    let unicode = profile == GlyphProfile::Unicode;
    if to.x > from.x {
        if unicode { "▶" } else { ">" }
    } else if to.x < from.x {
        if unicode { "◀" } else { "<" }
    } else if to.y < from.y {
        if unicode { "▲" } else { "^" }
    } else if unicode {
        "▼"
    } else {
        "v"
    }
}

/// The marker that ends cut text.
const fn truncation_marker(profile: GlyphProfile) -> &'static str {
    match profile {
        GlyphProfile::Unicode => "…",
        _ => "...",
    }
}

/// Paints a label's lines into its rectangle, aligned. A line wider than
/// the rectangle, and the last line shown when more follow, end with the
/// profile's truncation marker.
fn paint_label(grid: &mut Grid, label: &Label, owner: Option<u32>, opts: &RasterOptions) {
    let rect = label.rect;
    let room = usize::from(rect.width);
    if room == 0 || rect.height == 0 {
        return;
    }
    let marker = truncation_marker(opts.glyphs);
    let marker_width = text::width(marker);
    let shown = label.lines.len().min(usize::from(rect.height));
    for (row, line) in label.lines.iter().take(shown).enumerate() {
        let y = rect
            .y
            .saturating_add(u16::try_from(row).unwrap_or(u16::MAX));
        if line.iter().any(|span| span.kind == SpanKind::Rule) {
            let rule = if opts.glyphs == GlyphProfile::Ascii {
                "-"
            } else {
                "─"
            };
            for x in 0..rect.width {
                put(
                    grid,
                    rect.x.saturating_add(x),
                    y,
                    rule,
                    Color::Default,
                    Modifiers::NONE,
                    owner,
                );
            }
            continue;
        }
        let more_below = row + 1 == shown && label.lines.len() > shown;
        let cut = text::line_width(line) > room || more_below;
        let text_room = if cut {
            room.saturating_sub(marker_width)
        } else {
            room
        };
        // The graphemes that fit, with their style.
        let mut cells: Vec<(&str, usize, Color, Modifiers)> = Vec::new();
        let mut used = 0;
        'spans: for span in line {
            let fg = for_theme(span.style.fg, opts.theme);
            if span.kind == SpanKind::Separator {
                if used + 1 > text_room {
                    break;
                }
                let bar = if opts.glyphs == GlyphProfile::Ascii {
                    "|"
                } else {
                    "│"
                };
                cells.push((bar, 1, Color::Default, Modifiers::NONE));
                used += 1;
                continue;
            }
            for grapheme in span.text.graphemes(true) {
                let width = text::grapheme_width(grapheme);
                if used + width > text_room {
                    break 'spans;
                }
                cells.push((grapheme, width, fg, span.style.modifiers));
                used += width;
            }
        }
        let marker_cells = if cut { marker_width.min(room) } else { 0 };
        let content = used + marker_cells;
        let offset = match label.align {
            Align::Left => 0,
            Align::Right => room - content,
            _ => (room - content) / 2,
        };
        let mut x = rect
            .x
            .saturating_add(u16::try_from(offset).unwrap_or(u16::MAX));
        for (grapheme, width, fg, modifiers) in cells {
            put(grid, x, y, grapheme, fg, modifiers, owner);
            for extra in 1..width {
                let half = x.saturating_add(u16::try_from(extra).unwrap_or(u16::MAX));
                put(grid, half, y, "", fg, modifiers, owner);
            }
            x = x.saturating_add(u16::try_from(width).unwrap_or(u16::MAX));
        }
        if cut {
            for grapheme in marker.graphemes(true).take(marker_cells) {
                put(grid, x, y, grapheme, Color::Default, Modifiers::NONE, owner);
                x = x.saturating_add(1);
            }
        }
    }
}

/// Writes one glyph, keeping the cell's background.
fn put(
    grid: &mut Grid,
    x: u16,
    y: u16,
    symbol: &str,
    fg: Color,
    modifiers: Modifiers,
    owner: Option<u32>,
) {
    if let Some(cell) = grid.get_mut(x, y) {
        symbol.clone_into(&mut cell.symbol);
        cell.fg = fg;
        cell.modifiers = modifiers;
        cell.owner = owner;
    }
}

#[cfg(test)]
mod tests;
