# Roadmap

drawtui reaches 0.1.0 in eight phases, each closed by a gate and a review before the next one starts. Phase 3 gives the first usable output, and phases 4, 5 and 6 each need only phase 3, so their order can change. There are no dates.

Tick a task when its change merges, and update the tracker when a phase changes state. Q numbers refer to the [decisions](architecture.md#decisions) in architecture.md.

## Phase graph

```
                           ┌───────────────────────┐
                           │ 0. Skeleton           │
                           └───────────┬───────────┘
                                       ▼
                           ┌───────────────────────┐
                           │ 1. Decode and parse   │
                           └───────────┬───────────┘
                                       ▼
                           ┌───────────────────────┐
                           │ 2. Resolve            │
                           └───────────┬───────────┘
                                       ▼
                           ┌───────────────────────┐
                           │ 3. Boxes on screen    │  first usable output
                           └───────────┬───────────┘
            ┌──────────────────────────┼──────────────────────────┐
            ▼                          ▼                          ▼
┌───────────────────────┐  ┌───────────────────────┐  ┌───────────────────────┐
│ 4. Connections        │  │ 5. Widget and viewer  │  │ 6. JSON and PNG       │
└───────────┬───────────┘  └───────────┬───────────┘  └───────────┬───────────┘
            └──────────────────────────┼──────────────────────────┘
                                       ▼
                           ┌───────────────────────┐
                           │ 7. Release 0.1.0      │
                           └───────────────────────┘
```

Each arrow is a dependency. The gate that closes each phase is listed under it below.

## Tracker

| Phase | Needs | Deliverable | Status |
| --- | --- | --- | --- |
| 0. Skeleton | nothing | A workspace that builds on native and wasm32 | Done |
| 1. Decode and parse | 0 | `drawtui dump FILE` lists each page's cells | Done |
| 2. Resolve | 1 | `drawtui dump --model` prints the resolved diagram | Done |
| 3. Boxes on screen | 2 | `drawtui FILE` prints boxes, labels and colours | Done |
| 4. Connections | 3 | Complete diagrams, with lines and arrows routed around boxes | Done |
| 5. Widget and viewer | 3 | `drawtui-ratatui` and `drawtui view FILE`, with scrolling and hit-testing | Done |
| 6. JSON and PNG | 3 | `--format json` and `--format png` | In progress: JSON done, PNG next |
| 7. Release 0.1.0 | 4, 5, 6 | 0.1.0 on crates.io; repository public | Not started |

## Phases

Each phase is a branch, reviewed and merged when its gate passes.

### Phase 0. Skeleton

A workspace that builds everywhere, with every safety net in place before the first feature.

- [x] Cargo workspace: `drawtui-core`, `drawtui-ratatui`, `drawtui-png` and the `drawtui` binary; edition 2024, MSRV 1.99
- [x] Public API stubs: `convert`, `raster`, `Scene`, `Grid` and the options types, all `#[non_exhaustive]` (Q11)
- [x] CI: fmt, clippy and tests on native; core and widget built for wasm32; gzipped Wasm size reported
- [x] Licence files (MIT and Apache-2.0); README stub with the draw.io disclaimer
- [x] `corpus/` with a first file, the `insta` snapshot harness, a `cargo-fuzz` target stub

Gate: CI green on native and wasm32.

### Phase 1. Decode and parse

Any `.drawio` or `.drawio.svg` file becomes a list of cells, or a clear error.

- [x] Container sniffing: `<mxfile>`, a bare `<mxGraphModel>`, the `content` attribute of a `.drawio.svg` (Q3)
- [x] Compressed pages: base64, raw inflate, URL-decoding, under size limits
- [x] `roxmltree` parse into `Document`: cells, geometry, points, `<object>` wrappers, split style strings
- [x] `Limits` and their diagnostics; duplicate ids, missing parents, parent cycles
- [x] `drawtui dump FILE`
- [x] Fuzz target over decode and parse
- [x] Corpus: plain, compressed, SVG, multi-page and malformed files

Gate: every corpus file parses, and a 10-minute fuzz run finds no panic.

### Phase 2. Resolve

The diagram as draw.io means it: absolute pixels, complete styles, typed shapes, styled labels.

- [x] Bundled copy of draw.io's default styles and named styles
- [x] Absolute geometry through groups, containers, swimlanes and layers; hidden cells skipped
- [x] Shape kinds with fallbacks (Q5); image placeholders
- [x] HTML labels to markdown-style lines and styled spans (Q4); `%name%` placeholders
- [x] Colours, plus the adaptive colour settings as the XML stores them, confirmed from draw.io's source (Q10)
- [x] Connection endpoints, connection points, waypoints and edge labels
- [x] `drawtui dump --model`

Gate: unit tests per style key and per HTML tag; expected diagnostics for every corpus file.

### Phase 3. Boxes on screen

The first usable output: boxes, labels and colours in the terminal.

- [x] Compress fit with snapping (Q6); `--fit scale`
- [x] Optional `--max-width` (Q7)
- [x] Label wrapping by grapheme and display width; alignment; truncation marker
- [x] Raster: fills, borders, labels; glyph profiles `Ascii`, `Unicode` and `Latin1Box`
- [x] Colour rules and `--theme` (Q10)
- [x] Text and ANSI writers, colour depth detection, `drawtui FILE`
- [x] Property tests: order, alignment and containment survive the fit

Gate: snapshots of every corpus file in all three glyph profiles, and the property tests pass.

### Phase 4. Connections

Complete diagrams: lines and arrows routed around boxes and labels.

- [x] Ports: mapped connection points, or the side facing the other end
- [x] `Router` trait and the grid router: A\*, costs for bends, crossings and shared lanes, waypoints as fixed points, a work cap per edge (Q8)
- [x] Line canvas: per-cell directions and weight, resolved to junction glyphs; `┼` at crossings (Q9)
- [x] Arrowheads per glyph profile; dashed lines
- [x] Edge labels placed along their routes
- [x] Performance targets measured, then revised (Q16)

Gate: no line crosses a box anywhere in the corpus, and the worst file stays under the router's work cap.

### Phase 5. Widget and viewer

Scroll through any diagram, and know what is under the mouse.

- [x] `SceneView` stateful widget: scrolls on both axes and copies only the visible window
- [x] `item_at(state, position)` hit-testing (Q15)
- [x] `drawtui view FILE`: a full-screen viewer with keyboard and mouse scrolling and page switching (Q7)
- [x] Widget built and linked for wasm32 by `tools/wasm-widget`. It needs no `critical-section`: only apps that turn on ratatui's `layout-cache` must add it, with its `std` feature

Gate: `view` runs on every corpus file, and the widget builds for wasm32.

### Phase 6. JSON and PNG

Proof that the Scene serves outputs other than a terminal.

The phase ships as two branches, 6a for JSON and 6b for PNG, so JSON can merge while the font is chosen. It is done when both have merged.

- [x] 6a: `serde` on the Scene, the Grid and the diagnostics, in a shape for any language; `--format json`
- [ ] 6b: PNG exporter: a bundled monospace font under MIT or Apache-2.0, not OFL (Q17); box, block and braille glyphs drawn as shapes; `--format png` (Q13)

Gate: the JSON round-trips, and every corpus PNG is checked by eye.

### Phase 7. Release 0.1.0

Public, documented and installable.

- [ ] README: what it does, the fidelity contract, the draw.io disclaimer, screenshots
- [ ] docs.rs documentation and an example for every public type
- [ ] A local run on private real-world diagrams, never committed, and fixes for what it finds (Q19)
- [ ] Each crate's package carries `LICENSE-MIT`, `drawtui-core`'s also `LICENSE-APACHE` for the bundled stylesheet, and `drawtui-png`'s the bundled font's licence and notice (Q17)
- [ ] Repository made public; crates published in dependency order (Q18)

Gate: `cargo install drawtui` works on a clean machine.

## After 0.1.0

The decisions deferred these on purpose; none of them blocks 0.1.0.

- draw.io's own routing algorithms as a second router, picked with `--router` (Q8)
- `.drawio.png` input (Q3)
- Real outlines for ellipses, diamonds and cylinders (Q5)
- `Model` and `Document` opened to other developers (Q11)
- An npm package, under a name other than `drawtui`, which npm already has (Q1, Q14)
