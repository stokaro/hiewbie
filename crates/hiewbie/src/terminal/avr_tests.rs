//! The AVR plugin in the terminal: the vector map and F8 table, branches, and
//! reviewed assembly through the plugin's assembler.

use super::*;
use hiewbie_core::instructions::CpuProfile;

/// An editor in Hex with the packaged plugin loaded.
fn install<S: ByteSource>(mut app: Ui<S>) -> Ui<S> {
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/avr/avr.hxe");
    extensions_tests::load(&mut app, &package);
    super::key(&mut app, KeyCode::Esc);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app
}

fn ui(bytes: &[u8]) -> Ui<MemorySource> {
    install(super::ui(bytes))
}

/// Press a key and let the module answer, as the event loop does.
fn key<S: ByteSource>(app: &mut Ui<S>, code: KeyCode) {
    super::key(app, code);
    while app.run_pending_extension() {}
}

fn screen<S: ByteSource>(app: &mut Ui<S>, width: u16, height: u16) -> String {
    app.fit_extension_view(Rect::new(0, 0, width, height));
    while app.run_pending_extension() {}
    super::screen(app, width, height)
}

/// Choose AVR with Ctrl+A for a raw image that no map claims, and open Code.
fn choose_avr<S: ByteSource>(app: &mut Ui<S>) {
    control(app, KeyCode::Char('a'));
    key(app, KeyCode::Char('7'));
    key(app, KeyCode::Enter);
    assert_eq!(app.editor.mode(), ViewMode::Code);
}

fn goto<S: ByteSource>(app: &mut Ui<S>, offset: u64) {
    app.dispatch(Command::Goto(FileOffset::new(offset)));
}

/// The row of `address`, or of that offset without a map, as Code shows it.
fn row(screen: &str, address: u64) -> &str {
    let start = format!("{address:08X}: ");
    screen
        .lines()
        .find(|line| line.contains(&start))
        .unwrap_or_else(|| panic!("no row {start}: {screen}"))
}

/// Follow the branch of the row of `address` with the key that the row shows.
fn follow<S: ByteSource>(app: &mut Ui<S>, address: u64, (width, height): (u16, u16)) {
    let rows = screen(app, width, height);
    let line = row(&rows, address).trim_end();
    let label = line.chars().last().unwrap();
    assert!(line.contains("--"), "no key: {line}");
    key(app, KeyCode::Char(label));
}

/// F3, then F2: the assembler of the instruction under the cursor.
fn assembler<S: ByteSource>(app: &mut Ui<S>) {
    key(app, KeyCode::F(3));
    key(app, KeyCode::F(2));
    assert!(matches!(app.dialog, Some(Dialog::Assembly(_))));
}

/// Replace the text of the assembler field.
fn source<S: ByteSource>(app: &mut Ui<S>, text: &str) {
    control(app, KeyCode::Char('u'));
    for character in text.chars() {
        key(app, KeyCode::Char(character));
    }
}

#[test]
fn a_firmware_opens_with_its_vectors_and_its_branches_lead_back() {
    for size @ (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&avr_images::firmware());
        assert!(screen(&mut app, width, height).contains(" AVR "));
        // Enter in Hex opens Code at the same byte, as in HIEW.
        for at in [0, 0x74] {
            app.dispatch(Command::SetMode(ViewMode::Hex));
            goto(&mut app, at);
            key(&mut app, KeyCode::Enter);
            assert_eq!(app.editor.mode(), ViewMode::Code);
            assert_eq!(app.editor.cursor().get(), at);
        }
        let rows = screen(&mut app, width, height);
        assert!(row(&rows, 0x74).contains("ldi         r16,0x2a"), "{rows}");

        key(&mut app, KeyCode::F(8));
        let table = screen(&mut app, width, height);
        for text in [
            "No  Name          Word  Byte  Instruction",
            " 0  RESET         0000  0000  jmp 0x68",
            "16  TIMER0_OVF    0020  0040  jmp 0x92",
            "19  USART_UDRE    0026  004C  jmp 0x8c",
            "Flash 148 of 32768 bytes, SRAM 100-8FF, EEPROM 1 KiB",
            "4Bytes",
            "5Entry",
        ] {
            assert!(table.contains(text), "{text}: {table}");
        }
        // The higher screen has all 26 vectors, and the other scrolls.
        assert_eq!(table.contains("25  SPM_READY"), height == 35, "{table}");
        key(&mut app, KeyCode::End);
        let table = screen(&mut app, width, height);
        assert!(
            table.contains("25  SPM_READY     0032  0064  jmp 0x8c"),
            "{table}"
        );
        key(&mut app, KeyCode::Home);

        // Enter opens the code of the vector, and its key leads to the target.
        key(&mut app, KeyCode::Enter);
        assert!(app.dialog.is_none());
        assert_eq!(app.editor.mode(), ViewMode::Code);
        assert_eq!(app.editor.cursor().get(), 0);
        let rows = screen(&mut app, width, height);
        assert!(
            row(&rows, 0).contains("jmp        .000000068 ; word 0x34"),
            "{rows}"
        );
        follow(&mut app, 0, size);
        assert_eq!(app.editor.cursor().get(), 0x68);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), 0);

        // F4 goes to the bytes of the selected vector, F5 to the reset vector.
        for (code, offset, mode) in [
            (KeyCode::F(4), 0x40, ViewMode::Hex),
            (KeyCode::Enter, 0x40, ViewMode::Code),
            (KeyCode::F(5), 0, ViewMode::Code),
        ] {
            key(&mut app, KeyCode::F(8));
            for _ in 0..16 {
                key(&mut app, KeyCode::Down);
            }
            key(&mut app, code);
            assert!(app.dialog.is_none(), "{code:?}");
            assert_eq!(app.editor.cursor().get(), offset, "{code:?}");
            assert_eq!(app.editor.mode(), mode, "{code:?}");
        }
        goto(&mut app, 0x40);
        follow(&mut app, 0x40, size);
        assert_eq!(app.editor.cursor().get(), 0x92);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), 0x40);

        // Up and Down step over the four bytes of a call.
        goto(&mut app, 0x76);
        for (code, offset) in [
            (KeyCode::Down, 0x78),
            (KeyCode::Down, 0x7c),
            (KeyCode::Up, 0x78),
            (KeyCode::Up, 0x76),
        ] {
            key(&mut app, code);
            assert_eq!(app.editor.cursor().get(), offset, "{code:?}");
        }
        for (at, text) in [
            (0x76, "rcall      .000000090 ; word 0x48"),
            (0x78, "call       .000000090 ; word 0x48"),
        ] {
            goto(&mut app, at);
            let rows = screen(&mut app, width, height);
            assert!(row(&rows, at).contains(text), "{rows}");
            follow(&mut app, at, size);
            assert_eq!(app.editor.cursor().get(), 0x90);
            key(&mut app, KeyCode::Backspace);
            assert_eq!(app.editor.cursor().get(), at);
        }
        assert!(!app.editor.document().is_dirty());
    }
}

#[test]
fn the_jump_to_word_2_is_followed_to_byte_4_and_back() {
    for size @ (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&avr_images::acceptance());
        choose_avr(&mut app);
        let rows = screen(&mut app, width, height);
        assert!(
            row(&rows, 0).contains("rjmp        000000004 ; word 0x2"),
            "{rows}"
        );
        assert!(row(&rows, 4).contains("ldi         r16,0x2a"), "{rows}");
        follow(&mut app, 0, size);
        assert_eq!(app.editor.cursor().get(), 4);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), 0);
    }
}

/// An image that does not start with a `jmp` takes its map and F8 table from
/// the command list.
#[test]
fn another_raw_image_has_the_map_and_table_that_the_user_chooses() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&avr_images::acceptance());
        choose_avr(&mut app);
        for (command, argument) in [
            ("analysis.set-address-map", r#"{"map":"avr.flash"}"#),
            ("analysis.set-format-view", r#"{"view":"avr"}"#),
        ] {
            index_command(&mut app, command);
            let form = screen(&mut app, width, height);
            assert!(form.contains(command), "{form}");
            control(&mut app, KeyCode::Char('u'));
            type_text(&mut app, argument);
            key(&mut app, KeyCode::Enter);
            assert!(app.dialog.is_none(), "{}", screen(&mut app, width, height));
        }
        goto(&mut app, 4);
        key(&mut app, KeyCode::F(8));
        let table = screen(&mut app, width, height);
        for text in [
            " 0  RESET         0000  0000  rjmp 0x4",
            " 1  INT0          0002  0004  ldi r16,0x2a",
            " 2  INT1          0004  0008  not in the file",
            "Flash 8 of 32768 bytes",
        ] {
            assert!(table.contains(text), "{text}: {table}");
        }
        key(&mut app, KeyCode::F(5));
        assert!(app.dialog.is_none());
        assert_eq!(app.editor.cursor().get(), 0);
    }
}

#[test]
fn a_branch_of_a_raw_image_follows_the_base_that_the_user_gives() {
    let mut app = ui(&avr_images::acceptance());
    control(&mut app, KeyCode::Char('a'));
    key(&mut app, KeyCode::Char('7'));
    key(&mut app, KeyCode::F(4));
    type_text(&mut app, "1000");
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.mode(), ViewMode::Code);
    let rows = screen(&mut app, 80, 25);
    assert!(
        row(&rows, 0x1000).contains("rjmp       .000001004 ; word 0x802"),
        "{rows}"
    );
    follow(&mut app, 0x1000, (80, 25));
    assert_eq!(app.editor.cursor().get(), 4);
    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.editor.cursor().get(), 0);
}

#[test]
fn indirect_jumps_and_bytes_that_are_no_instruction_offer_no_key() {
    // ijmp, ret, erased Flash and the reserved word 0001.
    let image = [0x09, 0x94, 0x08, 0x95, 0xff, 0xff, 0x01, 0x00];
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&image);
        choose_avr(&mut app);
        let rows = screen(&mut app, width, height);
        for (address, text) in [(0, "ijmp"), (2, "ret")] {
            assert!(row(&rows, address).contains(text), "{rows}");
        }
        for address in [4, 6] {
            let line = row(&rows, address);
            assert!(line.contains("#UD") && line.contains("reserved"), "{line}");
        }
        assert!(row(&rows, 4).contains("FFFF"), "{rows}");
        for address in [0, 2, 4, 6] {
            assert!(!row(&rows, address).contains("--"), "{rows}");
            goto(&mut app, address);
            assert!(app.editor.dispatch(Command::FollowBranch(1)).is_err());
            assert_eq!(app.editor.cursor().get(), address);
        }
        // '/' starts the rows at the odd address of the cursor.
        goto(&mut app, 1);
        key(&mut app, KeyCode::Char('/'));
        let rows = screen(&mut app, width, height);
        assert!(row(&rows, 1).contains("#UNK"), "{rows}");
    }
}

#[test]
fn the_ctrl_a_window_selects_the_profile() {
    // call 8000h, which the ATmega328P does not have.
    let mut app = ui(&[0x0e, 0x94, 0x00, 0x40]);
    choose_avr(&mut app);
    let rows = screen(&mut app, 100, 35);
    assert!(
        rows.contains("the target is beyond the 32 KiB flash"),
        "{rows}"
    );
    let full = app.editor.contributed_architectures()[0].profiles[1].name;
    app.dispatch(Command::SetCpuProfile(Some(CpuProfile::Contributed(full))));
    let rows = screen(&mut app, 100, 35);
    assert!(rows.contains("call        0x8000 ; word 0x4000"), "{rows}");
}

#[test]
fn without_the_plugin_the_file_is_ordinary_bytes() {
    let image = avr_images::firmware();
    let mut app = super::ui(&image);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    let plain = screen(&mut app, 80, 25);
    assert!(!plain.contains(" AVR "), "{plain}");
    assert!(plain.contains("0C 94 34 00"), "{plain}");
    control(&mut app, KeyCode::Char('a'));
    assert!(!screen(&mut app, 80, 25).contains("avr.avr"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(3));
    type_text(&mut app, "ff");
    assert_eq!(bytes(&mut app)[0], 0xff);
    let mut app = ui(&image);
    control(&mut app, KeyCode::Char('a'));
    assert!(screen(&mut app, 80, 25).contains("avr.avr"));
}

#[test]
fn a_reviewed_instruction_is_one_edit_that_is_saved_and_read_back() {
    let original = avr_images::acceptance();
    let mut expected = original.clone();
    expected[4] = 0x0b;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("fw.bin");
    std::fs::write(&path, &original).unwrap();
    let editor = Editor::new(Document::new(FileSource::open(&path).unwrap()), false);
    let mut app = install(Ui::new(editor, "fw.bin".into()));
    choose_avr(&mut app);
    goto(&mut app, 4);

    // The field has the text of the row, with F2 and with Enter.
    assembler(&mut app);
    for (width, height) in [(80, 25), (100, 35)] {
        assert!(screen(&mut app, width, height).contains("ldi r16,0x2a░"));
    }
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    key(&mut app, KeyCode::Enter);
    assert!(screen(&mut app, 80, 25).contains("ldi r16,0x2a░"));
    // The unchanged text keeps the stored bytes and opens the next row.
    key(&mut app, KeyCode::Enter);
    assert_eq!(bytes(&mut app), original);
    assert_eq!(app.editor.cursor().get(), 6);
    assert!(screen(&mut app, 80, 25).contains("ret░"));
    key(&mut app, KeyCode::Esc);

    goto(&mut app, 4);
    key(&mut app, KeyCode::F(2));
    source(&mut app, "ldi r16,2b");
    control(&mut app, KeyCode::Char('p'));
    for (width, height) in [(80, 25), (100, 35)] {
        let preview = screen(&mut app, width, height);
        for text in ["2 byte(s)", "Before  0A E2", "After   0B E2"] {
            assert!(preview.contains(text), "{text}: {preview}");
        }
    }
    assert_eq!(bytes(&mut app), original);
    key(&mut app, KeyCode::Enter);
    assert_eq!(bytes(&mut app), expected);
    // The assembler of the next instruction is open.
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    control(&mut app, KeyCode::Char('z'));
    assert_eq!(bytes(&mut app), original);
    assert!(!app.editor.document().is_dirty());
    control(&mut app, KeyCode::Char('y'));
    assert_eq!(bytes(&mut app), expected);
    assert_eq!(std::fs::read(&path).unwrap(), original);

    assert_eq!(super::key(&mut app, KeyCode::F(9)), UiAction::Save);
    hiewbie::file::save_document(app.editor.document_mut()).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), expected);
    let editor = Editor::new(Document::new(FileSource::open(&path).unwrap()), true);
    let mut app = install(Ui::new(editor, "fw.bin".into()));
    choose_avr(&mut app);
    assert_eq!(bytes(&mut app), expected);
    let rows = screen(&mut app, 80, 25);
    assert!(row(&rows, 4).contains("ldi         r16,0x2b"), "{rows}");
}

/// The plugin recognizes the image by its first two bytes, which the edit of
/// the reset vector changes.
#[test]
fn a_changed_reset_vector_keeps_the_avr_map_and_decoder() {
    let mut expected = avr_images::firmware();
    // `rjmp 68` and a `nop` over the rest of the `jmp`.
    expected[..4].copy_from_slice(&[0x33, 0xc0, 0, 0]);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("fw.bin");
    std::fs::write(&path, avr_images::firmware()).unwrap();
    let editor = Editor::new(Document::new(FileSource::open(&path).unwrap()), false);
    let mut app = install(Ui::new(editor, "fw.bin".into()));
    key(&mut app, KeyCode::Enter);
    assembler(&mut app);
    source(&mut app, "rjmp 68");
    key(&mut app, KeyCode::Enter);
    source(&mut app, "nop");
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Esc);
    assert_eq!(bytes(&mut app), expected);

    assert_eq!(super::key(&mut app, KeyCode::F(9)), UiAction::Save);
    let saved = hiewbie::file::save_document(app.editor.document_mut()).unwrap();
    app.finish_save(Ok(hiewbie::file::SaveCommit::Replacement(saved)));
    assert_eq!(std::fs::read(&path).unwrap(), expected);
    let rows = screen(&mut app, 80, 25);
    assert!(rows.contains(" AVR "), "{rows}");
    assert!(
        row(&rows, 0).contains("rjmp       .000000068 ; word 0x34"),
        "{rows}"
    );
    assert!(row(&rows, 2).contains("nop"), "{rows}");

    // F8 still opens the vector table, with the new instruction.
    key(&mut app, KeyCode::F(8));
    let rows = screen(&mut app, 80, 25);
    assert!(
        rows.contains("RESET") && rows.contains("rjmp 0x68"),
        "{rows}"
    );
}

#[test]
fn a_longer_instruction_overwrites_the_next_one_only_after_a_question() {
    let original = avr_images::acceptance();
    let mut widened = original.clone();
    widened[4..].copy_from_slice(&[0x0c, 0x94, 0, 0]);
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&original);
        choose_avr(&mut app);
        goto(&mut app, 4);
        assembler(&mut app);
        source(&mut app, "jmp 0x0");

        control(&mut app, KeyCode::Char('p'));
        let preview = screen(&mut app, width, height);
        for text in ["4 byte(s)", "Before  0A E2 08 95", "After   0C 94 00 00"] {
            assert!(preview.contains(text), "{text}: {preview}");
        }
        key(&mut app, KeyCode::Esc);
        assert_unchanged_bytes(&mut app, &original);

        key(&mut app, KeyCode::Enter);
        let question = screen(&mut app, width, height);
        assert!(
            question.contains("Overwrite the next 2 bytes ?"),
            "{question}"
        );
        assert_unchanged_bytes(&mut app, &original);
        // N returns to the text, and no edit is in the history.
        key(&mut app, KeyCode::Char('n'));
        assert!(screen(&mut app, width, height).contains("jmp 0x0"));
        assert!(app.has_input_caret());
        assert_unchanged_bytes(&mut app, &original);

        key(&mut app, KeyCode::Enter);
        key(&mut app, KeyCode::Char('y'));
        assert_eq!(bytes(&mut app), widened);
        // Both instructions are one step.
        key(&mut app, KeyCode::Esc);
        control(&mut app, KeyCode::Char('z'));
        assert_eq!(bytes(&mut app), original);
        assert!(!app.editor.document().is_dirty());
    }
}

fn assert_unchanged_bytes<S: ByteSource>(app: &mut Ui<S>, original: &[u8]) {
    assert_eq!(bytes(app), original);
    assert!(!app.editor.document().is_dirty());
}

#[test]
fn a_refused_instruction_and_a_cancel_change_nothing() {
    let mut app = ui(&avr_images::acceptance());
    choose_avr(&mut app);
    goto(&mut app, 4);
    assembler(&mut app);
    // One accepted edit first, so that the history has a step to keep.
    let mut original = avr_images::acceptance();
    original[4] = 0x0b;
    source(&mut app, "ldi r16,2b");
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Esc);
    assert_eq!(bytes(&mut app), original);
    goto(&mut app, 4);
    key(&mut app, KeyCode::F(2));
    for (text, reason) in [
        ("ldi r15,0x1", "ldi needs a register from r16 to r31"),
        ("ldi r32,0x1", "Unknown register: r32"),
        ("ldi r16,0x100", "Value must be from -0x80 to 0xff"),
        ("breq 0x100", "Branch target is out of range"),
        ("rjmp 0x2000", "Jump target is out of range"),
        ("jmp 0x3", "Target is odd"),
        ("elpm", "elpm is not in ATmega328P"),
        ("mov r1", "mov takes 2 operands"),
        ("foo r1", "Illegal instruction: foo"),
    ] {
        source(&mut app, text);
        for (width, height) in [(80, 25), (100, 35)] {
            key(&mut app, KeyCode::Enter);
            let error = screen(&mut app, width, height);
            assert!(error.contains(reason), "{text}: {error}");
            assert_eq!(bytes(&mut app), original);
            key(&mut app, KeyCode::Esc);
            assert!(app.has_input_caret(), "{text}");
        }
        control(&mut app, KeyCode::Char('p'));
        assert!(screen(&mut app, 80, 25).contains(reason), "{text}");
        key(&mut app, KeyCode::Esc);
        assert_eq!(bytes(&mut app), original);
    }
    // Esc from the preview goes to the text, and from there to the code.
    source(&mut app, "ldi r16,2c");
    control(&mut app, KeyCode::Char('p'));
    key(&mut app, KeyCode::Esc);
    assert!(app.has_input_caret());
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    assert_eq!(bytes(&mut app), original);
    assert_eq!(app.editor.cursor().get(), 4);
    // The history has the one accepted edit and nothing else.
    control(&mut app, KeyCode::Char('z'));
    assert_unchanged_bytes(&mut app, &avr_images::acceptance());
    control(&mut app, KeyCode::Char('y'));
    assert_eq!(bytes(&mut app), original);
}

#[test]
fn a_file_that_ends_inside_the_instruction_refuses_it() {
    let original = avr_images::truncated();
    let mut app = ui(&original);
    choose_avr(&mut app);
    for (width, height) in [(80, 25), (100, 35)] {
        let rows = screen(&mut app, width, height);
        assert!(row(&rows, 0).contains("#TRUNC"), "{rows}");
    }
    assembler(&mut app);
    // A truncated row has no text to start from.
    let field = screen(&mut app, 80, 25);
    assert!(!field.contains("jmp"), "{field}");
    source(&mut app, "jmp 0x0");
    key(&mut app, KeyCode::Enter);
    let error = screen(&mut app, 80, 25);
    assert!(error.contains("The file ends after 2"), "{error}");
    assert_unchanged_bytes(&mut app, &original);
    key(&mut app, KeyCode::Esc);
    source(&mut app, "nop");
    key(&mut app, KeyCode::Enter);
    assert_eq!(bytes(&mut app), [0, 0]);
}

#[test]
fn alt_f2_writes_nop_over_the_instruction() {
    let original = avr_images::acceptance();
    let mut app = ui(&original);
    choose_avr(&mut app);
    goto(&mut app, 4);
    key(&mut app, KeyCode::F(3));
    app.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT));
    assert_eq!(bytes(&mut app), [0x01, 0xc0, 0, 0, 0, 0, 0x08, 0x95]);
    control(&mut app, KeyCode::Char('z'));
    assert_eq!(bytes(&mut app), original);
}

#[test]
fn a_read_only_document_opens_no_assembler() {
    let original = avr_images::acceptance();
    let editor = Editor::new(Document::new(MemorySource::new(original.clone())), true);
    let mut app = install(Ui::new(editor, "fw.bin".into()));
    choose_avr(&mut app);
    goto(&mut app, 4);
    key(&mut app, KeyCode::F(3));
    assert!(screen(&mut app, 80, 25).contains("the document is open read-only"));
    assert!(!app.editor.is_editing());
    key(&mut app, KeyCode::F(2));
    key(&mut app, KeyCode::Enter);
    assert!(!matches!(app.dialog, Some(Dialog::Assembly(_))));
    app.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT));
    assert_unchanged_bytes(&mut app, &original);
}

/// In Edit the rows of an ELF file show file offsets, so a plain destination
/// in the field is one. `.` marks a Flash address.
#[test]
fn a_plain_destination_in_an_elf_file_is_a_file_offset_of_the_rows() {
    let code = avr_images::ELF_OFFSET;
    let at = code as usize;
    let mut app = ui(&avr_images::elf());
    app.dispatch(Command::SetMode(ViewMode::Code));
    goto(&mut app, code);
    assembler(&mut app);
    let field = screen(&mut app, 80, 25);
    assert!(field.contains("rjmp 0x104"), "{field}");
    // The unchanged text keeps the bytes.
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Esc);
    assert_eq!(bytes(&mut app), avr_images::elf());

    for (text, expected) in [("rjmp 106", [0x02, 0xc0]), ("rjmp .4", [0x01, 0xc0])] {
        goto(&mut app, code);
        key(&mut app, KeyCode::F(2));
        source(&mut app, text);
        key(&mut app, KeyCode::Enter);
        key(&mut app, KeyCode::Esc);
        assert_eq!(bytes(&mut app)[at..at + 2], expected, "{text}");
    }
    let rows = screen(&mut app, 80, 25);
    assert!(
        row(&rows, code).contains("rjmp        000000104 ; word 0x2"),
        "{rows}"
    );

    // A `jmp` holds the Flash address itself, not the file offset.
    goto(&mut app, code);
    key(&mut app, KeyCode::F(2));
    source(&mut app, "jmp 106");
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Char('y'));
    assert_eq!(bytes(&mut app)[at..at + 4], [0x0c, 0x94, 0x03, 0x00]);
}

/// The plugin does not know the relocations of an object file, so a typed
/// destination over one would be lost after linking.
#[test]
fn a_destination_over_a_relocation_of_an_object_file_is_refused() {
    let object = objects::Object {
        machine: 83,
        wide: false,
        big: false,
        flags: 5,
    };
    let image = objects::elf_object(
        object,
        &[objects::Section {
            name: ".text",
            code: &[0x00, 0xc0, 0x00, 0xc0, 0x00, 0x00],
            relocated: &[0],
        }],
    );
    let start = objects::FIRST_SECTION;
    let mut app = ui(&image);
    choose_avr(&mut app);
    goto(&mut app, start);
    assembler(&mut app);
    // The unchanged text keeps the bytes.
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Esc);
    assert_eq!(bytes(&mut app), image);

    goto(&mut app, start);
    for text in ["rjmp 44", "rjmp .44"] {
        key(&mut app, KeyCode::F(2));
        source(&mut app, text);
        key(&mut app, KeyCode::Enter);
        let refused = screen(&mut app, 100, 35);
        assert!(
            refused.contains("A relocation of the object file"),
            "{text}: {refused}"
        );
        key(&mut app, KeyCode::Esc);
        key(&mut app, KeyCode::Esc);
        assert_eq!(bytes(&mut app), image, "{text}");
    }
    // Another instruction does not lose an address.
    key(&mut app, KeyCode::F(2));
    source(&mut app, "ret");
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Esc);
    let mut returned = image.clone();
    returned[start as usize..start as usize + 2].copy_from_slice(&[0x08, 0x95]);
    assert_eq!(bytes(&mut app), returned);

    // The next jump has no relocation.
    goto(&mut app, start + 2);
    key(&mut app, KeyCode::F(2));
    source(&mut app, "rjmp 40");
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Esc);
    let mut expected = returned;
    let at = start as usize + 2;
    expected[at..at + 2].copy_from_slice(&[0xfe, 0xcf]);
    assert_eq!(bytes(&mut app), expected);
}

/// With a raw base the rows show file offsets in Edit, as for x86.
#[test]
fn a_plain_destination_of_a_raw_image_with_a_base_is_a_file_offset() {
    let mut app = ui(&avr_images::acceptance());
    app.dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)));
    choose_avr(&mut app);
    goto(&mut app, 0);
    assembler(&mut app);
    let field = screen(&mut app, 80, 25);
    assert!(field.contains("rjmp 0x4"), "{field}");
    source(&mut app, "rjmp 6");
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Esc);
    assert_eq!(bytes(&mut app)[..2], [0x02, 0xc0]);
}

/// A target without bytes in the file keeps its `VA` in the field, so that
/// the field does not turn it into a file offset.
#[test]
fn a_target_outside_the_file_keeps_its_mark_in_the_field() {
    // `jmp 0` at offset 2 of an image with the base 7E00h.
    let image = [0x00, 0x00, 0x0c, 0x94, 0x00, 0x00, 0x08, 0x95];
    let mut app = ui(&image);
    app.dispatch(Command::SetRawBase(VirtualAddress::new(0x7e00)));
    choose_avr(&mut app);
    goto(&mut app, 2);
    assembler(&mut app);
    let field = screen(&mut app, 80, 25);
    assert!(field.contains("jmp VA 0x0"), "{field}");
    source(&mut app, "jmp VA 0");
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Esc);
    assert_eq!(bytes(&mut app), image);
}
