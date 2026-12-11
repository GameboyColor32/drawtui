# drawtui

Render draw.io diagrams in the terminal.

drawtui is not made or endorsed by draw.io Ltd. It reads files saved by draw.io, and names draw.io only to say so.

**Status: in development, not released.** `drawtui FILE` prints a diagram, writes its layout as JSON with `--format json` or draws it as a PNG image with `--format png`, and `drawtui view FILE` opens it in a viewer that scrolls with the keys or the mouse. The design is in [docs/architecture.md](docs/architecture.md) and the plan in [docs/roadmap.md](docs/roadmap.md).

## What it does

drawtui reads `.drawio` and `.drawio.svg` files and draws each page with terminal characters: boxes, labels and colours, and the lines and arrows between them.

```
┌────────┐          ┌─────┐
│ Client ├─────────▶│ API │
└────────┘          └──┬──┘
                       │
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
| `drawtui-png` | Draws the Grid as a PNG image, in a bundled font |

## Licence

Licensed under the MIT licence ([LICENSE-MIT](LICENSE-MIT)).

One file is not ours: `crates/core/src/resolve/default-styles.xml` is a copy of draw.io's default stylesheet, Copyright JGraph Ltd, under the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)). Its source is recorded at the top of `crates/core/src/resolve/style.rs`. That is why `drawtui-core`'s licence is `MIT AND Apache-2.0`.

`crates/png/fonts/DroidSansMono.ttf` is Droid Sans Mono, Copyright The Android Open Source Project, also under the Apache License, Version 2.0; `crates/png/fonts/NOTICE` is its notice, and its source is recorded at the top of `crates/png/src/font.rs`. That is why `drawtui-png`'s licence is `MIT AND Apache-2.0` too.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you shall be licensed under the MIT licence, without any additional terms or conditions.
