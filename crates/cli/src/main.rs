//! The `drawtui` command: prints a draw.io diagram in the terminal.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use drawtui_core::{Limits, Options};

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

fn main() -> ExitCode {
    let cli = Cli::parse();
    match (cli.command, cli.file) {
        (Some(Command::Dump { model, file }), _) => dump(&file, model),
        (None, Some(_)) => {
            eprintln!(
                "drawtui: printing a diagram is not written yet; `drawtui dump FILE` lists its cells"
            );
            ExitCode::FAILURE
        }
        // arg_required_else_help prints the help before this is reached.
        (None, None) => ExitCode::from(2),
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
