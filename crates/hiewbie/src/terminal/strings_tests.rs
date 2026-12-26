use super::*;

#[path = "strings_mouse_tests.rs"]
mod mouse;

fn open<S: ByteSource>(ui: &mut Ui<S>) {
    control(ui, KeyCode::Char('w'));
    assert!(matches!(ui.dialog, Some(Dialog::Strings(_))));
}

fn options(ui: &mut Ui<MemorySource>) {
    ui.key(KeyEvent::new(KeyCode::F(6), KeyModifiers::SHIFT));
}

fn finish<S: ByteSource>(ui: &mut Ui<S>) {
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
    assert!(result.contains("A01  File  min 4"));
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
fn h22_strings_list_takes_the_hiew_frame_and_bottom_status_and_keeps_the_summary() {
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        let mut ui = ui(b"xx\0first-name\0noise\0second-name\0end");
        open(&mut ui);
        finish(&mut ui);
        let frame = screen_cells(&mut ui, width, height);
        let text = |y: u16, from: u16, to: u16| -> String {
            (from..to).map(|x| frame[(x, y)].symbol()).collect()
        };
        // HIEW 8.63 insets the frame six columns from each side and three
        // rows from the top, with the close box above its right corner.
        let (right, bottom) = (width - 7, height - 4);
        assert_eq!(frame[(6, 3)].symbol(), "╔");
        assert_eq!(frame[(right, bottom)].symbol(), "╝");
        assert_eq!(text(2, right, right + 3), "[x]");
        assert_eq!(frame[(right + 3, 4)].bg, Color::Black);
        // The bottom status is HIEW's; the top summary stays hiewbie's.
        let status = " 3 [A01 minlen=4] ";
        let x = 6 + (right - 6 + 1 - status.len() as u16) / 2;
        assert_eq!(text(bottom, x, x + status.len() as u16), status);
        assert!(text(4, 8, right).starts_with("A01  File  min 4  page 1  3 strings  end"));
        assert!(text(5, 8, right).starts_with("00000003      10  ASCII  first-name"));
        assert_eq!(frame[(7, 5)].symbol(), " ");
    }
}

/// The list of all strings, for a test of another module.
pub(super) fn open_all(ui: &mut Ui<MemorySource>) {
    open(ui);
    finish(ui);
}

#[test]
fn strings_f5_goto_keeps_the_list_for_return_and_rejects_bad_addresses() {
    let mut source = [0; 128];
    source[0x10..0x1a].copy_from_slice(b"first-name");
    source[0x50..0x5b].copy_from_slice(b"second-name");
    let mut ui = ui(&source);
    ui.dispatch(Command::Goto(FileOffset::new(4)));
    open(&mut ui);
    finish(&mut ui);
    key(&mut ui, KeyCode::Down);
    let list = screen(&mut ui, 80, 25);

    key(&mut ui, KeyCode::F(5));
    assert!(screen(&mut ui, 80, 25).contains(" Goto "));
    type_text(&mut ui, "FFFF");
    key(&mut ui, KeyCode::Enter);
    let invalid = screen(&mut ui, 80, 25);
    assert!(invalid.contains("exceeds document length"), "{invalid}");
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), list);

    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "60");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x60));
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));
    assert_eq!(screen(&mut ui, 80, 25), list);
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn strings_f5_requires_an_explicit_target_and_respects_display_base() {
    let mut source = [0; 128];
    source[0x10..0x1a].copy_from_slice(b"first-name");
    let mut ui = ui(&source);
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(4)))
        .unwrap();
    open(&mut ui);
    finish(&mut ui);
    let list = screen(&mut ui, 80, 25);

    key(&mut ui, KeyCode::F(5));
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(ui.dialog, Some(Dialog::Strings(_))));
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), list);

    ui.editor
        .dispatch(Command::SetDisplayBase(
            hiewbie_core::DisplayBaseRequest::Add(0x100),
        ))
        .unwrap();
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "110");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x10));
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn strings_backspace_replays_newer_goto_and_search_before_reopening_results() {
    let mut source = [0; 256];
    source[0x18..0x22].copy_from_slice(b"first-name");
    source[0x90] = 0xe7;
    let mut ui = ui(&source);
    ui.dispatch(Command::Goto(FileOffset::new(2)));
    open(&mut ui);
    finish(&mut ui);
    let selected = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x18);

    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "70");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "E7");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor().get(), 0x90);

    for expected in [0x90, 0x18] {
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(ui.editor.cursor().get(), expected);
        assert!(ui.dialog.is_none());
    }
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 2);
    assert_eq!(screen(&mut ui, 80, 25), selected);
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn strings_from_text_use_the_current_aligned_profile_and_go_to_source_offsets() {
    let mut original = vec![0xff];
    original.extend("Word🙂\0Last".encode_utf16().flat_map(u16::to_be_bytes));
    let mut ui = ui(&original);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    control(&mut ui, KeyCode::F(8));
    for action in [KeyCode::End, KeyCode::F(6), KeyCode::Enter] {
        key(&mut ui, action);
    }
    let before = screen(&mut ui, 80, 25);
    open(&mut ui);
    finish(&mut ui);
    let list = screen(&mut ui, 80, 25);
    assert!(list.contains("UTF-16BE/Odd  File"));
    assert!(list.contains("00000001      12  UTF-16BE/Odd  Word🙂"));
    assert!(list.contains("0000000F       8  UTF-16BE/Odd  Last"));
    key(&mut ui, KeyCode::F(6));
    assert!(screen(&mut ui, 80, 25).contains("UTF-16BE/Odd"));
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), list);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(15));
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), before);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn detected_unicode_strings_keep_byte_offsets_after_a_scan_boundary() {
    let mut source = vec![0; 0x10010];
    source[..2].copy_from_slice(b"\xff\xfe");
    source[2..10].copy_from_slice(b"W\0o\0r\0d\0");
    source[0xfffc..0x10004].copy_from_slice(b"L\0a\0s\0t\0");
    let mut ui = ui(&source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    open(&mut ui);
    finish(&mut ui);
    let list = screen(&mut ui, 100, 30);
    let scan = ui.editor.strings().unwrap();
    assert!(
        scan.encoding().to_string().starts_with("UTF-16LE"),
        "{list}"
    );
    assert_eq!(
        scan.hits()
            .iter()
            .map(|hit| { (hit.range.offset.get(), hit.range.len, hit.preview.as_str()) })
            .collect::<Vec<_>>(),
        [(2, 8, "Word"), (0xfffc, 8, "Last")]
    );
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0xfffc);
    key(&mut ui, KeyCode::Backspace);
    assert!(screen(&mut ui, 100, 30).contains("Last"));
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn strings_results_expire_when_the_text_encoding_changes() {
    let mut source = b"\0first-name\0\0\0".to_vec();
    let word_offset = FileOffset::new(source.len() as u64);
    source.extend("Word".encode_utf16().flat_map(u16::to_be_bytes));
    let mut ui = ui(&source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    open(&mut ui);
    finish(&mut ui);
    assert!(screen(&mut ui, 80, 25).contains("first-name"));
    key(&mut ui, KeyCode::Enter);
    let cursor = ui.editor.cursor();
    assert_eq!(cursor, FileOffset::new(1));

    control(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::Esc);
    assert!(ui.editor.strings().is_some());
    control(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Enter);
    assert!(ui.editor.strings().is_some());

    control(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.editor.strings().is_none());
    assert!(ui.editor.dispatch(Command::GotoString(0)).is_err());
    key(&mut ui, KeyCode::Backspace);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), cursor);

    open(&mut ui);
    finish(&mut ui);
    let scan = ui.editor.strings().unwrap();
    assert_eq!(scan.encoding().to_string(), "UTF-16BE/Even");
    let word = scan.hits().last().unwrap();
    assert_eq!(word.preview, "Word");
    assert_eq!(word.range.offset, word_offset);
    assert_eq!(word.range.len, 8);
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn strings_from_text_use_xlt_for_the_preview_and_filter() {
    let fixture = b"\0\x80EST\0other";
    let mut ui = ui(fixture);
    let mut xlt = b"HiewXlat\0\0\0\0\0\0\x05\x40Preview map\0\0\0\0\0".to_vec();
    for _ in 0..3 {
        xlt.extend(0..=u8::MAX);
    }
    xlt[32 + 0x80] = b'T';
    ui.text
        .encoding
        .set_tables(Ok(hiewbie_core::translation::parse_xlt(&xlt)
            .unwrap()
            .into()));
    ui.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    open(&mut ui);
    finish(&mut ui);
    key(&mut ui, KeyCode::F(9));
    type_text(&mut ui, "TE?T");
    key(&mut ui, KeyCode::Enter);
    finish(&mut ui);
    let list = screen(&mut ui, 80, 25);
    assert!(list.contains("Preview map  File"));
    assert!(list.contains("00000001       4  Preview map  TEST"));
    assert!(list.contains("1 string  end"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn strings_store_requires_plain_press_and_keeps_failed_write_editable() {
    let original = b"first-name\0second-name\0";
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("strings.bin");
    std::fs::write(&path, original).unwrap();
    let document = Document::new(FileSource::open(&path).unwrap());
    let mut ui = Ui::new(Editor::new(document, false), "strings.bin".into());
    open(&mut ui);
    finish(&mut ui);
    key(&mut ui, KeyCode::F(10));
    type_text(&mut ui, "retry.txt");
    key(&mut ui, KeyCode::Left);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let caret = terminal.get_cursor_position().unwrap();
    let before = terminal.backend().buffer().clone();

    for modifiers in [
        KeyModifiers::SHIFT,
        KeyModifiers::CONTROL,
        KeyModifiers::ALT,
    ] {
        assert_eq!(
            ui.key(KeyEvent::new(KeyCode::Enter, modifiers)),
            UiAction::Continue
        );
    }
    let repeat = KeyEvent::new_with_kind(KeyCode::Enter, KeyModifiers::NONE, KeyEventKind::Repeat);
    assert_eq!(ui.key(repeat), UiAction::Continue);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.backend().buffer(), &before);

    for error in [
        SaveError::Canceled,
        SaveError::Unsupported("injected write failure"),
    ] {
        assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::SaveStrings);
        ui.finish_write(FileWrite::Strings, Err(error));
        assert!(ui.has_input_caret());
        assert_eq!(ui.strings_store_path().unwrap().as_os_str(), "retry.txt");
        terminal.draw(|frame| ui.render(frame)).unwrap();
        assert_eq!(terminal.get_cursor_position().unwrap(), caret);
    }
    assert!(screen(&mut ui, 80, 25).contains("injected write failure"));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn strings_store_prefills_only_the_last_published_path() {
    let source = b"\0ABC\0DEF\0";
    let mut ui = ui(source);
    open(&mut ui);
    finish(&mut ui);
    key(&mut ui, KeyCode::F(10));
    assert_eq!(ui.strings_store_path().unwrap().as_os_str(), "");
    type_text(&mut ui, "first.txt");
    ui.complete_strings_store(2);

    for failed in [false, true] {
        key(&mut ui, KeyCode::F(10));
        assert_eq!(ui.strings_store_path().unwrap().as_os_str(), "first.txt");
        type_text(&mut ui, "draft.txt");
        assert_eq!(ui.strings_store_path().unwrap().as_os_str(), "draft.txt");
        if failed {
            ui.report_strings_store_failure("failed");
        }
        key(&mut ui, KeyCode::Esc);
    }
    key(&mut ui, KeyCode::F(10));
    key(&mut ui, KeyCode::Left);
    type_text(&mut ui, "Z");
    assert_eq!(ui.strings_store_path().unwrap().as_os_str(), "first.txZ");
    ui.complete_strings_store(2);
    key(&mut ui, KeyCode::F(10));
    assert_eq!(ui.strings_store_path().unwrap().as_os_str(), "first.txZ");
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn strings_help_opens_the_store_and_filter_prompts() {
    let mut ui = ui(b"xx\0first-name\0second-name\0");
    open(&mut ui);
    finish(&mut ui);
    key(&mut ui, KeyCode::F(1));
    for _ in 0..6 {
        key(&mut ui, KeyCode::Down);
    }
    key(&mut ui, KeyCode::Char(' '));
    assert!(screen(&mut ui, 80, 25).contains(" Store "));
    assert!(ui.has_input_caret());
    type_text(&mut ui, "strings.txt");
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[Strings Store]"));
    assert!(!ui.has_input_caret());
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("strings.txt"));
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::Continue);
    assert!(screen(&mut ui, 80, 25).contains("A01  File"));

    key(&mut ui, KeyCode::F(1));
    for _ in 0..5 {
        key(&mut ui, KeyCode::Down);
    }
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
    options(&mut ui);
    for _ in 0..10 {
        key(&mut ui, KeyCode::Down);
    }
    assert!(screen(&mut ui, 40, 8).contains("UTF-16BE"));
    let _ = screen(&mut ui, 15, 4);
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("A01  File"));
    options(&mut ui);
    for _ in 0..6 {
        key(&mut ui, KeyCode::Down);
    }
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
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "10000");
    key(&mut ui, KeyCode::Enter);
    let _ = screen(&mut ui, 80, 25);
    let top = ui.top;
    ui.key(KeyEvent::new(KeyCode::F(6), KeyModifiers::ALT));
    ui.advance_strings();
    assert!(ui.strings_scanning());
    assert!(screen(&mut ui, 80, 25).contains("A01  Block"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert!(ui.editor.strings().is_none());
    assert_eq!(ui.editor.block_selection(), block);
    assert_eq!(ui.editor.cursor().get(), 0x10000);
    assert_eq!(ui.top, top);
    assert_eq!(ui.editor.document().generation(), 0);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 65000);
}

#[test]
fn decode_enter_searches_for_the_string_reference_and_backspace_reopens_the_results() {
    let mut code = [0u8; 24];
    code[..11].copy_from_slice(&[0xcc, 0xe9, 0x0a, 0, 0, 0, 0xe9, 5, 0, 0, 0]);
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
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "9");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 9);
    control(&mut ui, KeyCode::F(6));
    ui.advance_search();
    assert_eq!(ui.editor.cursor().get(), 6);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 1);
    assert!(ui.dialog.is_none());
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

#[test]
fn filtered_page_two_preserves_the_mask_and_selection_across_navigation() {
    let mut source = vec![0; 0x10008];
    for index in 0..519 {
        let start = index * 8;
        source[start..start + 7].copy_from_slice(format!("HIT{index:04}").as_bytes());
    }
    source[0x10000..0x10007].copy_from_slice(b"HIT0519");
    let mut ui = ui(&source);
    ui.dispatch(Command::SelectFileBlock(FileRange {
        offset: FileOffset::new(0x1000),
        len: 0xf008,
    }));
    let selection = ui.editor.block_selection();
    open(&mut ui);
    finish(&mut ui);
    let list = screen(&mut ui, 80, 25);
    assert!(list.contains("A01  Block") && list.contains("8 strings"));
    assert_eq!(
        ui.editor.strings().unwrap().hits()[0].range.offset.get(),
        0x1000
    );

    // From Block, S cycles through Image to File. Down changes A01 to A--.
    for accept in [false, true] {
        options(&mut ui);
        key(&mut ui, KeyCode::Down);
        type_text(&mut ui, "ss");
        if !accept {
            key(&mut ui, KeyCode::Esc);
            assert_eq!(screen(&mut ui, 80, 25), list);
        }
    }
    key(&mut ui, KeyCode::Enter);
    finish(&mut ui);
    assert!(screen(&mut ui, 80, 25).contains("A--  File"));
    key(&mut ui, KeyCode::F(9));
    type_text(&mut ui, "HIT*");
    key(&mut ui, KeyCode::Enter);
    finish(&mut ui);
    assert_eq!(ui.editor.strings().unwrap().hits().len(), 512);
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::PageDown);
    finish(&mut ui);
    key(&mut ui, KeyCode::End);
    let page = screen(&mut ui, 80, 25);
    assert!(
        page.contains("page 2") && page.contains("00010000       7  ASCII  HIT0519"),
        "{page}"
    );
    key(&mut ui, KeyCode::F(9));
    assert!(screen(&mut ui, 80, 25).contains("HIT*"));
    key(&mut ui, KeyCode::PageUp);
    type_text(&mut ui, "miss");
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), page);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x10000);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 0x1000);
    assert_eq!(screen(&mut ui, 80, 25), page);
    key(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::PageUp);
    finish(&mut ui);
    assert_eq!(ui.editor.strings().unwrap().page(), 1);
    assert_eq!(ui.editor.strings().unwrap().hits()[0].preview, "HIT0000");
    assert_eq!(ui.editor.block_selection(), selection);
    assert_eq!(ui.editor.document().generation(), 0);
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn strings_starts_in_a01_and_cycles_types_in_all_default_modes() {
    let mut source = [0; 128];
    source[..3].copy_from_slice(b"ABC");
    for (offset, word) in [(0x50, "EVEN"), (0x61, "ODD")] {
        for (index, unit) in word.encode_utf16().enumerate() {
            let at = offset + index * 2;
            source[at..at + 2].copy_from_slice(&unit.to_le_bytes());
        }
    }

    for mode in [ViewMode::Text, ViewMode::Hex, ViewMode::Code] {
        let mut ui = ui(&source);
        ui.dispatch(Command::SetMode(mode));
        open(&mut ui);
        let all: &[u64] = &[0, 0x50, 0x61];
        for (label, expected) in [
            ("A01", all),
            ("A--", &all[..1]),
            ("-0-", &all[1..2]),
            ("--1", &all[2..]),
            ("-01", &all[1..]),
            ("A01", all),
        ] {
            finish(&mut ui);
            let scan = ui.editor.strings().unwrap();
            assert_eq!(scan.encoding().to_string(), label);
            assert_eq!(
                scan.hits()
                    .iter()
                    .map(|hit| hit.range.offset.get())
                    .collect::<Vec<_>>(),
                expected,
                "{mode:?} {label}"
            );
            let spans: Vec<_> = scan
                .hits()
                .iter()
                .map(|hit| (hit.range.len, hit.encoding.to_string()))
                .collect();
            for (&offset, (length, encoding)) in expected.iter().zip(spans) {
                let (size, kind) = match offset {
                    0 => (3, "ASCII"),
                    0x50 => (8, "Unicode/Even"),
                    0x61 => (6, "Unicode/Odd"),
                    _ => unreachable!(),
                };
                assert_eq!((length, encoding.as_str()), (size, kind));
            }
            key(&mut ui, KeyCode::F(6));
        }
        key(&mut ui, KeyCode::Esc);
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.mode(), mode);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        assert_eq!(bytes(&mut ui), source);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn f1_in_the_goto_field_describes_the_field() {
    let mut ui = ui(b"xx\0first-name\0noise");
    open(&mut ui);
    finish(&mut ui);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "1");
    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 80, 25);
    super::assert_field_keys(&help);
    for row in [
        "[StringEdit]",
        "Return to the list",
        "last Calculator result",
    ] {
        assert!(help.contains(row), "{row}: {help}");
    }
    assert!(!help.contains("9Filter"), "{help}");
    // The field is still open with its text, and `$` works in it.
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), 1);
}
