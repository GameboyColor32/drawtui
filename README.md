# drawtui

Render draw.io diagrams in the terminal.

drawtui is not made or endorsed by draw.io Ltd. It reads files saved by draw.io, and names draw.io only to say so.

**Status: in development, nothing renders yet.** The design is in [docs/architecture.md](docs/architecture.md) and the plan in [docs/roadmap.md](docs/roadmap.md).

## What it will do

drawtui reads `.drawio` and `.drawio.svg` files and draws each page with terminal characters: boxes, labels and colours, and the lines and arrows between them.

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

| Crate | What it is |
| --- | --- |
| `drawtui` | The command line: prints a diagram, or opens it in a scrolling viewer |
| `drawtui-core` | The converter, from file to a Scene of cells and a Grid of glyphs; builds for WebAssembly |
| `drawtui-ratatui` | A ratatui widget that scrolls a diagram and reports what is under a cell |
| `drawtui-png` | Draws the Grid as a PNG image |

## Licence

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT licence ([LICENSE-MIT](LICENSE-MIT))

at your option.

`crates/core/src/resolve/default-styles.xml` is a copy of draw.io's default stylesheet, Copyright JGraph Ltd, under the Apache License, Version 2.0 only. Its source is recorded at the top of `crates/core/src/resolve/style.rs`.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 licence, shall be dual licensed as above, without any additional terms or conditions.
