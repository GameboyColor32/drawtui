//! Layout tests: the architecture's examples, the compact retries, and
//! property tests of the fit.

use proptest::prelude::*;

use super::fit::{Extent, Scale, fit};
use super::layout;
use crate::resolve::model::{
    self, Align, Line, Model, Paint, PxRect, SpanStyle, TextLine, TextSpan, Vertex, VertexKind,
    VerticalAlign,
};
use crate::{
    DiagnosticCode, Fit, GlyphProfile, LayoutOptions, Limits, RasterOptions, raster, write_text,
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

// Property tests: any boxes, any needs.

fn extents() -> impl Strategy<Value = Vec<Extent>> {
    prop::collection::vec(
        (0_u32..2000, 1_u32..600, 0_u64..40).prop_map(|(lo, size, need)| {
            // Half pixels, so some boundaries fall within the snap.
            let lo = f64::from(lo) / 2.0;
            Extent {
                lo,
                hi: lo + f64::from(size) / 2.0,
                need,
            }
        }),
        1..16,
    )
}

proptest! {
    #[test]
    fn the_fit_keeps_order_alignment_and_containment(
        extents in extents(),
        snap in prop_oneof![Just(0.0), Just(5.0), Just(20.0)],
        compact in any::<bool>(),
    ) {
        let scale = if compact { Scale::OneCellPerBand } else { Scale::PxPerCell(8.0) };
        let fitted = fit(&extents, snap, scale);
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
        }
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
