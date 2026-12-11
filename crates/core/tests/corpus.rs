//! Snapshot harness over `corpus/`. Each file gets five snapshots: `dump`,
//! the cells as parsed; `model`, the diagram as resolved, with the
//! diagnostics of parse and resolve; and `render_unicode`, `render_ascii`
//! and `render_latin1box`, the text writer's output in each glyph profile.
//! The colours file also gets ANSI snapshots, every file is checked for
//! lines that pass through boxes, and, with the `serde` feature, every file's
//! pages must come back unchanged from JSON.
//!
//! Review changes with `cargo insta review`, or accept every change with
//! `INSTA_UPDATE=always cargo test`.

use std::fmt::Write as _;

use drawtui_core::{
    ColorDepth, DiagnosticCode, GlyphProfile, Item, Options, Point, RasterOptions, Rect, Theme,
    convert, raster, write_ansi, write_text,
};

/// Calls `check` on every corpus file, with snapshots named after the file.
fn each_corpus_file(check: impl Fn(&[u8])) {
    insta::glob!("../../../corpus", "*.drawio*", |path| {
        let input = std::fs::read(path).expect("corpus file is readable");
        // glob! derives the suffix from the paths it matched, which leaves it
        // empty while the corpus holds one file. Naming it after the file
        // keeps every snapshot's name fixed as the corpus grows.
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .expect("UTF-8 file name");
        insta::with_settings!({ snapshot_suffix => name }, {
            check(&input);
        });
    });
}

/// The phase 4 gate: no line passes through a box or a label's text,
/// except the containers around its own ends, and every edge routes within
/// the router's work cap. A line may pass beside a label's text, as one
/// crossing a swimlane's header beside its title does.
#[test]
fn no_line_crosses_a_box() {
    each_corpus_file(|input| {
        let Ok(pages) = convert(input, &Options::default()) else {
            return;
        };
        for page in &pages {
            let scene = &page.scene;
            for d in &scene.diagnostics {
                assert_ne!(d.code, DiagnosticCode::EdgeUnrouted, "{}: {d}", page.name);
            }
            // What blocks a line: a box, and the cells a label's text is
            // painted in, found by painting the nodes alone. Each block keeps
            // the rectangle that holds it, for the containers around an end.
            let mut nodes = scene.clone();
            nodes.items.retain(|item| matches!(item, Item::Node(_)));
            let painted = raster(&nodes, &RasterOptions::default());
            // `None` for a box, which blocks all of its rectangle.
            let mut blocks: Vec<(&str, Rect, Option<Vec<Point>>)> = Vec::new();
            for (index, item) in nodes.items.iter().enumerate() {
                let Item::Node(node) = item else { continue };
                if node.border.is_some() || node.fill.is_some() {
                    blocks.push((&node.id, node.rect, None));
                }
                if let Some(label) = &node.label {
                    let owner = u32::try_from(index).ok();
                    let text = rect_cells(label.rect)
                        .filter(|p| {
                            painted
                                .get(p.x, p.y)
                                .is_some_and(|c| c.owner == owner && !c.symbol.trim().is_empty())
                        })
                        .collect::<Vec<_>>();
                    // A guard on the check itself: visible text was found.
                    let visible = label
                        .lines
                        .iter()
                        .flatten()
                        .any(|s| !s.text.trim().is_empty());
                    if visible && label.rect.width > 0 && label.rect.height > 0 {
                        assert!(
                            !text.is_empty(),
                            "{}: no text painted for {}",
                            page.name,
                            node.id
                        );
                    }
                    blocks.push((&node.id, label.rect, Some(text)));
                }
            }
            for item in &scene.items {
                let Item::Edge(edge) = item else { continue };
                let cells = path_cells(&edge.path);
                let (Some(&first), Some(&last)) = (cells.first(), cells.last()) else {
                    continue;
                };
                let ends = [edge.source.as_deref(), edge.target.as_deref()];
                for &cell in &cells[1..cells.len().saturating_sub(1)] {
                    for (id, rect, text) in &blocks {
                        let around_an_end = !ends.contains(&Some(*id))
                            && (inside(*rect, first) || inside(*rect, last));
                        let blocked = match text {
                            None => inside(*rect, cell),
                            Some(text) => text.contains(&cell),
                        };
                        assert!(
                            !blocked || around_an_end,
                            "{}: edge {} passes through {id} at {cell:?}",
                            page.name,
                            edge.id
                        );
                    }
                }
            }
        }
    });
}

/// Every cell of `rect`.
fn rect_cells(rect: Rect) -> impl Iterator<Item = Point> {
    (rect.y..rect.y.saturating_add(rect.height)).flat_map(move |y| {
        (rect.x..rect.x.saturating_add(rect.width)).map(move |x| Point::new(x, y))
    })
}

/// The phase 6 gate: every page of every corpus file comes back from JSON
/// unchanged.
#[cfg(feature = "serde")]
#[test]
fn json_round_trips() {
    each_corpus_file(|input| {
        let Ok(pages) = convert(input, &Options::default()) else {
            return;
        };
        let json = serde_json::to_string(&pages).expect("a Scene serializes");
        let back: Vec<drawtui_core::PageScene> =
            serde_json::from_str(&json).expect("the JSON reads back");
        assert_eq!(back, pages);
    });
}

fn inside(rect: Rect, p: Point) -> bool {
    p.x >= rect.x
        && p.y >= rect.y
        && u32::from(p.x) < u32::from(rect.x) + u32::from(rect.width)
        && u32::from(p.y) < u32::from(rect.y) + u32::from(rect.height)
}

/// Every cell of a path given by its corners.
fn path_cells(path: &[Point]) -> Vec<Point> {
    let mut cells: Vec<Point> = Vec::new();
    for &corner in path {
        let Some(&last) = cells.last() else {
            cells.push(corner);
            continue;
        };
        assert!(
            last.x == corner.x || last.y == corner.y,
            "a diagonal step from {last:?} to {corner:?}"
        );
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
    cells
}

#[test]
fn dump() {
    each_corpus_file(|input| {
        let text = match drawtui_core::dump(input, &Options::default()) {
            Ok(text) => text,
            Err(err) => format!("error: {err}\n"),
        };
        insta::assert_snapshot!(text);
    });
}

#[test]
fn model() {
    each_corpus_file(|input| {
        let text = match drawtui_core::dump_model(input, &Options::default()) {
            Ok(text) => text,
            Err(err) => format!("error: {err}\n"),
        };
        insta::assert_snapshot!(text);
    });
}

#[test]
fn render_unicode() {
    each_corpus_file(|input| insta::assert_snapshot!(render_text(input, GlyphProfile::Unicode)));
}

#[test]
fn render_ascii() {
    each_corpus_file(|input| insta::assert_snapshot!(render_text(input, GlyphProfile::Ascii)));
}

#[test]
fn render_latin1box() {
    each_corpus_file(|input| insta::assert_snapshot!(render_text(input, GlyphProfile::Latin1Box)));
}

/// Every page through the text writer, then the page's diagnostics, which
/// the Unicode snapshot alone lists since no profile changes them.
fn render_text(input: &[u8], glyphs: GlyphProfile) -> String {
    let pages = match convert(input, &Options::default()) {
        Ok(pages) => pages,
        Err(err) => return format!("error: {err}\n"),
    };
    let mut out = format!("pages: {}\n", pages.len());
    for page in &pages {
        let grid = raster(&page.scene, &RasterOptions::default().with_glyphs(glyphs));
        writeln!(out, "\n== {} ({}x{})", page.name, grid.width, grid.height).unwrap();
        out.push_str(&write_text(&grid));
        if glyphs == GlyphProfile::Unicode {
            for diagnostic in &page.scene.diagnostics {
                writeln!(out, "{diagnostic}").unwrap();
            }
        }
    }
    out
}

/// The colours file through the ANSI writer, per theme and colour depth,
/// with ESC shown as `\e`.
#[test]
fn ansi_colours() {
    let input = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../corpus/colours.drawio"
    ))
    .expect("corpus file is readable");
    let pages = convert(&input, &Options::default()).expect("decodes");
    let variants = [
        ("dark-truecolor", Theme::Dark, ColorDepth::TrueColor),
        ("light-truecolor", Theme::Light, ColorDepth::TrueColor),
        ("dark-256", Theme::Dark, ColorDepth::Ansi256),
        ("dark-16", Theme::Dark, ColorDepth::Ansi16),
    ];
    for (name, theme, depth) in variants {
        let mut out = String::new();
        for page in &pages {
            let grid = raster(&page.scene, &RasterOptions::default().with_theme(theme));
            writeln!(out, "== {}", page.name).unwrap();
            out.push_str(&write_ansi(&grid, depth).replace('\x1b', "\\e"));
        }
        insta::assert_snapshot!(format!("ansi_colours_{name}"), out);
    }
}
