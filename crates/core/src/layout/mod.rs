//! layout: the Model in pixels to the Scene in cells (Q6, Q7).
//!
//! Each axis is fitted on its own (see [`fit`]): x first, so labels can wrap
//! to the final widths, then y, with each box needing as many rows as its
//! wrapped label has lines. When `max_width` is set and the page is wider,
//! or the page breaks a size limit, the fit is retried more compactly:
//! empty space scaled down further, then every band one cell, then labels
//! wrapped at every word, then labels cut, with a diagnostic.
//!
//! Edges are not laid out yet: routing is phase 4.

mod fit;
#[cfg(test)]
mod tests;
pub(crate) mod text;

use crate::resolve::model::{self, Model, Vertex, VertexKind};
use crate::{
    Align, Color, Diagnostic, DiagnosticCode, Fit, Item, Label, LayoutOptions, Limits, Node,
    NodeKind, Rect, Scene, Severity, Size, Span, Stroke, Weight,
};
use fit::{Extent, Fitted, Scale};

/// Pixels per column for the compress fit before any growth: the 8×16 px
/// cell of the architecture's example.
const PX_PER_COL: f64 = 8.0;

/// Coarser scales tried, in order, when the page is too wide.
const SHRINK_PX_PER_COL: [f64; 8] = [10.0, 12.0, 16.0, 24.0, 32.0, 48.0, 64.0, 128.0];

/// The most cells all nodes together may cover, as a multiple of
/// [`Limits::max_output_cells`], so painting stays bounded however the
/// boxes overlap.
const PAINT_FACTOR: u64 = 16;

/// Colours from the Model to the Scene.
pub(crate) mod color {
    use crate::Color;
    use crate::resolve::model::Paint;

    /// A Model colour as a Scene colour: one RGB value when both themes
    /// show the same, else both.
    pub(crate) fn from_paint(paint: Paint) -> Color {
        match paint {
            Paint::Default => Color::Default,
            Paint::Rgb { light, dark } if light == dark => Color::Rgb(light.r, light.g, light.b),
            Paint::Rgb { light, dark } => Color::Adaptive {
                light: (light.r, light.g, light.b),
                dark: (dark.r, dark.g, dark.b),
            },
        }
    }
}

/// Lays out one page. The Scene's diagnostics are left empty; the second
/// value holds layout's own.
pub(crate) fn layout(
    model: &Model,
    opts: &LayoutOptions,
    limits: &Limits,
) -> (Scene, Vec<Diagnostic>) {
    let boxes: Vec<Shape> = model
        .items
        .iter()
        .filter_map(|item| match item {
            model::Item::Vertex(v) => Shape::new(v),
            model::Item::Edge(_) => None,
        })
        .collect();
    let settings = Settings::new(opts);
    let mut diagnostics = Vec::new();
    let placed = choose(&boxes, &settings, opts.max_width, limits, &mut diagnostics);
    let background = model.background.map_or(Color::Default, color::from_paint);
    let Some(placed) = placed else {
        return (scene(Size::default(), background, Vec::new()), diagnostics);
    };
    let size = Size::new(to_u16(placed.width), to_u16(placed.height));
    let mut items = Vec::with_capacity(boxes.len());
    let budget = limits.max_output_cells.saturating_mul(PAINT_FACTOR);
    let mut painted = 0_u64;
    let mut left_out = 0_usize;
    for (b, p) in boxes.iter().zip(placed.boxes) {
        let area = (p.x.1 - p.x.0).saturating_mul(p.y.1 - p.y.0);
        painted = painted.saturating_add(area);
        if painted > budget {
            left_out += 1;
            continue;
        }
        items.push(Item::Node(b.node(p, &mut diagnostics)));
    }
    if left_out > 0 {
        diagnostics.push(Diagnostic::new(
            Severity::Error,
            DiagnosticCode::LimitExceeded,
            None,
            format!(
                "{left_out} cells left out: with them the boxes would cover more than {PAINT_FACTOR} times the limit of {} cells",
                limits.max_output_cells
            ),
        ));
    }
    (scene(size, background, items), diagnostics)
}

fn scene(size: Size, background: Color, items: Vec<Item>) -> Scene {
    Scene {
        schema: Scene::SCHEMA,
        size,
        background,
        items,
        diagnostics: Vec::new(),
    }
}

fn to_u16(value: u64) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}

/// The layout settings, checked: a value that is not a positive number gets
/// its default.
struct Settings {
    snap: f64,
    aspect: f64,
    px_per_col: f64,
    grow: bool,
}

impl Settings {
    fn new(opts: &LayoutOptions) -> Self {
        let positive = |value: f32, default: f64| {
            let value = f64::from(value);
            if value.is_finite() && value > 0.0 {
                value
            } else {
                default
            }
        };
        let (px_per_col, grow) = match opts.fit {
            Fit::Scale { px_per_col } => (positive(px_per_col, PX_PER_COL), false),
            _ => (PX_PER_COL, true),
        };
        let snap = f64::from(opts.snap_px);
        Self {
            snap: if snap.is_finite() && snap >= 0.0 {
                snap
            } else {
                5.0
            },
            aspect: positive(opts.cell_aspect, 2.0),
            px_per_col,
            grow,
        }
    }
}

/// How much room labels claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Needs {
    /// Wrapping labels their widest word, others their widest line.
    Lines,
    /// Every label its widest word.
    Words,
    /// Every label its widest word, but at most this many cells.
    Capped(u64),
    /// Nothing: the scale fit, where labels wrap and are cut to the boxes.
    None,
}

/// One try at fitting the page.
#[derive(Debug, Clone, Copy)]
struct Attempt {
    x: Scale,
    y: Scale,
    needs: Needs,
}

/// Fits the page, retrying more compactly until it is within `max_width`
/// and the limits. `None` when even the most compact fit breaks a limit; a
/// diagnostic says so.
fn choose(
    boxes: &[Shape],
    settings: &Settings,
    max_width: Option<u16>,
    limits: &Limits,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Placed> {
    let base_needs = if settings.grow {
        Needs::Lines
    } else {
        Needs::None
    };
    let scale = |px: f64| Scale::PxPerCell(px);
    let base = Attempt {
        x: scale(settings.px_per_col),
        y: scale(settings.px_per_col * settings.aspect),
        needs: base_needs,
    };
    let within_limits = |p: &Placed| {
        p.width <= u64::from(u16::MAX)
            && p.height <= u64::from(u16::MAX)
            && p.width.saturating_mul(p.height) <= limits.max_output_cells
    };
    let fits =
        |p: &Placed| within_limits(p) && max_width.is_none_or(|max| p.width <= u64::from(max));
    let first = place(boxes, settings, base);
    if fits(&first) {
        return Some(first);
    }
    // Shrink rows too only when the page breaks a limit, not just the width.
    let shrink_y = !within_limits(&first);
    let y_for = |x: Scale| match (shrink_y, x) {
        (false, _) => base.y,
        (true, Scale::PxPerCell(px)) => scale(px * settings.aspect),
        (true, Scale::OneCellPerBand) => Scale::OneCellPerBand,
    };
    let mut attempts: Vec<Attempt> = SHRINK_PX_PER_COL
        .iter()
        .filter(|&&px| px > settings.px_per_col)
        .map(|&px| Attempt {
            x: scale(px),
            y: y_for(scale(px)),
            needs: base_needs,
        })
        .collect();
    let compact = Attempt {
        x: Scale::OneCellPerBand,
        y: y_for(Scale::OneCellPerBand),
        needs: base_needs,
    };
    attempts.push(compact);
    if settings.grow {
        attempts.push(Attempt {
            needs: Needs::Words,
            ..compact
        });
    }
    for attempt in attempts {
        let placed = place(boxes, settings, attempt);
        if fits(&placed) {
            return Some(placed);
        }
    }
    // Cut labels: the widest cap on label widths that still fits.
    let widest = boxes.iter().map(|b| b.widest_word).max().unwrap_or(0);
    let capped = |cap| Attempt {
        needs: Needs::Capped(cap),
        ..compact
    };
    let smallest = place(boxes, settings, capped(0));
    if !fits(&smallest) {
        if !within_limits(&smallest) {
            diagnostics.push(Diagnostic::new(
                Severity::Error,
                DiagnosticCode::LimitExceeded,
                None,
                format!(
                    "the page needs {}x{} cells, beyond the limit of {} cells or 65535 a side; nothing drawn",
                    smallest.width, smallest.height, limits.max_output_cells
                ),
            ));
            return None;
        }
        if let Some(max) = max_width {
            diagnostics.push(Diagnostic::new(
                Severity::Warning,
                DiagnosticCode::WidthExceeded,
                None,
                format!(
                    "the page needs {} columns, more than the maximum of {max}; drawn wider",
                    smallest.width
                ),
            ));
        }
        return Some(smallest);
    }
    let (mut lo, mut hi) = (0, widest);
    let mut best = smallest;
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let placed = place(boxes, settings, capped(mid));
        if fits(&placed) {
            lo = mid;
            best = placed;
        } else {
            hi = mid - 1;
        }
    }
    Some(best)
}

/// A vertex ready to be fitted.
struct Shape<'a> {
    vertex: &'a Vertex,
    kind: NodeKind,
    border: Option<Stroke>,
    fill: Option<Color>,
    lines: Vec<Vec<Span>>,
    wrap: bool,
    align: Align,
    vertical: model::VerticalAlign,
    /// Columns between the box's edge and its text: border, then padding.
    inset_x: u64,
    /// Rows between the box's edge and its text: the border.
    inset_y: u64,
    widest_line: u64,
    widest_word: u64,
    header: Option<Header>,
}

/// A swimlane's header, in pixels from the lane's edge.
#[derive(Debug, Clone, Copy)]
struct Header {
    size: f64,
    top: bool,
}

impl<'a> Shape<'a> {
    /// `None` for a vertex that draws nothing, such as a group.
    fn new(vertex: &'a Vertex) -> Option<Self> {
        let image = vertex.kind == VertexKind::Image;
        if vertex.stroke.is_none() && vertex.fill.is_none() && vertex.label.is_none() && !image {
            return None;
        }
        let mut border = vertex.stroke.map(|line| Stroke {
            color: color::from_paint(line.color),
            weight: if line.width >= 3.0 {
                Weight::Heavy
            } else {
                Weight::Light
            },
            dashed: line.dashed,
        });
        if image {
            let mut dashed = border.unwrap_or_default();
            dashed.dashed = true;
            border = Some(dashed);
        }
        let fill = vertex.fill.map(color::from_paint);
        let kind = match vertex.kind {
            VertexKind::Rounded => NodeKind::Rounded,
            VertexKind::Text => NodeKind::Text,
            VertexKind::Image => NodeKind::ImagePlaceholder,
            VertexKind::Container => NodeKind::Container,
            // The header is placed with the lane.
            VertexKind::Swimlane { .. } => NodeKind::Swimlane {
                header: Rect::default(),
            },
            VertexKind::Rect | VertexKind::Fallback => NodeKind::Rect,
        };
        let header = match vertex.kind {
            VertexKind::Swimlane {
                start_size,
                horizontal,
            } => {
                let extent = if horizontal {
                    vertex.bounds.height
                } else {
                    vertex.bounds.width
                };
                Some(Header {
                    size: start_size.clamp(0.0, extent.max(0.0)),
                    top: horizontal,
                })
            }
            _ => None,
        };
        let mut lines = vertex
            .label
            .as_ref()
            .map(text::scene_lines)
            .unwrap_or_default();
        if image && lines.is_empty() {
            lines.push(text::plain_line("[image]"));
        }
        let (widest_line, widest_word) = text::measure(&lines);
        let b = u64::from(border.is_some());
        let padded = u64::from(border.is_some() || fill.is_some());
        Some(Self {
            vertex,
            kind,
            border,
            fill,
            wrap: vertex.label.as_ref().is_some_and(|l| l.wrap),
            align: match vertex.label.as_ref().map(|l| l.align) {
                Some(model::Align::Left) => Align::Left,
                Some(model::Align::Right) => Align::Right,
                _ => Align::Center,
            },
            vertical: vertex
                .label
                .as_ref()
                .map_or(model::VerticalAlign::Middle, |l| l.vertical_align),
            lines,
            inset_x: b + padded,
            inset_y: b,
            widest_line: widest_line as u64,
            widest_word: widest_word as u64,
            header,
        })
    }

    fn border_cells(&self) -> u64 {
        u64::from(self.border.is_some())
    }

    /// The columns the label's text needs.
    fn text_need(&self, needs: Needs) -> u64 {
        if self.lines.is_empty() {
            return 0;
        }
        match needs {
            Needs::Lines if self.wrap => self.widest_word,
            Needs::Lines => self.widest_line,
            Needs::Words => self.widest_word,
            Needs::Capped(cap) => self.widest_word.min(cap),
            Needs::None => 0,
        }
    }

    /// The columns the box, or the part holding its label, needs.
    fn width_need(&self, needs: Needs) -> u64 {
        if needs == Needs::None {
            return 0;
        }
        if self.lines.is_empty() {
            2 * self.border_cells()
        } else {
            self.text_need(needs) + 2 * self.inset_x
        }
    }

    /// The rows the part holding the label needs for `lines` lines.
    fn height_need(&self, lines: usize, needs: Needs) -> u64 {
        if needs == Needs::None {
            0
        } else {
            lines as u64 + 2 * self.inset_y
        }
    }

    fn x_extents(&self, needs: Needs, out: &mut Vec<Extent>) {
        let bounds = self.vertex.bounds;
        let (lo, hi) = (bounds.x, bounds.x + bounds.width);
        match self.header {
            Some(header) if !header.top => {
                let lane = if needs == Needs::None {
                    0
                } else {
                    2 * self.border_cells()
                };
                out.push(Extent { lo, hi, need: lane });
                out.push(Extent {
                    lo,
                    hi: lo + header.size,
                    need: self.width_need(needs),
                });
            }
            _ => out.push(Extent {
                lo,
                hi,
                need: self.width_need(needs),
            }),
        }
    }

    fn y_extents(&self, lines: usize, needs: Needs, out: &mut Vec<Extent>) {
        let bounds = self.vertex.bounds;
        let (lo, hi) = (bounds.y, bounds.y + bounds.height);
        let label = if self.lines.is_empty() {
            if needs == Needs::None {
                0
            } else {
                2 * self.border_cells()
            }
        } else {
            self.height_need(lines, needs)
        };
        match self.header {
            Some(header) if header.top => {
                let lane = if needs == Needs::None {
                    0
                } else {
                    2 * self.border_cells()
                };
                out.push(Extent { lo, hi, need: lane });
                out.push(Extent {
                    lo,
                    hi: lo + header.size,
                    need: label,
                });
            }
            _ => out.push(Extent {
                lo,
                hi,
                need: label,
            }),
        }
    }

    /// The node, placed.
    fn node(&self, placed: PlacedBox, diagnostics: &mut Vec<Diagnostic>) -> Node {
        let rect = cell_rect(placed.x, placed.y);
        let kind = match self.kind {
            NodeKind::Swimlane { .. } => NodeKind::Swimlane {
                header: cell_rect(placed.text_x, placed.text_y),
            },
            other => other,
        };
        let label = (!placed.lines.is_empty()).then(|| {
            let area = cell_rect(
                (
                    placed.text_x.0 + self.inset_x,
                    placed.text_x.1.saturating_sub(self.inset_x),
                ),
                (
                    placed.text_y.0 + self.inset_y,
                    placed.text_y.1.saturating_sub(self.inset_y),
                ),
            );
            let count = u16::try_from(placed.lines.len()).unwrap_or(u16::MAX);
            let rows = count.min(area.height);
            let offset = match self.vertical {
                model::VerticalAlign::Top => 0,
                model::VerticalAlign::Middle => (area.height - rows) / 2,
                model::VerticalAlign::Bottom => area.height - rows,
            };
            let too_wide = placed
                .lines
                .iter()
                .any(|line| text::line_width(line) > usize::from(area.width));
            if too_wide || count > area.height {
                diagnostics.push(Diagnostic::new(
                    Severity::Warning,
                    DiagnosticCode::LabelTruncated,
                    Some(&self.vertex.id),
                    format!(
                        "the label needs more room than {}x{} cells; cut",
                        area.width, area.height
                    ),
                ));
            }
            Label {
                rect: Rect::new(area.x, area.y + offset, area.width, rows),
                lines: placed.lines,
                align: self.align,
            }
        });
        Node {
            id: self.vertex.id.clone(),
            kind,
            rect,
            border: self.border,
            fill: self.fill,
            label,
            source_shape: self.vertex.shape.clone(),
            link: self.vertex.link.clone(),
            properties: self.vertex.properties.clone(),
        }
    }
}

/// A half-open range on each axis as a Scene rectangle. Every value fits a
/// u16 once the page is within its limits.
fn cell_rect(x: (u64, u64), y: (u64, u64)) -> Rect {
    let x0 = to_u16(x.0);
    let y0 = to_u16(y.0);
    Rect::new(
        x0,
        y0,
        to_u16(x.1).saturating_sub(x0),
        to_u16(y.1).saturating_sub(y0),
    )
}

/// The page fitted once.
struct Placed {
    width: u64,
    height: u64,
    boxes: Vec<PlacedBox>,
}

/// Where one box landed, in cells: the box, the part holding its label
/// (the box itself, or a swimlane's header), and its wrapped lines.
struct PlacedBox {
    x: (u64, u64),
    y: (u64, u64),
    text_x: (u64, u64),
    text_y: (u64, u64),
    lines: Vec<Vec<Span>>,
}

/// Fits the page once: x, then wrapping, then y.
fn place(boxes: &[Shape], settings: &Settings, attempt: Attempt) -> Placed {
    let needs = attempt.needs;
    let mut extents = Vec::with_capacity(boxes.len() + 1);
    let mut first_x = Vec::with_capacity(boxes.len());
    for b in boxes {
        first_x.push(extents.len());
        b.x_extents(needs, &mut extents);
    }
    let Fitted {
        ranges: xs,
        total: width,
    } = fit::fit(&extents, settings.snap, attempt.x);

    // Wrap each label to the columns it got. Words wider than a line are
    // broken only while every label still fits whole.
    let wrap_all = !matches!(needs, Needs::Lines);
    let break_words = matches!(needs, Needs::Lines | Needs::Words);
    let mut wrapped = Vec::with_capacity(boxes.len());
    for (b, &i) in boxes.iter().zip(&first_x) {
        let text_x = match b.header {
            Some(header) if !header.top => xs[i + 1],
            _ => xs[i],
        };
        let columns = (text_x.1 - text_x.0).saturating_sub(2 * b.inset_x);
        let lines = if b.wrap || wrap_all {
            text::wrap(
                &b.lines,
                usize::try_from(columns).unwrap_or(usize::MAX),
                break_words,
            )
        } else {
            b.lines.clone()
        };
        wrapped.push((text_x, lines));
    }

    let mut extents = Vec::with_capacity(boxes.len() + 1);
    let mut first_y = Vec::with_capacity(boxes.len());
    for (b, (_, lines)) in boxes.iter().zip(&wrapped) {
        first_y.push(extents.len());
        b.y_extents(lines.len(), needs, &mut extents);
    }
    let Fitted {
        ranges: ys,
        total: height,
    } = fit::fit(&extents, settings.snap, attempt.y);

    let placed = boxes
        .iter()
        .zip(wrapped)
        .zip(first_x.iter().zip(&first_y))
        .map(|((b, (text_x, lines)), (&i, &j))| {
            let text_y = match b.header {
                Some(header) if header.top => ys[j + 1],
                _ => ys[j],
            };
            PlacedBox {
                x: xs[i],
                y: ys[j],
                text_x,
                text_y,
                lines,
            }
        })
        .collect();
    Placed {
        width,
        height,
        boxes: placed,
    }
}
