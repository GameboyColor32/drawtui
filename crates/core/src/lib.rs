//! Converts draw.io diagrams into terminal drawings.
//!
//! The pipeline is decode, parse, resolve, layout, then raster. Its output is a
//! `Scene` of cells and a `Grid` of glyphs, read by every exporter.
//! See `docs/architecture.md`.
//!
//! Not made or endorsed by draw.io Ltd.
