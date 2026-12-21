//! Adaptive Hex geometry and the full-width Text and Decode panes.

use super::*;

const WIDTHS: [u16; 15] = [
    23, 29, 30, 45, 46, 77, 78, 79, 80, 96, 140, 142, 160, 240, 300,
];

fn stride(columns: u16, wide: bool, long: bool) -> usize {
    match columns {
        0..=29 => 2,
        30..=45 => 4,
        46..=77 => 8,
        78..=141 => 16,
        142..=150 if long => 16,
        _ if wide => 32,
        _ => 16,
    }
}

#[test]
fn raw_pe32_plus_and_large_rows_fit_through_every_step() {
    for wide in [true, false] {
        let mut raw = ui(&[b'A'; 2048]);
        let mut image = ui(&pe_fixture());
        let source = LargeSource {
            len: 0x1_0000_1000,
            largest_read: Rc::new(Cell::new(0)),
        };
        let mut large = Ui::new(
            Editor::new(Document::new(source), false),
            "large.bin".into(),
        );
        raw.wide_rows = wide;
        image.wide_rows = wide;
        large.wide_rows = wide;
        large.dispatch(Command::Goto(FileOffset::new(0x1_0000_0000)));
        for width in WIDTHS.into_iter().chain([88, 89, 141, 150, 151, 80]) {
            let frame = screen(&mut raw, width, 25);
            let expected = stride(width, wide, false);
            assert_eq!(raw.bytes_per_row, expected);
            let second = frame.lines().nth(2).unwrap();
            assert!(second.contains(&format!("{expected:08X}:")));
            assert!(
                second.ends_with(&"A".repeat(expected)),
                "{width} {second:?}"
            );
            let long = stride(width, wide, true);
            let image_row = screen(&mut image, width, 25);
            let large_row = screen(&mut large, width, 25);
            for (row, actual) in [
                (&image_row, image.bytes_per_row),
                (&large_row, large.bytes_per_row),
            ] {
                assert_eq!(actual, long, "{width}");
                assert_eq!(row.lines().nth(1).unwrap().contains('`'), width >= 89);
            }
            assert_eq!(large.editor.cursor().get(), 0x1_0000_0000);
            assert!(
                large_row
                    .lines()
                    .next()
                    .unwrap()
                    .contains("00000001`00000000")
            );
        }
    }
}

#[test]
fn wide_rows_do_not_clip_text_code_or_the_function_bar() {
    for long in [false, true] {
        let bytes = if long { pe_fixture() } else { vec![b'A'; 2048] };
        for mode in [ViewMode::Text, ViewMode::Code] {
            let mut classic = ui(&bytes);
            classic.wide_rows = false;
            let mut wide = ui(&bytes);
            for app in [&mut classic, &mut wide] {
                app.dispatch(Command::SetMode(mode));
                if long {
                    app.dispatch(Command::Goto(FileOffset::new(0x200)));
                }
            }
            for width in WIDTHS.into_iter().chain([88, 89, 141, 150, 151]) {
                let frame = screen_cells(&mut wide, width, 25);
                assert_eq!(
                    frame,
                    screen_cells(&mut classic, width, 25),
                    "{mode:?} at {width}"
                );
                assert_eq!(wide.editor.cursor(), classic.editor.cursor());
                if !long && mode == ViewMode::Text {
                    assert_eq!(frame[(width - 1, 1)].symbol(), "A");
                }
            }
        }
    }
}

fn toggle(app: &mut Ui<MemorySource>, width: u16) {
    key(app, KeyCode::F(1));
    key(app, KeyCode::End);
    let dialog = screen(app, width, 25);
    for marker in [
        "Settings",
        "layout.wide",
        "--hiew-layout",
        "Space to switch",
    ] {
        assert!(dialog.contains(marker), "missing {marker}");
    }
    let before = app.wide_rows;
    assert!(dialog.contains(if before {
        "Wide (up to 32)"
    } else {
        "HIEW (up to 16)"
    }));
    key(app, KeyCode::Char(' '));
    assert!(app.dialog.is_none());
    assert_ne!(before, app.wide_rows);
    screen(app, width, 25);
}

#[test]
fn switching_layout_and_resizing_keep_the_completed_block_and_pending_low_digit() {
    let source = (0..=255).collect::<Vec<u8>>();
    let mut editor = ui(&source);
    screen(&mut editor, 160, 25);
    key(&mut editor, KeyCode::End);
    assert_eq!(editor.editor.cursor().get(), 31);
    key(&mut editor, KeyCode::Char('*'));
    key(&mut editor, KeyCode::Down);
    assert_eq!(editor.editor.cursor().get(), 63);
    key(&mut editor, KeyCode::Char('*'));
    let block = editor.editor.block_selection().unwrap();
    assert!(!block.is_marking);
    key(&mut editor, KeyCode::Up);
    assert_eq!(editor.editor.cursor().get(), 31);
    key(&mut editor, KeyCode::F(3));
    type_text(&mut editor, "BCD");
    let mut staged = source.clone();
    staged[31] = 0xbc;
    let check = |app: &mut Ui<MemorySource>, width, stride| {
        let mut term = Terminal::new(TestBackend::new(width, 25)).unwrap();
        term.draw(|frame| app.render(frame)).unwrap();
        assert_eq!(app.bytes_per_row, stride);
        assert!(term.backend().cursor_visible());
        term.backend_mut()
            .assert_cursor_position((14, if stride == 32 { 2 } else { 3 }));
        assert_eq!(app.editor.cursor().get(), 32);
        assert_eq!(app.pending_nibble, Some(0xd));
        assert_eq!(app.editor.block_selection(), Some(block));
        assert_eq!(bytes(app), staged);
    };
    check(&mut editor, 160, 32);
    check(&mut editor, 80, 16);
    toggle(&mut editor, 80);
    check(&mut editor, 160, 16);
    check(&mut editor, 300, 16);
    toggle(&mut editor, 160);
    check(&mut editor, 160, 32);
    key(&mut editor, KeyCode::Char('E'));
    staged[32] = 0xde;
    assert_eq!(bytes(&mut editor), staged);
    key(&mut editor, KeyCode::Esc);
    assert_eq!(editor.editor.cursor().get(), 31);
    assert_unchanged(&mut editor, &source);
}

#[test]
fn layout_changes_keep_navigation_search_and_bookmarks_on_the_physical_byte() {
    let mut source = vec![0; 4096];
    source[0x581] = 0xa5;
    let mut app = ui(&source);
    screen(&mut app, 160, 25);
    key(&mut app, KeyCode::F(5));
    type_text(&mut app, "345");
    key(&mut app, KeyCode::Enter);
    screen(&mut app, 160, 25);
    assert_eq!(app.editor.cursor().get(), 0x345);
    key(&mut app, KeyCode::Char('+'));
    key(&mut app, KeyCode::F(7));
    type_text(&mut app, "A5");
    key(&mut app, KeyCode::Enter);
    app.advance_search();
    let hit = app.editor.highlighted_search_match().unwrap();
    toggle(&mut app, 160);
    for width in [80, 160, 300] {
        screen(&mut app, width, 25);
        assert_eq!(app.bytes_per_row, 16);
        assert_eq!(app.editor.cursor().get(), 0x581);
        assert_eq!(app.editor.highlighted_search_match(), Some(hit));
    }
    // Byte search remembers the hit. Goto remembers its origin.
    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.editor.cursor().get(), 0x581);
    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.editor.cursor().get(), 0);
    toggle(&mut app, 160);
    key(&mut app, KeyCode::Down);
    assert_eq!(app.editor.cursor().get(), 32);
    alt(&mut app, KeyCode::Char('1'));
    assert_eq!(app.editor.cursor().get(), 0x345);
    screen(&mut app, 80, 25);
    key(&mut app, KeyCode::Down);
    assert_eq!(app.editor.cursor().get(), 0x355);
    assert_unchanged(&mut app, &source);
}

#[test]
fn the_last_digit_and_character_hit_byte_31_only_when_visible() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};
    for x in [106, 107, 141] {
        let mut app = ui(&[b'A'; 256]);
        screen(&mut app, 142, 25);
        pointer(&mut app, Down(Left), x, 1).unwrap();
        assert_eq!(app.editor.cursor().get(), 31);
        toggle(&mut app, 142);
        assert_eq!(pointer(&mut app, Down(Left), x, 1), None);
        assert_eq!(app.editor.cursor().get(), 31);
    }
}
