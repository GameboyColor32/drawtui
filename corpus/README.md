# Corpus

Small draw.io files drawn for this project, one per feature (Q19 in [architecture.md](../docs/architecture.md#decisions)). Each one is a snapshot test in `crates/core/tests/corpus.rs`, and a seed for the fuzz target.

- Keep each file to the feature it tests, and name the file after that feature.
- Never commit a real-world diagram, even one that looks harmless. Those are checked locally and stay private.

| File | Feature |
| --- | --- |
| `rectangle.drawio` | One labelled rectangle, uncompressed |
| `compressed.drawio` | A compressed page whose label holds non-ASCII text and a literal `%` |
| `bare-model.drawio` | A bare `<mxGraphModel>`, with no `<mxfile>` around it |
| `svg.drawio.svg` | A draw.io SVG export, DOCTYPE included, with the mxfile in its `content` attribute |
| `multi-page.drawio` | Three pages: inline, compressed and empty |
| `object-wrapper.drawio` | `<object>` and `<UserObject>` wrappers with properties, a link and placeholders; named styles; an HTML label |
| `edges.drawio` | Edges with a source and target, waypoints, a child label with an offset, and loose ends |
| `layers.drawio` | A second layer, a hidden layer and a hidden cell |
| `malformed-cells.drawio` | Cells that parse drops: no id, a duplicate id, a missing parent, a cycle, a bad number, a coordinate beyond the limit |
| `malformed-page.drawio` | One good page beside pages with bad base64, bad deflate and a non-model root |
| `malformed-xml.drawio` | Truncated XML: the one corpus file that fails to decode |
| `nesting.drawio` | A group, a container with a relative child, horizontal and vertical swimlanes, a collapsed swimlane, a table |
| `close-edges.drawio` | Children 3 and 4 px inside their container's edges, which stay inside its border, and a child 2 px under a swimlane's header line |
| `swimlane-headers.drawio` | An edge from a box in two nested swimlanes to a box above them, which crosses both headers beside their titles, centred and on the left |
| `header-waypoints.drawio` | An edge from a box in a swimlane with two waypoints just under its header, which must keep to the waypoints' row and not cross itself |
| `shapes.drawio` | Each kind of shape: rectangles, rounded, ellipses, text, images, other shapes and a stencil that fall back, a style without defaults, dashed and heavy borders |
| `html-labels.drawio` | Every HTML element Q4 lists, CSS colours and emphasis, entities, a control character, and a plain-text label |
| `colours.drawio` | Three pages, one per adaptive colours setting; `light-dark()` pairs, named and `rgb()` colours, `none`, invalid colours, page backgrounds |
| `connections.drawio` | Connection points, markers, edge labels, an edge ending on an edge, ends inside a collapsed or hidden cell, and missing ends with and without a point |
| `ignored.drawio` | One cell per property v1 ignores, and a page with shadows and math on |
| `placeholders.drawio` | `%name%` placeholders from the cell, an ancestor and the page, an escaped one, and unknown ones; two pages |

The compressed pages were made as draw.io makes them: `encodeURIComponent`, raw deflate, then base64. Their `dump` snapshots in `crates/core/tests/snapshots/` show what they hold.

Each file has three snapshots there: `dump`, the cells as parsed; `model`, the diagram as resolved, with every diagnostic the file should raise; and `render`, the output.
