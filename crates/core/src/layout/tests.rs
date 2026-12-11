//! Layout tests: the architecture's examples, the compact retries, and
//! property tests of the fit.

use proptest::prelude::*;

use super::fit::{Extent, Scale, fit};
use super::layout;
use crate::parse::PxPoint;
use crate::resolve::model::{
    self, Align, End, Line, Model, Paint, PxRect, SpanStyle, TextLine, TextSpan, Vertex,
    VertexKind, VerticalAlign,
};
use crate::{
    DiagnosticCode, Fit, GlyphProfile, Item, LayoutOptions, Limits, Marker, Point, RasterOptions,
    Rect, Scene, raster, write_text,
};

fn label(text: &str, wrap: bool) -> model::Label {
    model::Label {
        lines: text
            .split('\n')
            .map(|line| {
                TextLine::Spans(vec![TextSpan {
                    text: line.to_owned(),
                    style: SpanStyle::default(),
                    kind: model::SpanKind::Text,
                }])
            })
            .collect(),
        align: Align::Center,
        vertical_align: VerticalAlign::Middle,
        wrap,
    }
}

fn boxed(id: &str, bounds: PxRect, text: Option<&str>) -> model::Item {
    model::Item::Vertex(Vertex {
        id: id.to_owned(),
        parent: None,
        bounds,
        kind: VertexKind::Rect,
        shape: "rect".to_owned(),
        stroke: Some(Line {
            color: Paint::Default,
            width: 1.0,
            dashed: false,
        }),
        fill: None,
        label: text.map(|t| label(t, false)),
        link: None,
        properties: Vec::new(),
    })
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> PxRect {
    PxRect {
        x,
        y,
        width,
        height,
    }
}

/// The architecture's three boxes, 80 px wide with 16 px between them.
fn three_boxes() -> Model {
    Model {
        items: vec![
            boxed("web", rect(0.0, 0.0, 80.0, 40.0), Some("Web")),
            boxed("auth", rect(96.0, 0.0, 80.0, 40.0), Some("Authentication")),
            boxed("db", rect(192.0, 0.0, 80.0, 40.0), Some("DB")),
        ],
        ..Model::default()
    }
}

fn render(model: &Model, opts: &LayoutOptions, limits: &Limits) -> (String, Vec<String>) {
    let (scene, diagnostics) = layout(model, opts, limits);
    let grid = raster(
        &scene,
        &RasterOptions::default().with_glyphs(GlyphProfile::Unicode),
    );
    (
        write_text(&grid),
        diagnostics.iter().map(ToString::to_string).collect(),
    )
}

#[test]
fn compress_grows_only_the_columns_under_a_long_label() {
    let (text, diagnostics) = render(
        &three_boxes(),
        &LayoutOptions::default(),
        &Limits::default(),
    );
    assert_eq!(
        text,
        "┌────────┐  ┌────────────────┐  ┌────────┐\n\
         │  Web   │  │ Authentication │  │   DB   │\n\
         └────────┘  └────────────────┘  └────────┘\n"
    );
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn scale_keeps_proportions_and_cuts_labels() {
    let opts = LayoutOptions::default().with_fit(Fit::Scale { px_per_col: 8.0 });
    let (text, diagnostics) = render(&three_boxes(), &opts, &Limits::default());
    assert_eq!(
        text,
        "┌────────┐  ┌────────┐  ┌────────┐\n\
         │  Web   │  │ Authe… │  │   DB   │\n\
         └────────┘  └────────┘  └────────┘\n"
    );
    assert_eq!(
        diagnostics,
        ["warning[label-truncated] cell auth: the label needs more room than 6x1 cells; cut"]
    );
}

#[test]
fn max_width_cuts_labels_as_a_last_resort() {
    let opts = LayoutOptions::default().with_max_width(Some(30));
    let (text, diagnostics) = render(&three_boxes(), &opts, &Limits::default());
    assert!(
        text.lines().all(|line| line.chars().count() <= 30),
        "{text}"
    );
    assert!(text.contains("│ Authentica… │"), "{text}");
    assert_eq!(
        diagnostics,
        ["warning[label-truncated] cell auth: the label needs more room than 11x1 cells; cut"]
    );
}

#[test]
fn max_width_first_shrinks_empty_space() {
    let model = Model {
        items: vec![
            boxed("a", rect(0.0, 0.0, 80.0, 40.0), Some("A")),
            boxed("b", rect(400.0, 0.0, 80.0, 40.0), Some("B")),
        ],
        ..Model::default()
    };
    let opts = LayoutOptions::default().with_max_width(Some(30));
    let (text, diagnostics) = render(&model, &opts, &Limits::default());
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let widest = text.lines().map(|l| l.chars().count()).max().unwrap();
    assert!(widest <= 30 && widest > 20, "{text}");
}

#[test]
fn max_width_too_small_for_the_page() {
    let opts = LayoutOptions::default().with_max_width(Some(5));
    let (_, diagnostics) = render(&three_boxes(), &opts, &Limits::default());
    assert_eq!(
        diagnostics[0],
        "warning[width-exceeded]: the page needs 14 columns, more than the maximum of 5; drawn wider"
    );
    // Every label is cut, here to nothing.
    assert_eq!(diagnostics.len(), 4, "{diagnostics:?}");
}

#[test]
fn a_page_beyond_the_cell_limit_is_left_empty() {
    let limits = Limits::default().with_max_output_cells(10);
    let (scene, diagnostics) = layout(&three_boxes(), &LayoutOptions::default(), &limits);
    assert!(scene.items.is_empty());
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code, DiagnosticCode::LimitExceeded);
}

#[test]
fn painting_is_bounded_however_boxes_overlap() {
    let items = (0..20)
        .map(|i| boxed(&i.to_string(), rect(0.0, 0.0, 80.0, 48.0), None))
        .collect();
    let model = Model {
        items,
        ..Model::default()
    };
    // One box covers the whole 10x3 page; 16 of them use up the budget.
    let limits = Limits::default().with_max_output_cells(30);
    let (scene, diagnostics) = layout(&model, &LayoutOptions::default(), &limits);
    assert_eq!(scene.items.len(), 16);
    assert_eq!(
        diagnostics[0].to_string(),
        "error[limit-exceeded]: 4 cells left out: with them the boxes would cover more than 16 times the limit of 30 cells"
    );
}

#[test]
fn bad_settings_fall_back_to_their_defaults() {
    let opts = LayoutOptions::default()
        .with_snap_px(f32::NAN)
        .with_cell_aspect(-1.0)
        .with_fit(Fit::Scale { px_per_col: 0.0 });
    let (text, _) = render(&three_boxes(), &opts, &Limits::default());
    assert!(text.starts_with("┌────────┐  ┌────────┐"), "{text}");
}

fn line() -> Line {
    Line {
        color: Paint::Default,
        width: 1.0,
        dashed: false,
    }
}

fn connect(id: &str, source: &str, target: &str) -> model::Edge {
    model::Edge {
        id: id.to_owned(),
        parent: None,
        source: End::Vertex {
            id: source.to_owned(),
            port: None,
        },
        target: End::Vertex {
            id: target.to_owned(),
            port: None,
        },
        waypoints: Vec::new(),
        stroke: Some(line()),
        start: Marker::None,
        end: Marker::Arrow,
        labels: Vec::new(),
        link: None,
        properties: Vec::new(),
    }
}

fn edge_label(id: &str, text: &str) -> model::EdgeLabel {
    model::EdgeLabel {
        id: id.to_owned(),
        label: label(text, false),
        along: 0.0,
        across: 0.0,
        offset: PxPoint { x: 0.0, y: 0.0 },
    }
}

/// The architecture's Q8 example: A to B, with C between them.
fn around_c() -> Model {
    Model {
        items: vec![
            boxed("a", rect(0.0, 40.0, 40.0, 40.0), Some("A")),
            boxed("c", rect(80.0, 40.0, 40.0, 40.0), Some("C")),
            boxed("b", rect(160.0, 40.0, 40.0, 40.0), Some("B")),
            model::Item::Edge(connect("e", "a", "b")),
        ],
        ..Model::default()
    }
}

#[test]
fn edges_go_around_boxes() {
    let (text, diagnostics) = render(&around_c(), &LayoutOptions::default(), &Limits::default());
    assert_eq!(
        text,
        "   ┌─────────────────┐\n\
         \x20  │                 ▼\n\
         ┌──┴┐     ┌───┐     ┌───┐\n\
         │ A │     │ C │     │ B │\n\
         └───┘     └───┘     └───┘\n"
    );
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn too_much_routing_work_draws_the_edge_straight() {
    let limits = Limits::default().with_max_router_steps_per_edge(5);
    let (text, diagnostics) = render(&around_c(), &LayoutOptions::default(), &limits);
    assert_eq!(
        diagnostics,
        [
            "warning[edge-unrouted] cell e: no route around the shapes within the router's work cap; drawn straight"
        ]
    );
    assert!(text.contains("│ A ├─────┼─C─┼────▶│ B │"), "{text}");
}

#[test]
fn an_edge_ending_on_a_hidden_edge_is_skipped() {
    let mut hidden = connect("hidden", "a", "b");
    hidden.stroke = None;
    let mut join = connect("join", "c", "a");
    join.source = End::Edge {
        id: "hidden".to_owned(),
    };
    let mut model = around_c();
    model.items.truncate(3);
    model.items.push(model::Item::Edge(hidden));
    model.items.push(model::Item::Edge(join));
    let (scene, diagnostics) = layout(&model, &LayoutOptions::default(), &Limits::default());
    assert_eq!(scene.items.len(), 3);
    assert_eq!(
        diagnostics[0].to_string(),
        "error[edge-unrouted] cell join: it ends on an edge that has no route; skipped"
    );
}

#[test]
fn edges_join_edges_and_labels_sit_on_their_line() {
    let mut first = connect("first", "a", "b");
    first.labels.push(edge_label("first", "x"));
    let mut join = connect("join", "c", "a");
    join.source = End::Edge {
        id: "first".to_owned(),
    };
    join.target = End::Vertex {
        id: "c".to_owned(),
        port: None,
    };
    let mut model = around_c();
    model.items[3] = model::Item::Edge(first);
    model.items.push(model::Item::Edge(join));
    let (text, diagnostics) = render(&model, &LayoutOptions::default(), &Limits::default());
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(
        text,
        "   ┌───────x┬────────┐\n\
         \x20  │        ▼        ▼\n\
         ┌──┴┐     ┌───┐     ┌───┐\n\
         │ A │     │ C │     │ B │\n\
         └───┘     └───┘     └───┘\n"
    );
}

#[test]
fn a_loop_whose_ends_meet_is_reported() {
    let port = Some(model::Port {
        x: 1.0,
        y: 0.5,
        dx: 0.0,
        dy: 0.0,
    });
    let mut looped = connect("loop", "a", "a");
    looped.source = End::Vertex {
        id: "a".to_owned(),
        port,
    };
    looped.target = End::Vertex {
        id: "a".to_owned(),
        port,
    };
    let mut model = around_c();
    model.items[3] = model::Item::Edge(looped);
    let (scene, diagnostics) = layout(&model, &LayoutOptions::default(), &Limits::default());
    assert_eq!(scene.items.len(), 3);
    assert_eq!(
        diagnostics[0].to_string(),
        "error[edge-unrouted] cell loop: its two ends are the same cell; skipped"
    );
}

#[test]
fn a_label_with_no_room_is_dropped() {
    let mut e = connect("e", "a", "b");
    e.labels.push(edge_label("e-label", &"long ".repeat(20)));
    let mut model = around_c();
    model.items[3] = model::Item::Edge(e);
    let (scene, diagnostics) = layout(&model, &LayoutOptions::default(), &Limits::default());
    assert_eq!(
        diagnostics[0].to_string(),
        "error[label-dropped] cell e-label: no free cells near its place on the route; left out"
    );
    let Some(Item::Edge(edge)) = scene.items.last() else {
        panic!("the edge is drawn")
    };
    assert!(edge.labels.is_empty());
}

#[test]
fn ports_loops_and_loose_ends() {
    let mut fixed = connect("fixed", "a", "b");
    fixed.source = End::Vertex {
        id: "a".to_owned(),
        port: Some(model::Port {
            x: 0.5,
            y: 1.0,
            dx: 0.0,
            dy: 0.0,
        }),
    };
    let looped = connect("loop", "b", "b");
    let mut loose = connect("loose", "a", "b");
    loose.source = End::Point(PxPoint { x: 0.0, y: 200.0 });
    loose.target = End::Point(PxPoint { x: 120.0, y: 200.0 });
    loose.start = Marker::Arrow;
    let model = Model {
        items: vec![
            boxed("a", rect(0.0, 0.0, 80.0, 48.0), Some("A")),
            boxed("b", rect(160.0, 80.0, 80.0, 48.0), Some("B")),
            model::Item::Edge(fixed),
            model::Item::Edge(looped),
            model::Item::Edge(loose),
        ],
        ..Model::default()
    };
    let (text, diagnostics) = render(&model, &LayoutOptions::default(), &Limits::default());
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(
        text,
        "┌────────┐\n\
         │   A    │\n\
         └────┬───┘\n\
         \x20    │\n\
         \x20    │                      ▼─┐\n\
         \x20    │              ┌────────┐│\n\
         \x20    └─────────────▶│   B    ├┘\n\
         \x20                   └────────┘\n\
         \n\n\n\n\n\
         ◀──────────────▶\n"
    );
}

/// Every place a line passes through a box or label that is not around one
/// of its ends.
fn crossings(scene: &Scene) -> Vec<String> {
    let inside = |r: Rect, p: Point| {
        p.x >= r.x
            && p.y >= r.y
            && u32::from(p.x) < u32::from(r.x) + u32::from(r.width)
            && u32::from(p.y) < u32::from(r.y) + u32::from(r.height)
    };
    let mut blocks = Vec::new();
    for item in &scene.items {
        if let Item::Node(n) = item {
            if n.border.is_some() || n.fill.is_some() {
                blocks.push((n.id.clone(), n.rect));
            }
            if let Some(l) = &n.label {
                blocks.push((n.id.clone(), l.rect));
            }
        }
    }
    let mut out = Vec::new();
    for item in &scene.items {
        let Item::Edge(e) = item else { continue };
        let mut cells: Vec<Point> = Vec::new();
        for &corner in &e.path {
            let Some(&last) = cells.last() else {
                cells.push(corner);
                continue;
            };
            let mut at = last;
            while at != corner {
                at.x = if corner.x > at.x {
                    at.x + 1
                } else if corner.x < at.x {
                    at.x - 1
                } else {
                    at.x
                };
                at.y = if corner.y > at.y {
                    at.y + 1
                } else if corner.y < at.y {
                    at.y - 1
                } else {
                    at.y
                };
                cells.push(at);
            }
        }
        let (Some(&first), Some(&last)) = (cells.first(), cells.last()) else {
            continue;
        };
        let ends = [e.source.as_deref(), e.target.as_deref()];
        for &c in &cells[1..cells.len() - 1] {
            for (id, r) in &blocks {
                let around =
                    !ends.contains(&Some(id.as_str())) && (inside(*r, first) || inside(*r, last));
                if inside(*r, c) && !around {
                    out.push(format!("edge {} through {id} at {c:?}", e.id));
                }
            }
        }
    }
    out
}

// Property tests: any boxes, any needs.

fn extents() -> impl Strategy<Value = Vec<Extent>> {
    prop::collection::vec(
        (0_u32..2000, 1_u32..600, 0_u64..40).prop_map(|(lo, size, need)| {
            // Half pixels, so some boundaries fall within the snap.
            let lo = f64::from(lo) / 2.0;
            Extent::new(lo, lo + f64::from(size) / 2.0, need)
        }),
        1..16,
    )
    .prop_map(|mut extents| {
        // Nest each extent in the smallest one that properly contains it,
        // as a box sits in its container.
        let parents: Vec<Option<usize>> = extents
            .iter()
            .map(|c| {
                (0..extents.len())
                    .filter(|&j| {
                        let p = extents[j];
                        p.lo <= c.lo && c.hi <= p.hi && p.hi - p.lo > c.hi - c.lo
                    })
                    .min_by(|&a, &b| {
                        let size = |k: usize| extents[k].hi - extents[k].lo;
                        size(a).total_cmp(&size(b)).then(a.cmp(&b))
                    })
            })
            .collect();
        for (extent, parent) in extents.iter_mut().zip(parents) {
            extent.parent = parent;
        }
        extents
    })
}

proptest! {
    #[test]
    fn the_fit_keeps_order_alignment_and_containment(
        extents in extents(),
        snap in prop_oneof![Just(0.0), Just(5.0), Just(20.0)],
        compact in any::<bool>(),
    ) {
        let scale = if compact { Scale::OneCellPerBand } else { Scale::PxPerCell(8.0) };
        let fitted = fit(&extents, &[], snap, scale);
        for (i, a) in extents.iter().enumerate() {
            let (a0, a1) = fitted.ranges[i];
            // Every box gets what it needs, and at least one cell.
            prop_assert!(a1 - a0 >= a.need.max(1), "box {i}: {a0}..{a1} for {a:?}");
            prop_assert!(a1 <= fitted.total);
            for (j, b) in extents.iter().enumerate() {
                let (b0, b1) = fitted.ranges[j];
                // Order: a box left of another stays left of it, so no new
                // overlap appears.
                if a.hi <= b.lo {
                    prop_assert!(a1 <= b0, "{i} before {j}: {a0}..{a1} vs {b0}..{b1}");
                }
                // Alignment: a shared boundary stays shared.
                if a.lo == b.lo {
                    prop_assert_eq!(a0, b0);
                }
                if a.hi == b.hi {
                    prop_assert_eq!(a1, b1);
                }
                // Containment.
                if b.lo >= a.lo && b.hi <= a.hi {
                    prop_assert!(a0 <= b0 && b1 <= a1, "{j} in {i}: {b0}..{b1} vs {a0}..{a1}");
                }
            }
            // A child's edge inside its parent's stays inside, however
            // close: it never lands on the parent's border.
            if let Some(p) = a.parent {
                let parent = extents[p];
                let (p0, p1) = fitted.ranges[p];
                if parent.lo < a.lo {
                    prop_assert!(p0 < a0, "{i} in {p}: {a0}..{a1} vs {p0}..{p1}");
                }
                if a.hi < parent.hi {
                    prop_assert!(a1 < p1, "{i} in {p}: {a0}..{a1} vs {p0}..{p1}");
                }
            }
        }
    }

    #[test]
    fn no_route_passes_through_a_box(
        cells in prop::collection::btree_set((0_u32..6, 0_u32..5), 2..14),
        links in prop::collection::vec((0_usize..14, 0_usize..14, any::<bool>()), 1..16),
    ) {
        // Boxes on a coarse grid, some wide enough to touch their neighbour,
        // and edges between them in any direction.
        let cells: Vec<(u32, u32)> = cells.into_iter().collect();
        let mut items: Vec<model::Item> = cells
            .iter()
            .enumerate()
            .map(|(i, &(cx, cy))| {
                let width = if (cx + cy) % 3 == 0 { 120.0 } else { 80.0 };
                boxed(
                    &format!("v{i}"),
                    rect(f64::from(cx) * 120.0, f64::from(cy) * 80.0, width, 40.0),
                    Some("box"),
                )
            })
            .collect();
        for (k, &(a, b, labelled)) in links.iter().enumerate() {
            let (a, b) = (a % cells.len(), b % cells.len());
            let mut e = connect(&format!("e{k}"), &format!("v{a}"), &format!("v{b}"));
            if labelled {
                e.labels.push(edge_label(&format!("e{k}"), "label"));
            }
            items.push(model::Item::Edge(e));
        }
        let model = Model { items, ..Model::default() };
        let (scene, diagnostics) = layout(&model, &LayoutOptions::default(), &Limits::default());
        let unrouted = diagnostics.iter().any(|d| d.code == DiagnosticCode::EdgeUnrouted);
        let found = crossings(&scene);
        prop_assert!(unrouted || found.is_empty(), "{found:?}");
        // Every edge is drawn.
        let edges = scene.items.iter().filter(|i| matches!(i, Item::Edge(_))).count();
        prop_assert_eq!(edges, links.len());
    }

    #[test]
    fn compress_never_cuts_a_label(
        boxes in prop::collection::vec(
            (
                0_u32..800,
                0_u32..400,
                1_u32..300,
                1_u32..200,
                prop::collection::vec("[a-z]{1,12}", 1..6),
                any::<bool>(),
            ),
            1..10,
        ),
    ) {
        let items = boxes
            .iter()
            .enumerate()
            .map(|(i, (x, y, w, h, words, wrap))| {
                let mut item = boxed(
                    &i.to_string(),
                    rect(f64::from(*x), f64::from(*y), f64::from(*w), f64::from(*h)),
                    None,
                );
                if let model::Item::Vertex(v) = &mut item {
                    v.label = Some(label(&words.join(" "), *wrap));
                }
                item
            })
            .collect();
        let model = Model { items, ..Model::default() };
        let (scene, diagnostics) = layout(&model, &LayoutOptions::default(), &Limits::default());
        prop_assert!(diagnostics.is_empty(), "{diagnostics:?}");
        prop_assert_eq!(scene.items.len(), boxes.len());
    }
}
