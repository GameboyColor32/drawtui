use std::path::PathBuf;

use drawtui_core::{ColorDepth, GlyphProfile, Item, Options, RasterOptions, convert};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Position;

use super::Viewer;

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus")
}

fn viewer_of(input: &[u8], glyphs: GlyphProfile) -> Viewer {
    let pages = convert(input, &Options::default()).expect("decodes");
    let opts = RasterOptions::default().with_glyphs(glyphs);
    Viewer::new(pages, &opts, ColorDepth::TrueColor, 0)
}

fn open(name: &str) -> Viewer {
    let input = std::fs::read(corpus_dir().join(name)).expect("corpus file");
    viewer_of(&input, GlyphProfile::Unicode)
}

fn terminal(width: u16, height: u16) -> Terminal<TestBackend> {
    Terminal::new(TestBackend::new(width, height)).expect("test terminal")
}

/// Draws a frame and returns the screen, one string per row.
fn draw(terminal: &mut Terminal<TestBackend>, viewer: &mut Viewer) -> Vec<String> {
    terminal.draw(|frame| viewer.draw(frame)).expect("draws");
    let buf = terminal.backend().buffer();
    (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect()
}

fn key(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn with(code: KeyCode, modifiers: KeyModifiers) -> Event {
    Event::Key(KeyEvent::new(code, modifiers))
}

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> Event {
    Event::Mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    })
}

fn offset(viewer: &Viewer) -> Position {
    viewer.views[viewer.current].state.offset()
}

/// Every key and mouse action the viewer knows, in an order that visits
/// each edge of the drawing and each page.
fn script(pages: usize) -> Vec<Event> {
    let mut events = vec![
        key(KeyCode::End),
        key(KeyCode::Char('$')),
        key(KeyCode::PageUp),
        key(KeyCode::Char('0')),
        key(KeyCode::Char('g')),
        with(KeyCode::Right, KeyModifiers::SHIFT),
        with(KeyCode::Down, KeyModifiers::SHIFT),
        key(KeyCode::Char('j')),
        key(KeyCode::Char('l')),
        key(KeyCode::Char('K')),
        key(KeyCode::Char('H')),
        mouse(MouseEventKind::ScrollDown, 3, 3),
        mouse(MouseEventKind::ScrollRight, 3, 3),
        mouse(MouseEventKind::Moved, 2, 1),
        mouse(MouseEventKind::Down(MouseButton::Left), 4, 2),
        mouse(MouseEventKind::Drag(MouseButton::Left), 0, 0),
        mouse(MouseEventKind::Drag(MouseButton::Left), 70, 20),
        mouse(MouseEventKind::Up(MouseButton::Left), 70, 20),
        key(KeyCode::Char('?')),
        key(KeyCode::Char('x')),
        key(KeyCode::Char('9')),
        key(KeyCode::BackTab),
    ];
    events.extend((0..=pages).map(|_| key(KeyCode::Tab)));
    events
}

/// The phase 5 gate: the viewer opens every corpus file that decodes, and
/// survives every action on every page at a full and a tiny size. The first
/// screen of each is a snapshot, to look at.
#[test]
fn opens_every_corpus_file() {
    let mut files: Vec<PathBuf> = std::fs::read_dir(corpus_dir())
        .expect("corpus directory")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.to_string_lossy().contains(".drawio"))
        .collect();
    files.sort();
    let mut opened = 0;
    for path in &files {
        let input = std::fs::read(path).expect("corpus file");
        let Ok(pages) = convert(&input, &Options::default()) else {
            continue;
        };
        opened += 1;
        let count = pages.len();
        let name = path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .replace('.', "_");
        let mut viewer = Viewer::new(pages, &RasterOptions::default(), ColorDepth::TrueColor, 0);
        for (width, height) in [(80, 24), (12, 3)] {
            let mut terminal = terminal(width, height);
            let first = draw(&mut terminal, &mut viewer);
            if width == 80 {
                insta::assert_snapshot!(name.clone(), first.join("\n"));
            }
            for event in script(count) {
                viewer.handle(&event);
                draw(&mut terminal, &mut viewer);
                assert!(!viewer.quit(), "{}", path.display());
            }
        }
    }
    assert!(opened >= 15, "only {opened} files opened");
}

#[test]
fn keys_scroll_by_a_cell_a_screen_or_to_an_edge() {
    let mut viewer = open("connections.drawio");
    let mut terminal = terminal(20, 7);
    draw(&mut terminal, &mut viewer);
    let max = viewer.views[0].state.max_offset();
    assert!(max.x > 20 && max.y > 6, "the drawing overflows: {max:?}");

    viewer.handle(&key(KeyCode::Down));
    viewer.handle(&key(KeyCode::Char('l')));
    assert_eq!(offset(&viewer), Position::new(2, 1));
    viewer.handle(&key(KeyCode::PageDown));
    // The body is the screen less the bottom line: 6 rows.
    assert_eq!(offset(&viewer), Position::new(2, 7));
    viewer.handle(&with(KeyCode::Right, KeyModifiers::SHIFT));
    assert_eq!(offset(&viewer), Position::new(22, 7));
    viewer.handle(&key(KeyCode::Char('$')));
    viewer.handle(&key(KeyCode::Char('G')));
    assert_eq!(offset(&viewer), max);
    viewer.handle(&key(KeyCode::Home));
    viewer.handle(&key(KeyCode::Char('0')));
    assert_eq!(offset(&viewer), Position::new(0, 0));
}

#[test]
fn the_bottom_line_shows_the_page_and_the_visible_range() {
    let mut viewer = open("connections.drawio");
    let mut wide = terminal(40, 7);
    let screen = draw(&mut wide, &mut viewer);
    let bottom = screen.last().unwrap();
    let size = viewer.views[0].state.content_size();
    let range = format!("cols 1-40 of {}  rows 1-6 of {} ", size.width, size.height);
    assert!(bottom.starts_with(" Page-1 "), "{bottom:?}");
    assert!(bottom.ends_with(&range), "{bottom:?}");

    // Too narrow for both: the page wins.
    let mut narrow = terminal(20, 7);
    let screen = draw(&mut narrow, &mut viewer);
    let bottom = screen.last().unwrap();
    assert!(bottom.starts_with(" Page-1  ?: keys"), "{bottom:?}");
    assert!(!bottom.contains("cols"), "{bottom:?}");
    let mut tiny = terminal(4, 3);
    let screen = draw(&mut tiny, &mut viewer);
    assert_eq!(screen.last().unwrap(), " Pag");
}

#[test]
fn pages_turn_with_wrap_around_and_digits_jump() {
    let mut viewer = open("colours.drawio");
    assert_eq!(viewer.pages().len(), 3);
    let mut terminal = terminal(80, 24);
    let bottom = |terminal: &mut Terminal<TestBackend>, viewer: &mut Viewer| {
        draw(terminal, viewer).last().unwrap().clone()
    };
    assert!(bottom(&mut terminal, &mut viewer).starts_with(" Auto (1/3) "));
    viewer.handle(&key(KeyCode::BackTab));
    assert!(bottom(&mut terminal, &mut viewer).starts_with(" None (3/3) "));
    viewer.handle(&key(KeyCode::Tab));
    viewer.handle(&key(KeyCode::Char('n')));
    assert!(bottom(&mut terminal, &mut viewer).starts_with(" Simple (2/3) "));
    viewer.handle(&key(KeyCode::Char('3')));
    assert_eq!(viewer.current, 2);
    // No page 9: nothing changes.
    viewer.handle(&key(KeyCode::Char('9')));
    assert_eq!(viewer.current, 2);
}

#[test]
fn each_page_keeps_its_scroll_position() {
    let mut viewer = open("colours.drawio");
    let mut terminal = terminal(10, 4);
    draw(&mut terminal, &mut viewer);
    viewer.handle(&key(KeyCode::Char('l')));
    viewer.handle(&key(KeyCode::Tab));
    draw(&mut terminal, &mut viewer);
    assert_eq!(offset(&viewer), Position::new(0, 0));
    viewer.handle(&key(KeyCode::BackTab));
    assert_eq!(offset(&viewer), Position::new(2, 0));
}

#[test]
fn the_bottom_line_names_the_node_under_the_mouse() {
    let mut viewer = open("rectangle.drawio");
    let mut terminal = terminal(80, 24);
    draw(&mut terminal, &mut viewer);
    viewer.handle(&mouse(MouseEventKind::Moved, 2, 1));
    let screen = draw(&mut terminal, &mut viewer);
    let bottom = screen.last().unwrap();
    assert!(bottom.contains("Hello | box 2"), "{bottom:?}");
    // Off the drawing, the hint comes back.
    viewer.handle(&mouse(MouseEventKind::Moved, 70, 20));
    let screen = draw(&mut terminal, &mut viewer);
    assert!(screen.last().unwrap().contains("?: keys"));
}

#[test]
fn the_bottom_line_names_an_edge_and_its_ends() {
    let mut viewer = open("edges.drawio");
    let mut terminal = terminal(80, 24);
    draw(&mut terminal, &mut viewer);
    let page = &viewer.pages()[0];
    let grid = &viewer.views[0].grid;
    let (index, owner) = grid
        .cells
        .iter()
        .enumerate()
        .find_map(|(i, cell)| {
            let owner = usize::try_from(cell.owner?).ok()?;
            matches!(page.scene.items[owner], Item::Edge(_)).then_some((i, owner))
        })
        .expect("an edge cell");
    let Item::Edge(edge) = &page.scene.items[owner] else {
        unreachable!()
    };
    let id = edge.id.clone();
    let width = usize::from(grid.width);
    let column = u16::try_from(index % width).unwrap();
    let row = u16::try_from(index / width).unwrap();
    viewer.handle(&mouse(MouseEventKind::Moved, column, row));
    let screen = draw(&mut terminal, &mut viewer);
    let bottom = screen.last().unwrap();
    assert!(bottom.contains(&format!("edge {id} | ")), "{bottom:?}");
    assert!(bottom.contains(" -> "), "{bottom:?}");
}

#[test]
fn a_drag_moves_the_drawing_with_the_mouse() {
    let mut viewer = open("connections.drawio");
    let mut terminal = terminal(20, 7);
    draw(&mut terminal, &mut viewer);
    viewer.handle(&mouse(MouseEventKind::Down(MouseButton::Left), 10, 4));
    viewer.handle(&mouse(MouseEventKind::Drag(MouseButton::Left), 4, 2));
    assert_eq!(offset(&viewer), Position::new(6, 2));
    // Dragging back past the start stops at the edge.
    viewer.handle(&mouse(MouseEventKind::Drag(MouseButton::Left), 19, 6));
    assert_eq!(offset(&viewer), Position::new(0, 0));
    viewer.handle(&mouse(MouseEventKind::Up(MouseButton::Left), 19, 6));
    viewer.handle(&mouse(MouseEventKind::Drag(MouseButton::Left), 0, 0));
    assert_eq!(
        offset(&viewer),
        Position::new(0, 0),
        "no drag after release"
    );
}

#[test]
fn the_wheel_scrolls_down_and_with_shift_sideways() {
    let mut viewer = open("connections.drawio");
    let mut terminal = terminal(20, 7);
    draw(&mut terminal, &mut viewer);
    viewer.handle(&mouse(MouseEventKind::ScrollDown, 1, 1));
    assert_eq!(offset(&viewer), Position::new(0, 3));
    viewer.handle(&Event::Mouse(MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 1,
        row: 1,
        modifiers: KeyModifiers::SHIFT,
    }));
    assert_eq!(offset(&viewer), Position::new(6, 3));
    viewer.handle(&mouse(MouseEventKind::ScrollLeft, 1, 1));
    viewer.handle(&mouse(MouseEventKind::ScrollUp, 1, 1));
    assert_eq!(offset(&viewer), Position::new(0, 0));
}

#[test]
fn help_opens_and_any_key_closes_it() {
    let mut viewer = open("rectangle.drawio");
    let mut terminal = terminal(80, 24);
    viewer.handle(&key(KeyCode::Char('?')));
    let screen = draw(&mut terminal, &mut viewer);
    insta::assert_snapshot!("help", screen.join("\n"));
    // The key that closes the help does nothing else.
    viewer.handle(&key(KeyCode::Tab));
    assert!(!viewer.help);
    assert!(!viewer.quit());
    let screen = draw(&mut terminal, &mut viewer);
    assert!(!screen.join("\n").contains("Keys"));
}

#[test]
fn the_help_border_is_ascii_for_the_ascii_profile() {
    let input = std::fs::read(corpus_dir().join("rectangle.drawio")).unwrap();
    let mut viewer = viewer_of(&input, GlyphProfile::Ascii);
    let mut terminal = terminal(80, 24);
    viewer.handle(&key(KeyCode::Char('?')));
    let screen = draw(&mut terminal, &mut viewer).join("\n");
    assert!(screen.contains("+ Keys ---"), "{screen}");
    assert!(!screen.contains('┌'), "{screen}");
}

#[test]
fn q_esc_and_ctrl_c_quit_even_from_the_help() {
    for event in [
        key(KeyCode::Char('q')),
        key(KeyCode::Esc),
        with(KeyCode::Char('c'), KeyModifiers::CONTROL),
    ] {
        let mut viewer = open("rectangle.drawio");
        viewer.handle(&key(KeyCode::Char('?')));
        viewer.handle(&event);
        assert!(viewer.quit(), "{event:?}");
    }
}

#[test]
fn an_empty_page_or_file_says_so() {
    let mut viewer = viewer_of(
        br#"<mxfile><diagram name="Blank"/></mxfile>"#,
        GlyphProfile::Unicode,
    );
    let mut terminal = terminal(30, 4);
    let screen = draw(&mut terminal, &mut viewer);
    assert!(screen[0].starts_with("This page is empty."), "{screen:?}");
    for event in script(1) {
        viewer.handle(&event);
        draw(&mut terminal, &mut viewer);
    }

    let mut viewer = viewer_of(b"<mxfile/>", GlyphProfile::Unicode);
    let screen = draw(&mut terminal, &mut viewer);
    assert!(
        screen[0].starts_with("This file has no pages."),
        "{screen:?}"
    );
    for event in script(0) {
        viewer.handle(&event);
        draw(&mut terminal, &mut viewer);
    }
}
