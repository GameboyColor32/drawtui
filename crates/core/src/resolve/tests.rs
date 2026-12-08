//! Resolve over small pages: parse, then resolve, then look at the Model.

use std::borrow::Cow;

use super::color::Rgb;
use super::model::{Edge, End, Item, Model, Paint, Port, PxRect, TextLine, Vertex, VertexKind};
use super::{PageInfo, resolve};
use crate::decode::{PageContent, RawPage};
use crate::parse::{PxPoint, parse};
use crate::{Limits, Marker};

const BASE: &str = r#"<mxCell id="0"/><mxCell id="1" parent="0"/>"#;

/// Resolves the cells, after the usual root and layer, on a page with the
/// given `<mxGraphModel>` attributes.
fn run_with(attributes: &str, cells: &str) -> (Model, Vec<String>) {
    let xml = format!("<mxGraphModel {attributes}><root>{BASE}{cells}</root></mxGraphModel>");
    let page = RawPage {
        id: None,
        name: "Overview".to_owned(),
        content: PageContent::Xml(Cow::Owned(xml)),
    };
    let (doc, mut diagnostics) = parse(&page, &Limits::default());
    let info = PageInfo {
        name: "Overview",
        index: 1,
        count: 3,
    };
    let (model, resolved) = resolve(&doc, info);
    diagnostics.extend(resolved);
    (model, diagnostics.iter().map(ToString::to_string).collect())
}

fn run(cells: &str) -> (Model, Vec<String>) {
    run_with("", cells)
}

fn vertex<'m>(model: &'m Model, id: &str) -> &'m Vertex {
    model
        .items
        .iter()
        .find_map(|item| match item {
            Item::Vertex(v) if v.id == id => Some(v),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no vertex {id} in {model:#?}"))
}

fn edge<'m>(model: &'m Model, id: &str) -> &'m Edge {
    model
        .items
        .iter()
        .find_map(|item| match item {
            Item::Edge(e) if e.id == id => Some(e),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no edge {id} in {model:#?}"))
}

fn ids(model: &Model) -> Vec<&str> {
    model
        .items
        .iter()
        .map(|item| match item {
            Item::Vertex(v) => v.id.as_str(),
            Item::Edge(e) => e.id.as_str(),
        })
        .collect()
}

fn texts(lines: &[TextLine]) -> Vec<String> {
    lines
        .iter()
        .map(|line| match line {
            TextLine::Rule => "---".to_owned(),
            TextLine::Spans(spans) => spans.iter().map(|s| s.text.as_str()).collect(),
        })
        .collect()
}

fn label_text(v: &Vertex) -> Vec<String> {
    v.label.as_ref().map_or_else(Vec::new, |l| texts(&l.lines))
}

fn v(id: &str, parent: &str, style: &str, geometry: &str) -> String {
    format!(
        r#"<mxCell id="{id}" value="{id}" style="{style}" vertex="1" parent="{parent}"><mxGeometry {geometry} as="geometry"/></mxCell>"#
    )
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> PxRect {
    PxRect {
        x,
        y,
        width,
        height,
    }
}

fn hex(value: u32) -> Rgb {
    let [_, r, g, b] = value.to_be_bytes();
    Rgb::new(r, g, b)
}

fn paint(light: u32, dark: u32) -> Paint {
    Paint::Rgb {
        light: hex(light),
        dark: hex(dark),
    }
}

#[test]
fn geometry_adds_up_through_groups_and_containers() {
    let cells = [
        v("group", "1", "group", r#"x="100" y="50" width="200" height="100""#),
        v("inner", "group", "", r#"x="10" y="20" width="30" height="40""#),
        v("deeper", "inner", "", r#"x="1" y="2" width="3" height="4""#),
        // Relative: fractions of the parent's size, plus the offset.
        r#"<mxCell id="port" vertex="1" parent="group"><mxGeometry x="0.5" y="1" width="10" height="10" relative="1" as="geometry"><mxPoint x="-5" y="-5" as="offset"/></mxGeometry></mxCell>"#.to_owned(),
    ]
    .concat();
    let (model, diagnostics) = run(&cells);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(
        vertex(&model, "group").bounds,
        rect(100.0, 50.0, 200.0, 100.0)
    );
    assert_eq!(
        vertex(&model, "inner").bounds,
        rect(110.0, 70.0, 30.0, 40.0)
    );
    assert_eq!(vertex(&model, "deeper").bounds, rect(111.0, 72.0, 3.0, 4.0));
    assert_eq!(
        vertex(&model, "port").bounds,
        rect(195.0, 145.0, 10.0, 10.0)
    );
    assert_eq!(vertex(&model, "deeper").parent.as_deref(), Some("inner"));
    assert_eq!(vertex(&model, "group").parent, None);
}

#[test]
fn paint_order_is_tree_order() {
    let cells = [
        v("child", "parent", "", ""),
        v("other", "1", "", ""),
        v("parent", "1", "", ""),
    ]
    .concat();
    let (model, _) = run(&cells);
    assert_eq!(ids(&model), ["other", "parent", "child"]);
}

#[test]
fn hidden_and_collapsed_cells_are_left_out_with_their_children() {
    let cells = format!(
        r#"<mxCell id="hidden-layer" parent="0" visible="0"/>
        {}{}
        <mxCell id="hidden" value="h" vertex="1" parent="1" visible="0"><mxGeometry as="geometry"/></mxCell>
        {}
        <mxCell id="folded" value="f" style="container=1" vertex="1" parent="1" collapsed="1"><mxGeometry width="80" height="30" as="geometry"/></mxCell>
        {}{}"#,
        v("on-hidden-layer", "hidden-layer", "", ""),
        v("shown", "1", "", ""),
        v("in-hidden", "hidden", "", ""),
        v("in-folded", "folded", "", ""),
        v("deep-in-folded", "in-folded", "", ""),
    );
    let (model, diagnostics) = run(&cells);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(ids(&model), ["shown", "folded"]);
}

#[test]
fn shapes_are_classified() {
    let cells = [
        v("rect", "1", "rounded=0;whiteSpace=wrap;html=1;", ""),
        v("rounded", "1", "rounded=1", ""),
        v("ellipse", "1", "ellipse;whiteSpace=wrap", ""),
        v("text", "1", "text;html=1", ""),
        v("group", "1", "group", ""),
        v("unstyled", "1", ";", ""),
        v("image", "1", "shape=image;image=data:image/png,abc", ""),
        v("icon", "1", "label;image=https://example.com/x.png", ""),
        v("container", "1", "container=1", ""),
        v("swimlane", "1", "swimlane", ""),
        v(
            "vertical",
            "1",
            "shape=swimlane;horizontal=0;startSize=30",
            "",
        ),
        v("rhombus", "1", "rhombus", ""),
        v("cloud", "1", "shape=cloud;rounded=1", ""),
    ]
    .concat();
    let (model, diagnostics) = run(&cells);
    let kinds: Vec<VertexKind> = model
        .items
        .iter()
        .map(|item| match item {
            Item::Vertex(v) => v.kind,
            Item::Edge(_) => panic!("no edges here"),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            VertexKind::Rect,
            VertexKind::Rounded,
            VertexKind::Rounded,
            VertexKind::Text,
            VertexKind::Text,
            VertexKind::Text,
            VertexKind::Image,
            VertexKind::Image,
            VertexKind::Container,
            VertexKind::Swimlane {
                start_size: 23.0,
                horizontal: true
            },
            VertexKind::Swimlane {
                start_size: 30.0,
                horizontal: false
            },
            VertexKind::Fallback,
            VertexKind::Fallback,
        ]
    );
    assert_eq!(vertex(&model, "rhombus").shape, "rhombus");
    assert_eq!(vertex(&model, "unstyled").shape, "rect");
    assert_eq!(
        diagnostics,
        [
            "warning[shape-fallback] cell rhombus: rhombus drawn as a rectangle",
            "warning[shape-fallback] cell cloud: cloud drawn as a rectangle",
        ]
    );
}

#[test]
fn tables_draw_their_cells_with_the_table_stroke() {
    let cells = [
        v("table", "1", "shape=table;startSize=0;container=1;strokeColor=#ff0000", r#"width="100" height="40""#),
        v("row", "table", "shape=tableRow;strokeColor=inherit;fillColor=none;top=0;left=0;bottom=0;right=0", r#"width="100" height="40""#),
        v("cell", "row", "shape=partialRectangle;strokeColor=inherit;fillColor=none;top=0;left=0;bottom=0;right=0", r#"width="50" height="40""#),
    ]
    .concat();
    let (model, diagnostics) = run_with(r#"adaptiveColors="none""#, &cells);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(vertex(&model, "table").kind, VertexKind::Container);
    let row = vertex(&model, "row");
    assert_eq!((row.kind, row.stroke), (VertexKind::Text, None));
    let cell = vertex(&model, "cell");
    assert_eq!(cell.kind, VertexKind::Rect);
    assert_eq!(
        cell.stroke.map(|s| s.color),
        Some(paint(0xff0000, 0xff0000))
    );
}

#[test]
fn strokes_and_fills() {
    let cells = [
        v("plain", "1", "", ""),
        v(
            "styled",
            "1",
            "strokeColor=#00ff00;strokeWidth=3;dashed=1;fillColor=#0000ff",
            "",
        ),
        v("bare", "1", "strokeColor=none;fillColor=#ffffff", ""),
        v("bad", "1", "strokeColor=banana;strokeWidth=thick", ""),
    ]
    .concat();
    let (model, diagnostics) = run_with(r#"adaptiveColors="simple""#, &cells);
    let plain = vertex(&model, "plain");
    let stroke = plain.stroke.expect("the default vertex has a border");
    assert_eq!(
        (stroke.color, stroke.width, stroke.dashed),
        (Paint::Default, 1.0, false)
    );
    assert_eq!(plain.fill, Some(Paint::Default));
    let styled = vertex(&model, "styled");
    let stroke = styled.stroke.expect("bordered");
    assert_eq!(
        (stroke.color, stroke.width, stroke.dashed),
        (paint(0x00ff00, 0x00ff00), 3.0, true)
    );
    assert_eq!(styled.fill, Some(paint(0x0000ff, 0x0000ff)));
    let bare = vertex(&model, "bare");
    assert_eq!((bare.kind, bare.stroke), (VertexKind::Rect, None));
    let bad = vertex(&model, "bad").stroke.expect("bordered");
    assert_eq!((bad.color, bad.width), (Paint::Default, 1.0));
    assert_eq!(
        diagnostics,
        [
            r#"warning[invalid-color] cell bad: strokeColor="banana" is not a colour; drawn in the default colour"#,
            r#"warning[invalid-number] cell bad: strokeWidth="thick" is not a number; read as 1"#,
        ]
    );
}

#[test]
fn colours_follow_the_page_adaptive_setting() {
    let cells = [
        v("fill", "1", "fillColor=#dae8fc", ""),
        v("pair", "1", "fillColor=light-dark(#ffffff,#000000)", ""),
    ]
    .concat();
    let fills = |attributes: &str| {
        let (model, _) = run_with(attributes, &cells);
        (
            model.adaptive,
            vertex(&model, "fill").fill,
            vertex(&model, "pair").fill,
        )
    };
    let (mode, fill, pair) = fills("");
    assert_eq!(mode.as_str(), "auto");
    assert_eq!(fill, Some(paint(0xdae8fc, 0x1d293b)));
    assert_eq!(pair, Some(paint(0xffffff, 0x000000)));
    let (_, fill, pair) = fills(r#"adaptiveColors="simple""#);
    assert_eq!(fill, Some(paint(0xdae8fc, 0xdae8fc)));
    assert_eq!(pair, Some(paint(0xffffff, 0x000000)));
    let (_, fill, pair) = fills(r#"adaptiveColors="none""#);
    assert_eq!(fill, Some(paint(0xdae8fc, 0xdae8fc)));
    assert_eq!(pair, Some(paint(0xffffff, 0xffffff)));
}

#[test]
fn page_background() {
    let (model, _) = run_with(r##"background="#ffffff""##, "");
    assert_eq!(model.background, Some(paint(0xffffff, 0x121212)));
    let (model, _) = run_with(r#"background="none""#, "");
    assert_eq!(model.background, None);
    let (model, _) = run("");
    assert_eq!(model.background, None);
    let (model, diagnostics) = run_with(r#"background="paper""#, "");
    assert_eq!(model.background, Some(Paint::Default));
    assert_eq!(
        diagnostics,
        [
            r#"warning[invalid-color]: background="paper" is not a colour; drawn in the default colour"#
        ]
    );
}

#[test]
fn labels_take_the_cell_font_style() {
    let cells = [
        v("html", "1", "html=1;fontStyle=3;fontColor=#ff0000", ""),
        r#"<mxCell id="lines" value="&lt;b&gt;a&lt;/b&gt;&#xa;b" vertex="1" parent="1"><mxGeometry as="geometry"/></mxCell>"#.to_owned(),
        v("hidden-label", "1", "noLabel=1", ""),
    ]
    .concat();
    let (model, _) = run_with(r#"adaptiveColors="none""#, &cells);
    let label = vertex(&model, "html").label.as_ref().expect("labelled");
    let TextLine::Spans(spans) = &label.lines[0] else {
        panic!("{label:?}")
    };
    assert_eq!(
        spans[0].style.modifiers,
        crate::grid::Modifiers::BOLD | crate::grid::Modifiers::ITALIC
    );
    assert_eq!(spans[0].style.color, paint(0xff0000, 0xff0000));
    assert_eq!(label_text(vertex(&model, "lines")), ["<b>a</b>", "b"]);
    assert!(vertex(&model, "hidden-label").label.is_none());
}

#[test]
fn placeholders_read_the_cell_its_ancestors_and_the_page() {
    let cells = r#"
        <object id="team" label="" team="core" owner="Ana"><mxCell style="group" vertex="1" parent="1"><mxGeometry as="geometry"/></mxCell></object>
        <object id="svc" label="%name% by %owner% in %team% (%id%, %width%x%height%) on %page% %pagenumber%/%pagecount% %missing% %date%" name="API" owner="Bo" placeholders="1"><mxCell vertex="1" parent="team"><mxGeometry width="120" height="60.5" as="geometry"/></mxCell></object>
        <object id="off" label="%name%" name="x"><mxCell vertex="1" parent="1"><mxGeometry as="geometry"/></mxCell></object>"#;
    let (model, _) = run(cells);
    assert_eq!(
        label_text(vertex(&model, "svc")),
        ["API by Bo in core (svc, 120x60.5) on Overview 2/3 %missing% %date%"]
    );
    assert_eq!(label_text(vertex(&model, "off")), ["%name%"]);
}

#[test]
fn edges_between_vertices() {
    let cells = [
        v("c", "1", "container=1", r#"x="100" y="100" width="300" height="300""#),
        v("a", "c", "", r#"x="10" y="10" width="40" height="20""#),
        v("b", "c", "", r#"x="200" y="200" width="40" height="20""#),
        r#"<mxCell id="e" style="exitX=1;exitY=0.5;exitDx=2;entryX=0;entryY=0.5;startArrow=classic;dashed=1" edge="1" parent="c" source="a" target="b">
             <mxGeometry relative="1" as="geometry"><Array as="points"><mxPoint x="100" y="20"/></Array></mxGeometry>
           </mxCell>"#
            .to_owned(),
    ]
    .concat();
    let (model, diagnostics) = run(&cells);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let e = edge(&model, "e");
    assert_eq!(e.parent.as_deref(), Some("c"));
    assert_eq!(
        e.source,
        End::Vertex {
            id: "a".into(),
            port: Some(Port {
                x: 1.0,
                y: 0.5,
                dx: 2.0,
                dy: 0.0
            })
        }
    );
    assert_eq!(
        e.target,
        End::Vertex {
            id: "b".into(),
            port: Some(Port {
                x: 0.0,
                y: 0.5,
                dx: 0.0,
                dy: 0.0
            })
        }
    );
    // Waypoints are relative to the edge's parent.
    assert_eq!(e.waypoints, [PxPoint { x: 200.0, y: 120.0 }]);
    assert_eq!((e.start, e.end), (Marker::Arrow, Marker::Arrow));
    assert!(e.stroke.is_some_and(|s| s.dashed));
    assert!(e.labels.is_empty());
}

#[test]
fn a_port_needs_both_coordinates() {
    let cells = [
        v("a", "1", "", ""),
        v("b", "1", "", ""),
        r#"<mxCell id="e" style="exitX=1;entryY=0;entryDy=4" edge="1" parent="1" source="a" target="b"><mxGeometry as="geometry"/></mxCell>"#.to_owned(),
    ]
    .concat();
    let (model, diagnostics) = run(&cells);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let e = edge(&model, "e");
    assert_eq!(
        e.source,
        End::Vertex {
            id: "a".into(),
            port: None
        }
    );
    assert_eq!(
        e.target,
        End::Vertex {
            id: "b".into(),
            port: None
        }
    );
}

#[test]
fn edge_markers() {
    let edge_with = |id: &str, style: &str| {
        format!(
            r#"<mxCell id="{id}" style="{style}" edge="1" parent="1"><mxGeometry as="geometry"><mxPoint as="sourcePoint"/><mxPoint x="9" as="targetPoint"/></mxGeometry></mxCell>"#
        )
    };
    let cells = [
        edge_with("default", ""),
        edge_with("none", "endArrow=none"),
        edge_with("both", "startArrow=oval;endArrow=block"),
        edge_with("invisible", "strokeColor=none;endArrow=none"),
    ]
    .concat();
    let (model, _) = run(&cells);
    let markers = |id| {
        let e = edge(&model, id);
        (e.start, e.end)
    };
    assert_eq!(markers("default"), (Marker::None, Marker::Arrow));
    assert_eq!(markers("none"), (Marker::None, Marker::None));
    assert_eq!(markers("both"), (Marker::Arrow, Marker::Arrow));
    assert_eq!(edge(&model, "invisible").stroke, None);
}

#[test]
fn loose_missing_and_hidden_ends() {
    let point_geometry = r#"<mxGeometry as="geometry"><mxPoint x="1" y="2" as="sourcePoint"/><mxPoint x="3" y="4" as="targetPoint"/></mxGeometry>"#;
    let cells = format!(
        r#"{a}{hidden}
        <mxCell id="loose" edge="1" parent="1">{point_geometry}</mxCell>
        <mxCell id="missing-with-point" edge="1" parent="1" source="nowhere" target="a">{point_geometry}</mxCell>
        <mxCell id="missing" edge="1" parent="1" source="a" target="nowhere"><mxGeometry as="geometry"/></mxCell>
        <mxCell id="to-hidden" edge="1" parent="1" source="a" target="hidden"><mxGeometry as="geometry"/></mxCell>
        <mxCell id="to-hidden-with-point" edge="1" parent="1" source="a" target="hidden">{point_geometry}</mxCell>
        <mxCell id="no-ends" edge="1" parent="1"><mxGeometry as="geometry"/></mxCell>
        <mxCell id="to-layer" edge="1" parent="1" source="a" target="1"><mxGeometry as="geometry"/></mxCell>"#,
        a = v("a", "1", "", ""),
        hidden = r#"<mxCell id="hidden" vertex="1" parent="1" visible="0"><mxGeometry as="geometry"/></mxCell>"#,
    );
    let (model, diagnostics) = run(&cells);
    assert_eq!(
        ids(&model),
        ["a", "loose", "missing-with-point", "to-hidden-with-point"]
    );
    let p = |x, y| End::Point(PxPoint { x, y });
    assert_eq!(edge(&model, "loose").source, p(1.0, 2.0));
    assert_eq!(edge(&model, "loose").target, p(3.0, 4.0));
    assert_eq!(edge(&model, "missing-with-point").source, p(1.0, 2.0));
    assert_eq!(edge(&model, "to-hidden-with-point").target, p(3.0, 4.0));
    assert_eq!(
        diagnostics,
        [
            r#"warning[missing-terminal] cell missing-with-point: source "nowhere" is not on the page; drawn loose"#,
            r#"error[missing-terminal] cell missing: target "nowhere" is not on the page; skipped"#,
        ]
    );
}

#[test]
fn ends_in_collapsed_or_hidden_places_move_to_a_visible_ancestor() {
    let cells = format!(
        r#"<mxCell id="folded" style="container=1" vertex="1" parent="1" collapsed="1"><mxGeometry as="geometry"/></mxCell>
        {inside}{open}
        <mxCell id="hidden-child" vertex="1" parent="open" visible="0"><mxGeometry as="geometry"/></mxCell>
        <mxCell id="to-folded" style="entryX=0;entryY=0" edge="1" parent="1" source="open" target="inside"><mxGeometry as="geometry"/></mxCell>
        <mxCell id="to-hidden-child" edge="1" parent="1" source="open" target="hidden-child"><mxGeometry as="geometry"/></mxCell>"#,
        inside = v("inside", "folded", "", ""),
        open = v("open", "1", "container=1", ""),
    );
    let (model, diagnostics) = run(&cells);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    // The port belongs to the hidden terminal, so it is dropped.
    assert_eq!(
        edge(&model, "to-folded").target,
        End::Vertex {
            id: "folded".into(),
            port: None
        }
    );
    assert_eq!(
        edge(&model, "to-hidden-child").target,
        End::Vertex {
            id: "open".into(),
            port: None
        }
    );
}

#[test]
fn edges_may_end_on_edges() {
    let cells = format!(
        r#"{a}{b}
        <mxCell id="main" edge="1" parent="1" source="a" target="b"><mxGeometry as="geometry"/></mxCell>
        <mxCell id="branch" edge="1" parent="1" source="main" target="b"><mxGeometry as="geometry"/></mxCell>"#,
        a = v("a", "1", "", ""),
        b = v("b", "1", "", ""),
    );
    let (model, diagnostics) = run(&cells);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(
        edge(&model, "branch").source,
        End::Edge { id: "main".into() }
    );
}

#[test]
fn edge_labels_from_the_value_and_label_children() {
    let cells = format!(
        r#"{a}{b}
        <mxCell id="e" value="own" edge="1" parent="1" source="a" target="b">
          <mxGeometry x="0.5" y="-4" relative="1" as="geometry"><mxPoint x="1" y="2" as="offset"/></mxGeometry>
        </mxCell>
        <mxCell id="start" value="1" style="edgeLabel;html=1" vertex="1" connectable="0" parent="e">
          <mxGeometry x="-1" y="10" relative="1" as="geometry"><mxPoint x="3" as="offset"/></mxGeometry>
        </mxCell>
        <mxCell id="gone" value="hidden" style="edgeLabel" vertex="1" parent="e" visible="0">
          <mxGeometry relative="1" as="geometry"/>
        </mxCell>
        <mxCell id="nested" value="n" vertex="1" parent="start"><mxGeometry as="geometry"/></mxCell>
        <mxCell id="plain" value="" edge="1" parent="1" source="a" target="b"><mxGeometry x="0.9" as="geometry"/></mxCell>"#,
        a = v("a", "1", "", ""),
        b = v("b", "1", "", ""),
    );
    let (model, diagnostics) = run(&cells);
    let e = edge(&model, "e");
    let labels: Vec<(&str, f64, f64, PxPoint, Vec<String>)> = e
        .labels
        .iter()
        .map(|l| {
            (
                l.id.as_str(),
                l.along,
                l.across,
                l.offset,
                texts(&l.label.lines),
            )
        })
        .collect();
    assert_eq!(
        labels,
        [
            (
                "e",
                0.5,
                -4.0,
                PxPoint { x: 1.0, y: 2.0 },
                vec!["own".to_owned()]
            ),
            (
                "start",
                -1.0,
                10.0,
                PxPoint { x: 3.0, y: 0.0 },
                vec!["1".to_owned()]
            ),
        ]
    );
    assert_eq!(ids(&model), ["a", "b", "e", "plain"]);
    assert!(edge(&model, "plain").labels.is_empty());
    assert_eq!(
        diagnostics,
        [
            "error[unsupported-parent] cell nested: it sits inside an edge label, which v1 cannot place; skipped"
        ]
    );
}

#[test]
fn ignored_properties_are_counted_once_per_page() {
    let cells = [
        v("r1", "1", "rotation=45", ""),
        v("r2", "1", "rotation=-90;shadow=1", ""),
        v("r0", "1", "rotation=0", ""),
        v("vertical", "1", "horizontal=0", ""),
        v("lane", "1", "swimlane;horizontal=0", ""),
        r#"<mxCell id="row" style="shape=tableRow;horizontal=0" vertex="1" parent="1"><mxGeometry as="geometry"/></mxCell>"#.to_owned(),
        v("flip", "1", "flipH=1", ""),
        v("flop", "1", "flipV=1", ""),
        v("fancy", "1", "blue", ""),
        v("faded", "1", "opacity=50", ""),
        v("opaque", "1", "opacity=100", ""),
        v("faded-fill", "1", "fillOpacity=20", ""),
        v("faded-line", "1", "strokeOpacity=0", ""),
        v("faded-text", "1", "textOpacity=99.5", ""),
        v("sketchy", "1", "sketch=1", ""),
        r#"<mxCell id="curve" style="curved=1" edge="1" parent="1"><mxGeometry as="geometry"><mxPoint as="sourcePoint"/><mxPoint x="1" as="targetPoint"/></mxGeometry></mxCell>"#.to_owned(),
    ]
    .concat();
    let (_, diagnostics) = run_with(r#"math="1" shadow="1""#, &cells);
    assert_eq!(
        diagnostics,
        [
            "warning[rotation-ignored]: 3 cells are rotated; drawn unrotated",
            "warning[property-ignored]: 2 cells are flipped; drawn unflipped",
            "warning[property-ignored]: 1 cell has a gradient; filled with its first colour",
            "warning[property-ignored]: 2 cells have a shadow; drawn without it",
            "warning[property-ignored]: 4 cells are partly transparent; drawn opaque",
            "warning[property-ignored]: 1 cell uses the sketch style; drawn plain",
            "warning[property-ignored]: 1 cell has the glass effect; drawn without it",
            "warning[property-ignored]: 1 cell is a curved edge; drawn with straight segments",
            "warning[property-ignored]: the page draws shadows; drawn without them",
            "warning[property-ignored]: the page typesets math; formulas show as their source",
        ]
    );
}

#[test]
fn deep_trees_do_not_recurse() {
    let mut cells = String::new();
    let mut parent = "1".to_owned();
    for i in 0..20_000 {
        let id = format!("n{i}");
        cells.push_str(&format!(
            r#"<mxCell id="{id}" vertex="1" parent="{parent}"><mxGeometry x="1" as="geometry"/></mxCell>"#
        ));
        parent = id;
    }
    let xml = format!("<mxGraphModel><root>{BASE}{cells}</root></mxGraphModel>");
    let page = RawPage {
        id: None,
        name: "P".to_owned(),
        content: PageContent::Xml(Cow::Owned(xml)),
    };
    let limits = Limits::default().with_max_depth(u32::MAX);
    let (doc, _) = parse(&page, &limits);
    let info = PageInfo {
        name: "P",
        index: 0,
        count: 1,
    };
    let (model, diagnostics) = resolve(&doc, info);
    assert!(diagnostics.is_empty());
    assert_eq!(model.items.len(), 20_000);
    let Some(Item::Vertex(last)) = model.items.last() else {
        panic!("vertices only")
    };
    assert_eq!(last.bounds.x, 20_000.0);
}
