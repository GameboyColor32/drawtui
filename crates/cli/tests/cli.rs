//! Runs the `drawtui` binary as a user would.

use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use drawtui_core::{Options, PageScene, RasterOptions, convert, raster};

const BIN: &str = env!("CARGO_BIN_EXE_drawtui");

fn corpus(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus")
        .join(name)
}

fn run(args: &[&str]) -> Output {
    Command::new(BIN).args(args).output().expect("drawtui runs")
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("UTF-8 output")
}

#[test]
fn dump_lists_cells() {
    let path = corpus("rectangle.drawio");
    let out = run(&["dump", path.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains(r#"cell "2" parent "1" vertex"#));
}

#[test]
fn dump_model_lists_the_resolved_diagram() {
    let path = corpus("rectangle.drawio");
    let out = run(&["dump", "--model", path.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains(r#"vertex "2" rect at (40, 40) size 120x60"#),
        "{stdout}"
    );
}

#[test]
fn dump_reads_stdin() {
    let mut child = Command::new(BIN)
        .args(["dump", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("drawtui runs");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"<mxGraphModel><root><mxCell id="0"/></root></mxGraphModel>"#)
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(text(&out.stdout).contains(r#"cell "0""#));
}

#[test]
fn undecodable_file_exits_1_with_the_reason() {
    let path = corpus("malformed-xml.drawio");
    let out = run(&["dump", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("invalid XML"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn missing_file_exits_1() {
    let out = run(&["dump", "no-such-file.drawio"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("cannot read no-such-file.drawio"));
}

#[test]
fn no_arguments_prints_help_and_exits_2() {
    let out = run(&[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("Usage"));
}

#[test]
fn prints_a_diagram_as_plain_text_when_piped() {
    let path = corpus("rectangle.drawio");
    let out = run(&["--glyphs", "ascii", path.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.starts_with("+-------------+\n"), "{stdout}");
    assert!(stdout.contains("Hello"), "{stdout}");
    assert!(!stdout.contains('\x1b'), "{stdout}");
    assert_eq!(text(&out.stderr), "");
}

#[test]
fn color_always_writes_escape_sequences() {
    let path = corpus("colours.drawio");
    let out = Command::new(BIN)
        .args(["--color", "always", path.to_str().unwrap()])
        .env("COLORTERM", "truecolor")
        .output()
        .expect("drawtui runs");
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        text(&out.stdout).contains(";48;2;"),
        "{}",
        text(&out.stdout)
    );
    let out = run(&[
        "--color",
        "always",
        "--format",
        "text",
        path.to_str().unwrap(),
    ]);
    assert!(!text(&out.stdout).contains('\x1b'));
}

#[test]
fn format_json_writes_the_chosen_pages_as_an_array() {
    let path = corpus("colours.drawio");
    let file = path.to_str().unwrap();
    let names = |out: &Output| {
        assert!(out.status.success(), "{}", text(&out.stderr));
        let stdout = text(&out.stdout);
        assert!(!stdout.contains('\x1b'), "{stdout}");
        let pages: Vec<PageScene> = serde_json::from_str(stdout).expect("JSON of pages");
        pages.into_iter().map(|p| p.name).collect::<Vec<_>>()
    };
    let out = run(&["--format", "json", "--color", "always", "--page", "2", file]);
    assert_eq!(names(&out), ["Simple"]);

    let out = run(&["--format", "json", "--page", "all", file]);
    assert_eq!(names(&out), ["Auto", "Simple", "None"]);
    let pages: Vec<PageScene> = serde_json::from_slice(&out.stdout).unwrap();
    let input = std::fs::read(&path).unwrap();
    assert_eq!(pages, convert(&input, &Options::default()).unwrap());
}

/// A PNG's size in pixels, and the colour of its top-left pixel.
fn png_info(bytes: &[u8]) -> ((u32, u32), [u8; 3]) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut pixels).expect("a frame");
    ((info.width, info.height), [pixels[0], pixels[1], pixels[2]])
}

#[test]
fn format_png_writes_an_image_of_the_drawing() {
    let path = corpus("rectangle.drawio");
    let file = path.to_str().unwrap();
    let input = std::fs::read(&path).unwrap();
    let pages = convert(&input, &Options::default()).unwrap();
    let grid = raster(&pages[0].scene, &RasterOptions::default());

    let out = run(&["--format", "png", file]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let (size, corner) = png_info(&out.stdout);
    // Ten by twenty pixels a cell, on draw.io's dark background.
    let cells = (u32::from(grid.width), u32::from(grid.height));
    assert_eq!(size, (cells.0 * 10, cells.1 * 20));
    assert_eq!(corner, [0x12, 0x12, 0x12]);

    let out = run(&["--format", "png", "--theme", "light", file]);
    assert_eq!(png_info(&out.stdout).1, [255, 255, 255]);
}

#[test]
fn format_png_stacks_every_page_under_its_name() {
    let path = corpus("multi-page.drawio");
    let file = path.to_str().unwrap();
    let out = run(&["--format", "png", "--page", "all", file]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    // As many rows as the text: a title line per page, a blank line between.
    let lines = run(&["--format", "text", "--page", "all", file]);
    let rows = u32::try_from(text(&lines.stdout).lines().count()).unwrap();
    let ((_, height), _) = png_info(&out.stdout);
    assert_eq!(height, rows * 20);
}

#[test]
fn page_picks_one_page_or_all() {
    let path = corpus("colours.drawio");
    let out = run(&["--page", "2", path.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(!text(&out.stdout).contains("== "));
    let out = run(&["--page", "all", path.to_str().unwrap()]);
    let stdout = text(&out.stdout);
    for title in ["== Auto ==\n", "\n\n== Simple ==\n", "== None ==\n"] {
        assert!(stdout.contains(title), "{stdout}");
    }
    let out = run(&["--page", "4", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("has 3 pages; there is no page 4"));
    let out = run(&["--page", "0", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn diagnostics_are_counted_or_listed() {
    let path = corpus("shapes.drawio");
    let out = run(&[path.to_str().unwrap()]);
    assert_eq!(
        text(&out.stderr),
        "drawtui: 4 warnings; --diagnostics lists them\n"
    );
    let out = run(&["--diagnostics", path.to_str().unwrap()]);
    let stderr = text(&out.stderr);
    assert_eq!(stderr.lines().count(), 4, "{stderr}");
    assert!(
        stderr.starts_with("warning[shape-fallback] cell rhombus"),
        "{stderr}"
    );
}

#[test]
fn max_width_narrows_the_drawing() {
    let path = corpus("html-labels.drawio");
    let widest = |args: &[&str]| {
        let out = run(args);
        assert!(out.status.success(), "{}", text(&out.stderr));
        text(&out.stdout)
            .lines()
            .map(|line| line.chars().count())
            .max()
            .unwrap_or(0)
    };
    let file = path.to_str().unwrap();
    assert!(widest(&[file]) > 60);
    assert!(widest(&["--max-width", "60", file]) <= 60);
}

#[test]
fn prints_edges_with_arrowheads() {
    let path = corpus("edges.drawio");
    let out = run(&["--glyphs", "ascii", path.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.contains("+----->|   B    |"), "{stdout}");
    assert!(stdout.contains("calls"), "{stdout}");
}

#[test]
fn view_needs_a_terminal() {
    let path = corpus("rectangle.drawio");
    let out = run(&["view", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        text(&out.stderr).contains("view needs a terminal"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(text(&out.stdout), "");
}

#[test]
fn view_checks_the_file_and_the_page_first() {
    let out = run(&["view", "no-such-file.drawio"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("cannot read no-such-file.drawio"));

    let path = corpus("colours.drawio");
    let out = run(&["view", "--page", "4", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("has 3 pages; there is no page 4"));
    let out = run(&["view", "--page", "all", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(2));
}
