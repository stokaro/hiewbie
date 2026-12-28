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
        raw.hex_rows.wide = wide;
        image.hex_rows.wide = wide;
        large.hex_rows.wide = wide;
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
fn end_selects_the_append_position_only_while_editing_a_partial_byte_row() {
    for (width, wide, stride) in [(80, true, 16), (160, false, 16), (142, true, 32)] {
        for len in [1_usize, 5, 15, 16, 17, 31, 32, 33, 63, 64, 65] {
            let source = vec![b'A'; len];
            let start = (len - 1) / stride * stride;
            for editing in [false, true] {
                let mut app = ui(&source);
                app.hex_rows.wide = wide;
                app.dispatch(Command::Goto(FileOffset::new(start as u64)));
                let mut term = Terminal::new(TestBackend::new(width, 25)).unwrap();
                term.draw(|frame| app.render(frame)).unwrap();
                if editing {
                    key(&mut app, KeyCode::F(3));
                }
                key(&mut app, KeyCode::End);
                if !editing {
                    key(&mut app, KeyCode::F(3));
                }
                let append = editing && !len.is_multiple_of(stride);
                let offset = if append { len } else { len - 1 };
                assert_eq!(
                    app.editor.cursor().get(),
                    offset as u64,
                    "{width} {len} {editing}"
                );
                let column = 13 + 3 * (offset % stride) as u16;
                let row = 1 + (offset / stride) as u16;
                term.draw(|frame| app.render(frame)).unwrap();
                term.backend_mut().assert_cursor_position((column, row));
                assert_eq!(
                    term.backend().buffer()[(column, row)].symbol(),
                    if append { " " } else { "4" }
                );
                assert_unchanged_editing(&mut app, &source);
                key(&mut app, KeyCode::Char('5'));
                term.draw(|frame| app.render(frame)).unwrap();
                term.backend_mut().assert_cursor_position((column + 1, row));
                key(&mut app, KeyCode::Char('8'));
                let mut expected = source[..offset].to_vec();
                expected.push(b'X');
                assert_eq!(bytes(&mut app), expected);
                assert_eq!(app.editor.cursor().get(), expected.len() as u64);
                key(&mut app, KeyCode::Esc);
                assert_unchanged(&mut app, &source);
            }
        }
    }
}

#[test]
fn end_on_a_shifted_final_row_reaches_eof_after_resize_without_wrapping() {
    for (first, next, wide) in [
        (160, 160, true),
        (160, 80, true),
        (80, 160, true),
        (160, 160, false),
    ] {
        let last = u64::MAX - 1;
        let largest_read = Rc::new(Cell::new(0));
        let source = LargeSource {
            len: u64::MAX,
            largest_read: Rc::clone(&largest_read),
        };
        let mut app = Ui::new(Editor::new(Document::new(source), false), "last row".into());
        app.hex_rows.wide = wide;
        app.dispatch(Command::SetMode(ViewMode::Hex));
        app.dispatch(Command::Goto(FileOffset::new(last - 1)));
        screen(&mut app, first, 25);
        control(&mut app, KeyCode::Right);
        screen(&mut app, first, 25);
        assert_eq!(app.top % 16, 1);
        key(&mut app, KeyCode::F(3));
        screen(&mut app, next, 25);
        assert!(app.editor.is_editing());
        key(&mut app, KeyCode::End);
        assert_eq!(app.editor.cursor().get(), u64::MAX);
        screen(&mut app, next, 25);
        key(&mut app, KeyCode::Left);
        key(&mut app, KeyCode::Left);
        assert_eq!(app.editor.cursor().get(), last);
        type_text(&mut app, "58");
        let mut tail = [0; 2];
        let mut read_tail = |app: &mut Ui<LargeSource>| {
            assert_eq!(
                app.editor
                    .document_mut()
                    .read_at(FileOffset::new(last - 1), &mut tail)
                    .unwrap(),
                2
            );
            tail
        };
        assert_eq!(read_tail(&mut app), *b"AX");
        assert_eq!(app.editor.document().len(), u64::MAX);
        key(&mut app, KeyCode::Esc);
        assert_eq!(app.editor.cursor().get(), last - 1);
        assert_eq!(read_tail(&mut app), *b"AA");
        assert!(!app.editor.document().is_dirty());
        assert!(largest_read.get() <= hiewbie_core::MAX_READ_BYTES);
    }
}

#[test]
fn wide_rows_do_not_clip_text_code_or_the_function_bar() {
    for long in [false, true] {
        let bytes = if long { pe_fixture() } else { vec![b'A'; 2048] };
        for mode in [ViewMode::Text, ViewMode::Code] {
            let mut classic = ui(&bytes);
            classic.hex_rows.wide = false;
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
    let before = app.hex_rows.wide;
    assert!(dialog.contains(if before {
        "Wide (up to 32)"
    } else {
        "HIEW (up to 16)"
    }));
    key(app, KeyCode::Char(' '));
    assert!(app.dialog.is_none());
    assert_ne!(before, app.hex_rows.wide);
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

fn toggle_inspector<S: ByteSource>(app: &mut Ui<S>) {
    key(app, KeyCode::F(1));
    key(app, KeyCode::Char('v'));
}

#[test]
fn inspector_uses_only_spare_columns_and_keeps_mark_and_digit() {
    let source = (0..=255).collect::<Vec<_>>();
    let mut app = ui(&source);
    let original = screen(&mut app, 184, 25);
    assert!(!original.contains("At cursor"));
    key(&mut app, KeyCode::Char('*'));
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Char('*'));
    let block = app.editor.block_selection().unwrap();
    key(&mut app, KeyCode::F(3));
    type_text(&mut app, "BCA");
    let mut expected = source.clone();
    expected[1] = 0xbc;
    toggle_inspector(&mut app);
    for (width, height, visible) in [
        (80, 25, false),
        (119, 25, false),
        (120, 25, true),
        (121, 25, true),
        (132, 28, true),
        (141, 25, true),
        (142, 25, false),
        (160, 25, false),
        (183, 25, false),
        (184, 25, true),
        (185, 25, true),
        (220, 13, false),
        (220, 14, true),
        (220, 15, true),
        (335, 35, true),
    ] {
        let frame = screen(&mut app, width, height);
        assert_eq!(
            frame.contains("At cursor  [pending]"),
            visible,
            "{width} x {height}"
        );
        if visible {
            assert!(frame.contains("Bytes  A2 03 04 05 06 07 08 09"));
            assert!(frame.contains("Bits   10100010"));
        }
        assert_eq!(app.bytes_per_row, stride(width, true, false));
        assert_eq!(app.pending_nibble, Some(0xa));
        assert_eq!(app.editor.block_selection(), Some(block));
        assert_eq!(app.editor.cursor().get(), 2);
        assert_eq!(bytes(&mut app), expected);
    }
    toggle_inspector(&mut app);
    assert!(!screen(&mut app, 220, 25).contains("At cursor"));
    type_text(&mut app, "D");
    expected[2] = 0xad;
    assert_eq!(bytes(&mut app), expected);
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, &source);
}

#[test]
fn inspector_preserves_numbered_jumps_and_classic_layout() {
    let mut app = ui(&[0xeb, 4, 0x90, 0x90, 0x90, 0x90, 0xc3]);
    app.dispatch(Command::SetMode(ViewMode::Code));
    app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
    let original = screen(&mut app, 146, 25);
    let history = app.editor.navigation_order();
    toggle_inspector(&mut app);
    for width in [145, 146, 147, 80, 220] {
        let frame = screen(&mut app, width, 25);
        assert_eq!(frame.contains("Destination"), width >= 146);
        if width >= 146 {
            assert!(frame.contains("00000006  C3"), "{frame}");
            assert!(frame.contains("ret"));
        }
        assert_eq!(app.editor.cursor().get(), 0);
        assert_eq!(app.editor.navigation_order(), history);
    }
    key(&mut app, KeyCode::Char('1'));
    assert_eq!(app.editor.cursor().get(), 6);
    assert!(screen(&mut app, 220, 25).contains("Address from the stack"));
    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.editor.cursor().get(), 0);
    toggle_inspector(&mut app);
    assert_eq!(screen(&mut app, 146, 25), original);
    app.profile_layout.wide = false;
    toggle_inspector(&mut app);
    assert!(!app.inspector_enabled);
}

#[test]
fn inspector_distinguishes_pe_entry_and_large_file_addresses() {
    let mut app = ui(&pe_fixture());
    app.dispatch(Command::Goto(FileOffset::new(0xab)));
    toggle_inspector(&mut app);
    for width in [192, 193, 194] {
        let frame = screen(&mut app, width, 14);
        assert_eq!(
            frame.contains("PE AddressOfEntryPoint @A8"),
            width >= 193,
            "{frame}"
        );
        if width >= 193 {
            assert!(frame.contains("RVA 1000  VA 140001000"));
            assert!(frame.contains("File 00000200  .text"));
        }
    }
    app.dispatch(Command::SetMode(ViewMode::Text));
    assert!(!screen(&mut app, 220, 25).contains("At cursor"));
    app.dispatch(Command::SetMode(ViewMode::Hex));
    assert!(screen(&mut app, 220, 25).contains("At cursor"));
    let source = LargeSource {
        len: 0x1_0000_1000,
        largest_read: Rc::new(Cell::new(0)),
    };
    let mut large = Ui::new(
        Editor::new(Document::new(source), false),
        "large.bin".into(),
    );
    large.dispatch(Command::Goto(FileOffset::new(0x1_0000_0000)));
    toggle_inspector(&mut large);
    assert!(screen(&mut large, 193, 25).contains("File   100000000"));
}

#[test]
fn inspector_uses_backed_pe_destinations_and_keeps_raw_fallback() {
    let source = pe_fixture();
    let mut image = ui(&source);
    image.dispatch(Command::SetMode(ViewMode::Code));
    image.dispatch(Command::Goto(FileOffset::new(0x200)));
    screen(&mut image, 220, 25);
    toggle_inspector(&mut image);
    let frame = screen(&mut image, 220, 25);
    assert!(frame.contains("VA     140001006"), "{frame}");
    assert!(frame.contains("00000206  C3"));
    key(&mut image, KeyCode::F(3));
    type_text(&mut image, "a");
    assert!(screen(&mut image, 220, 25).contains("Incomplete instruction edit"));
    toggle_inspector(&mut image);
    screen(&mut image, 80, 25);
    assert_eq!(image.pending_nibble, Some(10));
    assert_eq!(bytes(&mut image), source);
    key(&mut image, KeyCode::Esc);

    let mut short = ui(&source[..0xaa]);
    short.dispatch(Command::Goto(FileOffset::new(0xa8)));
    toggle_inspector(&mut short);
    let frame = screen(&mut short, 220, 25);
    assert!(frame.contains("Bytes  00 10"));
    assert!(!frame.contains("u32 LE"));
    assert!(!frame.contains("PE AddressOfEntryPoint"));
}
