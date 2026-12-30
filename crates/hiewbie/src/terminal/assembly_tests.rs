use super::*;

fn code_editor(bytes: &[u8], mode: DecodeMode) -> Ui<MemorySource> {
    let mut ui = ui(bytes);
    ui.editor.dispatch(Command::SetRaw(true)).unwrap();
    ui.editor
        .dispatch(Command::SetDecodeMode(Some(mode)))
        .unwrap();
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    ui
}

fn source(ui: &mut Ui<MemorySource>, text: &str) {
    control(ui, KeyCode::Char('u'));
    for character in text.chars() {
        key(ui, KeyCode::Char(character));
    }
}

fn segment(frame: &str, row: usize, start: usize, count: usize) -> String {
    frame
        .lines()
        .nth(row)
        .unwrap()
        .chars()
        .skip(start)
        .take(count)
        .collect()
}

#[test]
fn h20_x86_source_errors_and_quoted_patches_preserve_the_transaction() {
    let original = [0xb8, 0, 0, 0, 0, 0xcc];
    let mut ui = code_editor(&original, DecodeMode::X86_32);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(2));
    for text in [
        r#"mov eax,"ABCDEFGHI""#,
        "mov eax,2*3",
        "mov [eax],1",
        "mov eax,@TEST",
    ] {
        source(&mut ui, text);
        key(&mut ui, KeyCode::Enter);
        assert!(!ui.has_input_caret(), "{text}");
        assert_eq!(bytes(&mut ui), original);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        assert!(!ui.editor.document().is_dirty());
        key(&mut ui, KeyCode::Esc);
        assert!(ui.has_input_caret());
    }
    source(&mut ui, r#"mov eax,"sign""#);
    key(&mut ui, KeyCode::Enter);
    let expected = [0xb8, 0x6e, 0x67, 0x69, 0x73, 0xcc];
    assert_eq!(bytes(&mut ui), expected);
    assert_eq!(ui.editor.cursor(), FileOffset::new(5));
    key(&mut ui, KeyCode::Esc);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(bytes(&mut ui), expected);
}

#[test]
fn h20_f4_lists_the_default_first_and_applies_the_next_encoding_only_on_enter() {
    for (text, original, first, second, expected) in [
        (
            "add eax,1",
            &[0xb8, 0, 0, 0, 0, 0xcc][..],
            "83C001",
            "0501000000",
            &[0x05, 1, 0, 0, 0, 0xcc][..],
        ),
        (
            "sal eax,1",
            &[0x83, 0xc0, 0, 0xcc],
            "D1F0",
            "C1F001",
            &[0xc1, 0xf0, 1, 0xcc],
        ),
    ] {
        let mut ui = code_editor(original, DecodeMode::X86_32);
        key(&mut ui, KeyCode::F(3));
        key(&mut ui, KeyCode::F(2));
        key(&mut ui, KeyCode::F(4));
        source(&mut ui, text);
        key(&mut ui, KeyCode::Enter);
        let frame = screen(&mut ui, 100, 30);
        let mut rows = frame
            .lines()
            .skip_while(|line| !line.contains("Select command"))
            .skip(1);
        assert!(rows.next().unwrap().contains(first), "{text}");
        assert!(rows.next().unwrap().contains(second), "{text}");
        key(&mut ui, KeyCode::Down);
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
        key(&mut ui, KeyCode::Enter);
        assert_eq!(bytes(&mut ui), expected, "{text}");
        assert_eq!(
            ui.editor.cursor(),
            FileOffset::new((expected.len() - 1) as u64)
        );
        key(&mut ui, KeyCode::Esc);
        control(&mut ui, KeyCode::Char('z'));
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn h20_x86_aliases_and_vex_patch_exactly_one_selected_span() {
    for (mode, original, text, expected) in [
        (
            DecodeMode::X86_16,
            &[0x8b, 0x86, 0, 0][..],
            "vaddps xmm1,xmm2,xmm3",
            &[0xc5, 0xe8, 0x58, 0xcb][..],
        ),
        (
            DecodeMode::X86_16,
            &[0x66, 0x8b, 0x86, 0, 0],
            "vaddps xmm1,xmm2,[eax]",
            &[0x67, 0xc5, 0xe8, 0x58, 0x08],
        ),
        (DecodeMode::X86_32, &[0xb0, 0], "jnae 10", &[0x72, 0x0e]),
        (DecodeMode::X86_32, &[0xb0, 0], "loopnz 10", &[0xe0, 0x0e]),
        (DecodeMode::X86_32, &[0xb0, 0], "sal eax,1", &[0xd1, 0xf0]),
        (
            DecodeMode::X86_32,
            &[0x83, 0xc0, 0],
            "setpo al",
            &[0x0f, 0x9b, 0xc0],
        ),
        (
            DecodeMode::X86_64,
            &[0x83, 0xc0, 0],
            "cmovng eax,ebx",
            &[0x0f, 0x4e, 0xc3],
        ),
    ] {
        let original = [original, &[0xcc]].concat();
        let mut ui = code_editor(&original, mode);
        key(&mut ui, KeyCode::F(3));
        key(&mut ui, KeyCode::F(2));
        source(&mut ui, text);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(bytes(&mut ui), [expected, &[0xcc]].concat(), "{text}");
        assert_eq!(
            ui.editor.cursor(),
            FileOffset::new(expected.len() as u64),
            "{text}"
        );
        key(&mut ui, KeyCode::Esc);
        control(&mut ui, KeyCode::Char('z'));
        assert_eq!(bytes(&mut ui), original);
    }
}

#[test]
fn decode_tab_edits_the_selected_instruction_and_escape_leaves_raw_entry_active() {
    let mut ui = code_editor(&[0x90; 64], DecodeMode::X86_32);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Tab);
    let frame = screen(&mut ui, 100, 30);
    assert!(frame.contains("CommandSelect: Off"));
    assert_eq!(segment(&frame, 15, 18, 3), "nop");
    let wide = screen(&mut ui, 162, 52);
    assert_eq!(segment(&wide, 26, 49, 3), "nop");
    assert!(ui.has_input_caret());
    source(&mut ui, "int3");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui)[..2], [0xcc, 0x90]);
    assert!(ui.editor.is_editing());
    key(&mut ui, KeyCode::Esc);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), [0x90; 64]);

    key(&mut ui, KeyCode::Tab);
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.entry_column, EntryColumn::Hex);
}

#[test]
fn avx_packed_spelling_does_not_change_assembly_input() {
    let original = [0xc5, 0xe9, 0xfc, 0xcb, 0x90];
    let mut ui = code_editor(&original, DecodeMode::X86_32);
    assert!(
        screen(&mut ui, 100, 30)
            .lines()
            .nth(1)
            .unwrap()
            .contains("vpsubq")
    );
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Tab);
    let frame = screen(&mut ui, 100, 30);
    assert_eq!(segment(&frame, 15, 18, 6), "vpaddb");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn assembly_prefill_keeps_the_bytes_of_an_ip_relative_operand() {
    for (original, operand) in [
        (&[0x8b, 5, 0xfc, 0xff, 0xff, 0xff, 0x90][..], "[000000002]"),
        (
            &[0x67, 0x8b, 5, 0xf8, 0xff, 0xff, 0xff, 0x90][..],
            "[eip][-8]",
        ),
    ] {
        let mut ui = code_editor(original, DecodeMode::X86_64);
        ui.editor
            .dispatch(Command::SetRawBase(VirtualAddress::new(0x140001000)))
            .unwrap();
        key(&mut ui, KeyCode::F(3));
        key(&mut ui, KeyCode::Tab);
        let frame = screen(&mut ui, 100, 30);
        assert!(frame.lines().nth(15).unwrap().contains(operand), "{frame}");
        key(&mut ui, KeyCode::Enter);
        assert!(ui.has_input_caret());
        assert_eq!(segment(&screen(&mut ui, 100, 30), 15, 18, 3), "nop");
        assert_eq!(
            ui.editor.cursor(),
            FileOffset::new((original.len() - 1) as u64)
        );
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn assembler_accepts_a_prefilled_memory_nop_without_a_size() {
    let original = [0x0f, 0x1f, 0, 0x90];
    let mut ui = code_editor(&original, DecodeMode::X86_32);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Tab);
    assert_eq!(
        segment(&screen(&mut ui, 100, 30), 15, 18, 20),
        "nop          [eax]░░"
    );
    key(&mut ui, KeyCode::Enter);
    assert_eq!(segment(&screen(&mut ui, 100, 30), 15, 18, 3), "nop");
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn assembler_first_input_replaces_the_instruction_and_first_delete_clears_it() {
    let original = [0x90; 3];
    for (open, first, expected) in [
        (KeyCode::Tab, KeyCode::Char('n'), "n"),
        (KeyCode::F(2), KeyCode::Char('5'), "5"),
        (KeyCode::Enter, KeyCode::Char('.'), "."),
        (KeyCode::Tab, KeyCode::Char(' '), " "),
        (KeyCode::F(2), KeyCode::Delete, ""),
    ] {
        let mut ui = code_editor(&original, DecodeMode::X86_32);
        key(&mut ui, KeyCode::F(3));
        key(&mut ui, open);
        key(&mut ui, first);
        let frame = screen(&mut ui, 100, 30);
        assert_eq!(
            segment(&frame, 15, 18, expected.len() + 1),
            format!("{expected}░"),
            "{first:?}"
        );
        key(&mut ui, KeyCode::Esc);
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn assembler_caret_keys_keep_the_source_for_local_changes() {
    for (start, next, expected) in [
        (KeyCode::Right, KeyCode::Char('x'), "nopx"),
        (KeyCode::End, KeyCode::Char('x'), "nopx"),
        (KeyCode::Left, KeyCode::Char('x'), "nox"),
        (KeyCode::Home, KeyCode::Delete, "op"),
        (KeyCode::Left, KeyCode::Delete, "no"),
        (KeyCode::End, KeyCode::Delete, "nop"),
        (KeyCode::Backspace, KeyCode::Char('x'), "nox"),
    ] {
        let mut ui = code_editor(&[0x90; 3], DecodeMode::X86_32);
        key(&mut ui, KeyCode::F(3));
        key(&mut ui, KeyCode::Tab);
        key(&mut ui, start);
        key(&mut ui, next);
        assert!(
            screen(&mut ui, 100, 30).contains(&format!("{expected}░")),
            "{start:?} {next:?}"
        );
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn assembler_rearms_replacement_after_each_write() {
    let mut ui = code_editor(&[0xcc, 0xcc, 0x90], DecodeMode::X86_32);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Tab);
    type_text(&mut ui, "nop");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), [0x90, 0xcc, 0x90]);
    assert!(screen(&mut ui, 100, 30).contains("int          3░"));
    key(&mut ui, KeyCode::Delete);
    type_text(&mut ui, "nop");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), [0x90; 3]);
    assert_eq!(ui.editor.cursor(), FileOffset::new(2));
    key(&mut ui, KeyCode::Esc);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), [0x90, 0xcc, 0x90]);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), [0xcc, 0xcc, 0x90]);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn assembler_matches_observed_prompt_geometry_caret_and_candidate_rows() {
    use ratatui::backend::Backend;
    use ratatui::layout::Position;
    use ratatui::style::Color;

    let mut ui = code_editor(&[0x90; 64], DecodeMode::X86_32);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(2));
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert!(ui.has_input_caret());
    assert_eq!(
        terminal.backend_mut().get_cursor_position().unwrap(),
        Position::new(21, 15)
    );
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(16, 14)].symbol(), "╔");
    assert_eq!(buffer[(83, 16)].symbol(), "╝");
    assert_eq!(buffer[(86, 15)].bg, Color::Black);
    assert_eq!(buffer[(18, 15)].symbol(), "n");
    assert_eq!(buffer[(18, 15)].bg, Color::Cyan);
    let frame = screen(&mut ui, 100, 30);
    assert_eq!(segment(&frame, 13, 83, 3), "[x]");
    assert_eq!(
        segment(&frame, 16, 16, 68),
        format!("╚{} CommandSelect: Off {}╝", "═".repeat(23), "═".repeat(23))
    );
    assert!(frame.lines().last().unwrap().contains("4Select"));

    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 100, 30);
    assert!(help.contains("[Assembler]"));
    assert!(help.contains("Move the caret first to edit it"));
    assert!(help.contains("Clear the initial line"));
    assert_eq!(help.matches("Toggle the encoding-choice list").count(), 1);
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::Up);
    ui.key(KeyEvent::new_with_kind(
        KeyCode::Char(' '),
        KeyModifiers::NONE,
        KeyEventKind::Repeat,
    ));
    assert!(!ui.has_input_caret());
    key(&mut ui, KeyCode::Char(' '));
    assert!(ui.has_input_caret());
    assert!(screen(&mut ui, 100, 30).contains("CommandSelect: On"));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(
        terminal.backend_mut().get_cursor_position().unwrap(),
        Position::new(21, 15)
    );
    assert_eq!(bytes(&mut ui), [0x90; 64]);
    key(&mut ui, KeyCode::Enter);
    assert!(!ui.has_input_caret());
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(33, 10)].symbol(), "╔");
    assert_eq!(buffer[(66, 20)].symbol(), "╝");
    assert_eq!(buffer[(35, 11)].bg, Color::Black);
    assert_eq!(buffer[(35, 12)].fg, Color::Blue);
    let frame = screen(&mut ui, 100, 30);
    assert_eq!(segment(&frame, 11, 35, 2), "90");
    assert_eq!(segment(&frame, 19, 35, 18), "660F1F840000000000");
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 100, 30).contains("Canceled"));
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 100, 30).contains("CommandSelect: On"));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert!(!ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::Esc);
    assert!(ui.editor.is_editing());
}

#[test]
fn code_assembly_keeps_edit_state_across_help_invalid_input_and_nested_escape() {
    let mut ui = code_editor(&[0xb8, 1, 2, 3, 4, 0xcc], DecodeMode::X86_32);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('a'));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.pending_nibble, Some(0xa));
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[Assembler]"));
    assert!(!ui.has_input_caret());
    key(&mut ui, KeyCode::Esc);
    assert!(ui.has_input_caret());

    source(&mut ui, "badopcode");
    key(&mut ui, KeyCode::Enter);
    assert!(!ui.has_input_caret());
    assert_eq!(
        segment(&screen(&mut ui, 100, 30), 15, 40, 19),
        "Illegal instruction"
    );
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("badopcode"));
    assert!(ui.has_input_caret());
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.pending_nibble, Some(0xa));
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));

    key(&mut ui, KeyCode::F(2));
    source(&mut ui, "nop");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), [0x90, 1, 2, 3, 4, 0xcc]);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert!(ui.pending_nibble.is_none());
    assert!(ui.has_input_caret());
    key(&mut ui, KeyCode::Esc);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), [0xb8, 1, 2, 3, 4, 0xcc]);
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(bytes(&mut ui), [0x90, 1, 2, 3, 4, 0xcc]);
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
}

#[test]
fn assembler_preview_widens_the_span_and_applies_the_displayed_patch_once() {
    let original = [0xcc; 8];
    let mut ui = code_editor(&original, DecodeMode::X86_32);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(2));
    source(&mut ui, "jmp 10");
    control(&mut ui, KeyCode::Char('p'));
    let preview = screen(&mut ui, 100, 30);
    assert!(preview.contains("x86-32  0  5 byte(s)  preserve"));
    assert!(preview.contains("After   E9 0B 00 00 00"));
    assert_eq!(bytes(&mut ui), original);
    key(&mut ui, KeyCode::Char('-'));
    assert!(screen(&mut ui, 100, 30).contains("The selected span allows 4."));
    key(&mut ui, KeyCode::Char('w'));
    key(&mut ui, KeyCode::Char('+'));
    key(&mut ui, KeyCode::Char('p'));
    let preview = screen(&mut ui, 100, 30);
    assert!(preview.contains("x86-32  0  6 byte(s)  NOP"));
    assert!(preview.contains("Before  CC CC CC CC CC CC"));
    assert!(preview.contains("After   E9 0B 00 00 00 90"));
    assert_eq!(bytes(&mut ui), original);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), [0xe9, 0x0b, 0, 0, 0, 0x90, 0xcc, 0xcc]);
    assert_eq!(ui.editor.cursor(), FileOffset::new(6));
    key(&mut ui, KeyCode::Esc);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document_mut().undo().unwrap());
}

#[test]
fn assembler_uses_aarch64_actual_address_and_alt_f2_preserves_marked_block() {
    let original = [0x1f, 0x20, 0x03, 0xd5, 0xc0, 0x03, 0x5f, 0xd6];
    let mut ui = code_editor(&original, DecodeMode::Aarch64);
    ui.editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)))
        .unwrap();
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(2));
    // Edit has file offsets, so this is the address 1010h.
    source(&mut ui, "b 10");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), [4, 0, 0, 0x14, 0xc0, 3, 0x5f, 0xd6]);
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));
    ui.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT));
    assert_eq!(bytes(&mut ui), [4, 0, 0, 0x14, 0x1f, 0x20, 3, 0xd5]);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), [4, 0, 0, 0x14, 0xc0, 3, 0x5f, 0xd6]);
    key(&mut ui, KeyCode::Esc);

    ui.editor.dispatch(Command::SelectWholeBlock).unwrap();
    assert_eq!(key(&mut ui, KeyCode::F(2)), UiAction::Continue);
    assert!(matches!(ui.dialog, Some(Dialog::BlockWrite(_))));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(3));
    ui.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn assembler_takes_the_address_of_a_bookmark() {
    let mut bytes = [0x90; 64];
    let mut app = code_editor(&bytes, DecodeMode::X86_32);
    app.editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0x40_1000)))
        .unwrap();
    app.editor
        .dispatch(Command::Goto(FileOffset::new(0x20)))
        .unwrap();
    screen(&mut app, 80, 25);
    key(&mut app, KeyCode::Char('+'));
    app.editor
        .dispatch(Command::Goto(FileOffset::new(0)))
        .unwrap();
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Tab);
    source(&mut app, "call $2");
    key(&mut app, KeyCode::Enter);
    let refused = screen(&mut app, 80, 25);
    assert!(refused.contains("Bookmark 2 is empty"), "{refused}");
    key(&mut app, KeyCode::Esc);
    source(&mut app, "call $1");
    key(&mut app, KeyCode::Enter);
    // The instruction is longer than the NOP under it.
    key(&mut app, KeyCode::Char('y'));
    bytes[..5].copy_from_slice(&[0xe8, 0x1b, 0, 0, 0]);
    assert_eq!(super::bytes(&mut app), bytes);
    let help = {
        key(&mut app, KeyCode::F(1));
        screen(&mut app, 80, 25)
    };
    assert!(
        help.contains("Use the address of a bookmark as an operand"),
        "{help}"
    );
}

#[test]
fn assembler_closes_at_eof_without_reseeding_inside_a64_word() {
    let mut ui = code_editor(&[0xc0, 3, 0x5f, 0xd6], DecodeMode::Aarch64);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(2));
    source(&mut ui, "nop");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), [0x1f, 0x20, 3, 0xd5]);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    assert!(ui.editor.is_editing());
}

#[test]
fn assembler_reseeds_observed_far_forms_without_reencoding_different_bytes() {
    let original = [0xff, 0x28, 0x66, 0xff, 0x28, 0xff, 0x18, 0x90];
    let mut ui = code_editor(&original, DecodeMode::X86_32);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(2));
    for (prefill, next) in [
        ("jmpf         f,[eax]", 2),
        ("jmpf         d,[eax]", 5),
        ("callf        f,[eax]", 7),
    ] {
        assert!(screen(&mut ui, 100, 30).contains(prefill));
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor(), FileOffset::new(next));
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn assembler_keeps_pasted_source_caret_and_history_inside_the_prompt() {
    let original = [0x90; 4];
    let mut ui = code_editor(&original, DecodeMode::X86_32);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::PageUp);
    let paste = KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL);
    assert!(ui.clipboard_key(paste, |limit| {
        assert_eq!(limit, hiewbie_core::assembly::MAX_SOURCE_BYTES);
        Ok("in3".into())
    }));
    key(&mut ui, KeyCode::Left);
    key(&mut ui, KeyCode::Insert);
    key(&mut ui, KeyCode::Char('t'));
    key(&mut ui, KeyCode::End);
    type_text(&mut ui, "bad");
    for _ in 0..3 {
        key(&mut ui, KeyCode::Left);
    }
    ui.key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::ALT));
    assert!(screen(&mut ui, 80, 25).contains("int3░"));

    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let caret = terminal.get_cursor_position().unwrap();
    key(&mut ui, KeyCode::F(1));
    assert!(!ui.has_input_caret());
    assert!(!ui.clipboard_key(paste, |_| panic!("Help must not inspect the clipboard")));
    key(&mut ui, KeyCode::Esc);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap(), caret);

    ui.paste("bad\r\u{1b}[20~");
    assert!(screen(&mut ui, 80, 25).contains("Paste contains control characters"));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("int3░"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), [0xcc, 0x90, 0x90, 0x90]);

    key(&mut ui, KeyCode::PageDown);
    assert!(screen(&mut ui, 80, 25).contains(" History "));
    assert!(!ui.has_input_caret());
    ui.paste("int3");
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("nop░"));
    key(&mut ui, KeyCode::PageDown);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), [0xcc, 0x90, 0x90, 0x90]);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), [0xcc, 0xcc, 0x90, 0x90]);
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn explicit_padding_reviews_the_same_patch_with_or_without_a_mark() {
    for (mode, instruction, command, expected) in [
        (DecodeMode::X86_32, &[0xcc][..], "clc", &[0xf8, 0x90][..]),
        (
            DecodeMode::Aarch64,
            &[0xc0, 3, 0x5f, 0xd6],
            "b 10",
            &[4, 0, 0, 0x14, 0x1f, 0x20, 3, 0xd5],
        ),
    ] {
        for marked in [false, true] {
            let original = instruction.repeat(4);
            let mut app = code_editor(&original, mode);
            app.editor
                .dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)))
                .unwrap();
            if marked {
                app.editor.dispatch(Command::SelectWholeBlock).unwrap();
            }
            key(&mut app, KeyCode::F(3));
            let mark = app.editor.block_selection();
            assert_eq!(mark.is_some(), marked);
            key(&mut app, KeyCode::F(2));
            source(&mut app, command);
            for cancel in [true, false] {
                control(&mut app, KeyCode::Char('p'));
                key(&mut app, KeyCode::Char('+'));
                key(&mut app, KeyCode::Char('p'));
                let frame = screen(&mut app, 100, 30);
                assert!(
                    frame.contains(&format!("{mode}  1000  {} byte(s)  NOP", expected.len())),
                    "{frame}"
                );
                let after = expected
                    .iter()
                    .map(|b| format!("{b:02X}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                assert!(frame.contains(&format!("After   {after}")), "{frame}");
                assert_eq!(bytes(&mut app), original);
                if cancel {
                    key(&mut app, KeyCode::Esc);
                    assert!(screen(&mut app, 100, 30).contains(command));
                    assert_eq!(app.editor.block_selection(), mark);
                    assert_eq!(app.editor.cursor(), FileOffset::new(0));
                    assert_eq!(app.editor.document().generation(), 0);
                    assert!(!app.editor.document().is_dirty());
                }
            }
            key(&mut app, KeyCode::Enter);
            key(&mut app, KeyCode::Esc);
            let mut changed = original.clone();
            changed[..expected.len()].copy_from_slice(expected);
            assert_eq!(bytes(&mut app), changed);
            assert_eq!(app.editor.cursor().get(), expected.len() as u64);
            control(&mut app, KeyCode::Char('z'));
            assert_eq!(bytes(&mut app), original);
            assert!(!app.editor.document_mut().undo().unwrap());
            control(&mut app, KeyCode::Char('y'));
            assert_eq!(bytes(&mut app), changed);
            assert!(!app.editor.document_mut().redo().unwrap());
        }
    }
}

#[test]
fn every_field_opens_in_the_line_edit_mode_and_insert_changes_only_that_field() {
    use super::field::set_line_edit_mode;
    use crate::settings::cursor::LineEditMode;
    type Open = fn(&mut Ui<MemorySource>);

    let open: &[(&str, Open)] = &[
        ("Goto", |ui| {
            key(ui, KeyCode::F(5));
        }),
        ("Search", |ui| {
            key(ui, KeyCode::F(7));
        }),
        ("Calculator", |ui| {
            control(ui, KeyCode::Char('l'));
        }),
        ("Assembler", |ui| {
            key(ui, KeyCode::F(3));
            key(ui, KeyCode::F(2));
        }),
        ("Comment", |ui| {
            key(ui, KeyCode::Char(';'));
        }),
    ];
    for (mode, first, second) in [
        (
            LineEditMode::Overwrite,
            CaretMode::Overwrite,
            CaretMode::Insert,
        ),
        (
            LineEditMode::Insert,
            CaretMode::Insert,
            CaretMode::Overwrite,
        ),
    ] {
        set_line_edit_mode(mode);
        for (name, open) in open {
            let mut ui = code_editor(&[0x90; 16], DecodeMode::X86_32);
            assert_eq!(ui.input_caret(), None);
            for _ in 0..2 {
                open(&mut ui);
                assert_eq!(ui.input_caret(), Some(first), "{name}, {mode:?}");
                key(&mut ui, KeyCode::Insert);
                assert_eq!(ui.input_caret(), Some(second), "{name}, {mode:?}");
                key(&mut ui, KeyCode::Esc);
                if ui.editor.is_editing() {
                    key(&mut ui, KeyCode::Esc);
                }
                assert_eq!(ui.input_caret(), None, "{name}");
            }
        }
    }
    set_line_edit_mode(LineEditMode::Overwrite);
}

#[test]
fn assembler_follows_the_thumb_it_block_and_widens_by_halfwords() {
    // it ne; movne r0, 1; bl 8; b $
    let original = [0x18, 0xbf, 0x01, 0x20, 0, 0xf0, 0, 0xf8, 0xfe, 0xe7];
    let mut ui = code_editor(&original, DecodeMode::Thumb);
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(2)))
        .unwrap();
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(2));
    assert!(screen(&mut ui, 80, 25).contains("movne r0, 0x1"));
    source(&mut ui, "movs r0, 2");
    key(&mut ui, KeyCode::Enter);
    let error = screen(&mut ui, 80, 25);
    assert!(
        error.contains("The condition differs from the IT block"),
        "{error}"
    );
    key(&mut ui, KeyCode::Esc);
    source(&mut ui, "movne r0, 2");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui)[..4], [0x18, 0xbf, 0x02, 0x20]);

    // The next row is open. Its first encoding is short, and the preview
    // changes the span in halfwords.
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));
    source(&mut ui, "movs r0, 3");
    control(&mut ui, KeyCode::Char('p'));
    assert!(screen(&mut ui, 100, 30).contains("thumb  4  4 byte(s)"));
    key(&mut ui, KeyCode::Char('+'));
    assert!(screen(&mut ui, 100, 30).contains("thumb  4  6 byte(s)"));
    key(&mut ui, KeyCode::Char('-'));
    key(&mut ui, KeyCode::Char('p'));
    let preview = screen(&mut ui, 100, 30);
    assert!(preview.contains("After   03 20 00 BF"), "{preview}");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(
        bytes(&mut ui),
        [0x18, 0xbf, 0x02, 0x20, 0x03, 0x20, 0x00, 0xbf, 0xfe, 0xe7]
    );
}

#[test]
fn assembler_asks_before_a_longer_instruction_overwrites_the_next_bytes() {
    let original = [0x90, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46];
    let mut ui = code_editor(&original, DecodeMode::X86_32);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(2));
    source(&mut ui, "jmp 10");
    key(&mut ui, KeyCode::Enter);
    let question = screen(&mut ui, 80, 25);
    assert!(
        question.contains("Overwrite the next 4 bytes ?"),
        "{question}"
    );
    assert!(question.contains("(Y)es or (N)o ?"), "{question}");
    // Only the answers close the question.
    for code in [
        KeyCode::Enter,
        KeyCode::Char('x'),
        KeyCode::F(9),
        KeyCode::Down,
    ] {
        key(&mut ui, code);
        assert!(screen(&mut ui, 80, 25).contains("Overwrite the next 4 bytes ?"));
    }
    for code in [KeyCode::Char('n'), KeyCode::Char('N'), KeyCode::Esc] {
        key(&mut ui, code);
        assert!(ui.has_input_caret());
        assert!(screen(&mut ui, 80, 25).contains("jmp 10"));
        assert_eq!(bytes(&mut ui), original);
        key(&mut ui, KeyCode::Enter);
    }
    key(&mut ui, KeyCode::Char('y'));
    let changed = [0xe9, 0x0b, 0, 0, 0, 0x44, 0x45, 0x46];
    assert_eq!(bytes(&mut ui), changed);
    assert_eq!(ui.editor.cursor(), FileOffset::new(5));
    assert!(ui.has_input_caret());

    // The last instruction asks about the bytes of the file, and adds the rest.
    source(&mut ui, "jmp 10");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Overwrite the next 2 bytes ?"));
    assert_eq!(bytes(&mut ui), changed);
    key(&mut ui, KeyCode::Char('y'));
    let grown = screen(&mut ui, 80, 25);
    assert!(grown.contains("The file grows by 2 bytes"), "{grown}");
    assert_eq!(bytes(&mut ui), [0xe9, 0x0b, 0, 0, 0, 0xe9, 0x06, 0, 0, 0]);
    assert!(ui.dialog.is_none());
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), changed);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), original);

    // One byte, and a choice from the list of encodings.
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0)))
        .unwrap();
    key(&mut ui, KeyCode::F(2));
    source(&mut ui, "add al,1");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Overwrite the next byte ?"));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(4));
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Overwrite the next 2 bytes ?"));
    assert_eq!(bytes(&mut ui), original);
    key(&mut ui, KeyCode::Char('Y'));
    assert_eq!(bytes(&mut ui)[..4], [0x82, 0xc0, 0x01, 0x42]);
}

#[test]
fn assembler_overwrites_silently_when_the_profile_says_so() {
    let mut ui = code_editor(&[0x90, 0x40, 0x41, 0x42, 0x43, 0x44], DecodeMode::X86_32);
    ui.confirm_longer_instruction = false;
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(2));
    source(&mut ui, "jmp 10");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), [0xe9, 0x0b, 0, 0, 0, 0x44]);
    assert_eq!(ui.editor.cursor(), FileOffset::new(5));
}

#[test]
fn assembler_window_is_centered_on_every_width() {
    let mut ui = code_editor(&[0x90; 8], DecodeMode::X86_32);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(2));
    // The columns of the window measured in HIEW 8.63.
    for (width, left) in [(100, 14), (160, 44), (200, 64), (320, 124)] {
        let frame = screen(&mut ui, width, 35);
        let line = frame
            .lines()
            .find(|line| line.contains("CommandSelect: Off"))
            .unwrap();
        let border = line.chars().position(|cell| cell == '╚').unwrap();
        assert_eq!(border, left + 2, "{width}: {line}");
    }
}

#[test]
fn assembler_widens_its_error_window_for_a_long_message() {
    let mut ui = code_editor(&[0xcc; 8], DecodeMode::X86_32);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(2));
    for (text, message) in [
        ("frob", "           Illegal instruction            "),
        ("jmp 1`2", "Expected hexadecimal high and low address words"),
    ] {
        source(&mut ui, text);
        key(&mut ui, KeyCode::Enter);
        let frame = screen(&mut ui, 80, 25);
        assert!(frame.contains(&format!("║{message}║")), "{frame}");
        key(&mut ui, KeyCode::Esc);
    }

    let mut ui = code_editor(&[0x1f, 0x20, 0x03, 0xd5], DecodeMode::Aarch64);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(2));
    source(&mut ui, "smlal2 v0.2d, v1.2s, v2.2s");
    key(&mut ui, KeyCode::Enter);
    let frame = screen(&mut ui, 80, 25);
    assert!(
        frame.contains("Widening requires a 128-bit result"),
        "{frame}"
    );
    assert!(frame.contains("source half"), "{frame}");
}

#[test]
fn assembler_names_the_version_that_an_arm_instruction_needs() {
    let mut ui = code_editor(&[0, 0, 0xa0, 0xe1, 0, 0, 0xa0, 0xe1], DecodeMode::Arm);
    ui.editor
        .dispatch(Command::SetArmRevision(Some(
            hiewbie_core::instructions::ArmRevision::V5TE,
        )))
        .unwrap();
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(2));
    source(&mut ui, "movw r0, 1234");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Requires ARMv6T2"));
    key(&mut ui, KeyCode::Esc);
    source(&mut ui, "ldr r0, 4");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), [4, 0, 0x1f, 0xe5, 0, 0, 0xa0, 0xe1]);
}

#[test]
fn assembler_keeps_the_stored_bytes_of_an_unchanged_text() {
    // These instructions have another encoding that the assembler finds first.
    for (mode, bytes, length) in [
        (DecodeMode::X86_64, "66 83 C0 F0 C3", 4),
        (DecodeMode::X86_64, "F2 E8 00 01 00 00 48 89 C3 C3", 6),
        (DecodeMode::X86_64, "0F 1F 44 00 00 C3", 5),
        (DecodeMode::X86_64, "F3 0F 1E FA C3", 4),
        (DecodeMode::Aarch64, "20 30 02 8B C0 03 5F D6", 4),
        (DecodeMode::X86_64, "48 83 E4 F0 C3 90 90", 4),
        (DecodeMode::X86_32, "CC 55 8B EC", 1),
        (DecodeMode::X86_32, "6A F0 E8 00 00 00 00", 2),
    ] {
        let original: Vec<u8> = bytes
            .split(' ')
            .map(|byte| u8::from_str_radix(byte, 16).unwrap())
            .collect();
        for confirm in [true, false] {
            let mut ui = code_editor(&original, mode);
            ui.confirm_longer_instruction = confirm;
            key(&mut ui, KeyCode::F(3));
            key(&mut ui, KeyCode::F(2));
            key(&mut ui, KeyCode::Enter);
            let shown = screen(&mut ui, 80, 25);
            assert!(!shown.contains("Overwrite"), "{bytes}\n{shown}");
            assert_eq!(ui.editor.cursor().get(), length, "{bytes}");
            assert!(!ui.editor.document().is_dirty(), "{bytes}");
            assert_eq!(super::bytes(&mut ui), original, "{bytes}");
        }
    }
}
