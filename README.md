# drawtui

Render draw.io diagrams in the terminal.

drawtui is not made or endorsed by draw.io Ltd. It reads files saved by draw.io, and names draw.io only to say so.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="https://raw.githubusercontent.com/GameboyColor32/drawtui/HEAD/docs/images/example-light.png">
  <img alt="A diagram of a browser, a backend with an API, a queue and a worker, and a Postgres database, drawn in box-drawing characters with coloured fills and labelled arrows" src="https://raw.githubusercontent.com/GameboyColor32/drawtui/HEAD/docs/images/example.png">
</picture>

[`docs/images/example.drawio`](https://github.com/GameboyColor32/drawtui/blob/HEAD/docs/images/example.drawio), drawn by `drawtui example.drawio --format png`. In a terminal the same characters show in your font and colours.

## What it does

drawtui reads `.drawio` and `.drawio.svg` files and draws each page with terminal characters: boxes, labels and colours, and the lines and arrows between them, routed around the boxes.

It keeps the author's layout. Text decides the size, so only the columns and rows a label needs grow, and what is left of a box in draw.io stays left of it, aligned shapes stay aligned, and a container still holds its children.

It is a converter, not an editor: it reads a file and draws a picture. It never fetches anything, never follows a link, and never lays a diagram out again.

## Install

```sh
cargo install drawtui
```

drawtui needs Rust 1.99 or later to build. A font with box-drawing characters shows it best; `--glyphs ascii` works in any font.

## Use

```sh
drawtui diagram.drawio                        # print the first page
drawtui diagram.drawio --page all             # every page, each under its name
drawtui diagram.drawio --max-width 100        # fit within 100 columns
drawtui view diagram.drawio                   # scroll with the keys or the mouse; ? lists the keys
drawtui diagram.drawio --format json          # the layout, for other programs
drawtui diagram.drawio --format png > out.png # an image, as above
cat diagram.drawio | drawtui -                # read from stdin
```

| Option | Values | Default |
| --- | --- | --- |
| `--page` | a page number from 1, or `all` | `1` |
| `--max-width` | a number of columns | none: the drawing takes the width its text needs |
| `--fit` | `compress`: only the columns and rows text needs grow; `scale`: one uniform scale, labels cut to fit | `compress` |
| `--glyphs` | `unicode`, `ascii`, or `latin1box` for fonts with only Latin-1 and box drawing | `unicode` |
| `--theme` | `dark` or `light`, the terminal's background | `dark` |
| `--color` | `auto`, `always` or `never`; `auto` follows `NO_COLOR`, `COLORTERM` and `TERM` | `auto` |
| `--format` | `ansi`, `text`, `json` or `png` | `ansi` |
| `--diagnostics` | list on stderr what was drawn differently or left out, not just a count | off |

`drawtui view` takes the same drawing options. It exits with 0 on success, 1 when a file cannot be read or decoded, and 2 on a usage error.

## Fidelity

drawtui promises three levels. Anything outside them is out of scope, not a bug.

- **Guaranteed**: every visible shape and edge is drawn or listed in the diagnostics. An arrow from A ends at B. Every label is shown in full, or its truncation is reported. Left, right, above, below and alignment between shapes are kept. The same file and options give the same output on every platform.
- **Best effort**: proportions and spacing, routes close to the author's waypoints, colours after reduction to what the terminal shows, and where edge labels sit.
- **Not supported**: rotation, flips, gradients, shadows, opacity, sketch style, font sizes and custom fonts, curves and diagonals (drawn at right angles), maths (shown as its LaTeX source), editing and automatic layout. A file that uses them still renders, with one diagnostic per kind of property ignored.

Rectangles and rounded rectangles draw as boxes, ellipses as rounded boxes, and every other shape, from a rhombus to a cloud stencil, as a box with its label and a `shape-fallback` diagnostic. Images become placeholders. Labels written in HTML show the way markdown would: bold, italic, underline, strikethrough, colour, headings and lists.

Known limitations:

- Where no free lane exists, parallel edges share cells and look like one line. A crossing and a rare four-way join both show as `┼`.
- To avoid crossing other lines, a route can take a long way round, along the edge of the page.
- An edge's line does not widen the gap it runs through, so a long edge label between two close boxes moves beside the line.
- Tables draw a border per cell, so inner borders can look doubled.
- Emoji and some CJK text can misalign where the terminal's width table differs from the one drawtui uses. In PNG images, characters the bundled font lacks show as hollow boxes.

The design, and why it is this way, is in [docs/architecture.md](https://github.com/GameboyColor32/drawtui/blob/HEAD/docs/architecture.md).

## As a library

| Crate | What it is |
| --- | --- |
| [`drawtui`](https://crates.io/crates/drawtui) | The command line: prints a diagram, or opens it in a scrolling viewer |
| [`drawtui-core`](https://docs.rs/drawtui-core) | The converter, from file to a Scene of cells and a Grid of glyphs; builds for WebAssembly |
| [`drawtui-ratatui`](https://docs.rs/drawtui-ratatui) | A ratatui widget that scrolls a diagram and reports what is under a cell |
| [`drawtui-png`](https://docs.rs/drawtui-png) | Draws the Grid as a PNG image, in a bundled font |

```rust
use drawtui_core::{Options, RasterOptions, convert, raster, write_text};

let input = std::fs::read("diagram.drawio")?;
for page in convert(&input, &Options::default())? {
    let grid = raster(&page.scene, &RasterOptions::default());
    print!("{}", write_text(&grid));
}
```

`convert` returns one Scene per page: shapes, edges and labels in cell coordinates, each with its draw.io id. `raster` paints a Scene into a Grid of glyphs and colours, which the writers, the widget and the PNG exporter read. Everything is pure: no file system, terminal or clock, so the core runs in a browser too.

## Licence

Licensed under the MIT licence ([LICENSE-MIT](https://github.com/GameboyColor32/drawtui/blob/HEAD/LICENSE-MIT)).

One file is not ours: `crates/core/src/resolve/default-styles.xml` is a copy of draw.io's default stylesheet, Copyright JGraph Ltd, under the Apache License, Version 2.0 ([LICENSE-APACHE](https://github.com/GameboyColor32/drawtui/blob/HEAD/LICENSE-APACHE)). Its source is recorded at the top of `crates/core/src/resolve/style.rs`. That is why `drawtui-core`'s licence is `MIT AND Apache-2.0`.

`crates/png/fonts/DroidSansMono.ttf` is Droid Sans Mono, Copyright The Android Open Source Project, also under the Apache License, Version 2.0; `crates/png/fonts/NOTICE` is its notice, and its source is recorded at the top of `crates/png/src/font.rs`. That is why `drawtui-png`'s licence is `MIT AND Apache-2.0` too.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you shall be licensed under the MIT licence, without any additional terms or conditions.
