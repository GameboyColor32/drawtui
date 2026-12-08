//! A readable listing of parsed pages, for `drawtui dump` and snapshot tests.
//!
//! The format is for people and may change in any release. Strings are
//! quoted with Rust escapes, so whitespace and control characters show.

use std::fmt::Write as _;

use crate::Diagnostic;
use crate::decode::RawPage;
use crate::parse::{Cell, Document, PxPoint};

/// Appends one page: its header, model attributes, cells, then diagnostics.
pub(crate) fn page(
    out: &mut String,
    index: usize,
    count: usize,
    page: &RawPage<'_>,
    doc: &Document,
    diagnostics: &[Diagnostic],
) {
    let _ = write!(out, "\npage {} of {count}: {:?}", index + 1, page.name);
    if let Some(id) = &page.id {
        let _ = write!(out, " (id {id:?})");
    }
    out.push('\n');
    if !doc.attributes.is_empty() {
        out.push_str("  model:");
        for (name, value) in &doc.attributes {
            let _ = write!(out, " {name}={value:?}");
        }
        out.push('\n');
    }
    if doc.cells.is_empty() {
        out.push_str("  no cells\n");
    }
    for c in &doc.cells {
        cell(out, c);
    }
    if !diagnostics.is_empty() {
        let _ = writeln!(out, "  diagnostics: {}", diagnostics.len());
        for d in diagnostics {
            let _ = writeln!(out, "    {d}");
        }
    }
}

fn cell(out: &mut String, c: &Cell) {
    let _ = write!(out, "  cell {:?}", c.id);
    if let Some(parent) = &c.parent {
        let _ = write!(out, " parent {parent:?}");
    }
    for (flag, on) in [
        ("vertex", c.vertex),
        ("edge", c.edge),
        ("hidden", !c.visible),
        ("placeholders", c.placeholders),
    ] {
        if on {
            let _ = write!(out, " {flag}");
        }
    }
    if let Some(source) = &c.source {
        let _ = write!(out, " source {source:?}");
    }
    if let Some(target) = &c.target {
        let _ = write!(out, " target {target:?}");
    }
    out.push('\n');
    if let Some(value) = &c.value {
        let _ = writeln!(out, "    value: {value:?}");
    }
    if !c.style.entries.is_empty() {
        let _ = writeln!(out, "    style: {}", c.style);
    }
    if let Some(g) = &c.geometry {
        let _ = write!(
            out,
            "    geometry: x {}, y {}, width {}, height {}",
            g.x, g.y, g.width, g.height
        );
        if g.relative {
            out.push_str(", relative");
        }
        out.push('\n');
        for (name, point) in [
            ("source point", g.source_point),
            ("target point", g.target_point),
            ("offset", g.offset),
        ] {
            if let Some(p) = point {
                let _ = writeln!(out, "    {name}: {}", xy(p));
            }
        }
        if !g.points.is_empty() {
            let points: Vec<String> = g.points.iter().copied().map(xy).collect();
            let _ = writeln!(out, "    points: {}", points.join(" "));
        }
    }
    if let Some(link) = &c.link {
        let _ = writeln!(out, "    link: {link:?}");
    }
    for (name, value) in &c.properties {
        let _ = writeln!(out, "    property {name}: {value:?}");
    }
}

fn xy(p: PxPoint) -> String {
    format!("({}, {})", p.x, p.y)
}
