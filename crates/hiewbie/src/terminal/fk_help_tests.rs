//! HIEW 8.63's Help frames in Search, Hex edit and Decode edit (FK-38),
//! measured at 80x25 and 100x35 in the #907 function-key sweep.
//! The wide layout tests cover WIDE-03, WIDE-04 and WIDE-05.

use super::*;
use ratatui::buffer::Buffer;

/// Assert a green (20h) double frame at `top`,`left` of `width` by `height`
/// with `title` centered in its top border.
pub(in crate::terminal) fn assert_help_frame(
    frame: &Buffer,
    (top, left, width, height): (u16, u16, u16, u16),
    title: &str,
) {
    let right = left + width - 1;
    let bottom = top + height - 1;
    let row = |y: u16| {
        (left..=right)
            .map(|x| frame[(x, y)].symbol())
            .collect::<String>()
    };
    let border = row(top);
    assert!(border.starts_with('╔') && border.ends_with('╗'), "{border}");
    let inset = (usize::from(width) - title.chars().count()) / 2;
    assert_eq!(
        border
            .chars()
            .skip(inset)
            .take(title.chars().count())
            .collect::<String>(),
        title
    );
    let base = row(bottom);
    assert!(base.starts_with('╚') && base.ends_with('╝'), "{base}");
    for y in top + 1..bottom {
        assert_eq!(frame[(left, y)].symbol(), "║", "{left},{y}");
        assert_eq!(frame[(right, y)].symbol(), "║", "{right},{y}");
    }
    for (x, y) in [(left, top), (right, bottom), (left + 1, top + 1)] {
        assert_eq!(
            (frame[(x, y)].fg, frame[(x, y)].bg),
            (Color::Black, Color::Green)
        );
    }
    // Nothing of the frame above or below it.
    assert_ne!(frame[(left, top - 1)].symbol(), "╔");
    assert_ne!(frame[(left, bottom + 1)].symbol(), "╚");
}

fn help_frame(ui: &mut Ui<MemorySource>, width: u16, height: u16) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend().buffer().clone()
}

#[test]
fn forest_help_panel_and_selection_are_distinct_from_the_editor() {
    let mut app = ui(&[0x90; 64]);
    app.dispatch(Command::SetMode(ViewMode::Code));
    key(&mut app, KeyCode::F(1));
    let frame = help_frame(&mut app, 160, 45);
    let (left, top) = (0..45)
        .find_map(|y| {
            (0..160)
                .find(|&x| frame[(x, y)].symbol() == "╔")
                .map(|x| (x, y))
        })
        .unwrap();
    let forest =
        |frame: &Buffer, x, y| palette::adapted(crate::settings::Theme::Forest, &frame[(x, y)]).bg;
    let panel = forest(&frame, left, top);
    let focus = forest(&frame, left + 3, top + 1);
    assert_eq!(frame[(left + 3, top + 2)].bg, Color::Green);
    assert_eq!(panel, forest(&frame, left + 1, top + 1));
    assert_eq!(panel, forest(&frame, left + 3, top + 2));
    assert_ne!(panel, forest(&frame, 1, top + 2));
    assert_ne!(panel, focus);

    key(&mut app, KeyCode::Down);
    let moved = help_frame(&mut app, 160, 45);
    assert_eq!(panel, forest(&moved, left + 3, top + 1));
    assert_eq!(focus, forest(&moved, left + 3, top + 2));
}

/// HIEW 8.63: F1 opens Help at 4,6 68×17 in Search and 3,6 68×19 in Hex edit
/// at 80x25, and at 9,6 88×17 and 8,6 88×20 at 100x35. Decode edit keeps
/// 4,6 68×17 and 9,6 88×17. Extra rows scroll inside the frame.
#[test]
fn fk38_search_and_edit_help_use_hiews_frames_at_80x25_and_100x35() {
    let data = [0x90_u8; 64];
    for ((width, height), search, hex_edit, decode_edit) in [
        ((80, 25), (4, 6, 68, 17), (3, 6, 68, 19), (4, 6, 68, 17)),
        ((100, 35), (9, 6, 88, 17), (8, 6, 88, 20), (9, 6, 88, 17)),
    ] {
        let mut ui = ui(&data);
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::F(1));
        assert_help_frame(&help_frame(&mut ui, width, height), search, "[FindEdit]");
        key(&mut ui, KeyCode::End);
        let last = help_frame(&mut ui, width, height);
        assert_help_frame(&last, search, "[FindEdit]");
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::Esc);
        assert!(ui.dialog.is_none());

        key(&mut ui, KeyCode::F(3));
        type_text(&mut ui, "4");
        key(&mut ui, KeyCode::F(1));
        assert_help_frame(&help_frame(&mut ui, width, height), hex_edit, "[HexEdit]");
        key(&mut ui, KeyCode::End);
        assert_help_frame(&help_frame(&mut ui, width, height), hex_edit, "[HexEdit]");
        key(&mut ui, KeyCode::Esc);
        assert_eq!(ui.pending_nibble, Some(4));
        assert_eq!(bytes(&mut ui), data);
        key(&mut ui, KeyCode::Esc);

        ui.dispatch(Command::SetMode(ViewMode::Code));
        key(&mut ui, KeyCode::F(3));
        key(&mut ui, KeyCode::F(1));
        assert_help_frame(
            &help_frame(&mut ui, width, height),
            decode_edit,
            "[CodeEdit]",
        );
        key(&mut ui, KeyCode::Esc);
        assert!(ui.editor.is_editing());
        assert_eq!(bytes(&mut ui), data);
        assert!(!ui.editor.document().is_dirty());
    }
}

/// The reference has six side columns on either side at 80 and 100.
/// Keep the measured 100-column frame centered on larger terminals.
#[test]
fn xlat_help_limits_its_width_and_keeps_the_selection_through_resize() {
    let source = b"\xcf\xf0\xe8\xe2\xe5\xf2";
    for wide in [false, true] {
        let mut app = ui(source);
        app.profile_layout.wide = wide;
        app.dispatch(Command::SetMode(ViewMode::Text));
        let original = screen(&mut app, 160, 35);
        key(&mut app, KeyCode::F(8));
        let chooser = screen(&mut app, 160, 35);
        key(&mut app, KeyCode::F(1));
        for (columns, lines) in [
            (160u16, 35u16),
            (80, 25),
            (100, 35),
            (101, 35),
            (240, 35),
            (300, 35),
            (335, 35),
        ] {
            let frame = help_frame(&mut app, columns, lines);
            let width = if wide { columns.min(100) } else { columns } - 12;
            let left = (columns - width) / 2;
            let height = if wide && columns > 100 { 8 } else { 6 };
            let top = (lines - height).div_ceil(2);
            assert_help_frame(&frame, (top, left, width, height), "[XlatTable]");
            assert_eq!(frame[(left + 2, top + 1)].bg, Color::Black);
            assert_eq!(frame[(left + width - 3, top + 1)].bg, Color::Black);
            assert_eq!(frame[(left + width - 2, top + 1)].bg, Color::Green);
            assert_eq!(frame[(left + width + 2, top + 2)].bg, Color::Black);
        }
        key(&mut app, KeyCode::End);
        let last = screen(&mut app, 80, 25);
        assert!(last.contains("Detect"));
        let _ = screen(&mut app, 23, 5);
        assert_eq!(screen(&mut app, 80, 25), last);
        key(&mut app, KeyCode::Esc);
        assert_eq!(screen(&mut app, 160, 35), chooser);
        key(&mut app, KeyCode::Esc);
        assert_eq!(screen(&mut app, 160, 35), original);
        assert_eq!(bytes(&mut app), source);
        assert!(!app.editor.document().is_dirty());
    }
}

/// WIDE-04 makes both native commands visible together. Shrinking the
/// terminal keeps the selected command, even when it must scroll.
#[test]
fn xlat_help_shows_both_text_commands_only_when_the_six_rows_fit() {
    for wide in [false, true] {
        let mut app = ui(b"ABCD");
        app.profile_layout.wide = wide;
        app.dispatch(Command::SetMode(ViewMode::Text));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(1));
        for (columns, lines) in [(100, 14), (101, 13), (101, 14), (160, 35), (160, 13)] {
            let frame = help_frame(&mut app, columns, lines);
            let expanded = wide && columns > 100 && lines >= 14;
            let height = if expanded { 8 } else { 6 };
            let top = (lines - height).div_ceil(2);
            let width = if wide { columns.min(100) } else { columns } - 12;
            let left = (columns - width) / 2;
            assert_help_frame(&frame, (top, left, width, height), "[XlatTable]");
            let content = |row| {
                (left + 1..left + width - 1)
                    .map(|column| frame[(column, top + row)].symbol())
                    .collect::<String>()
            };
            for (row, key) in [(1, "F4"), (2, "F6"), (3, "F8"), (4, "F9")] {
                assert!(content(row).trim_start().starts_with(key));
            }
            if expanded {
                assert!(content(5).trim_start().starts_with("F2") && content(5).contains("Native"));
                assert!(content(6).trim_start().starts_with("F7") && content(6).contains("Detect"));
            }
        }
        key(&mut app, KeyCode::End);
        for (columns, lines) in [(101, 14), (100, 14), (160, 13), (160, 35)] {
            let frame = help_frame(&mut app, columns, lines);
            let height = if wide && columns > 100 && lines >= 14 {
                8
            } else {
                6
            };
            let y = (lines - height).div_ceil(2) + height - 2;
            let x = if wide { (columns - 88) / 2 } else { 6 };
            assert_eq!(frame[(x + 2, y)].bg, Color::Black);
            let last = (x + 1..x + 25)
                .map(|column| frame[(column, y)].symbol())
                .collect::<String>();
            assert!(last.contains("Detect"), "{last}");
        }
        key(&mut app, KeyCode::Up);
        key(&mut app, KeyCode::Char(' '));
        assert!(screen(&mut app, 160, 35).contains("Native encodings"));
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none());
        assert_eq!(bytes(&mut app), b"ABCD");
        assert!(!app.editor.document().is_dirty());
    }
}

#[test]
fn xlat_help_keeps_four_visible_rows_in_hex_and_decode() {
    for mode in [ViewMode::Hex, ViewMode::Code] {
        let mut app = hex_with_fixture_table(b"ABCD");
        app.dispatch(Command::SetMode(mode));
        let original = screen(&mut app, 160, 35);
        alt(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(1));
        assert_help_frame(
            &help_frame(&mut app, 160, 35),
            (15, 36, 88, 6),
            "[XlatTable]",
        );
        key(&mut app, KeyCode::Esc);
        key(&mut app, KeyCode::Esc);
        assert_eq!(screen(&mut app, 160, 35), original);
    }
}

/// A resize moves both the frame and the close mark. An old press cannot
/// close the new frame or consume a half-entered Hex byte below it.
#[test]
fn xlat_help_mouse_tracks_the_centered_frame_during_hex_edit() {
    use ratatui::crossterm::event::{
        MouseButton::Left,
        MouseEventKind::{Down, Up},
    };

    let source = b"ABCD";
    let mut app = hex_with_fixture_table(source);
    app.hex_rows.wide = true;
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Char('f'));
    let edit = screen(&mut app, 160, 35);
    alt(&mut app, KeyCode::F(8));
    let chooser = screen(&mut app, 160, 35);
    key(&mut app, KeyCode::F(1));
    let old = close_control(&screen(&mut app, 100, 35));
    assert_eq!(pointer(&mut app, Down(Left), old.0, old.1), None);

    let help = screen(&mut app, 160, 35);
    let mark = close_control(&help);
    assert_eq!(mark, (124, 14));
    assert_eq!(pointer(&mut app, Up(Left), old.0, old.1), None);
    assert_eq!(screen(&mut app, 160, 35), help);
    assert_help_frame(
        &help_frame(&mut app, 160, 35),
        (15, 36, 88, 6),
        "[XlatTable]",
    );
    assert_eq!(pointer(&mut app, Down(Left), 6, 17), None);
    assert_eq!(screen(&mut app, 160, 35), help);
    assert_eq!(
        pointer(&mut app, Down(Left), 38, 17),
        Some(UiAction::Continue)
    );
    assert_eq!(help_frame(&mut app, 160, 35)[(38, 17)].bg, Color::Black);
    assert_eq!(pointer(&mut app, Down(Left), mark.0, mark.1), None);
    assert_eq!(
        pointer(&mut app, Up(Left), mark.0, mark.1),
        Some(UiAction::Continue)
    );
    assert_eq!(screen(&mut app, 160, 35), chooser);
    key(&mut app, KeyCode::Esc);
    assert_eq!(screen(&mut app, 160, 35), edit);
    assert_eq!(app.pending_nibble, Some(15));
    assert!(app.editor.is_editing());
    assert_eq!(app.editor.cursor().get(), 0);
    assert_eq!(bytes(&mut app), source);
    assert!(!app.editor.document().is_dirty());
}

/// The temporary Hex row command does not change the translation window.
#[test]
fn xlat_help_uses_the_startup_layout_after_a_hex_row_switch() {
    for wide in [false, true] {
        let mut app = ui(b"ABCD");
        app.profile_layout.wide = wide;
        app.hex_rows.wide = wide;
        app.dispatch(Command::SetMode(ViewMode::Hex));
        let _ = screen(&mut app, 160, 35);
        key(&mut app, KeyCode::F(1));
        key(&mut app, KeyCode::End);
        key(&mut app, KeyCode::Char(' '));
        assert_eq!(app.hex_rows.wide, !wide);
        app.dispatch(Command::SetMode(ViewMode::Text));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(1));
        let frame = help_frame(&mut app, 160, 35);
        let expected = if wide {
            (14, 36, 88, 8)
        } else {
            (15, 6, 148, 6)
        };
        assert_help_frame(&frame, expected, "[XlatTable]");
    }
}

#[test]
fn catalog_help_follows_the_profile_and_returns_to_the_filtered_row() {
    use ratatui::crossterm::event::{
        MouseButton::Left,
        MouseEventKind::{Down, Up},
    };
    for wide in [false, true] {
        let source = b"\xcf\xf0\xe8\xe2\xe5\xf2";
        let mut app = ui(source);
        app.profile_layout.wide = wide;
        app.dispatch(Command::SetMode(ViewMode::Text));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(2));
        type_text(&mut app, "1251");
        let filtered = screen(&mut app, 335, 35);
        assert!(filtered.contains("Привет"));
        for code in [KeyCode::F(1), KeyCode::Char('g')] {
            if code == KeyCode::F(1) {
                key(&mut app, code);
            } else {
                control(&mut app, code);
            }
            key(&mut app, KeyCode::End);
            for cols in [80u16, 100, 101, 160, 335] {
                let frame = help_frame(&mut app, cols, 35);
                let width = if wide { cols.min(100) } else { cols } - 12;
                let left = (cols - width) / 2;
                assert_help_frame(&frame, (11, left, width, 13), "[Encoding]");
                assert_eq!(frame[(left + 2, 22)].bg, Color::Black);
                assert!(!app.has_input_caret());
            }
            if wide {
                assert_eq!(pointer(&mut app, Down(Left), 6, 12), None);
                assert_eq!(
                    pointer(&mut app, Down(Left), 125, 12),
                    Some(UiAction::Continue)
                );
                assert_eq!(help_frame(&mut app, 335, 35)[(125, 12)].bg, Color::Black);
            }
            // The close box of the catalog is visible above the child.
            let (x, y) = if wide { (211, 10) } else { (329, 10) };
            assert_eq!(pointer(&mut app, Down(Left), x, y), None);
            assert_eq!(pointer(&mut app, Up(Left), x, y), Some(UiAction::Continue));
            assert_eq!(screen(&mut app, 335, 35), filtered);
            assert!(app.has_input_caret());
        }
        key(&mut app, KeyCode::Enter);
        assert!(screen(&mut app, 335, 35).contains("Привет"));
        assert_unchanged(&mut app, source);
    }
}

#[test]
fn wide_help_fits_short_rows_and_reserves_room_for_long_rows() {
    let mut app = ui(b"test");
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(1));
    assert_help_frame(&help_frame(&mut app, 335, 35), (3, 123, 88, 29), "[Hex]");
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(7));
    key(&mut app, KeyCode::F(1));
    assert_help_frame(
        &help_frame(&mut app, 335, 35),
        (9, 123, 88, 17),
        "[FindEdit]",
    );
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    // One long row would lose its last two cells in an 88-column frame.
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Char('F'));
    key(&mut app, KeyCode::F(1));
    assert_help_frame(
        &help_frame(&mut app, 335, 35),
        (8, 122, 90, 20),
        "[HexEdit]",
    );
    // At 101 columns the original side margins still cost one cell.
    assert_help_frame(&help_frame(&mut app, 101, 35), (8, 5, 90, 20), "[HexEdit]");
    assert!(!screen(&mut app, 101, 35).contains('►'));
    let original = screen(&mut app, 335, 35);
    key(&mut app, KeyCode::End);
    let last = screen(&mut app, 335, 35);
    assert!(!original.contains('►') && !last.contains('►'));
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.pending_nibble, Some(15));
    assert!(app.editor.is_editing());
}
