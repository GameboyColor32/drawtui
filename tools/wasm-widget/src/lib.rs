//! A link probe, never published: it links `drawtui-ratatui` the way a
//! browser app would, so CI proves the widget links for wasm32 and reports
//! how much Wasm it adds on top of the core.
//!
//! As in `tools/wasm-size`, one exported function runs the whole path, from
//! file to a scrolled, hit-tested frame, so nothing is stripped. Build it
//! with `--profile wasm-size`.

use drawtui_core::{Options, RasterOptions, convert, raster};
use drawtui_ratatui::{SceneView, SceneViewState};
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::{Position, Rect};
use ratatui_core::widgets::StatefulWidget;

/// Converts the file in `ptr[..len]`, draws its first page in an 80 by 24
/// view scrolled by `dx` columns and `dy` rows, and returns the number of
/// cells that hit-test to an item, or `usize::MAX` if the input does not
/// decode.
///
/// # Safety
///
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn drawtui_view(ptr: *const u8, len: usize, dx: u16, dy: u16) -> usize {
    // SAFETY: the caller guarantees `ptr[..len]` is readable.
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    let Ok(pages) = convert(input, &Options::default()) else {
        return usize::MAX;
    };
    let Some(page) = pages.first() else {
        return 0;
    };
    let grid = raster(&page.scene, &RasterOptions::default());
    let view = SceneView::new(&page.scene, &grid);
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    let mut state = SceneViewState::default();
    view.render(area, &mut buf, &mut state);
    state.scroll_right(dx);
    state.scroll_down(dy);
    view.render(area, &mut buf, &mut state);
    area.positions()
        .filter(|&position: &Position| view.item_at(&state, position).is_some())
        .count()
}
