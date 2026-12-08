//! Snapshot harness over `corpus/`. Each file gets three snapshots: `dump`,
//! the cells as parsed; `model`, the diagram as resolved, with the
//! diagnostics of parse and resolve; and `render`, what `convert` and
//! `raster` make of it.
//!
//! Review changes with `cargo insta review`, or accept every change with
//! `INSTA_UPDATE=always cargo test`.

use std::fmt::Write as _;

use drawtui_core::{Grid, Options, RasterOptions, convert, raster};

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
fn render() {
    each_corpus_file(|input| insta::assert_snapshot!(render_text(input)));
}

fn render_text(input: &[u8]) -> String {
    let pages = match convert(input, &Options::default()) {
        Ok(pages) => pages,
        Err(err) => return format!("error: {err}\n"),
    };
    let mut out = format!("pages: {}\n", pages.len());
    for page in &pages {
        let grid = raster(&page.scene, &RasterOptions::default());
        writeln!(out, "\n== {} ({}x{})", page.name, grid.width, grid.height).unwrap();
        out.push_str(&grid_text(&grid));
        for diagnostic in &page.scene.diagnostics {
            writeln!(out, "{diagnostic}").unwrap();
        }
    }
    out
}

/// The grid as plain text, one line per row, trailing spaces trimmed. Stands
/// in for the text writer until phase 3 adds it.
fn grid_text(grid: &Grid) -> String {
    let mut out = String::new();
    if grid.width == 0 {
        return out;
    }
    for row in grid.cells.chunks(usize::from(grid.width)) {
        let line: String = row.iter().map(|cell| cell.symbol.as_str()).collect();
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}
