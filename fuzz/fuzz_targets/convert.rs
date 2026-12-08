//! Arbitrary bytes through the whole public pipeline, writers included: no
//! input may panic.
//!
//! Run from the repository root with
//! `cargo +nightly fuzz run convert fuzz/corpus/convert corpus -- -dict=fuzz/drawio.dict`.
//! The first directory collects new inputs; `corpus/` only seeds them.
#![no_main]

use drawtui_core::{
    ColorDepth, GlyphProfile, Options, RasterOptions, convert, raster, write_ansi, write_text,
};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(pages) = convert(data, &Options::default()) {
        // The input's first byte picks the glyph profile, so every profile
        // gets coverage without tripling the work per input.
        let glyphs = match data.first().map(|b| b % 3) {
            Some(0) => GlyphProfile::Ascii,
            Some(1) => GlyphProfile::Latin1Box,
            _ => GlyphProfile::Unicode,
        };
        let opts = RasterOptions::default().with_glyphs(glyphs);
        for page in &pages {
            let grid = raster(&page.scene, &opts);
            let _ = write_text(&grid);
            let _ = write_ansi(&grid, ColorDepth::Ansi256);
        }
    }
});
