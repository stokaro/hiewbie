//! Exercise the live terminal diff across resizes in the dialog inventory.
use super::*;
use crate::settings::Theme;
use ratatui::buffer::Buffer;
use ratatui::layout::Position;
use ratatui::style::Modifier;
use std::cell::RefCell;

// Other tests repeat the same walks for each individual key. Only the single
// resize walk below needs a terminal per context and a record of what it saw.
thread_local! {
    static VISITED: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

pub(super) fn editor(context: &str, app: &mut Ui<MemorySource>) {
    if VISITED.with_borrow(Option::is_none) {
        return;
    }
    let before = snapshot(app);
    check(context, |frame| app.render(frame));
    assert!(
        snapshot(app) == before,
        "{context} changed the 100×30 frame, caret or document after resize"
    );
}

fn draw(
    terminal: &mut Terminal<TestBackend>,
    render: &mut impl FnMut(&mut Frame<'_>),
    context: &str,
) -> (Buffer, Option<Position>) {
    let area = terminal.draw(render).unwrap().area;
    // A hidden caret can still have a remembered position on the old screen.
    let caret = terminal
        .backend()
        .cursor_visible()
        .then(|| terminal.get_cursor_position().unwrap());
    assert!(
        caret.is_none_or(|position| area.contains(position)),
        "{context} {area:?} {caret:?}"
    );
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer.area, area, "{context}");
    (buffer.clone(), caret)
}

fn check_palettes(context: &str, classic: &Buffer) {
    for cell in &classic.content {
        for theme in [Theme::HighContrast, Theme::Monochrome, Theme::Forest] {
            let adapted = palette::adapted(theme, cell);
            assert_eq!(adapted.symbol(), cell.symbol(), "{context} {theme:?}");
            assert!(
                !adapted
                    .modifier
                    .intersects(Modifier::HIDDEN | Modifier::DIM),
                "{context} {theme:?}"
            );
            if (cell.fg, cell.bg) != (Color::Reset, Color::Reset) {
                assert_ne!(adapted.fg, adapted.bg, "{context} {theme:?}");
            }
        }
    }
}

pub(in crate::terminal) fn check(context: &str, mut render: impl FnMut(&mut Frame<'_>)) {
    if VISITED.with_borrow(Option::is_none) {
        return;
    }
    VISITED.with_borrow_mut(|seen| seen.as_mut().unwrap().push(context.to_owned()));
    let mut term = Terminal::new(TestBackend::new(80, 25)).unwrap();
    let before = draw(&mut term, &mut render, context);
    check_palettes(context, &before.0);
    for (width, height) in [
        (335, 35),
        (132, 50),
        (79, 24),
        (60, 12),
        (40, 10),
        (32, 7),
        (24, 6),
        // Cross each minimum separately, then lose the entire viewport.
        (23, 25),
        (80, 5),
        (23, 5),
        (23, 4),
        (22, 5),
        (22, 4),
        (1, 1),
        (0, 0),
        (80, 25),
    ] {
        term.backend_mut().resize(width, height);
        let frame = draw(&mut term, &mut render, context);
        check_palettes(context, &frame.0);
        // Compare the actual cells after the diff, including styles and spaces.
        let mut fresh = Terminal::new(TestBackend::new(width, height)).unwrap();
        assert!(
            frame == draw(&mut fresh, &mut render, context),
            "{context} after resize to {width}×{height} differs from a fresh draw"
        );
        if (width, height) == (80, 25) {
            assert!(frame == before, "{context} differs at 80×25 after resizing");
        }
    }
}

#[test]
fn dialog_resize_and_palettes_preserve_every_context() {
    VISITED.set(Some(Vec::new()));
    let mut output = String::new();
    record_contexts(&mut output);
    let seen = VISITED.take().unwrap();
    let expected: Vec<_> = output
        .lines()
        .map(|line| line.split('|').nth(1).unwrap().trim())
        .collect();
    assert!(!expected.is_empty());
    assert_eq!(seen, expected);
}
