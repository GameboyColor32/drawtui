//! Runs the `drawtui` binary as a user would.

use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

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
