//! Glyphs drawn as shapes rather than from the font: box drawing, block
//! elements, braille, arrows and a few geometric shapes, among them the
//! arrowheads drawtui draws. Straight lines are whole pixels at the same
//! place in every cell, so they join from cell to cell.

use crate::mask::Mask;

/// A point in a cell, in pixels from its top-left corner.
type Point = (f32, f32);

/// Where lines run in a cell, and how thick they are.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Geometry {
    width: i32,
    height: i32,
    light: i32,
    heavy: i32,
}

impl Geometry {
    /// Lines for a `width` by `height` cell: light lines a tenth of the
    /// width, at least one pixel, and heavy ones twice that.
    pub(crate) fn new(width: u16, height: u16) -> Self {
        let width = i32::from(width);
        let light = ((width + 5) / 10).max(1);
        Self {
            width,
            height: i32::from(height),
            light,
            heavy: 2 * light,
        }
    }

    /// The first column of a vertical stroke `t` thick down the middle.
    fn x0(&self, t: i32) -> i32 {
        self.width / 2 - t / 2
    }

    /// The first row of a horizontal stroke `t` thick across the middle.
    fn y0(&self, t: i32) -> i32 {
        self.height / 2 - t / 2
    }

    /// The centre line of a light vertical stroke, in pixels.
    fn xc(&self) -> f32 {
        px(self.x0(self.light)) + px(self.light) / 2.0
    }

    /// The centre line of a light horizontal stroke, in pixels.
    fn yc(&self) -> f32 {
        px(self.y0(self.light)) + px(self.light) / 2.0
    }
}

/// Draws `c` into `mask` if it is one of the shapes, and says whether it was.
pub(crate) fn draw(mask: &mut Mask, c: char, g: &Geometry) -> bool {
    let code = u32::from(c);
    match code {
        0x2500..=0x257F => box_drawing(mask, code - 0x2500, g),
        0x2580..=0x259F => block(mask, code - 0x2580, g),
        0x2800..=0x28FF => braille(mask, code - 0x2800, g),
        _ => return other(mask, c, g),
    }
    true
}

/// A hollow box from `top` to `bottom`, across the mask: the glyph for a
/// character the font does not have.
pub(crate) fn missing(mask: &mut Mask, top: i32, bottom: i32, g: &Geometry) {
    let t = g.light;
    // A pixel of space on either side, so neighbouring boxes stay apart.
    let right = i32::try_from(mask.width).unwrap_or(i32::MAX) - 2;
    outline_rect(mask, 1, top, right, bottom, t);
}

/// The arms of each box-drawing character from U+2500, up, right, down and
/// left: 0 none, 1 light, 2 heavy, 3 double. Dashed lines, arcs and
/// diagonals are drawn separately and left empty here.
#[rustfmt::skip]
const ARMS: [&str; 128] = [
    // U+2500
    "0101", "0202", "1010", "2020", "", "", "", "",
    "", "", "", "", "0110", "0210", "0120", "0220",
    // U+2510
    "0011", "0012", "0021", "0022", "1100", "1200", "2100", "2200",
    "1001", "1002", "2001", "2002", "1110", "1210", "2110", "1120",
    // U+2520
    "2120", "2210", "1220", "2220", "1011", "1012", "2011", "1021",
    "2021", "2012", "1022", "2022", "0111", "0112", "0211", "0212",
    // U+2530
    "0121", "0122", "0221", "0222", "1101", "1102", "1201", "1202",
    "2101", "2102", "2201", "2202", "1111", "1112", "1211", "1212",
    // U+2540
    "2111", "1121", "2121", "2112", "2211", "1122", "1221", "2212",
    "1222", "2122", "2221", "2222", "", "", "", "",
    // U+2550
    "0303", "3030", "0310", "0130", "0330", "0013", "0031", "0033",
    "1300", "3100", "3300", "1003", "3001", "3003", "1310", "3130",
    // U+2560
    "3330", "1013", "3031", "3033", "0313", "0131", "0333", "1303",
    "3101", "3303", "1313", "3131", "3333", "", "", "",
    // U+2570
    "", "", "", "", "0001", "1000", "0100", "0010",
    "0002", "2000", "0200", "0020", "0201", "1020", "0102", "2010",
];

fn box_drawing(mask: &mut Mask, i: u32, g: &Geometry) {
    match i {
        // ┄ ┅ ┆ ┇ in threes, ┈ ┉ ┊ ┋ in fours.
        0x04..=0x0B => {
            let k = i - 0x04;
            dashed(mask, k % 4 >= 2, k % 2 == 1, if k < 4 { 3 } else { 4 }, g);
        }
        // ╌ ╍ ╎ ╏ in twos.
        0x4C..=0x4F => {
            let k = i - 0x4C;
            dashed(mask, k >= 2, k % 2 == 1, 2, g);
        }
        0x6D..=0x70 => arc(mask, i - 0x6D, g),
        0x71 => diagonals(mask, true, false, g),
        0x72 => diagonals(mask, false, true, g),
        0x73 => diagonals(mask, true, true, g),
        _ => {
            let digits = ARMS.get(i as usize).copied().unwrap_or_default().as_bytes();
            if let [up, right, down, left] = *digits {
                let arms = [up, right, down, left].map(|d| d - b'0');
                if arms.contains(&3) {
                    doubles(mask, arms, g);
                } else {
                    arms_of(mask, arms, g);
                }
            }
        }
    }
}

/// Light and heavy arms from the centre to the edges. Each arm reaches
/// across the strokes it meets, so corners and junctions close.
fn arms_of(mask: &mut Mask, arms: [u8; 4], g: &Geometry) {
    let [up, right, down, left] = arms.map(|weight| match weight {
        1 => g.light,
        2 => g.heavy,
        _ => 0,
    });
    let across_v = up.max(down);
    let across_h = left.max(right);
    // Where an arm `t` thick ends at the centre, along an axis `size` long:
    // across the thickest stroke it meets, or its own width if it meets none.
    let centre = |t: i32, across: i32, size: i32| {
        let t = if across > 0 { across } else { t };
        let first = size / 2 - t / 2;
        (first, first + t)
    };
    if up > 0 {
        let (_, end) = centre(up, across_h, g.height);
        mask.fill(g.x0(up), 0, g.x0(up) + up, end);
    }
    if down > 0 {
        let (start, _) = centre(down, across_h, g.height);
        mask.fill(g.x0(down), start, g.x0(down) + down, g.height);
    }
    if left > 0 {
        let (_, end) = centre(left, across_v, g.width);
        mask.fill(0, g.y0(left), end, g.y0(left) + left);
    }
    if right > 0 {
        let (start, _) = centre(right, across_v, g.width);
        mask.fill(start, g.y0(right), g.width, g.y0(right) + right);
    }
}

/// Box drawing with double lines: the outline of the bands that the double
/// arms cover, plus the single arms. Unicode never mixes single and double
/// in the same direction, so each direction is one or the other.
fn doubles(mask: &mut Mask, [up, right, down, left]: [u8; 4], g: &Geometry) {
    let (w, h, t) = (g.width, g.height, g.light);
    // Two strokes with a gap between them as wide as one.
    let band = 3 * t;
    let (bx0, by0) = (w / 2 - band / 2, h / 2 - band / 2);
    let (bx1, by1) = (bx0 + band, by0 + band);
    let (sx0, sy0) = (g.x0(t), g.y0(t));
    let (sx1, sy1) = (sx0 + t, sy0 + t);
    let vertical = up == 3 || down == 3;
    let horizontal = left == 3 || right == 3;

    // Double arms meet in the centre square where both directions are
    // double; beside single arms they stop on the single stroke.
    let (h_start, h_end) = if vertical { (bx0, bx1) } else { (sx0, sx1) };
    let (v_start, v_end) = if horizontal { (by0, by1) } else { (sy0, sy1) };
    let mut region = Mask::new(to_usize(w), to_usize(h));
    if left == 3 {
        region.fill(0, by0, h_end, by1);
    }
    if right == 3 {
        region.fill(h_start, by0, w, by1);
    }
    if up == 3 {
        region.fill(bx0, 0, bx1, v_end);
    }
    if down == 3 {
        region.fill(bx0, v_start, bx1, h);
    }
    let covered = |x: i32, y: i32| {
        usize::try_from(y * w + x)
            .ok()
            .and_then(|i| region.alpha.get(i))
            .is_some_and(|&a| a > 0)
    };
    // A pixel of a band within `t` of uncovered space inside the cell is on
    // its outline; the cell's edges do not count, so bands run on.
    for y in 0..h {
        for x in 0..w {
            if !covered(x, y) {
                continue;
            }
            let near_outside = (y - t..=y + t).any(|ny| {
                (x - t..=x + t)
                    .any(|nx| (0..w).contains(&nx) && (0..h).contains(&ny) && !covered(nx, ny))
            });
            if near_outside {
                mask.add(x, y, 255);
            }
        }
    }

    // Single arms run into the near line of the double band they meet, or
    // straight through it when they continue on the other side.
    if up == 1 {
        mask.fill(sx0, 0, sx1, if down == 1 { h } else { by0 + t });
    }
    if down == 1 {
        mask.fill(sx0, by1 - t, sx1, h);
    }
    if left == 1 {
        mask.fill(0, sy0, if right == 1 { w } else { bx0 + t }, sy1);
    }
    if right == 1 {
        mask.fill(bx1 - t, sy0, w, sy1);
    }
}

/// `count` dashes along the middle of the cell. Each takes its share of the
/// cell less a gap at its end, so the rhythm carries on into the next cell.
fn dashed(mask: &mut Mask, vertical: bool, heavy: bool, count: i32, g: &Geometry) {
    let t = if heavy { g.heavy } else { g.light };
    let length = if vertical { g.height } else { g.width };
    for i in 0..count {
        let start = length * i / count;
        let end = length * (i + 1) / count;
        let gap = ((end - start) / 3).max(1);
        if vertical {
            mask.fill(g.x0(t), start, g.x0(t) + t, end - gap);
        } else {
            mask.fill(start, g.y0(t), end - gap, g.y0(t) + t);
        }
    }
}

/// A rounded corner, `k` from 0 to 3 for ╭ ╮ ╯ ╰: a quarter circle as wide
/// as the cell allows, then straight light lines to the edges.
fn arc(mask: &mut Mask, k: u32, g: &Geometry) {
    let t = g.light;
    let (xc, yc) = (g.xc(), g.yc());
    let (w, h) = (px(g.width), px(g.height));
    let right = k == 0 || k == 3;
    let down = k <= 1;
    let room_x = if right { w - xc } else { xc };
    let room_y = if down { h - yc } else { yc };
    let r = room_x.min(room_y);
    // The circle's centre, inside the corner the arc turns around.
    let ox = if right { xc + r } else { xc - r };
    let oy = if down { yc + r } else { yc - r };
    let (inner, outer) = (r - px(t) / 2.0, r + px(t) / 2.0);
    mask.fill_shape(|x, y| {
        let in_quadrant =
            (if right { x <= ox } else { x >= ox }) && (if down { y <= oy } else { y >= oy });
        let (dx, dy) = (x - ox, y - oy);
        let d2 = dx * dx + dy * dy;
        in_quadrant && d2 >= inner * inner && d2 <= outer * outer
    });
    let (x0, y0) = (g.x0(t), g.y0(t));
    let (oxi, oyi) = (whole(ox), whole(oy));
    if down {
        mask.fill(x0, oyi, x0 + t, g.height);
    } else {
        mask.fill(x0, 0, x0 + t, oyi);
    }
    if right {
        mask.fill(oxi, y0, g.width, y0 + t);
    } else {
        mask.fill(0, y0, oxi, y0 + t);
    }
}

/// ╱ (`rising`), ╲ (`falling`) or both, corner to corner.
fn diagonals(mask: &mut Mask, rising: bool, falling: bool, g: &Geometry) {
    let (w, h) = (px(g.width), px(g.height));
    let half = px(g.light) / 2.0;
    let limit = half * half * (w * w + h * h);
    mask.fill_shape(|x, y| {
        // Distances to each diagonal, times its length, squared.
        let fall = x * h - y * w;
        let rise = x * h + y * w - w * h;
        (falling && fall * fall <= limit) || (rising && rise * rise <= limit)
    });
}

/// Block elements, U+2580 to U+259F: halves, eighths, shades and quadrants.
fn block(mask: &mut Mask, i: u32, g: &Geometry) {
    let (w, h) = (g.width, g.height);
    // `n` eighths of `size`, rounded.
    let eighths = |size: i32, n: u32| (size * to_i32(n) + 4) / 8;
    let (mx, my) = (eighths(w, 4), eighths(h, 4));
    match i {
        0x00 => mask.fill(0, 0, w, my),
        0x01..=0x08 => mask.fill(0, h - eighths(h, i), w, h),
        0x09..=0x0F => mask.fill(0, 0, eighths(w, 0x10 - i), h),
        0x10 => mask.fill(mx, 0, w, h),
        0x11..=0x13 => {
            let alpha = [64, 128, 191][(i - 0x11) as usize];
            mask.fill_alpha(0, 0, w, h, alpha);
        }
        0x14 => mask.fill(0, 0, w, eighths(h, 1)),
        0x15 => mask.fill(w - eighths(w, 1), 0, w, h),
        _ => {
            // Upper left, upper right, lower left, lower right.
            const QUADRANTS: [u8; 10] = [
                4,
                8,
                1,
                1 | 4 | 8,
                1 | 8,
                1 | 2 | 4,
                1 | 2 | 8,
                2,
                2 | 4,
                2 | 4 | 8,
            ];
            let bits = QUADRANTS[(i - 0x16) as usize];
            for (bit, x0, y0, x1, y1) in [
                (1, 0, 0, mx, my),
                (2, mx, 0, w, my),
                (4, 0, my, mx, h),
                (8, mx, my, w, h),
            ] {
                if bits & bit != 0 {
                    mask.fill(x0, y0, x1, y1);
                }
            }
        }
    }
}

/// Braille patterns, U+2800 to U+28FF: up to eight round dots in two
/// columns of four.
fn braille(mask: &mut Mask, bits: u32, g: &Geometry) {
    // The dot for each bit, as (column, row).
    const DOTS: [(u8, u8); 8] = [
        (0, 0),
        (0, 1),
        (0, 2),
        (1, 0),
        (1, 1),
        (1, 2),
        (0, 3),
        (1, 3),
    ];
    let (w, h) = (px(g.width), px(g.height));
    let radius = (w / 4.0).min(h / 8.0) * 0.6;
    let centres: Vec<Point> = DOTS
        .iter()
        .enumerate()
        .filter(|&(i, _)| bits & (1 << i) != 0)
        .map(|(_, &(col, row))| {
            (
                w * f32::from(1 + 2 * col) / 4.0,
                h * f32::from(1 + 2 * row) / 8.0,
            )
        })
        .collect();
    if centres.is_empty() {
        return;
    }
    mask.fill_shape(|x, y| {
        centres.iter().any(|&(cx, cy)| {
            let (dx, dy) = (x - cx, y - cy);
            dx * dx + dy * dy <= radius * radius
        })
    });
}

/// Arrowheads, arrows and a few geometric shapes the font lacks.
fn other(mask: &mut Mask, c: char, g: &Geometry) -> bool {
    let (w, h) = (px(g.width), px(g.height));
    let (xc, yc) = (g.xc(), g.yc());
    let t = g.light;
    match c {
        // drawtui's arrowheads: as long as the cell is wide, pointing at the
        // far edge, so the line they end meets them.
        '▶' | '►' => fill_polygon(mask, &[(0.0, yc - w / 2.0), (w, yc), (0.0, yc + w / 2.0)]),
        '◀' | '◄' => fill_polygon(mask, &[(w, yc - w / 2.0), (w, yc + w / 2.0), (0.0, yc)]),
        '▲' => {
            fill_polygon(mask, &[(xc, 0.0), (xc + w / 2.0, w), (xc - w / 2.0, w)]);
            mask.fill(g.x0(t), g.width - 1, g.x0(t) + t, g.height);
        }
        '▼' => {
            fill_polygon(
                mask,
                &[(xc - w / 2.0, h - w), (xc + w / 2.0, h - w), (xc, h)],
            );
            mask.fill(g.x0(t), 0, g.x0(t) + t, g.height - g.width + 1);
        }
        '▸' => small_triangle(mask, g, (1.0, 0.0)),
        '◂' => small_triangle(mask, g, (-1.0, 0.0)),
        '▴' => small_triangle(mask, g, (0.0, -1.0)),
        '▾' => small_triangle(mask, g, (0.0, 1.0)),
        '■' | '□' | '▪' | '▫' => {
            let side = if matches!(c, '■' | '□') { 7 } else { 5 };
            let side = (g.width * side + 5) / 10;
            let (x0, y0) = ((g.width - side) / 2, (g.height - side) / 2);
            if matches!(c, '■' | '▪') {
                mask.fill(x0, y0, x0 + side, y0 + side);
            } else {
                outline_rect(mask, x0, y0, x0 + side - 1, y0 + side - 1, t);
            }
        }
        '●' | '○' | '◦' => {
            let r = w * if c == '◦' { 0.25 } else { 0.4 };
            let inner = if c == '●' { 0.0 } else { r - px(t) };
            let (cx, cy) = (w / 2.0, h / 2.0);
            mask.fill_shape(|x, y| {
                let (dx, dy) = (x - cx, y - cy);
                let d2 = dx * dx + dy * dy;
                d2 <= r * r && d2 >= inner * inner
            });
        }
        '◆' | '◇' => {
            let (cx, cy, r) = (w / 2.0, h / 2.0, w * 0.45);
            let inner = if c == '◆' { 0.0 } else { r - px(t) * 1.5 };
            mask.fill_shape(|x, y| {
                let d = (x - cx).abs() + (y - cy).abs();
                d <= r && d >= inner
            });
        }
        '→' | '←' | '↔' => {
            let head = w * 0.3;
            let (start, end) = (0.5, w - 0.5);
            mask.fill(1, g.y0(t), g.width - 1, g.y0(t) + t);
            if c != '←' {
                fill_polygon(
                    mask,
                    &[(end - head, yc - head), (end, yc), (end - head, yc + head)],
                );
            }
            if c != '→' {
                fill_polygon(
                    mask,
                    &[
                        (start + head, yc - head),
                        (start + head, yc + head),
                        (start, yc),
                    ],
                );
            }
        }
        '↑' | '↓' | '↕' => {
            let head = w * 0.3;
            let (top, bottom) = (yc - w * 0.75, yc + w * 0.75);
            mask.fill(g.x0(t), whole(top), g.x0(t) + t, whole(bottom));
            if c != '↓' {
                fill_polygon(
                    mask,
                    &[(xc, top), (xc + head, top + head), (xc - head, top + head)],
                );
            }
            if c != '↑' {
                fill_polygon(
                    mask,
                    &[
                        (xc - head, bottom - head),
                        (xc + head, bottom - head),
                        (xc, bottom),
                    ],
                );
            }
        }
        // Check marks and crosses, common in status diagrams.
        '✓' | '✔' | '✗' | '✘' => {
            let pen = px(if matches!(c, '✓' | '✗') {
                g.light
            } else {
                g.heavy
            }) * 1.5;
            let at = |fx: f32, fy: f32| (w * fx, yc + w * fy);
            let lines = if matches!(c, '✓' | '✔') {
                vec![
                    (at(0.15, 0.0), at(0.4, 0.3)),
                    (at(0.4, 0.3), at(0.9, -0.45)),
                ]
            } else {
                vec![
                    (at(0.2, -0.35), at(0.8, 0.35)),
                    (at(0.8, -0.35), at(0.2, 0.35)),
                ]
            };
            stroke(mask, &lines, pen);
        }
        _ => return false,
    }
    true
}

/// Line segments `pen` pixels wide, with round ends.
fn stroke(mask: &mut Mask, lines: &[(Point, Point)], pen: f32) {
    let reach = pen * pen / 4.0;
    mask.fill_shape(|x, y| {
        lines.iter().any(|&((ax, ay), (bx, by))| {
            // The nearest point of the segment, then its distance, squared.
            let (dx, dy) = (bx - ax, by - ay);
            let along = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            let (ex, ey) = (x - ax - along * dx, y - ay - along * dy);
            ex * ex + ey * ey <= reach
        })
    });
}

/// A triangle half the cell's width, centred, pointing along `(dx, dy)`.
fn small_triangle(mask: &mut Mask, g: &Geometry, (dx, dy): Point) {
    let (xc, yc) = (g.xc(), g.yc());
    let r = px(g.width) * 0.3;
    // The tip, then the base's ends on either side of the axis.
    let tip = (xc + dx * r, yc + dy * r);
    let base = (xc - dx * r, yc - dy * r);
    let (nx, ny) = (-dy * r, dx * r);
    fill_polygon(
        mask,
        &[tip, (base.0 + nx, base.1 + ny), (base.0 - nx, base.1 - ny)],
    );
}

/// Fills a convex polygon, its points in either order.
fn fill_polygon(mask: &mut Mask, points: &[Point]) {
    mask.fill_shape(|x, y| {
        let mut sign = 0.0_f32;
        for (i, &(ax, ay)) in points.iter().enumerate() {
            let (bx, by) = points[(i + 1) % points.len()];
            let cross = (bx - ax) * (y - ay) - (by - ay) * (x - ax);
            if cross != 0.0 {
                if sign != 0.0 && cross.signum() != sign {
                    return false;
                }
                sign = cross.signum();
            }
        }
        true
    });
}

/// The outline of the rectangle from (`x0`, `y0`) to (`x1`, `y1`), both
/// included, `t` pixels thick.
fn outline_rect(mask: &mut Mask, x0: i32, y0: i32, x1: i32, y1: i32, t: i32) {
    mask.fill(x0, y0, x1 + 1, y0 + t);
    mask.fill(x0, y1 + 1 - t, x1 + 1, y1 + 1);
    mask.fill(x0, y0, x0 + t, y1 + 1);
    mask.fill(x1 + 1 - t, y0, x1 + 1, y1 + 1);
}

/// A pixel count as `f32`; cells are small enough that this is exact.
fn px(value: i32) -> f32 {
    value as f32
}

/// A position in pixels, rounded to the nearest pixel edge.
fn whole(value: f32) -> i32 {
    value.round() as i32
}

/// A small count as `i32`.
fn to_i32(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// A non-negative size as `usize`.
fn to_usize(value: i32) -> usize {
    usize::try_from(value).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 10;
    const H: usize = 20;

    fn shape(c: char) -> Mask {
        let mut mask = Mask::new(W, H);
        assert!(
            draw(&mut mask, c, &Geometry::new(10, 20)),
            "{c:?} is a shape"
        );
        mask
    }

    /// The mask as text, `#` for covered pixels, for readable assertions.
    fn picture(mask: &Mask) -> String {
        mask.alpha
            .chunks(mask.width)
            .map(|row| {
                row.iter()
                    .map(|&a| if a >= 128 { '#' } else { '.' })
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn row(mask: &Mask, y: usize) -> String {
        picture(mask).lines().nth(y).unwrap_or_default().to_owned()
    }

    fn column(mask: &Mask, x: usize) -> String {
        (0..mask.height)
            .map(|y| if mask.get(x, y) >= 128 { '#' } else { '.' })
            .collect()
    }

    #[test]
    fn every_box_drawing_and_block_character_is_a_shape() {
        for code in (0x2500..=0x259F).chain(0x2800..=0x28FF) {
            let c = char::from_u32(code).expect("a character");
            let mask = shape(c);
            // Only the blank braille pattern draws nothing.
            assert_eq!(
                mask.alpha.iter().all(|&a| a == 0),
                code == 0x2800,
                "{c:?} U+{code:04X}"
            );
        }
    }

    #[test]
    fn lines_cross_the_whole_cell_at_fixed_places() {
        let h = shape('─');
        assert_eq!(row(&h, 10), "##########");
        assert_eq!(row(&h, 9), "..........");
        assert_eq!(row(&h, 11), "..........");
        let v = shape('│');
        assert_eq!(column(&v, 5), "#".repeat(H));
        assert_eq!(column(&v, 4), ".".repeat(H));
        let heavy = shape('━');
        assert_eq!(row(&heavy, 9), "##########");
        assert_eq!(row(&heavy, 10), "##########");
        assert_eq!(row(&heavy, 8), "..........");
    }

    #[test]
    fn corners_and_junctions_close() {
        let corner = shape('┌');
        assert_eq!(row(&corner, 10), ".....#####");
        assert_eq!(
            column(&corner, 5),
            format!("{}{}", ".".repeat(10), "#".repeat(10))
        );
        let tee = shape('┴');
        assert_eq!(row(&tee, 10), "##########");
        assert_eq!(
            column(&tee, 5),
            format!("{}{}", "#".repeat(11), ".".repeat(9))
        );
        // A heavy arm meeting a light one starts at the light line's edge.
        let mixed = shape('┍');
        assert_eq!(row(&mixed, 9), ".....#####");
        assert_eq!(row(&mixed, 10), ".....#####");
        assert_eq!(
            column(&mixed, 5),
            format!("{}{}", ".".repeat(9), "#".repeat(11))
        );
    }

    #[test]
    fn double_lines_outline_their_bands() {
        let corner = shape('╔');
        assert_eq!(
            picture(&corner).lines().skip(8).take(5).collect::<Vec<_>>(),
            [
                "..........",
                "....######",
                "....#.....",
                "....#.####",
                "....#.#...",
            ]
        );
        let cross = shape('╪');
        assert_eq!(row(&cross, 9), "##########");
        assert_eq!(row(&cross, 10), ".....#....");
        assert_eq!(row(&cross, 11), "##########");
        assert_eq!(column(&cross, 5), "#".repeat(H));
        // The single arm starts on the band's near line.
        let tee = shape('╤');
        assert_eq!(
            column(&tee, 5),
            format!("{}#.{}", ".".repeat(9), "#".repeat(9))
        );
    }

    #[test]
    fn dashes_leave_gaps() {
        assert_eq!(row(&shape('┄'), 10), "##.##.###.");
        assert_eq!(column(&shape('┆'), 5), "####..#####..#####..");
    }

    #[test]
    fn rounded_corners_end_on_the_lines() {
        let arc = shape('╭');
        // It leaves through the bottom on the vertical line, and through the
        // right on the horizontal one.
        assert_eq!(&column(&arc, 5)[15..], "#####");
        assert!(arc.get(9, 10) >= 128);
        assert_eq!(arc.get(0, 0), 0);
        assert_eq!(arc.get(9, 19), 0);
    }

    #[test]
    fn blocks_and_braille() {
        assert_eq!(
            column(&shape('▀'), 3),
            format!("{}{}", "#".repeat(10), ".".repeat(10))
        );
        assert_eq!(row(&shape('▌'), 3), "#####.....");
        assert!(shape('█').alpha.iter().all(|&a| a == 255));
        assert!(shape('▒').alpha.iter().all(|&a| a == 128));
        let quadrant = shape('▚');
        assert_eq!(row(&quadrant, 0), "#####.....");
        assert_eq!(row(&quadrant, 19), ".....#####");
        // Dots 1 and 8: top left and bottom right.
        let dots = shape('⢁');
        assert!(dots.get(2, 2) >= 128);
        assert!(dots.get(7, 17) >= 128);
        assert_eq!(dots.get(7, 2), 0);
        assert_eq!(dots.get(2, 17), 0);
    }

    #[test]
    fn arrowheads_meet_their_lines() {
        // ▶ starts at the left edge, where the line comes in, and its tip
        // reaches the right edge.
        let right = shape('▶');
        assert!(right.get(0, 10) >= 128);
        assert!(right.get(8, 10) >= 128);
        assert!(right.get(9, 10) > 0);
        // ▲ and ▼ have a stem to the edge the line comes from.
        let up = shape('▲');
        assert_eq!(&column(&up, 5)[9..], "#".repeat(11));
        assert!(up.get(5, 1) >= 128);
        let down = shape('▼');
        assert_eq!(&column(&down, 5)[..11], "#".repeat(11));
        assert!(down.get(5, 18) >= 128);
    }

    #[test]
    fn other_characters_are_not_shapes() {
        let mut mask = Mask::new(W, H);
        for c in ['a', ' ', '漢', '…'] {
            assert!(!draw(&mut mask, c, &Geometry::new(10, 20)), "{c:?}");
        }
        assert!(mask.alpha.iter().all(|&a| a == 0));
    }

    #[test]
    fn missing_glyphs_show_a_hollow_box() {
        let mut mask = Mask::new(2 * W, H);
        missing(&mut mask, 4, 15, &Geometry::new(10, 20));
        assert_eq!(row(&mask, 4), ".##################.");
        assert_eq!(row(&mask, 10), ".#................#.");
        assert_eq!(row(&mask, 15), ".##################.");
    }
}
