//! The `drawtui` command: prints a draw.io diagram in the terminal, or opens
//! it in a scrolling viewer.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use drawtui_core::{
    ColorDepth, Diagnostic, Fit, GlyphProfile, Grid, LayoutOptions, Limits, Options, PageScene,
    RasterOptions, Severity, Theme, convert, raster, write_ansi, write_text,
};
use drawtui_png::{PngOptions, write_png};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

mod view;

/// Render draw.io diagrams in the terminal. Not made or endorsed by draw.io Ltd.
///
/// Exit status: 0 on success, 1 when a file cannot be read or decoded, 2 on a
/// usage error.
#[derive(Parser)]
#[command(
    version,
    about,
    arg_required_else_help = true,
    args_conflicts_with_subcommands = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// The diagram to print: a .drawio or .drawio.svg file, or - for stdin.
    file: Option<PathBuf>,
    /// The page to print, from 1, or `all` for every page, each under a title
    /// line.
    #[arg(long, value_name = "N|all", default_value = "1", value_parser = parse_page)]
    page: PageChoice,
    #[command(flatten)]
    render: RenderArgs,
    /// The output format.
    #[arg(long, value_enum, default_value_t = FormatChoice::Ansi)]
    format: FormatChoice,
    /// List every diagnostic on stderr, not just their count.
    #[arg(long)]
    diagnostics: bool,
}

/// How a diagram is drawn, for printing and for the viewer.
#[derive(Args)]
struct RenderArgs {
    /// Fit within this many columns: empty space shrinks first, then labels
    /// narrow, then labels are cut.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u16).range(1..))]
    max_width: Option<u16>,
    /// How the drawing is fitted to the character grid.
    #[arg(long, value_enum, default_value_t = FitChoice::Compress)]
    fit: FitChoice,
    /// The characters lines are drawn with.
    #[arg(long, value_enum, default_value_t = GlyphChoice::Unicode)]
    glyphs: GlyphChoice,
    /// Whether the terminal's background is dark or light.
    #[arg(long, value_enum, default_value_t = ThemeChoice::Dark)]
    theme: ThemeChoice,
    /// When to colour the output. `auto` colours a terminal unless NO_COLOR
    /// is set, and detects the colour depth from COLORTERM and TERM.
    #[arg(long, value_enum, default_value_t = ColorChoice::Auto)]
    color: ColorChoice,
}

impl RenderArgs {
    fn options(&self) -> Options {
        let mut layout = LayoutOptions::default().with_max_width(self.max_width);
        if let FitChoice::Scale = self.fit {
            layout = layout.with_fit(Fit::Scale { px_per_col: 8.0 });
        }
        Options::default().with_layout(layout)
    }

    fn raster_options(&self) -> RasterOptions {
        RasterOptions::default()
            .with_glyphs(match self.glyphs {
                GlyphChoice::Ascii => GlyphProfile::Ascii,
                GlyphChoice::Unicode => GlyphProfile::Unicode,
                GlyphChoice::Latin1box => GlyphProfile::Latin1Box,
            })
            .with_theme(match self.theme {
                ThemeChoice::Dark => Theme::Dark,
                ThemeChoice::Light => Theme::Light,
            })
    }
}

#[derive(Subcommand)]
enum Command {
    /// List each page's cells as parsed, with diagnostics.
    Dump {
        /// List the resolved diagram instead: absolute geometry, shapes,
        /// colours, styled labels and edge ends.
        #[arg(long)]
        model: bool,
        /// A .drawio or .drawio.svg file, or - for stdin.
        file: PathBuf,
    },
    /// Open a diagram in a full-screen viewer that scrolls on both axes.
    ///
    /// Arrows, PgUp and PgDn, the mouse wheel or a drag scroll; Tab and
    /// Shift+Tab switch pages; the bottom line names the element under the
    /// mouse; ? lists every key; q quits.
    View {
        /// The diagram to view: a .drawio or .drawio.svg file, or - for
        /// stdin.
        file: PathBuf,
        /// The page to open first, from 1.
        #[arg(long, value_name = "N", default_value = "1", value_parser = parse_page_number)]
        page: usize,
        #[command(flatten)]
        render: RenderArgs,
        /// List every diagnostic on stderr when the viewer closes, not just
        /// their count.
        #[arg(long)]
        diagnostics: bool,
    },
}

#[derive(Clone, Copy)]
enum PageChoice {
    All,
    /// From 1.
    One(usize),
}

fn parse_page(value: &str) -> Result<PageChoice, String> {
    if value == "all" {
        return Ok(PageChoice::All);
    }
    parse_page_number(value)
        .map(PageChoice::One)
        .map_err(|_| "expected a page number from 1, or `all`".to_owned())
}

fn parse_page_number(value: &str) -> Result<usize, String> {
    match value.parse::<usize>() {
        Ok(n) if n >= 1 => Ok(n),
        _ => Err("expected a page number from 1".to_owned()),
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum FitChoice {
    /// Only the columns and rows that need room for text grow.
    Compress,
    /// One uniform scale, 8 pixels per column; labels are cut to fit.
    Scale,
}

#[derive(Clone, Copy, ValueEnum)]
enum GlyphChoice {
    Ascii,
    Unicode,
    /// Box drawing with ASCII arrowheads and `...`, for fonts with only
    /// Latin-1 and box drawing.
    Latin1box,
}

#[derive(Clone, Copy, ValueEnum)]
enum ThemeChoice {
    Dark,
    Light,
}

#[derive(Clone, Copy, ValueEnum)]
enum ColorChoice {
    Auto,
    Always,
    Never,
}

#[derive(Clone, Copy, ValueEnum)]
enum FormatChoice {
    /// Text with ANSI colours, as `--color` allows.
    Ansi,
    /// Plain text, no escape sequences.
    Text,
    /// The chosen pages as a JSON array, each a name and its Scene: the
    /// layout, before glyphs, theme and colour apply.
    Json,
    /// A PNG image, in full colour on the theme's background, for a file or
    /// a pipe rather than a terminal. With `--page all`, the pages one under
    /// another, each under its name.
    Png,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match (&cli.command, &cli.file) {
        (Some(Command::Dump { model, file }), _) => dump(file, *model),
        (
            Some(Command::View {
                file,
                page,
                render,
                diagnostics,
            }),
            _,
        ) => view(file, *page, render, *diagnostics),
        (None, Some(file)) => print(&cli, file),
        // arg_required_else_help prints the help before this is reached.
        (None, None) => ExitCode::from(2),
    }
}

fn print(cli: &Cli, path: &Path) -> ExitCode {
    let Some(pages) = load(path, &cli.render.options()) else {
        return ExitCode::FAILURE;
    };
    let chosen: &[PageScene] = match cli.page {
        PageChoice::All => &pages,
        PageChoice::One(n) => match pick_page(path, &pages, n) {
            Some(page) => std::slice::from_ref(page),
            None => return ExitCode::from(2),
        },
    };
    let out = match cli.format {
        FormatChoice::Json => json(chosen).into_bytes(),
        FormatChoice::Text => drawing(chosen, cli, None).into_bytes(),
        FormatChoice::Ansi => {
            let depth = color_depth(cli.render.color, io::stdout().is_terminal(), &|name| {
                std::env::var_os(name)
            });
            drawing(chosen, cli, depth).into_bytes()
        }
        FormatChoice::Png => {
            if io::stdout().is_terminal() {
                eprintln!(
                    "drawtui: --format png writes an image, which a terminal cannot show; redirect it to a file, as in drawtui {} --format png > diagram.png",
                    path.display()
                );
                return ExitCode::from(2);
            }
            match image(path, chosen, cli) {
                Some(png) => png,
                None => return ExitCode::from(2),
            }
        }
    };
    // A closed pipe, as with `| head`, is not an error worth reporting.
    let _ = io::stdout().lock().write_all(&out);
    report(chosen, cli.diagnostics);
    ExitCode::SUCCESS
}

/// The pages drawn as text, with ANSI colours at `depth` if given, each under
/// a title line with `--page all`.
fn drawing(pages: &[PageScene], cli: &Cli, depth: Option<ColorDepth>) -> String {
    let raster_opts = cli.render.raster_options();
    let mut out = String::new();
    for (i, page) in pages.iter().enumerate() {
        if let PageChoice::All = cli.page {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(&format!("== {} ==\n", page.name));
        }
        let grid = raster(&page.scene, &raster_opts);
        out.push_str(&match depth {
            Some(depth) => write_ansi(&grid, depth),
            None => write_text(&grid),
        });
    }
    out
}

/// The pages as one PNG image, on the theme's background: the chosen page,
/// or with `--page all` every page under its title line, as the text shows
/// them. `None` after saying on stderr that the pages together are too big.
fn image(path: &Path, pages: &[PageScene], cli: &Cli) -> Option<Vec<u8>> {
    let raster_opts = cli.render.raster_options();
    let mut grids = pages.iter().map(|page| raster(&page.scene, &raster_opts));
    let grid = match cli.page {
        PageChoice::All => {
            let max_cells = cli.render.options().limits.max_output_cells;
            let stacked = stack(pages, grids, max_cells);
            if stacked.is_none() {
                eprintln!(
                    "drawtui: {} is too big for one image with every page; pick one with --page N",
                    path.display()
                );
            }
            stacked?
        }
        PageChoice::One(_) => grids.next().unwrap_or_else(|| Grid::new(0, 0)),
    };
    let mut out = Vec::new();
    // Writing to a Vec fails only on a cell size out of range, and the
    // default one is in range.
    write_png(&grid, &PngOptions::for_theme(raster_opts.theme), &mut out)
        .expect("the default cell size is valid");
    Some(out)
}

/// Pages one under another, each under a `== name ==` title line and after a
/// blank line, as `--page all` prints them as text. `None` if the result
/// would have more than `max_cells` cells or rows than a Grid holds.
fn stack(pages: &[PageScene], grids: impl Iterator<Item = Grid>, max_cells: u64) -> Option<Grid> {
    let grids: Vec<Grid> = grids.collect();
    // Each title's graphemes, with the cells each takes; control characters
    // and zero-width graphemes take none.
    let titles: Vec<String> = pages.iter().map(|p| format!("== {} ==", p.name)).collect();
    let titles: Vec<Vec<(&str, usize)>> = titles
        .iter()
        .map(|title| {
            title
                .graphemes(true)
                .filter(|g| !g.chars().any(char::is_control))
                .map(|g| (g, g.width()))
                .filter(|&(_, width)| width > 0)
                .collect()
        })
        .collect();
    let title_width = |title: &[(&str, usize)]| title.iter().map(|&(_, w)| w).sum::<usize>();
    let width = grids
        .iter()
        .map(|g| usize::from(g.width))
        .chain(titles.iter().map(|t| title_width(t)))
        .max()
        .unwrap_or(0);
    let height = grids
        .iter()
        .map(|g| usize::from(g.height) + 2)
        .sum::<usize>();
    // No blank line before the first page.
    let height = height.saturating_sub(1);
    let cells = u64::try_from(width.saturating_mul(height)).unwrap_or(u64::MAX);
    if cells > max_cells {
        return None;
    }
    let mut stacked = Grid::new(u16::try_from(width).ok()?, u16::try_from(height).ok()?);
    let mut top = 0_u16;
    for (grid, title) in grids.iter().zip(&titles) {
        let mut x = 0_u16;
        for &(grapheme, cells) in title {
            for i in 0..cells {
                if let Some(cell) = stacked.get_mut(x, top) {
                    (if i == 0 { grapheme } else { "" }).clone_into(&mut cell.symbol);
                }
                x = x.saturating_add(1);
            }
        }
        for y in 0..grid.height {
            for x in 0..grid.width {
                if let (Some(from), Some(to)) = (grid.get(x, y), stacked.get_mut(x, top + 1 + y)) {
                    to.clone_from(from);
                }
            }
        }
        top = top.saturating_add(grid.height).saturating_add(2);
    }
    Some(stacked)
}

/// The pages as a JSON array, always, so one page and `--page all` read the
/// same way.
fn json(pages: &[PageScene]) -> String {
    // Every key is a string and every number fits, so this cannot fail.
    let mut out = serde_json::to_string_pretty(pages).expect("a Scene always serializes");
    out.push('\n');
    out
}

/// Page `n`, from 1, or `None` after saying on stderr that there is no such
/// page.
fn pick_page<'a>(path: &Path, pages: &'a [PageScene], n: usize) -> Option<&'a PageScene> {
    let page = n.checked_sub(1).and_then(|i| pages.get(i));
    if page.is_none() {
        eprintln!(
            "drawtui: {} has {} page{}; there is no page {n}",
            path.display(),
            pages.len(),
            if pages.len() == 1 { "" } else { "s" }
        );
    }
    page
}

fn view(path: &Path, page: usize, render: &RenderArgs, diagnostics: bool) -> ExitCode {
    let Some(pages) = load(path, &render.options()) else {
        return ExitCode::FAILURE;
    };
    if pick_page(path, &pages, page).is_none() {
        return ExitCode::from(2);
    }
    if !io::stdout().is_terminal() {
        eprintln!(
            "drawtui: view needs a terminal; to write the diagram to a file or a pipe, run drawtui {}",
            path.display()
        );
        return ExitCode::from(2);
    }
    // The viewer draws on a terminal, so `auto` detects as it would for one;
    // `never` keeps bold and the other styles, as NO_COLOR does.
    let depth =
        color_depth(render.color, true, &|name| std::env::var_os(name)).unwrap_or(ColorDepth::None);
    let mut viewer = view::Viewer::new(pages, &render.raster_options(), depth, page - 1);
    if let Err(err) = view::run(&mut viewer) {
        eprintln!("drawtui: terminal error: {err}");
        return ExitCode::FAILURE;
    }
    report(viewer.pages(), diagnostics);
    ExitCode::SUCCESS
}

/// The colour depth for the ANSI writer, or `None` for plain text.
fn color_depth(
    choice: ColorChoice,
    terminal: bool,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Option<ColorDepth> {
    let set = |name: &str| env(name).filter(|value| !value.is_empty());
    let term = set("TERM").map(|t| t.to_string_lossy().into_owned());
    match choice {
        ColorChoice::Never => None,
        ColorChoice::Auto if !terminal || term.as_deref() == Some("dumb") => None,
        ColorChoice::Auto if set("NO_COLOR").is_some() => Some(ColorDepth::None),
        ColorChoice::Auto | ColorChoice::Always => {
            let colorterm = set("COLORTERM").map(|c| c.to_string_lossy().to_lowercase());
            Some(match (colorterm.as_deref(), term.as_deref()) {
                (Some("truecolor" | "24bit"), _) => ColorDepth::TrueColor,
                (_, Some(term)) if term.contains("256color") => ColorDepth::Ansi256,
                _ => ColorDepth::Ansi16,
            })
        }
    }
}

/// Lists the diagnostics on stderr, or counts them in one line.
fn report(pages: &[PageScene], list: bool) {
    let several = pages.len() > 1;
    let all = pages
        .iter()
        .flat_map(|page| page.scene.diagnostics.iter().map(move |d| (&page.name, d)));
    if list {
        let mut err = io::stderr().lock();
        for (name, diagnostic) in all {
            let _ = if several {
                writeln!(err, "{name}: {diagnostic}")
            } else {
                writeln!(err, "{diagnostic}")
            };
        }
        return;
    }
    let diagnostics: Vec<&Diagnostic> = all.map(|(_, d)| d).collect();
    let errors = diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .count();
    let warnings = diagnostics.len() - errors;
    let counts: Vec<String> = [(warnings, "warning"), (errors, "error")]
        .into_iter()
        .filter(|&(n, _)| n > 0)
        .map(|(n, word)| format!("{n} {word}{}", if n == 1 { "" } else { "s" }))
        .collect();
    if !counts.is_empty() {
        eprintln!(
            "drawtui: {}; --diagnostics lists them",
            counts.join(" and ")
        );
    }
}

/// Reads and converts a file, reporting failures on stderr.
fn load(path: &Path, opts: &Options) -> Option<Vec<PageScene>> {
    let input = match read_input(path, &opts.limits) {
        Ok(input) => input,
        Err(err) => {
            eprintln!("drawtui: cannot read {}: {err}", path.display());
            return None;
        }
    };
    match convert(&input, opts) {
        Ok(pages) => Some(pages),
        Err(err) => {
            eprintln!("drawtui: {}: {err}", path.display());
            None
        }
    }
}

fn dump(path: &Path, model: bool) -> ExitCode {
    let opts = Options::default();
    let input = match read_input(path, &opts.limits) {
        Ok(input) => input,
        Err(err) => {
            eprintln!("drawtui: cannot read {}: {err}", path.display());
            return ExitCode::FAILURE;
        }
    };
    let listing = if model {
        drawtui_core::dump_model(&input, &opts)
    } else {
        drawtui_core::dump(&input, &opts)
    };
    match listing {
        Ok(text) => {
            // A closed pipe, as with `| head`, is not an error worth reporting.
            let _ = io::stdout().lock().write_all(text.as_bytes());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("drawtui: {}: {err}", path.display());
            ExitCode::FAILURE
        }
    }
}

/// Reads at most one byte past the input limit, so a huge file is refused by
/// the decoder without being loaded whole.
fn read_input(path: &Path, limits: &Limits) -> io::Result<Vec<u8>> {
    let reader: Box<dyn Read> = if path.as_os_str() == "-" {
        Box::new(io::stdin().lock())
    } else {
        Box::new(File::open(path)?)
    };
    let mut input = Vec::new();
    reader
        .take(limits.max_input_bytes.saturating_add(1))
        .read_to_end(&mut input)?;
    Ok(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_lays_pages_out_as_the_text_does() {
        let input = r#"<mxfile>
          <diagram name="One"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
            <mxCell id="2" value="A long label" vertex="1" parent="1">
              <mxGeometry width="160" height="40" as="geometry"/></mxCell>
          </root></mxGraphModel></diagram>
          <diagram name="漢字 two"/>
        </mxfile>"#;
        let pages = convert(input.as_bytes(), &Options::default()).expect("decodes");
        let opts = RasterOptions::default();
        let grids = || pages.iter().map(|page| raster(&page.scene, &opts));
        let stacked = stack(&pages, grids(), u64::MAX).expect("fits");
        let expected: Vec<String> = pages
            .iter()
            .zip(grids())
            .map(|(page, grid)| format!("== {} ==\n{}", page.name, write_text(&grid)))
            .collect();
        assert_eq!(write_text(&stacked), expected.join("\n"));
        // The second title, under the first page and a blank line, takes
        // two cells for each wide character.
        let row = grids().next().expect("a first page").height + 2;
        let symbols: Vec<&str> = (2..6)
            .filter_map(|x| stacked.get(x, row))
            .map(|c| c.symbol.as_str())
            .collect();
        assert_eq!(symbols, [" ", "漢", "", "字"]);

        let cells = u64::from(stacked.width) * u64::from(stacked.height);
        assert!(stack(&pages, grids(), cells).is_some());
        assert!(stack(&pages, grids(), cells - 1).is_none());
    }

    fn depth(choice: ColorChoice, terminal: bool, vars: &[(&str, &str)]) -> Option<ColorDepth> {
        let env = |name: &str| {
            vars.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| OsString::from(v))
        };
        color_depth(choice, terminal, &env)
    }

    #[test]
    fn colour_detection() {
        use ColorChoice::{Always, Auto, Never};
        assert_eq!(depth(Auto, false, &[("COLORTERM", "truecolor")]), None);
        assert_eq!(
            depth(Auto, true, &[("COLORTERM", "truecolor")]),
            Some(ColorDepth::TrueColor)
        );
        assert_eq!(
            depth(Auto, true, &[("TERM", "xterm-256color")]),
            Some(ColorDepth::Ansi256)
        );
        assert_eq!(
            depth(Auto, true, &[("TERM", "xterm")]),
            Some(ColorDepth::Ansi16)
        );
        assert_eq!(depth(Auto, true, &[("TERM", "dumb")]), None);
        assert_eq!(
            depth(Auto, true, &[("NO_COLOR", "1"), ("COLORTERM", "24bit")]),
            Some(ColorDepth::None)
        );
        // An empty NO_COLOR does not count, as its specification says.
        assert_eq!(
            depth(Auto, true, &[("NO_COLOR", ""), ("COLORTERM", "24bit")]),
            Some(ColorDepth::TrueColor)
        );
        assert_eq!(
            depth(Always, false, &[("NO_COLOR", "1"), ("COLORTERM", "24bit")]),
            Some(ColorDepth::TrueColor)
        );
        assert_eq!(depth(Never, true, &[("COLORTERM", "24bit")]), None);
    }
}
