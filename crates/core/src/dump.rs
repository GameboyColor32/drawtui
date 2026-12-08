//! Readable listings of parsed and resolved pages, for `drawtui dump`,
//! `drawtui dump --model` and snapshot tests.
//!
//! The format is for people and may change in any release. Strings are
//! quoted with Rust escapes, so whitespace and control characters show.

use std::fmt::Write as _;

use crate::decode::RawPage;
use crate::grid::Modifiers;
use crate::parse::{Cell, Document, PxPoint};
use crate::resolve::model::{
    Align, Edge, EdgeLabel, End, Item, Label, Line, Model, SpanKind, SpanStyle, TextLine, Vertex,
    VertexKind, VerticalAlign,
};
use crate::{Diagnostic, Marker};

/// Appends one page: its header, model attributes, cells, then diagnostics.
pub(crate) fn page(
    out: &mut String,
    index: usize,
    count: usize,
    page: &RawPage<'_>,
    doc: &Document,
    diagnostics: &[Diagnostic],
) {
    header(out, index, count, page);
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
    diagnostics_list(out, diagnostics);
}

fn header(out: &mut String, index: usize, count: usize, page: &RawPage<'_>) {
    let _ = write!(out, "\npage {} of {count}: {:?}", index + 1, page.name);
    if let Some(id) = &page.id {
        let _ = write!(out, " (id {id:?})");
    }
    out.push('\n');
}

fn diagnostics_list(out: &mut String, diagnostics: &[Diagnostic]) {
    if !diagnostics.is_empty() {
        let _ = writeln!(out, "  diagnostics: {}", diagnostics.len());
        for d in diagnostics {
            let _ = writeln!(out, "    {d}");
        }
    }
}

/// Appends one resolved page: its colours, items in paint order, then the
/// diagnostics of parse and resolve.
pub(crate) fn model_page(
    out: &mut String,
    index: usize,
    count: usize,
    page: &RawPage<'_>,
    model: &Model,
    diagnostics: &[Diagnostic],
) {
    header(out, index, count, page);
    let _ = write!(out, "  adaptive colours: {}", model.adaptive.as_str());
    match &model.background {
        Some(paint) => {
            let _ = writeln!(out, ", background {paint}");
        }
        None => out.push_str(", no background\n"),
    }
    if model.items.is_empty() {
        out.push_str("  nothing drawn\n");
    }
    for item in &model.items {
        match item {
            Item::Vertex(v) => vertex(out, v),
            Item::Edge(e) => edge(out, e),
        }
    }
    diagnostics_list(out, diagnostics);
}

fn vertex(out: &mut String, v: &Vertex) {
    let b = v.bounds;
    let _ = write!(
        out,
        "  vertex {:?} {} at ({}, {}) size {}x{}",
        v.id,
        v.kind.as_str(),
        b.x,
        b.y,
        b.width,
        b.height
    );
    if let Some(parent) = &v.parent {
        let _ = write!(out, " in {parent:?}");
    }
    out.push('\n');
    if let VertexKind::Swimlane {
        start_size,
        horizontal,
    } = v.kind
    {
        let side = if horizontal { "top" } else { "left" };
        let _ = writeln!(out, "    header: {start_size} on the {side}");
    }
    let _ = writeln!(out, "    shape: {}", v.shape);
    line(out, "border", v.stroke.as_ref());
    match &v.fill {
        Some(fill) => {
            let _ = writeln!(out, "    fill: {fill}");
        }
        None => out.push_str("    fill: none\n"),
    }
    data(out, v.link.as_ref(), &v.properties);
    if let Some(label) = &v.label {
        label_lines(out, "label", label);
    }
}

fn edge(out: &mut String, e: &Edge) {
    let _ = write!(out, "  edge {:?}", e.id);
    if let Some(parent) = &e.parent {
        let _ = write!(out, " in {parent:?}");
    }
    out.push('\n');
    end(out, "source", &e.source);
    end(out, "target", &e.target);
    if !e.waypoints.is_empty() {
        let points: Vec<String> = e.waypoints.iter().copied().map(xy).collect();
        let _ = writeln!(out, "    waypoints: {}", points.join(" "));
    }
    line(out, "line", e.stroke.as_ref());
    let marker = |m: Marker| match m {
        Marker::Arrow => "arrow",
        _ => "none",
    };
    let _ = writeln!(
        out,
        "    markers: {} at the start, {} at the end",
        marker(e.start),
        marker(e.end)
    );
    data(out, e.link.as_ref(), &e.properties);
    for EdgeLabel {
        id,
        label,
        along,
        across,
        offset,
    } in &e.labels
    {
        let heading = format!(
            "label {id:?} along {along}, across {across}, offset {}",
            xy(*offset)
        );
        label_lines(out, &heading, label);
    }
}

fn end(out: &mut String, which: &str, end: &End) {
    let _ = write!(out, "    {which}: ");
    match end {
        End::Vertex { id, port } => {
            let _ = write!(out, "vertex {id:?}");
            if let Some(p) = port {
                let _ = write!(out, " at ({}, {}) + ({}, {})", p.x, p.y, p.dx, p.dy);
            }
        }
        End::Edge { id } => {
            let _ = write!(out, "edge {id:?}");
        }
        End::Point(p) => {
            let _ = write!(out, "point {}", xy(*p));
        }
    }
    out.push('\n');
}

fn line(out: &mut String, name: &str, line: Option<&Line>) {
    match line {
        Some(l) => {
            let dashed = if l.dashed { ", dashed" } else { "" };
            let _ = writeln!(out, "    {name}: {}, width {}{dashed}", l.color, l.width);
        }
        None => {
            let _ = writeln!(out, "    {name}: none");
        }
    }
}

fn data(out: &mut String, link: Option<&String>, properties: &[(String, String)]) {
    if let Some(link) = link {
        let _ = writeln!(out, "    link: {link:?}");
    }
    for (name, value) in properties {
        let _ = writeln!(out, "    property {name}: {value:?}");
    }
}

fn label_lines(out: &mut String, heading: &str, label: &Label) {
    let align = match label.align {
        Align::Left => "left",
        Align::Center => "center",
        Align::Right => "right",
    };
    let vertical = match label.vertical_align {
        VerticalAlign::Top => "top",
        VerticalAlign::Middle => "middle",
        VerticalAlign::Bottom => "bottom",
    };
    let wrap = if label.wrap { ", wrapped" } else { "" };
    let _ = writeln!(out, "    {heading}: {align}, {vertical}{wrap}");
    for text_line in &label.lines {
        out.push_str("      |");
        match text_line {
            TextLine::Rule => out.push_str(" ---"),
            TextLine::Spans(spans) => {
                for span in spans {
                    if span.kind == SpanKind::CellSeparator {
                        out.push_str(" (cell separator)");
                        continue;
                    }
                    let _ = write!(out, " {:?}", span.text);
                    span_style(out, &span.style);
                }
            }
        }
        out.push('\n');
    }
}

/// The style of a span, in brackets, when it is not plain.
fn span_style(out: &mut String, style: &SpanStyle) {
    let mut parts = Vec::new();
    for (flag, name) in [
        (Modifiers::BOLD, "bold"),
        (Modifiers::ITALIC, "italic"),
        (Modifiers::UNDERLINE, "underline"),
        (Modifiers::STRIKETHROUGH, "strikethrough"),
    ] {
        if style.modifiers.contains(flag) {
            parts.push(name.to_owned());
        }
    }
    if style.color != SpanStyle::default().color {
        parts.push(style.color.to_string());
    }
    if let Some(link) = &style.link {
        parts.push(format!("link {link:?}"));
    }
    if !parts.is_empty() {
        let _ = write!(out, "[{}]", parts.join(", "));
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
        ("collapsed", c.collapsed),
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
