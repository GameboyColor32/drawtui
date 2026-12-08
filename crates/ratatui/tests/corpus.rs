//! Every page of every corpus file, through the widget: at several view
//! sizes and every scroll stop, each visible cell shows the Grid's glyph, and
//! hit-testing finds the Grid cell's owner.

use std::path::PathBuf;

use drawtui_core::{Grid, Options, RasterOptions, Scene, convert, raster};
use drawtui_ratatui::{SceneView, SceneViewState};
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::{Position, Rect};
use ratatui_core::widgets::StatefulWidget;

fn corpus_files() -> Vec<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("corpus directory")
        .map(|entry| entry.expect("corpus entry").path())
        .filter(|path| {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.ends_with(".drawio") || name.ends_with(".drawio.svg")
        })
        .collect();
    files.sort();
    assert!(!files.is_empty());
    files
}

#[test]
fn every_corpus_page_scrolls_and_hit_tests_cell_for_cell() {
    let mut pages_seen = 0;
    for path in corpus_files() {
        let input = std::fs::read(&path).expect("corpus file");
        // Undecodable files are the decoder's business; the CLI reports them.
        let Ok(pages) = convert(&input, &Options::default()) else {
            continue;
        };
        for page in &pages {
            pages_seen += 1;
            let scene = &page.scene;
            let grid = raster(scene, &RasterOptions::default());
            let view = SceneView::new(scene, &grid);
            for (width, height) in [(80, 24), (17, 5), (1, 1)] {
                // The view sits away from the origin, as under a title bar.
                let area = Rect::new(3, 2, width, height);
                let mut buf = Buffer::empty(Rect::new(0, 0, width + 3, height + 2));
                let mut state = SceneViewState::default();
                view.render(area, &mut buf, &mut state);
                let max = state.max_offset();
                let stops_x: Vec<u16> = (0..=max.x)
                    .step_by(usize::from(width))
                    .chain([max.x])
                    .collect();
                let stops_y: Vec<u16> = (0..=max.y)
                    .step_by(usize::from(height))
                    .chain([max.y])
                    .collect();
                for &y in &stops_y {
                    for &x in &stops_x {
                        state.set_offset(Position::new(x, y));
                        view.render(area, &mut buf, &mut state);
                        assert_eq!(state.offset(), Position::new(x, y));
                        check_window(&path, scene, &grid, &view, &state, &buf);
                    }
                }
            }
        }
    }
    assert!(pages_seen > 20, "only {pages_seen} pages");
}

/// Each terminal cell of the view shows its Grid cell's glyph and hit-tests
/// to its owner.
fn check_window(
    path: &std::path::Path,
    scene: &Scene,
    grid: &Grid,
    view: &SceneView<'_>,
    state: &SceneViewState,
    buf: &Buffer,
) {
    let area = state.viewport();
    for row in area.top()..area.bottom() {
        for column in area.left()..area.right() {
            let position = Position::new(column, row);
            let shown = buf[(column, row)].symbol();
            let Some(cell) = state.cell_at(position) else {
                assert_eq!(shown, " ", "{}: past the drawing", path.display());
                continue;
            };
            let source = grid.get(cell.x, cell.y).expect("cell_at stays in the grid");
            let at_right_edge = column + 1 == area.right();
            let cut = at_right_edge
                && grid
                    .get(cell.x + 1, cell.y)
                    .is_some_and(|next| next.symbol.is_empty());
            let expected = if source.symbol.is_empty() || cut {
                " "
            } else {
                source.symbol.as_str()
            };
            assert_eq!(
                shown,
                expected,
                "{}: grid cell ({}, {})",
                path.display(),
                cell.x,
                cell.y
            );
            let owner = view
                .item_at(state, position)
                .map(|item| item.id().to_owned());
            let expected_owner = source
                .owner
                .map(|i| scene.items[usize::try_from(i).unwrap()].id().to_owned());
            assert_eq!(owner, expected_owner, "{}", path.display());
        }
    }
}
