//! PNG snapshots, to be checked by eye: every corpus page in the Unicode
//! profile on the dark theme, the colours file on the light theme, the
//! connections file in ASCII, and a sheet of every kind of glyph.
//!
//! Each snapshot is a `.snap.png` file beside its `.snap`. Review changes
//! with `cargo insta review`, which names the new images, or accept every
//! change with `INSTA_UPDATE=always cargo test`.

use drawtui_core::{
    Color, GlyphProfile, Grid, Modifiers, Options, RasterOptions, Theme, convert, raster,
};
use drawtui_png::{PngOptions, write_png};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Every page of every corpus file matching `files` that decodes, as PNG
/// images named after `label`, the page and the file.
fn each_corpus_page(label: &str, files: &str, raster_opts: &RasterOptions, opts: &PngOptions) {
    insta::glob!("../../../corpus", files, |path| {
        let input = std::fs::read(path).expect("corpus file is readable");
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .expect("UTF-8 file name");
        let Ok(pages) = convert(&input, &Options::default()) else {
            return;
        };
        insta::with_settings!({ snapshot_suffix => name }, {
            for (i, page) in pages.iter().enumerate() {
                let grid = raster(&page.scene, raster_opts);
                let name = format!("{label}-page-{}.png", i + 1);
                insta::assert_binary_snapshot!(&name, png(&grid, opts));
            }
        });
    });
}

fn png(grid: &Grid, opts: &PngOptions) -> Vec<u8> {
    let mut out = Vec::new();
    write_png(grid, opts, &mut out).expect("writes to a Vec");
    out
}

#[test]
fn corpus_unicode_dark() {
    each_corpus_page(
        "dark",
        "*.drawio*",
        &RasterOptions::default(),
        &PngOptions::default(),
    );
}

#[test]
fn colours_on_the_light_theme() {
    each_corpus_page(
        "light",
        "colours.drawio",
        &RasterOptions::default().with_theme(Theme::Light),
        &PngOptions::for_theme(Theme::Light),
    );
}

#[test]
fn connections_in_ascii() {
    each_corpus_page(
        "ascii",
        "connections.drawio",
        &RasterOptions::default().with_glyphs(GlyphProfile::Ascii),
        &PngOptions::default(),
    );
}

/// One line of the glyph sheet: text, and the style its cells take.
struct Line {
    text: &'static str,
    fg: Color,
    bg: Color,
    modifiers: Modifiers,
}

const fn line(text: &'static str) -> Line {
    Line {
        text,
        fg: Color::Default,
        bg: Color::Default,
        modifiers: Modifiers::NONE,
    }
}

const fn styled(text: &'static str, modifiers: Modifiers) -> Line {
    Line {
        text,
        fg: Color::Default,
        bg: Color::Default,
        modifiers,
    }
}

const fn coloured(text: &'static str, fg: Color, bg: Color) -> Line {
    Line {
        text,
        fg,
        bg,
        modifiers: Modifiers::NONE,
    }
}

/// Lines as a Grid, one grapheme per cell and an empty cell after each wide
/// one, as raster writes them.
fn sheet(lines: &[Line]) -> Grid {
    let width = lines.iter().map(|l| l.text.width()).max().unwrap_or(0);
    let mut grid = Grid::new(
        u16::try_from(width).expect("fits"),
        u16::try_from(lines.len()).expect("fits"),
    );
    for (y, line) in lines.iter().enumerate() {
        let y = u16::try_from(y).expect("fits");
        let mut x = 0;
        for grapheme in line.text.graphemes(true) {
            for i in 0..grapheme.width() {
                let cell = grid.get_mut(x, y).expect("inside the sheet");
                let symbol = if i == 0 { grapheme } else { "" };
                symbol.clone_into(&mut cell.symbol);
                cell.fg = line.fg;
                cell.bg = line.bg;
                cell.modifiers = line.modifiers;
                x += 1;
            }
        }
    }
    grid
}

#[test]
fn glyph_sheet() {
    let red = Color::Rgb(0xe0, 0x40, 0x40);
    let blue = Color::Rgb(0x1d, 0x29, 0x3b);
    let lines = [
        line("Box drawing, each alone, then joined:"),
        line("─ ━ │ ┃ ┄ ┅ ┆ ┇ ┈ ┉ ┊ ┋ ┌ ┍ ┎ ┏ ┐ ┑ ┒ ┓ └ ┕ ┖ ┗ ┘ ┙ ┚ ┛ ├ ┝ ┞ ┟"),
        line("┠ ┡ ┢ ┣ ┤ ┥ ┦ ┧ ┨ ┩ ┪ ┫ ┬ ┭ ┮ ┯ ┰ ┱ ┲ ┳ ┴ ┵ ┶ ┷ ┸ ┹ ┺ ┻ ┼ ┽ ┾ ┿"),
        line("╀ ╁ ╂ ╃ ╄ ╅ ╆ ╇ ╈ ╉ ╊ ╋ ╌ ╍ ╎ ╏ ═ ║ ╒ ╓ ╔ ╕ ╖ ╗ ╘ ╙ ╚ ╛ ╜ ╝ ╞ ╟"),
        line("╠ ╡ ╢ ╣ ╤ ╥ ╦ ╧ ╨ ╩ ╪ ╫ ╬ ╭ ╮ ╯ ╰ ╱ ╲ ╳ ╴ ╵ ╶ ╷ ╸ ╹ ╺ ╻ ╼ ╽ ╾ ╿"),
        line(""),
        line("┌──┬──┐ ┏━━┳━━┓ ╔══╦══╗ ╭──╮ ┌┄┄┐ ┍━━┑ ╓──╖ ╱╲"),
        line("│  │  │ ┃  ┃  ┃ ║  ║  ║ │  │ ┆  ┆ │  │ ║  ║ ╲╱"),
        line("├──┼──┤ ┣━━╋━━┫ ╠══╬══╣ ╰──╯ └┄┄┘ ┝━━┥ ╟──╢ ╳╳"),
        line("└──┴──┘ ┗━━┻━━┛ ╚══╩══╝           ┕━━┙ ╙──╜"),
        line(""),
        line("Arrows: ──▶ ◀── ═► ◄═  ▲ │  ← ↑ → ↓ ↔ ↕"),
        line("                       │ ▼  ▸ ◂ ▴ ▾"),
        line("Shapes: ■ □ ▪ ▫ ● ○ ◦ ◆ ◇  Checks: ✓ ✔ ✗ ✘"),
        line("Blocks: ▀▁▂▃▄▅▆▇█▉▊▋▌▍▎▏▐░▒▓▔▕▖▗▘▙▚▛▜▝▞▟"),
        line("Braille: ⠁⠂⠄⡀⠈⠐⠠⢀ ⣿⠿⡇⢸ ⠀<blank"),
        line(""),
        line("The quick brown fox jumps over the lazy dog. 0123456789"),
        line("!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~"),
        line("Latin-1 and more: é ß ø Ñ Ж λ € … • – — “quoted” ½ ©"),
        line("Combining: e\u{301} a\u{308} n\u{303}  precomposed: é ä ñ"),
        styled("Bold text, and ─┼─ lines unchanged", Modifiers::BOLD),
        styled("Italic text, and ─┼─ lines unchanged", Modifiers::ITALIC),
        styled("Underlined text and spaces", Modifiers::UNDERLINE),
        styled("Struck through", Modifiers::STRIKETHROUGH),
        styled(
            "All four at once",
            Modifiers::BOLD
                .union(Modifiers::ITALIC)
                .union(Modifiers::UNDERLINE)
                .union(Modifiers::STRIKETHROUGH),
        ),
        line("Missing: 漢字 😀 ☕ ★ (hollow boxes)"),
        coloured("Red text on the default background", red, Color::Default),
        coloured("White on a dark blue fill", Color::Rgb(255, 255, 255), blue),
        coloured("Red on white", red, Color::Rgb(255, 255, 255)),
    ];
    let grid = sheet(&lines);
    insta::assert_binary_snapshot!("glyphs-dark.png", png(&grid, &PngOptions::default()));
    insta::assert_binary_snapshot!(
        "glyphs-light.png",
        png(&grid, &PngOptions::for_theme(Theme::Light))
    );
}
