//! The fixed Hex row width, row alignment, block shift and screen ruler of
//! later HIEW versions, with their keys on and off (#185).
use super::hex_view::HexRows;
use super::*;
use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};

const SHIFT: KeyModifiers = KeyModifiers::SHIFT;

fn numbered(len: usize) -> Vec<u8> {
    (0..len).map(|index| index as u8).collect()
}

fn hex(bytes: &[u8], later: bool) -> Ui<MemorySource> {
    let mut ui = ui(bytes);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.later_keys = later;
    ui
}

fn fixed(line: u8) -> HexRows {
    HexRows {
        wide: true,
        fixed: true,
        line: line.try_into().unwrap(),
    }
}

fn shift<S: ByteSource>(ui: &mut Ui<S>, code: KeyCode) -> UiAction {
    ui.key(KeyEvent::new(code, SHIFT))
}

fn run<S: ByteSource>(ui: &mut Ui<S>, control: ViewControl) {
    ui.dispatch(Command::ViewControl(control));
}

fn row_start(ui: &mut Ui<MemorySource>, width: u16) -> String {
    let screen = screen(ui, width, 25);
    let line = screen.lines().nth(1).unwrap();
    line.chars().skip(2).take(9).collect()
}

#[test]
fn a_fixed_row_width_holds_while_the_pane_has_room_for_it() {
    let data = numbered(600);
    for line in 1..=64_u8 {
        let mut ui = hex(&data, false);
        ui.hex_rows = fixed(line);
        ui.dispatch(Command::Goto(FileOffset::new(300)));
        let stride = usize::from(line);
        // The smallest screen that shows a document has 23 columns.
        let needed = (14 + 4 * u16::from(line)).max(23);
        for (width, expected) in [(needed, stride), (needed + 20, stride), (340, stride)] {
            let frame = screen(&mut ui, width, 25);
            assert_eq!(ui.bytes_per_row, expected, "{line} at {width}");
            assert!(ui.top.is_multiple_of(line.into()));
            let first = frame.lines().nth(1).unwrap();
            let digits: String = data[ui.top as usize..][..stride]
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect();
            let shown: String = first
                .split_once(':')
                .unwrap()
                .1
                .chars()
                .filter(|cell| !matches!(cell, ' ' | '-'))
                .take(2 * stride)
                .collect();
            assert_eq!(shown, digits, "{line} at {width}");
        }
        // Too narrow: the adaptive width, until the pane grows again.
        let narrow = (needed - 1).max(23);
        screen(&mut ui, narrow, 25);
        let adaptive = ui.bytes_per_row;
        if narrow < needed {
            assert_eq!(
                adaptive,
                hiewbie_core::hex_row_bytes(narrow.into(), 8, true, |_, _| true)
            );
        }
        assert_eq!(ui.editor.cursor().get(), 300);
        screen(&mut ui, needed, 25);
        assert_eq!(ui.bytes_per_row, stride);
        assert_eq!(bytes(&mut ui), data);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn a_wide_address_leaves_less_room_for_a_fixed_row() {
    let source = LargeSource {
        len: 0x1_0000_1000,
        largest_read: Rc::new(Cell::new(0)),
    };
    let mut ui = Ui::new(
        Editor::new(Document::new(source), false),
        "large.bin".into(),
    );
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.hex_rows = fixed(24);
    // 24 bytes take 110 cells after an 8-digit address and 119 after a long one.
    for (width, stride) in [(118, 16), (119, 24), (160, 24)] {
        screen(&mut ui, width, 25);
        assert_eq!(ui.bytes_per_row, stride, "{width}");
    }
}

#[test]
fn the_row_width_switches_between_adaptive_and_fixed() {
    let data = numbered(600);
    let mut ui = hex(&data, false);
    screen(&mut ui, 160, 25);
    assert_eq!(ui.bytes_per_row, 32);
    // Without a configured width the fixed row has HIEW's 16 bytes.
    run(&mut ui, ViewControl::HexRowWidth);
    screen(&mut ui, 160, 25);
    assert_eq!(ui.bytes_per_row, 16);
    run(&mut ui, ViewControl::HexRowWidth);
    screen(&mut ui, 160, 25);
    assert_eq!(ui.bytes_per_row, 32);
    ui.hex_rows = fixed(32);
    ui.hex_rows.fixed = false;
    run(&mut ui, ViewControl::HexRowWidth);
    screen(&mut ui, 80, 25);
    assert_eq!(ui.bytes_per_row, 16);
    run(&mut ui, ViewControl::HexRowWidth);
    run(&mut ui, ViewControl::HexRowWidth);
    assert!(screen(&mut ui, 80, 25).contains("too narrow for rows of 32 bytes"));

    // Text, Decode and an edit keep the command unavailable.
    for control in [ViewControl::HexRowWidth, ViewControl::AlignHexRow] {
        for mode in [ViewMode::Text, ViewMode::Code] {
            let mut other = super::ui(&data);
            other.dispatch(Command::SetMode(mode));
            assert!(other.editor.view_control_unavailable(control).is_some());
        }
        let mut edit = hex(&data, true);
        key(&mut edit, KeyCode::F(3));
        assert!(edit.editor.view_control_unavailable(control).is_some());
    }
}

#[test]
fn shift_f11_switches_the_width_only_with_the_later_keys() {
    let data = numbered(600);
    for later in [false, true] {
        let mut ui = hex(&data, later);
        screen(&mut ui, 160, 25);
        ui.update_held_modifiers(SHIFT, true);
        let bar = screen(&mut ui, 160, 25);
        let bar = bar.lines().last().unwrap().to_owned();
        assert_eq!(
            (bar.contains("Width"), bar.contains("Jump")),
            (later, !later)
        );
        ui.update_held_modifiers(KeyModifiers::NONE, false);
        shift(&mut ui, KeyCode::F(11));
        assert_eq!(ui.hex_rows.fixed, later);
        assert_eq!(ui.dialog.is_some(), !later);
        ui.dialog = None;
        // The offset jump stays in Commands with either set of keys.
        ui.dispatch(Command::OpenCursorOffsets(
            hiewbie_core::CursorOffsetMenu::Relative,
        ));
        assert!(ui.dialog.is_some(), "{later}");
        ui.dialog = None;
        key(&mut ui, KeyCode::F(1));
        let help: Vec<_> = match &ui.dialog {
            Some(Dialog::Help(help)) => help
                .binding_rows()
                .map(|(_, binding)| (binding.key, binding.description))
                .collect(),
            _ => panic!("Help is closed"),
        };
        for code in [KeyCode::Up, KeyCode::Down] {
            let row = help
                .iter()
                .any(|(key, _)| *key == KeyEvent::new(code, SHIFT));
            assert_eq!(row, later);
        }
        let fallback = help.iter().any(|(_, text)| text.contains("offset Jump"));
        assert_eq!(fallback, later);
    }
}

#[test]
fn slash_starts_a_row_at_the_current_byte_and_returns() {
    let data = numbered(4096);
    let mut ui = hex(&data, true);
    for (width, line) in [(80, None), (160, None), (80, Some(7)), (160, Some(24))] {
        ui.hex_rows = line.map_or_else(
            || HexRows {
                fixed: false,
                ..fixed(16)
            },
            fixed,
        );
        ui.dispatch(Command::Goto(FileOffset::new(0)));
        key(&mut ui, KeyCode::Home);
        screen(&mut ui, width, 25);
        ui.dispatch(Command::Goto(FileOffset::new(1003)));
        screen(&mut ui, width, 25);
        let (top, stride) = (ui.top, ui.bytes_per_row as u64);
        let row = (1003 - top) / stride;
        let column = (1003 - top) % stride;
        assert_ne!(column, 0);
        for _ in 0..2 {
            key(&mut ui, KeyCode::Char('/'));
            screen(&mut ui, width, 25);
            assert_eq!(ui.top, top + column);
            assert_eq!(ui.editor.cursor().get(), 1003);
            assert_eq!((1003 - ui.top) / stride, row);
            key(&mut ui, KeyCode::Char('/'));
            screen(&mut ui, width, 25);
            assert_eq!(ui.top, top);
            assert_eq!(ui.editor.cursor().get(), 1003);
        }
        // Another byte moves the rows again; the first rows still return.
        key(&mut ui, KeyCode::Char('/'));
        key(&mut ui, KeyCode::Right);
        key(&mut ui, KeyCode::Right);
        key(&mut ui, KeyCode::Char('/'));
        assert_eq!(ui.top, top + column + 2);
        key(&mut ui, KeyCode::Char('/'));
        screen(&mut ui, width, 25);
        assert!(ui.top.is_multiple_of(stride), "{width} {line:?}");
        assert_eq!(ui.editor.cursor().get(), 1005);
        // Home restores the usual rows as after any other shifted view.
        key(&mut ui, KeyCode::Char('/'));
        key(&mut ui, KeyCode::Home);
        assert!(ui.top.is_multiple_of(stride));
        assert_eq!(ui.editor.cursor().get(), 1005);
    }
    assert_eq!(bytes(&mut ui), data);
    assert!(!ui.editor.document().is_dirty());

    // HIEW 8.63 has no action for the key in Hex.
    let mut classic = hex(&data, false);
    classic.dispatch(Command::Goto(FileOffset::new(5)));
    let before = screen(&mut classic, 80, 25);
    key(&mut classic, KeyCode::Char('/'));
    assert_eq!(screen(&mut classic, 80, 25), before);
    run(&mut classic, ViewControl::AlignHexRow);
    assert_eq!(row_start(&mut classic, 80), "00000005:");
}

#[test]
fn aligned_rows_survive_the_file_ends_and_a_resize() {
    for data in [vec![], vec![7]] {
        let mut ui = hex(&data, true);
        for _ in 0..3 {
            key(&mut ui, KeyCode::Char('/'));
            screen(&mut ui, 80, 25);
            assert_eq!((ui.top, ui.editor.cursor().get()), (0, 0));
        }
    }
    let data = numbered(400);
    let mut ui = hex(&data, true);
    screen(&mut ui, 80, 25);
    ui.dispatch(Command::Goto(FileOffset::new(399)));
    key(&mut ui, KeyCode::Char('/'));
    screen(&mut ui, 80, 25);
    assert_eq!((ui.top % 16, ui.editor.cursor().get()), (15, 399));
    // A resize changes the rows, so there are no former rows to return to.
    for width in [160, 50, 80] {
        screen(&mut ui, width, 25);
        assert_eq!(ui.editor.cursor().get(), 399);
        assert!(ui.top <= 399);
    }
    key(&mut ui, KeyCode::Home);
    screen(&mut ui, 80, 25);
    assert_eq!(ui.top % 16, 0);

    // The former rows may not reach the byte once the view is at the start.
    let mut ui = hex(&data, true);
    screen(&mut ui, 80, 25);
    control(&mut ui, KeyCode::Right);
    ui.dispatch(Command::Goto(FileOffset::new(0x25)));
    key(&mut ui, KeyCode::Char('/'));
    screen(&mut ui, 80, 25);
    let top = ui.top;
    key(&mut ui, KeyCode::Char('/'));
    screen(&mut ui, 80, 25);
    assert_eq!((top, ui.top), (5, 1));

    // Backspace returns to the shifted rows that a jump left.
    key(&mut ui, KeyCode::Char('/'));
    screen(&mut ui, 80, 25);
    let frame = (ui.top, ui.editor.cursor());
    ui.capture_navigation_viewport();
    ui.dispatch(Command::GotoFileTarget(FileOffset::new(0x180)));
    screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::Backspace);
    screen(&mut ui, 80, 25);
    assert_eq!((ui.top, ui.editor.cursor()), frame);
    assert_eq!(bytes(&mut ui), data);
}

#[test]
fn unicode_mouse_position_follows_fixed_and_aligned_rows() {
    // HIEW 8.89 corrected the mouse position in Unicode; the cells here come
    // from the same layout as the drawing.
    let data: Vec<u8> = "AéBCDEFG"
        .repeat(64)
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let mut ui = hex(&data, true);
    alt(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    for (width, line, words) in [
        (80, 16, true),
        (160, 24, true),
        (80, 6, true),
        (80, 7, false),
    ] {
        ui.hex_rows = fixed(line);
        for align in [false, true] {
            ui.dispatch(Command::Goto(FileOffset::new(0)));
            key(&mut ui, KeyCode::Home);
            screen(&mut ui, width, 25);
            if align {
                ui.dispatch(Command::Goto(FileOffset::new(5)));
                key(&mut ui, KeyCode::Char('/'));
            }
            let stride = u64::from(line);
            let cells = screen_cells(&mut ui, width, 25);
            let top = ui.top;
            assert_eq!(
                top,
                if !align {
                    0
                } else if words {
                    4
                } else {
                    5
                }
            );
            for index in 0..u16::from(line) {
                // Both digits of a word name its first byte, printed last.
                let x = if words {
                    13 + index / 2 * 5 + (1 - index % 2) * 2
                } else {
                    13 + index * 3
                };
                let offset = top + stride + u64::from(index);
                let shown: String = (x..x + 2).map(|x| cells[(x, 2)].symbol()).collect();
                assert_eq!(shown, format!("{:02X}", data[offset as usize]));
                pointer(&mut ui, Down(Left), x, 2).unwrap();
                assert_eq!(ui.editor.cursor().get(), offset, "{line} {align} {index}");
            }
            let characters = if words {
                14 + u16::from(line) / 2 * 5
            } else {
                14 + u16::from(line) * 3
            };
            for cell in 0..u16::from(line) / if words { 2 } else { 1 } {
                pointer(&mut ui, Down(Left), characters + cell, 2).unwrap();
                let step = u64::from(cell) * if words { 2 } else { 1 };
                assert_eq!(ui.editor.cursor().get(), top + stride + step);
            }
        }
    }
    assert_eq!(bytes(&mut ui), data);
}

#[test]
fn shift_up_and_down_move_the_finished_block_with_the_later_keys() {
    let data = numbered(600);
    let marked = |later, cursor| {
        let mut ui = hex(&data, later);
        screen(&mut ui, 80, 25);
        for offset in [0x21, 0x28] {
            ui.dispatch(Command::Goto(FileOffset::new(offset)));
            ui.dispatch(Command::ToggleBlock);
        }
        ui.dispatch(Command::Goto(FileOffset::new(cursor)));
        screen(&mut ui, 80, 25);
        ui
    };
    let state = |ui: &Ui<MemorySource>| {
        let block = ui.editor.block_selection().unwrap();
        (
            block.range.offset.get(),
            block.range.len,
            ui.editor.cursor().get(),
        )
    };
    let mut ui = marked(true, 0x25);
    shift(&mut ui, KeyCode::Down);
    assert_eq!(state(&ui), (0x31, 8, 0x35));
    for expected in [0x21, 0x11, 1, 1] {
        shift(&mut ui, KeyCode::Up);
        assert_eq!(state(&ui), (expected, 8, expected + 4));
    }
    assert!(ui.editor.block_selection().is_some());
    // A cursor outside the block stays.
    let mut outside = marked(true, 0x80);
    shift(&mut outside, KeyCode::Up);
    assert_eq!(state(&outside), (0x11, 8, 0x80));
    // One row is the row on the screen.
    outside.hex_rows = fixed(10);
    screen(&mut outside, 80, 25);
    shift(&mut outside, KeyCode::Down);
    assert_eq!(state(&outside), (0x1b, 8, 0x80));
    // The last bytes of the file stop the block whole.
    let mut last = marked(true, 0x80);
    last.dispatch(Command::ShiftBlock(600 - 0x29));
    assert_eq!(state(&last), (592, 8, 0x80));
    shift(&mut last, KeyCode::Down);
    assert_eq!(state(&last), (592, 8, 0x80));
    assert!(screen(&mut last, 80, 25).contains("cannot move past the file end"));
    // The keys of 8.63 move the cursor, also with an unfinished block.
    let mut classic = marked(false, 0x25);
    shift(&mut classic, KeyCode::Down);
    assert_eq!(state(&classic), (0x21, 8, 0x35));
    run(&mut classic, ViewControl::ShiftBlockForward);
    assert_eq!(state(&classic), (0x31, 8, 0x35));
    run(&mut classic, ViewControl::ShiftBlockBack);
    assert_eq!(state(&classic), (0x21, 8, 0x25));
    let mut marking = hex(&data, true);
    screen(&mut marking, 80, 25);
    marking.dispatch(Command::ToggleBlock);
    shift(&mut marking, KeyCode::Down);
    assert_eq!(state(&marking), (0, 17, 16));
    for mut ui in [ui, outside, last, classic, marking] {
        assert_eq!(bytes(&mut ui), data);
        assert!(!ui.editor.document().is_dirty());
        assert_eq!(ui.editor.document().generation(), 0);
    }
}

#[test]
fn the_screen_ruler_counts_from_one_and_has_a_command() {
    let chord = KeyModifiers::CONTROL | KeyModifiers::ALT;
    let line = "0123456789".repeat(30);
    let text = |later, steps| {
        let mut ui = ui(line.as_bytes());
        ui.dispatch(Command::SetMode(ViewMode::Text));
        ui.later_keys = later;
        screen(&mut ui, 80, 25);
        if ui.text.horizontal().is_none() {
            key(&mut ui, KeyCode::F(2));
        }
        for _ in 0..steps {
            key(&mut ui, KeyCode::Right);
        }
        ui
    };
    let title = |ui: &mut Ui<MemorySource>| {
        let screen = screen(ui, 80, 25);
        screen.lines().next().unwrap().to_owned()
    };
    for later in [false, true] {
        for steps in [0, 7] {
            let mut ui = text(later, steps);
            let own = format!("{}<", steps + 1);
            // Shift may go down before or after the pair, and up first.
            for (held, screen_edge) in [
                (SHIFT, None),
                (SHIFT | KeyModifiers::CONTROL, None),
                (chord | SHIFT, Some(later)),
                (chord, Some(false)),
                (chord | SHIFT, Some(later)),
                (KeyModifiers::NONE, None),
            ] {
                ui.update_held_modifiers(held, true);
                let title = title(&mut ui);
                match screen_edge {
                    None => assert!(title.contains("fixture.bin"), "{title}"),
                    Some(true) => assert!(title.contains("1<..+...10"), "{title}"),
                    Some(false) => assert!(title.contains(&own), "{title}"),
                }
            }
            assert!(ui.dialog.is_none());
            // Terminals that report no releases have the commands.
            for (control, start) in [
                (ViewControl::TextRuler, own.as_str()),
                (ViewControl::TextScreenRuler, "1<..+...10"),
            ] {
                run(&mut ui, control);
                let title_row = title(&mut ui);
                assert!(title_row.contains(start), "{control:?} {title_row}");
                key(&mut ui, KeyCode::Esc);
                assert!(title(&mut ui).contains("fixture.bin"));
                assert!(ui.dialog.is_none());
                assert_eq!(ui.text.horizontal(), Some(steps));
            }
        }
    }
}

#[test]
fn hex_help_shows_and_leaves_the_fixed_width() {
    let mut ui = hex(&numbered(600), false);
    ui.hex_rows = fixed(24);
    screen(&mut ui, 160, 40);
    key(&mut ui, KeyCode::F(1));
    key(&mut ui, KeyCode::End);
    assert!(screen(&mut ui, 160, 40).contains("Fixed (24 bytes)"));
    key(&mut ui, KeyCode::Char(' '));
    screen(&mut ui, 160, 40);
    key(&mut ui, KeyCode::F(1));
    key(&mut ui, KeyCode::End);
    assert!(screen(&mut ui, 160, 40).contains("Wide (up to 32)"));
    assert!(!ui.hex_rows.fixed);
}
