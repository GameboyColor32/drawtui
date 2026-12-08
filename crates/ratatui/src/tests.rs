use drawtui_core::{Color as CoreColor, ColorDepth, Grid, Modifiers, Options, Scene, convert};
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::{Position, Rect};
use ratatui_core::style::{Color, Modifier, Style};
use ratatui_core::widgets::StatefulWidget;

use super::{SceneView, SceneViewState};

/// A grid from rows of characters; `_` marks the second half of the wide
/// glyph before it.
fn grid(rows: &[&str]) -> Grid {
    let width = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0);
    let mut grid = Grid::new(
        u16::try_from(width).unwrap(),
        u16::try_from(rows.len()).unwrap(),
    );
    for (y, row) in rows.iter().enumerate() {
        for (x, c) in row.chars().enumerate() {
            let cell = grid
                .get_mut(u16::try_from(x).unwrap(), u16::try_from(y).unwrap())
                .unwrap();
            cell.symbol = if c == '_' {
                String::new()
            } else {
                c.to_string()
            };
        }
    }
    grid
}

/// The Scene of a page whose vertices have the ids given, in order. Other
/// crates cannot build a Scene by hand, so it comes from `convert`.
fn scene_with(ids: &[&str]) -> Scene {
    let cells: String = ids
        .iter()
        .enumerate()
        .map(|(i, id)| {
            format!(
                r#"<mxCell id="{id}" value="{id}" vertex="1" parent="1">
                  <mxGeometry x="{}" y="0" width="80" height="40" as="geometry"/>
                </mxCell>"#,
                i * 120
            )
        })
        .collect();
    let xml = format!(
        r#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>{cells}</root></mxGraphModel>"#
    );
    let mut pages = convert(xml.as_bytes(), &Options::default()).expect("decodes");
    pages.remove(0).scene
}

fn scene() -> Scene {
    scene_with(&[])
}

/// Renders into a fresh buffer of `width` by `height` at the origin.
fn render(view: SceneView<'_>, state: &mut SceneViewState, width: u16, height: u16) -> Buffer {
    let area = Rect::new(0, 0, width, height);
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf, state);
    buf
}

fn lines(buf: &Buffer) -> Vec<String> {
    (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect()
}

#[test]
fn copies_the_window_at_the_offset() {
    let g = grid(&["abcd", "efgh", "ijkl"]);
    let scene = scene();
    let view = SceneView::new(&scene, &g);
    let mut state = SceneViewState::default();
    assert_eq!(lines(&render(view, &mut state, 2, 2)), ["ab", "ef"]);
    state.scroll_right(1);
    state.scroll_down(1);
    assert_eq!(state.offset(), Position::new(1, 1));
    assert_eq!(lines(&render(view, &mut state, 2, 2)), ["fg", "jk"]);
}

#[test]
fn a_small_grid_sits_top_left_and_leaves_the_rest_to_the_base_style() {
    let g = grid(&["ab"]);
    let scene = scene();
    let view = SceneView::new(&scene, &g).with_style(Style::new().bg(Color::Blue));
    let mut state = SceneViewState::default();
    let buf = render(view, &mut state, 4, 2);
    assert_eq!(lines(&buf), ["ab  ", "    "]);
    assert!(buf.content.iter().all(|cell| cell.bg == Color::Blue));
    assert_eq!(state.max_offset(), Position::new(0, 0));
}

#[test]
fn scrolling_stops_at_the_edges_of_the_last_render() {
    let g = grid(&["abcdef", "ghijkl", "mnopqr"]);
    let scene = scene();
    let view = SceneView::new(&scene, &g);
    let mut state = SceneViewState::default();
    // Nothing is known before the first render, so nothing scrolls.
    state.scroll_down(1);
    assert_eq!(state.offset(), Position::new(0, 0));
    render(view, &mut state, 4, 2);
    assert_eq!(state.max_offset(), Position::new(2, 1));
    state.scroll_right(10);
    state.scroll_down(10);
    assert_eq!(state.offset(), Position::new(2, 1));
    state.scroll_left(1);
    state.scroll_up(1);
    assert_eq!(state.offset(), Position::new(1, 0));
    state.scroll_left(10);
    assert_eq!(state.offset(), Position::new(0, 0));
}

#[test]
fn render_brings_a_set_offset_back_within_range() {
    let g = grid(&["abcdef", "ghijkl", "mnopqr"]);
    let scene = scene();
    let view = SceneView::new(&scene, &g);
    let mut state = SceneViewState::default();
    state.set_offset(Position::new(50, 50));
    assert_eq!(state.offset(), Position::new(50, 50));
    assert_eq!(lines(&render(view, &mut state, 4, 2)), ["ijkl", "opqr"]);
    assert_eq!(state.offset(), Position::new(2, 1));
    // A larger view shows more, so the furthest offset moves back.
    render(view, &mut state, 6, 3);
    assert_eq!(state.offset(), Position::new(0, 0));
    // Scrolling up from past the end moves at once, as of the last render.
    let mut state = SceneViewState::default();
    render(view, &mut state, 4, 2);
    state.set_offset(Position::new(50, 50));
    state.scroll_up(1);
    state.scroll_left(1);
    assert_eq!(state.offset(), Position::new(1, 0));
}

#[test]
fn wide_glyphs_cut_by_the_window_show_blank() {
    // `日` takes two cells; `_` is its second half.
    let g = grid(&["a日_b日_"]);
    let scene = scene();
    let view = SceneView::new(&scene, &g);
    let mut state = SceneViewState::default();
    // Whole: the glyph's second cell is blank, as ratatui expects.
    assert_eq!(lines(&render(view, &mut state, 6, 1)), ["a日 b日 "]);
    // The right edge cuts the first glyph after its first half.
    assert_eq!(lines(&render(view, &mut state, 2, 1)), ["a "]);
    // The left edge starts on the second half of the first glyph.
    state.set_offset(Position::new(2, 0));
    assert_eq!(lines(&render(view, &mut state, 3, 1)), [" b "]);
}

#[test]
fn renders_inside_an_offset_area_and_within_the_buffer() {
    let g = grid(&["abc", "def"]);
    let scene = scene();
    let view = SceneView::new(&scene, &g);
    let mut state = SceneViewState::default();
    let mut buf = Buffer::empty(Rect::new(0, 0, 4, 3));
    // The area reaches past the buffer; only the part inside is drawn.
    view.render(Rect::new(2, 1, 10, 10), &mut buf, &mut state);
    assert_eq!(lines(&buf), ["    ", "  ab", "  de"]);
    assert_eq!(state.viewport(), Rect::new(2, 1, 2, 2));
    assert_eq!(
        state.cell_at(Position::new(3, 2)),
        Some(Position::new(1, 1))
    );
    assert_eq!(state.cell_at(Position::new(1, 1)), None);
}

#[test]
fn colours_follow_the_depth_and_default_keeps_the_host_colour() {
    let mut g = grid(&["ab"]);
    let red = CoreColor::Rgb(250, 10, 10);
    {
        let a = g.get_mut(0, 0).unwrap();
        a.fg = red;
        a.bg = CoreColor::Rgb(0, 0, 0);
        a.modifiers = Modifiers::BOLD | Modifiers::STRIKETHROUGH;
    }
    let scene = scene();
    let host = Style::new().fg(Color::Green).bg(Color::Blue);
    let cell = |depth| {
        let view = SceneView::new(&scene, &g)
            .with_style(host)
            .with_color_depth(depth);
        let buf = render(view, &mut SceneViewState::default(), 2, 1);
        (buf[(0, 0)].clone(), buf[(1, 0)].clone())
    };

    let (a, b) = cell(ColorDepth::TrueColor);
    assert_eq!((a.fg, a.bg), (Color::Rgb(250, 10, 10), Color::Rgb(0, 0, 0)));
    assert_eq!(a.modifier, Modifier::BOLD | Modifier::CROSSED_OUT);
    assert_eq!((b.fg, b.bg), (Color::Green, Color::Blue));
    assert_eq!(b.modifier, Modifier::empty());

    let (a, _) = cell(ColorDepth::Ansi256);
    assert_eq!((a.fg, a.bg), (Color::Indexed(196), Color::Indexed(16)));
    let (a, _) = cell(ColorDepth::Ansi16);
    assert_eq!((a.fg, a.bg), (Color::LightRed, Color::Black));
    let (a, _) = cell(ColorDepth::None);
    assert_eq!((a.fg, a.bg), (Color::Green, Color::Blue));
    assert_eq!(a.modifier, Modifier::BOLD | Modifier::CROSSED_OUT);
}

#[test]
fn every_modifier_maps() {
    let mut g = grid(&["a"]);
    g.get_mut(0, 0).unwrap().modifiers =
        Modifiers::BOLD | Modifiers::ITALIC | Modifiers::UNDERLINE | Modifiers::STRIKETHROUGH;
    let scene = scene();
    let buf = render(
        SceneView::new(&scene, &g),
        &mut SceneViewState::default(),
        1,
        1,
    );
    assert_eq!(
        buf[(0, 0)].modifier,
        Modifier::BOLD | Modifier::ITALIC | Modifier::UNDERLINED | Modifier::CROSSED_OUT
    );
}

#[test]
fn item_at_reads_the_owner_under_a_terminal_cell() {
    let mut g = grid(&["ab..", "cd.."]);
    g.get_mut(0, 0).unwrap().owner = Some(0);
    g.get_mut(1, 1).unwrap().owner = Some(1);
    // An owner past the Scene's items, as from a mismatched Grid.
    g.get_mut(3, 1).unwrap().owner = Some(9);
    let scene = scene_with(&["first", "second"]);
    let view = SceneView::new(&scene, &g);
    let mut state = SceneViewState::default();
    let id = |state: &SceneViewState, x, y| {
        view.item_at(state, Position::new(x, y))
            .map(|item| item.id().to_owned())
    };

    let mut buf = Buffer::empty(Rect::new(0, 0, 10, 5));
    view.render(Rect::new(5, 2, 3, 2), &mut buf, &mut state);
    assert_eq!(id(&state, 5, 2).as_deref(), Some("first"));
    assert_eq!(id(&state, 6, 3).as_deref(), Some("second"));
    assert_eq!(id(&state, 6, 2), None, "no owner");
    assert_eq!(id(&state, 0, 0), None, "outside the view");

    state.scroll_right(1);
    assert_eq!(id(&state, 5, 3).as_deref(), Some("second"));
    view.render(Rect::new(5, 2, 3, 2), &mut buf, &mut state);
    assert_eq!(id(&state, 7, 3), None, "owner out of range");
}

#[test]
fn cell_at_is_none_past_a_grid_smaller_than_the_view() {
    let g = grid(&["ab"]);
    let scene = scene();
    let mut state = SceneViewState::default();
    render(SceneView::new(&scene, &g), &mut state, 5, 3);
    assert_eq!(
        state.cell_at(Position::new(1, 0)),
        Some(Position::new(1, 0))
    );
    assert_eq!(state.cell_at(Position::new(2, 0)), None);
    assert_eq!(state.cell_at(Position::new(0, 1)), None);
    assert_eq!(state.content_size(), ratatui_core::layout::Size::new(2, 1));
}

#[test]
fn an_empty_grid_draws_nothing() {
    let g = Grid::new(0, 0);
    let scene = scene();
    let mut state = SceneViewState::default();
    let buf = render(SceneView::new(&scene, &g), &mut state, 3, 1);
    assert_eq!(lines(&buf), ["   "]);
    state.scroll_down(5);
    state.scroll_right(5);
    assert_eq!(state.offset(), Position::new(0, 0));
}
