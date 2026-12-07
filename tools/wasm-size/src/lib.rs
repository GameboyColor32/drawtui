//! A size probe, never published: it links `drawtui-core` the way a browser
//! app would, so CI can report how much Wasm the core adds.
//!
//! A library built alone for wasm32 yields no `.wasm` file, and one that
//! nothing calls is stripped to nothing. This crate exports one function that
//! runs the whole public pipeline, so the measured size follows the core as it
//! grows. Build it with `--profile wasm-size`.

use drawtui_core::{Options, RasterOptions, convert, raster};

/// Converts the file in `ptr[..len]` and rasterises every page. Returns the
/// total number of cells, or `usize::MAX` if the input does not decode, so no
/// work can be optimised away.
///
/// # Safety
///
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn drawtui_render(ptr: *const u8, len: usize) -> usize {
    // SAFETY: the caller guarantees `ptr[..len]` is readable.
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    let raster_opts = RasterOptions::default();
    match convert(input, &Options::default()) {
        Ok(pages) => pages
            .iter()
            .map(|page| raster(&page.scene, &raster_opts).cells.len())
            .sum(),
        Err(_) => usize::MAX,
    }
}
