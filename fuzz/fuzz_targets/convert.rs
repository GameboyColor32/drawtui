//! Arbitrary bytes through the whole public pipeline: no input may panic.
//!
//! Run from the repository root with
//! `cargo +nightly fuzz run convert fuzz/corpus/convert corpus -- -dict=fuzz/drawio.dict`.
//! The first directory collects new inputs; `corpus/` only seeds them.
#![no_main]

use drawtui_core::{Options, RasterOptions, convert, raster};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(pages) = convert(data, &Options::default()) {
        let opts = RasterOptions::default();
        for page in &pages {
            let _ = raster(&page.scene, &opts);
        }
    }
});
