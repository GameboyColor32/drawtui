//! The performance target (Q16): a 300-cell diagram, 150 boxes and 150
//! edges, converts and rasters in under 100 ms natively.
//!
//! Ignored by default: a debug build or a busy machine says little about
//! it. Run it with
//! `cargo test --release -p drawtui-core --test perf -- --ignored --nocapture`.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use drawtui_core::{DiagnosticCode, Options, RasterOptions, convert, raster};

/// A grid of `cols` by `rows` boxes and `edges` edges, mostly between near
/// neighbours, some across the page. A fixed generator keeps it the same on
/// every run.
fn diagram(cols: u32, rows: u32, edges: u32) -> String {
    let mut seed = 7_u64;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        u32::try_from((seed >> 33) % u64::from(n)).unwrap_or(0)
    };
    let mut xml = String::from(
        r#"<mxfile><diagram name="perf"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>"#,
    );
    for i in 0..rows {
        for j in 0..cols {
            let k = i * cols + j;
            let _ = write!(
                xml,
                r#"<mxCell id="v{k}" value="Box {k}" vertex="1" parent="1"><mxGeometry x="{}" y="{}" width="100" height="50" as="geometry"/></mxCell>"#,
                j * 160,
                i * 120
            );
        }
    }
    let n = cols * rows;
    for e in 0..edges {
        let a = next(n);
        let b = if next(5) < 4 {
            let (i, j) = (a / cols, a % cols);
            let i = (i + next(3)).saturating_sub(1).min(rows - 1);
            let j = (j + next(5)).saturating_sub(2).min(cols - 1);
            i * cols + j
        } else {
            next(n)
        };
        let b = if a == b { (b + 1) % n } else { b };
        let _ = write!(
            xml,
            r#"<mxCell id="e{e}" edge="1" parent="1" source="v{a}" target="v{b}"><mxGeometry relative="1" as="geometry"/></mxCell>"#
        );
    }
    xml.push_str("</root></mxGraphModel></diagram></mxfile>");
    xml
}

#[test]
#[ignore = "timing: run in release, see the module docs"]
fn three_hundred_cells() {
    let input = diagram(15, 10, 150);
    let opts = Options::default();
    let mut times = Vec::new();
    for _ in 0..11 {
        let start = Instant::now();
        let pages = convert(input.as_bytes(), &opts).expect("the diagram decodes");
        for page in &pages {
            let _ = raster(&page.scene, &RasterOptions::default());
            assert!(
                page.scene
                    .diagnostics
                    .iter()
                    .all(|d| d.code != DiagnosticCode::EdgeUnrouted),
                "{:?}",
                page.scene.diagnostics
            );
        }
        times.push(start.elapsed());
    }
    times.sort();
    let median = times[times.len() / 2];
    println!("300 cells: median {median:?}, fastest {:?}", times[0]);
    assert!(median < Duration::from_millis(100), "{median:?}");
}
