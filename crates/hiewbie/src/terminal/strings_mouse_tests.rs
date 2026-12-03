use std::time::Duration;

use ratatui::crossterm::event::{MouseButton::Left, MouseEvent, MouseEventKind, MouseEventKind::*};

use super::*;

fn at(frame: &str, text: &str) -> (u16, u16) {
    frame
        .lines()
        .enumerate()
        .find_map(|(y, line)| {
            if !line.contains('║') {
                return None;
            }
            let index = line.find(text)?;
            Some((line[..index].chars().count() as u16, y as u16))
        })
        .unwrap_or_else(|| panic!("missing {text:?} in:\n{frame}"))
}

fn event(
    ui: &mut Ui<MemorySource>,
    kind: MouseEventKind,
    (column, row): (u16, u16),
    now: Instant,
) -> Option<UiAction> {
    ui.mouse_at(
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        },
        now,
    )
}

fn click(ui: &mut Ui<MemorySource>, position: (u16, u16), now: Instant) -> Option<UiAction> {
    event(ui, Down(Left), position, now);
    event(ui, Up(Left), position, now)
}

fn selected(ui: &mut Ui<MemorySource>, text: &str, width: u16, height: u16) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let found = terminal
        .backend()
        .buffer()
        .content
        .chunks(usize::from(width))
        .any(|cells| {
            let line: String = cells.iter().map(|cell| cell.symbol()).collect();
            let Some(index) = line.find(text) else {
                return false;
            };
            let column = line[..index].chars().count();
            cells[column].fg == Color::White && cells[column].bg == Color::Black
        });
    assert!(found, "{text:?} is not highlighted");
}

#[test]
fn strings_mouse_selects_scrolls_follows_and_returns_without_editing() {
    let source = b"xx\0first-name\0noise\0second-name\0";
    for mode in [ViewMode::Hex, ViewMode::Text] {
        let mut ui = ui(source);
        ui.dispatch(Command::SetMode(mode));
        open(&mut ui);
        finish(&mut ui);
        let frame = screen(&mut ui, 80, 25);
        let second = at(&frame, "second-name");
        let now = Instant::now();

        assert_eq!(click(&mut ui, second, now), None);
        selected(&mut ui, "second-name", 80, 25);
        assert_eq!(ui.editor.cursor().get(), 0);
        assert_eq!(
            event(&mut ui, ScrollUp, second, now),
            Some(UiAction::Continue)
        );
        selected(&mut ui, "noise", 80, 25);
        assert_eq!(
            event(&mut ui, ScrollDown, second, now),
            Some(UiAction::Continue)
        );
        selected(&mut ui, "second-name", 80, 25);

        assert_eq!(click(&mut ui, second, now), None);
        screen(&mut ui, 80, 25);
        assert_eq!(click(&mut ui, second, now), Some(UiAction::Continue));
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor().get(), 20);
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(ui.editor.cursor().get(), 0);
        selected(&mut ui, "second-name", 80, 25);

        let close = close_control(&screen(&mut ui, 80, 25));
        assert_eq!(click(&mut ui, close, now), Some(UiAction::Continue));
        assert!(ui.dialog.is_none());
        assert_eq!(bytes(&mut ui), source);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn strings_mouse_decode_activation_matches_keyboard_reference_and_return() {
    let mut source = [0; 24];
    source[..11].copy_from_slice(&[0xcc, 0xe9, 0x0a, 0, 0, 0, 0xe9, 5, 0, 0, 0]);
    source[16..21].copy_from_slice(b"hello");
    let prepare = || {
        let mut ui = ui(&source);
        ui.dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)));
        ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
        ui.dispatch(Command::SetMode(ViewMode::Code));
        ui.dispatch(Command::Goto(FileOffset::new(9)));
        open(&mut ui);
        finish(&mut ui);
        ui
    };
    let mut pointed = prepare();
    let mut keyboard = prepare();
    let position = at(&screen(&mut pointed, 80, 25), "hello");
    let now = Instant::now();
    click(&mut pointed, position, now);
    click(&mut pointed, position, now);
    key(&mut keyboard, KeyCode::Enter);
    assert!(pointed.editor.is_searching_references());
    assert_eq!(pointed.editor.cursor().get(), 9);
    pointed.advance_search();
    keyboard.advance_search();
    assert_eq!(pointed.editor.cursor().get(), 1);
    assert_eq!(screen(&mut pointed, 80, 25), screen(&mut keyboard, 80, 25));
    key(&mut pointed, KeyCode::Backspace);
    key(&mut keyboard, KeyCode::Backspace);
    assert_eq!(screen(&mut pointed, 80, 25), screen(&mut keyboard, 80, 25));
    assert!(matches!(pointed.dialog, Some(Dialog::Strings(_))));
    assert_eq!(bytes(&mut pointed), source);
}

#[test]
fn strings_mouse_type_stages_wheels_cancels_and_applies_encoding() {
    let source = b"\0Caf\x82\0word!\0";
    let mut ui = ui(source);
    open(&mut ui);
    finish(&mut ui);
    let list = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(6));
    let frame = screen(&mut ui, 80, 25);
    let cp437 = at(&frame, "CP437");
    let close = close_control(&frame);
    let now = Instant::now();
    click(&mut ui, cp437, now);
    selected(&mut ui, "CP437", 80, 25);
    assert_eq!(ui.editor.strings().unwrap().encoding().to_string(), "ASCII");
    event(&mut ui, ScrollDown, cp437, now);
    selected(&mut ui, "CP866", 80, 25);
    event(&mut ui, ScrollUp, cp437, now);
    selected(&mut ui, "CP437", 80, 25);
    assert_eq!(click(&mut ui, close, now), Some(UiAction::Continue));
    assert_eq!(screen(&mut ui, 80, 25), list);

    key(&mut ui, KeyCode::F(6));
    screen(&mut ui, 80, 25);
    click(&mut ui, cp437, now);
    assert_eq!(click(&mut ui, cp437, now), Some(UiAction::Continue));
    finish(&mut ui);
    let frame = screen(&mut ui, 80, 25);
    assert!(frame.contains("CP437  File"));
    assert!(frame.contains("Café"));
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn strings_mouse_type_can_select_inherited_text_encoding_after_scrolling() {
    let mut source = vec![0xff];
    source.extend("Word🙂\0Last".encode_utf16().flat_map(u16::to_be_bytes));
    let mut ui = ui(&source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    control(&mut ui, KeyCode::F(8));
    for code in [KeyCode::End, KeyCode::F(6), KeyCode::Enter] {
        key(&mut ui, code);
    }
    open(&mut ui);
    finish(&mut ui);
    key(&mut ui, KeyCode::F(6));
    let frame = screen(&mut ui, 40, 8);
    let position = at(&frame, "UTF-16BE/Odd");
    let now = Instant::now();
    click(&mut ui, position, now);
    selected(&mut ui, "UTF-16BE/Odd", 40, 8);
    click(&mut ui, position, now);
    finish(&mut ui);
    assert!(screen(&mut ui, 80, 25).contains("UTF-16BE/Odd  File"));
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn strings_mouse_filter_help_and_history_keep_the_underlying_draft_and_edit() {
    let source = b"\0first-name\0second-name\0";
    let mut ui = ui(source);
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "A");
    ui.open_strings();
    finish(&mut ui);
    let now = Instant::now();
    let list = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(9));
    type_text(&mut ui, "first*");
    let filter = screen(&mut ui, 80, 25);
    let lower_close = close_control(&filter);
    key(&mut ui, KeyCode::F(1));
    let help_frame = screen(&mut ui, 80, 25);
    let help_close = close_control(&help_frame);
    click(&mut ui, lower_close, now);
    assert!(!ui.has_input_caret());
    click(&mut ui, help_close, now);
    assert_eq!(screen(&mut ui, 80, 25), filter);
    assert!(ui.has_input_caret());
    click(&mut ui, lower_close, now);
    assert_eq!(screen(&mut ui, 80, 25), list);
    assert_eq!(ui.pending_nibble, Some(0xA));

    key(&mut ui, KeyCode::F(9));
    type_text(&mut ui, "first*");
    key(&mut ui, KeyCode::Enter);
    finish(&mut ui);
    key(&mut ui, KeyCode::F(9));
    let filter = screen(&mut ui, 80, 25);
    let lower_close = close_control(&filter);
    key(&mut ui, KeyCode::PageDown);
    let history = screen(&mut ui, 80, 25);
    click(&mut ui, lower_close, now);
    assert_eq!(screen(&mut ui, 80, 25), history);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), filter);
    click(&mut ui, lower_close, now);
    let close = close_control(&screen(&mut ui, 80, 25));
    click(&mut ui, close, now);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.pending_nibble, Some(0xA));
    assert_eq!(ui.editor.cursor().get(), 0);
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn strings_mouse_ignores_summary_padding_blank_rows_and_modified_clicks() {
    let source = b"\0first-name\0second-name\0";
    let mut ui = ui(source);
    open(&mut ui);
    finish(&mut ui);
    let frame = screen(&mut ui, 80, 25);
    let second = at(&frame, "second-name");
    let summary = at(&frame, "ASCII  File");
    let now = Instant::now();
    for position in [summary, (1, second.1), (second.0, second.1 + 1), (0, 0)] {
        assert_eq!(click(&mut ui, position, now), None);
        assert_eq!(click(&mut ui, position, now), None);
        assert_eq!(event(&mut ui, ScrollDown, position, now), None);
        selected(&mut ui, "first-name", 80, 25);
    }
    for kind in [Down(Left), Up(Left)] {
        assert_eq!(
            ui.mouse_at(
                MouseEvent {
                    kind,
                    column: second.0,
                    row: second.1,
                    modifiers: KeyModifiers::CONTROL,
                },
                now,
            ),
            None
        );
    }
    selected(&mut ui, "first-name", 80, 25);
    assert_eq!(ui.editor.cursor().get(), 0);
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn strings_mouse_requires_matching_completed_clicks_within_the_time_window() {
    let mut ui = ui(b"\0first-name\0second-name\0");
    open(&mut ui);
    finish(&mut ui);
    let frame = screen(&mut ui, 80, 25);
    let first = at(&frame, "first-name");
    let second = at(&frame, "second-name");
    let now = Instant::now();
    assert_eq!(event(&mut ui, Up(Left), first, now), None);
    event(&mut ui, Down(Left), first, now);
    assert_eq!(event(&mut ui, Up(Left), second, now), None);
    assert_eq!(click(&mut ui, first, now), None);
    let later = now + Duration::from_secs(1);
    assert_eq!(click(&mut ui, first, later), None);
    assert!(matches!(ui.dialog, Some(Dialog::Strings(_))));
    assert_eq!(click(&mut ui, first, later), Some(UiAction::Continue));
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), 1);
}

#[test]
fn strings_mouse_invalidates_old_presses_for_keys_resize_and_scan_overlays() {
    let mut ui = ui(b"\0first-name\0second-name\0");
    open(&mut ui);
    finish(&mut ui);
    let now = Instant::now();
    for code in [
        KeyCode::Down,
        KeyCode::F(2),
        KeyCode::F(4),
        KeyCode::Char('+'),
    ] {
        let position = at(&screen(&mut ui, 80, 25), "first-name");
        click(&mut ui, position, now);
        event(&mut ui, Down(Left), position, now);
        key(&mut ui, code);
        assert_eq!(event(&mut ui, Up(Left), position, now), None);
        finish(&mut ui);
        screen(&mut ui, 80, 25);
        assert_eq!(event(&mut ui, Up(Left), position, now), None);
        assert!(matches!(ui.dialog, Some(Dialog::Strings(_))));
    }
    let position = at(&screen(&mut ui, 80, 25), "first-name");
    click(&mut ui, position, now);
    event(&mut ui, Down(Left), position, now);
    ui.clear_dialog_pointer();
    screen(&mut ui, 10, 4);
    assert_eq!(event(&mut ui, Up(Left), position, now), None);
    screen(&mut ui, 80, 25);
    assert_eq!(event(&mut ui, Up(Left), position, now), None);
    assert_eq!(click(&mut ui, position, now), None);
    event(&mut ui, Down(Left), position, now);
    // Scan workers clear the rendered targets before a wait overlay can cover
    // the list, even if an internal resize returns to the original dimensions.
    ui.clear_dialog_pointer();
    screen(&mut ui, 80, 25);
    assert_eq!(event(&mut ui, Up(Left), position, now), None);
    assert_eq!(ui.editor.cursor().get(), 0);
}

#[test]
fn strings_mouse_tracks_scrolled_and_paged_results_and_rejects_stale_rows() {
    let source: Vec<u8> = (0..520)
        .flat_map(|index| format!("item-{index:04}\0").into_bytes())
        .collect();
    let mut ui = ui(&source);
    open(&mut ui);
    finish(&mut ui);
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::End);
    let frame = screen(&mut ui, 40, 10);
    let last = at(&frame, "item-0511");
    let now = Instant::now();
    click(&mut ui, last, now);
    event(&mut ui, Down(Left), last, now);
    key(&mut ui, KeyCode::PageDown);
    finish(&mut ui);
    assert_eq!(event(&mut ui, Up(Left), last, now), None);
    let frame = screen(&mut ui, 40, 10);
    let next = at(&frame, "item-0512");
    assert_eq!(ui.editor.strings().unwrap().page(), 2);
    assert_eq!(click(&mut ui, next, now), None);
    click(&mut ui, next, now);
    assert_eq!(ui.editor.cursor().get(), 5120);
    key(&mut ui, KeyCode::Backspace);
    screen(&mut ui, 40, 10);
    key(&mut ui, KeyCode::PageUp);
    finish(&mut ui);
    let frame = screen(&mut ui, 40, 10);
    let first = at(&frame, "item-0000");
    assert_eq!(ui.editor.strings().unwrap().page(), 1);
    click(&mut ui, first, now);
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(0), b"X")
        .unwrap();
    assert!(ui.editor.strings().is_none());
    assert_eq!(click(&mut ui, first, now), None);
    assert_eq!(ui.editor.cursor().get(), 0);
    let frame = screen(&mut ui, 80, 25);
    assert!(frame.contains("Reread strings"));
    assert!(!frame.contains("item-0000"));
    let close = close_control(&frame);
    assert_eq!(click(&mut ui, close, now), Some(UiAction::Continue));
    assert!(ui.dialog.is_none());
    assert_eq!(bytes(&mut ui)[0], b'X');
}
