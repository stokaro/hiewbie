use super::*;

fn open(ui: &mut Ui<MemorySource>) {
    control(ui, KeyCode::Char('w'));
    assert!(matches!(ui.dialog, Some(Dialog::Strings(_))));
}

fn finish(ui: &mut Ui<MemorySource>) {
    while ui.strings_scanning() {
        ui.advance_strings();
    }
}

#[test]
fn strings_draws_the_scope_result_and_contextual_bar_and_restores_the_origin() {
    let mut ui = ui(b"xx\0first-name\0noise\0second-name\0end");
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(2)))
        .unwrap();
    let original = screen(&mut ui, 80, 25);
    open(&mut ui);
    let scanning = screen(&mut ui, 80, 25);
    assert!(scanning.contains("Scanning"));
    assert!(scanning.lines().last().unwrap().contains("9Filter"));
    finish(&mut ui);
    let result = screen(&mut ui, 80, 25);
    assert!(result.contains("╔"));
    assert!(result.contains("ASCII  File  min 4"));
    assert!(result.contains("00000003      10  ASCII  first-name"));
    assert!(result.contains("00000014      11  ASCII  second-name"));
    assert!(result.lines().last().unwrap().contains("9Filter"));

    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    let selected = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 20);
    assert!(ui.dialog.is_none());
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 2);
    assert_eq!(screen(&mut ui, 80, 25), selected);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn strings_help_runs_filter_and_keeps_unavailable_export_in_help() {
    let mut ui = ui(b"xx\0first-name\0second-name\0");
    open(&mut ui);
    finish(&mut ui);
    key(&mut ui, KeyCode::F(1));
    for _ in 0..4 {
        key(&mut ui, KeyCode::Down);
    }
    key(&mut ui, KeyCode::Char(' '));
    let help = screen(&mut ui, 80, 25);
    assert!(help.contains("[Strings]"));
    assert!(help.contains("String-list export is planned"));

    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Char(' '));
    assert!(ui.has_input_caret());
    type_text(&mut ui, "first*");
    key(&mut ui, KeyCode::Enter);
    finish(&mut ui);
    let result = screen(&mut ui, 80, 25);
    assert!(result.contains("1 string  end"));
    assert!(result.contains("first-name"));
    assert!(!result.contains("second-name"));
    assert_eq!(ui.editor.cursor().get(), 0);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn strings_filter_and_type_are_transactional_and_have_safe_resize() {
    let mut ui = ui(b"\0Caf\x82\0word!\0test\0");
    open(&mut ui);
    finish(&mut ui);
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::Down);
    for _ in 0..4 {
        key(&mut ui, KeyCode::Down);
    }
    assert!(screen(&mut ui, 40, 8).contains("UTF-16BE"));
    let _ = screen(&mut ui, 15, 4);
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("ASCII  File"));
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    finish(&mut ui);
    assert!(screen(&mut ui, 80, 25).contains("Café"));

    key(&mut ui, KeyCode::F(9));
    assert!(ui.has_input_caret());
    type_text(&mut ui, "Caf?");
    key(&mut ui, KeyCode::Enter);
    finish(&mut ui);
    key(&mut ui, KeyCode::F(2));
    let result = screen(&mut ui, 80, 25);
    assert!(result.contains("1 string  end"));
    assert!(result.contains("CP437  Café"));
    assert!(!result.contains("00000001"));
    assert!(!result.contains("CP437  word!"));
    assert!(!ui.has_input_caret());

    key(&mut ui, KeyCode::F(9));
    key(&mut ui, KeyCode::PageUp);
    ui.paste("word*");
    ui.paste("\x1b[21~\r");
    assert!(screen(&mut ui, 80, 25).contains("Paste contains control characters"));
    key(&mut ui, KeyCode::Left);
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[StringEdit]"));
    ui.paste("ignored");
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("word*"));
    key(&mut ui, KeyCode::PageDown);
    assert!(!ui.has_input_caret());
    key(&mut ui, KeyCode::Enter);
    assert!(!ui.strings_scanning());
    assert!(ui.has_input_caret());
    assert!(screen(&mut ui, 80, 25).contains("Caf?"));
    key(&mut ui, KeyCode::PageUp);
    ui.paste("word*");
    key(&mut ui, KeyCode::Enter);
    finish(&mut ui);
    let result = screen(&mut ui, 80, 25);
    assert!(result.contains("CP437  word!"));
    assert!(!result.contains("CP437  Café"));
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn strings_cancellation_preserves_a_marked_block_and_the_cursor() {
    let mut ui = ui(&[0; 70000]);
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(5)))
        .unwrap();
    ui.editor.dispatch(Command::ToggleBlock).unwrap();
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(65000)))
        .unwrap();
    ui.editor.dispatch(Command::ToggleBlock).unwrap();
    let block = ui.editor.block_selection();
    ui.key(KeyEvent::new(KeyCode::F(6), KeyModifiers::ALT));
    ui.advance_strings();
    assert!(ui.strings_scanning());
    assert!(screen(&mut ui, 80, 25).contains("ASCII  Block"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert!(ui.editor.strings().is_none());
    assert_eq!(ui.editor.block_selection(), block);
    assert_eq!(ui.editor.cursor().get(), 65000);
    assert_eq!(ui.editor.document().generation(), 0);
}

#[test]
fn decode_enter_searches_for_the_string_reference_and_backspace_reopens_the_results() {
    let mut code = [0u8; 24];
    code[..6].copy_from_slice(&[0xcc, 0xe9, 0x0a, 0, 0, 0]);
    code[16..21].copy_from_slice(b"hello");
    let mut ui = ui(&code);
    ui.editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)))
        .unwrap();
    ui.editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
        .unwrap();
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(9)))
        .unwrap();
    open(&mut ui);
    finish(&mut ui);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.editor.is_searching_references());
    assert_eq!(ui.editor.cursor().get(), 9);
    ui.advance_search();
    assert_eq!(ui.editor.cursor().get(), 1);
    key(&mut ui, KeyCode::F(6));
    assert!(ui.editor.is_searching_references());
    key(&mut ui, KeyCode::Esc);
    assert!(matches!(ui.dialog, Some(Dialog::SearchNotice(_))));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 9);
    assert!(matches!(ui.dialog, Some(Dialog::Strings(_))));
    key(&mut ui, KeyCode::Char('g'));
    assert_eq!(ui.editor.cursor().get(), 16);
    assert!(!ui.editor.is_searching());
}
