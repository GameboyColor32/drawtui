//! Snapshot harness over `corpus/`. Each file gets five snapshots: `dump`,
//! the cells as parsed; `model`, the diagram as resolved, with the
//! diagnostics of parse and resolve; and `render_unicode`, `render_ascii`
//! and `render_latin1box`, the text writer's output in each glyph profile.
//! The colours file also gets ANSI snapshots.
//!
//! Review changes with `cargo insta review`, or accept every change with
//! `INSTA_UPDATE=always cargo test`.

use std::fmt::Write as _;

use drawtui_core::{
    ColorDepth, GlyphProfile, Options, RasterOptions, Theme, convert, raster, write_ansi,
    write_text,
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
