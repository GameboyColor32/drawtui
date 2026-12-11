# drawtui: architecture, scope and decisions

## Summary

drawtui turns a draw.io diagram into a drawing made of terminal character cells. It is a converter, not an editor: it reads a file and produces a picture.

The project is a core library plus exporters. The core decodes the file, resolves styles and geometry, fits the diagram onto a character grid and returns a **Scene**: shapes, edges and labels in cell coordinates, each tied to its draw.io id. Exporters read only the Scene or its rasterised **Grid**, and turn it into ANSI text, a ratatui widget, JSON or a PNG.

v1 draws rectangles with their colours and labels, and the edges between them (Q2). Every other shape becomes a rectangle and every image a placeholder, so the shape catalogue cannot grow the project. The [decisions](#decisions) at the end record why the design is this way. [roadmap.md](roadmap.md) turns the plan into phases with tasks and gates.

## Scope of v1

v1 renders rectangles, colours, labels and edges. Everything else falls back to a rectangle, or is skipped and reported.

| draw.io feature | v1 output |
| --- | --- |
| Rectangle, rounded rectangle | Border in box-drawing characters (rounded corners when `rounded=1`), fill colour, label inside |
| Text cell (`text` style) | Label only, no border |
| Ellipse, circle | Rounded rectangle (Q5) |
| Any other shape: rhombus, cylinder, cloud, AWS and other stencils | Rectangle with its label; diagnostic `shape-fallback` |
| Image (`shape=image` or an `image=` style) | Dashed rectangle showing the cell's label, or `[image]` when it has none; never fetched |
| Group | Invisible; only offsets its children |
| Container | Rectangle drawn around its children |
| Swimlane | Rectangle with its title in a header row; vertical titles are laid horizontally |
| Table (`shape=table`) | Its rows and cells as plain rectangles |
| Label | HTML rendered as markdown-style text (Q4), wrapped by display width; `fontStyle` gives bold, italic, underline, strikethrough |
| Colours | Stroke, fill, font and page background, in light and dark versions as the page's adaptive colours setting gives them (Q10), reduced to what the output supports |
| Edge | Orthogonal route on the cell grid through the author's waypoints; dashed when `dashed=1`; one arrowhead glyph for every arrow type |
| Edge label | Placed along its route; dropped with a diagnostic when no cell is free |
| Pages | One Scene per page |
| Layers, hidden cells | Hidden layers and `visible=0` cells are skipped |
| Links, tooltips, custom properties | Kept in the Scene as data; never drawn or followed |

Out of scope: rotation other than 0, flips, gradients, shadows, opacity, sketch style, font sizes (all text is one cell tall), custom fonts, curves and diagonals (drawn orthogonal), math (shown as its LaTeX source), editing and automatic layout. A file that uses them still renders, with one diagnostic per kind of ignored property.

## Text decides the size, not the drawing

In draw.io the geometry is fixed and text adapts to it. In a terminal each character is one cell, so the geometry must adapt to the text. Scaling alone either cuts labels or makes the drawing wider than the terminal.

Example: a 120×40 px box labelled "Authentication service" holds its 22 characters on one line in draw.io. At 8×16 px per cell it becomes 15×2.5 cells, but the label needs 26 columns (22 + 2 border + 2 padding) and 3 rows. Cells are also about twice as tall as wide, so x and y scale separately; the ratio is an option, default 2.0.

Four ways to fit (Q6 picks one):

- **A. Uniform scale, then wrap and truncate.** + Positions stay proportional; simplest. − Labels get cut; small boxes become unreadable.
- **B. Uniform scale large enough for every label.** + Every label is whole. − One long label inflates the whole diagram, often past the terminal's width.
- **C. Compress: a separate monotonic mapping per axis.** + Keeps order, alignment, containment and straight horizontal or vertical segments; empty space shrinks; text fits. − Proportions distort and diagonals bend; needs a small solver.
- **D. Re-layout from the connections only**, as mermaid-text does. + Always clean. − Discards the author's layout, which is why people use draw.io.

Example: three boxes drawn side by side, each 80 px wide, the middle one labelled "Authentication". With A, every size is divided by the same factor and the long label is cut:

```
┌────────┐  ┌────────┐  ┌────────┐
│  Web   │  │ Authe… │  │   DB   │
└────────┘  └────────┘  └────────┘
```

With C, only the columns under the long label grow; the other boxes keep their size and alignment:

```
┌────────┐  ┌────────────────┐  ┌────────┐
│  Web   │  │ Authentication │  │   DB   │
└────────┘  └────────────────┘  └────────┘
```

With B, every box and every gap grows to fit "Authentication", so a large diagram ends up several screens wide. With D, the boxes are rearranged automatically and no longer look like the drawing.

Recommendation: C by default, A behind `--fit scale`.

### How compress works

1. Collect the left and right x of every visible vertex, plus each waypoint or loose edge end in empty space, outside every vertex on that axis. Merge values closer than the snap tolerance (default 5 px, half of draw.io's default grid), except that a box's right edge never merges into its own left edge, and a box's edge never merges with an edge inside it, so a child 3 px inside its container's edge stays inside, at least a cell in from the border. Edges flush with each other, or outside each other, still merge.
2. Sort them. Each gap between two neighbouring values is a column band, as wide as the gap once scaled (8 px per column), and at least 1 cell. Widths are rounded cumulatively, so proportions hold across many bands.
3. Each vertex spans a run of bands and needs room for its label: the longest line for a label that does not wrap, the longest word for one that does, plus padding and borders (4 columns for a bordered box). A shortfall is spread evenly over its bands, from the left, narrowest vertices first, so a container grows only for what its children did not already give it.
4. Labels wrap to the final widths. Rows are built the same way on y, at 16 px per row, each vertex needing its line count plus its borders; a swimlane's header is a band of its own.
5. Points between two values map linearly within their band, so a waypoint at the middle of a box stays at its middle row or column, and one between two boxes keeps a lane of its own.

The new x depends only on the old x, and y only on y. So aligned shapes stay aligned, left stays left, and a horizontal segment stays horizontal. Cell rectangles are half-open, so two boxes that touch in draw.io sit side by side, each with its own border.

When a maximum width is set (Q7, off by default) and the result exceeds it, the stage tries, in order, until one fits: coarser scales (up to 128 px per column), every band one cell, every label wrapped to its longest word, then labels cut to a common width with `label-truncated`. If even that is too wide, the page is drawn at its narrowest with `width-exceeded`. A page larger than the limits (`u16` columns or rows, or `max_output_cells`) is tried the same way on both axes, and is left empty with `limit-exceeded` if it still does not fit.

## Architecture

The core is five pure functions in a row, and exporters read only the last two outputs: the Scene and the Grid. No stage touches the file system, the terminal or the clock, so the same core runs in the CLI, in a ratatui app and in a browser through WebAssembly.

```
         ┌────────┐  ┌───────┐  ┌─────────┐  ┌────────┐  ┌────────┐
 bytes ─▶│ decode │─▶│ parse │─▶│ resolve │─▶│ layout │─▶│ raster │
         └────────┘  └───────┘  └─────────┘  └───┬────┘  └───┬────┘
           MxFile    Document      Model         │ Scene     │ Grid
                                                 │           ├──▶ text and ANSI writers
                                                 │           ├──▶ PNG
                                                 │           └──▶ SceneView, to paint
                                                 ├──▶ JSON
                                                 └──▶ SceneView, to hit-test
```

JSON reads the Scene, the writers and PNG read the Grid, and the widget reads both: the Grid to paint, the Scene to answer hit-tests. The `drawtui` binary wires them together: it prints through the writers, JSON or PNG, and `drawtui view` runs the widget.

1. **decode**: bytes → `MxFile`, the pages as XML, decompressed.
2. **parse**: a page → `Document`, the mxCells exactly as written: ids, parents, style strings, geometry.
3. **resolve**: `Document` → `Model`, in pixels: absolute geometry, styles merged with draw.io's defaults, typed shapes, rich labels, colours.
4. **layout**: `Model` → `Scene`, in cells: fitted rectangles, routed edges, placed labels.
5. **raster**: `Scene` → `Grid`: one glyph, colour pair and owner per cell.

Exporters choose their input. JSON and the widget's hit-testing need meaning, so they read the Scene. The text and ANSI writers, PNG and the widget's painting need only what each cell shows, so they read the Grid. An exporter never reads the Model or the XML: if it needs something, the Scene gains a field.

## Core stages

Each stage degrades instead of failing. Only undecodable input is an error; everything else becomes a diagnostic.

### decode

- Sniffs the container: `<mxfile>`, a bare `<mxGraphModel>`, an SVG whose `content` attribute holds the mxfile; PNG input comes after v1 (Q3).
- Each `<diagram>` either contains `<mxGraphModel>` directly, or text that is base64 of raw deflate of the URL-encoded XML. decode reverses those three steps.
- Checks input size, decompressed size and page count against the limits before allocating.

### parse

- Uses `roxmltree`, so entities are never expanded: a DTD is accepted only when the text contains no `<!ENTITY`, the only way to declare one. draw.io's SVG exports carry a `<!DOCTYPE svg PUBLIC ...>` naming the external SVG DTD, which is never loaded. The check covers the whole text, comments included, so no quoting trick can hide a declaration.
- Reads each `mxCell` (id, parent, value, style, vertex, edge, source, target, visible), its `mxGeometry` (x, y, width, height, relative) and its `mxPoint` children (source and target points, waypoints, offset).
- `<object>` and `<UserObject>` wrappers carry the label and custom properties.
- Splits style strings: leading tokens without `=` are named styles (`text`, `ellipse`, `swimlane`); the rest are `key=value` pairs.
- Keeps document order, which is draw.io's paint order. Duplicate ids, missing parents and parent cycles drop the cell with a diagnostic.

### resolve

- Merges each style over a bundled copy of draw.io's default stylesheet and named styles, so a missing key means what it means in draw.io. As in draw.io, a style that starts with `;` skips the default style, `key=none` removes a key, and `inherit` takes the parent's value, or removes the key when the parent has none.
- Walks the tree iteratively, in paint order, to turn relative coordinates into absolute pixels: a child of a vertex is offset by its parent, and a `relative=1` vertex is placed at a fraction of its parent's size plus its offset.
- Skips hidden layers, `visible=0` cells, the children of collapsed containers, and the descendants of all three.
- Classifies each vertex: `Rect`, `Rounded`, `Text`, `Image`, `Container`, `Swimlane`, or `Fallback` with the original shape name. A rectangle with neither border nor fill is `Text`; ellipses are `Rounded` (Q5); a table row draws nothing.
- Builds labels: `%name%` placeholders from the cell, then its ancestors, then the page (`%page%`, `%pagenumber%`, `%pagecount%`); dates stay as written, because the core reads no clock. HTML becomes markdown-style lines and styled spans (Q4), with entities decoded, unknown tags stripped with their text kept, and control characters dropped so a label cannot send terminal escapes.
- Parses colours as CSS: hex, `rgb()`, the CSS named colours, `light-dark()`, `var()` with a fallback; `none` and `transparent` are no colour; `default` follows the terminal. Each explicit colour gets its light and dark versions (Q10). An unknown value becomes the default colour, with `invalid-color`.
- Resolves edges. Each end is a vertex, with the connection point from `exitX`, `exitY`, `exitDx`, `exitDy` (and `entry` for the target) when both X and Y are set; another edge, which layout joins at its route; or a loose point. An end inside a collapsed or hidden cell moves to its nearest visible ancestor, as draw.io's `getVisibleTerminal` does. A missing end is drawn loose when the file stores a point for it, and the edge is skipped otherwise, with `missing-terminal` either way.
- Collects each edge's labels: its own value, and each visible child with `relative=1` geometry, positioned as draw.io does: a fraction from -1 to 1 along the route, a distance across it, and an offset. A cell nested inside an edge label is skipped with `unsupported-parent`.
- Counts the properties v1 ignores (rotation, flips, gradients, shadows, opacity, sketch, glass, curved edges, and the page's shadow and math settings) and reports each kind once per page.

### layout

1. **Fit**: compress or scale gives every vertex a cell rectangle, and a mapping for any other point.
2. **Labels**: wrap by word, then by grapheme cluster, by display width (`unicode-segmentation`, `unicode-width`), and align per `align` and `verticalAlign`. A label that still does not fit is reported with `label-truncated` and kept whole in the Scene; raster cuts it with the profile's marker, since the marker's width depends on the profile.
3. **Ports**: an edge end on a vertex sits on its border. A connection point fixes the cell: on the side nearest the point, at the point's place along it. Otherwise any border cell but the corners will do, each costing its distance from the middle of its side, so the router picks the side and the cell, and parallel edges spread along a side. A loop leaves on the right and comes back on top. An end on another edge joins its route, three cells or more from that route's ends; a loose end sits at its fitted point, moved out of any box it falls in. The arrowhead takes the cell just outside the border.
4. **Routing** (Q8): orthogonal A\* on the grid, behind a Router trait so draw.io's own routers can be added later as a setting. Each step costs 1, plus 3 for a turn, 10 for crossing another edge, 20 for running along one, 20 for each cell of a container's border, and 1 next to a box, so lines keep to the middle of a gap, except between two waypoints, where the author put the line. A swimlane's header counts as border, but a step across it, toward or away from the body, costs nothing more, so crossing a header beside its title costs one border, as a wall does, while running along it costs every cell. Boxes and the text of node labels are obstacles, except the inside of the containers around the edge's ends, whose borders the route crosses; the empty part of a label's area is not. Mapped waypoints are via-points, and where legs through them meet a cell twice, the loop between is cut, so a route never crosses itself. Each edge has a work cap, and the page 32 times that; an edge without a route within them is drawn straight with `edge-unrouted`. Routes may use two rows and columns around the page, which then grows.
5. **Edge labels**: at their place along the route, pushed across it and by their offset, centred on the line. A label may cover its own line where it runs straight, but no corner, junction, arrowhead, other line, box, label, or the area of a node's label, such as a swimlane's header; else it takes the nearest free cells, up to 6 away, else it is dropped with `label-dropped`.

Edges route in document order, those ending on another edge last, with fixed tie-breaks, so the result is deterministic.

### raster

- Paints in order: fills, then borders and edges into a line canvas, then arrowheads, then labels on top. A fill covers the border cells too, so a filled box reads as one block of colour. An edge meets the border it leaves in a junction glyph (`├ ┬`), and stops one cell short of an arrowhead.
- The line canvas stores, per cell, which of the four directions a line leaves in and its weight. A lookup table turns that into the right junction glyph (`┼ ┬ ├`); crossings follow Q9.
- Glyphs come from the chosen profile. Colours stay `Default` or RGB until an exporter reduces them.
- Every cell records which Scene item painted it, for hit-testing.

### Diagnostics

`Diagnostic { severity, code, cell_id, message }`, with stable codes such as `shape-fallback`, `label-truncated`, `rotation-ignored`, `edge-unrouted` and `limit-exceeded`. Decode and parse add `page-undecodable`, `missing-id`, `duplicate-id`, `missing-parent`, `parent-cycle` and `invalid-number`; resolve adds `invalid-color`, `property-ignored`, `missing-terminal` and `unsupported-parent`; layout adds `width-exceeded` and `label-dropped`. Severity is `Warning` when an element is drawn differently, and `Error` when it is missing from the output; the conversion succeeds either way. The CLI prints a one-line count to stderr, and the full list with `--diagnostics`.

## Data model and public API

The public surface is two functions, `convert` and `raster`, plus the `Scene` and `Grid` types and their options (Q11). `Model` and `Document` stay internal, each in its own module, so a later release can open them without redesign. Every public struct and enum is `#[non_exhaustive]`, so fields, variants and settings can be added without breaking users; options are built from `Default` plus setters. The Scene, the Grid and the diagnostics derive `serde` behind a `serde` feature, in the shape [JSON](#json) describes, and use `Vec` rather than maps, so order is stable.

One function sits outside that promise: `dump`, `#[doc(hidden)]`, returns the parsed cells as text for `drawtui dump`. It returns text rather than `Document`, so the CLI can list what was parsed while `Document` stays internal, and its format may change in any release. `dump_model` does the same for the Model, for `drawtui dump --model`.

```rust
// Public. Pure: no I/O, no clock, no randomness.
pub fn convert(input: &[u8], opts: &Options) -> Result<Vec<PageScene>, DecodeError>;
pub fn raster(scene: &Scene, opts: &RasterOptions) -> Grid;

// Internal stages, one module each, ready to open later (Q11).
pub(crate) fn decode(input: &[u8], limits: &Limits) -> Result<MxFile, DecodeError>;
pub(crate) fn parse(page: &RawPage, limits: &Limits) -> (Document, Vec<Diagnostic>);
pub(crate) fn resolve(doc: &Document) -> (Model, Vec<Diagnostic>);
pub(crate) fn layout(model: &Model, opts: &LayoutOptions, limits: &Limits) -> (Scene, Vec<Diagnostic>);

// The writers, for the CLI and anyone printing a Grid.
pub fn write_text(grid: &Grid) -> String;
pub fn write_ansi(grid: &Grid, depth: ColorDepth) -> String; // None | Ansi16 | Ansi256 | TrueColor
impl ColorDepth { pub fn reduce(self, color: Color) -> AnsiColor; } // the colour write_ansi shows
pub enum AnsiColor { Default, Standard(u8), Indexed(u8), Rgb(u8, u8, u8) } // for other writers, such as the widget

#[non_exhaustive]
pub struct Options { pub limits: Limits, pub layout: LayoutOptions }

#[non_exhaustive]
pub struct LayoutOptions {
    pub fit: Fit,               // Compress (default) | Scale { px_per_col: f32 }
    pub router: RouterKind,     // Grid (default); draw.io's routers later (Q8)
    pub cell_aspect: f32,       // cell height / width, default 2.0
    pub snap_px: f32,           // boundaries closer than this merge, default 5.0
    pub max_width: Option<u16>, // off by default (Q7)
}

#[non_exhaustive]
pub enum RouterKind { Grid }

pub(crate) trait Router {      // one implementation per RouterKind
    fn route(&mut self, edge: &EdgeRequest, obstacles: &Obstacles) -> Option<Vec<Point>>;
}

#[non_exhaustive]
pub struct RasterOptions {
    pub glyphs: GlyphProfile,   // Ascii | Unicode | Latin1Box
    pub theme: Theme,           // Dark (default) | Light (Q10)
}

pub struct PageScene { pub name: String, pub scene: Scene }

#[non_exhaustive]
pub struct Scene {
    pub schema: u32,            // bumped when the JSON shape breaks
    pub size: Size,             // columns x rows
    pub background: Color,
    pub items: Vec<Item>,       // paint order
    pub diagnostics: Vec<Diagnostic>,
}

#[non_exhaustive]
pub enum Item { Node(Node), Edge(Edge) }

#[non_exhaustive]
pub struct Node {
    pub id: String,             // draw.io mxCell id
    pub kind: NodeKind,         // Rect | Rounded | Text | ImagePlaceholder | Container | Swimlane { header: Rect }
    pub rect: Rect,             // in cells
    pub border: Option<Stroke>,
    pub fill: Option<Color>,
    pub label: Option<Label>,
    pub source_shape: String,   // original draw.io shape, e.g. "rhombus"
    pub link: Option<String>,   // data only, never followed
    pub properties: Vec<(String, String)>, // custom properties from <object>
}

#[non_exhaustive]
pub struct Edge {
    pub id: String,
    pub source: Option<String>, // the node or edge it starts at; None when loose
    pub target: Option<String>,
    pub path: Vec<Point>,       // ends and corners, in cells; an end on a node is on its border
    pub stroke: Option<Stroke>, // None: the line is hidden but its labels show
    pub start: Marker,          // None | Arrow
    pub end: Marker,
    pub labels: Vec<Label>,     // its own, then its label children
}

pub struct Label { pub rect: Rect, pub lines: Vec<Vec<Span>>, pub align: Align } // full text; raster cuts it
pub struct Span { pub text: String, pub style: TextStyle, pub kind: SpanKind } // style: modifiers, fg, link
pub enum SpanKind { Text, Rule, Separator } // list markers are text; <hr> and table cells are drawn per profile
pub enum Align { Left, Center, Right }
pub struct Stroke { pub color: Color, pub weight: Weight, pub dashed: bool } // Light | Heavy
pub enum Color {                // the Grid holds only Default and Rgb
    Default,
    Rgb(u8, u8, u8),
    Adaptive { light: (u8, u8, u8), dark: (u8, u8, u8) }, // raster picks one per theme (Q10)
}

#[non_exhaustive]
pub struct Grid { pub width: u16, pub height: u16, pub cells: Vec<GridCell> }
pub struct GridCell {
    pub symbol: String,         // one grapheme; "" on the second half of a wide one
    pub fg: Color,
    pub bg: Color,
    pub modifiers: Modifiers,
    pub owner: Option<u32>,     // index into scene.items, for hit-testing (Q15)
}
```

The sketch leaves out attributes and derives. Every public type is `#[non_exhaustive]`, including the small ones above. Other crates cannot build such a type with a struct literal, so the value types (`Rect`, `Point`, `Size`) have `new`, `Grid` has `new(width, height)`, and the rest start from `Default` and assign fields. `GridCell` and `TextStyle` share one `Modifiers` bit set, whose bits match draw.io's `fontStyle`.

Before 1.0, breaking changes ship in minor versions, and `schema` is bumped whenever the JSON shape changes.

## Exporters

v1 has five ways out of the core, plus the CLI.

| Exporter | Reads | Output | Lives in |
| --- | --- | --- | --- |
| Text writer | Grid | Plain string with no escapes; also what snapshot tests compare | `drawtui-core` |
| ANSI writer | Grid | String with SGR colour codes, reduced to truecolor, 256, 16 or no colours | `drawtui-core` |
| JSON | Scene | The Scene through `serde`, for any language | `drawtui-core`, `serde` feature; the CLI writes it with `serde_json` |
| ratatui widget | Grid, Scene | `SceneView`, a `StatefulWidget` that scrolls the Grid on both axes; `item_at(state, position)` returns the Scene item under a cell | `drawtui-ratatui` |
| PNG | Grid | The Grid drawn in Droid Sans Mono, which the crate bundles; box drawing, blocks, braille, arrows and arrowheads drawn as shapes, so lines always join | `drawtui-png` |
| CLI | all of the above | `drawtui FILE [--page N\|all] [--max-width N] [--fit compress\|scale] [--glyphs ascii\|unicode\|latin1box] [--theme dark\|light] [--color auto\|always\|never] [--format ansi\|text\|json\|png] [--diagnostics]` prints; `drawtui view FILE [--page N]` takes the same drawing options and opens a scrolling viewer (Q7) | `drawtui` binary |

The CLI detects colour support from whether stdout is a terminal, `NO_COLOR` (no colour, styles kept), `COLORTERM` (`truecolor` or `24bit`) and `TERM` (`dumb` for none, `*256color*` for 256 colours, else 16); `--color` overrides the detection, and `--format text` drops escapes entirely. It exits with 0 on success, 1 when a file cannot be read or decoded, and 2 on a usage error such as a page that does not exist.

### JSON

`drawtui FILE --format json` writes a JSON array of the chosen pages, even for one, each `{"name": ..., "scene": ...}`. The Scene is the layout's, so `--max-width` and `--fit` change it, while glyphs, theme and colour apply only when rastering and do not. Each Scene carries its own diagnostics; stderr still counts them.

The shape follows the Rust types, field names included, except where the derived shape would be awkward outside Rust:

| Rust | JSON |
| --- | --- |
| `Color` | `"default"`; `"#rrggbb"`, written lowercase and read in either case; `{"light": "#rrggbb", "dark": "#rrggbb"}` for `Adaptive` |
| `Item`, `NodeKind` | An object with a `"type"`: `{"type": "node", "id": ...}`, `{"type": "image-placeholder"}`, `{"type": "swimlane", "header": {...}}` |
| `Marker`, `Align`, `SpanKind`, `Weight`, `Severity`, `DiagnosticCode` | Kebab-case names, such as `"arrow"`, `"center"`, `"heavy"` and `"edge-unrouted"`; diagnostic codes as the CLI prints them |
| `Modifiers` | A list of names, in the order `"bold"`, `"italic"`, `"underline"`, `"strikethrough"` |
| `Node::properties` | `[{"key": ..., "value": ...}]`, in document order |
| `Option` | `null`; every field is always present |

`Color::Default` is a string rather than `null` because a fill or border can be `Some(Color::Default)`, the terminal's own colour, which is not the same as no fill. Reading refuses a malformed colour or an unknown modifier, ignores unknown fields, and does not check `schema`. A test in `crates/core/src/json.rs` writes the whole shape out, so a change to it shows in review and comes with a `Scene::SCHEMA` bump.

The Grid serializes the same way, though the CLI never writes it. The options, `DecodeError`, `ColorDepth` and `AnsiColor` do not derive `serde`: they are settings and helpers, not output, and deriving it later breaks nothing.

### PNG

`write_png(&grid, &opts, out)` draws each Grid cell as a block of pixels, 10 by 20 by default, twice as tall as wide as the layout assumes, and writes an 8-bit RGB PNG one row of cells at a time, so memory follows the image's width, not its area. `PngOptions` sets the cell size, from 1 to 256 pixels, and the colours `Color::Default` takes: for `Theme::Dark`, draw.io's dark mode background `#121212` and text `#ededed`; for `Theme::Light`, black on white. A Grid with no cells gives one blank cell, since a PNG cannot be empty.

| Characters | Drawn as |
| --- | --- |
| Text | Droid Sans Mono, scaled so its advance fills the cell's width, with its line centred in the cell's height. Bold thickens the regular outlines by a pixel and italic slants them by about 11°, since the font has one weight; underline and strikethrough sit where the font's tables put them |
| Box drawing, U+2500 to U+257F | Shapes at fixed places in the cell, so lines meet across cells: light lines a tenth of the cell's width and at least one pixel, heavy lines twice that, double lines as the outline of the band they cover; dashes, rounded corners and diagonals |
| Block elements and braille | Halves, eighths, quadrants, shades as an even tint; round braille dots |
| Arrowheads and arrows | `▶ ◀` as triangles across the cell, `▲ ▼` with a stem to the edge their line comes from; also `← ↑ → ↓ ↔ ↕`, small triangles, squares, circles, diamonds and `✓ ✔ ✗ ✘` |
| Anything else the font lacks, such as CJK and emoji | A hollow box, across both cells of a wide character |

Combining marks the font has are drawn over the letter before them. Shapes ignore bold and italic, so a line keeps its weight in a bold label.

`drawtui FILE --format png` writes the image to stdout, and exits with 2 if stdout is a terminal, suggesting a redirect. `--theme` picks the background, and the image is always in full colour, so `--color` does not apply. With `--page all` the pages stack in one image, each under its `== name ==` title line and after a blank line, as the text shows them; a stack beyond `Limits::max_output_cells` exits with 2 and suggests `--page N`.

The font is the Android Open Source Project's Droid Sans Mono, under Apache-2.0 (Q17). It covers Latin, Greek and Cyrillic, but no box drawing, blocks, braille, arrows or geometric shapes, hence the shapes. `crates/png/src/font.rs` records its source and checksum, and `crates/png/fonts/NOTICE` holds its licence. The glyph rasterizer uses no float operation but correctly rounded ones, and the deflate encoders are pure Rust, so the bytes are the same on every platform; snapshot tests compare them.

### The widget

`SceneView::new(&scene, &grid)` borrows a Scene and the Grid raster painted from it; the app converts and rasters once, and each frame copies only the visible window of the Grid. `with_color_depth` reduces colours with `ColorDepth::reduce`, the function `write_ansi` uses, so both show the same colours; `Color::Default` leaves the colour already in the buffer, so the host's colours show through, and `with_style` sets a base style over the whole area. A Grid smaller than the area sits in its top-left corner. Where the window cuts a wide glyph in half, at either edge, its visible half shows blank.

`SceneViewState` holds the scroll offset, the Grid cell shown top left, and remembers the area and Grid size of the last render. `scroll_up`, `scroll_down`, `scroll_left` and `scroll_right` stop at the edges as of that render; `set_offset` keeps any value until the next render brings it within `max_offset`. `cell_at(position)` turns a terminal cell into a Grid cell, and `SceneView::item_at(&state, position)` returns the Scene item that painted it, through the Grid cell's owner, or `None` over empty page and outside the view (Q15).

The widget needs only `ratatui-core`, with none of its features.

### The viewer

`drawtui view FILE` is a full-screen app on the widget, built with `ratatui` and `crossterm`. It loads and rasters every page once, then redraws on each event; a burst of events, such as mouse moves, is applied before the next frame.

| Keys | Action |
| --- | --- |
| arrows, `h j k l` | Scroll a row, or two columns, since a cell is about twice as tall as wide |
| Shift+arrows, `H J K L`; PgUp, PgDn, `b`, Space | Scroll a screen |
| Home, End, `g G`; `0 $` | Top, bottom; left edge, right edge |
| Tab, Shift+Tab, `n p`, `] [`; `1` to `9` | Next and previous page, wrapping around; page 1 to 9 |
| Mouse wheel; with Shift, or a sideways wheel | Scroll 3 rows; 6 columns |
| Drag with the left button | Move the drawing with the mouse |
| `?` | The list of keys; any key closes it |
| `q`, Esc, Ctrl+C | Quit |

Each page keeps its own scroll position. The bottom line shows the page name, and its number when there are several; then the element under the mouse, through `item_at`: its label, its kind and id, and a node's link and custom properties, or an edge's two ends by their labels; then the visible columns and rows for each axis the drawing overflows. The page name always shows, and the position only if it fits beside it. The viewer's own text is ASCII, and the help's border follows the glyph profile, so every profile's fonts show it.

`drawtui view -` reads the file from stdin, so keys come from `/dev/tty`; on macOS, crossterm's default event reader cannot watch `/dev/tty`, so the CLI turns on crossterm's `use-dev-tty` feature. With stdout not a terminal, `view` exits with 2 and suggests `drawtui FILE`. Diagnostics are counted, or listed with `--diagnostics`, on stderr once the viewer closes.

## Workspace and crates

One Cargo workspace of four crates, so heavy dependencies never reach the core (Q12).

| Crate | Kind | Depends on | Builds for wasm32 |
| --- | --- | --- | --- |
| `drawtui-core` | library | `roxmltree`, `miniz_oxide`, `base64`, `percent-encoding`, `unicode-width`, `unicode-segmentation`; optional `serde` | Yes, with and without `serde`, checked in CI |
| `drawtui-ratatui` | library | core, `ratatui-core` | Yes, checked in CI |
| `drawtui-png` | library | core, `ab_glyph` and `ab_glyph_rasterizer`, `png`; bundles Droid Sans Mono, under Apache-2.0 (Q17) | Not required |
| `drawtui` | binary | core with `serde`, png, `clap`, `serde_json`, and `unicode-segmentation` and `unicode-width` for the page titles in `--page all` images; for `view`, the widget crate, `ratatui` and `crossterm` | No |

```
drawtui/
  crates/core/
  crates/ratatui/        the SceneView widget
  crates/png/
  crates/cli/            the print and view commands
  tools/wasm-size/       unpublished cdylib that links core for the Wasm size report
  tools/wasm-widget/     unpublished cdylib that links core and the widget, so CI proves the widget links
  corpus/                one small .drawio file per feature
  fuzz/                  cargo-fuzz targets
```

CI runs fmt, clippy (native and wasm32), the tests on stable and the MSRV, the docs with warnings denied, a build of each crate from its package with a check that the package carries its licences, a wasm32 build of core and ratatui, a 60-second fuzz run, and reports the gzipped Wasm sizes on each pull request. The sizes come from two probes built with the `wasm-size` profile: a library built alone for wasm32 produces no `.wasm` file, and one that nothing calls is stripped to nothing, so each probe exports a function. `tools/wasm-size` runs `convert` and `raster`; `tools/wasm-widget` also renders a scrolled `SceneView` and hit-tests every cell, which proves the widget links. At phase 5 the core is 168 KB gzipped, and the widget adds 3 KB.

Each crate's folder holds `LICENSE-MIT`, and `drawtui-core`'s and `drawtui-png`'s also `LICENSE-APACHE`, as symlinks to the copies at the root, which `cargo package` follows; `drawtui-png` also packages `fonts/NOTICE` (Q17). Every crate shares the root README, whose links are absolute because crates.io resolves relative ones against the crate's folder. Test snapshots stay out of the packages: the tests read `corpus/`, which no package carries.

Wasm rules:

- The widget needs no `critical-section`. An app that turns on `ratatui-core`'s `layout-cache` feature, which `ratatui` turns on by default, must add `critical-section` with its `std` feature to link on wasm32; without it, `rust-lld` reports `_critical_section_1_0_acquire` undefined.
- No recursion that grows with the input: Wasm stacks overflow long before native ones, so parent walks and the router are iterative.
- No `std::time`, threads or file system in core. Work caps count steps, not milliseconds.

## Use in a browser

The core and the widget build for WebAssembly, so a terminal-style web app can show diagrams. The project depends on no such app and names none (Q20).

- **Frame cost**: layout runs once on load, and again on resize only if a maximum width follows the window. Each frame copies the visible part of the cached Grid. Limits and the router's work cap bound the one-time cost, so a large file cannot freeze the page.
- **Fonts**: browser terminals often ship a reduced font. Ratzilla's default WebGL2 font atlas, for example, has only Latin-1, box drawing and Braille; arrows, `▶`, `…` and bullets show as blank space with no warning. The `Latin1Box` profile exists for such fonts.
- **Theme**: through `RasterOptions.theme`, `Color::Default` resolves to the host app's foreground and background, and `Color::Adaptive` to its light or dark colour.

## Cross-cutting rules

These rules hold in every stage and every exporter.

### Glyph profiles

| Profile | Lines | Corners | Arrowheads | Dashed | Truncation |
| --- | --- | --- | --- | --- | --- |
| `Ascii` | `-` `\|` | `+` | `> < ^ v` | `- -` and `:` | `...` |
| `Unicode` | `─ │`, heavy `━ ┃` | `┌ ┐ └ ┘`, rounded `╭ ╮ ╰ ╯` | `▶ ◀ ▲ ▼` | `┄ ┆` | `…` |
| `Latin1Box` (fonts with only Latin-1 and box drawing) | as `Unicode` | as `Unicode` | `> < ^ v` | `┄ ┆` | `...` |

Unicode has no dashed corners or junctions and no heavy rounded corners; those fall back to the light solid glyph.

### Colour

- Colours that draw.io leaves unset or writes as `default` become `Color::Default` and follow the terminal.
- Explicit colours follow the page's adaptive colours setting (Q10). The Scene keeps a colour's light and dark versions as `Color::Adaptive`, so a JSON reader sees both, and raster picks one for the theme.
- Default-coloured text and lines on an explicit fill become black or white, whichever contrasts more with that fill.
- The ANSI writer reduces RGB to the 256-colour palette, then to the 16 standard colours, then to none, as the output allows.

### Determinism

The same bytes and options give byte-identical output on every platform: stable sorts, no hash-map iteration, fixed router tie-breaks, all rounding in one function. Snapshot tests depend on it.

### Limits

`Limits` is on by default. It caps input bytes, decompressed bytes, pages, XML nodes, cells per page, nesting depth, coordinate size, output cells and router work per edge (and so per page). Size limits fail the decode; per-cell limits skip the cell with a diagnostic. The core never opens a network connection.

### Testing

- Snapshots (`insta`) of the text writer for every corpus file and profile, and ANSI snapshots for colour.
- PNG snapshots of every corpus page, and of a sheet of every kind of glyph, as images to check by eye when they change.
- The corpus is drawn for the project, one small file per feature (Q19).
- Property tests (`proptest`): random rectangles keep their order, alignment and containment after fitting, and no new overlap appears; random boxes and edges never give a line through a box, unless the edge is reported unrouted.
- Fuzzing (`cargo-fuzz`) from decode to raster: no panic, and limits hold.
- A look at rendered output at the end of each phase, because text checks cannot see a missing glyph.

## Fidelity contract

The README promises three levels. Anything outside them is out of scope, not a bug.

- **Guaranteed**: every visible vertex and edge is drawn or listed in the diagnostics. Connections are correct: an arrow from A ends at B. Every label is shown in full, or its truncation is reported. Left, right, above, below and alignment between shapes are kept. Output is deterministic.
- **Best effort**: proportions and spacing, routes close to the author's waypoints, colours after reduction, edge label placement.
- **Not supported**: everything in the out-of-scope list under Scope of v1.

Known limitations of v1:

- Where no free lane exists, parallel edges share cells and look like one line. A crossing and a rare four-way join both show as ┼ (Q9).
- To avoid crossing other lines, a route can take a long way round, along the edge of the page.
- An edge's line does not grow the gap it runs through, so a long edge label between two close boxes moves beside the line.
- Tables draw a border per cell, so inner borders can look doubled.
- Emoji and some CJK text can misalign where the terminal's width table differs from `unicode-width`.
- A font without box-drawing glyphs breaks every profile except `Ascii`.
- In PNG images, characters the bundled font lacks, such as CJK and emoji, show as hollow boxes.

## Defaults

These conventions apply everywhere unless a decision says otherwise.

- Rust, edition 2024. The MSRV is the stable release at phase 0, raised only in a minor version.
- Cells are 2.0 times taller than wide; the snap tolerance is 5 px.
- Document order is paint order.
- Labels with `whiteSpace=wrap` wrap. Others break only at explicit line breaks, and the fit makes room for them.
- `fontStyle` bits map to modifiers: 1 bold, 2 italic, 4 underline, 8 strikethrough. `fontSize` is ignored without a diagnostic, since nearly every file sets it.
- A `strokeWidth` of 3 or more draws heavy lines.
- Every arrow type except `none` draws the one arrowhead glyph. An edge with no `endArrow` key gets one, as in draw.io.
- Loose edge ends use their stored points. An edge attached to another edge joins that edge's route.
- The CLI renders the first page. `--page N` picks another; `--page all` prints every page, each under a title line.
- There is no width limit by default: the drawing takes the size its text needs, and viewers scroll on both axes (Q7).
- Only undecodable input fails; everything else degrades with a diagnostic.
- Model coordinates are `f64` pixels; Scene coordinates are `u16` cells.
- Each phase is a branch, reviewed and merged before the next one starts.

## Decisions

All 20 questions are decided. The table records each decision, and the notes below explain the problem behind each question and the options weighed.

| # | Question | Decision | Status |
| --- | --- | --- | --- |
| Q1 | Project name | `drawtui`; free on crates.io, though two unrelated drawing tools share the name | Decided |
| Q2 | Arrows between boxes in v1 | Yes | Decided |
| Q3 | Input formats | `.drawio` (plain and compressed) and `.drawio.svg`; PNG input after v1 | Decided |
| Q4 | Formatted labels | HTML rendered markdown-style: headings bold, lists as "- item", plus emphasis and colour | Decided |
| Q5 | Non-rectangle shapes | Ellipses as rounded rectangles, everything else as rectangles | Decided |
| Q6 | Fitting text into the drawing | Compress: only the columns and rows that need it grow | Decided |
| Q7 | Maximum width | None by default; viewers scroll on both axes; `--max-width` to opt in | Decided |
| Q8 | Computing line paths | Our own grid path finder, behind a `Router` trait so draw.io's routers can be added as a setting | Decided |
| Q9 | Lines that cross | `┼` at every crossing | Decided |
| Q10 | Dark terminals | Follow each page's draw.io adaptive colour setting, with Automatic's formula ported from draw.io | Decided |
| Q11 | What other developers can use | Scene and Grid public; Model and Document internal, with room to open them later | Decided |
| Q12 | Crate split | Workspace of four crates | Decided |
| Q13 | PNG in v1 | Yes, as the last phase before release | Decided |
| Q14 | JavaScript package | Not in v1 | Decided |
| Q15 | Widget interaction | Scrolling on both axes and hit-testing | Decided |
| Q16 | Performance targets | 300 cells: under 100 ms native, under 500 ms in Chrome. Measured after phase 4 at 60 ms native for 150 boxes and 150 edges (`crates/core/tests/perf.rs`); Chrome not yet measured | Decided |
| Q17 | Licence | MIT; `drawtui-core` also ships draw.io's stylesheet, which stays Apache-2.0. The font `drawtui-png` bundles must be under MIT or Apache-2.0 too, not OFL, so no third licence enters the packages: it is Droid Sans Mono, under Apache-2.0 | Decided |
| Q18 | Repository and publishing | Private until 0.1.0, then public with the crates.io release | Decided |
| Q19 | Test corpus | Own small files committed; private real-world diagrams checked locally, never committed | Decided |
| Q20 | Embedding in apps | Each app plans its own integration; this project's code, docs and plans name no app | Decided |

### Q1. Project name

The name is **drawtui**. draw.io's [trademark guidelines](https://www.drawio.com/trust/trademarks/) forbid "draw.io, drawio, draw-io, diagrams.net or a similar name" in the name of an app, repository or package. They allow stating compatibility in text, so the description carries draw.io: "Render draw.io diagrams in the terminal. Not made or endorsed by draw.io Ltd."

Checks made on 2026-12-07:

- **crates.io**: `drawtui`, `drawtui-core`, `drawtui-ratatui` and `drawtui-png` are all free.
- **Trademark**: the name contains none of draw.io, drawio or draw-io, and "draw" is a common word among diagram tools (Excalidraw, tldraw). Whether draw.io Ltd would call it "similar" is theirs to say; this is a reading of their guidelines, not legal advice.
- **Other projects**: on npm, `drawtui` is an active terminal drawing-and-guessing game (version 1.4.1, June 2026) with its own website. On GitHub, `markhan101/drawtui` is a small C++ terminal whiteboard. Searches for the name find them, both suggest a drawing app rather than a converter, and an npm package (Q14) would need another name there.

### Q2. Arrows between boxes in v1

The question is whether v1 draws the lines and arrows that connect boxes, or only the boxes. The v1 scope says rectangles with colours, and connections are the largest single piece of work, so it needs a yes or no. In a terminal they look like this:

```
┌────────┐      ┌─────┐
│ Client │─────▶│ API │
└────────┘      └──┬──┘
                   │
                   ▼
                ┌─────┐
                │ DB  │
                └─────┘
```

They cost a full phase because a draw.io file does not store the path of a line, so the converter must compute it (Q8). Without them, a flowchart or an architecture diagram becomes a set of unconnected boxes.

- *Boxes only in v1*: + one phase shorter. − most diagrams lose their meaning.
- *Boxes and connections in v1*: + usable diagrams. − one more phase of work.
- Decision: boxes and connections.

### Q4. Formatted labels

In draw.io, a label with Formatted Text on, the default for new shapes, is stored as HTML. A box showing **API** in bold with "v2" in red below it is saved in the file as:

```
value="&lt;b&gt;API&lt;/b&gt;&lt;br&gt;&lt;font color=&quot;#ff0000&quot;&gt;v2&lt;/font&gt;"
```

That decodes to `<b>API</b><br><font color="#ff0000">v2</font>`. A terminal cannot display HTML, so the converter must read these tags and turn them into text with terminal styles. A terminal can show bold, italic, underline, strikethrough and colour, but not font sizes, fonts, lists or tables. The "subset" is the list of tags we translate; any other tag is removed and its text kept.

- *Line breaks only*: + trivial. − the bold and colours the author set are lost.
- *Line breaks, emphasis and colour*: + everything a terminal can style. − headings and lists lose their shape.
- *Markdown-style rendering*: each element becomes the plain text markdown would show. + labels keep their structure. − a small HTML reader to write and test against messy input.
- Decision: markdown-style rendering, as below. Font sizes and font families are ignored.

| HTML in a label | Terminal output |
| --- | --- |
| `<b>`, `<strong>` | Bold |
| `<i>`, `<em>` | Italic |
| `<u>` | Underline |
| `<s>`, `<strike>`, `<del>` | Strikethrough |
| `<font color>`, a `color` in `style` | That colour, through the dark-terminal rules (Q10) |
| `<a>` | Underlined text; the URL kept in the Scene |
| `<h1>` to `<h6>` | Its own line, bold |
| `<ul>` items | `- item`; nested lists indented by 2 spaces |
| `<ol>` items | `1. item`, numbered in order |
| `<blockquote>` | ` >  ` before each line |
| `<hr>` | A line of `─` (`-` in ASCII) across the label |
| `<br>`, `<div>`, `<p>` | A line break |
| `<code>`, `<pre>` | Text as is; `<pre>` keeps its spaces and line breaks |
| `<table>` | One line per row, cells separated by a vertical line |
| `<img>` | `[image]` |
| Any other tag | Removed, its text kept |

### Q6. Fitting text into the drawing

draw.io places boxes in pixels; a terminal has cells of about 8×16 pixels, and text cannot shrink. A box drawn just wide enough for its label in draw.io is often too narrow once converted, so something has to give way: the label, the proportions or the layout. [Text decides the size, not the drawing](#text-decides-the-size-not-the-drawing) shows the four options side by side, with a three-box example.

- Decision: C, "compress", by default. Only the columns and rows under a long label grow, so alignment and order stay as drawn. A plain uniform scale (A) stays available as `--fit scale`.

### Q7. Maximum width

The "budget" is an optional cap on how many columns the output may use, for example a terminal's 120. It matters only where nothing scrolls: text printed into a terminal narrower than the drawing wraps each line onto the next and breaks the picture.

The text sets the drawing's size and viewers scroll on both axes (Q15), so the cap can be off by default:

- The widget, and a `drawtui view FILE` command built on it, show the drawing at its natural size and scroll horizontally and vertically.
- `drawtui FILE` prints at natural size; piping it into `less -RS` scrolls it sideways.
- `--max-width N` turns the cap on, for output that must fit, such as a README. The fit then shrinks empty space first, then narrows labels to their longest word, then truncates with a diagnostic.

Options:

- *No cap by default, `--max-width` to opt in*: + nothing is cut; matches scrolling. − printed output can be wider than the screen.
- *Cap at the terminal's width by default*: + printed output always fits. − labels get cut without the user asking.
- Decision: no cap by default, plus the `view` command, which is the phase 5 demo viewer shipped in the CLI.

### Q8. Computing line paths

A draw.io file stores, for each connection, the box it starts at, the box it ends at, and only the bend points the author dragged by hand. The path you see is computed by draw.io each time it displays the diagram. Boxes also move and grow during the fit (Q6), so even a stored path would be wrong.

The converter must therefore compute each path itself: a route of horizontal and vertical segments from one box to the other that avoids other boxes and labels. That is "routing". Without it, the line from A to B runs straight through C:

```
┌───┐     ┌───┐     ┌───┐
│ A │─────┼─C─┼────▶│ B │
└───┘     └───┘     └───┘
```

With routing, it goes around:

```
  ┌───────────────────┐
  │                   ▼
┌─┴─┐     ┌───┐     ┌───┐
│ A │     │ C │     │ B │
└───┘     └───┘     └───┘
```

- *Port draw.io's own path algorithms*: + paths match what the author saw. − large, quirky code, and after the fit its paths can still cross boxes.
- *Our own path finder on the cell grid*, using A\*, a standard search for the shortest path around obstacles: + built for cells; avoids boxes and labels. − paths can differ from the drawing, so the author's bend points are kept as fixed points.
- Decision: our own path finder, behind a `Router` trait. The grid router is the only one in v1. draw.io's algorithms can be added later as a second router, picked with a `--router` setting, without touching the rest of the pipeline.

### Q9. Lines that cross

Each terminal cell holds one character, so where two lines cross, that cell must pick one. The obvious character, `┼`, is also the one used where lines really join. A reader then cannot tell "these two lines cross" from "these two lines connect". draw.io avoids this with small hops called line jumps, which a cell cannot draw.

```
Junction glyph         Vertical wins
      │                      │
──────┼──────          ──────│──────
      │                      │
```

- *`┼`* (left): + looks tidy. − reads as a connection.
- *Vertical wins* (right): + reads as one line passing over the other. − a one-cell break in the horizontal line.
- *A gap in one line*: + unambiguous. − reads like a dashed line.
- Decision: `┼` at every crossing, for a clean drawing. Lines connect boxes, not each other, so a real four-way join almost never happens. Three-way joins (`├ ┤ ┬ ┴`) still mean lines merging, and the router avoids crossings where it can.

### Q10. Dark terminals

draw.io does have a dark mode, and each diagram page records how it should look in it. That adaptive colours setting is saved per page in the file and has three modes ([adaptive colours](https://www.drawio.com/docs/manual/editor/appearance/adaptive-colours/)):

- **Automatic**, the default: changes the intensity of every coloured element to keep contrast.
- **Simple**: improves the contrast of only the black and white elements and keeps every other colour.
- **None**: the diagram looks the same as in light mode.

Authors can also set their own dark-mode colour for any element; draw.io relies on the CSS `light-dark()` colour function for those pairs.

So the converter can follow the author's choice instead of inventing a rule. A terminal does not reliably report whether its background is dark, so `--theme dark|light` says so, default dark.

- *Follow each page's adaptive colour setting*: + the terminal shows what the author sees in draw.io's dark mode. − the port must follow draw.io if it changes its formula.
- *Our own rule, black and white follow the terminal*: + simple. − ignores the dark colours the author chose.
- *Colours exactly as drawn*: + exact. − black lines vanish on a dark terminal.
- Decision: follow each page's setting.

How the file stores it, read from draw.io's source (`mxUtils.getLightDarkColor` and `getInverseColor`) in phase 2:

- The setting is the `adaptiveColors` attribute of `<mxGraphModel>`: `auto`, `simple` or `none`. A page without it is `auto`.
- An author's own dark colour is written in the colour's value, for example `fillColor=light-dark(#FFF2CC,#4D3A00)`.
- **Automatic** gives a colour without its own dark version the inverse of the light one: each channel 93% of the way to its opposite, then the hue turned 180°. `#dae8fc` becomes `#1d293b`. The port is checked against draw.io's code run in Node.js.
- **Simple** keeps a colour without its own dark version as drawn. Only `default` colours, black and white in draw.io, change.
- **None** draws the light colour everywhere, `light-dark()` included.
- In every mode, `default` and unset colours follow the theme, which in a terminal means the terminal's own colours.

resolve gives every explicit colour a light and a dark version, the Scene keeps both, and raster picks one for `--theme`.

### Q11. What other developers can use

The converter works in steps, and each step produces data:

1. `Document`: the file's content as written.
2. `Model`: the diagram cleaned up, in pixels.
3. `Scene`: the diagram in terminal cells, box by box, line by line, label by label.
4. `Grid`: the final characters and colours, cell by cell.

Any of these can be public, meaning other developers can use it in their own code: for an SVG export, or a script that counts boxes. A public type is a promise, because changing it breaks their code. The Scene is the main interface; the question is which others to promise.

- *Scene only*: + fewest promises. − nobody can reach the pixel-level Model, which an SVG export or an analysis tool needs.
- *Every step public and stable*: + the most uses. − every internal change breaks someone.
- *Scene and Grid stable; Model and Document reachable only through an `unstable` feature*: + experiments are possible without freezing the internals. − people who opt in accept breakage.
- Decision: `Scene` and `Grid` are public. `Grid` must be, because the widget and PNG crates are separate crates that read it. `Model` and `Document` stay internal, each in its own module, so a later release can open them without redesign. Every public struct and enum is `#[non_exhaustive]`, so fields, variants and settings can be added without breaking users.

### Q14. JavaScript package

npm is the package registry for JavaScript. Rust code can be compiled to WebAssembly and published there, so a web developer could run `npm install` and call the converter from JavaScript without knowing Rust.

- *Not in v1*: + no JavaScript tooling, bindings or second release process. − web developers need Rust, or the CLI.
- *In v1*: + reaches web developers. − a second API to design, document and keep stable.
- Decision: not in v1. Rust apps compiled to WebAssembly can already use the crates directly.

### Q15. Widget interaction

Scrolling on both axes is decided: the text sets the drawing's width and height, so the widget scrolls horizontally and vertically.

Hit-testing answers "which element of the diagram is at this cell?". When the mouse is over column 12, row 5, the widget returns the draw.io element drawn there, for example the box "API" with id 7. An app can then show that element's link, tooltip or custom properties, or highlight its connections. It costs little, because every cell already records which element drew it.

- *Scrolling only*: + smallest. − an app cannot react to clicks on the diagram.
- *Scrolling and hit-testing*: + clickable diagrams for little work. − nothing significant.
- *Also selection, highlighting and keyboard navigation inside the widget*: + a complete viewer. − interface choices that belong to each app.
- Decision: scrolling and hit-testing.

## Roadmap

The eight phases, their tasks, their gates and a status tracker are in [roadmap.md](roadmap.md).
