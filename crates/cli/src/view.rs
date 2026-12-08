//! `drawtui view`: a full-screen viewer that scrolls a diagram on both axes,
//! switches pages, and names the element under the mouse (Q7, Q15).
//!
//! [`Viewer`] holds the state and turns events into changes, and draws a
//! frame; [`run`] connects it to the terminal. The split lets the tests drive
//! the viewer with ratatui's test backend.
//!
//! The viewer's own text, in the bottom line and the help, is ASCII. The
//! help's border follows the glyph profile: box drawing, or ASCII for fonts
//! without it.

use std::io;
use std::time::Duration;

use drawtui_core::{
    ColorDepth, GlyphProfile, Grid, Item, Label, Node, NodeKind, PageScene, RasterOptions, raster,
};
use drawtui_ratatui::{SceneView, SceneViewState};
use ratatui::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::crossterm::execute;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::symbols::border;
use ratatui::text::{Line, Text};
use ratatui::widgets::{Block, Clear, Paragraph};
use ratatui::{DefaultTerminal, Frame};

/// Rows one notch of the mouse wheel scrolls. Sideways, and for the arrow
/// keys, columns move twice as far as rows, since a cell is about twice as
/// tall as it is wide.
const WHEEL_ROWS: u16 = 3;

/// The keys, as the help lists them.
const HELP: &[(&str, &str)] = &[
    ("arrows  h j k l", "scroll"),
    ("Shift+arrows  H J K L", "scroll a screen"),
    ("PgUp PgDn  b Space", "scroll a screen up, down"),
    ("Home End  g G", "top, bottom"),
    ("0 $", "left edge, right edge"),
    ("Tab Shift+Tab  n p", "next, previous page"),
    ("1 to 9", "page 1 to 9"),
    ("wheel, Shift+wheel", "scroll down, sideways"),
    ("drag", "move the drawing"),
    ("point", "name the element below"),
    ("?", "close this help"),
    ("q  Esc", "quit"),
];

/// The viewer's state: the pages, each with its Grid and scroll position,
/// and what the mouse is doing.
pub(crate) struct Viewer {
    pages: Vec<PageScene>,
    views: Vec<PageView>,
    current: usize,
    depth: ColorDepth,
    /// Whether to draw borders in ASCII, as the `Ascii` glyph profile does.
    ascii: bool,
    /// The terminal cell under the mouse, once it has moved.
    pointer: Option<Position>,
    drag: Option<Drag>,
    help: bool,
    quit: bool,
}

/// What the viewer keeps per page.
struct PageView {
    grid: Grid,
    state: SceneViewState,
}

/// A drag in progress: where it started, and the offset then.
#[derive(Clone, Copy)]
struct Drag {
    from: Position,
    offset: Position,
}

impl Viewer {
    /// A viewer of `pages`, opened at page `start`, counted from 0. Each page
    /// is rasterised once, here.
    pub(crate) fn new(
        pages: Vec<PageScene>,
        raster_opts: &RasterOptions,
        depth: ColorDepth,
        start: usize,
    ) -> Self {
        let views = pages
            .iter()
            .map(|page| PageView {
                grid: raster(&page.scene, raster_opts),
                state: SceneViewState::default(),
            })
            .collect();
        Self {
            current: start.min(pages.len().saturating_sub(1)),
            pages,
            views,
            depth,
            ascii: raster_opts.glyphs == GlyphProfile::Ascii,
            pointer: None,
            drag: None,
            help: false,
            quit: false,
        }
    }

    /// The pages, as converted.
    pub(crate) fn pages(&self) -> &[PageScene] {
        &self.pages
    }

    /// Draws the page and the bottom line, and the help over them if open.
    pub(crate) fn draw(&mut self, frame: &mut Frame<'_>) {
        let [body, bottom] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(frame.area());
        let (Some(page), Some(PageView { grid, state })) = (
            self.pages.get(self.current),
            self.views.get_mut(self.current),
        ) else {
            frame.render_widget(Paragraph::new("This file has no pages."), body);
            return;
        };
        let view = SceneView::new(&page.scene, grid).with_color_depth(self.depth);
        frame.render_stateful_widget(view, body, state);
        if grid.cells.is_empty() {
            frame.render_widget(Paragraph::new("This page is empty."), body);
        }

        let hovered = self
            .pointer
            .and_then(|position| view.item_at(state, position));
        let middle = match hovered {
            Some(item) => describe(&page.scene.items, item),
            None if self.pages.len() > 1 => "Tab: next page   ?: keys   q: quit".to_owned(),
            None => "?: keys   q: quit".to_owned(),
        };
        let left = if self.pages.len() > 1 {
            format!(
                " {} ({}/{}) ",
                page.name,
                self.current + 1,
                self.pages.len()
            )
        } else {
            format!(" {} ", page.name)
        };
        let right = position(state);
        let bar = Style::new().add_modifier(Modifier::REVERSED);
        frame.render_widget(Block::new().style(bar), bottom);
        // The page always shows, then the position if it fits beside it;
        // the middle takes what is left, a space from each.
        let left_width = width(&left).min(bottom.width);
        let mut right_width = width(&right);
        if left_width.saturating_add(right_width) > bottom.width {
            right_width = 0;
        }
        let middle_width = bottom.width - left_width - right_width;
        let left_area = Rect::new(bottom.x, bottom.y, left_width, 1);
        let middle_area = Rect::new(
            bottom.x + left_width + 1,
            bottom.y,
            middle_width.saturating_sub(2),
            1,
        );
        let right_area = Rect::new(
            bottom.x + left_width + middle_width,
            bottom.y,
            right_width,
            1,
        );
        frame.render_widget(
            Line::styled(left, bar.add_modifier(Modifier::BOLD)),
            left_area,
        );
        frame.render_widget(Line::styled(middle, bar), middle_area);
        frame.render_widget(Line::styled(right, bar), right_area);

        if self.help {
            draw_help(frame, body, self.ascii);
        }
    }

    /// Applies one terminal event.
    pub(crate) fn handle(&mut self, event: &Event) {
        match event {
            Event::Key(key) => self.key(*key),
            Event::Mouse(mouse) => self.mouse(*mouse),
            _ => {}
        }
    }

    /// Whether the user asked to quit.
    pub(crate) fn quit(&self) -> bool {
        self.quit
    }

    fn key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.quit = true,
            KeyCode::Char('c') if control => self.quit = true,
            // Any other key closes the help, and does only that.
            _ if self.help => self.help = false,
            KeyCode::Char('?') => self.help = true,
            KeyCode::Tab | KeyCode::Char('n' | ']') => self.next_page(),
            KeyCode::BackTab | KeyCode::Char('p' | '[') => self.previous_page(),
            KeyCode::Char(digit @ '1'..='9') => {
                let index = digit
                    .to_digit(10)
                    .and_then(|n| usize::try_from(n).ok())
                    .and_then(|n| n.checked_sub(1))
                    .filter(|&index| index < self.pages.len());
                if let Some(index) = index {
                    self.go_to(index);
                }
            }
            code => {
                let Some(state) = self.state() else {
                    return;
                };
                let screen = state.viewport();
                let (page_rows, page_columns) = (screen.height.max(1), screen.width.max(1));
                match code {
                    KeyCode::Up if shift => state.scroll_up(page_rows),
                    KeyCode::Down if shift => state.scroll_down(page_rows),
                    KeyCode::Left if shift => state.scroll_left(page_columns),
                    KeyCode::Right if shift => state.scroll_right(page_columns),
                    KeyCode::Up | KeyCode::Char('k') => state.scroll_up(1),
                    KeyCode::Down | KeyCode::Char('j') => state.scroll_down(1),
                    KeyCode::Left | KeyCode::Char('h') => state.scroll_left(2),
                    KeyCode::Right | KeyCode::Char('l') => state.scroll_right(2),
                    KeyCode::Char('K') | KeyCode::PageUp | KeyCode::Char('b') => {
                        state.scroll_up(page_rows);
                    }
                    KeyCode::Char('J' | ' ') | KeyCode::PageDown => state.scroll_down(page_rows),
                    KeyCode::Char('H') => state.scroll_left(page_columns),
                    KeyCode::Char('L') => state.scroll_right(page_columns),
                    KeyCode::Home | KeyCode::Char('g') => {
                        state.set_offset(Position::new(state.offset().x, 0));
                    }
                    KeyCode::End | KeyCode::Char('G') => {
                        state.set_offset(Position::new(state.offset().x, state.max_offset().y));
                    }
                    KeyCode::Char('0' | '^') => {
                        state.set_offset(Position::new(0, state.offset().y));
                    }
                    KeyCode::Char('$') => {
                        state.set_offset(Position::new(state.max_offset().x, state.offset().y));
                    }
                    _ => {}
                }
            }
        }
    }

    fn mouse(&mut self, mouse: MouseEvent) {
        let position = Position::new(mouse.column, mouse.row);
        self.pointer = Some(position);
        let sideways = mouse.modifiers.contains(KeyModifiers::SHIFT);
        let drag = self.drag;
        let Some(state) = self.state() else {
            return;
        };
        match mouse.kind {
            MouseEventKind::ScrollDown if sideways => state.scroll_right(2 * WHEEL_ROWS),
            MouseEventKind::ScrollUp if sideways => state.scroll_left(2 * WHEEL_ROWS),
            MouseEventKind::ScrollDown => state.scroll_down(WHEEL_ROWS),
            MouseEventKind::ScrollUp => state.scroll_up(WHEEL_ROWS),
            MouseEventKind::ScrollRight => state.scroll_right(2 * WHEEL_ROWS),
            MouseEventKind::ScrollLeft => state.scroll_left(2 * WHEEL_ROWS),
            MouseEventKind::Down(MouseButton::Left) => {
                let offset = state.offset();
                self.drag = Some(Drag {
                    from: position,
                    offset,
                });
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(drag) = drag {
                    // The drawing follows the mouse, so the offset moves the
                    // other way.
                    let along = |offset: u16, from: u16, to: u16, max: u16| {
                        let moved = i32::from(offset) + i32::from(from) - i32::from(to);
                        u16::try_from(moved.clamp(0, i32::from(max))).unwrap_or(0)
                    };
                    let max = state.max_offset();
                    state.set_offset(Position::new(
                        along(drag.offset.x, drag.from.x, position.x, max.x),
                        along(drag.offset.y, drag.from.y, position.y, max.y),
                    ));
                }
            }
            MouseEventKind::Up(MouseButton::Left) => self.drag = None,
            _ => {}
        }
    }

    fn state(&mut self) -> Option<&mut SceneViewState> {
        self.views.get_mut(self.current).map(|view| &mut view.state)
    }

    /// The next page, or the first after the last.
    fn next_page(&mut self) {
        let count = self.pages.len().max(1);
        self.go_to((self.current + 1) % count);
    }

    /// The previous page, or the last before the first.
    fn previous_page(&mut self) {
        let count = self.pages.len().max(1);
        self.go_to((self.current + count - 1) % count);
    }

    fn go_to(&mut self, index: usize) {
        self.current = index;
        // A drag belongs to the page it started on.
        self.drag = None;
    }
}

/// Runs the viewer on the terminal until the user quits, then restores the
/// terminal, also after an error or a panic.
pub(crate) fn run(viewer: &mut Viewer) -> io::Result<()> {
    let mut terminal = ratatui::try_init()?;
    // ratatui's panic hook restores the terminal; this one, around it, also
    // stops the mouse reports, which would otherwise flood the shell.
    let restore = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(io::stdout(), DisableMouseCapture);
        restore(info);
    }));
    let result =
        execute!(io::stdout(), EnableMouseCapture).and_then(|()| event_loop(&mut terminal, viewer));
    let _ = execute!(io::stdout(), DisableMouseCapture);
    ratatui::restore();
    result
}

fn event_loop(terminal: &mut DefaultTerminal, viewer: &mut Viewer) -> io::Result<()> {
    while !viewer.quit() {
        terminal.draw(|frame| viewer.draw(frame))?;
        viewer.handle(&event::read()?);
        // Apply what queued up meanwhile, such as a burst of mouse moves,
        // before drawing again.
        while !viewer.quit() && event::poll(Duration::ZERO)? {
            viewer.handle(&event::read()?);
        }
    }
    Ok(())
}

/// One line about an item: its label, what it is, its id, and for a node its
/// link and custom properties; for an edge, what it connects.
fn describe(items: &[Item], item: &Item) -> String {
    let mut parts = Vec::new();
    match item {
        Item::Node(node) => {
            if let Some(text) = node
                .label
                .as_ref()
                .map(label_text)
                .filter(|t| !t.is_empty())
            {
                parts.push(text);
            }
            parts.push(format!("{} {}", kind(node), node.id));
            parts.extend(node.link.iter().cloned());
            parts.extend(node.properties.iter().map(|(k, v)| format!("{k}={v}")));
        }
        Item::Edge(edge) => {
            let text: Vec<String> = edge
                .labels
                .iter()
                .map(label_text)
                .filter(|t| !t.is_empty())
                .collect();
            if !text.is_empty() {
                parts.push(text.join(" / "));
            }
            parts.push(format!("edge {}", edge.id));
            let end = |id: &Option<String>| match id {
                Some(id) => name_of(items, id),
                None => "(loose)".to_owned(),
            };
            parts.push(format!("{} -> {}", end(&edge.source), end(&edge.target)));
        }
        _ => parts.push(format!("item {}", item.id())),
    }
    parts.join(" | ")
}

/// What a node is drawn as; for a box standing in for another draw.io
/// shape, that shape too.
fn kind(node: &Node) -> String {
    let drawn = match node.kind {
        NodeKind::Rect => "box",
        NodeKind::Rounded => "rounded box",
        NodeKind::Text => "text",
        NodeKind::ImagePlaceholder => "image",
        NodeKind::Container => "container",
        NodeKind::Swimlane { .. } => "swimlane",
        _ => "node",
    };
    let plain = ["", "label", "rect", "rectangle"];
    match node.kind {
        NodeKind::Rect | NodeKind::Rounded if !plain.contains(&node.source_shape.as_str()) => {
            format!("{drawn} ({})", node.source_shape)
        }
        _ => drawn.to_owned(),
    }
}

/// An item's label, or its id when it has none.
fn name_of(items: &[Item], id: &str) -> String {
    let label = items
        .iter()
        .find(|item| item.id() == id)
        .and_then(|item| match item {
            Item::Node(node) => node.label.as_ref().map(label_text),
            _ => None,
        });
    match label {
        Some(text) if !text.is_empty() => text,
        _ => id.to_owned(),
    }
}

/// A label's text on one line, its lines joined by spaces.
fn label_text(label: &Label) -> String {
    let text: Vec<String> = label
        .lines
        .iter()
        .map(|line| {
            line.iter()
                .map(|span| span.text.as_str())
                .collect::<String>()
        })
        .collect();
    text.join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Which columns and rows are in view, for each axis the drawing overflows.
fn position(state: &SceneViewState) -> String {
    let offset = state.offset();
    let screen = state.viewport();
    let size = state.content_size();
    let mut parts = Vec::new();
    for (what, first, shown, total) in [
        ("cols", offset.x, screen.width, size.width),
        ("rows", offset.y, screen.height, size.height),
    ] {
        if total > shown {
            let last = first.saturating_add(shown).min(total);
            parts.push(format!("{what} {}-{last} of {total}", first + 1));
        }
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("{} ", parts.join("  "))
    }
}

fn width(text: &str) -> u16 {
    u16::try_from(Line::raw(text).width()).unwrap_or(u16::MAX)
}

fn draw_help(frame: &mut Frame<'_>, body: Rect, ascii: bool) {
    let keys = HELP.iter().map(|(keys, _)| keys.len()).max().unwrap_or(0);
    let lines: Vec<Line<'_>> = HELP
        .iter()
        .map(|(k, what)| Line::raw(format!(" {k:<keys$}  {what} ")))
        .collect();
    let text = Text::from(lines);
    let area = Rect::new(
        0,
        0,
        u16::try_from(text.width())
            .unwrap_or(u16::MAX)
            .saturating_add(2),
        u16::try_from(text.height())
            .unwrap_or(u16::MAX)
            .saturating_add(2),
    );
    let area = body.centered(
        Constraint::Length(area.width),
        Constraint::Length(area.height),
    );
    let set = if ascii {
        border::Set {
            top_left: "+",
            top_right: "+",
            bottom_left: "+",
            bottom_right: "+",
            vertical_left: "|",
            vertical_right: "|",
            horizontal_top: "-",
            horizontal_bottom: "-",
        }
    } else {
        border::PLAIN
    };
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(text).block(Block::bordered().border_set(set).title(" Keys ")),
        area,
    );
}

#[cfg(test)]
mod tests;
