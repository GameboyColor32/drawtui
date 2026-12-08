//! The `drawtui` command: prints a draw.io diagram in the terminal.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use drawtui_core::{
    ColorDepth, Diagnostic, Fit, GlyphProfile, LayoutOptions, Limits, Options, PageScene,
    RasterOptions, Severity, Theme, convert, raster, write_ansi, write_text,
};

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
    /// The page to print, from 1, or `all` for every page under a title line.
    #[arg(long, value_name = "N|all", default_value = "1", value_parser = parse_page)]
    page: PageChoice,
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
    /// The output format.
    #[arg(long, value_enum, default_value_t = FormatChoice::Ansi)]
    format: FormatChoice,
    /// List every diagnostic on stderr, not just their count.
    #[arg(long)]
    diagnostics: bool,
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
    match value.parse::<usize>() {
        Ok(n) if n >= 1 => Ok(PageChoice::One(n)),
        _ => Err("expected a page number from 1, or `all`".to_owned()),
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
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match (&cli.command, &cli.file) {
        (Some(Command::Dump { model, file }), _) => dump(file, *model),
        (None, Some(file)) => print(&cli, file),
        // arg_required_else_help prints the help before this is reached.
        (None, None) => ExitCode::from(2),
    }
}

fn print(cli: &Cli, path: &Path) -> ExitCode {
    let mut layout = LayoutOptions::default().with_max_width(cli.max_width);
    if let FitChoice::Scale = cli.fit {
        layout = layout.with_fit(Fit::Scale { px_per_col: 8.0 });
    }
    let opts = Options::default().with_layout(layout);
    let Some(pages) = load(path, &opts) else {
        return ExitCode::FAILURE;
    };
    let chosen: &[PageScene] = match cli.page {
        PageChoice::All => &pages,
        PageChoice::One(n) => match pages.get(n - 1) {
            Some(page) => std::slice::from_ref(page),
            None => {
                eprintln!(
                    "drawtui: {} has {} page{}; there is no page {n}",
                    path.display(),
                    pages.len(),
                    if pages.len() == 1 { "" } else { "s" }
                );
                return ExitCode::from(2);
            }
        },
    };
    let raster_opts = RasterOptions::default()
        .with_glyphs(match cli.glyphs {
            GlyphChoice::Ascii => GlyphProfile::Ascii,
            GlyphChoice::Unicode => GlyphProfile::Unicode,
            GlyphChoice::Latin1box => GlyphProfile::Latin1Box,
        })
        .with_theme(match cli.theme {
            ThemeChoice::Dark => Theme::Dark,
            ThemeChoice::Light => Theme::Light,
        });
    let depth = match cli.format {
        FormatChoice::Text => None,
        FormatChoice::Ansi => color_depth(cli.color, io::stdout().is_terminal(), &|name| {
            std::env::var_os(name)
        }),
    };
    let mut out = String::new();
    for (i, page) in chosen.iter().enumerate() {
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
    // A closed pipe, as with `| head`, is not an error worth reporting.
    let _ = io::stdout().lock().write_all(out.as_bytes());
    report(chosen, cli.diagnostics);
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
