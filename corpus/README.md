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

The compressed pages were made as draw.io makes them: `encodeURIComponent`, raw deflate, then base64. Their `dump` snapshots in `crates/core/tests/snapshots/` show what they hold.
