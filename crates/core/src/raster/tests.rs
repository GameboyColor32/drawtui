//! Raster tests: glyphs, junctions, labels and colours.

use super::*;
use crate::{Edge, Node, Point, Span, TextStyle, write_text};

fn node(rect: Rect, kind: NodeKind) -> Node {
    Node {
        id: "n".into(),
        kind,
        rect,
        border: Some(Stroke::default()),
        fill: None,
        label: None,
        source_shape: "rect".into(),
        link: None,
        properties: Vec::new(),
    }
}

fn scene(width: u16, height: u16, nodes: Vec<Node>) -> Scene {
    Scene {
        schema: Scene::SCHEMA,
        size: crate::Size::new(width, height),
        background: Color::Default,
        items: nodes.into_iter().map(Item::Node).collect(),
        diagnostics: Vec::new(),
    }
}

fn text_label(rect: Rect, lines: &[&str], align: Align) -> Label {
    Label {
        rect,
        lines: lines
            .iter()
            .map(|line| {
                vec![Span {
                    text: (*line).to_owned(),
                    style: TextStyle::default(),
                    kind: SpanKind::Text,
                }]
            })
            .collect(),
        align,
    }
}

fn draw(scene: &Scene, glyphs: GlyphProfile) -> String {
    write_text(&raster(
        scene,
        &RasterOptions::default().with_glyphs(glyphs),
    ))
}

#[test]
fn boxes_in_each_profile() {
    let mut rounded = node(Rect::new(6, 0, 4, 3), NodeKind::Rounded);
    rounded.border = Some(Stroke {
        dashed: true,
        ..Stroke::default()
    });
    let s = scene(
        10,
        3,
        vec![node(Rect::new(0, 0, 5, 3), NodeKind::Rect), rounded],
    );
    assert_eq!(
        draw(&s, GlyphProfile::Unicode),
        "┌───┐ ╭┄┄╮\n│   │ ┆  ┆\n└───┘ ╰┄┄╯\n"
    );
    assert_eq!(
        draw(&s, GlyphProfile::Ascii),
        "+---+ + -+\n|   | :  :\n+---+ + -+\n"
    );
    assert_eq!(
        draw(&s, GlyphProfile::Latin1Box),
        draw(&s, GlyphProfile::Unicode)
    );
}

#[test]
fn heavy_lines_and_shared_borders_join() {
    let mut heavy = node(Rect::new(0, 0, 3, 3), NodeKind::Rect);
    heavy.border = Some(Stroke {
        weight: Weight::Heavy,
        ..Stroke::default()
    });
    // Two boxes sharing a column, and one overlapping both.
    let s = scene(
        7,
        3,
        vec![
            heavy,
            node(Rect::new(2, 0, 3, 3), NodeKind::Rect),
            node(Rect::new(4, 1, 3, 2), NodeKind::Rounded),
        ],
    );
    assert_eq!(draw(&s, GlyphProfile::Unicode), "┏━┳─┐\n┃ ┃ ├─╮\n┗━┻─┴─╯\n");
}

#[test]
fn swimlane_headers_join_the_lane() {
    let lane = node(
        Rect::new(0, 0, 5, 4),
        NodeKind::Swimlane {
            header: Rect::new(0, 0, 5, 2),
        },
    );
    let pool = node(
        Rect::new(6, 0, 5, 4),
        NodeKind::Swimlane {
            header: Rect::new(6, 0, 2, 4),
        },
    );
    let folded = node(
        Rect::new(12, 0, 3, 2),
        NodeKind::Swimlane {
            header: Rect::new(12, 0, 3, 2),
        },
    );
    let s = scene(15, 4, vec![lane, pool, folded]);
    assert_eq!(
        draw(&s, GlyphProfile::Unicode),
        "┌───┐ ┌┬──┐ ┌─┐\n├───┤ ││  │ └─┘\n│   │ ││  │\n└───┘ └┴──┘\n"
    );
}

#[test]
fn degenerate_rectangles() {
    let s = scene(
        5,
        3,
        vec![
            node(Rect::new(0, 0, 1, 3), NodeKind::Rect),
            node(Rect::new(2, 0, 3, 1), NodeKind::Rect),
            node(Rect::new(2, 2, 1, 1), NodeKind::Rect),
            node(Rect::new(4, 2, 0, 0), NodeKind::Rect),
            // Partly outside the grid.
            node(Rect::new(3, 1, 9, 9), NodeKind::Rect),
        ],
    );
    assert_eq!(draw(&s, GlyphProfile::Unicode), "│ ───\n│  ┌─\n│  │\n");
}

#[test]
fn labels_align_and_cut_with_the_profile_marker() {
    let mut n = node(Rect::new(0, 0, 8, 5), NodeKind::Rect);
    n.label = Some(text_label(
        Rect::new(1, 1, 6, 3),
        &["left", "far too long", "日本語日本"],
        Align::Left,
    ));
    let mut right = node(Rect::new(8, 0, 6, 4), NodeKind::Text);
    right.border = None;
    right.label = Some(text_label(
        Rect::new(8, 0, 6, 2),
        &["a", "b", "c"],
        Align::Right,
    ));
    let s = scene(14, 5, vec![n, right]);
    assert_eq!(
        draw(&s, GlyphProfile::Unicode),
        "┌──────┐     a\n│left  │    b…\n│far t…│\n│日本… │\n└──────┘\n"
    );
    assert_eq!(
        draw(&s, GlyphProfile::Ascii),
        "+------+     a\n|left  |  b...\n|far...|\n|日... |\n+------+\n"
    );
}

#[test]
fn a_wide_grapheme_takes_two_cells() {
    let mut n = node(Rect::new(0, 0, 4, 1), NodeKind::Text);
    n.border = None;
    n.label = Some(text_label(Rect::new(0, 0, 4, 1), &["a日b"], Align::Left));
    let grid = raster(&scene(4, 1, vec![n]), &RasterOptions::default());
    let symbols: Vec<&str> = grid.cells.iter().map(|c| c.symbol.as_str()).collect();
    assert_eq!(symbols, ["a", "日", "", "b"]);
}

#[test]
fn rules_and_separators_use_the_profile() {
    let mut n = node(Rect::new(0, 0, 5, 2), NodeKind::Text);
    n.border = None;
    let plain = |text: &str| Span {
        text: text.into(),
        style: TextStyle::default(),
        kind: SpanKind::Text,
    };
    n.label = Some(Label {
        rect: Rect::new(0, 0, 5, 2),
        lines: vec![
            vec![
                plain("a "),
                Span {
                    text: "|".into(),
                    style: TextStyle::default(),
                    kind: SpanKind::Separator,
                },
                plain(" b"),
            ],
            vec![Span {
                text: String::new(),
                style: TextStyle::default(),
                kind: SpanKind::Rule,
            }],
        ],
        align: Align::Left,
    });
    let s = scene(5, 2, vec![n]);
    assert_eq!(draw(&s, GlyphProfile::Unicode), "a │ b\n─────\n");
    assert_eq!(draw(&s, GlyphProfile::Ascii), "a | b\n-----\n");
}

#[test]
fn colours_follow_the_theme_and_contrast() {
    let adaptive = Color::Adaptive {
        light: (0xda, 0xe8, 0xfc),
        dark: (0x1d, 0x29, 0x3b),
    };
    let mut n = node(Rect::new(0, 0, 3, 3), NodeKind::Rect);
    n.fill = Some(adaptive);
    n.label = Some(text_label(Rect::new(1, 1, 1, 1), &["x"], Align::Left));
    let mut s = scene(4, 3, vec![n]);
    s.background = Color::Adaptive {
        light: (255, 255, 255),
        dark: (18, 18, 18),
    };
    let dark = raster(&s, &RasterOptions::default());
    let light = raster(&s, &RasterOptions::default().with_theme(Theme::Light));
    let x = |grid: &Grid| grid.get(1, 1).cloned().unwrap();
    assert_eq!(x(&dark).bg, Color::Rgb(0x1d, 0x29, 0x3b));
    assert_eq!(x(&dark).fg, Color::Rgb(255, 255, 255));
    assert_eq!(x(&light).bg, Color::Rgb(0xda, 0xe8, 0xfc));
    assert_eq!(x(&light).fg, Color::Rgb(0, 0, 0));
    // The page background, outside the node.
    assert_eq!(dark.get(3, 0).unwrap().bg, Color::Rgb(18, 18, 18));
    assert_eq!(light.get(3, 0).unwrap().bg, Color::Rgb(255, 255, 255));
    // A blank cell keeps the default foreground.
    assert_eq!(dark.get(3, 0).unwrap().fg, Color::Default);
    assert!(dark.cells.iter().chain(&light.cells).all(
        |c| !matches!(c.fg, Color::Adaptive { .. }) && !matches!(c.bg, Color::Adaptive { .. })
    ));
}

#[test]
fn cells_know_which_item_painted_them() {
    let mut filled = node(Rect::new(0, 0, 3, 3), NodeKind::Rect);
    filled.fill = Some(Color::Rgb(1, 2, 3));
    let open = node(Rect::new(3, 0, 3, 3), NodeKind::Rect);
    let grid = raster(&scene(6, 3, vec![filled, open]), &RasterOptions::default());
    let owners: Vec<Option<u32>> = (0..6).map(|x| grid.get(x, 1).unwrap().owner).collect();
    assert_eq!(owners, [Some(0), Some(0), Some(0), Some(1), None, Some(1)]);
}

#[test]
fn ascii_dashes_alternate() {
    let mut n = node(Rect::new(0, 0, 6, 2), NodeKind::Rect);
    n.border = Some(Stroke {
        dashed: true,
        ..Stroke::default()
    });
    assert_eq!(
        draw(&scene(6, 2, vec![n]), GlyphProfile::Ascii),
        "+ - -+\n+ - -+\n"
    );
}

fn edge(path: &[(u16, u16)], source: Option<&str>, target: Option<&str>) -> Edge {
    Edge {
        id: "e".into(),
        source: source.map(Into::into),
        target: target.map(Into::into),
        path: path.iter().map(|&(x, y)| Point::new(x, y)).collect(),
        stroke: Some(Stroke::default()),
        start: Marker::None,
        end: Marker::Arrow,
        labels: Vec::new(),
    }
}

fn with_edges(width: u16, height: u16, nodes: Vec<Node>, edges: Vec<Edge>) -> Scene {
    let mut s = scene(width, height, nodes);
    s.items.extend(edges.into_iter().map(Item::Edge));
    s
}

#[test]
fn edges_join_borders_and_stop_short_for_arrowheads() {
    // From the right side of one box to the left side of another, then a
    // loose edge with an arrowhead at each end.
    let mut loose = edge(&[(0, 4), (6, 4)], None, None);
    loose.start = Marker::Arrow;
    let s = with_edges(
        10,
        5,
        vec![
            node(Rect::new(0, 0, 3, 3), NodeKind::Rect),
            node(Rect::new(7, 0, 3, 3), NodeKind::Rect),
        ],
        vec![edge(&[(2, 1), (7, 1)], Some("a"), Some("b")), loose],
    );
    assert_eq!(
        draw(&s, GlyphProfile::Unicode),
        "┌─┐    ┌─┐\n│ ├───▶│ │\n└─┘    └─┘\n\n◀─────▶\n"
    );
    assert_eq!(
        draw(&s, GlyphProfile::Ascii),
        "+-+    +-+\n| +--->| |\n+-+    +-+\n\n<----->\n"
    );
    assert_eq!(
        draw(&s, GlyphProfile::Latin1Box),
        "┌─┐    ┌─┐\n│ ├───>│ │\n└─┘    └─┘\n\n<─────>\n"
    );
}

#[test]
fn edge_corners_and_vertical_arrowheads() {
    let mut up = edge(&[(4, 4), (4, 0)], None, None);
    up.end = Marker::Arrow;
    let mut dashed = edge(&[(0, 0), (0, 2), (2, 2), (2, 4)], None, None);
    dashed.stroke = Some(Stroke {
        dashed: true,
        ..Stroke::default()
    });
    let s = with_edges(5, 5, Vec::new(), vec![up, dashed]);
    assert_eq!(
        draw(&s, GlyphProfile::Unicode),
        "┆   ▲\n┆   │\n└┄┐ │\n  ┆ │\n  ▼ │\n"
    );
}

#[test]
fn a_hidden_line_still_shows_its_labels() {
    let mut e = edge(&[(0, 0), (6, 0)], None, None);
    e.stroke = None;
    e.labels
        .push(text_label(Rect::new(2, 0, 3, 1), &["mid"], Align::Center));
    let s = with_edges(7, 1, Vec::new(), vec![e]);
    assert_eq!(draw(&s, GlyphProfile::Unicode), "  mid\n");
}

#[test]
fn edge_labels_cover_their_line_and_record_the_edge() {
    let mut e = edge(&[(0, 0), (6, 0)], None, None);
    e.end = Marker::None;
    e.labels
        .push(text_label(Rect::new(2, 0, 3, 1), &["mid"], Align::Center));
    let grid = raster(
        &with_edges(7, 1, Vec::new(), vec![e]),
        &RasterOptions::default(),
    );
    assert_eq!(write_text(&grid), "──mid──\n");
    assert!(grid.cells.iter().all(|c| c.owner == Some(0)));
}

#[test]
fn painted_bounds_cover_exactly_the_painted_text() {
    // The router blocks these bounds, so lines keep off a label's text: they
    // must hold every cell paint_label paints in every profile, and for
    // lines that fit, reach no further left or right than the text does.
    let cases: [(&[&str], Align, bool); 6] = [
        (&["Title"], Align::Left, false),
        (&["Title"], Align::Center, false),
        (&["Title"], Align::Right, false),
        (&["ab", "abcdef"], Align::Center, false),
        (&["a line too long to fit", "x"], Align::Right, true),
        (&["one", "two", "three"], Align::Center, true),
    ];
    for (lines, align, cut) in cases {
        let label = text_label(Rect::new(1, 1, 12, 2), lines, align);
        let bounds = crate::layout::text::painted_bounds(&label).expect("text to paint");
        for glyphs in [GlyphProfile::Unicode, GlyphProfile::Ascii] {
            let mut n = node(Rect::new(0, 0, 14, 4), NodeKind::Text);
            n.border = None;
            n.label = Some(label.clone());
            let opts = RasterOptions::default().with_glyphs(glyphs);
            let grid = raster(&scene(14, 4, vec![n]), &opts);
            let painted: Vec<(u16, u16)> = (0..4)
                .flat_map(|y| (0..14).map(move |x| (x, y)))
                .filter(|&(x, y)| grid.get(x, y).is_some_and(|c| !c.symbol.trim().is_empty()))
                .collect();
            let inside = |&(x, y): &(u16, u16)| {
                (bounds.x..bounds.x + bounds.width).contains(&x)
                    && (bounds.y..bounds.y + bounds.height).contains(&y)
            };
            let case = format!("{lines:?} {align:?} {glyphs:?}");
            assert!(
                painted.iter().all(inside),
                "{case}: {painted:?} vs {bounds:?}"
            );
            if !cut {
                let columns: std::collections::BTreeSet<u16> =
                    painted.iter().map(|c| c.0).collect();
                assert_eq!(columns.first(), Some(&bounds.x), "{case}");
                assert_eq!(
                    columns.last(),
                    Some(&(bounds.x + bounds.width - 1)),
                    "{case}"
                );
            }
        }
    }
}
