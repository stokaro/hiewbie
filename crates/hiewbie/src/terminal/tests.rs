use std::cell::Cell;
use std::io;
use std::rc::Rc;
use std::time::Instant;

use hiewbie_core::formats::{Endian, FileRange};
use hiewbie_core::instructions::DecodeMode;
use hiewbie_core::{Document, MemorySource, SearchDirection, SearchRequest};
use ratatui::backend::TestBackend;
use ratatui::style::Color;

use super::search::{SEARCH_STEP_BYTES, SearchField};
use super::*;

#[path = "../../../../tests/fixtures/aarch64_images.rs"]
mod aarch64_images;
#[path = "../../../../tests/fixtures/macho_names.rs"]
mod macho_names;
#[path = "../../../../tests/fixtures/macho_objects.rs"]
mod macho_objects;
#[path = "../../../../tests/fixtures/macho_signature.rs"]
mod macho_signature;
#[path = "../../../../tests/fixtures/pe_navigation.rs"]
mod pe_navigation;

#[path = "address_presentation_tests.rs"]
mod address_presentation;
#[path = "alert_sound_tests.rs"]
mod alert_sound;
#[path = "annotation_view_tests.rs"]
mod annotation_views;
#[path = "arm_version_tests.rs"]
mod arm_version_tests;
#[path = "binary_table_tests.rs"]
mod binary_tables;
#[path = "branch_form_tests.rs"]
mod branch_form;
#[path = "code_columns_tests.rs"]
mod code_columns;
#[path = "code_names_tests.rs"]
mod code_names;
#[path = "coff_object_tests.rs"]
mod coff_object_tests;
#[path = "cut_row_tests.rs"]
mod cut_row;
#[path = "decode_navigation_tests.rs"]
mod decode_navigation;
#[path = "../../../../tests/fixtures/descriptor_images.rs"]
#[allow(dead_code)]
pub(super) mod descriptor_images;
#[path = "elf_header_tests.rs"]
mod elf_header;
#[path = "elf_inspection_tests.rs"]
mod elf_inspection;
#[path = "entry_descriptor_tests.rs"]
mod entry_descriptor;
#[path = "file_text_tests.rs"]
mod file_text;
#[path = "function_key_availability_tests.rs"]
mod function_key_availability;
#[path = "goto_alert_tests.rs"]
mod goto_alert;
#[path = "header_reference_tests.rs"]
mod header_reference;
#[path = "header_table_tests.rs"]
mod header_table;
#[path = "later_settings_tests.rs"]
mod later_settings;
#[path = "linear_inspection_tests.rs"]
mod linear_inspection;
#[path = "listing_mode_tests.rs"]
mod listing_mode;
#[path = "live_tests.rs"]
mod live_tests;
#[path = "logical_section_tests.rs"]
mod logical_sections;
#[path = "macho_header_tests.rs"]
mod macho_header;
#[path = "macho_inspection_tests.rs"]
mod macho_inspection;
#[path = "mz_inspection_tests.rs"]
mod mz_inspection;
#[path = "named_reference_tests.rs"]
mod named_references;
#[path = "names_file_tests.rs"]
mod names_file;
#[path = "names_list_tests.rs"]
mod names_list;
#[path = "names_worker_tests.rs"]
mod names_worker;
#[path = "ne_inspection_tests.rs"]
mod ne_inspection;
#[path = "netware_inspection_tests.rs"]
mod netware_inspection;
#[path = "open_alert_tests.rs"]
mod open_alerts;
#[path = "operand_offsets_tests.rs"]
mod operand_offsets;
#[path = "pe_directories_tests.rs"]
mod pe_directories_ui;
#[path = "pe_edit_tests.rs"]
mod pe_edit_ui;
#[path = "pe_exceptions_tests.rs"]
mod pe_exceptions_ui;
#[path = "../../../../tests/fixtures/pe_header_edits.rs"]
mod pe_header_edits;
#[path = "pe_inspection_tests.rs"]
mod pe_inspection;
#[path = "pe_lists_tests.rs"]
mod pe_lists_ui;
#[path = "pe_loader_tests.rs"]
mod pe_loader;
#[path = "../../../../tests/fixtures/pe_loader.rs"]
mod pe_loader_fixture;
#[path = "pe_raw_imports_tests.rs"]
mod pe_raw_imports_ui;
#[path = "pointer_names_tests.rs"]
mod pointer_names;
#[path = "print_tests.rs"]
mod print;
#[path = "search_scope_tests.rs"]
mod search_scope;
#[path = "structure_tests.rs"]
mod structures;
#[path = "symbol_tests.rs"]
mod symbols;
#[path = "te_header_tests.rs"]
mod te_header;
#[path = "tolerant_header_tests.rs"]
mod tolerant_header;
#[path = "wide_layout_tests.rs"]
mod wide_layout;
#[path = "window_form_tests.rs"]
mod window_form;

#[path = "../../../../tests/fixtures/macho_dyld.rs"]
mod dyld;

#[path = "../../../../tests/fixtures/avr_images.rs"]
mod avr_images;
#[path = "../../../../tests/fixtures/coff_objects.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod coff_objects;
#[path = "../../../../tests/fixtures/esp_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod esp_images;
#[path = "../../../../tests/fixtures/gameboy_images.rs"]
mod gameboy_images;
#[path = "../../../../tests/fixtures/gba_images.rs"]
mod gba_images;
#[path = "../../../../tests/fixtures/isa_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod isa_images;
#[path = "../../../../tests/fixtures/nes_images.rs"]
#[allow(dead_code)]
mod nes_images;
#[path = "../../../../tests/fixtures/object_images.rs"]
mod objects;
#[path = "../../../../tests/fixtures/toy_machine_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod toy_machine_images;

#[path = "edit_boundary_tests.rs"]
mod edit_boundaries;
#[path = "macros_tests.rs"]
mod macros_tests;

/// The macro list keeps a pending Hex digit, the transaction and the drafts.
#[test]
fn macro_management_preserves_pending_bytes_and_input() {
    let mut ui = ui(b"ABCD");
    ui.macros.load(
        0,
        hiewbie_core::CommandScript::decode(
            br#"{"schema_version":1,"commands":[{"id":"edit.begin"},{"id":"edit.write-byte","arguments":{"byte":"255"}}]}"#,
        )
        .unwrap(),
        "Original".into(),
    );
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "FEA");
    let generation = ui.editor.document().generation();
    let cursor = ui.editor.cursor();

    key(&mut ui, KeyCode::F(1));
    type_text(&mut ui, "-");
    let list = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[Macro list]"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), list);
    key(&mut ui, KeyCode::F(5));
    ui.paste("bad\nname");
    assert!(screen(&mut ui, 80, 25).contains("Paste contains control characters"));
    key(&mut ui, KeyCode::Esc);
    type_text(&mut ui, "Discarded");
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("Original"));

    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "Accepted");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "Draft");
    key(&mut ui, KeyCode::Left);
    assert!(ui.has_input_caret());
    let draft = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[StringEdit]"));
    assert!(!ui.has_input_caret());
    ui.paste("ignored");
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), draft);
    assert!(ui.has_input_caret());
    key(&mut ui, KeyCode::PageDown);
    assert!(screen(&mut ui, 80, 25).contains("History"));
    assert!(!ui.has_input_caret());
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), draft);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.macros.get(0).name, "Accepted");
    assert_eq!(
        ui.macros.get(0).script.as_ref().unwrap().name(),
        Some("Accepted")
    );
    key(&mut ui, KeyCode::Esc);
    assert!(ui.macro_replay.is_none());
    assert!(ui.dialog.is_none());
    assert!(ui.editor.is_editing());
    assert_eq!(ui.pending_nibble, Some(10));
    assert_eq!(ui.editor.cursor(), cursor);
    assert_eq!(ui.editor.document().generation(), generation);
    assert_eq!(bytes(&mut ui), b"\xfeBCD");
}
#[path = "avr_tests.rs"]
mod avr_tests;
#[path = "esp_tests.rs"]
mod esp_tests;
#[path = "function_key_footer_tests.rs"]
mod function_key_footers;
#[path = "gameboy_tests.rs"]
mod gameboy_tests;
#[path = "gba_tests.rs"]
mod gba_tests;
#[path = "nes_tests.rs"]
mod nes_tests;

#[cfg(unix)]
#[test]
fn portable_console_key_delivers_keyhelp_control_backspace() {
    let key = hiewbie_hem::wire::KeyRecord {
        pressed: true,
        repeat: 1,
        virtual_key: 0x08,
        scan_code: 0x0e,
        unit: 0x7f,
        control: 0x08,
    };
    assert_eq!(
        portable_console_key(key),
        Some(KeyEvent::new(KeyCode::Backspace, KeyModifiers::CONTROL))
    );
    let mut editor = ui(&[0, 1, 2]);
    assert!(matches!(
        editor.key(portable_console_key(key).unwrap()),
        UiAction::NavigateFile(FileNavigation::History)
    ));
    assert_eq!(
        portable_console_key(hiewbie_hem::wire::KeyRecord {
            virtual_key: 0,
            unit: 0x80,
            ..key
        }),
        None
    );
}

/// The `Info` window of the selected row in a symbol list (HDR-28).
fn row_info(ui: &mut Ui<MemorySource>) -> String {
    key(ui, KeyCode::Char('i'));
    let info = screen(ui, 100, 35);
    key(ui, KeyCode::Esc);
    info
}

fn screen_cells<S: ByteSource>(
    app: &mut Ui<S>,
    width: u16,
    height: u16,
) -> ratatui::buffer::Buffer {
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    term.draw(|frame| app.render(frame)).unwrap();
    term.backend().buffer().clone()
}

/// Whether a drawn frame shows the terminal caret.
fn caret_visible(app: &mut Ui<MemorySource>, width: u16, height: u16) -> bool {
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    term.draw(|frame| app.render(frame)).unwrap();
    term.backend().cursor_visible()
}

fn ui(bytes: &[u8]) -> Ui<MemorySource> {
    Ui::new(
        Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false),
        "fixture.bin".into(),
    )
}

#[test]
fn native_filename_labels_preserve_undecodable_units_and_escape_controls() {
    #[cfg(unix)]
    let (name, expected) = {
        use std::os::unix::ffi::OsStringExt;
        (
            OsString::from_vec(b"bad-\xfe\xff-\x1b.bin".to_vec()),
            r"bad-\xFE\xFF-\x1B.bin",
        )
    };
    #[cfg(windows)]
    let (name, expected) = {
        use std::os::windows::ffi::OsStringExt;
        (
            OsString::from_wide(&['x' as u16, 0xD800, '\u{001b}' as u16, 'z' as u16]),
            r"x\u{D800}\x1Bz",
        )
    };
    let path = Path::new("folder").join(&name);
    let document = Document::new(MemorySource::new(b"text".to_vec()));
    let ui = Ui::new(Editor::new(document, false), path.into_os_string());
    assert_eq!(ui.short_label, expected);
    assert!(ui.label.ends_with(expected));
    assert!(!ui.label.contains('\u{001b}'));
    #[cfg(unix)]
    assert_eq!(
        escaped_native_name(OsStr::new(r"literal-\xFE")),
        r"literal-\\xFE"
    );
}

fn key<S: ByteSource>(ui: &mut Ui<S>, code: KeyCode) -> UiAction {
    ui.key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn control<S: ByteSource>(ui: &mut Ui<S>, code: KeyCode) -> UiAction {
    ui.key(KeyEvent::new(code, KeyModifiers::CONTROL))
}

fn alt<S: ByteSource>(ui: &mut Ui<S>, code: KeyCode) -> UiAction {
    ui.key(KeyEvent::new(code, KeyModifiers::ALT))
}

fn type_text<S: ByteSource>(ui: &mut Ui<S>, text: &str) {
    for character in text.chars() {
        key(ui, KeyCode::Char(character));
    }
}

fn assert_symbol_mask_prompt(original: &[u8], list_slot: u8, filter_slot: u8, help_row: usize) {
    let mut app = ui(original);
    let cursor = app.editor.cursor();
    let history = app.editor.navigation_order();
    let generation = app.editor.document().generation();
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(list_slot));
    key(&mut app, KeyCode::F(filter_slot));
    let field = screen(&mut app, 100, 25);
    assert!(field.lines().last().unwrap().contains("1Help"), "{field}");
    key(&mut app, KeyCode::Esc);

    key(&mut app, KeyCode::F(1));
    for _ in 0..help_row {
        key(&mut app, KeyCode::Down);
    }
    key(&mut app, KeyCode::Char(' '));
    assert_eq!(screen(&mut app, 100, 25), field);

    app.paste("?*");
    key(&mut app, KeyCode::Enter);
    let applied = screen(&mut app, 100, 25);
    key(&mut app, KeyCode::F(filter_slot));
    let paste_key = KeyEvent::new(KeyCode::Insert, KeyModifiers::SHIFT);
    assert!(app.clipboard_key(paste_key, |limit| {
        assert_eq!(limit, 160);
        Ok("Ab*".to_owned())
    }));
    key(&mut app, KeyCode::Left);

    let mut terminal = Terminal::new(TestBackend::new(100, 25)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let draft = terminal.backend().buffer().clone();
    let caret = terminal.get_cursor_position().unwrap();
    assert!(app.has_input_caret());

    key(&mut app, KeyCode::F(1));
    assert!(screen(&mut app, 100, 25).contains("[Symbol mask]"));
    assert!(!app.has_input_caret());
    assert!(!app.clipboard_key(paste_key, |_| panic!("Help must not read the clipboard")));
    app.paste("\r\x1b[20~");
    key(&mut app, KeyCode::Esc);

    key(&mut app, KeyCode::PageDown);
    assert!(screen(&mut app, 100, 25).contains("History"));
    assert!(!app.has_input_caret());
    assert!(!app.clipboard_key(paste_key, |_| panic!("History must not read the clipboard")));
    app.paste("BAD");
    key(&mut app, KeyCode::Esc);
    terminal.draw(|frame| app.render(frame)).unwrap();
    assert_eq!(terminal.backend().buffer(), &draft);
    assert_eq!(terminal.get_cursor_position().unwrap(), caret);

    for (paste, error) in [
        ("\r\x1b[20~".into(), "control"),
        ("?".repeat(41), "exceeds"),
        ("é".repeat(41), "exceeds"),
        ("a\u{200b}".into(), "invisible"),
    ] {
        app.paste(&paste);
        assert!(screen(&mut app, 100, 25).contains(error));
        key(&mut app, KeyCode::Right);
        key(&mut app, KeyCode::Left);
        terminal.draw(|frame| app.render(frame)).unwrap();
        assert_eq!(terminal.backend().buffer(), &draft);
        assert_eq!(terminal.get_cursor_position().unwrap(), caret);
    }
    key(&mut app, KeyCode::PageDown);
    key(&mut app, KeyCode::Enter);
    terminal.draw(|frame| app.render(frame)).unwrap();
    let recalled = terminal.get_cursor_position().unwrap();
    let cells = terminal.backend().buffer();
    assert_eq!(cells[(recalled.x - 2, recalled.y)].symbol(), "?");
    assert_eq!(cells[(recalled.x - 1, recalled.y)].symbol(), "*");
    assert!(app.has_input_caret());
    key(&mut app, KeyCode::Esc);
    assert_eq!(screen(&mut app, 100, 25), applied);
    assert_eq!(app.editor.cursor(), cursor);
    assert_eq!(app.editor.navigation_order(), history);
    assert_eq!(app.editor.document().generation(), generation);
    assert_eq!(bytes(&mut app), original);
}

const HEM_BAR_LABEL: &str = if cfg!(target_os = "macos") {
    "C-n Hem"
} else {
    "11Hem"
};

#[test]
fn text_replaces_and_inserts_utf8_characters_atomically() {
    let mut ui = ui("éX".as_bytes());
    ui.dispatch(Command::SetMode(ViewMode::Text));
    control(&mut ui, KeyCode::Char('e'));
    assert!(ui.editor.is_editing());
    key(&mut ui, KeyCode::Char('中'));
    assert_eq!(bytes(&mut ui), "中X".as_bytes());
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    assert!(ui.editor.document().is_dirty());
    assert_eq!(ui.editor.document().generation(), 1);

    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), "éX".as_bytes());
    assert!(!ui.editor.document().is_dirty());
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(bytes(&mut ui), "中X".as_bytes());

    ui.dispatch(Command::Goto(FileOffset::new(1)));
    let generation = ui.editor.document().generation();
    key(&mut ui, KeyCode::Char('!'));
    assert_eq!(ui.editor.document().generation(), generation);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert_eq!(bytes(&mut ui), "中X".as_bytes());

    ui.dispatch(Command::Goto(FileOffset::new(3)));
    key(&mut ui, KeyCode::Insert);
    key(&mut ui, KeyCode::Char('🦀'));
    assert_eq!(bytes(&mut ui), "中🦀X".as_bytes());
    assert_eq!(ui.editor.cursor(), FileOffset::new(7));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), "éX".as_bytes());
    assert!(!ui.editor.document().is_dirty());
    assert!(!ui.editor.is_inserting());
}

#[test]
fn text_insert_fallback_uses_the_same_edit_transaction_as_insert() {
    let source = "éX".as_bytes();
    let mut direct = ui(source);
    let mut fallback = ui(source);
    for app in [&mut direct, &mut fallback] {
        app.dispatch(Command::SetMode(ViewMode::Text));
        control(app, KeyCode::Char('e'));
        key(app, KeyCode::Char('中'));
        assert_eq!(app.editor.cursor(), FileOffset::new(3));
    }

    key(&mut direct, KeyCode::Insert);
    control(&mut fallback, KeyCode::Char('b'));
    for app in [&mut direct, &mut fallback] {
        assert!(app.editor.is_inserting());
        assert_eq!(bytes(app), "中X".as_bytes());
        assert_eq!(app.editor.document().generation(), 1);
        assert!(screen(app, 80, 25).contains("TEXT INSERT"));
        key(app, KeyCode::Char('🦀'));
        assert_eq!(app.editor.cursor(), FileOffset::new(7));
        assert_eq!(bytes(app), "中🦀X".as_bytes());
        assert_eq!(app.editor.document().generation(), 2);
    }

    key(&mut direct, KeyCode::Insert);
    control(&mut fallback, KeyCode::Char('b'));
    for app in [&mut direct, &mut fallback] {
        assert!(!app.editor.is_inserting());
        assert_eq!(app.editor.cursor(), FileOffset::new(7));
        assert_eq!(app.editor.document().generation(), 2);
        key(app, KeyCode::Esc);
        assert_eq!(bytes(app), source);
        assert!(!app.editor.document().is_dirty());
    }
}

#[test]
fn text_keeps_the_last_scalar_addressable_and_appends_to_an_empty_file() {
    let mut overwrite = ui("é".as_bytes());
    overwrite.dispatch(Command::SetMode(ViewMode::Text));
    control(&mut overwrite, KeyCode::Char('e'));
    key(&mut overwrite, KeyCode::Char('🦀'));
    assert_eq!(bytes(&mut overwrite), "🦀".as_bytes());
    assert_eq!(overwrite.editor.cursor(), FileOffset::new(0));
    key(&mut overwrite, KeyCode::Char('中'));
    assert_eq!(bytes(&mut overwrite), "中".as_bytes());
    assert_eq!(overwrite.editor.cursor(), FileOffset::new(0));

    let mut insert = ui(b"");
    insert.dispatch(Command::SetMode(ViewMode::Text));
    control(&mut insert, KeyCode::Char('e'));
    key(&mut insert, KeyCode::Char('é'));
    assert!(!insert.editor.document().is_dirty());
    key(&mut insert, KeyCode::Insert);
    key(&mut insert, KeyCode::Char('é'));
    assert_eq!(insert.editor.cursor(), FileOffset::new(2));
    key(&mut insert, KeyCode::Char('🦀'));
    assert_eq!(insert.editor.cursor(), FileOffset::new(6));
    assert_eq!(bytes(&mut insert), "é🦀".as_bytes());
    key(&mut insert, KeyCode::Esc);
    assert!(!insert.editor.document().is_dirty());
    assert_eq!(bytes(&mut insert), b"");
}

fn bytes<S: ByteSource>(ui: &mut Ui<S>) -> Vec<u8> {
    let mut output = vec![0; ui.editor.document().len() as usize];
    for (index, chunk) in output.chunks_mut(hiewbie_core::MAX_READ_BYTES).enumerate() {
        let at = FileOffset::new((index * hiewbie_core::MAX_READ_BYTES) as u64);
        assert_eq!(
            ui.editor.document_mut().read_at(at, chunk).unwrap(),
            chunk.len()
        );
    }
    output
}

/// The document still holds `original`, and no edit is pending.
fn assert_unchanged<S: ByteSource>(ui: &mut Ui<S>, original: &[u8]) {
    assert_eq!(bytes(ui), original);
    assert!(!ui.editor.document().is_dirty());
    assert!(!ui.editor.is_editing());
}

fn screen<S: ByteSource>(ui: &mut Ui<S>, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .chunks(usize::from(width).max(1))
        .map(|cells| {
            cells
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn metadata_choice_keeps_the_draft_until_a_fresh_explicit_decision() {
    use hiewbie::file::UnverifiedMetadata::{FreeBsdSystemAttributes, WindowsAudit};
    for risk in [WindowsAudit, FreeBsdSystemAttributes] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("metadata.bin");
        std::fs::write(&path, b"AB").unwrap();
        let document = Document::new(FileSource::open(&path).unwrap());
        let mut ui = Ui::new(Editor::new(document, false), "metadata.bin".into());
        key(&mut ui, KeyCode::F(3));
        type_text(&mut ui, "58");
        let revision = ui.editor.document().revision().unwrap();
        let prompt = |ui: &mut Ui<FileSource>| {
            assert_eq!(key(ui, KeyCode::F(9)), UiAction::Save);
            assert!(
                ui.complete_save_preparation(
                    SaveDestination::Original,
                    Err(SaveError::MetadataApprovalRequired(risk))
                )
                .is_none()
            );
        };
        prompt(&mut ui);
        for (width, height) in [(80, 25), (100, 35)] {
            let frame = screen(&mut ui, width, height);
            assert!(frame.contains(risk.warning()), "{frame}");
            assert!(frame.contains("Replace the original file"));
            assert!(frame.contains("(Y)es, (N)o or Alt+S copy ?"));
        }
        for event in [
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            KeyEvent::new(KeyCode::F(9), KeyModifiers::NONE),
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::ALT),
            KeyEvent::new_with_kind(KeyCode::Char('y'), KeyModifiers::NONE, KeyEventKind::Repeat),
            KeyEvent::new_with_kind(
                KeyCode::Char('y'),
                KeyModifiers::NONE,
                KeyEventKind::Release,
            ),
        ] {
            assert_eq!(ui.key(event), UiAction::Continue);
            assert!(matches!(
                ui.save_display,
                Some(SaveDisplay::MetadataChoice { .. })
            ));
        }
        assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::Continue);
        assert!(ui.save_display.is_none());
        assert!(revision.matches(ui.editor.document()));
        prompt(&mut ui);
        assert_eq!(
            ui.key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::ALT)),
            UiAction::Continue
        );
        assert!(screen(&mut ui, 80, 25).contains("Save Copy As"));
        type_text(&mut ui, "backup.bin");
        assert_eq!(
            key(&mut ui, KeyCode::Enter),
            UiAction::SaveCopy("backup.bin".into())
        );
        let copy = directory.path().join("backup.bin");
        let mut job =
            hiewbie::file::SaveJob::begin_copy(ui.editor.document(), &copy, false).unwrap();
        while !job.is_staged() {
            job.step(ui.editor.document_mut()).unwrap();
        }
        ui.finish_save(job.commit(ui.editor.document()));
        assert_eq!(std::fs::read(copy).unwrap(), b"XB");
        assert!(revision.matches(ui.editor.document()));
        assert!(ui.editor.is_editing() && ui.editor.document().is_dirty());
        prompt(&mut ui);
        ui.editor
            .document_mut()
            .overwrite(FileOffset::new(1), b"Y")
            .unwrap();
        assert_eq!(key(&mut ui, KeyCode::Char('y')), UiAction::Continue);
        assert!(ui.save_display.is_none());
        assert_eq!(bytes(&mut ui), b"XY");
        prompt(&mut ui);
        assert_eq!(
            key(&mut ui, KeyCode::Char('y')),
            UiAction::ApproveMetadata(risk)
        );
        assert_eq!(std::fs::read(path).unwrap(), b"AB");
        assert!(ui.editor.document().is_dirty());
    }
}

#[test]
fn dense_save_requires_confirmation_and_checks_the_pending_revision() {
    let mut ui = ui(b"AB");
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "58");
    let prepare = |ui: &Ui<MemorySource>| SaveDisplay::DenseChoice {
        bytes: 4_294_967_315,
        revision: ui.editor.document().revision().unwrap(),
        destination: SaveDestination::Original,
    };
    ui.save_display = Some(prepare(&ui));
    let frame = screen(&mut ui, 80, 25);
    assert!(frame.contains("A dense copy may need 4294967315 bytes."));
    let footer = frame.lines().last().unwrap();
    assert!(
        !footer.contains("Update") && !footer.contains("Trunc"),
        "{footer}"
    );
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Continue);
    assert!(ui.save_display.is_some());
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::Continue);
    assert!(ui.save_display.is_none());
    assert_eq!(bytes(&mut ui), b"XB");

    ui.save_display = Some(prepare(&ui));
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(1), b"Y")
        .unwrap();
    assert_eq!(key(&mut ui, KeyCode::Char('y')), UiAction::Continue);
    assert!(ui.save_display.is_none());
    assert_eq!(bytes(&mut ui), b"XY");

    // Nothing is lost, so Enter answers as well as Y.
    for yes in [KeyCode::Char('y'), KeyCode::Enter] {
        ui.save_display = Some(prepare(&ui));
        assert_eq!(
            key(&mut ui, yes),
            UiAction::SaveDense(SaveDestination::Original)
        );
    }
}

fn generated_device_recovery() -> SaveDisplay {
    use hiewbie_core::device::{DeviceRecovery, DeviceWritePhase};

    SaveDisplay::DeviceRecovery {
        summary: "Generated partial write".into(),
        report: Box::new(DeviceRecovery {
            phase: DeviceWritePhase::Writing,
            acknowledged: std::iter::once(0..512).collect(),
            observed_intended: std::iter::once(512..1024).collect(),
            uncertain: None,
            flushed: false,
        }),
        range: 0,
    }
}

#[test]
fn device_save_panels_own_commands_and_keep_reconciliation_explicit() {
    let mut ui = ui(b"ABCD");
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "58");
    ui.save_display = Some(SaveDisplay::DeviceChoice {
        target: "generated device target".into(),
        revision: ui.editor.document().revision().unwrap(),
        advisory: false,
    });
    let confirmation = screen(&mut ui, 80, 25);
    assert!(confirmation.contains("(Y)es or (N)o ?"));
    let footer = confirmation.lines().last().unwrap();
    assert!(
        !footer.contains("Update") && !footer.contains("Trunc"),
        "{footer}"
    );
    assert_eq!(control(&mut ui, KeyCode::Char('s')), UiAction::Continue);
    assert_eq!(screen(&mut ui, 80, 25), confirmation);
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::Continue);

    ui.save_display = Some(generated_device_recovery());
    assert_eq!(
        control(&mut ui, KeyCode::Char('s')),
        UiAction::SaveDevice { retry: true }
    );
    let recovery = screen(&mut ui, 80, 25);
    let footer = recovery.lines().last().unwrap();
    assert!(footer.contains("Retry"), "{footer}");
    assert!(
        !footer.contains("Update") && !footer.contains("Trunc"),
        "{footer}"
    );
    key(&mut ui, KeyCode::Right);
    assert!(screen(&mut ui, 80, 25).contains("Already matched 2/2: 0x200..0x400"));
    assert_eq!(
        key(&mut ui, KeyCode::F(9)),
        UiAction::SaveDevice { retry: true }
    );
    assert_eq!(
        ui.key(KeyEvent::new(
            KeyCode::Char('s'),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        )),
        UiAction::Continue
    );
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    assert!(footer.contains("Quit"), "{footer}");
    assert_eq!(key(&mut ui, KeyCode::F(10)), UiAction::ExitKeepTimestamp);
    assert_eq!(bytes(&mut ui), b"XBCD");
    assert!(ui.editor.is_editing() && ui.editor.document().is_dirty());
}

#[test]
fn save_copy_uses_the_changed_high_nibble_and_preserves_the_edit() {
    let mut ui = ui(b"AB");
    let shortcut = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::ALT);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('6'));
    assert_eq!(ui.key(shortcut), UiAction::Continue);
    assert!(ui.save_display.is_some());
    assert_eq!(ui.pending_nibble, None);
    assert!(ui.has_input_caret());
    type_text(&mut ui, "draft.bin");
    let frame = screen(&mut ui, 80, 25);
    assert!(frame.contains("╔ Save Copy As ═"));
    assert!(frame.contains("File: draft.bin"), "{frame}");
    assert_eq!(
        ui.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::ALT)),
        UiAction::Continue
    );
    assert_eq!(screen(&mut ui, 80, 25), frame);
    key(&mut ui, KeyCode::Esc);
    assert!(ui.save_display.is_none());
    assert!(ui.editor.is_editing());
    assert_eq!(bytes(&mut ui), b"aB");

    ui.key(shortcut);
    type_text(&mut ui, "copy.bin");
    assert_eq!(
        key(&mut ui, KeyCode::Enter),
        UiAction::SaveCopy("copy.bin".into())
    );
    assert!(ui.editor.document().is_dirty());
}

#[test]
fn copy_path_failure_restores_the_caret_and_recall_never_submits() {
    let mut ui = ui(b"AB");
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "58");
    let shortcut = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::ALT);
    ui.key(shortcut);
    let paste = KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL);
    assert!(ui.clipboard_key(paste, |_| Ok("café.bix".into())));
    key(&mut ui, KeyCode::Left);
    ui.paste("n\r\u{1b}[20~");
    assert!(screen(&mut ui, 80, 25).contains("Paste contains control characters"));
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let before = terminal.get_cursor_position().unwrap();

    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[StringEdit]"));
    assert!(!ui.has_input_caret());
    assert!(!ui.clipboard_key(paste, |_| panic!(
        "Save Copy Help cannot read the clipboard"
    )));
    ui.paste("ignored");
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    assert!(ui.has_input_caret());
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap(), before);

    assert_eq!(
        key(&mut ui, KeyCode::Enter),
        UiAction::SaveCopy("café.bix".into())
    );
    ui.save_failed(SaveError::Unsupported("This output already exists"));
    assert!(ui.save_copy_history.latest().is_none());
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap(), before);
    assert!(screen(&mut ui, 80, 25).contains("This output already exists"));
    key(&mut ui, KeyCode::Char('n'));
    assert_eq!(
        key(&mut ui, KeyCode::Enter),
        UiAction::SaveCopy("café.bin".into())
    );
    ui.save_copy_history.remember("previous.bin".into());
    ui.pending_copy_prompt = None;
    ui.key(shortcut);
    key(&mut ui, KeyCode::PageDown);
    assert!(!ui.has_input_caret());
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    assert!(screen(&mut ui, 80, 25).contains("previous.bin"));
    assert_eq!(bytes(&mut ui), b"XB");
    assert!(ui.editor.document().is_dirty());
}

#[test]
fn unavailable_block_forms_do_not_discard_the_pending_hex_digit() {
    let mut ui = ui(b"AB");
    ui.dispatch(Command::SelectWholeBlock);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('5'));
    for command in [Command::ExportBlock, Command::OpenBlockImport] {
        assert_eq!(ui.dispatch(command), UiAction::Continue);
        assert!(ui.dialog.is_none());
        assert_eq!(ui.pending_nibble, Some(5));
        assert_eq!(bytes(&mut ui), b"AB");
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn hex_view_has_stable_dense_cells_at_eighty_columns() {
    let mut ui = ui(b"Hello\0world!\n\xffXYZ");
    let output = screen(&mut ui, 80, 8);
    let expected = [
        format!(
            "▲    fixture.bin      ↓FRO --------                  00000000│hiewbie {}",
            env!("CARGO_PKG_VERSION")
        ),
        "↑ 00000000:  48 65 6C 6C-6F 00 77 6F-72 6C 64 21-0A FF 58 59  Hello world!◙\u{a0}XY"
            .into(),
        "▓ 00000010:  5A         -           -           -             Z".into(),
        "▓".into(),
        "▓".into(),
        "↓".into(),
        "▼".into(),
        " 1Help   2PutBlk 3Edit   4Mode   5Goto   6DatRef 7Search 8Header 9Files 10Quit".into(),
    ]
    .join("\n");
    assert_eq!(output, expected);
    assert_eq!(ui.bytes_per_row, 16);
}

#[test]
fn hex_motion_retains_a_single_high_digit_until_the_edit_is_discarded() {
    let mut ui = ui(&[0x11, 0x22, 0x33]);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('a'));
    assert_eq!(bytes(&mut ui), [0x11, 0x22, 0x33]);
    assert!(!ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::Right);
    assert_eq!(ui.pending_nibble, None);
    assert_eq!(bytes(&mut ui), [0xa1, 0x22, 0x33]);
    type_text(&mut ui, "42");
    assert_eq!(bytes(&mut ui), [0xa1, 0x42, 0x33]);
    assert_eq!(ui.editor.cursor(), FileOffset::new(2));
    assert!(ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::F(3));
    assert_eq!(bytes(&mut ui), [0xa1, 0x42, 0x33]);
    assert!(ui.editor.is_editing());
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::Continue);
    assert!(!ui.editor.is_editing());
    assert_eq!(bytes(&mut ui), [0x11, 0x22, 0x33]);
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::Exit);
}

#[test]
fn hex_edit_movement_preserves_digit_phase_and_writes_only_completed_bytes() {
    let source = [0x34; 48];
    let mut ui = ui(&source);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    key(&mut ui, KeyCode::F(3));
    for (code, offset, low, x, y) in [
        (KeyCode::Left, 0, false, 13, 1),
        (KeyCode::Right, 0, true, 14, 1),
        (KeyCode::Down, 16, true, 14, 2),
        (KeyCode::Right, 17, false, 16, 2),
        (KeyCode::Left, 16, true, 14, 2),
        (KeyCode::Up, 0, true, 14, 1),
        (KeyCode::Left, 0, false, 13, 1),
        (KeyCode::Right, 0, true, 14, 1),
    ] {
        key(&mut ui, code);
        terminal.draw(|frame| ui.render(frame)).unwrap();
        terminal.backend_mut().assert_cursor_position((x, y));
        assert_eq!(ui.editor.cursor(), FileOffset::new(offset));
        assert_eq!(ui.hex_caret_on_low_digit(), low);
        assert_eq!(bytes(&mut ui), source);
        assert!(!ui.editor.document().is_dirty());
    }

    type_text(&mut ui, "7B");
    assert_eq!(bytes(&mut ui)[..2], [0x37, 0x34]);
    assert_eq!(ui.pending_nibble, Some(0x0b));
    key(&mut ui, KeyCode::Down);
    assert_eq!(ui.editor.cursor(), FileOffset::new(17));
    assert!(ui.hex_caret_on_low_digit());
    assert_eq!(ui.pending_nibble, None);
    assert_eq!(bytes(&mut ui)[17], 0x34);
    type_text(&mut ui, "C");
    assert_eq!(bytes(&mut ui)[17], 0x3c);

    key(&mut ui, KeyCode::Tab);
    key(&mut ui, KeyCode::Right);
    assert_eq!(ui.editor.cursor(), FileOffset::new(19));
    key(&mut ui, KeyCode::Tab);
    assert!(!ui.hex_caret_on_low_digit());
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn hex_eof_selects_blank_cells_and_restores_the_last_byte_from_either_column() {
    let mut ui = ui(b"ABCDE");
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    ui.dispatch(Command::Goto(FileOffset::new(4)));
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Right);
    assert_eq!(ui.editor.cursor(), FileOffset::new(5));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let screen = terminal.backend().buffer();
    for column in [28, 29, 67] {
        assert_eq!(screen[(column, 1)].symbol(), " ");
        assert_eq!(screen[(column, 1)].bg, ratatui::style::Color::Gray);
    }
    assert_eq!(screen[(25, 1)].symbol(), "4");

    key(&mut ui, KeyCode::F(3));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((28, 1));
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "G");
    assert_eq!(ui.pending_nibble, None);
    assert_eq!(ui.editor.cursor(), FileOffset::new(5));
    assert!(!ui.editor.document().is_dirty());

    key(&mut ui, KeyCode::Left);
    assert!(ui.hex_caret_on_low_digit());
    type_text(&mut ui, "9");
    assert_eq!(ui.editor.cursor(), FileOffset::new(5));
    assert_eq!(bytes(&mut ui), b"ABCDI");
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(bytes(&mut ui), b"ABCDE");
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));
    assert!(!ui.hex_caret_on_low_digit());
    key(&mut ui, KeyCode::F(3));
    assert_eq!(ui.editor.cursor(), FileOffset::new(5));

    key(&mut ui, KeyCode::Tab);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((67, 1));
    // The column shows no byte as this character.
    key(&mut ui, KeyCode::Char('Ж'));
    assert_eq!(bytes(&mut ui), b"ABCDE");
    key(&mut ui, KeyCode::Backspace);
    type_text(&mut ui, "Z");
    assert_eq!(bytes(&mut ui), b"ABCDZ");
    assert_eq!(ui.editor.cursor(), FileOffset::new(5));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.cursor(), FileOffset::new(5));
    assert_eq!(bytes(&mut ui), b"ABCDE");
}

#[test]
fn hex_overwrite_at_eof_extends_the_transaction_from_either_column() {
    for (source, initial_column) in [(b"AB".as_slice(), 19), (b"".as_slice(), 13)] {
        let mut ui = ui(source);
        let eof = FileOffset::new(source.len() as u64);
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        ui.dispatch(Command::GotoHexEof);
        key(&mut ui, KeyCode::F(3));
        type_text(&mut ui, "5");
        terminal.draw(|frame| ui.render(frame)).unwrap();
        terminal
            .backend_mut()
            .assert_cursor_position((initial_column + 1, 1));
        assert_eq!(ui.editor.cursor(), eof);
        assert!(ui.editor.document().is_dirty());
        assert!(!ui.editor.is_inserting());
        let mut expected = [source, b"P"].concat();
        assert_eq!(bytes(&mut ui), expected);
        if !source.is_empty() {
            key(&mut ui, KeyCode::Backspace);
            assert!(ui.hex_caret_on_low_digit());
            assert_eq!(ui.editor.cursor().get(), eof.get() - 1);
            assert_eq!(bytes(&mut ui), expected);
            key(&mut ui, KeyCode::Right);
            key(&mut ui, KeyCode::Right);
            assert!(ui.hex_caret_on_low_digit());
        }
        type_text(&mut ui, "C");
        *expected.last_mut().unwrap() = 0x5C;
        assert_eq!(bytes(&mut ui), expected);
        assert_eq!(ui.editor.cursor().get(), eof.get() + 1);
        key(&mut ui, KeyCode::Tab);
        type_text(&mut ui, "FC");
        expected.extend_from_slice(b"FC");
        assert_eq!(bytes(&mut ui), expected);
        assert_eq!(ui.editor.cursor().get(), eof.get() + 3);
        key(&mut ui, KeyCode::Esc);
        assert_eq!(ui.editor.cursor(), eof);
        assert_eq!(bytes(&mut ui), source);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn hex_eof_caret_crosses_a_full_page_and_is_visible_in_an_empty_edit() {
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    for (length, x, y, top) in [(0, 13, 1, 0), (16, 13, 2, 0), (368, 13, 23, 16)] {
        let mut ui = ui(&vec![0x77; length]);
        terminal.draw(|frame| ui.render(frame)).unwrap();
        ui.dispatch(Command::Goto(FileOffset::new(
            length.saturating_sub(1) as u64
        )));
        key(&mut ui, KeyCode::F(3));
        key(&mut ui, KeyCode::Right);
        key(&mut ui, KeyCode::Right);
        terminal.draw(|frame| ui.render(frame)).unwrap();
        terminal.backend_mut().assert_cursor_position((x, y));
        assert_eq!(ui.editor.cursor(), FileOffset::new(length as u64));
        assert_eq!(ui.top, top);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn hex_source_failure_preserves_the_caret_and_pending_bytes() {
    struct FallibleSource {
        bytes: MemorySource,
        fail: Rc<Cell<bool>>,
    }

    impl ByteSource for FallibleSource {
        fn len(&self) -> u64 {
            self.bytes.len()
        }

        fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> io::Result<usize> {
            if self.fail.get() && offset.get() == 0 {
                return Err(io::Error::other("Source read failed"));
            }
            self.bytes.read_at(offset, output)
        }
    }

    let fail = Rc::new(Cell::new(false));
    let mut ui = Ui::new(
        Editor::new(
            Document::new(FallibleSource {
                bytes: MemorySource::new(b"ABC".to_vec()),
                fail: Rc::clone(&fail),
            }),
            false,
        ),
        "source.bin".into(),
    );
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "5A");
    key(&mut ui, KeyCode::Left);
    let generation = ui.editor.document().generation();

    fail.set(true);
    key(&mut ui, KeyCode::F(3));
    assert!(ui.message.contains("Source read failed"));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert!(ui.hex_caret_on_low_digit());
    assert_eq!(ui.editor.document().generation(), generation);
    assert!(ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Right);

    key(&mut ui, KeyCode::Backspace);
    assert!(ui.message.contains("Source read failed"));
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert!(ui.hex_caret_on_low_digit());
    assert_eq!(ui.editor.document().generation(), generation);

    fail.set(false);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert!(ui.hex_caret_on_low_digit());
    assert!(!ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::F(3));
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert!(!ui.hex_caret_on_low_digit());
    let mut restored = [0; 3];
    ui.editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut restored)
        .unwrap();
    assert_eq!(&restored, b"ABC");

    ui.dispatch(Command::Goto(FileOffset::new(0)));
    type_text(&mut ui, "F");
    let generation = ui.editor.document().generation();
    fail.set(true);
    type_text(&mut ui, "2");
    assert!(ui.message.contains("Source read failed"));
    assert_eq!(ui.pending_nibble, Some(0xF));
    assert!(ui.hex_caret_on_low_digit());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(ui.editor.document().generation(), generation);
    assert!(!ui.editor.document().is_dirty());

    fail.set(false);
    type_text(&mut ui, "3");
    assert_eq!(ui.pending_nibble, None);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    ui.editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut restored)
        .unwrap();
    assert_eq!(&restored, b"\xF3BC");
    control(&mut ui, KeyCode::Char('z'));
    assert!(!ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::Esc);

    for mode in [ViewMode::Hex, ViewMode::Code] {
        ui.dispatch(Command::SetMode(mode));
        ui.dispatch(Command::Goto(FileOffset::new(0)));
        key(&mut ui, KeyCode::F(3));
        type_text(&mut ui, "AAF");
        let generation = ui.editor.document().generation();
        fail.set(true);
        key(&mut ui, KeyCode::Backspace);
        assert!(ui.message.contains("Source read failed"));
        assert_eq!(ui.editor.cursor().get(), 1);
        assert_eq!(ui.pending_nibble, Some(15));
        assert_eq!(ui.editor.document().generation(), generation);
        assert!(ui.editor.document().is_dirty());
        fail.set(false);
        assert_eq!(bytes(&mut ui), [0xaa, b'B', b'C']);
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(bytes(&mut ui), [b'A', 0xf2, b'C']);
        assert_eq!(ui.editor.cursor().get(), 0);
        assert!(ui.hex_caret_on_low_digit());
        control(&mut ui, KeyCode::Char('z'));
        assert_eq!(bytes(&mut ui), [0xaa, b'B', b'C']);
        key(&mut ui, KeyCode::Esc);
        assert_unchanged(&mut ui, b"ABC");
    }
}

#[test]
fn non_hex_characters_leave_the_pending_overwrite_visible() {
    for mode in [ViewMode::Hex, ViewMode::Code] {
        let mut ui = ui(b"\x93\x91\x90");
        ui.dispatch(Command::SetMode(mode));
        key(&mut ui, KeyCode::F(3));
        type_text(&mut ui, "5");
        let preview = screen(&mut ui, 80, 25);
        assert!(preview.contains("53"));
        type_text(&mut ui, "g ");
        assert_eq!(screen(&mut ui, 80, 25), preview);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        assert!(ui.hex_caret_on_low_digit());
        assert!(!ui.editor.document().is_dirty());
        assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
        assert_eq!(bytes(&mut ui), b"\x53\x91\x90");
    }
}

#[test]
fn contextual_save_ascii_undo_and_redo_use_shared_commands() {
    let mut ui = ui(b"ABC");
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::BrowseFiles);
    assert_eq!(key(&mut ui, KeyCode::F(10)), UiAction::ExitKeepTimestamp);
    assert!(!ui.editor.is_editing());
    control(&mut ui, KeyCode::Char('e'));
    key(&mut ui, KeyCode::Tab);
    key(&mut ui, KeyCode::Char('Z'));
    assert_eq!(bytes(&mut ui), b"ZBC");
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), b"ABC");
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(bytes(&mut ui), b"ZBC");
    assert_eq!(control(&mut ui, KeyCode::Char('s')), UiAction::Save);
    assert!(
        ui.editor.is_editing(),
        "adapter must retain transaction until persistence succeeds"
    );
    assert!(ui.editor.document().is_dirty());
}

#[test]
fn save_errors_distinguish_pre_replacement_failure_from_committed_state() {
    let mut ui = ui(b"ABC");
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "44");
    ui.save_failed(SaveError::Unsupported("test refusal"));
    assert!(!ui.reopen_required);
    assert!(ui.editor.is_editing());
    assert_eq!(bytes(&mut ui), b"DBC");
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);

    ui.save_failed(SaveError::ReplacedButRefreshFailed(io::Error::other(
        "test verification failure",
    )));
    assert!(ui.reopen_required);
    assert!(
        ui.editor.document().is_dirty(),
        "retain overlay until explicit exit"
    );
    type_text(&mut ui, "ff");
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Continue);
    assert_eq!(bytes(&mut ui), b"DBC");
    ui.reject_paste();
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("File replaced; reopen required"));
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::Exit);
}

fn begin_test_save(ui: &mut Ui<FileSource>) -> Option<hiewbie::file::SaveJob> {
    let destination = SaveDestination::Original;
    let started = destination.prepare(ui.editor.document(), false);
    let first = ui.complete_save_preparation(destination, started);
    if !matches!(ui.save_display, Some(SaveDisplay::MetadataChoice { .. })) {
        return first;
    }
    let UiAction::ApproveMetadata(risk) = key(ui, KeyCode::Char('y')) else {
        panic!("missing approval");
    };
    let acknowledged = SaveDestination::Acknowledged(risk);
    let started = acknowledged.prepare(ui.editor.document(), false);
    ui.complete_save_preparation(acknowledged, started)
}

fn stage_save(ui: &mut Ui<FileSource>, save: &mut Option<hiewbie::file::SaveJob>) {
    let mut job = staging::Job::Save(save.as_mut().unwrap());
    let result = staging::with_events(
        job.progress(),
        || job.step(&mut ui.editor),
        |_| Ok(None),
        |_, _| Ok(()),
        None,
    )
    .unwrap();
    ui.complete_save_staging(save, result);
}

#[test]
fn finishing_save_redraws_defers_navigation_and_consumes_late_escape() {
    use hiewbie::file::PublicationPhase;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("slow-save.bin");
    std::fs::write(&path, b"old bytes").unwrap();
    let document = Document::new(FileSource::open(&path).unwrap());
    let mut ui = Ui::new(Editor::new(document, false), "slow-save.bin".into());
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "4E");
    let mut save = begin_test_save(&mut ui);
    assert!(matches!(
        ui.save_display,
        Some(SaveDisplay::Checkpoint { copied: 0, .. })
    ));
    assert!(screen(&mut ui, 80, 25).contains("Recording recovery checkpoint"));
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::CancelSave);
    stage_save(&mut ui, &mut save);
    assert!(matches!(
        ui.save_display,
        Some(SaveDisplay::SyncingCheckpoint)
    ));
    let synced = save.as_mut().unwrap().sync_checkpoint(ui.editor.document());
    ui.complete_checkpoint_sync(&mut save, synced);
    assert!(matches!(ui.save_display, Some(SaveDisplay::Staging { .. })));
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::CancelSave);
    stage_save(&mut ui, &mut save);
    assert!(matches!(
        ui.save_display,
        Some(SaveDisplay::Finishing(FileWrite::Replace))
    ));
    assert!(screen(&mut ui, 80, 25).contains("═ Esc ═"));

    let job = save.take().unwrap();
    let document = ui.editor.document();
    let (release, stalled) = std::sync::mpsc::channel();
    let mut release = Some(release);
    let (verify, awaiting_verification) = std::sync::mpsc::channel();
    let mut verify = Some(verify);
    let goto = KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL);
    let mut events = [Event::Resize(62, 14), Event::Key(goto)].into_iter();
    let published_frame = Cell::new(false);
    let mut late_keys = [
        KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
    ]
    .into_iter();
    let mut displayed = Vec::new();
    let mut deferred = save::DeferredInputs::default();
    let result = save::commit_with_events(
        move |publication| {
            stalled.recv_timeout(Duration::from_secs(5)).unwrap();
            job.commit_with_publication(document, publication, || {
                awaiting_verification
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap();
            })
        },
        |timeout| {
            if let Some(event) = events.next() {
                assert!(!timeout.is_zero());
                assert_eq!(std::fs::read(&path).unwrap(), b"old bytes");
                return Ok(Some(InputEvent::Terminal(event)));
            }
            if let Some(release) = release.take() {
                release.send(()).unwrap();
            }
            if published_frame.get() {
                if let Some(key) = late_keys.next() {
                    return Ok(Some(InputEvent::Terminal(Event::Key(key))));
                }
                if let Some(verify) = verify.take() {
                    verify.send(()).unwrap();
                }
            }
            std::thread::sleep(timeout);
            Ok(None)
        },
        |phase| {
            let mut terminal = Terminal::new(TestBackend::new(62, 14)).unwrap();
            terminal
                .draw(|frame| {
                    render::render_finishing_write(frame, None, FileWrite::Replace, phase)
                })
                .unwrap();
            let text: String = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            if phase == PublicationPhase::Published {
                assert!(text.contains("Published replacement"));
                assert!(text.contains("Verifying saved file"));
                assert_eq!(std::fs::read(&path).unwrap(), b"Nld bytes");
                assert!(hiewbie::file::recovery_pending(&path).unwrap());
                assert!(document.is_dirty());
                published_frame.set(true);
            } else if phase == PublicationPhase::Preparing {
                assert!(text.contains("Finishing file replacement"));
                assert!(text.contains("═ Esc ═"));
                assert_eq!(std::fs::read(&path).unwrap(), b"old bytes");
            } else {
                assert_eq!(phase, PublicationPhase::Publishing);
                assert!(text.contains("Finishing file replacement"), "{text}");
                assert!(!text.contains("Esc") && !text.contains("[x]"), "{text}");
            }
            displayed.push(phase);
            Ok(())
        },
        &mut deferred,
        None,
    )
    .unwrap();
    assert_eq!(displayed.first(), Some(&PublicationPhase::Preparing));
    assert_eq!(displayed.last(), Some(&PublicationPhase::Published));
    // These phases have no byte total, so their order is the progress report.
    assert!(
        displayed
            .windows(2)
            .all(|pair| pair[0] as u8 <= pair[1] as u8),
        "{displayed:?}"
    );
    assert_eq!(late_keys.len(), 0);
    assert!(result.is_ok());
    ui.finish_save(result);
    assert_eq!(std::fs::read(&path).unwrap(), b"Nld bytes");
    assert!(ui.save_display.is_none());
    assert!(!ui.editor.document().is_dirty());
    assert!(!ui.editor.is_editing());
    assert_eq!(
        deferred_entries(&mut deferred),
        [save::DeferredInput::Key(goto)]
    );
    ui.key(goto);
    assert!(matches!(ui.dialog, Some(Dialog::Input(_))));
}

#[test]
fn escape_during_final_checks_aborts_publication_and_preserves_the_edit() {
    use hiewbie::file::{PublicationPhase, SaveStart};

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("old.bin");
    std::fs::write(&path, b"AB").unwrap();
    let original_mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
    let document = Document::new(FileSource::open(&path).unwrap());
    let mut ui = Ui::new(Editor::new(document, false), "old.bin".into());
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "58");
    let SaveStart::Staging(mut job) = SaveJob::begin(ui.editor.document(), false).unwrap() else {
        panic!("expected a dirty document");
    };
    while !job.is_staged() {
        job.step(ui.editor.document_mut()).unwrap();
    }

    let (release, paused) = std::sync::mpsc::channel();
    let mut release = Some(release);
    let mut events = [Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))].into_iter();
    let mut deferred = save::DeferredInputs::default();
    let mut displayed = Vec::new();
    let document = ui.editor.document();
    let result = save::commit_with_events(
        move |publication| {
            paused.recv_timeout(Duration::from_secs(5)).unwrap();
            job.commit_with_publication(document, publication, || panic!("unexpected publication"))
        },
        |timeout| {
            if let Some(event) = events.next() {
                return Ok(Some(InputEvent::Terminal(event)));
            }
            if let Some(release) = release.take() {
                release.send(()).unwrap();
            }
            std::thread::sleep(timeout);
            Ok(None)
        },
        |phase| {
            let mut terminal = Terminal::new(TestBackend::new(62, 14)).unwrap();
            terminal
                .draw(|frame| {
                    render::render_finishing_write(frame, None, FileWrite::Replace, phase)
                })
                .unwrap();
            let text: String = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(text.contains("Canceling save"));
            displayed.push(phase);
            Ok(())
        },
        &mut deferred,
        None,
    )
    .unwrap();
    assert!(matches!(result, Err(SaveError::Canceled)));
    assert_eq!(displayed, [PublicationPhase::Canceled]);
    assert!(deferred.is_empty());
    ui.finish_write(
        FileWrite::Replace,
        result.map(Box::new).map(CompletedWrite::Save),
    );
    assert!(screen(&mut ui, 80, 25).contains("Pending edits retained"));
    assert_eq!(std::fs::read(&path).unwrap(), b"AB");
    assert_eq!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        original_mtime
    );
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    assert!(ui.editor.is_editing());
    assert!(ui.editor.document().is_dirty());
    let saved = hiewbie::file::save_document(ui.editor.document_mut()).unwrap();
    ui.finish_save(Ok(hiewbie::file::SaveCommit::Replacement(saved)));
    assert_eq!(std::fs::read(&path).unwrap(), b"XB");
}

#[test]
fn escape_during_save_preparation_discards_the_result_of_pending_io() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("save-preflight.bin");
    std::fs::write(&path, b"AB").unwrap();
    let document = Document::new(FileSource::open(&path).unwrap());
    let mut ui = Ui::new(Editor::new(document, false), "save-preflight.bin".into());
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "58");
    let revision = ui.editor.document().revision().unwrap();

    let document = ui.editor.document();
    let (resume, blocked) = std::sync::mpsc::channel();
    let mut resume = Some(resume);
    let mut events = [
        Event::Resize(66, 18),
        Event::Key(KeyEvent::new_with_kind(
            KeyCode::Esc,
            KeyModifiers::NONE,
            KeyEventKind::Release,
        )),
        Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
        Event::Resize(52, 11),
    ]
    .into_iter();
    let mut frames = Vec::new();
    let result = save::prepare_with_events(
        move || {
            blocked.recv_timeout(Duration::from_secs(5)).unwrap();
            SaveDestination::Original.prepare(document, false)
        },
        |timeout| {
            if let Some(event) = events.next() {
                return Ok(Some(event));
            }
            if let Some(resume) = resume.take() {
                resume.send(()).unwrap();
            }
            std::thread::sleep(timeout);
            Ok(None)
        },
        |canceled| {
            assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
            let mut terminal = Terminal::new(TestBackend::new(66, 18)).unwrap();
            terminal
                .draw(|frame| {
                    render::render_file_preparation(frame, None, FilePreparation::Save, canceled)
                })
                .unwrap();
            let cells: String = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(cells.contains(if canceled {
                "Waiting for pending file I/O"
            } else {
                "Checking the save path and metadata"
            }));
            frames.push(canceled);
            Ok(())
        },
        None,
    )
    .unwrap();

    assert!(matches!(result, Err(SaveError::Canceled)));
    assert_eq!(frames, [false, true, true]);
    assert!(
        ui.complete_save_preparation(SaveDestination::Original, result)
            .is_none()
    );
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    assert_eq!(std::fs::read(&path).unwrap(), b"AB");
    assert!(revision.matches(ui.editor.document()));
    assert_eq!(bytes(&mut ui), b"XB");
    let saved = hiewbie::file::save_document(ui.editor.document_mut()).unwrap();
    ui.finish_save(Ok(hiewbie::file::SaveCommit::Replacement(saved)));
    assert_eq!(std::fs::read(path).unwrap(), b"XB");
}

#[test]
fn analysis_preparation_defers_keys_and_suppresses_a_canceled_result() {
    let (resume, blocked) = std::sync::mpsc::channel();
    let mut resume = Some(resume);
    let mut events = std::iter::repeat_n(
        Event::Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)),
        save::FINISHING_INPUT_LIMIT + 8,
    )
    .chain(std::iter::once(Event::Key(KeyEvent::new(
        KeyCode::Esc,
        KeyModifiers::NONE,
    ))));
    let mut deferred = save::DeferredInputs::default();
    let mut canceled_frames = Vec::new();
    let (result, canceled_by) = save::prepare_cancellable_with_cancel_event(
        save::Completion::AwaitCancel,
        move |canceled| -> Result<u8, hiewbie_core::Error> {
            blocked.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(canceled.load(std::sync::atomic::Ordering::Acquire));
            Ok(7)
        },
        |timeout| {
            if let Some(event) = events.next() {
                return Ok(Some(InputEvent::Terminal(event)));
            }
            if let Some(resume) = resume.take() {
                resume.send(()).unwrap();
            }
            std::thread::sleep(timeout);
            Ok(None)
        },
        |canceled| {
            canceled_frames.push(canceled);
            Ok(())
        },
        &mut deferred,
    )
    .unwrap();
    assert!(result.is_none(), "a late canceled result must not publish");
    assert_eq!(canceled_by.unwrap().code, KeyCode::Esc);
    assert_eq!(canceled_frames, [true]);
    let x = save::DeferredInput::Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    let entries = deferred_entries(&mut deferred);
    assert_eq!(entries.len(), save::FINISHING_INPUT_LIMIT);
    assert!(entries.iter().all(|entry| *entry == x));
}

#[test]
fn analysis_final_drain_catches_delayed_escape_after_buffered_input() {
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(0);
    let mut first_poll = true;
    let mut finishing = VecDeque::from([
        Some(Event::Key(KeyEvent::new(
            KeyCode::Char('x'),
            KeyModifiers::NONE,
        ))),
        None,
        Some(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))),
    ]);
    let mut deferred = save::DeferredInputs::default();
    let (result, canceled_by) = save::prepare_cancellable_with_cancel_event(
        save::Completion::AwaitCancel,
        move |_| -> Result<u8, hiewbie_core::Error> {
            ready_tx.send(()).unwrap();
            Ok(7)
        },
        |timeout| {
            if first_poll {
                ready_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                std::thread::sleep(timeout);
                first_poll = false;
                return Ok(None);
            }
            std::thread::sleep(timeout);
            Ok(finishing.pop_front().flatten().map(InputEvent::Terminal))
        },
        |_| Ok(()),
        &mut deferred,
    )
    .unwrap();
    assert!(
        result.is_none(),
        "a delayed Escape must suppress publication"
    );
    assert_eq!(canceled_by.unwrap().code, KeyCode::Esc);
    assert_eq!(
        deferred_entries(&mut deferred),
        [save::DeferredInput::Key(KeyEvent::new(
            KeyCode::Char('x'),
            KeyModifiers::NONE
        ))]
    );
}

/// Escape typed ahead of a short call belongs to what the call shows.
#[test]
fn a_key_that_does_not_cancel_waits_for_the_result_in_order() {
    let keys = [KeyCode::Esc, KeyCode::Down, KeyCode::Esc]
        .map(|code| KeyEvent::new(code, KeyModifiers::NONE));
    let mut typed = VecDeque::from(keys);
    let (typed_tx, typed_rx) = std::sync::mpsc::sync_channel(0);
    let mut waiting = Some(typed_tx);
    let mut deferred = save::DeferredInputs::default();
    let (result, canceled_by) = save::prepare_cancellable_when(
        || save::Completion::Drain,
        move |canceled| -> Result<bool, hiewbie_core::Error> {
            typed_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            Ok(canceled.load(std::sync::atomic::Ordering::Acquire))
        },
        |_| {
            let next = typed
                .pop_front()
                .map(|key| InputEvent::Terminal(Event::Key(key)));
            if next.is_none()
                && let Some(typed) = waiting.take()
            {
                typed.send(()).unwrap();
            }
            Ok(next)
        },
        |key| key.code != KeyCode::Esc,
        |_| Ok(()),
        &mut deferred,
    )
    .unwrap();
    // Down cancels here, and both Escapes stay.
    assert!(result.is_none());
    assert_eq!(canceled_by.unwrap().code, KeyCode::Down);
    assert_eq!(
        deferred_entries(&mut deferred),
        [keys[0], keys[2]].map(save::DeferredInput::Key)
    );
}

fn deferred_entries(deferred: &mut save::DeferredInputs) -> Vec<save::DeferredInput> {
    std::iter::from_fn(|| deferred.pop_front()).collect()
}

/// Replay deferred input as the main loop does once a worker ends.
fn replay_deferred<S: ByteSource>(ui: &mut Ui<S>, deferred: &mut save::DeferredInputs) {
    while let Some(input) = deferred.pop_front() {
        match input.into_event() {
            Ok(Event::Key(key)) => {
                ui.key(key);
            }
            Ok(Event::Paste(text)) => ui.paste(&text),
            Ok(event) => panic!("unexpected deferred event {event:?}"),
            Err(reason) => ui.paste_data(Err(reason)),
        }
    }
}

/// Keys and a paste sent in one write while an analysis refresh runs reach
/// the prompt the keys open, in order (#1031).
#[test]
fn paste_typed_ahead_of_a_preparation_reaches_the_prompt_its_keys_open() {
    for (paste, refusal) in [
        (
            "recording.json\x13",
            Some("Paste contains control characters"),
        ),
        ("recording.json", None),
    ] {
        let mut ui = ui(b"ABCD");
        let (release, blocked) = std::sync::mpsc::channel();
        let mut release = Some(release);
        let mut events = [
            Event::Key(KeyEvent::new(KeyCode::Char('-'), KeyModifiers::CONTROL)),
            Event::Key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE)),
            Event::Key(KeyEvent::new(KeyCode::F(10), KeyModifiers::NONE)),
            Event::Paste(paste.into()),
        ]
        .into_iter();
        let mut deferred = save::DeferredInputs::default();
        let result = save::prepare_cancellable_with_events(
            move |_| -> io::Result<()> {
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(())
            },
            |timeout| {
                if let Some(event) = events.next() {
                    return Ok(Some(InputEvent::Terminal(event)));
                }
                if let Some(release) = release.take() {
                    release.send(()).unwrap();
                }
                std::thread::sleep(timeout);
                Ok(None)
            },
            |_| Ok(()),
            &mut deferred,
        )
        .unwrap();
        assert!(matches!(result, Some(Ok(()))));
        assert!(
            ui.dialog.is_none(),
            "deferred keys must wait for the worker"
        );

        replay_deferred(&mut ui, &mut deferred);
        let text = screen(&mut ui, 80, 25);
        if let Some(refusal) = refusal {
            assert!(text.contains(refusal), "{text}");
            key(&mut ui, KeyCode::Esc);
        }
        let text = screen(&mut ui, 80, 25);
        assert!(text.contains("Load macro from file"), "{text}");
        assert_eq!(text.contains("recording.json"), refusal.is_none(), "{text}");
    }
}

/// A paste past the deferral byte limit still reaches its field as a
/// refusal instead of vanishing.
#[test]
fn oversized_typeahead_paste_is_reported_in_the_prompt_its_keys_open() {
    let mut ui = ui(b"ABCD");
    let mut deferred = save::DeferredInputs::default();
    for event in [
        Event::Key(KeyEvent::new(KeyCode::Char('-'), KeyModifiers::CONTROL)),
        Event::Key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE)),
        Event::Key(KeyEvent::new(KeyCode::F(10), KeyModifiers::NONE)),
        Event::Paste("x".repeat(save::DEFERRED_PASTE_LIMIT + 1)),
    ] {
        deferred.defer(InputEvent::Terminal(event));
    }
    replay_deferred(&mut ui, &mut deferred);
    let text = screen(&mut ui, 80, 25);
    assert!(text.contains("Paste exceeds the field limit"), "{text}");
    key(&mut ui, KeyCode::Esc);
    let text = screen(&mut ui, 80, 25);
    assert!(text.contains("Load macro from file"), "{text}");
}

#[test]
fn native_ui_defers_initial_analysis_until_private_result_is_applied() {
    let editor = Editor::new(
        Document::new(MemorySource::new(b"raw fixture".to_vec())),
        false,
    );
    let mut ui = Ui::new_deferred(editor, "deferred.bin".into());
    assert!(ui.cooperative_analysis);
    assert_eq!(ui.analysis_preparation, Some(AnalysisPreparation::Initial));
    assert!(ui.editor.analysis_preparation_needed(false));

    let canceled = std::sync::atomic::AtomicBool::new(false);
    let prepared = ui.editor.prepare_analysis(false, &canceled).unwrap();
    assert!(
        ui.editor.analysis_preparation_needed(false),
        "private preparation must not publish before the final event drain"
    );
    ui.editor.apply_analysis(prepared).unwrap();
    assert!(!ui.editor.analysis_preparation_needed(false));
}

#[test]
fn native_symbol_pages_schedule_private_preparation() {
    for (key_code, expected_page) in [
        (KeyCode::Char('n'), AnalysisPage::Symbols),
        (KeyCode::F(7), AnalysisPage::Imports),
    ] {
        let editor = Editor::new(
            Document::new(MemorySource::new(b"raw fixture".to_vec())),
            false,
        );
        let mut ui = Ui::new_deferred(editor, "deferred.bin".into());
        let canceled = std::sync::atomic::AtomicBool::new(false);
        let prepared = ui.editor.prepare_analysis(false, &canceled).unwrap();
        ui.editor.apply_analysis(prepared).unwrap();
        // HIEW's MZ window, which F8 opens on a raw file, ignores N and F7
        // (FK-19); the other metadata pages still schedule them.
        ui.open_analysis(AnalysisPage::Regions);

        key(&mut ui, key_code);

        assert_eq!(
            ui.analysis_preparation,
            Some(AnalysisPreparation::Page(expected_page))
        );
        assert!(ui.editor.analysis_preparation_needed(true));
        let Some(Dialog::Analysis(dialog)) = ui.dialog.as_ref() else {
            panic!("the analysis dialog must stay open while symbols are prepared");
        };
        assert_eq!(dialog.page, AnalysisPage::Regions);
    }
}

#[test]
fn save_staging_acknowledges_escape_while_io_is_blocked() {
    use hiewbie::file::{SaveError, recovery_pending};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("staging.bin");
    let original = vec![b'A'; hiewbie_core::MAX_READ_BYTES + 1];
    std::fs::write(&path, &original).unwrap();
    let mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
    let document = Document::new(FileSource::open(&path).unwrap());
    let mut ui = Ui::new(Editor::new(document, false), "staging.bin".into());
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "58");
    let mut pending = begin_test_save(&mut ui);
    stage_save(&mut ui, &mut pending);
    let synced = pending
        .as_mut()
        .unwrap()
        .sync_checkpoint(ui.editor.document());
    ui.complete_checkpoint_sync(&mut pending, synced);
    assert!(recovery_pending(&path).unwrap());

    let (resume, stall) = mpsc::channel();
    let (enter, entered) = mpsc::channel();
    let steps = AtomicUsize::new(0);
    let job = pending.as_mut().unwrap();
    let mut job = staging::Job::Save(job);
    let initial = job.progress();
    let mut events = [
        Event::Resize(62, 14),
        Event::Key(KeyEvent::new_with_kind(
            KeyCode::Esc,
            KeyModifiers::NONE,
            KeyEventKind::Release,
        )),
        Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
        Event::Resize(50, 10),
    ]
    .into_iter();
    let mut first = true;
    let mut resume = Some(resume);
    let mut frames = Vec::new();
    let editor = &mut ui.editor;
    let steps = &steps;
    let result = staging::with_events(
        initial,
        move || {
            assert_eq!(steps.fetch_add(1, Ordering::Relaxed), 0);
            enter.send(()).unwrap();
            stall.recv_timeout(Duration::from_secs(5)).unwrap();
            job.step(editor)
        },
        |timeout| {
            if first {
                first = false;
                entered.recv_timeout(Duration::from_secs(5)).unwrap();
            }
            if let Some(event) = events.next() {
                return Ok(Some(event));
            }
            if let Some(resume) = resume.take() {
                resume.send(()).unwrap();
            }
            std::thread::sleep(timeout);
            Ok(None)
        },
        |progress, canceled| {
            assert_eq!(progress, initial);
            assert_eq!(std::fs::read(&path).unwrap(), original);
            let mut terminal = Terminal::new(TestBackend::new(62, 14)).unwrap();
            terminal
                .draw(|frame| render::render_staging(frame, None, progress, canceled))
                .unwrap();
            let text: String = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(text.contains(if canceled {
                "Waiting for pending file I/O"
            } else {
                "═ Esc ═"
            }));
            frames.push(canceled);
            Ok(())
        },
        None,
    )
    .unwrap();
    assert!(matches!(result, Err(SaveError::Canceled)));
    assert_eq!(steps.load(Ordering::Relaxed), 1);
    assert_eq!(frames, [false, true, true]);
    ui.complete_save_staging(&mut pending, result);
    assert!(pending.is_none());
    assert!(ui.editor.document().is_dirty());
    assert!(!recovery_pending(&path).unwrap());
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), mtime);

    let mut expected = original;
    expected[0] = b'X';
    let saved = hiewbie::file::save_document(ui.editor.document_mut()).unwrap();
    ui.finish_save(Ok(hiewbie::file::SaveCommit::Replacement(saved)));
    assert_eq!(std::fs::read(&path).unwrap(), expected);
}

#[test]
fn slow_save_staging_reports_monotonic_frames_and_escape_after_progress_keeps_the_edit() {
    use hiewbie::file::{SaveError, recovery_pending};
    use hiewbie_core::MAX_READ_BYTES;
    use std::sync::mpsc;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("slow-staging.bin");
    let original: Vec<u8> = (0..4 * MAX_READ_BYTES + 3)
        .map(|index| (index % 253) as u8)
        .collect();
    std::fs::write(&path, &original).unwrap();
    let mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
    let document = Document::new(FileSource::open(&path).unwrap());
    let mut ui = Ui::new(Editor::new(document, false), "slow-staging.bin".into());
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "58");
    let mut pending = begin_test_save(&mut ui);
    stage_save(&mut ui, &mut pending);
    let synced = pending
        .as_mut()
        .unwrap()
        .sync_checkpoint(ui.editor.document());
    ui.complete_checkpoint_sync(&mut pending, synced);
    assert!(recovery_pending(&path).unwrap());

    // The event side releases one buffer at a time, then waits past the
    // frame interval so every completed step can be displayed.
    let (release, permit) = mpsc::channel::<()>();
    let (stepped, steps) = mpsc::channel::<()>();
    let job = pending.as_mut().unwrap();
    let mut job = staging::Job::Save(job);
    let initial = job.progress();
    let total = (4 * MAX_READ_BYTES + 3) as u64;
    assert_eq!(initial, staging::Progress::Save(0, total));
    let editor = &mut ui.editor;
    let mut released = 0;
    let mut canceled = false;
    let mut drained = false;
    let mut frames = Vec::new();
    let result = staging::with_events(
        initial,
        move || {
            permit.recv_timeout(Duration::from_secs(5)).unwrap();
            let progress = job.step(editor);
            stepped.send(()).unwrap();
            progress
        },
        |timeout| {
            if canceled {
                if !drained {
                    // The worker already waits in its third step. Let that
                    // step finish only after the cancellation frame.
                    drained = true;
                    release.send(()).unwrap();
                }
                std::thread::sleep(timeout);
                return Ok(None);
            }
            if released == 2 {
                canceled = true;
                return Ok(Some(Event::Key(KeyEvent::new(
                    KeyCode::Esc,
                    KeyModifiers::NONE,
                ))));
            }
            release.send(()).unwrap();
            steps.recv_timeout(Duration::from_secs(5)).unwrap();
            released += 1;
            std::thread::sleep(Duration::from_millis(60));
            Ok(None)
        },
        |progress, acknowledged| {
            assert_eq!(std::fs::read(&path).unwrap(), original);
            frames.push((progress, acknowledged));
            Ok(())
        },
        None,
    )
    .unwrap();
    assert!(matches!(result, Err(SaveError::Canceled)));
    let first = MAX_READ_BYTES as u64;
    assert_eq!(
        frames,
        [
            (staging::Progress::Save(first, total), false),
            (staging::Progress::Save(2 * first, total), false),
            (staging::Progress::Save(2 * first, total), true),
        ]
    );

    ui.complete_save_staging(&mut pending, result);
    assert!(pending.is_none());
    assert!(screen(&mut ui, 80, 25).contains("Save canceled. Pending edits retained."));
    assert!(!recovery_pending(&path).unwrap());
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), mtime);
    assert!(ui.editor.is_editing());
    assert!(ui.editor.document().is_dirty());
    assert_eq!(bytes(&mut ui)[0], 0x58);

    let mut expected = original;
    expected[0] = 0x58;
    let saved = hiewbie::file::save_document(ui.editor.document_mut()).unwrap();
    ui.finish_save(Ok(hiewbie::file::SaveCommit::Replacement(saved)));
    assert_eq!(std::fs::read(&path).unwrap(), expected);
}

#[test]
fn escape_after_import_stages_all_bytes_prevents_applying_the_snapshot() {
    use hiewbie::file::{BlockImport, ImportBudget, SaveError};

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("destination.bin");
    let input = directory.path().join("import.bin");
    std::fs::write(&path, b"AB").unwrap();
    std::fs::write(&input, b"CD").unwrap();
    let document = Document::new(FileSource::open(&path).unwrap());
    let mut ui = Ui::new(Editor::new(document, false), "destination.bin".into());
    key(&mut ui, KeyCode::Right);
    let cursor = ui.editor.cursor();
    let revision = ui.editor.document().revision().unwrap();
    let mut operation = BlockImport::prepare(
        &ui.editor,
        &input,
        FileOffset::new(0),
        None,
        BlockPlacement::Insert,
    )
    .unwrap();
    operation.start(&ImportBudget::default()).unwrap();
    ui.import_in_progress = true;
    let mut job = staging::Job::Import(&mut operation);
    let mut escape = Some(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
    let result = staging::with_events(
        job.progress(),
        || job.step(&mut ui.editor),
        |timeout| {
            if timeout.is_zero() {
                return Ok(escape.take());
            }
            std::thread::sleep(timeout);
            Ok(None)
        },
        |_, _| Ok(()),
        None,
    )
    .unwrap();
    assert!(matches!(result, Err(SaveError::Canceled)));
    assert!(operation.is_staged());
    assert!(revision.matches(ui.editor.document()));
    ui.complete_block_import(result.and_then(|()| operation.prepare_apply(&ui.editor)));
    assert!(!ui.import_in_progress);
    assert_eq!(ui.editor.cursor(), cursor);
    assert_eq!(bytes(&mut ui), b"AB");
    assert!(!ui.editor.is_editing());
    assert!(!ui.editor.document_mut().undo().unwrap());
    assert_eq!(std::fs::read(path).unwrap(), b"AB");
    assert_eq!(std::fs::read(input).unwrap(), b"CD");
}

#[test]
fn cancel_during_checkpoint_sync_redraws_joins_and_retains_the_current_edit() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("checkpoint.bin");
    std::fs::write(&path, b"old bytes").unwrap();
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    let document = Document::new(FileSource::open(&path).unwrap());
    let mut ui = Ui::new(Editor::new(document, false), "checkpoint.bin".into());
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "4E");
    let mut pending = begin_test_save(&mut ui);
    stage_save(&mut ui, &mut pending);
    assert_eq!(pending.as_ref().unwrap().progress(), (0, 9));
    assert!(screen(&mut ui, 80, 25).contains("Syncing recovery checkpoint"));

    let (release, parked) = std::sync::mpsc::channel();
    let mut release = Some(release);
    let mut events = [
        Event::Resize(62, 14),
        Event::Key(KeyEvent::new_with_kind(
            KeyCode::Esc,
            KeyModifiers::NONE,
            KeyEventKind::Release,
        )),
        Event::Key(KeyEvent::new(KeyCode::Char('B'), KeyModifiers::NONE)),
        Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
        Event::Resize(53, 12),
    ]
    .into_iter();
    let mut redraws = Vec::new();
    let job = pending.as_mut().unwrap();
    let document = ui.editor.document();
    let outcome = save::prepare_with_events(
        move || {
            parked.recv_timeout(Duration::from_secs(5)).unwrap();
            job.sync_checkpoint(document)
        },
        |timeout| {
            if let Some(event) = events.next() {
                assert!(!timeout.is_zero());
                assert_eq!(std::fs::read(&path).unwrap(), b"old bytes");
                assert!(!hiewbie::file::recovery_pending(&path).unwrap());
                return Ok(Some(event));
            }
            if let Some(release) = release.take() {
                release.send(()).unwrap();
            }
            std::thread::sleep(timeout);
            Ok(None)
        },
        |canceled| {
            let mut terminal = Terminal::new(TestBackend::new(62, 14)).unwrap();
            terminal
                .draw(|frame| render::render_syncing_checkpoint(frame, None, canceled))
                .unwrap();
            let text: String = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(text.contains(if canceled {
                "Waiting for checkpoint I/O"
            } else {
                "Syncing recovery checkpoint"
            }));
            redraws.push(canceled);
            Ok(())
        },
        None,
    )
    .unwrap();
    assert_eq!(redraws, [false, true, true]);
    assert!(matches!(outcome, Err(SaveError::Canceled)));
    assert!(hiewbie::file::recovery_pending(&path).unwrap());
    ui.complete_checkpoint_sync(&mut pending, outcome);
    assert!(pending.is_none());
    assert!(ui.save_display.is_none());
    assert!(ui.editor.is_editing());
    assert!(ui.editor.document().is_dirty());
    assert!(!hiewbie::file::recovery_pending(&path).unwrap());
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    assert_eq!(std::fs::read(&path).unwrap(), b"old bytes");
    assert_eq!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        modified
    );

    let read_byte = |ui: &mut Ui<FileSource>| {
        let mut byte = [0];
        ui.editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut byte)
            .unwrap();
        byte[0]
    };
    assert_eq!(read_byte(&mut ui), b'N');
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(read_byte(&mut ui), b'o');
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(read_byte(&mut ui), b'N');
    let saved = hiewbie::file::save_document(ui.editor.document_mut()).unwrap();
    ui.finish_save(Ok(hiewbie::file::SaveCommit::Replacement(saved)));
    assert_eq!(std::fs::read(&path).unwrap(), b"Nld bytes");
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn terminal_io_failure_joins_the_finishing_save() {
    let (release, stalled) = std::sync::mpsc::channel();
    let finished = std::sync::atomic::AtomicBool::new(false);
    let finished_on_worker = &finished;
    let mut deferred = save::DeferredInputs::default();
    deferred.defer(InputEvent::Terminal(Event::Key(KeyEvent::new(
        KeyCode::Char('g'),
        KeyModifiers::CONTROL,
    ))));
    let error = save::commit_with_events(
        move |_| {
            stalled.recv_timeout(Duration::from_secs(5)).unwrap();
            finished_on_worker.store(true, std::sync::atomic::Ordering::Relaxed);
            Err::<(), _>(SaveError::Unsupported("injected commit failure"))
        },
        |_| {
            release.send(()).unwrap();
            Err(io::Error::other("terminal disconnected"))
        },
        |_| unreachable!("no resize arrived"),
        &mut deferred,
        None,
    )
    .err()
    .unwrap();
    assert_eq!(error.to_string(), "terminal disconnected");
    assert!(finished.load(std::sync::atomic::Ordering::Relaxed));
    assert!(deferred.is_empty());
}

#[test]
fn verified_replacement_reports_recovery_cleanup_without_claiming_a_failed_write() {
    let mut ui = ui(b"original");
    key(&mut ui, KeyCode::F(3));
    ui.save_failed(SaveError::ReplacedButRecoveryCleanupFailed(
        io::Error::other("test cleanup refusal"),
    ));
    assert!(ui.reopen_required);
    let screen = screen(&mut ui, 80, 25);
    assert!(screen.contains("File saved and verified. Recovery record remains."));
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::Exit);
}

#[test]
fn bookmarks_restore_hex_viewport_and_show_the_active_slot_in_each_title() {
    let mut ui = ui(&[b'A'; 0x700]);
    ui.dispatch(Command::Goto(FileOffset::new(0x221)));
    ui.top = 0x200;
    let original = screen(&mut ui, 80, 25);
    assert!(original.lines().nth(1).unwrap().contains("00000200:"));
    assert_eq!(
        ui.key(KeyEvent::new(KeyCode::Char('+'), KeyModifiers::SHIFT)),
        UiAction::Continue
    );
    ui.dispatch(Command::Goto(FileOffset::new(0)));
    assert!(screen(&mut ui, 80, 25).contains("↓FRO ♦-------                  00000000"));
    ui.key(KeyEvent::new(KeyCode::Char('1'), KeyModifiers::ALT));
    let restored = screen(&mut ui, 80, 25);
    assert!(restored.contains("↓FRO ♦-------                  00000221"));
    assert_eq!(restored.lines().nth(1), original.lines().nth(1));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x221));

    for mode in [ViewMode::Text, ViewMode::Code] {
        ui.dispatch(Command::SetMode(mode));
        let view = screen(&mut ui, 80, 25);
        assert!(view.lines().next().unwrap().contains("↓FRO --------"));
        key(&mut ui, KeyCode::Char('+'));
        assert!(
            screen(&mut ui, 80, 25)
                .lines()
                .next()
                .unwrap()
                .contains("↓FRO ♦-------")
        );
    }
    ui.key(KeyEvent::new(KeyCode::Char('0'), KeyModifiers::ALT));
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    assert!(screen(&mut ui, 80, 25).contains("↓FRO --------"));
    assert_eq!(bytes(&mut ui), [b'A'; 0x700]);
}

#[test]
fn text_bookmark_restores_horizontal_scroll_under_the_current_wrap_setting() {
    let mut ui = ui(b"0123456789 ABCDEFGHIJ
0123456789 second row
");
    ui.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut ui, 80, 25);
    if ui.text.horizontal().is_none() {
        key(&mut ui, KeyCode::F(2));
    }
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Char('+'));
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Char('-'));
    assert_eq!(ui.text.horizontal(), Some(2));
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .starts_with("↑2345")
    );
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::Char('-'));
    assert_eq!(ui.text.horizontal(), None);
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .starts_with("↑0123")
    );
}

#[test]
fn modes_share_cursor_and_read_only_cannot_begin_editing() {
    let mut ui = ui(b"0123456789");
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    key(&mut ui, KeyCode::F(4));
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    let editor = Editor::new(Document::new(MemorySource::new(b"ABC".to_vec())), true);
    let mut read_only = Ui::new(editor, "read-only".into());
    key(&mut read_only, KeyCode::F(3));
    let view = screen(&mut read_only, 80, 25);
    assert!(view.contains("↓FRO --------"));
    assert!(view.contains("the document is open read-only"));
    type_text(&mut read_only, "ff");
    assert!(!read_only.editor.is_editing());
    assert_eq!(bytes(&mut read_only), b"ABC");
    read_only.recovery_on_open = true;
    key(&mut read_only, KeyCode::F(3));
    assert_eq!(read_only.review_requested, Some(unfinished::Attempt::Edit));
    assert!(!read_only.editor.is_editing());
    assert_eq!(bytes(&mut read_only), b"ABC");
}

#[test]
fn byte_restore_keys_preserve_other_edits_and_support_undo_redo() {
    let mut ui = ui(&[0x11, 0x22, 0x33]);
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "AA");
    key(&mut ui, KeyCode::Left);
    key(&mut ui, KeyCode::Left);
    type_text(&mut ui, "BBCC");
    key(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::Char('f'));
    key(&mut ui, KeyCode::F(3));
    assert_eq!(ui.pending_nibble, None);
    assert_eq!(bytes(&mut ui), [0x11, 0xCC, 0x33]);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert!(ui.editor.document().is_dirty());
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), [0xBB, 0xCC, 0x33]);
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(bytes(&mut ui), [0x11, 0xCC, 0x33]);

    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Char('a'));
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.pending_nibble, None);
    assert_eq!(bytes(&mut ui), [0x11, 0x22, 0xA3]);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert!(ui.hex_caret_on_low_digit());
    assert!(ui.editor.document().is_dirty());
    assert!(ui.editor.is_editing());
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), [0x11, 0xCC, 0x33]);
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(bytes(&mut ui), [0x11, 0x22, 0xA3]);
    key(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(bytes(&mut ui), [0x11, 0x22, 0xA3]);
}

#[test]
fn title_cuts_a_long_name_like_hiew() {
    // HIEW 8.63 at 80x25 and 100x35 (#667): a name shows in full up to two
    // cells short of the status, and a longer one ends with a mark there.
    for (width, length, expected) in [
        (80, 15, "nnnnnnnnnnn.bin  ↓FRO"),
        (80, 16, "nnnnnnnnnnnn.b►  ↓FRO"),
        (80, 17, "nnnnnnnnnnnnn.►  ↓FRO"),
        (80, 30, "nnnnnnnnnnnnnn►  ↓FRO"),
        (100, 35, "nnnnnnnnnnnnnnnnnnnnnnnnnnnnnnn.bin  ↓FRO"),
        (100, 36, "nnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnn.b►  ↓FRO"),
        (100, 45, "nnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnn►  ↓FRO"),
    ] {
        let name = format!("{}.bin", "n".repeat(length - 4));
        let document = Document::new(MemorySource::new(vec![0x90; 64]));
        let mut ui = Ui::new(
            Editor::new(document, false),
            Path::new("folder").join(name).into_os_string(),
        );
        let title = screen(&mut ui, width, 25)
            .lines()
            .next()
            .unwrap()
            .to_owned();
        assert_eq!(
            title
                .chars()
                .skip(5)
                .collect::<String>()
                .split_once("FRO")
                .unwrap()
                .0,
            expected.strip_suffix("FRO").unwrap(),
            "{width} {length}"
        );
    }
}

#[test]
fn caret_returns_to_its_cell_after_help_in_edit_search_and_goto() {
    // HIEW 8.63 console reports at 80x25 and 100x35: the caret is hidden in
    // Hex view and while Help covers the screen, and it returns to the same
    // cell. Goto ignores F1 in HIEW; hiewbie opens Help there as well.
    let original = vec![0x90; 1800];
    for (width, height, search) in [(80, 25, (13, 13)), (100, 35, (23, 18))] {
        for (opening, caret) in [
            (&[KeyCode::F(3)][..], (13, 1)),
            (&[KeyCode::Enter, KeyCode::F(3)], (12, 1)),
            (&[KeyCode::F(7)], search),
            (&[KeyCode::F(5)], (1, 1)),
        ] {
            let mut ui = ui(&original);
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| ui.render(frame)).unwrap();
            assert!(!terminal.backend().cursor_visible());
            for &code in opening {
                key(&mut ui, code);
            }
            terminal.draw(|frame| ui.render(frame)).unwrap();
            assert!(terminal.backend().cursor_visible(), "{opening:?}");
            terminal.backend_mut().assert_cursor_position(caret);
            let before = terminal.backend().buffer().clone();
            key(&mut ui, KeyCode::F(1));
            terminal.draw(|frame| ui.render(frame)).unwrap();
            assert!(!terminal.backend().cursor_visible(), "{opening:?}");
            key(&mut ui, KeyCode::Esc);
            terminal.draw(|frame| ui.render(frame)).unwrap();
            assert!(terminal.backend().cursor_visible(), "{opening:?}");
            terminal.backend_mut().assert_cursor_position(caret);
            assert_eq!(terminal.backend().buffer(), &before);
            key(&mut ui, KeyCode::Esc);
            terminal.draw(|frame| ui.render(frame)).unwrap();
            assert!(!terminal.backend().cursor_visible(), "{opening:?}");
            assert_unchanged(&mut ui, &original);
        }
    }
}

#[test]
fn search_dims_the_document_under_its_shadow_and_grays_inactive_captions() {
    use ratatui::style::Color;

    // HIEW 8.63 at 80x25 keeps the glyphs under the two-field Search shadow
    // in color 03h and draws blank and inactive captions in color 37h.
    let original = vec![0x90; 1800];
    let mut ui = ui(&original);
    let view = screen_cells(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(7));
    let search = screen_cells(&mut ui, 80, 25);
    let shadow = (4..79)
        .map(|x| (x, 16))
        .chain((10..16).flat_map(|y| [(77, y), (78, y)]));
    for (x, y) in shadow {
        let (before, after) = (&view[(x, y)], &search[(x, y)]);
        assert_eq!(after.symbol(), before.symbol(), "({x}, {y})");
        assert_eq!(after.bg, Color::Black, "({x}, {y})");
        let dimmed = match before.fg {
            Color::LightCyan => Color::Cyan,
            color => color,
        };
        assert_eq!(after.fg, dimmed, "({x}, {y})");
    }
    assert_eq!(search[(13, 16)].symbol(), "9");
    assert_eq!(search[(13, 16)].fg, Color::Cyan);
    assert_eq!(search[(3, 16)].bg, view[(3, 16)].bg);
    for (slot, color) in [
        (1, Color::Black),
        (2, Color::Black),
        (4, Color::Black),
        (5, Color::Gray),
        // The encoding of typed text, where HIEW has a gray Even (H01-09).
        (6, Color::Black),
        (7, Color::Black),
        // Hiewbie's own GoStop and Bytes (FK-59).
        (8, Color::Gray),
        (9, Color::Black),
    ] {
        for x in (slot - 1) * 8 + 2..slot * 8 {
            assert_eq!(search[(x, 24)].fg, color, "F{slot} at {x}");
            assert_eq!(search[(x, 24)].bg, Color::Cyan, "F{slot} at {x}");
        }
    }
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen_cells(&mut ui, 80, 25), view);
    assert_unchanged(&mut ui, &original);
}

#[test]
fn dialog_shadows_keep_the_document_glyphs() {
    use ratatui::style::Color;

    // HIEW 8.63 at 80x25 clears two columns right of each frame and one row
    // below it. The shadow beyond that keeps the document glyphs, dimmed.
    let original = vec![0x90; 1800];
    for event in [
        KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE),
        KeyEvent::new(KeyCode::F(4), KeyModifiers::NONE),
        KeyEvent::new(KeyCode::F(9), KeyModifiers::SHIFT),
        KeyEvent::new(KeyCode::F(11), KeyModifiers::SHIFT),
    ] {
        let mut ui = ui(&original);
        let view = screen_cells(&mut ui, 80, 25);
        ui.key(event);
        let dialog = screen_cells(&mut ui, 80, 25);
        let symbol = |x: u16, y: u16| dialog[(x, y)].symbol().to_owned();
        let (top, left) = (1..23)
            .find_map(|y| (0..80).find(|&x| symbol(x, y) == "╔").map(|x| (y, x)))
            .unwrap_or_else(|| panic!("{event:?} opened no frame"));
        let right = (left..80).find(|&x| symbol(x, top) == "╗").unwrap();
        let bottom = (top..23).find(|&y| symbol(left, y) == "╚").unwrap();
        // The surface extends two columns and one row past the frame.
        let (surface_right, surface_bottom) = (right + 3, bottom + 2);
        let shadow = (surface_right..surface_right + 2)
            .flat_map(|x| (top..=surface_bottom).map(move |y| (x, y)))
            .chain((left..surface_right).map(|x| (x, surface_bottom)))
            .filter(|&(x, y)| x < 80 && y < 24);
        let mut checked = 0;
        for (x, y) in shadow {
            let (before, after) = (&view[(x, y)], &dialog[(x, y)]);
            assert_eq!(after.symbol(), before.symbol(), "{event:?} ({x}, {y})");
            assert_eq!(after.bg, Color::Black, "{event:?} ({x}, {y})");
            let dimmed = match before.fg {
                Color::LightCyan => Color::Cyan,
                Color::White => Color::Gray,
                color => color,
            };
            assert_eq!(after.fg, dimmed, "{event:?} ({x}, {y})");
            checked += 1;
        }
        assert!(checked > 0, "{event:?}");
        assert_unchanged(&mut ui, &original);
    }
}

#[test]
fn byte_chart_dims_the_text_under_its_shadow() {
    use ratatui::style::Color;

    // HIEW 8.63 at 80x25 and 100x35 (#920): Text F8 F9 keeps the Text glyphs
    // under the chart shadow in 03h, two columns right and one row below.
    let original =
        b"Line 01 abcdefghijklmnopqrstuvwxyz 0123456789 Line 01 abcdefghijklmnopqrstuvwxyz\n"
            .repeat(30);
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = ui(&original);
        ui.dispatch(Command::SetMode(ViewMode::Text));
        let view = screen_cells(&mut ui, width, height);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(9));
        let chart = screen_cells(&mut ui, width, height);
        let symbol = |x: u16, y: u16| chart[(x, y)].symbol().to_owned();
        let (top, left) = (1..height - 1)
            .find_map(|y| (0..width).find(|&x| symbol(x, y) == "╔").map(|x| (y, x)))
            .expect("the byte chart opened");
        let right = (left..width).find(|&x| symbol(x, top) == "╗").unwrap();
        let bottom = (top..height - 1).find(|&y| symbol(left, y) == "╚").unwrap();
        let (surface_right, surface_bottom) = (right + 3, bottom + 2);
        let shadow = (surface_right..surface_right + 2)
            .flat_map(|x| (top..=surface_bottom).map(move |y| (x, y)))
            .chain((left..surface_right).map(|x| (x, surface_bottom)));
        let mut checked = 0;
        for (x, y) in shadow.filter(|&(x, y)| x < width && y < height - 1) {
            let (before, after) = (&view[(x, y)], &chart[(x, y)]);
            assert_eq!(
                after.symbol(),
                before.symbol(),
                "{width}x{height} ({x}, {y})"
            );
            assert_eq!(before.fg, Color::LightCyan, "{width}x{height} ({x}, {y})");
            assert_eq!(
                (after.fg, after.bg),
                (Color::Cyan, Color::Black),
                "{width}x{height} ({x}, {y})"
            );
            checked += 1;
        }
        assert!(checked > 40, "{width}x{height}");
        assert_unchanged(&mut ui, &original);
    }
}

#[test]
fn mode_and_search_dialogs_center_on_the_middle_row() {
    let mut ui = ui(b"0123456789");
    let sizes = [(80, 24), (80, 25), (81, 26), (100, 34), (160, 50)];
    for (key_code, columns) in [
        (KeyCode::F(4), [27, 27, 28, 37, 67]),
        (KeyCode::F(7), [4, 4, 5, 14, 44]),
    ] {
        key(&mut ui, key_code);
        for ((width, height), column) in sizes.into_iter().zip(columns) {
            let frame = screen(&mut ui, width, height);
            let top = usize::from(height / 2 - 2);
            for (row, corner) in [(top, '╔'), (top + 4, '╚')] {
                assert_eq!(
                    frame.lines().nth(row).unwrap().chars().nth(column),
                    Some(corner),
                    "{key_code:?} at {width}x{height}, row {row}",
                );
            }
        }
        key(&mut ui, KeyCode::Esc);
    }
}

#[test]
fn mode_picker_cancels_and_restores_the_binary_offset_after_text() {
    let mut ui = ui(b"0123456789");
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::F(4));
    assert!(matches!(ui.dialog, Some(Dialog::Mode(_))));
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    let output = screen(&mut ui, 80, 25);
    let popup = output
        .lines()
        .skip(10)
        .take(5)
        .map(|line| line.chars().skip(27).take(25).collect::<String>())
        .collect::<Vec<_>>();
    assert_eq!(
        popup,
        [
            "╔═════ Select mode ═════╗".into(),
            "║         Text          ║".into(),
            "║         Hex           ║".into(),
            "║         Decode        ║".into(),
            format!("╚{}╝", "═".repeat(23)),
        ]
    );
    for modifier in [
        KeyModifiers::ALT,
        KeyModifiers::SHIFT,
        KeyModifiers::CONTROL,
        KeyModifiers::SUPER,
    ] {
        assert_eq!(
            ui.key(KeyEvent::new(KeyCode::Esc, modifier)),
            UiAction::Continue
        );
        assert_eq!(screen(&mut ui, 80, 25), output);
    }
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::Continue);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.mode(), ViewMode::Hex);

    key(&mut ui, KeyCode::F(4));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .next()
            .unwrap()
            .contains("a32")
    );
    key(&mut ui, KeyCode::F(4));
    assert!(matches!(
        ui.dialog,
        Some(Dialog::Mode(ModePicker {
            selected: ModeChoice::Code,
            ..
        }))
    ));
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);

    key(&mut ui, KeyCode::F(4));
    for (width, height) in [(23, 5), (40, 10), (80, 25)] {
        let output = screen(&mut ui, width, height);
        assert!(output.contains("Select mode"));
        assert!(output.contains("Hex"));
        assert!(!output.contains("unavailable"));
    }
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert_eq!(bytes(&mut ui), b"0123456789");
    assert!(!ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(4));
    assert!(matches!(ui.dialog, Some(Dialog::Integer(_))));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.editor.is_editing());
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert_eq!(bytes(&mut ui), b"0123456789");
}

#[test]
fn integer_bit_panel_restores_focus_and_stages_only_on_update() {
    let original = [1, 2, 3, 4, 5, 6, 7, 8, 9];
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('A'));
    key(&mut ui, KeyCode::F(5));

    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let caret = terminal.get_cursor_position().unwrap();
    let field = &terminal.backend().buffer()[(caret.x, caret.y)];
    assert_eq!(field.symbol(), "0");
    assert_eq!(field.bg, ratatui::style::Color::Gray);
    let initial = screen(&mut ui, 80, 25);
    assert!(initial.contains("00000010 10100001 ▌ 02A1"));
    assert!(initial.contains('╔') && initial.contains('╝'));
    assert!(initial.contains("Not") && initial.contains("Update"));
    let at = |ui: &mut Ui<MemorySource>, terminal: &mut Terminal<TestBackend>| {
        terminal.draw(|frame| ui.render(frame)).unwrap();
        terminal.get_cursor_position().unwrap().x - caret.x
    };

    key(&mut ui, KeyCode::F(2));
    assert!(screen(&mut ui, 80, 25).contains("▌ 82A1"));
    assert_eq!(at(&mut ui, &mut terminal), 1);
    assert!(!ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::Left);
    key(&mut ui, KeyCode::F(3));
    assert!(screen(&mut ui, 80, 25).contains("▌ 02A1"));
    assert_eq!(at(&mut ui, &mut terminal), 1);
    key(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::Backspace);
    assert!(screen(&mut ui, 80, 25).contains("▌ 02A1"));
    assert_eq!(at(&mut ui, &mut terminal), 0);
    key(&mut ui, KeyCode::F(2));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let initial_caret = terminal.get_cursor_position().unwrap();
    assert_eq!(initial_caret.x, caret.x + 1);
    key(&mut ui, KeyCode::F(1));
    assert!(!ui.has_input_caret());
    assert!(screen(&mut ui, 80, 25).contains("[BitsEdit]"));
    key(&mut ui, KeyCode::Esc);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap(), initial_caret);
    assert!(screen(&mut ui, 80, 25).contains("▌ 82A1"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.pending_nibble, Some(10));
    assert!(ui.has_input_caret());
    assert_eq!(bytes(&mut ui), original);

    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::F(2));
    assert!(screen(&mut ui, 80, 25).contains("▌ 840302A1"));
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Continue);
    assert_eq!(bytes(&mut ui), [0xa1, 2, 3, 0x84, 5, 6, 7, 8, 9]);
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));
    assert!(ui.pending_nibble.is_none());
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), original);
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(bytes(&mut ui), [0xa1, 2, 3, 0x84, 5, 6, 7, 8, 9]);
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
}

#[test]
fn integer_help_runs_bit_actions_and_value_update_without_saving() {
    let fixture = [0x01, 2, 3, 4, 5, 6, 7, 8];
    let mut physical = ui(&fixture);
    let mut fallback = ui(&fixture);
    for terminal in [&mut physical, &mut fallback] {
        key(terminal, KeyCode::F(3));
        type_text(terminal, "9");
        key(terminal, KeyCode::F(4));
    }

    let run_help = |terminal: &mut Ui<MemorySource>, selection, expected: &str| {
        key(terminal, KeyCode::F(1));
        for _ in 0..selection {
            key(terminal, KeyCode::Down);
        }
        assert!(screen(terminal, 100, 25).contains(expected));
        terminal.key(KeyEvent::new_with_kind(
            KeyCode::Char(' '),
            KeyModifiers::NONE,
            ratatui::crossterm::event::KeyEventKind::Repeat,
        ));
        assert!(!terminal.has_input_caret());
        assert_eq!(key(terminal, KeyCode::Char(' ')), UiAction::Continue);
    };

    for (slot, choice, description) in [
        (2, 2, "Invert the selected bit"),
        (3, 3, "Restore the selected bit"),
        (2, 2, "Invert the selected bit"),
        (9, 4, "Apply the bits to the pending edit"),
    ] {
        key(&mut physical, KeyCode::F(slot));
        run_help(&mut fallback, choice, description);
        assert_eq!(screen(&mut fallback, 80, 25), screen(&mut physical, 80, 25),);
        assert_eq!(fallback.pending_nibble, physical.pending_nibble);
        assert!(fallback.editor.is_editing());
        assert_eq!(bytes(&mut fallback), bytes(&mut physical));
    }
    assert_eq!(bytes(&mut fallback), [0x31, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(fallback.editor.document().generation(), 1);

    for terminal in [&mut physical, &mut fallback] {
        terminal.key(KeyEvent::new(KeyCode::F(3), KeyModifiers::ALT));
        terminal.paste("FE");
    }
    // HIEW's value field has no Help; Ctrl+S applies it like Enter.
    key(&mut physical, KeyCode::Enter);
    assert_eq!(key(&mut fallback, KeyCode::F(1)), UiAction::Continue);
    assert!(fallback.active_help().is_none());
    control(&mut fallback, KeyCode::Char('s'));
    assert_eq!(bytes(&mut fallback), [0x31, 0xfe, 0, 0, 0, 6, 7, 8]);
    assert_eq!(bytes(&mut fallback), bytes(&mut physical));
    assert_eq!(fallback.editor.document().generation(), 2);
    assert!(fallback.editor.is_editing());
    assert!(fallback.dialog.is_none());
    control(&mut fallback, KeyCode::Char('z'));
    assert_eq!(bytes(&mut fallback), [0x31, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(key(&mut fallback, KeyCode::F(9)), UiAction::Save);
}

#[test]
fn typed_integer_edit_rejects_bad_input_preserves_nibble_and_keeps_hex_context() {
    let original = [0xa5; 10];
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(4));
    assert!(matches!(ui.dialog, Some(Dialog::Mode(_))));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('F'));
    control(&mut ui, KeyCode::Char('t'));
    let choices = screen(&mut ui, 80, 25);
    assert!(choices.contains("5 Qword value"));
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[Integer edit]"));
    key(&mut ui, KeyCode::Char('5'));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(screen(&mut ui, 80, 25), choices);
    assert_eq!(ui.pending_nibble, Some(15));
    key(&mut ui, KeyCode::Char('4'));
    // The pending high digit F is part of the first byte.
    assert!(screen(&mut ui, 80, 25).contains("A5A5A5F5"));
    let generation = ui.editor.document().generation();
    type_text(&mut ui, "100000000");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("value does not fit the selected width"));
    assert_eq!(ui.editor.document().generation(), generation);
    assert_eq!(ui.pending_nibble, Some(15));
    // HIEW's value field has no Help.
    key(&mut ui, KeyCode::F(1));
    assert!(ui.active_help().is_none());
    assert!(screen(&mut ui, 80, 25).contains("100000000"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.pending_nibble, Some(15));
    assert_eq!(bytes(&mut ui), original);

    ui.key(KeyEvent::new(KeyCode::F(3), KeyModifiers::ALT));
    assert!(screen(&mut ui, 80, 25).contains("║ A5A5A5F5░░░ ║"));
    key(&mut ui, KeyCode::Esc);
    ui.key(KeyEvent::new(KeyCode::F(4), KeyModifiers::ALT));
    assert!(screen(&mut ui, 80, 25).contains("║ A5A5A5A5A5A5A5F5░░░░░░ ║"));
    type_text(&mut ui, "-9223372036854775808t");
    control(&mut ui, KeyCode::Char('s'));
    assert_eq!(bytes(&mut ui), [0, 0, 0, 0, 0, 0, 0, 0x80, 0xa5, 0xa5]);

    ui.dispatch(Command::Goto(FileOffset::new(3)));
    key(&mut ui, KeyCode::Char('A'));
    ui.key(KeyEvent::new(KeyCode::F(4), KeyModifiers::ALT));
    assert!(ui.dialog.is_none());
    assert!(screen(&mut ui, 80, 25).contains("exceeds document length"));
    assert_eq!(ui.pending_nibble, Some(10));

    key(&mut ui, KeyCode::Esc);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    key(&mut ui, KeyCode::F(3));
    // Decode edit opens the bit editors as HIEW does (FK-21).
    key(&mut ui, KeyCode::F(4));
    assert!(matches!(ui.dialog, Some(Dialog::Integer(_))));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn typed_integer_field_pastes_safely_and_recalls_only_the_same_width() {
    let original = [0xa5; 10];
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('F'));
    let dword = KeyEvent::new(KeyCode::F(3), KeyModifiers::ALT);
    ui.key(dword);
    ui.paste("1A");
    ui.paste("2\r\x1b[21~");
    assert!(screen(&mut ui, 80, 25).contains("Paste contains control characters"));
    // HIEW's value field has no Help, so F1 leaves the draft in place.
    key(&mut ui, KeyCode::F(1));
    assert!(ui.active_help().is_none());
    assert!(ui.has_input_caret());
    assert_eq!(bytes(&mut ui), original);
    assert_eq!(ui.pending_nibble, Some(0xf));
    key(&mut ui, KeyCode::Enter);
    let mut updated = original;
    updated[..4].copy_from_slice(&0x1a_u32.to_le_bytes());
    assert_eq!(bytes(&mut ui), updated);

    assert_eq!(ui.editor.cursor().get(), 4);
    ui.dispatch(Command::Goto(FileOffset::new(0)));
    ui.key(KeyEvent::new(KeyCode::F(4), KeyModifiers::ALT));
    key(&mut ui, KeyCode::PageDown);
    assert!(ui.has_input_caret());
    key(&mut ui, KeyCode::Esc);

    ui.key(dword);
    type_text(&mut ui, "2");
    key(&mut ui, KeyCode::PageDown);
    assert!(!ui.has_input_caret());
    assert!(screen(&mut ui, 80, 25).contains("History"));
    key(&mut ui, KeyCode::Enter);
    assert!(ui.has_input_caret());
    assert!(screen(&mut ui, 80, 25).contains("1A"));
    assert_eq!(bytes(&mut ui), updated);
    key(&mut ui, KeyCode::Esc);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn numeric_prompt_help_and_footer_keep_document_edit_commands_inactive() {
    for (kind, title, action_text) in [
        (
            PromptKind::Goto,
            "[StringEdit]",
            "Resolve the address and move the cursor",
        ),
        (
            PromptKind::RawBase,
            "[StringEdit]",
            "Set the raw base address",
        ),
    ] {
        let mut ui = ui(b"ABCD");
        key(&mut ui, KeyCode::F(3));
        type_text(&mut ui, "B");
        assert_eq!(ui.pending_nibble, Some(0xb));
        ui.open_prompt(kind);
        type_text(&mut ui, "12");
        key(&mut ui, KeyCode::Left);
        let width = 80;
        let height = 25;
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let caret = terminal.get_cursor_position().unwrap();
        let draft = screen(&mut ui, width, height);
        let footer = draft.lines().last().unwrap();
        assert!(footer.contains("Help"));
        for label in ["Undo", "Xor", "Update", "Trunc"] {
            assert!(!footer.contains(label), "{kind:?}: {footer}");
        }
        for slot in [2, 3, 8, 9, 10] {
            assert_eq!(key(&mut ui, KeyCode::F(slot)), UiAction::Continue);
        }
        assert_eq!(screen(&mut ui, width, height), draft);
        key(&mut ui, KeyCode::F(1));
        let help = screen(&mut ui, width, height);
        assert!(help.contains(title) && help.contains(action_text), "{help}");
        ui.paste("C\r");
        key(&mut ui, KeyCode::Enter);
        assert_eq!(screen(&mut ui, width, height), draft);
        control(&mut ui, KeyCode::Char('g'));
        assert_eq!(screen(&mut ui, width, height), help);
        key(&mut ui, KeyCode::Esc);
        terminal.draw(|frame| ui.render(frame)).unwrap();
        assert_eq!(terminal.get_cursor_position().unwrap(), caret);
        key(&mut ui, KeyCode::Backspace);
        assert!(matches!(ui.dialog, Some(Dialog::Input(ref input)) if input.input.text() == "2"));
        key(&mut ui, KeyCode::Esc);
        assert!(ui.editor.is_editing());
        assert_eq!(ui.pending_nibble, Some(0xb));
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        assert_eq!(bytes(&mut ui), b"ABCD");
    }
}

#[test]
fn contextual_help_routes_keep_the_same_prompt_and_pending_edit() {
    enum Context {
        Calculator,
        ReadBlock,
        SaveCopy,
        IntegerChoice,
    }

    for (context, title) in [
        (Context::Calculator, "[Calculator]"),
        (Context::ReadBlock, "[Read block]"),
        (Context::SaveCopy, "[StringEdit]"),
        (Context::IntegerChoice, "[Integer edit]"),
    ] {
        let mut view = ui(b"ABCDEFGH");
        if !matches!(context, Context::ReadBlock) {
            key(&mut view, KeyCode::F(3));
            type_text(&mut view, "B");
        }
        match context {
            Context::Calculator => {
                view.dispatch(Command::OpenCalculator);
                type_text(&mut view, "12+3");
                key(&mut view, KeyCode::Left);
            }
            Context::ReadBlock => {
                view.dispatch(Command::OpenBlockImport);
                type_text(&mut view, "input.bin");
                key(&mut view, KeyCode::Left);
            }
            Context::SaveCopy => {
                view.dispatch(Command::SaveCopy);
                type_text(&mut view, "copy.bin");
                key(&mut view, KeyCode::Left);
            }
            Context::IntegerChoice => {
                control(&mut view, KeyCode::Char('t'));
                key(&mut view, KeyCode::Down);
            }
        }
        let pending = view.pending_nibble;
        let original = bytes(&mut view);
        let generation = view.editor.document().generation();
        let before = screen(&mut view, 100, 30);
        assert!(before.lines().last().unwrap().contains("Help"), "{title}");
        key(&mut view, KeyCode::F(1));
        let physical = screen(&mut view, 100, 30);
        assert!(physical.contains(title), "{title}: {physical}");
        key(&mut view, KeyCode::Enter);
        assert_eq!(screen(&mut view, 100, 30), before, "{title}");

        control(&mut view, KeyCode::Char('g'));
        assert_eq!(screen(&mut view, 100, 30), physical, "{title}");
        view.paste("rejected\r\x1b[21~");
        key(&mut view, KeyCode::Esc);
        assert_eq!(screen(&mut view, 100, 30), before, "{title}");
        assert_eq!(view.pending_nibble, pending, "{title}");
        assert_eq!(view.editor.cursor(), FileOffset::new(0), "{title}");
        assert_eq!(view.editor.document().generation(), generation, "{title}");
        assert_eq!(bytes(&mut view), original, "{title}");
    }
}

#[test]
fn resize_question_and_unbound_extension_keep_pending_edit_input() {
    let mut ui = ui(b"ABCD");
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "B");
    key(&mut ui, KeyCode::F(11));
    control(&mut ui, KeyCode::Char('n'));
    assert!(ui.dialog.is_none());
    assert_eq!(ui.pending_nibble, Some(0xb));
    key(&mut ui, KeyCode::F(10));
    let prompt = screen(&mut ui, 100, 30);
    assert!(!prompt.lines().last().unwrap().contains("Help"));
    // HIEW's question has no Help; only Y, N and Esc answer it (FK-26).
    control(&mut ui, KeyCode::Char('g'));
    assert_eq!(key(&mut ui, KeyCode::F(1)), UiAction::Continue);
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    assert_eq!(screen(&mut ui, 100, 30), prompt);
    assert!(ui.active_help().is_none());
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.pending_nibble, Some(0xb));
    assert_eq!(bytes(&mut ui), b"ABCD");
    assert!(ui.dialog.is_none());
}

#[test]
fn goto_field_preserves_accepted_history_and_nested_caret() {
    let raw = [0x90; 64];
    let mut ui = ui(&raw);
    for value in ["8", "9"] {
        key(&mut ui, KeyCode::F(5));
        type_text(&mut ui, value);
        key(&mut ui, KeyCode::Enter);
    }
    assert_eq!(ui.editor.cursor(), FileOffset::new(9));
    key(&mut ui, KeyCode::F(5));
    assert!(matches!(&ui.dialog, Some(Dialog::Input(input)) if input.input.text() == "9"));
    type_text(&mut ui, "1234");
    key(&mut ui, KeyCode::Left);
    key(&mut ui, KeyCode::Left);
    key(&mut ui, KeyCode::Insert);
    type_text(&mut ui, "A");
    assert!(matches!(&ui.dialog, Some(Dialog::Input(input)) if input.input.text() == "12A34"));
    control(&mut ui, KeyCode::End);
    assert!(matches!(&ui.dialog, Some(Dialog::Input(input)) if input.input.text() == "12A"));
    key(&mut ui, KeyCode::PageDown);
    assert!(screen(&mut ui, 80, 25).contains("History"));
    assert!(!ui.has_input_caret());
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[StringEdit]"));
    key(&mut ui, KeyCode::Esc);
    assert!(matches!(&ui.dialog, Some(Dialog::Input(input))
        if input.input.text() == "12A" && input.input.caret() == 3));
    ui.paste("0\u{1b}[21~\r");
    assert!(matches!(&ui.dialog, Some(Dialog::Input(input))
        if input.input.text() == "12A" && input.error.is_some()));
    key(&mut ui, KeyCode::PageDown);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(9));
    assert!(matches!(&ui.dialog, Some(Dialog::Input(input)) if input.input.text() == "8"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(8));
    assert_eq!(bytes(&mut ui), raw);
}

#[test]
fn hex_search_groups_bytes_and_skips_separator_cells() {
    let source = b"--ABC--AXC";
    let mut ui = ui(source);
    let mut terminal = Terminal::new(TestBackend::new(100, 25)).unwrap();
    let mut check = |ui: &mut Ui<MemorySource>, hex: &str, column| {
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let buffer = terminal.backend().buffer();
        let row: String = (23..23 + hex.len() as u16)
            .map(|column| buffer[(column, 13)].symbol())
            .collect();
        assert_eq!(row, hex);
        assert_eq!(terminal.get_cursor_position().unwrap(), (column, 13).into());
    };

    key(&mut ui, KeyCode::F(7));
    check(&mut ui, "", 23);
    type_text(&mut ui, "4");
    check(&mut ui, "40 ", 24);
    type_text(&mut ui, "14243");
    check(&mut ui, "41 42 43 ", 32);
    key(&mut ui, KeyCode::Left);
    check(&mut ui, "41 42 43 ", 30);
    key(&mut ui, KeyCode::Left);
    check(&mut ui, "41 42 43 ", 29);
    key(&mut ui, KeyCode::Delete);
    check(&mut ui, "41 42 30 ", 29);
    key(&mut ui, KeyCode::Backspace);
    check(&mut ui, "41 43 ", 27);
    key(&mut ui, KeyCode::Right);
    check(&mut ui, "41 43 ", 29);
    control(&mut ui, KeyCode::Char('u'));
    ui.paste(" 41  4?   43 ");
    check(&mut ui, "41 4? 43 ", 32);
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(2)));
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn search_field_edits_one_query_and_paste_never_submits_it() {
    let original = *b"--ABCDZ--";
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::Tab);
    type_text(&mut ui, "ABCDEF");
    for _ in 0..2 {
        key(&mut ui, KeyCode::Left);
    }
    key(&mut ui, KeyCode::Insert);
    type_text(&mut ui, "Z");
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search))
        if search.input() == "ABCDZEF" && search.alternate_input().unwrap() == "41 42 43 44 5A 45 46"));
    ui.key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::ALT));
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search))
        if search.input() == "ABCDZ" && search.caret() == 5));
    ui.paste("\r\u{1b}[21~");
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search))
        if search.input() == "ABCDZ" && search.error.is_some()));
    ui.paste(&"Z".repeat(hiewbie_core::MAX_SEARCH_PATTERN_BYTES + 1));
    assert!(!ui.editor.is_searching());
    key(&mut ui, KeyCode::Tab);
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search))
        if search.input() == "41 42 43 44 5A " && search.caret() == 15));
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(2));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::PageDown);
    assert!(screen(&mut ui, 80, 25).contains("History"));
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search))
        if search.input() == "41 42 43 44 5A "));
    assert!(!ui.editor.is_searching());
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn clipboard_routes_text_only_to_the_active_field_and_preserves_pending_input() {
    let mut ui = ui(b"ABCD");
    let paste = KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL);
    let no_read = |_| panic!("clipboard must stay unread behind this modal");
    assert!(!ui.clipboard_key(paste, no_read));

    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "12");
    key(&mut ui, KeyCode::F(1));
    assert!(!ui.clipboard_key(paste, no_read));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.clipboard_key(paste, |limit| {
        assert_eq!(limit, GOTO_LIMIT);
        Ok("\x1b[21~\r3".into())
    }));
    assert!(matches!(&ui.dialog, Some(Dialog::Input(input))
        if input.input.text() == "12" && input.input.caret() == 2));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert!(screen(&mut ui, 80, 25).contains("Paste contains control characters"));

    assert!(ui.clipboard_key(paste, |_| Err("Clipboard unavailable")));
    assert!(screen(&mut ui, 80, 25).contains("Clipboard unavailable"));
    assert!(ui.clipboard_key(paste, |_| Ok("3".into())));
    assert!(matches!(&ui.dialog, Some(Dialog::Input(input))
        if input.input.text() == "123" && input.error.is_none()));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    key(&mut ui, KeyCode::Esc);

    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "A");
    control(&mut ui, KeyCode::Char('l'));
    let shift_insert = KeyEvent::new(KeyCode::Insert, KeyModifiers::SHIFT);
    assert!(ui.clipboard_key(shift_insert, |_| Ok("1+2".into())));
    let calculator = screen(&mut ui, 80, 25);
    assert!(calculator.contains("1+2"));
    assert!(ui.clipboard_key(shift_insert, |_| Ok("3\n".into())));
    assert!(screen(&mut ui, 80, 25).contains("Paste contains control characters"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.pending_nibble, Some(10));
    assert_eq!(bytes(&mut ui), b"ABCD");
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn screen_capture_preserves_editor_state_and_the_underlying_modal() {
    use super::screen_export::{Format, snapshot};

    let raw = [0x90, 0xc3, 0x80, b'H', b'i'];
    for (view, label) in [
        (ViewMode::Hex, "90 C3 80 48"),
        (ViewMode::Text, "Hi"),
        (ViewMode::Code, "nop"),
    ] {
        let mut ui = ui(&raw);
        ui.dispatch(Command::SetMode(view));
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        let completed = terminal.draw(|frame| ui.render(frame)).unwrap();
        let captured = snapshot(completed.buffer, crate::settings::PositionBar::Left).unwrap();
        let text = std::str::from_utf8(captured.bytes(Format::Utf8).unwrap()).unwrap();
        let body = captured.bytes(Format::Hiew).unwrap();
        assert_eq!(body.len(), 23 * (79 + 2));
        let (rows, _) = body.as_chunks::<81>();
        assert!(rows.iter().all(|row| row.ends_with(b"\r\n")));
        assert!(
            !body
                .windows(b"fixture.bin".len())
                .any(|chars| chars == b"fixture.bin")
        );
        assert!(
            body.windows(label.len())
                .any(|chars| chars == label.as_bytes())
        );
        assert_eq!(text.lines().count(), 25);
        assert!(text.lines().next().unwrap().contains("fixture.bin"));
        assert!(text.contains(label), "{text}");
        assert!(text.lines().last().unwrap().contains("Help"));
        assert!(
            text.lines()
                .all(|line| ratatui::text::Span::raw(line).width() == 80)
        );
    }

    let mut ui = ui(&raw);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('E'));
    let pending = ui.pending_nibble;
    assert_eq!(pending, Some(0xe));
    let generation = ui.editor.document().generation();
    let cursor = ui.editor.cursor();
    let top = ui.top;
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    let frame = terminal.draw(|frame| ui.render(frame)).unwrap();
    let captured = snapshot(frame.buffer, crate::settings::PositionBar::Left).unwrap();
    assert!(
        captured
            .bytes(Format::Hiew)
            .unwrap()
            .windows(5)
            .any(|bytes| bytes == b"E0 C3")
    );
    assert_eq!(
        ui.key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::ALT)),
        UiAction::CaptureScreen
    );
    ui.screen_export = Some(ScreenPrompt::new(captured));
    let prompt = screen(&mut ui, 80, 25);
    assert!(prompt.contains("Save screen (HIEW)"));
    assert!(prompt.lines().last().unwrap().contains("2Format"));
    let paste = KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL);
    assert!(ui.clipboard_key(paste, |limit| {
        assert_eq!(limit, 4096);
        Ok("café.txz".into())
    }));
    key(&mut ui, KeyCode::Left);
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[Save screen]"));
    assert!(!ui.has_input_caret());
    assert!(!ui.clipboard_key(paste, |_| panic!("Help cannot read the clipboard")));
    ui.paste("ignored");
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    assert!(ui.has_input_caret());
    key(&mut ui, KeyCode::F(1));
    key(&mut ui, KeyCode::Char(' '));
    assert!(screen(&mut ui, 80, 25).contains("Save full screen (UTF-8)"));
    key(&mut ui, KeyCode::Char('t'));
    assert!(screen(&mut ui, 80, 25).contains("café.txt"));
    ui.paste("unsafe\nname");
    let prompt = screen(&mut ui, 80, 25);
    assert!(prompt.contains("Paste contains control characters"));
    assert!(prompt.contains("café.txt"));
    assert_eq!(
        ui.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::ALT)),
        UiAction::Continue
    );
    assert_eq!(screen(&mut ui, 80, 25), prompt);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.pending_nibble, pending);
    assert!(ui.editor.is_editing());
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(
        (
            ui.editor.cursor(),
            ui.top,
            ui.editor.document().generation()
        ),
        (cursor, top, generation)
    );
    assert_eq!(bytes(&mut ui), raw);

    let mut viewing = self::ui(&raw);
    key(&mut viewing, KeyCode::F(4));
    assert_eq!(
        control(&mut viewing, KeyCode::Char('p')),
        UiAction::CaptureScreen
    );
    let frame = terminal.draw(|frame| viewing.render(frame)).unwrap();
    let captured = snapshot(frame.buffer, crate::settings::PositionBar::Left).unwrap();
    assert!(
        captured
            .bytes(Format::Hiew)
            .unwrap()
            .windows(11)
            .any(|bytes| bytes == b"Select mode")
    );
    viewing.screen_export = Some(ScreenPrompt::new(captured));
    key(&mut viewing, KeyCode::Esc);
    assert!(matches!(viewing.dialog, Some(Dialog::Mode(_))));
}

#[test]
fn document_help_preserves_completed_edits() {
    let mut ui = ui(b"ABC");
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "44");
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[HexEdit]"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.editor.is_editing());
    assert_eq!(bytes(&mut ui), b"DBC");
}

#[test]
fn document_help_fallback_preserves_the_pending_nibble() {
    let mut ui = ui(b"ABC");
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "B");
    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 80, 25);
    assert!(help.contains("[HexEdit]"));
    key(&mut ui, KeyCode::Esc);

    for character in ['/', '_', '7'] {
        control(&mut ui, KeyCode::Char(character));
        assert_eq!(screen(&mut ui, 80, 25), help);
        key(&mut ui, KeyCode::Esc);
        assert_eq!(ui.pending_nibble, Some(0xB));
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        assert!(ui.editor.is_editing());
        assert!(!ui.editor.document().is_dirty());
    }
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
    assert_eq!(bytes(&mut ui), b"\xB1BC");
}

#[test]
fn rejected_document_paste_preserves_the_pending_nibble_in_hex_and_decode() {
    let source = [0x90, 0x90, 0x90];
    for mode in [ViewMode::Hex, ViewMode::Code] {
        let mut ui = ui(&source);
        ui.dispatch(Command::SetMode(mode));
        key(&mut ui, KeyCode::F(3));
        type_text(&mut ui, "C");
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let caret = terminal.get_cursor_position().unwrap();

        ui.paste("7\r\x1b[20~\x1b");
        assert_eq!(ui.pending_nibble, Some(0xC), "{mode:?}");
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        assert!(ui.editor.is_editing());
        assert!(!ui.editor.document().is_dirty());
        assert_eq!(bytes(&mut ui), source);
        assert!(ui.message.contains("Paste rejected"));
        terminal.draw(|frame| ui.render(frame)).unwrap();
        assert_eq!(terminal.get_cursor_position().unwrap(), caret);

        assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
        assert_eq!(bytes(&mut ui), [0xC0, 0x90, 0x90]);
    }
}

#[test]
fn help_matches_the_hex_console_geometry_and_pages_without_dispatching_commands() {
    use ratatui::style::Color;

    let mut ui = ui(b"ABCD");
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::F(1));

    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let cells = terminal.backend().buffer();
    assert_eq!(cells[(4, 2)].bg, Color::Green);
    assert_eq!(cells[(73, 2)].symbol(), "[");
    assert_eq!(cells[(6, 3)].symbol(), "╔");
    assert_eq!(cells[(6, 3)].fg, Color::Black);
    assert_eq!(cells[(73, 3)].symbol(), "╗");
    assert_eq!(cells[(37, 3)].symbol(), "[");
    assert_eq!(cells[(9, 4)].symbol(), "E");
    assert_eq!(cells[(27, 4)].symbol(), "-");
    assert_eq!(cells[(7, 4)].bg, Color::Green);
    assert_eq!(cells[(8, 4)].bg, Color::Black);
    assert_eq!(cells[(71, 4)].bg, Color::Black);
    assert_eq!(cells[(72, 4)].bg, Color::Green);
    assert_eq!(cells[(9, 4)].fg, Color::White);
    assert_eq!(cells[(9, 5)].fg, Color::LightYellow);
    assert_eq!(cells[(6, 21)].symbol(), "╚");
    assert_eq!(cells[(77, 23)].bg, Color::Black);
    assert_eq!(cells[(2, 24)].symbol(), " ");
    assert_eq!(cells[(2, 24)].bg, Color::Cyan);

    let initial = screen(&mut ui, 80, 25);
    assert!(
        initial
            .lines()
            .nth(20)
            .unwrap()
            .contains("F8       - Header")
    );
    key(&mut ui, KeyCode::F(1));
    assert_eq!(screen(&mut ui, 80, 25), initial);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::PageDown);
    let paged = screen(&mut ui, 80, 25);
    assert!(paged.lines().nth(4).unwrap().contains("F9       - Files"));
    assert!(paged.lines().nth(20).unwrap().contains("Ctrl-F5  - Base"));
    key(&mut ui, KeyCode::PageUp);
    assert_eq!(screen(&mut ui, 80, 25), initial);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(bytes(&mut ui), b"ABCD");
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn search_help_and_footer_share_the_active_function_bindings() {
    let fixture = b"ABCD";
    for (row, slot, label, description) in [
        (0, 2, "Direct", "Reverse the search direction"),
        (1, 4, "Area", "Switch between file and block search"),
        (2, 5, "GoLast", "No match recorded"),
        (3, 7, "Asm", "Append an assembled instruction"),
        (4, 8, "GoStop", "No search of the current bytes"),
        (5, 9, "Bytes", "Take 16 bytes at the cursor"),
        (6, 10, "Files", "Open file-set search"),
        (7, 11, "Count", "Count the matches in the area"),
        (8, 6, "Utf16", "The Hex field holds exact bytes"),
    ] {
        let mut direct = ui(fixture);
        let mut fallback = ui(fixture);
        for ui in [&mut direct, &mut fallback] {
            key(ui, KeyCode::F(7));
            type_text(ui, "41 42");
            let prompt = screen(ui, 120, 27);
            assert!(
                prompt
                    .lines()
                    .last()
                    .unwrap()
                    .contains(&format!("{slot}{label}")),
                "{prompt}"
            );
        }

        key(&mut fallback, KeyCode::F(1));
        for _ in 0..row {
            key(&mut fallback, KeyCode::Down);
        }
        let help = screen(&mut fallback, 120, 35);
        assert!(help.contains(description), "{help}");
        assert_eq!(
            key(&mut fallback, KeyCode::Char(' ')),
            key(&mut direct, KeyCode::F(slot))
        );
        if matches!(slot, 5 | 6 | 8) {
            assert_eq!(screen(&mut fallback, 120, 35), help);
            key(&mut fallback, KeyCode::Esc);
        }
        assert_eq!(screen(&mut fallback, 120, 27), screen(&mut direct, 120, 27));
        if slot == 10 {
            assert!(matches!(fallback.dialog, Some(Dialog::MultiSearch(_))));
        }
        assert_eq!(bytes(&mut fallback), fixture);
        assert!(!fallback.editor.document().is_dirty());
    }
}

#[test]
fn file_set_and_replacement_help_keep_clipboard_input_in_the_active_field() {
    let paste = KeyEvent::new(KeyCode::Insert, KeyModifiers::SHIFT);
    for (replacement, row, description) in
        [(false, 1, "Pattern: UTF-8"), (true, 0, "Encoding: UTF-8")]
    {
        let fixture = b"ABCD";
        let mut direct = ui(fixture);
        let mut fallback = ui(fixture);
        for ui in [&mut direct, &mut fallback] {
            let search = Box::new(super::multi_search::Panel::new());
            ui.dialog = Some(if replacement {
                Dialog::Replacement(Box::new(super::replacement::Panel::new(search)))
            } else {
                Dialog::MultiSearch(search)
            });
            assert!(
                screen(ui, 80, 25)
                    .lines()
                    .last()
                    .unwrap()
                    .contains("3Encode")
            );
            assert!(ui.clipboard_key(paste, |_| Ok("left".into())));
            key(ui, KeyCode::Left);
        }

        key(&mut fallback, KeyCode::F(1));
        assert!(!fallback.clipboard_key(paste, |_| panic!("Help must not read the clipboard")));
        fallback.paste("dropped\n");
        for _ in 0..row {
            key(&mut fallback, KeyCode::Down);
        }
        assert_eq!(
            key(&mut fallback, KeyCode::Char(' ')),
            key(&mut direct, KeyCode::F(3))
        );
        for ui in [&mut direct, &mut fallback] {
            key(ui, KeyCode::Insert);
            type_text(ui, "X");
        }
        let frame = screen(&mut fallback, 80, 25);
        assert!(frame.contains(description), "{frame}");
        assert!(frame.contains("lefXt"), "{frame}");
        assert_eq!(frame, screen(&mut direct, 80, 25));
        assert_eq!(bytes(&mut fallback), fixture);
        assert!(!fallback.editor.document().is_dirty());
    }
}

/// Help names the keys that every input field has. A Mac keyboard has no
/// Insert key, so the other chord comes first there.
pub(super) fn assert_field_keys(help: &str) {
    let insert = if cfg!(target_os = "macos") {
        "Ctrl-T / Insert"
    } else {
        "Insert / Ctrl-T"
    };
    for row in [insert, "Ctrl-U / PgUp", "Ctrl-End / Alt-X"] {
        assert!(help.contains(row), "{row}: {help}");
    }
    assert!(help.to_lowercase().contains("paste"), "{help}");
}

#[test]
fn search_assembler_help_uses_its_own_scope_without_changing_the_pattern() {
    let fixture = b"ABCD";
    let mut direct = ui(fixture);
    let mut fallback = ui(fixture);
    for ui in [&mut direct, &mut fallback] {
        key(ui, KeyCode::F(7));
        type_text(ui, "41 42");
        key(ui, KeyCode::F(7));
        type_text(ui, "nop");
    }
    key(&mut fallback, KeyCode::F(1));
    let help = screen(&mut fallback, 120, 30);
    assert!(help.contains("[Search assembler]"));
    assert!(help.contains("F2       - OpSize"));
    assert!(help.contains("F4       - Select"));
    assert!(help.contains("F6       - ByCmd"));
    assert_field_keys(&help);
    assert!(!help.contains("Open file-set search"));
    key(&mut fallback, KeyCode::Char(' '));
    key(&mut direct, KeyCode::F(2));
    assert_eq!(screen(&mut fallback, 120, 27), screen(&mut direct, 120, 27));
    key(&mut fallback, KeyCode::F(10));
    assert_eq!(screen(&mut fallback, 120, 27), screen(&mut direct, 120, 27));

    key(&mut fallback, KeyCode::Esc);
    let prompt = screen(&mut fallback, 120, 27);
    assert!(prompt.contains("Hex: 41 42"));
    assert!(prompt.lines().last().unwrap().contains("10Files"));
    assert_eq!(bytes(&mut fallback), fixture);
}

#[test]
fn help_restores_the_pending_edit_caret_and_keeps_search_modal() {
    let mut ui = ui(b"ABCD");
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('A'));
    assert_eq!(ui.pending_nibble, Some(10));
    assert_eq!(bytes(&mut ui), b"ABCD");
    key(&mut ui, KeyCode::F(1));
    assert!(!ui.has_input_caret());
    assert!(screen(&mut ui, 132, 50).contains("[HexEdit]"));
    key(&mut ui, KeyCode::End);
    assert!(screen(&mut ui, 55, 12).contains("Hex rows"));
    // The Settings section follows the existing edit help.
    key(&mut ui, KeyCode::PageUp);
    assert!(screen(&mut ui, 55, 12).contains("Backspace"));
    key(&mut ui, KeyCode::Enter);
    assert!(ui.has_input_caret());
    assert_eq!(ui.pending_nibble, Some(10));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    key(&mut ui, KeyCode::Esc);

    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "41 42");
    let prompt = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(1));
    assert!(!ui.has_input_caret());
    let help = screen(&mut ui, 80, 25);
    let title_row = help
        .lines()
        .position(|row| row.contains("[FindEdit]"))
        .unwrap();
    assert!(
        help.lines()
            .nth(title_row + 1)
            .unwrap()
            .contains("F2       - Direct")
    );
    assert!(help.contains("F7       - Asm"));
    let paste_help = if cfg!(windows) {
        "Ctrl-V, Shift-Insert, or Alt-V"
    } else {
        "terminal paste"
    };
    key(&mut ui, KeyCode::PageDown);
    assert!(screen(&mut ui, 80, 25).contains(paste_help));
    key(&mut ui, KeyCode::PageUp);
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::F(1));
    assert_eq!(screen(&mut ui, 80, 25), help);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(screen(&mut ui, 80, 25), prompt);
    assert!(ui.has_input_caret());
    assert!(!ui.editor.is_searching());
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(bytes(&mut ui), b"ABCD");
}

#[test]
fn paste_in_document_help_panels_preserves_the_pending_hex_digit() {
    let submenu_keys: &[&[KeyCode]] = &[&[], &[KeyCode::Tab], &[KeyCode::Tab, KeyCode::Char('i')]];

    for submenu in submenu_keys {
        let mut ui = ui(b"ABCD");
        key(&mut ui, KeyCode::F(3));
        type_text(&mut ui, "A");
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let pending_caret = terminal.get_cursor_position().unwrap();
        key(&mut ui, KeyCode::F(1));
        for &code in *submenu {
            key(&mut ui, code);
        }
        let panel = screen(&mut ui, 80, 25);
        ui.paste("\r\x1b[20~\x1b");
        assert_eq!(screen(&mut ui, 80, 25), panel);
        for _ in 0..=submenu.len() {
            key(&mut ui, KeyCode::Esc);
        }
        assert_eq!(ui.pending_nibble, Some(10));
        terminal.draw(|frame| ui.render(frame)).unwrap();
        assert_eq!(terminal.get_cursor_position().unwrap(), pending_caret);
        assert_eq!(bytes(&mut ui), b"ABCD");
        assert_eq!(ui.editor.document().generation(), 0);
        type_text(&mut ui, "4");
        assert_eq!(bytes(&mut ui), b"\xA4BCD");
        assert_eq!(ui.editor.document().generation(), 1);
    }
}

#[test]
fn edit_help_explains_the_copy_alternative_without_touching_the_draft() {
    let hint = if cfg!(windows) {
        "F9 can lose hidden audit entries"
    } else if cfg!(target_os = "freebsd") {
        "F9 can lose hidden system xattrs"
    } else {
        "Save a recovery copy to a new path"
    };
    for mode in [ViewMode::Hex, ViewMode::Code] {
        let mut ui = ui(&[0x90; 32]);
        ui.dispatch(Command::SetMode(mode));
        key(&mut ui, KeyCode::F(3));
        type_text(&mut ui, "41");
        let before = bytes(&mut ui);
        assert_eq!(before[0], 0x41);
        assert!(ui.editor.document().is_dirty());
        let generation = ui.editor.document().generation();
        key(&mut ui, KeyCode::F(1));
        for (width, height) in [(80, 25), (100, 35)] {
            let frame = screen(&mut ui, width, height);
            assert!(
                frame
                    .lines()
                    .any(|line| line.contains("Alt-S") && line.contains(hint)),
                "{frame}"
            );
        }
        key(&mut ui, KeyCode::Esc);
        assert_eq!(ui.editor.document().generation(), generation);
        assert_eq!(bytes(&mut ui), before);
        assert!(ui.editor.is_editing() && ui.editor.document().is_dirty());
    }
}

#[test]
fn code_help_keeps_distinct_view_and_edit_entries_on_wide_consoles() {
    let mut ui = ui(&[0x90; 64]);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    key(&mut ui, KeyCode::F(1));
    let wide = screen(&mut ui, 132, 50);
    assert!(wide.lines().nth(3).unwrap().contains("[Code]"));
    assert!(wide.lines().nth(21).unwrap().contains("F6       - Refer"));
    assert!(wide.lines().nth(45).unwrap().contains("Ctrl-F7  - Other"));
    assert!(wide.lines().last().unwrap().ends_with("12"));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(1));
    let edit = screen(&mut ui, 80, 25);
    assert!(edit.lines().nth(4).unwrap().contains("[CodeEdit]"));
    assert!(edit.lines().nth(5).unwrap().contains("Discard"));
    assert!(edit.lines().nth(8).unwrap().contains("F2       - Asm"));
    key(&mut ui, KeyCode::End);
    let last = screen(&mut ui, 80, 25);
    assert!(last.lines().nth(4).unwrap().contains("[CodeEdit]"));
    assert!(last.contains("Stage a run of bytes at the cursor"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.editor.is_editing());
    assert_eq!(bytes(&mut ui), [0x90; 64]);
}

#[test]
fn goto_dialog_validates_and_preserves_context_on_error() {
    let mut ui = ui(&[0; 64]);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "20t");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), FileOffset::new(20));
    control(&mut ui, KeyCode::Char('g'));
    type_text(&mut ui, "+10");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(36));
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "FFFFFFFFFFFFFFFFF");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Jump out of file"));
    assert_eq!(ui.editor.cursor(), FileOffset::new(36));
    // The first key closes the window, and Esc then leaves the field.
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::Continue);
    assert!(ui.dialog.is_some());
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::Continue);
    assert!(ui.dialog.is_none());
}

#[test]
fn literal_search_repeats_and_long_scan_can_be_canceled() {
    let mut ui = ui(b"a--a--a");
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "61");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    control(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(6));
    control(&mut ui, KeyCode::Char('r'));
    assert!(!ui.editor.is_searching());
    assert!(ui.message.contains("No further match"));

    let mut long = self::ui(&vec![0; SEARCH_STEP_BYTES * 3]);
    long.editor
        .start_search(SearchRequest::bytes(vec![1, 2, 3]).unwrap());
    long.advance_search();
    assert!(long.editor.is_searching());
    let processing = screen(&mut long, 80, 25);
    assert!(processing.contains("Processing..."));
    assert!(processing.lines().next().unwrap().contains("▓░"));
    assert_eq!(key(&mut long, KeyCode::Esc), UiAction::Continue);
    assert!(!long.editor.is_searching());
    assert_eq!(long.editor.cursor(), FileOffset::new(0));
    assert!(long.message.contains("canceled"));
    assert!(matches!(
        long.dialog,
        Some(Dialog::SearchNotice("Aborted by hacker"))
    ));
    assert!(screen(&mut long, 80, 25).contains("Aborted by hacker"));
    key(&mut long, KeyCode::Enter);
    assert!(long.dialog.is_none());
}

#[test]
fn search_miss_keeps_the_view_and_displays_its_scan_boundary() {
    let fixture = vec![b'A'; 0x640];
    let origin = FileOffset::new(0x100);
    for mode in [ViewMode::Hex, ViewMode::Text, ViewMode::Code] {
        for (direction, scope, expected, filled) in [
            (SearchDirection::Forward, None, 0x63F, '▓'),
            (SearchDirection::Backward, None, 0, '░'),
            (SearchDirection::Forward, Some(0x20..0x251), 0x250, '▓'),
            (SearchDirection::Backward, Some(0x20..0x251), 0x20, '░'),
        ] {
            let mut ui = ui(&fixture);
            ui.dispatch(Command::SetMode(mode));
            ui.dispatch(Command::Goto(origin));
            let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let original = terminal.backend().buffer().clone();

            let mut request = SearchRequest::bytes(vec![b'Z']).unwrap();
            request.direction = direction;
            let scoped = scope.is_some();
            request.scope =
                scope.map(|range| FileOffset::new(range.start)..FileOffset::new(range.end));
            ui.editor.start_search(request);
            ui.advance_search();
            assert!(
                matches!(ui.dialog, Some(Dialog::SearchMiss(Some(offset))) if offset.get() == expected)
            );
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let frame = terminal.backend().buffer();
            assert_eq!(&frame.content[80..160], &original.content[80..160]);
            assert_eq!(frame[(23, 0)].symbol(), if scoped { "B" } else { "F" });
            let title: String = frame.content[..80]
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(title.ends_with(&format!("{expected:08X}│{}", filled.to_string().repeat(18))));
            assert_eq!(
                (frame[(65, 12)].fg, frame[(65, 12)].bg),
                (Color::Cyan, Color::Black)
            );
            assert_eq!(frame[(2, 24)].fg, Color::Gray);

            assert_eq!(key(&mut ui, KeyCode::F(10)), UiAction::Continue);
            assert!(ui.dialog.is_none());
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let title: String = terminal.backend().buffer().content[..80]
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(title.contains("00000100│hiewbie"));
            assert_eq!(ui.editor.cursor(), origin);
            assert_eq!(bytes(&mut ui), fixture);

            control(&mut ui, KeyCode::Char('r'));
            assert!(
                matches!(ui.dialog, Some(Dialog::SearchMiss(Some(offset))) if offset.get() == expected)
            );
        }
    }
}

#[test]
fn search_miss_projects_the_boundary_to_a_mapped_pe_address() {
    let fixture = pe_fixture();
    for mode in [ViewMode::Hex, ViewMode::Text, ViewMode::Code] {
        let mut ui = ui(&fixture);
        ui.dispatch(Command::SetMode(mode));
        ui.dispatch(Command::Goto(FileOffset::new(0x200)));
        ui.editor
            .start_search(SearchRequest::bytes(vec![0xa7; 5]).unwrap());
        ui.advance_search();
        let frame = screen(&mut ui, 100, 25);
        assert!(
            frame
                .lines()
                .next()
                .unwrap()
                .contains(".00000001`400011FF│")
        );
        key(&mut ui, KeyCode::Enter);
        let frame = screen(&mut ui, 100, 25);
        assert!(
            frame
                .lines()
                .next()
                .unwrap()
                .contains(".00000001`40001000│")
        );
        assert_eq!(ui.editor.cursor(), FileOffset::new(0x200));
    }
}

#[test]
fn repeat_after_a_hit_at_eof_keeps_the_normal_title() {
    let mut ui = ui(b"AAZ");
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "5A");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    control(&mut ui, KeyCode::Char('r'));
    assert!(matches!(ui.dialog, Some(Dialog::SearchMiss(None))));
    let miss = screen(&mut ui, 80, 25);
    assert!(miss.contains("Target not found"));
    assert!(miss.lines().next().unwrap().contains("00000002│hiewbie"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(2));
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(2)));
}

#[test]
fn a_scan_worker_start_failure_leaves_the_editor_ready_for_input() {
    let mut ui = ui(b"first\0second");
    ui.editor
        .start_search(SearchRequest::bytes(b"second".to_vec()).unwrap());
    ui.report_search_progress(
        false,
        false,
        ViewMode::Hex,
        Err(io::Error::other("could not start worker").into()),
    );
    assert!(!ui.editor.is_searching());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert!(screen(&mut ui, 80, 25).contains("Search stopped: could not start worker"));
    assert_eq!(key(&mut ui, KeyCode::F(7)), UiAction::Continue);
    assert!(matches!(ui.dialog, Some(Dialog::Search(_))));
}

#[test]
fn shift_f7_repeats_search_only_from_view_without_modifier_collisions() {
    let mut ui = ui(b"a--a--a");
    let repeat = KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT);
    // HIEW 8.63 opens Search when there is no query to repeat.
    ui.key(repeat);
    assert!(matches!(ui.dialog, Some(Dialog::Search(_))));
    assert!(!ui.message.contains("No previous search"));
    type_text(&mut ui, "61");
    ui.key(repeat);
    assert!(matches!(ui.dialog, Some(Dialog::Search(_))));
    assert!(!ui.editor.is_searching());
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    ui.key(repeat);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    ui.key(KeyEvent::new(
        KeyCode::F(7),
        KeyModifiers::SHIFT | KeyModifiers::ALT,
    ));
    assert!(!ui.editor.is_searching());
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    key(&mut ui, KeyCode::F(3));
    ui.key(repeat);
    assert!(!ui.editor.is_searching());
    assert!(ui.editor.is_editing());
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    assert_eq!(bytes(&mut ui), b"a--a--a");
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn native_search_skips_forward_overlaps_and_keeps_backward_overlaps() {
    let fixture = b"AAAABAAACCCAAA";
    for (mode, pattern) in [
        (ViewMode::Hex, "4141"),
        (ViewMode::Hex, "41?1"),
        (ViewMode::Text, "AA"),
    ] {
        let mut ui = ui(fixture);
        ui.dispatch(Command::SetMode(mode));
        key(&mut ui, KeyCode::F(7));
        type_text(&mut ui, pattern);
        key(&mut ui, KeyCode::Enter);
        ui.advance_search();
        assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(0)));

        let repeat = KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT);
        let reverse = KeyEvent::new(KeyCode::F(7), KeyModifiers::ALT);
        for offset in [2, 5, 11] {
            ui.key(repeat);
            ui.advance_search();
            assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(offset)));
        }
        ui.key(repeat);
        ui.advance_search();
        assert!(matches!(ui.dialog, Some(Dialog::SearchMiss(_))));
        key(&mut ui, KeyCode::Esc);

        ui.key(reverse);
        for offset in [6, 5, 2, 1, 0] {
            ui.key(repeat);
            ui.advance_search();
            assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(offset)));
        }
        ui.key(reverse);
        ui.key(repeat);
        ui.advance_search();
        assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(2)));
        assert_eq!(bytes(&mut ui), fixture);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn other_preserves_go_last_and_uses_plain_text_at_its_hit() {
    let mut ui = ui(b"AAAABAAACCCAAA");
    ui.dispatch(Command::SetMode(ViewMode::Text));
    ui.dispatch(Command::Goto(FileOffset::new(1)));
    control(&mut ui, KeyCode::F(7));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));
    assert!(ui.editor.last_search_match().is_none());
    assert!(ui.editor.highlighted_search_match().is_none());
    key(&mut ui, KeyCode::F(7));
    let no_match = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(5));
    assert_eq!(screen(&mut ui, 80, 25), no_match);
    key(&mut ui, KeyCode::Esc);

    ui.dispatch(Command::Goto(FileOffset::new(1)));
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "A");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(1)));
    control(&mut ui, KeyCode::F(7));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));
    assert!(ui.editor.highlighted_search_match().is_none());
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(5));
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert!(ui.editor.highlighted_search_match().is_some());
}

#[test]
fn other_uses_distinct_forward_and_backward_exhaustion_in_hex_and_text() {
    let bytes = vec![b'A'; 0x44C];
    for (mode, endpoint) in [(ViewMode::Hex, 0x44B), (ViewMode::Text, 0x44C)] {
        let mut ui = ui(&bytes);
        ui.dispatch(Command::SetMode(mode));
        ui.dispatch(Command::Goto(FileOffset::new(0x100)));
        let old_viewport = screen(&mut ui, 80, 25);
        control(&mut ui, KeyCode::F(7));
        ui.advance_search();
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor(), FileOffset::new(endpoint));
        let end = screen(&mut ui, 80, 25);
        if mode == ViewMode::Hex {
            assert!(end.lines().nth(1).unwrap().contains("00000390:"));
        } else {
            assert!(!end.lines().nth(1).unwrap().contains('A'));
        }
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0x100));
        assert_eq!(screen(&mut ui, 80, 25), old_viewport);

        ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::ALT));
        control(&mut ui, KeyCode::F(7));
        ui.advance_search();
        assert!(matches!(ui.dialog, Some(Dialog::OtherMiss(None))));
        assert_eq!(ui.editor.cursor(), FileOffset::new(0x100));
        assert!(screen(&mut ui, 80, 25).contains("None"));
        key(&mut ui, KeyCode::Left);
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor(), FileOffset::new(0x100));
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn other_zero_forward_miss_shows_logical_eof_without_moving_the_view() {
    let source = [0; 0x708];
    for mode in [ViewMode::Hex, ViewMode::Text, ViewMode::Code] {
        for (contents, origin) in [(source.as_slice(), 0x10), (&[][..], 0)] {
            let mut view = ui(contents);
            view.dispatch(Command::SetMode(mode));
            view.dispatch(Command::Goto(FileOffset::new(origin)));
            let before = screen(&mut view, 80, 25);
            if contents.is_empty() && mode == ViewMode::Code {
                assert_eq!(before.lines().nth(1), Some("↑ 00000000:"));
            }
            control(&mut view, KeyCode::F(7));
            view.advance_search();
            assert!(
                matches!(view.dialog, Some(Dialog::OtherMiss(Some(boundary)))
                if boundary.get() == contents.len() as u64)
            );
            assert_eq!(view.editor.cursor().get(), origin);
            let popup = screen(&mut view, 80, 25);
            let title = popup.lines().next().unwrap();
            assert!(title.contains(&format!("{:08X}│", contents.len())));
            assert!(!title.contains(['▓', '░']));
            assert!(popup.contains("None"));
            assert_eq!(popup.lines().nth(1), before.lines().nth(1));
            assert_eq!(key(&mut view, KeyCode::F(10)), UiAction::Continue);
            assert!(view.dialog.is_none());
            assert_eq!(screen(&mut view, 80, 25), before);
            assert_eq!(view.editor.cursor().get(), origin);
            assert!(!view.editor.document().is_dirty());
            assert_eq!(bytes(&mut view), contents);
        }
    }
}

#[test]
fn other_centers_the_final_hex_byte_even_if_it_was_visible() {
    use crate::startup::{FileStartup, InitialPosition};

    let source = [b'A'; 0x708];
    let mut view = ui(&source);
    let startup = FileStartup {
        mode: Some(ViewMode::Hex),
        position: InitialPosition::Offset("707".into()),
        ..FileStartup::default()
    };
    startup.apply(&mut view.editor).unwrap();
    view.apply_startup_viewport(&startup, Rect::new(0, 0, 80, 25));
    let before = screen(&mut view, 80, 25);
    assert!(before.lines().nth(1).unwrap().contains("00000700:"));
    control(&mut view, KeyCode::F(7));
    view.advance_search();
    assert!(view.dialog.is_none());
    assert_eq!(view.editor.cursor().get(), 0x707);
    assert!(
        screen(&mut view, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .contains("00000640:")
    );
    key(&mut view, KeyCode::Backspace);
    assert_eq!(view.editor.cursor().get(), 0x707);
    assert_eq!(screen(&mut view, 80, 25), before);
    assert_eq!(bytes(&mut view), source);
}

#[test]
fn hex_centers_offscreen_search_and_other_hits() {
    let mut bytes = vec![b'A'; 0x710];
    bytes[0x5D1] = b'B';
    for other in [false, true] {
        let mut ui = ui(&bytes);
        ui.dispatch(Command::Goto(FileOffset::new(0x40)));
        screen(&mut ui, 80, 25);
        if other {
            control(&mut ui, KeyCode::F(7));
        } else {
            key(&mut ui, KeyCode::F(7));
            type_text(&mut ui, "42");
            key(&mut ui, KeyCode::Enter);
        }
        ui.advance_search();
        assert_eq!(ui.editor.cursor(), FileOffset::new(0x5D1));
        assert!(
            screen(&mut ui, 80, 25)
                .lines()
                .nth(1)
                .unwrap()
                .contains("00000510:")
        );
    }
}

#[test]
fn search_direction_and_other_are_available_in_view_and_keep_edit_keys_scoped() {
    let mut ui = ui(b"aaabaaa");
    let direct = KeyEvent::new(KeyCode::F(7), KeyModifiers::ALT);
    let other = KeyEvent::new(KeyCode::F(7), KeyModifiers::CONTROL);
    ui.key(direct);
    assert!(screen(&mut ui, 80, 25).contains("↑FRO"));
    key(&mut ui, KeyCode::F(7));
    assert!(screen(&mut ui, 80, 25).contains("[Backward•File"));
    key(&mut ui, KeyCode::Esc);
    ui.key(direct);
    assert!(screen(&mut ui, 80, 25).contains("↓FRO"));
    ui.key(other);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    assert!(ui.message.contains("Different byte at"));
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));

    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('4'));
    ui.key(other);
    assert_eq!(ui.pending_nibble, Some(4));
    assert!(screen(&mut ui, 80, 25).contains("[ Byte/Forward ]"));
    assert!(matches!(ui.dialog, Some(Dialog::Crypt(_))));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.pending_nibble, Some(4));
    ui.key(direct);
    assert!(ui.editor.is_editing());
    assert!(!ui.editor.is_searching());
    assert_eq!(
        ui.editor.search_direction(),
        hiewbie_core::SearchDirection::Forward
    );
    assert_eq!(bytes(&mut ui), b"aaabaaa");
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn crypt_help_runs_the_same_actions_as_its_footer() {
    use hiewbie_core::TransformAction;

    let fixture = b"ABCD";
    for (row, slot, label) in [
        (0, 2, "Size"),
        (1, 3, "Direct"),
        (2, 4, "Clear"),
        (3, 5, "ClrReg"),
        (5, 7, "Exit"),
        (6, 9, "Store"),
        (7, 10, "Load"),
    ] {
        let mut direct = ui(fixture);
        let mut via_help = ui(fixture);
        for ui in [&mut direct, &mut via_help] {
            key(ui, KeyCode::F(3));
            key(ui, KeyCode::Char('A'));
            ui.open_transform(TransformAction::Settings);
            ui.paste("XOR AL,55");
        }
        let draft = screen(&mut via_help, 80, 25);
        assert!(
            draft
                .lines()
                .last()
                .unwrap()
                .contains(&format!("{slot}{label}"))
        );
        key(&mut via_help, KeyCode::F(1));
        assert!(screen(&mut via_help, 80, 25).contains("[Crypt settings]"));
        for _ in 0..row {
            key(&mut via_help, KeyCode::Down);
        }
        assert_eq!(
            key(&mut via_help, KeyCode::Char(' ')),
            key(&mut direct, KeyCode::F(slot))
        );
        assert_eq!(screen(&mut via_help, 80, 25), screen(&mut direct, 80, 25));
        assert_eq!(via_help.crypt, direct.crypt);
        assert_eq!(via_help.pending_nibble, Some(0xA));
        assert_eq!(via_help.editor.cursor(), FileOffset::new(0));
        assert_eq!(bytes(&mut via_help), fixture);
        assert!(!via_help.editor.document().is_dirty());
    }
}

#[test]
fn crypt_help_preserves_focus_and_blocks_paste_in_program_preview_and_file() {
    use hiewbie_core::TransformAction;
    use hiewbie_core::transform::MAX_TRANSFORM_SOURCE;

    let fixture = [0x00, 0x55, 0xAA, 0xFF];
    let mut ui = ui(&fixture);
    let clipboard = KeyEvent::new(KeyCode::Insert, KeyModifiers::SHIFT);
    key(&mut ui, KeyCode::F(3));
    ui.open_transform(TransformAction::Value);
    assert!(ui.clipboard_key(clipboard, |limit| {
        assert_eq!(limit, MAX_TRANSFORM_SOURCE);
        Ok("XOR AL,55\r\nLOOP 1".into())
    }));
    let draft = screen(&mut ui, 80, 25);
    assert!(draft.contains("  2 LOOP 1"));
    assert!(!ui.has_input_caret());
    ui.update_held_modifiers(KeyModifiers::CONTROL, true);
    let modified = screen(&mut ui, 80, 25);
    assert!(!modified.lines().last().unwrap().contains("2Size"));
    control(&mut ui, KeyCode::F(2));
    ui.update_held_modifiers(KeyModifiers::NONE, false);
    // HIEW 8.63 keeps the Ctrl layer of the last key until the next key.
    assert_eq!(screen(&mut ui, 80, 25), modified);
    key(&mut ui, KeyCode::Left);
    assert_eq!(screen(&mut ui, 80, 25), draft);
    key(&mut ui, KeyCode::F(1));
    ui.paste("\x1b[20~\n");
    assert!(!ui.clipboard_key(clipboard, |_| panic!("Help may not access the clipboard")));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), draft);

    // A typed character opens the instruction field; Help keeps its text.
    key(&mut ui, KeyCode::Char('0'));
    assert!(ui.has_input_caret());
    let field = screen(&mut ui, 80, 25);
    assert!(field.contains("║ 0░"), "{field}");
    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 80, 25);
    assert!(help.contains("[Crypt instruction]"));
    assert!(
        help.contains("In a line just inserted, Enter stores it and closes the field."),
        "{help}"
    );
    assert!(!ui.has_input_caret());
    ui.paste("1");
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), field);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), draft);

    // F7 Exit keeps the program; F7 in edit then previews the unit at the cursor.
    key(&mut ui, KeyCode::F(1));
    for _ in 0..5 {
        key(&mut ui, KeyCode::Down);
    }
    key(&mut ui, KeyCode::Char(' '));
    assert!(ui.dialog.is_none());
    assert_eq!(ui.crypt.source, "XOR AL,55\nLOOP 1");
    assert_eq!(bytes(&mut ui), fixture);
    key(&mut ui, KeyCode::F(7));
    let finished = ui.editor.advance_transform().unwrap();
    assert!(finished);
    ui.report_transform_progress(Ok(finished));
    let preview = screen(&mut ui, 80, 25);
    assert!(preview.contains("+0000  55"));
    let footer = preview.lines().last().unwrap();
    assert!(footer.contains("9Export"));
    assert!(!footer.contains("9Store"));
    assert!(!footer.contains("10Load"));
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[Crypt preview]"));
    ui.paste("\n");
    key(&mut ui, KeyCode::Char(' '));
    assert!(screen(&mut ui, 80, 25).contains("Export Crypt preview"));
    assert!(ui.clipboard_key(clipboard, |limit| {
        assert_eq!(limit, 4096);
        Ok("output.bin".into())
    }));
    let path = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[Crypt file]"));
    ui.paste("other.bin\r");
    assert!(!ui.clipboard_key(clipboard, |_| panic!("Help may not access the clipboard")));
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    assert_eq!(screen(&mut ui, 80, 25), path);
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Continue);
    assert_eq!(screen(&mut ui, 80, 25), path);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), preview);
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), [0x55, 0x55, 0xAA, 0xFF]);
    assert!(ui.editor.document().is_dirty());
}

#[test]
fn crypt_window_edits_program_lines_as_hiew() {
    use hiewbie_core::TransformAction;

    let fixture = [0x00, 0x55];
    let mut ui = ui(&fixture);
    key(&mut ui, KeyCode::F(3));
    ui.open_transform(TransformAction::Settings);
    // Typing opens the field; Enter stores the line and edits the next one.
    type_text(&mut ui, "mov bl,1");
    key(&mut ui, KeyCode::Enter);
    let next = screen(&mut ui, 80, 25);
    assert!(next.contains("  1→mov bl,1"), "{next}");
    assert!(next.contains("║ ░░░"), "{next}");
    type_text(&mut ui, "loop 1");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Enter);
    assert!(!ui.has_input_caret());
    let list = screen(&mut ui, 80, 25);
    assert!(list.contains("  1→mov bl,1"), "{list}");
    assert!(list.contains("  2 loop 1"), "{list}");
    assert!(list.contains("  3   "), "{list}");

    // Enter edits the selected line in place.
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("║ mov bl,1░"));
    key(&mut ui, KeyCode::Backspace);
    type_text(&mut ui, "2");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("║ loop 1░"));
    key(&mut ui, KeyCode::Esc);

    // Insert adds an empty line after the selected one and edits it; Enter
    // stores it and closes the field as in HIEW. Delete removes it.
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Insert);
    type_text(&mut ui, "add al,bl");
    key(&mut ui, KeyCode::Enter);
    assert!(!ui.has_input_caret());
    assert_eq!(
        ui.crypt.source.as_str(),
        "",
        "the window keeps its draft until it closes"
    );
    let inserted = screen(&mut ui, 80, 25);
    assert!(inserted.contains("  1→mov bl,2"), "{inserted}");
    assert!(inserted.contains("  2 add al,bl"), "{inserted}");
    assert!(inserted.contains("  3 loop 1"), "{inserted}");
    key(&mut ui, KeyCode::Delete);
    let deleted = screen(&mut ui, 80, 25);
    assert!(deleted.contains("  2 loop 1"), "{deleted}");
    assert!(!deleted.contains("add al,bl"));

    // Pasted lines go before the selection; the field takes one line only.
    // Comment lines have no instruction number (CRY-01).
    key(&mut ui, KeyCode::End);
    ui.paste("; one\r\n; two");
    let pasted = screen(&mut ui, 80, 25);
    assert!(pasted.contains("║    ; one"), "{pasted}");
    assert!(pasted.contains("║    ; two"), "{pasted}");
    assert!(pasted.contains("║  3 "), "{pasted}");
    key(&mut ui, KeyCode::Enter);
    ui.paste("a\nb");
    let rejected = screen(&mut ui, 80, 25);
    assert!(
        rejected.contains("Paste one Crypt instruction at a time"),
        "{rejected}"
    );
    assert!(rejected.contains("║ ░░░"), "{rejected}");
    key(&mut ui, KeyCode::Esc);
    // Plus and Minus do not open the field.
    key(&mut ui, KeyCode::Char('+'));
    key(&mut ui, KeyCode::Char('-'));
    assert!(!ui.has_input_caret());

    key(&mut ui, KeyCode::F(7));
    assert!(ui.dialog.is_none());
    assert_eq!(ui.crypt.source, "mov bl,2\nloop 1\n; one\n; two");
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

/// The text of the cells `x0..=x1` on row `y`.
fn cell_text(cells: &ratatui::buffer::Buffer, x0: u16, x1: u16, y: u16) -> String {
    (x0..=x1).map(|x| cells[(x, y)].symbol()).collect()
}

/// HIEW 8.63 draws Crypt, CrySet and CryBlk in one window: the frame is at
/// 3,10 60×19 on 80×25 and at 3,20 60×29 on 100×35.
#[test]
fn crypt_window_matches_hiew_geometry() {
    use hiewbie_core::TransformAction;

    let panel = (Color::Black, Color::Gray);
    let selected = (Color::White, Color::Cyan);
    let colors = |cells: &ratatui::buffer::Buffer, x: u16, y: u16| {
        let cell = &cells[(x, y)];
        (cell.fg, cell.bg)
    };
    for (width, height, x) in [(80, 25, 10), (100, 35, 20)] {
        let bottom = height - 4;
        let mut windows = Vec::new();
        for action in [
            TransformAction::Value,
            TransformAction::Settings,
            TransformAction::Block,
        ] {
            let mut ui = ui(&[0x4C; 64]);
            if action == TransformAction::Block {
                ui.dispatch(Command::SelectFileBlock(FileRange {
                    offset: FileOffset::new(0),
                    len: 4,
                }));
                alt(&mut ui, KeyCode::F(3));
            } else {
                key(&mut ui, KeyCode::F(3));
                if action == TransformAction::Value {
                    key(&mut ui, KeyCode::F(7));
                } else {
                    control(&mut ui, KeyCode::F(7));
                }
            }
            assert!(matches!(ui.dialog, Some(Dialog::Crypt(_))));
            assert!(!ui.has_input_caret());
            let cells = screen_cells(&mut ui, width, height);
            windows.push(
                (2..height - 1)
                    .map(|y| cell_text(&cells, x - 2, x + 63, y))
                    .collect::<Vec<_>>(),
            );
            if action != TransformAction::Value {
                continue;
            }
            assert_eq!(
                cell_text(&cells, x - 2, x + 61, 2),
                format!("{}[x]", " ".repeat(61))
            );
            assert_eq!(colors(&cells, x + 59, 2), (Color::DarkGray, Color::Gray));
            assert_eq!(
                cell_text(&cells, x, x + 59, 3),
                format!("╔══[ Byte/Forward ]{}╗", "═".repeat(40))
            );
            assert_eq!(
                cell_text(&cells, x, x + 59, 4),
                format!("║  1→{}│ rax=00000000`00000000 ║", " ".repeat(30))
            );
            for (row, name) in [(5, "rbx"), (11, "rsp"), (12, "r8 "), (19, "r15")] {
                assert_eq!(
                    cell_text(&cells, x, x + 59, row),
                    format!("║{}│ {name}=00000000`00000000 ║", " ".repeat(34))
                );
            }
            for row in 20..bottom {
                assert_eq!(
                    cell_text(&cells, x, x + 59, row),
                    format!("║{}│{}║", " ".repeat(34), " ".repeat(23))
                );
            }
            assert_eq!(
                cell_text(&cells, x, x + 59, bottom),
                format!("╚{}╝", "═".repeat(58))
            );
            assert_eq!(colors(&cells, x - 2, 2), panel);
            assert_eq!(colors(&cells, x + 61, bottom + 1), panel);
            assert_eq!(colors(&cells, x + 1, 4), panel);
            for column in x + 2..=x + 34 {
                assert_eq!(colors(&cells, column, 4), selected);
            }
            assert_eq!(colors(&cells, x + 35, 4), panel);
            for (column, row) in [(x + 62, 3), (x + 63, bottom + 1), (x, bottom + 2)] {
                assert_eq!(cells[(column, row)].bg, Color::Black);
            }
            assert_ne!(cells[(x - 1, bottom + 2)].bg, Color::Black);
            let footer = cell_text(&cells, 0, width - 1, height - 1);
            if width == 80 {
                assert_eq!(
                    footer,
                    " 1Help   2Size   3Direct 4Clear  5ClrReg 6GoErr  7Exit   8       9Store 10Load  "
                );
                // GoErr waits for an error; the other labels are available.
                assert_eq!(colors(&cells, 42, 24), (Color::Gray, Color::Cyan));
                assert_eq!(colors(&cells, 50, 24), (Color::Black, Color::Cyan));
                assert_eq!(colors(&cells, 66, 24), (Color::Black, Color::Cyan));
            } else {
                assert!(footer.contains("7Exit"), "{footer}");
                assert!(footer.contains("10Load"), "{footer}");
                assert!(footer.contains("11"), "{footer}");
            }

            // The instruction field: a 34×3 frame centered on the screen.
            key(&mut ui, KeyCode::Char('x'));
            assert!(ui.has_input_caret());
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let cells = terminal.backend().buffer().clone();
            let (field_x, field_y) = ((width - 38) / 2 + 2, (height - 5) / 2 + 1);
            assert_eq!(
                cell_text(&cells, field_x + 33, field_x + 35, field_y - 1),
                "[x]"
            );
            assert_eq!(
                cell_text(&cells, field_x, field_x + 33, field_y),
                format!("╔{}╗", "═".repeat(32))
            );
            assert_eq!(
                cell_text(&cells, field_x, field_x + 33, field_y + 1),
                format!("║ x{} ║", "░".repeat(29))
            );
            for column in field_x + 2..field_x + 32 {
                assert_eq!(colors(&cells, column, field_y + 1), selected);
            }
            assert_eq!(
                terminal.get_cursor_position().unwrap(),
                (field_x + 3, field_y + 1).into()
            );
            // The field shadow hides the register text under it.
            assert_eq!(
                colors(&cells, field_x + 36, field_y),
                (Color::Black, Color::Black)
            );
            if width == 80 {
                assert_eq!(
                    cell_text(&cells, 0, 79, 24),
                    " 1Help   2       3       4       5       6       7       8       9      10      "
                );
            }
        }
        assert!(windows.windows(2).all(|pair| pair[0] == pair[1]));
    }
}

#[test]
fn crypt_window_title_follows_the_unit_and_direction() {
    use hiewbie_core::TransformAction;

    let mut ui = ui(&[0; 16]);
    key(&mut ui, KeyCode::F(3));
    ui.open_transform(TransformAction::Settings);
    for (keys, title) in [
        (&[][..], "╔══[ Byte/Forward ]═"),
        (&[KeyCode::F(2)][..], "╔══[ Word/Forward ]═"),
        (&[KeyCode::F(2)][..], "╔══[Dword/Forward ]═"),
        (&[KeyCode::F(2)][..], "╔══[Qword/Forward ]═"),
        (&[KeyCode::F(2), KeyCode::F(3)][..], "╔══[ Byte/Backward]═"),
    ] {
        for code in keys {
            key(&mut ui, *code);
        }
        let frame = screen(&mut ui, 80, 25);
        assert!(frame.lines().nth(3).unwrap().contains(title), "{frame}");
    }
}

/// HIEW 8.63 runs `xor al,55` once per F7 in Hex edit: 4C 69 becomes 19 69,
/// then 19 3C, and the cursor moves one byte each time.
#[test]
fn crypt_exit_keeps_the_program_and_edit_f7_applies_it_at_the_cursor() {
    let original = [0x4C, 0x69, 0x6E, 0x65];
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "xor al,55");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.crypt.source, "");
    key(&mut ui, KeyCode::F(7));
    assert!(ui.dialog.is_none());
    assert_eq!(ui.crypt.source, "xor al,55");
    assert_unchanged_editing(&mut ui, &original);

    for (expected, cursor) in [([0x19, 0x69, 0x6E, 0x65], 1), ([0x19, 0x3C, 0x6E, 0x65], 2)] {
        key(&mut ui, KeyCode::F(7));
        let finished = ui.editor.advance_transform().unwrap();
        ui.report_transform_progress(Ok(finished));
        assert!(ui.dialog.is_some());
        assert_eq!(ui.editor.cursor(), FileOffset::new(cursor - 1));
        key(&mut ui, KeyCode::Enter);
        assert!(ui.dialog.is_none());
        assert_eq!(bytes(&mut ui), expected);
        assert_eq!(ui.editor.cursor(), FileOffset::new(cursor));
        assert!(ui.editor.document().is_dirty());
        assert!(ui.editor.is_editing());
    }
    // The registers stay for the next run and the window shows them.
    key(&mut ui, KeyCode::F(7));
    let finished = ui.editor.advance_transform().unwrap();
    ui.report_transform_progress(Ok(finished));
    key(&mut ui, KeyCode::Esc);
    let window = screen(&mut ui, 80, 25);
    assert!(window.contains("  1→xor al,55"), "{window}");
    assert!(window.contains("│ rax=00000000`0000003C"), "{window}");
    key(&mut ui, KeyCode::Esc);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), [0x19, 0x69, 0x6E, 0x65]);
    key(&mut ui, KeyCode::Esc);
    assert_unchanged(&mut ui, &original);
}

/// The document holds `original` while the edit transaction is still open.
fn assert_unchanged_editing<S: ByteSource>(ui: &mut Ui<S>, original: &[u8]) {
    assert_eq!(bytes(ui), original);
    assert!(!ui.editor.document().is_dirty());
    assert!(ui.editor.is_editing());
}

/// CryBlk F7 leaves the window as HIEW does and previews the block before the
/// staged write that HIEW makes at once.
#[test]
fn cryblk_exit_previews_the_block_before_staging_it() {
    let original = [0x00, 0x4C, 0x69, 0x6E, 0xFF];
    let mut ui = ui(&original);
    ui.dispatch(Command::SelectFileBlock(FileRange {
        offset: FileOffset::new(1),
        len: 3,
    }));
    alt(&mut ui, KeyCode::F(3));
    ui.paste("xor al,55");
    key(&mut ui, KeyCode::F(7));
    assert!(matches!(ui.dialog, Some(Dialog::Crypt(_))));
    let finished = ui.editor.advance_transform().unwrap();
    ui.report_transform_progress(Ok(finished));
    let preview = screen(&mut ui, 80, 25);
    assert!(preview.contains("3 bytes at file offset 0x1"), "{preview}");
    assert!(preview.contains("+0000  19 3C 3B"), "{preview}");
    assert_unchanged(&mut ui, &original);
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("  1→xor al,55"));
    key(&mut ui, KeyCode::F(7));
    let finished = ui.editor.advance_transform().unwrap();
    ui.report_transform_progress(Ok(finished));
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(bytes(&mut ui), [0x00, 0x19, 0x3C, 0x3B, 0xFF]);
    assert!(ui.editor.document().is_dirty());
    assert_eq!(ui.crypt.source, "xor al,55");
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn crypt_goerr_targets_physical_lines_for_syntax_and_runtime_errors() {
    use hiewbie_core::TransformAction;

    let fixture = [0x00, 0x55];
    for (source, runtime, diagnostic, instruction) in [
        (
            "; note\nMOV BL,0\n\nBOGUS",
            false,
            "Unsupported Crypt opcode",
            "BOGUS",
        ),
        (
            "; café\r\nMOV BL,0\r\n\r\nDIV BL",
            true,
            "Division by 0",
            "DIV BL",
        ),
    ] {
        let mut direct = ui(&fixture);
        let mut via_help = ui(&fixture);
        for ui in [&mut direct, &mut via_help] {
            key(ui, KeyCode::F(3));
            ui.dispatch(Command::WriteByte(0xAA));
            key(ui, KeyCode::Char('A'));
            ui.open_transform(TransformAction::Value);
            ui.paste(source);
            // F7 keeps the program; F7 in edit runs it at the cursor.
            key(ui, KeyCode::F(7));
            assert!(ui.dialog.is_none());
            ui.open_transform(TransformAction::Value);
            if runtime {
                let error = ui.editor.advance_transform().unwrap_err();
                ui.report_transform_progress(Err(error.into()));
            }
            let failed = screen(ui, 80, 25);
            assert!(failed.contains(diagnostic), "{failed}");
            assert!(failed.contains("Line 2:"), "{failed}");
            key(ui, KeyCode::Up);
            key(ui, KeyCode::Up);
        }
        key(&mut direct, KeyCode::F(6));
        key(&mut via_help, KeyCode::F(1));
        for _ in 0..4 {
            key(&mut via_help, KeyCode::Down);
        }
        assert!(screen(&mut via_help, 80, 25).contains("GoErr"));
        key(&mut via_help, KeyCode::Char(' '));
        assert_eq!(screen(&mut via_help, 80, 25), screen(&mut direct, 80, 25));
        assert!(screen(&mut via_help, 80, 25).contains(diagnostic));
        key(&mut via_help, KeyCode::Enter);
        key(&mut via_help, KeyCode::Home);
        key(&mut via_help, KeyCode::Insert);
        key(&mut via_help, KeyCode::Char(';'));
        key(&mut via_help, KeyCode::Enter);
        key(&mut via_help, KeyCode::Esc);
        assert!(screen(&mut via_help, 80, 25).contains(&format!("║    ;{instruction}")));
        key(&mut via_help, KeyCode::F(1));
        for _ in 0..4 {
            key(&mut via_help, KeyCode::Down);
        }
        let stale = screen(&mut via_help, 80, 25);
        assert!(stale.contains("No instruction error for the current draft"));
        key(&mut via_help, KeyCode::Char(' '));
        assert_eq!(screen(&mut via_help, 80, 25), stale);
        assert_eq!(bytes(&mut via_help), [0xAA, 0x55]);
        assert_eq!(via_help.pending_nibble, Some(0xA));
        assert_eq!(via_help.editor.cursor(), direct.editor.cursor());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn command_arrows_share_document_navigation_and_preserve_modal_input() {
    use ratatui::crossterm::event::ModifierKeyCode;

    let fixture = b"one two three four five\n".repeat(90);
    for mode in [ViewMode::Text, ViewMode::Hex, ViewMode::Code] {
        let mut physical = ui(&fixture);
        let mut shortcut = ui(&fixture);
        for editor in [&mut physical, &mut shortcut] {
            editor.dispatch(Command::SetMode(mode));
            editor.dispatch(Command::Goto(FileOffset::new(0x20)));
            screen(editor, 80, 25);
        }

        control(&mut physical, KeyCode::End);
        shortcut.key(KeyEvent::new(KeyCode::Down, KeyModifiers::SUPER));
        assert_eq!(shortcut.editor.cursor(), physical.editor.cursor());
        assert_eq!(screen(&mut shortcut, 80, 25), screen(&mut physical, 80, 25));

        control(&mut physical, KeyCode::Home);
        let command = KeyCode::Modifier(ModifierKeyCode::LeftSuper);
        shortcut.key(KeyEvent::new(command, KeyModifiers::SUPER));
        key(&mut shortcut, KeyCode::Up);
        shortcut.key(KeyEvent::new_with_kind(
            command,
            KeyModifiers::SUPER,
            KeyEventKind::Release,
        ));
        assert_eq!(shortcut.editor.cursor(), FileOffset::new(0));
        assert_eq!(screen(&mut shortcut, 80, 25), screen(&mut physical, 80, 25));

        key(&mut shortcut, KeyCode::Down);
        assert!(shortcut.editor.cursor().get() < fixture.len() as u64 / 2);
        key(&mut shortcut, KeyCode::F(1));
        let help = screen(&mut shortcut, 88, 110);
        assert!(help.contains("Cmd-Up") && help.contains("Cmd-Down"));
        key(&mut shortcut, KeyCode::Esc);

        key(&mut shortcut, KeyCode::F(7));
        type_text(&mut shortcut, "1234");
        key(&mut shortcut, KeyCode::Left);
        shortcut.key(KeyEvent::new(KeyCode::Down, KeyModifiers::SUPER));
        assert!(
            matches!(&shortcut.dialog, Some(Dialog::Search(search)) if search.input().split_whitespace().collect::<String>() == "1234")
        );
        assert_eq!(bytes(&mut shortcut), fixture);
        assert!(!shortcut.editor.document().is_dirty());
    }
}

#[test]
fn held_shift_recovers_repeat_search_from_unmodified_function_events() {
    let mut ui = ui(b"a--a--a");
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "61");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));

    ui.update_held_modifiers(KeyModifiers::SHIFT, true);
    for (slot, match_at) in [(7, 3), (19, 6)] {
        key(&mut ui, KeyCode::F(slot));
        assert!(ui.editor.is_searching());
        assert!(ui.dialog.is_none());
        ui.advance_search();
        assert_eq!(ui.editor.cursor(), FileOffset::new(match_at));
    }

    ui.update_held_modifiers(KeyModifiers::NONE, false);
    key(&mut ui, KeyCode::F(19));
    assert!(!ui.editor.is_searching());
    key(&mut ui, KeyCode::F(7));
    assert!(matches!(ui.dialog, Some(Dialog::Search(_))));
}

#[test]
fn explicit_shift_on_an_extended_function_key_needs_no_modifier_edge() {
    let mut ui = ui(b"a--a--a");
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "61");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));

    ui.key(KeyEvent::new(KeyCode::F(19), KeyModifiers::SHIFT));
    assert!(ui.editor.is_searching());
    assert!(ui.dialog.is_none());
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    key(&mut ui, KeyCode::F(19));
    assert!(!ui.editor.is_searching());

    ui.update_held_modifiers(KeyModifiers::SHIFT | KeyModifiers::ALT, true);
    key(&mut ui, KeyCode::F(19));
    assert!(!ui.editor.is_searching());
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
}

#[test]
fn text_search_keeps_visible_context_and_centers_the_next_offscreen_hit() {
    let source: String = (0..70)
        .map(|line| {
            if line == 65 {
                return "NEEDLE at start of line\r\n".into();
            }
            let text = if [6, 35].contains(&line) {
                "xyzNEEDLEtail"
            } else {
                "plain text"
            };
            format!("line {line:02} {text}\r\n")
        })
        .collect();
    let mut ui = ui(source.as_bytes());
    ui.dispatch(Command::SetMode(ViewMode::Text));
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "NEEDLE");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let first = terminal.backend().buffer();
    assert_eq!(first[(1, 1)].symbol(), "l");
    let row_text = |buffer: &ratatui::buffer::Buffer, row| {
        (1..25)
            .map(|column| buffer[(column, row)].symbol())
            .collect::<String>()
    };
    assert!(row_text(first, 1).starts_with("line 00 plain text"));
    assert!(row_text(first, 7).starts_with("line 06 xyzNEEDLEtail"));
    for column in 12..18 {
        let cell = &first[(column, 7)];
        assert_eq!((cell.fg, cell.bg), (Color::Blue, Color::Gray));
    }
    assert_eq!(first[(11, 7)].bg, Color::Blue);
    assert_eq!(first[(18, 7)].bg, Color::Blue);

    ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
    ui.advance_search();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let second = terminal.backend().buffer();
    assert!(row_text(second, 1).starts_with("line 24 plain text"));
    assert!(row_text(second, 12).starts_with("line 35 xyzNEEDLEtail"));
    assert_eq!(
        ui.editor.cursor().get() as usize,
        source.match_indices("NEEDLE").nth(1).unwrap().0
    );

    key(&mut ui, KeyCode::Backspace);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert!(row_text(terminal.backend().buffer(), 1).starts_with("line 24 plain text"));
    key(&mut ui, KeyCode::Backspace);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let restored = terminal.backend().buffer();
    assert!(row_text(restored, 1).starts_with("line 00 plain text"));
    assert!(row_text(restored, 7).starts_with("line 06 xyzNEEDLEtail"));
    ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
    ui.advance_search();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let third = terminal.backend().buffer();
    assert!(row_text(third, 1).starts_with("line 54 plain text"));
    assert!(row_text(third, 12).starts_with("NEEDLE at start of line"));
    assert_eq!(bytes(&mut ui), source.as_bytes());
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn search_bar_labels_alignment_and_assembly_and_searches_assembled_bytes() {
    let original = [0x90, 0x8B, 0xC3, 0xCC, 0xC3];
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(7));
    let frame = screen(&mut ui, 80, 25);
    let footer = frame.lines().last().unwrap();
    assert!(footer.contains("6Utf16") && footer.contains("7Asm"));

    type_text(&mut ui, "CC");
    let frame = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(6));
    assert_eq!(screen(&mut ui, 80, 25), frame);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "bogus");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Illegal instruction"));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    assert!(
        matches!(&ui.dialog, Some(Dialog::Search(search)) if search.input() == "CC " && search.assembly.is_none())
    );
    key(&mut ui, KeyCode::F(7));
    let frame = screen(&mut ui, 80, 25);
    assert!(
        frame
            .lines()
            .nth(17)
            .unwrap()
            .contains("CodeSize: 32, CommandSelect: Off")
    );
    assert!(
        frame
            .lines()
            .last()
            .unwrap()
            .contains("2OpSize 3       4Select")
    );
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::F(4));
    let frame = screen(&mut ui, 80, 25);
    assert!(
        frame
            .lines()
            .nth(17)
            .unwrap()
            .contains("CodeSize: 64, CommandSelect: On")
    );
    ui.paste("ret");
    key(&mut ui, KeyCode::Enter);
    assert!(
        matches!(&ui.dialog, Some(Dialog::Search(search)) if search.input() == "CC C3 " && search.assembly.is_some())
    );
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor().get(), 3);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn h19_search_picker_restores_the_parent_and_repeats_the_chosen_bytes() {
    let source: Vec<u8> =
        serde_json::from_str(include_str!("../../../../tests/fixtures/h19-search.json")).unwrap();
    for mode in [ViewMode::Text, ViewMode::Hex, ViewMode::Code] {
        let mut ui = ui(&source);
        ui.dispatch(Command::SetMode(mode));
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::F(4));
        type_text(&mut ui, "mov al,cl");
        key(&mut ui, KeyCode::Enter);
        for (width, height, left, top) in [(80, 25, 25, 12), (100, 35, 35, 17)] {
            let frame = screen(&mut ui, width, height);
            assert!(
                frame
                    .lines()
                    .nth(top - 1)
                    .unwrap()
                    .contains("Select command")
            );
            assert!(!frame.contains("CommandSelect"));
            assert!(!ui.has_input_caret());
            for (row, value) in [(top, "88C8"), (top + 1, "8AC1")] {
                assert_eq!(
                    frame
                        .lines()
                        .nth(row)
                        .unwrap()
                        .chars()
                        .skip(left)
                        .take(4)
                        .collect::<String>(),
                    value
                );
            }
        }
        key(&mut ui, KeyCode::Down);
        let cells = screen_cells(&mut ui, 80, 25);
        assert_eq!(cells[(25, 12)].fg, Color::Blue);
        assert_eq!(cells[(25, 13)].fg, Color::White);
        key(&mut ui, KeyCode::Esc);
        let restored = screen(&mut ui, 80, 25);
        assert!(restored.contains("mov al,cl") && restored.contains("CommandSelect"));
        assert!(ui.has_input_caret());
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Down);
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Esc);
        assert!(matches!(&ui.dialog, Some(Dialog::Search(s)) if s.input() == "8A C1 "));
        key(&mut ui, KeyCode::Enter);
        for hit in [12, 28, 44] {
            if hit != 12 {
                ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
            }
            ui.advance_search();
            assert_eq!(
                ui.editor.last_search_match(),
                Some(FileRange {
                    offset: FileOffset::new(hit),
                    len: 2
                }),
                "{mode:?}"
            );
            assert_eq!(ui.editor.cursor(), FileOffset::new(hit), "{mode:?}");
            key(&mut ui, KeyCode::F(7));
            assert!(matches!(&ui.dialog, Some(Dialog::Search(s)) if s.input() == "8A C1 "));
            key(&mut ui, KeyCode::Esc);
            assert_eq!(ui.editor.cursor(), FileOffset::new(hit));
            if mode == ViewMode::Text && hit == 0x1c {
                let frame = screen(&mut ui, 80, 25);
                let title = frame.lines().next().unwrap();
                assert!(title.contains("0000001C"), "{title}");
            }
        }
        assert_unchanged(&mut ui, &source);
    }
}

#[test]
fn h19_scoped_choice_survives_goto_mode_changes_resets_and_cancel() {
    let source: Vec<u8> =
        serde_json::from_str(include_str!("../../../../tests/fixtures/h19-search.json")).unwrap();
    let mut ui = ui(&source);
    let repeat = KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT);
    ui.dispatch(Command::SelectFileBlock(FileRange {
        offset: FileOffset::new(12),
        len: 34,
    }));
    control(&mut ui, KeyCode::Home);
    for code in [KeyCode::F(7), KeyCode::F(4), KeyCode::F(7), KeyCode::F(4)] {
        key(&mut ui, code);
    }
    type_text(&mut ui, "mov al,cl");
    for code in [
        KeyCode::Enter,
        KeyCode::Down,
        KeyCode::Enter,
        KeyCode::Esc,
        KeyCode::Enter,
    ] {
        key(&mut ui, code);
    }
    let check = |ui: &mut Ui<MemorySource>, at, direction| {
        ui.advance_search();
        assert_eq!(
            ui.editor.last_search_match(),
            Some(FileRange {
                offset: FileOffset::new(at),
                len: 2
            })
        );
        assert_eq!(ui.editor.cursor(), FileOffset::new(at));
        assert!(ui.editor.search_uses_block());
        assert_eq!(ui.editor.search_direction(), direction);
    };
    check(&mut ui, 12, SearchDirection::Forward);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "1");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    ui.key(repeat);
    check(&mut ui, 28, SearchDirection::Forward);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    ui.key(repeat);
    check(&mut ui, 44, SearchDirection::Forward);
    control(&mut ui, KeyCode::Home);
    ui.key(repeat);
    check(&mut ui, 12, SearchDirection::Forward);
    ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::ALT));
    control(&mut ui, KeyCode::End);
    ui.key(repeat);
    check(&mut ui, 44, SearchDirection::Backward);
    ui.key(repeat);
    check(&mut ui, 28, SearchDirection::Backward);
    key(&mut ui, KeyCode::F(7));
    assert!(matches!(&ui.dialog,Some(Dialog::Search(s)) if s.block_area && s.input()=="8A C1 "));
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::Esc);
    // FK-42: as in HIEW 8.63, the repeat takes the canceled direction.
    ui.key(repeat);
    check(&mut ui, 44, SearchDirection::Forward);
    assert_unchanged(&mut ui, &source);
}

#[test]
fn h19_unicode_oem_query_preserves_alignment_and_case_after_cancel() {
    let source: Vec<u8> =
        serde_json::from_str(include_str!("../../../../tests/fixtures/h19-search.json")).unwrap();
    let mut ui = ui(&source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    for code in [
        KeyCode::F(8),
        KeyCode::End,
        KeyCode::Up,
        KeyCode::Enter,
        KeyCode::F(7),
    ] {
        key(&mut ui, code);
    }
    assert!(ui.text.encoding.uses_legacy_unicode());
    type_text(&mut ui, "a");
    let repeat = KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT);
    for (first, second) in [(90, 100), (95, 105)] {
        if first == 95 {
            control(&mut ui, KeyCode::Home);
            key(&mut ui, KeyCode::F(7));
            key(&mut ui, KeyCode::F(6));
        }
        key(&mut ui, KeyCode::Enter);
        for at in [first, second] {
            if at == second {
                ui.key(repeat);
            }
            ui.advance_search();
            assert_eq!(
                ui.editor.last_search_match(),
                Some(FileRange {
                    offset: FileOffset::new(at),
                    len: 2
                })
            );
        }
    }
    control(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::Tab);
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(105)));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.cursor(), FileOffset::new(105));
    control(&mut ui, KeyCode::Home);
    ui.key(repeat);
    ui.advance_search();
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(105)));
    assert_unchanged(&mut ui, &source);
}

#[test]
fn search_assembler_uses_the_selected_encoding_and_keeps_appending() {
    let source = [0x90, 0x66, 0x90, 0xc3];
    let mut ui = ui(&source);
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::F(4));
    ui.paste("nop");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Select command"));
    assert!(!ui.has_input_caret());
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search)) if search.input() == "66 90 "));
    assert!(ui.has_input_caret());
    ui.paste("ret");
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search)) if search.input() == "66 90 C3 "));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn h19_decode_asm_mask_searches_immediately_and_repeats_variable_width_hits() {
    let source: Vec<u8> = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/h19-instruction-masks.json"
    ))
    .unwrap();
    let mut ui = ui(&source);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "*ret*");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none(), "{}", screen(&mut ui, 80, 25));
    for (hit, len) in [(1, 1), (3, 3), (7, 1), (9, 3), (13, 1), (15, 1)] {
        if hit != 1 {
            ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
        }
        ui.advance_search();
        assert_eq!(ui.editor.cursor(), FileOffset::new(hit));
        assert_eq!(ui.editor.last_search_match().unwrap().len, len);
    }
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn h19_decode_masks_keep_the_displayed_direction_on_enter_and_repeat() {
    let source: Vec<u8> = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/h19-instruction-masks.json"
    ))
    .unwrap();
    for (direction, expected) in [
        ("Forward", [(9, 3), (13, 1)]),
        ("Backward", [(7, 1), (3, 3)]),
    ] {
        let mut ui = ui(&source);
        ui.dispatch(Command::SetMode(ViewMode::Code));
        ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)));
        ui.dispatch(Command::Goto(FileOffset::new(8)));
        key(&mut ui, KeyCode::F(7));
        if direction == "Backward" {
            key(&mut ui, KeyCode::F(2));
        }
        assert!(screen(&mut ui, 80, 25).contains(direction));
        key(&mut ui, KeyCode::F(7));
        type_text(&mut ui, "*ret*");
        key(&mut ui, KeyCode::Enter);
        for (index, (start, width)) in expected.into_iter().enumerate() {
            if index != 0 {
                ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
            }
            ui.advance_search();
            assert!(ui.dialog.is_none());
            assert_eq!(ui.editor.cursor(), FileOffset::new(start));
            let hit = ui.editor.last_search_match().unwrap();
            assert_eq!((hit.offset.get(), hit.len), (start, width));
        }
        assert_eq!(bytes(&mut ui), source);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn h19_mask_repeat_at_the_last_row_is_quiet_but_a_scan_can_still_miss() {
    for (source, query, first, len, alert) in [
        (&[0x90, 0xc3][..], "*ret*", 1, 1, false),
        (&[0x90, 0xc2, 3, 0][..], "*ret*", 1, 3, false),
        (&[0x90, 0xc3, 0x90][..], "*ret*", 1, 1, true),
        (&[0x90, 0xc3][..], "nop/ret*", 0, 2, true),
    ] {
        let mut ui = ui(source);
        ui.dispatch(Command::SetMode(ViewMode::Code));
        ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)));
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::F(7));
        type_text(&mut ui, query);
        key(&mut ui, KeyCode::Enter);
        ui.advance_search();
        assert_eq!(ui.editor.cursor(), FileOffset::new(first));
        assert_eq!(ui.editor.last_search_match().unwrap().len, len);
        for _ in 0..2 {
            ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
            ui.advance_search();
            assert!(!ui.editor.is_searching());
            assert_eq!(
                screen(&mut ui, 80, 25).contains("Target not found"),
                alert,
                "{source:?} {query}"
            );
            if alert {
                let boundary = source.len() - 1;
                let frame = screen(&mut ui, 80, 25);
                assert!(
                    frame
                        .lines()
                        .next()
                        .unwrap()
                        .contains(&format!("{boundary:08X}│"))
                );
                key(&mut ui, KeyCode::Esc);
            }
            assert!(ui.dialog.is_none());
            assert_eq!(ui.editor.cursor(), FileOffset::new(first));
        }
        key(&mut ui, KeyCode::F(7));
        assert!(matches!(ui.dialog, Some(Dialog::Search(_))));
        key(&mut ui, KeyCode::Esc);
        assert_eq!(bytes(&mut ui), source);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn h19_mask_prefill_scope_cancellation_and_history_stay_in_decode() {
    let source = [0x90, 0xc3, 0x90, 0xc2, 3, 0, 0x90, 0xc3];
    let mut ui = ui(&source);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "90");
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(4));
    ui.paste("*ret*");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    key(&mut ui, KeyCode::F(7));
    assert!(
        matches!(&ui.dialog,Some(Dialog::Search(search)) if search.input().is_empty() && search.assembly.is_none())
    );
    key(&mut ui, KeyCode::F(7));
    assert!(screen(&mut ui, 100, 35).contains("*ret*"));
    type_text(&mut ui, "n?p");
    assert!(screen(&mut ui, 100, 35).contains("n?p"));
    assert!(!screen(&mut ui, 100, 35).contains("*ret*"));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    assert_eq!(ui.editor.last_search_match().unwrap().len, 3);
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "nop/ret*");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(6));
    assert_eq!(ui.editor.last_search_match().unwrap().len, 2);
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn h19_hex_and_forced_assembly_keep_the_existing_byte_preview() {
    let source = [0x90, 0x8b, 4, 0x48, 0xc3];
    for (mode, confirm) in [
        (
            ViewMode::Hex,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        ),
        (
            ViewMode::Code,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL),
        ),
        (
            ViewMode::Code,
            KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL),
        ),
    ] {
        let mut ui = ui(&source);
        ui.dispatch(Command::SetMode(mode));
        ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::F(7));
        type_text(&mut ui, "*ret*");
        ui.key(confirm);
        assert!(screen(&mut ui, 80, 25).contains("Illegal instruction"));
        assert!(!ui.editor.is_searching());
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        key(&mut ui, KeyCode::Esc);
        ui.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        type_text(&mut ui, "mov eax,[eax+ecx*2]");
        ui.key(confirm);
        assert!(
            matches!(&ui.dialog,Some(Dialog::Search(search)) if search.input()=="8B 04 48 " && search.assembly.is_some()),
            "{}",
            screen(&mut ui, 80, 25)
        );
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::Enter);
        ui.advance_search();
        assert_eq!(ui.editor.cursor(), FileOffset::new(1));
        assert_eq!(ui.editor.last_search_match().unwrap().len, 3);
        assert_eq!(bytes(&mut ui), source);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn h19_aarch64_register_lists_remain_assembly_in_decode() {
    // ld1 {v0.8b}, [x0], 8 from the checked AArch64 assembly corpus.
    let bytes = [0, 0x70, 0xdf, 0x0c];
    let mut ui = ui(&bytes);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::Aarch64)));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "ld1 {v0.8b}, [x0], 8");
    key(&mut ui, KeyCode::Enter);
    assert!(
        matches!(&ui.dialog,Some(Dialog::Search(search)) if search.input()=="00 70 DF 0C " && search.assembly.is_some()),
        "{}",
        screen(&mut ui, 80, 25)
    );
    assert!(!ui.editor.is_searching());
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn h19_mask_requires_a_marked_block_and_does_not_consume_a_partial_return() {
    let source = [0x90, 0xc3, 0x90, 0xc2, 3, 0, 0x90, 0xc3];
    let mut ui = ui(&source);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    let search = |ui: &mut Ui<MemorySource>| {
        key(ui, KeyCode::F(7));
        key(ui, KeyCode::F(4));
        key(ui, KeyCode::F(7));
        type_text(ui, "*ret*");
        key(ui, KeyCode::Enter);
    };
    search(&mut ui);
    assert!(screen(&mut ui, 80, 25).contains("Block not marked"));
    assert!(!ui.editor.is_searching());
    key(&mut ui, KeyCode::Esc);
    for position in [2, 4] {
        ui.dispatch(Command::Goto(FileOffset::new(position)));
        key(&mut ui, KeyCode::Char('*'));
    }
    ui.dispatch(Command::Goto(FileOffset::new(0)));
    search(&mut ui);
    ui.advance_search();
    assert!(screen(&mut ui, 80, 25).contains("Target not found"));
    assert!(ui.editor.last_search_match().is_none());
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn h19_mask_by_byte_finds_an_embedded_return_and_by_command_skips_it() {
    for (step, hit) in [(false, 6), (true, 1)] {
        let source = [0xb8, 0xc3, 0, 0, 0, 0x90, 0xc3];
        let mut ui = ui(&source);
        ui.dispatch(Command::SetMode(ViewMode::Code));
        ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::F(7));
        if step {
            key(&mut ui, KeyCode::F(6));
        }
        type_text(&mut ui, "*ret*");
        key(&mut ui, KeyCode::Enter);
        ui.advance_search();
        assert_eq!(ui.editor.cursor(), FileOffset::new(hit));
        assert_eq!(bytes(&mut ui), source);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn search_assembler_keeps_relative_instruction_semantics_and_exposes_byte_step() {
    let encode = |address| {
        hiewbie_core::assembly::assemble(
            "jmp 10",
            DecodeMode::X86_32,
            Endian::Little,
            hiewbie_core::formats::VirtualAddress::new(address),
            |_| None,
        )
        .unwrap()
        .remove(0)
    };
    let first = encode(0);
    let second = encode(8);
    assert_ne!(first, second);
    let mut source = first;
    source.resize(8, 0x90);
    source.extend(second);

    let mut ui = ui(&source);
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(7));
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .last()
            .unwrap()
            .contains("6ByCmd")
    );
    key(&mut ui, KeyCode::F(6));
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .last()
            .unwrap()
            .contains("6ByByte")
    );
    key(&mut ui, KeyCode::F(6));
    type_text(&mut ui, "jmp 10");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(8));
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn search_assembler_uses_mapped_template_from_an_unmapped_header() {
    let mut source = aarch64_images::arm64_elf(false);
    source[18..20].copy_from_slice(&62u16.to_le_bytes()); // x86-64 ELF.
    source[0x100..].fill(0xcc);
    source[0xf0..0xf2].copy_from_slice(&[0x90, 0xc3]);
    source[0x100..0x107].copy_from_slice(&[0x0f, 0x84, 0x1a, 0, 0, 0, 0xc3]);
    source[0x110..0x117].copy_from_slice(&[0x0f, 0x84, 0x0a, 0, 0, 0, 0xc3]);
    let mut ui = ui(&source);
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(4));
    type_text(&mut ui, "jz 140002020");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Select command"));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    type_text(&mut ui, "ret");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("Hex: 0F 84 1A 00 00 00 C3"));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    let first = ui.editor.last_search_match().unwrap();
    assert_eq!((first.offset, first.len), (FileOffset::new(0x100), 7));
    ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
    ui.advance_search();
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(0x110)));

    ui.dispatch(Command::Goto(FileOffset::new(0)));
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "90");
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "ret");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("Hex: 90 C3"));
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    let mixed = ui.editor.last_search_match().unwrap();
    assert_eq!((mixed.offset, mixed.len), (FileOffset::new(0xf0), 2));
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn search_assembler_history_reassembles_a_slash_sequence_after_raw_base_changes() {
    // Both branches target 10h. Only the first does so with a zero base;
    // the second reaches the same target after the raw base moves to 20h.
    let original = [
        0xe9, 0x0b, 0, 0, 0, 0xc3, 0xcc, 0xcc, 0xe9, 0xe3, 0xff, 0xff, 0xff, 0xc3,
    ];
    let mut ui = ui(&original);
    ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(6));
    type_text(&mut ui, "jmp 10 / ret");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("Hex: E9 0B 00 00 00 C3"));
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(0)));

    ui.dispatch(Command::SetRawBase(
        hiewbie_core::formats::VirtualAddress::new(0x20),
    ));
    key(&mut ui, KeyCode::F(7));
    assert!(screen(&mut ui, 80, 25).contains("Hex: E9 EB FF FF FF C3"));
    type_text(&mut ui, "CC");
    key(&mut ui, KeyCode::PageDown);
    let history = screen(&mut ui, 80, 25);
    assert!(history.contains("ByByte] jmp"), "{history}");
    assert!(
        ui.search_history
            .latest()
            .unwrap()
            .pattern()
            .contains("ByByte] jmp 10 / ret")
    );
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Hex: E9 EB FF FF FF C3"));
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(8)));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn search_assembler_history_preserves_branch_forms_across_displacement_ranges() {
    let mut source = vec![0xcc; 0x10a];
    source[..7].copy_from_slice(&[0x0f, 0x84, 0x0a, 0, 0, 0, 0xc3]);
    source[0x20..0x23].copy_from_slice(&[0x74, 0xee, 0xc3]);
    // The preview's placeholder must not match this branch to a different target.
    source[0x40..0x43].copy_from_slice(&[0x74, 0, 0xc3]);
    source[0x103..].copy_from_slice(&[0x0f, 0x84, 0x07, 0xff, 0xff, 0xff, 0xc3]);

    for (choose_near, preview, expected_hit, len) in [
        (true, "0F 84 07 FF FF FF C3", 0x103, 7),
        (false, "74 ?? C3", 0x20, 3),
    ] {
        let mut ui = ui(&source);
        ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::F(4));
        type_text(&mut ui, "jz 10");
        key(&mut ui, KeyCode::Enter);
        assert!(screen(&mut ui, 80, 25).contains("Select command"));
        if choose_near {
            key(&mut ui, KeyCode::Down);
        }
        key(&mut ui, KeyCode::Enter);
        type_text(&mut ui, "ret");
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::Enter);
        ui.advance_search();
        assert_eq!(
            ui.editor.last_search_hit(),
            Some(FileOffset::new(if choose_near { 0 } else { 0x20 }))
        );

        ui.dispatch(Command::Goto(FileOffset::new(0x103)));
        key(&mut ui, KeyCode::F(7));
        let frame = screen(&mut ui, 80, 25);
        assert!(frame.contains(&format!("Hex: {preview}")), "{frame}");
        type_text(&mut ui, "CC");
        key(&mut ui, KeyCode::PageDown);
        assert!(screen(&mut ui, 80, 25).contains("ByCmd] jz"));
        key(&mut ui, KeyCode::Enter);
        let frame = screen(&mut ui, 80, 25);
        assert!(frame.contains(&format!("Hex: {preview}")), "{frame}");

        if !choose_near {
            key(&mut ui, KeyCode::F(2));
        }
        key(&mut ui, KeyCode::Enter);
        ui.advance_search();
        let hit = ui.editor.last_search_match().unwrap();
        assert_eq!((hit.offset, hit.len), (FileOffset::new(expected_hit), len));
        assert_eq!(bytes(&mut ui), source);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn search_assembler_appends_a_sequence_at_the_address_after_the_existing_prefix() {
    let original = [0x90, 0xe9, 0x0a, 0, 0, 0, 0xc3];
    let mut ui = ui(&original);
    ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "nop");
    key(&mut ui, KeyCode::Enter);
    type_text(&mut ui, "jmp 10 / ret");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Esc);
    let preview = screen(&mut ui, 80, 25);
    assert!(preview.contains("Hex: 90 E9 0A 00 00 00 C3"), "{preview}");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(
        ui.editor.last_search_match().unwrap().len,
        original.len() as u64
    );
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(0)));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn search_assembler_byte_step_can_match_inside_an_instruction() {
    let source = [0xB8, 0x90, 0, 0, 0, 0x90];
    let mut ui = ui(&source);
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(6));
    type_text(&mut ui, "nop");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn hex_search_marks_only_the_selected_byte_but_repeats_the_entire_match() {
    let wildcard = b"!AQA--AAAB--AZA";
    let exact = b"...............ABCD!";
    let overlap = b"AAAABAAACCCAAA";
    for (width, height) in [(80, 25), (100, 35)] {
        for (fixture, query, hits, len) in [
            (wildcard.as_slice(), "41 ?? 41", &[1, 6, 12][..], 3),
            (exact.as_slice(), "41424344", &[15][..], 4),
            (overlap.as_slice(), "4141", &[0, 2, 5, 11][..], 2),
        ] {
            let mut app = ui(fixture);
            key(&mut app, KeyCode::F(7));
            if let Some((before, after)) = query.split_once("??") {
                type_text(&mut app, before);
                app.key(KeyEvent::new(
                    KeyCode::Char('?'),
                    KeyModifiers::ALT | KeyModifiers::SHIFT,
                ));
                type_text(&mut app, after);
            } else {
                type_text(&mut app, query);
            }
            key(&mut app, KeyCode::Enter);
            for (index, &offset) in hits.iter().enumerate() {
                if index != 0 {
                    app.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
                }
                app.advance_search();
                let position = FileOffset::new(offset);
                assert_eq!(app.editor.cursor(), position);
                assert_eq!(
                    app.editor.last_search_match(),
                    Some(hiewbie_core::formats::FileRange {
                        offset: position,
                        len,
                    }),
                );
                let frame = screen_cells(&mut app, width, height);
                // The two digits and one character cell carry DOS attribute 71h.
                let selected: Vec<_> = (1..height - 1)
                    .flat_map(|y| (0..width).map(move |x| (x, y)))
                    .filter(|&(x, y)| replace_window_tests::attribute(&frame, x, y) == 0x71)
                    .collect();
                let byte = u16::try_from(offset).unwrap();
                let x = 13 + 3 * byte;
                assert_eq!(
                    selected,
                    [(x, 1), (x + 1, 1), (62 + byte, 1)],
                    "{query} at {width}x{height}"
                );
                let mut baseline = ui(fixture);
                baseline.dispatch(Command::Goto(position));
                let expected = screen_cells(&mut baseline, width, height);
                let body = usize::from(width)..usize::from(width) * usize::from(height - 1);
                assert_eq!(frame.content[body.clone()], expected.content[body]);
                assert_unchanged(&mut app, fixture);
            }
        }
    }
}

#[test]
fn search_preserves_the_full_match_across_hex_decode_and_text() {
    let fixture = b"zzABCy";
    let mut ui = ui(fixture);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "414243");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(
        ui.editor.last_search_match(),
        Some(hiewbie_core::formats::FileRange {
            offset: FileOffset::new(2),
            len: 3,
        }),
    );
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    let highlighted = |terminal: &Terminal<TestBackend>| {
        terminal.backend().buffer().content[80..80 * 24]
            .iter()
            .filter(|cell| cell.bg == Color::Gray && cell.fg == Color::Blue)
            .map(|cell| cell.symbol())
            .collect::<String>()
    };
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(highlighted(&terminal), "41A");

    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(highlighted(&terminal), "414243");

    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(highlighted(&terminal), "ABC");
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());

    ui.editor.dispatch(Command::BeginEdit).unwrap();
    ui.editor.dispatch(Command::WriteByte(b'X')).unwrap();
    assert_eq!(ui.editor.last_search_match(), None);
}

#[test]
fn reference_browser_pages_shows_source_bytes_and_reopens_on_backspace() {
    use hiewbie_core::{ReferenceListProgress, ReferenceScope};

    let target = 0x300u64;
    let mut image = vec![0x90; target as usize + 1];
    for at in (0..65 * 5).step_by(5) {
        image[at] = 0xe9;
        image[at + 1..at + 5].copy_from_slice(&((target as usize - at - 5) as i32).to_le_bytes());
    }
    let mut ui = ui(&image);
    ui.dispatch(Command::Goto(FileOffset::new(target)));
    ui.dispatch(Command::OpenReferenceList {
        scope: Some(ReferenceScope::Image),
        raw_pointers: None,
    });
    assert!(matches!(ui.dialog, Some(Dialog::References(_))));
    assert!(screen(&mut ui, 100, 25).contains("Scanning"));
    for _ in 0..100 {
        if ui.editor.step_reference_list(1024).unwrap() == ReferenceListProgress::More {
            break;
        }
    }
    let first = screen(&mut ui, 100, 25);
    for marker in [
        "References to raw VA 300",
        "File 0..301",
        "LE Cmd",
        "Decode forward from scope start",
        "64 hits",
        "Branch",
        "E9FB020000",
    ] {
        assert!(first.contains(marker), "missing {marker}: {first}");
    }
    key(&mut ui, KeyCode::PageDown);
    for _ in 0..8 {
        if ui.editor.step_reference_list(1024).unwrap() == ReferenceListProgress::Complete {
            break;
        }
    }
    let second = screen(&mut ui, 100, 25);
    assert!(second.contains("Page 2"));
    ui.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT));
    assert_eq!(ui.editor.cursor(), FileOffset::new(target));
    assert_eq!(screen(&mut ui, 100, 25), second);
    for help_key in [
        KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE),
        KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL),
    ] {
        ui.key(help_key);
        assert!(screen(&mut ui, 100, 25).contains("[Reference results]"));
        key(&mut ui, KeyCode::PageUp);
        assert_eq!(ui.editor.reference_list().unwrap().page(), 2);
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 100, 25), second);
    }
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(ui.editor.cursor(), FileOffset::new(64 * 5));
    assert!(ui.dialog.is_none());
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(target));
    assert!(screen(&mut ui, 100, 25).contains("Page 2"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.editor.reference_list().is_none());
    assert_eq!(bytes(&mut ui), image);
}

#[test]
fn reference_browser_distinguishes_cancellation_empty_and_incomplete_results() {
    use hiewbie_core::ReferenceListProgress;

    let mut malformed = pe_checksum_fixture::sample(0x14c);
    pe_checksum_fixture::dword(&mut malformed, 0x404, 7);
    for (image, offset, progress, message) in [
        (
            vec![0x90; 256],
            0x80,
            ReferenceListProgress::Complete,
            "No references",
        ),
        (
            malformed,
            0x2a0,
            ReferenceListProgress::Incomplete,
            "Incomplete relocation metadata",
        ),
    ] {
        let mut ui = ui(&image);
        let target = FileOffset::new(offset);
        ui.dispatch(Command::Goto(target));
        let open = || Command::OpenReferenceList {
            scope: None,
            raw_pointers: None,
        };
        ui.dispatch(open());
        assert_eq!(
            ui.editor.step_reference_list(1).unwrap(),
            ReferenceListProgress::Scanning
        );
        let pending = screen(&mut ui, 100, 25);
        assert!(
            pending.contains("Scanning") || pending.contains("Preparing metadata"),
            "{pending}"
        );
        assert!(!pending.contains("No references"));
        key(&mut ui, KeyCode::Esc);
        assert!(ui.dialog.is_none());
        assert!(ui.editor.reference_list().is_none());
        assert!(ui.editor.step_reference_list(64).is_err());
        assert_eq!(
            (ui.editor.cursor(), ui.editor.mode()),
            (target, ViewMode::Hex)
        );

        ui.dispatch(open());
        for _ in 0..1024 {
            if ui.editor.step_reference_list(64).unwrap() != ReferenceListProgress::Scanning {
                break;
            }
        }
        let list = ui.editor.reference_list().unwrap();
        assert_eq!(list.progress(), progress);
        assert!(list.hits().is_empty());
        let frame = screen(&mut ui, 100, 25);
        assert!(frame.contains(message), "{frame}");
        assert_eq!(
            frame.contains("No references"),
            progress == ReferenceListProgress::Complete
        );
        key(&mut ui, KeyCode::Enter);
        assert!(matches!(ui.dialog, Some(Dialog::References(_))));
        key(&mut ui, KeyCode::Esc);
        assert_eq!(
            (ui.editor.cursor(), ui.editor.mode()),
            (target, ViewMode::Hex)
        );
        assert_eq!(ui.editor.document().generation(), 0);
        assert!(!ui.editor.document().is_dirty());
        assert_eq!(bytes(&mut ui), image);
    }
}

#[test]
fn reference_browser_preserves_the_relocation_overlapping_the_last_instruction() {
    use hiewbie_core::ReferenceListProgress;

    let image = pe_checksum_fixture::overlapping_reference_sample();
    let mut ui = ui(&image);
    let target = FileOffset::new(0x3f0);
    ui.dispatch(Command::Goto(target));
    ui.dispatch(Command::OpenReferenceList {
        scope: None,
        raw_pointers: None,
    });
    let finish = |ui: &mut Ui<MemorySource>| {
        for _ in 0..1024 {
            let progress = ui.editor.step_reference_list(4096).unwrap();
            if progress != ReferenceListProgress::Scanning {
                return progress;
            }
        }
        panic!("reference page did not complete");
    };
    assert_eq!(finish(&mut ui), ReferenceListProgress::More);
    let first = screen(&mut ui, 100, 25);
    assert!(
        first.contains("Decode from scope and file-backed bounds"),
        "{first}"
    );
    key(&mut ui, KeyCode::PageDown);
    assert_eq!(finish(&mut ui), ReferenceListProgress::Complete);
    let second = screen(&mut ui, 100, 25);
    assert!(
        second.contains("000000000000033C  Relocated pointer (408)"),
        "{second}"
    );
    assert!(second.contains("F0114000"), "{second}");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x33c));
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor(), target);
    assert!(screen(&mut ui, 100, 25).contains("Page 2"));
    assert_eq!(bytes(&mut ui), image);
}

#[test]
fn relocation_references_render_hex_slots_and_allow_repeat_from_hex() {
    let mut image = pe_checksum_fixture::sample(0x14c);
    // This workflow exercises a complete x86 table, so use padding in the ARM slots.
    for record in [0x40e, 0x410] {
        pe_checksum_fixture::word(&mut image, record, 0);
    }
    pe_checksum_fixture::word(&mut image, 0x414, 0x3330);
    for slot in [0x510, 0x530] {
        pe_checksum_fixture::dword(&mut image, slot, 0x4010a0);
    }
    let mut ui = ui(&image);
    ui.dispatch(Command::Goto(FileOffset::new(0x2a0)));
    for (offset, record) in [(0x510, 0x408), (0x530, 0x414)] {
        if offset == 0x510 {
            key(&mut ui, KeyCode::F(6));
        } else {
            control(&mut ui, KeyCode::F(6));
        }
        assert!(screen(&mut ui, 100, 25).contains("Processing..."));
        for _ in 0..16 {
            if !ui.editor.is_searching() {
                break;
            }
            ui.advance_search();
        }
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        assert_eq!(ui.editor.cursor(), FileOffset::new(offset));
        assert!(screen(&mut ui, 100, 25).contains(&format!(
            "Relocated pointer at {offset:X} (record {record:X})"
        )));
    }
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x510));
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(bytes(&mut ui), image);
}

#[test]
fn x86_references_switch_hex_to_decode_and_share_the_search_dialog() {
    let mut fixture = [0xcc; 0x40];
    fixture[..2].copy_from_slice(&[0xeb, 0x1e]);
    fixture[8..13].copy_from_slice(&[0xe8, 0x13, 0, 0, 0]);
    let mut ui = ui(&fixture);
    ui.dispatch(Command::Goto(FileOffset::new(0x20)));
    assert!(screen(&mut ui, 80, 25).contains("6DatRef"));
    key(&mut ui, KeyCode::F(6));
    assert!(screen(&mut ui, 80, 25).contains("Processing..."));
    assert!(!ui.has_input_caret());
    ui.advance_search();
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(ui.editor.cursor().get(), 0);
    let first = screen(&mut ui, 80, 25);
    assert!(first.contains("6Refer"));
    assert!(first.contains("00000000: EB1E"));
    control(&mut ui, KeyCode::F(6));
    ui.advance_search();
    assert_eq!(ui.editor.cursor().get(), 8);
    control(&mut ui, KeyCode::Char('t'));
    ui.advance_search();
    let missed = screen(&mut ui, 80, 25);
    assert!(missed.contains("Target not found"));
    assert!(missed.contains("╔═"));
    assert!(missed.lines().next().unwrap().contains("0000003F│▓"));
    assert_eq!(ui.editor.cursor().get(), 8);
    control(&mut ui, KeyCode::F(6));
    assert!(ui.dialog.is_none());
    assert!(!ui.editor.is_searching());
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 8);
    key(&mut ui, KeyCode::Char('0'));
    assert_eq!(ui.editor.cursor().get(), 0);
    key(&mut ui, KeyCode::Char('0'));
    assert_eq!(ui.editor.cursor().get(), 8);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(6));
    assert!(ui.editor.is_editing());
    assert!(!ui.editor.is_searching());
    assert_eq!(bytes(&mut ui), fixture);
}

#[test]
fn x86_reference_hits_outside_decode_viewport_show_the_hit_rows() {
    let mut fixture = [0xcc; 0x400];
    for (source, displacement) in [(0x20, 0x2db_i32), (0x130, 0x1cb)] {
        fixture[source] = 0xe9;
        fixture[source + 1..source + 5].copy_from_slice(&displacement.to_le_bytes());
    }
    let mut ui = ui(&fixture);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::Goto(FileOffset::new(0x300)));
    let before = screen(&mut ui, 100, 25);
    assert!(before.contains("00000300: CC"));
    assert!(!before.contains("00000020: E9DB020000"));

    key(&mut ui, KeyCode::F(6));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x20));
    let first = screen(&mut ui, 100, 25);
    assert!(first.contains("00000020: E9DB020000"), "{first}");
    control(&mut ui, KeyCode::F(6));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x130));
    let second = screen(&mut ui, 100, 25);
    assert!(second.contains("00000130: E9CB010000"), "{second}");

    key(&mut ui, KeyCode::Char('0'));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x130));
    key(&mut ui, KeyCode::Char('0'));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x20));
    assert!(screen(&mut ui, 100, 25).contains("00000020: E9DB020000"));
    assert_unchanged(&mut ui, &fixture);
}

#[test]
fn x86_centered_context_uses_the_rendered_page_height() {
    let mut fixture = [0xcc; 2048];
    for (target, padding) in [(600, 341), (1400, 486)] {
        fixture[target - padding - 1] = 0xc3;
        fixture[target..target + 2].copy_from_slice(&[0xeb, 0xfe]);
    }

    let mut ui = ui(&fixture);
    ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)));
    ui.dispatch(Command::SetMode(ViewMode::Code));
    for (width, height, preceding, first_context, second_context) in
        [(80, 25, 11, 161, 165), (100, 35, 16, 236, 231)]
    {
        screen(&mut ui, width, height);
        for (target, context) in [(600, first_context), (1400, second_context)] {
            key(&mut ui, KeyCode::F(5));
            type_text(&mut ui, &format!("{target:X}"));
            key(&mut ui, KeyCode::Enter);
            let frame = screen(&mut ui, width, height);
            assert_eq!(ui.top, target - context);
            let selected = format!("{target:08X}: EBFE");
            assert!(
                frame
                    .lines()
                    .nth(preceding + 1)
                    .unwrap()
                    .contains(&selected)
            );
            assert_eq!(ui.editor.cursor(), FileOffset::new(target));
        }
    }
}

#[test]
fn reference_preparation_updates_the_native_search_and_list_frames() {
    let image = dyld::modern(6);
    let mut ui = ui(&image);
    let target = FileOffset::new(dyld::CODE as u64);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Goto(target));

    key(&mut ui, KeyCode::F(6));
    ui.editor.scan_search(1).unwrap();
    let first = screen(&mut ui, 80, 25);
    assert!(first.contains("Reference metadata"), "{first}");
    assert!(first.contains("1 B read"), "{first}");
    ui.editor.scan_search(7).unwrap();
    let second = screen(&mut ui, 80, 25);
    assert!(second.contains("8 B read"), "{second}");
    assert_eq!(ui.editor.cursor(), target);
    key(&mut ui, KeyCode::Esc);
    assert!(!screen(&mut ui, 80, 25).contains("B read"));
    key(&mut ui, KeyCode::Esc);

    ui.dispatch(Command::OpenReferenceList {
        scope: None,
        raw_pointers: None,
    });
    let mut terminal = ratatui::Terminal::new(TestBackend::new(80, 25)).unwrap();
    let background = terminal
        .draw(|frame| ui.render(frame))
        .unwrap()
        .buffer
        .clone();
    ui.editor.step_reference_list(3).unwrap();
    let frame = terminal
        .draw(|frame| ui.render_scan_frame(frame, &background))
        .unwrap();
    let displayed: String = frame
        .buffer
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(
        displayed.contains("Preparing metadata  3 B read"),
        "{displayed}"
    );
    assert!(ui.editor.reference_list().unwrap().hits().is_empty());
    key(&mut ui, KeyCode::Esc);
    assert!(ui.editor.reference_list().is_none());
    assert_eq!(ui.editor.cursor(), target);
    assert_eq!(bytes(&mut ui), image);
}

#[test]
fn long_reference_scan_progresses_in_full_size_steps_and_can_be_canceled() {
    let mut ui = ui(&vec![0xcc; SEARCH_STEP_BYTES * 3]);
    let start = FileOffset::new(0x20);
    ui.dispatch(Command::Goto(start));
    control(&mut ui, KeyCode::Char('d'));
    ui.advance_search();
    assert!(ui.editor.is_searching_references());
    assert_eq!(
        ui.scan_position,
        Some(FileOffset::new((SEARCH_STEP_BYTES - 14) as u64))
    );
    assert!(screen(&mut ui, 80, 25).contains("Processing..."));
    key(&mut ui, KeyCode::Esc);
    assert!(!ui.editor.is_searching());
    assert_eq!(ui.editor.cursor(), start);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn search_text_is_utf8() {
    let mut ui = ui("a\u{0436}z".as_bytes());
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::Tab);
    type_text(&mut ui, "\u{0436}");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
}

#[test]
fn hex_wildcards_survive_search_history_and_repeat() {
    let fixture = [0, 0xA1, 0x20, 0x3F, 0xA0, 0xB0, 0x2F];
    let mut ui = ui(&fixture);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "A? ");
    ui.key(KeyEvent::new(
        KeyCode::Char('?'),
        KeyModifiers::ALT | KeyModifiers::SHIFT,
    ));
    ui.paste(" ?F");
    key(&mut ui, KeyCode::Tab);
    let frame = screen(&mut ui, 100, 25);
    assert!(frame.contains("A? ?? ?F"));
    assert!(frame.contains("Wildcard masks require the Hex field"));

    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));

    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::PageDown);
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 100, 25).contains("A? ?? ?F"));
    assert!(!ui.editor.is_searching());
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn whole_byte_wildcards_round_trip_and_keep_character_case_policy() {
    let fixture = b"!aQa--A?A--AZA";
    let mut ui = ui(fixture);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "41 ?? 41");
    assert!(screen(&mut ui, 80, 25).contains("Text: A?A"));
    key(&mut ui, KeyCode::Tab);
    assert!(screen(&mut ui, 80, 25).contains("•noCase•UTF8]"));
    key(&mut ui, KeyCode::Tab);
    assert!(screen(&mut ui, 80, 25).contains("Hex: 41 ?? 41"));
    key(&mut ui, KeyCode::Tab);
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert_eq!(ui.editor.last_search_match().unwrap().len, 3);

    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::PageDown);
    key(&mut ui, KeyCode::Enter);
    let recalled = screen(&mut ui, 80, 25);
    assert!(recalled.contains("Text: A?A") && recalled.contains("Hex: 41 ?? 41"));
    key(&mut ui, KeyCode::Esc);
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(6));

    control(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::F(7));
    assert!(
        matches!(&ui.dialog, Some(Dialog::Search(search)) if search.field == SearchField::Text)
    );
    type_text(&mut ui, "A?A");
    assert!(screen(&mut ui, 80, 25).contains("Hex: 41 3F 41"));
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(6));
    control(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::F(7));
    assert!(
        matches!(&ui.dialog, Some(Dialog::Search(search)) if search.field == SearchField::Text)
    );
    type_text(&mut ui, "A");
    ui.key(KeyEvent::new(
        KeyCode::Char('?'),
        KeyModifiers::ALT | KeyModifiers::SHIFT,
    ));
    type_text(&mut ui, "A");
    key(&mut ui, KeyCode::F(3));
    let fields = screen(&mut ui, 80, 25);
    assert!(fields.contains("Hex: 41 ?? 41") && fields.contains("•Case  •"));
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(6));
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(11));
    assert_eq!(ui.editor.last_search_match().unwrap().len, 3);
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn key_release_and_modifier_collisions_do_not_trigger_default_bindings() {
    let mut ui = ui(b"ABC");
    let mut release = KeyEvent::new(KeyCode::F(3), KeyModifiers::NONE);
    release.kind = KeyEventKind::Release;
    ui.key(release);
    assert!(!ui.editor.is_editing());
    ui.key(KeyEvent::new(
        KeyCode::F(3),
        KeyModifiers::SHIFT | KeyModifiers::CONTROL,
    ));
    assert!(!ui.editor.is_editing());
    assert!(ui.dialog.is_none());
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::CONTROL));
    assert!(ui.dialog.is_none());
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::SetDecodeMode(Some(
        hiewbie_core::instructions::DecodeMode::X86_64,
    )));
    ui.key(KeyEvent::new(
        KeyCode::F(1),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    ));
    assert_eq!(
        ui.editor.decode_context().mode,
        Some(hiewbie_core::instructions::DecodeMode::X86_64)
    );
}

#[test]
fn resize_empty_files_and_unicode_labels_render_without_panics() {
    let mut ui = ui(&[]);
    ui.label = escaped_text("\u{754c}\u{754c}e\u{301}\x1b[31m\n\u{202e}file");
    for (width, height) in [(0, 0), (1, 1), (22, 4), (23, 5), (80, 25), (132, 50)] {
        let output = screen(&mut ui, width, height);
        assert!(!output.contains('\x1b'));
        assert!(!output.contains('\u{202e}'));
    }
    let output = screen(&mut ui, 80, 25);
    assert!(output.lines().nth(1).unwrap().starts_with("↑ 00000000:"));
    assert!(screen(&mut ui, 132, 50).contains(r"\x1B[31m\x0A\xE2\x80\xAEfile"));
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "ff");
    assert_eq!(bytes(&mut ui), [0xFF]);
    assert!(ui.editor.document().is_dirty());
    assert!(screen(&mut ui, 132, 50).contains("FF"));
    key(&mut ui, KeyCode::Esc);
    assert!(bytes(&mut ui).is_empty());
    assert!(!ui.editor.document().is_dirty());
}

struct LargeSource {
    len: u64,
    largest_read: Rc<Cell<usize>>,
}

impl ByteSource for LargeSource {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&mut self, offset: FileOffset, buffer: &mut [u8]) -> io::Result<usize> {
        self.largest_read
            .set(self.largest_read.get().max(buffer.len()));
        let count = self
            .len
            .saturating_sub(offset.get())
            .min(buffer.len() as u64) as usize;
        buffer[..count].fill(b'A');
        Ok(count)
    }
}

#[test]
fn large_offsets_and_large_windows_only_read_a_bounded_viewport() {
    let largest = Rc::new(Cell::new(0));
    let source = LargeSource {
        len: u64::MAX,
        largest_read: Rc::clone(&largest),
    };
    let mut ui = Ui::new(
        Editor::new(Document::new(source), false),
        "large sparse model".into(),
    );
    ui.dispatch(Command::Goto(FileOffset::new(0x1_0000_0010)));
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("00000001`00000010"));
    assert!(largest.get() <= 16 * 23);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut ui, 300, 300);
    assert!(largest.get() <= hiewbie_core::MAX_READ_BYTES);
    ui.dispatch(Command::Goto(FileOffset::new(u64::MAX - 1)));
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("FFFFFFFF`FFFFFFFE"));
}

#[test]
fn text_f8_previews_and_applies_xlt_output_without_reinterpreting_line_feeds() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};

    let fixture = b"\x80Z\n\x80";
    let mut ui = ui(fixture);
    let mut xlt = vec![0; 16 + 784];
    xlt[..9].copy_from_slice(b"HiewXlat\0");
    xlt[14..16].copy_from_slice(&[5, 0x40]);
    xlt[16..20].copy_from_slice(b"Demo");
    for (value, byte) in xlt[32..288].iter_mut().enumerate() {
        *byte = value as u8;
    }
    xlt[32 + 0x80] = b'Q';
    xlt[32 + 0x0a] = b'T';
    ui.text
        .encoding
        .set_tables(Ok(hiewbie_core::translation::parse_xlt(&xlt)
            .unwrap()
            .into()));
    ui.dispatch(Command::SetMode(ViewMode::Text));
    assert!(screen(&mut ui, 80, 25).contains("ÇZ"));

    key(&mut ui, KeyCode::F(8));
    let chooser = screen(&mut ui, 80, 25);
    assert!(chooser.contains("Select table") && chooser.contains("Demo"));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::F(9));
    assert!(screen(&mut ui, 80, 25).contains("80  Q"));
    key(&mut ui, KeyCode::Esc);
    assert!(matches!(ui.dialog, Some(Dialog::TextEncoding(_))));
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("ÇZ"));

    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::F(8));
    let view = screen(&mut ui, 80, 25);
    assert_eq!(view.lines().nth(1).unwrap(), "↑QZ");
    assert!(view.lines().nth(2).unwrap().ends_with('Q'));
    assert_eq!(pointer(&mut ui, Down(Left), 2, 1), Some(UiAction::Continue));
    assert_eq!(ui.editor.cursor().get(), 1);
    key(&mut ui, KeyCode::Down);
    assert_eq!(ui.editor.cursor().get(), 3);
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn text_f8_matches_the_picker_cells_and_keeps_modal_mouse_input_scoped() {
    use ratatui::crossterm::event::{
        MouseButton::Left,
        MouseEventKind::{Down, Up},
    };
    use ratatui::style::Color;

    let fixture = b"\x80Z";
    let mut ui = ui(fixture);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    let original = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(8));
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    for (x, y, symbol, fg, bg) in [
        (50, 9, "[", Color::DarkGray, Color::Cyan),
        (29, 10, "╔", Color::Black, Color::Cyan),
        (50, 10, "╗", Color::Black, Color::Cyan),
        (31, 11, "A", Color::White, Color::Black),
        (48, 11, " ", Color::White, Color::Black),
        (49, 11, " ", Color::Black, Color::Cyan),
        (31, 12, "U", Color::Blue, Color::Cyan),
        (31, 13, "U", Color::Blue, Color::Cyan),
        (53, 10, " ", Color::Cyan, Color::Black),
        (26, 24, "C", Color::Gray, Color::Cyan),
        (42, 24, "O", Color::Gray, Color::Cyan),
        (66, 24, "T", Color::Black, Color::Cyan),
    ] {
        let cell = &buffer[(x, y)];
        assert_eq!(
            (cell.symbol(), cell.fg, cell.bg),
            (symbol, fg, bg),
            "cell {x},{y}"
        );
    }

    key(&mut ui, KeyCode::F(4));
    assert!(!ui.has_input_caret());
    assert_eq!(
        pointer(&mut ui, Down(Left), 32, 12),
        Some(UiAction::Continue)
    );
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(31, 12)].bg, Color::Black);
    assert_eq!(buffer[(26, 24)].fg, Color::Black);
    assert_eq!(buffer[(66, 24)].fg, Color::Gray);
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[XlatTable]"));
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("Select table"));
    assert_eq!(pointer(&mut ui, Down(Left), 50, 9), None);
    assert_eq!(pointer(&mut ui, Up(Left), 50, 9), Some(UiAction::Continue));
    assert_eq!(screen(&mut ui, 80, 25), original);
    assert_eq!(bytes(&mut ui), fixture);
}

#[test]
fn table_chooser_keeps_codepg_off_an_xlt_table_and_opens_hiew_help() {
    // Registered HIEW 8.63 (FK-45): CodePg stays unavailable on a table from
    // hiew.xlt, and Help lists F4, F6, F8 and F9 in a 68x6 frame at 10,6
    // (88x6 at 15,6 in 100x35). Native and Detect follow them.
    let fixture = b"\x80Z\n\x80";
    let mut xlt = vec![0; 16 + 784];
    xlt[..9].copy_from_slice(b"HiewXlat\0");
    xlt[14..16].copy_from_slice(&[5, 0x40]);
    xlt[16..20].copy_from_slice(b"Demo");
    for (value, byte) in xlt[32..288].iter_mut().enumerate() {
        *byte = value as u8;
    }
    for (width, height, top) in [(80u16, 25u16, 10u16), (100, 35, 15)] {
        let mut ui = ui(fixture);
        ui.text
            .encoding
            .set_tables(Ok(hiewbie_core::translation::parse_xlt(&xlt)
                .unwrap()
                .into()));
        ui.dispatch(Command::SetMode(ViewMode::Text));
        let original = screen(&mut ui, width, height);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Down);
        let chooser = screen(&mut ui, width, height);
        assert!(chooser.contains("Demo"), "{chooser}");
        let bar = chooser.lines().last().unwrap();
        assert!(bar.contains("4CodePg"), "{bar}");
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        assert_eq!(
            terminal.backend().buffer()[(26, height - 1)].fg,
            Color::Gray,
            "{bar}"
        );
        key(&mut ui, KeyCode::F(4));
        assert!(!ui.has_input_caret());
        assert!(matches!(ui.dialog, Some(Dialog::TextEncoding(_))));

        key(&mut ui, KeyCode::F(1));
        let help = screen(&mut ui, width, height);
        let rows: Vec<&str> = help.lines().collect();
        let right = 6 + (width - 12) - 1;
        let at = |x: u16, y: u16| rows[usize::from(y)].chars().nth(usize::from(x)).unwrap();
        assert_eq!(
            (
                at(6, top),
                at(right, top),
                at(6, top + 5),
                at(right, top + 5)
            ),
            ('╔', '╗', '╚', '╝'),
            "{help}"
        );
        for (row, slot) in ["F4", "F6", "F8", "F9"].into_iter().enumerate() {
            assert!(rows[usize::from(top) + 1 + row].contains(slot), "{help}");
        }
        assert!(
            !help.contains("Native") && !help.contains("Detect"),
            "{help}"
        );
        key(&mut ui, KeyCode::End);
        let scrolled = screen(&mut ui, width, height);
        assert!(
            scrolled.contains("Native") && scrolled.contains("Detect"),
            "{scrolled}"
        );
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, width, height), original);
        assert_eq!(bytes(&mut ui), fixture);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn text_alt_f8_opens_the_same_table_as_f8() {
    let fixture = "AЖB\n".as_bytes();
    let mut plain = ui(fixture);
    let mut alt = ui(fixture);
    for ui in [&mut plain, &mut alt] {
        key(ui, KeyCode::F(4));
        key(ui, KeyCode::F(1));
        key(ui, KeyCode::F(1));
        let help = screen(ui, 120, 75);
        assert!(help.contains("Alt-F8   - Table  - Choose a display translation table"));
        key(ui, KeyCode::Esc);
    }

    key(&mut plain, KeyCode::F(8));
    alt.key(KeyEvent::new(KeyCode::F(8), KeyModifiers::ALT));
    assert!(matches!(alt.dialog, Some(Dialog::TextEncoding(_))));
    assert_eq!(screen(&mut alt, 80, 25), screen(&mut plain, 80, 25));
    key(&mut plain, KeyCode::Esc);
    key(&mut alt, KeyCode::Esc);
    assert_eq!(screen(&mut alt, 80, 25), screen(&mut plain, 80, 25));
    assert_eq!(alt.editor.cursor(), FileOffset::new(0));
    assert_eq!(bytes(&mut alt), fixture);
    assert!(!alt.editor.document().is_dirty());
}

fn hex_with_fixture_table(source: &[u8]) -> Ui<MemorySource> {
    let mut ui = ui(source);
    let mut xlt = vec![0; 16 + 784];
    xlt[..9].copy_from_slice(b"HiewXlat\0");
    xlt[14..16].copy_from_slice(&[5, 0x40]);
    xlt[16..23].copy_from_slice(b"Fixture");
    for (index, byte) in xlt[32..].iter_mut().enumerate() {
        *byte = (index % 256) as u8;
    }
    xlt[32 + usize::from(b'A')] = b'x';
    xlt[32 + usize::from(b'B')] = b'y';
    xlt[288 + usize::from(b'q')] = b'B';
    ui.text
        .encoding
        .set_tables(Ok(hiewbie_core::translation::parse_xlt(&xlt)
            .unwrap()
            .into()));
    ui
}

#[test]
fn binary_table_selection_applies_xlt_display_and_input_maps_independently() {
    let source = b"ABCD";
    let mut ui = hex_with_fixture_table(source);
    let alt_f8 = KeyEvent::new(KeyCode::F(8), KeyModifiers::ALT);
    let original = screen(&mut ui, 80, 25);
    assert!(original.lines().nth(1).unwrap().ends_with("ABCD"));

    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('f'));
    ui.key(alt_f8);
    let picker = screen(&mut ui, 80, 25);
    assert!(picker.contains("As Is") && picker.contains("Fixture"));
    assert!(!picker.contains("Select table") && !picker.contains("Utf-8"));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.pending_nibble, Some(15));
    assert_eq!(ui.editor.cursor().get(), 0);
    assert_eq!(bytes(&mut ui), source);

    ui.key(alt_f8);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert!(ui.editor.is_editing());
    assert_eq!(ui.pending_nibble, Some(15));
    assert_eq!(bytes(&mut ui), source);
    key(&mut ui, KeyCode::Esc);

    key(&mut ui, KeyCode::F(4));
    key(&mut ui, KeyCode::F(3));
    let decode = screen(&mut ui, 80, 25);
    ui.key(alt_f8);
    assert!(screen(&mut ui, 80, 25).contains("Select table"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), decode);
    key(&mut ui, KeyCode::F(3));
    ui.key(alt_f8);
    assert!(!screen(&mut ui, 80, 25).contains("Utf-8"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.editor.is_editing());
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(4));
    key(&mut ui, KeyCode::F(2));
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .ends_with("xyCD")
    );
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());

    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Tab);
    key(&mut ui, KeyCode::Char('q'));
    assert_eq!(bytes(&mut ui), b"BBCD");
    assert_eq!(ui.editor.cursor().get(), 1);
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .ends_with("yyCD")
    );
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn binary_utf8_table_retains_every_byte_cell_across_rows_and_shifted_viewports() {
    let mut fixture = "é".as_bytes().to_vec();
    fixture.extend_from_slice(b"CCCCCCCCCCCCC");
    fixture.extend_from_slice("é€Жe\u{301}🙂".as_bytes());
    fixture.extend_from_slice(b"\xffQ\xc2");
    let mut ui = ui(&fixture);
    let alt_f8 = KeyEvent::new(KeyCode::F(8), KeyModifiers::ALT);
    ui.key(alt_f8);
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::Enter);
    let width = 80;
    let data = screen(&mut ui, width, 25);
    let glyphs = |row: &str| row.chars().skip(62).collect::<String>();
    assert_eq!(glyphs(data.lines().nth(1).unwrap()), "é.CCCCCCCCCCCCCé");
    assert_eq!(glyphs(data.lines().nth(2).unwrap()), ".€..Ж.e?.?....Q.");
    ui.key(KeyEvent::new(KeyCode::Right, KeyModifiers::CONTROL));
    let shifted = screen(&mut ui, width, 25);
    assert!(shifted.lines().nth(1).unwrap().starts_with("↑ 00000001:"));
    assert!(glyphs(shifted.lines().nth(1).unwrap()).starts_with('.'));
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn binary_unicode_table_projects_words_without_changing_physical_hex_edits() {
    let fixture = b"A\0\xe9\0B\0C\0D\0E\0F\0G\0";
    let mut ui = ui(fixture);
    let alt_f8 = KeyEvent::new(KeyCode::F(8), KeyModifiers::ALT);
    ui.key(alt_f8);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    let even = screen(&mut ui, 80, 25);
    assert!(
        even.lines()
            .nth(1)
            .unwrap()
            .contains("0041 00E9 0042 0043-0044 0045 0046 0047  AéBCDEFG")
    );
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('5'));
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .starts_with("↑ 00000000:  0051")
    );
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
    assert_eq!(bytes(&mut ui)[..3], [0x51, 0, 0xe9]);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), fixture);

    ui.key(alt_f8);
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::Enter);
    let odd = screen(&mut ui, 80, 25);
    assert_eq!(ui.editor.cursor().get(), 1);
    assert!(
        odd.lines()
            .nth(1)
            .unwrap()
            .starts_with("↑ 00000001:  E900 4200 4300 4400-4500 4600 4700")
    );
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn text_f8_keeps_the_last_table_reachable_across_resize() {
    let mut xlt = vec![0; 16 + 15 * 784];
    xlt[..9].copy_from_slice(b"HiewXlat\0");
    xlt[14..16].copy_from_slice(&[5, 0x40]);
    let (records, _) = xlt[16..].as_chunks_mut::<784>();
    for (table, record) in records.iter_mut().enumerate() {
        let name = format!("Table {:02}", table + 1);
        record[..name.len()].copy_from_slice(name.as_bytes());
    }
    let mut ui = ui(b"sample");
    ui.text
        .encoding
        .set_tables(Ok(hiewbie_core::translation::parse_xlt(&xlt)
            .unwrap()
            .into()));
    ui.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut ui, KeyCode::F(8));
    let tall = screen(&mut ui, 100, 30);
    assert!(tall.lines().nth(5).unwrap().contains("Select table"));
    assert!(tall.lines().nth(7).unwrap().contains("Table 01"));
    assert!(tall.lines().nth(21).unwrap().contains("Table 15"));
    assert!(tall.lines().nth(23).unwrap().contains("Utf-8"));
    assert!(tall.lines().last().unwrap().ends_with("12"));

    let standard = screen(&mut ui, 80, 25);
    assert!(
        standard
            .lines()
            .nth(20)
            .unwrap()
            .contains("Unicode OEM/Even")
    );
    assert!(!standard.contains("Utf-8"));
    key(&mut ui, KeyCode::PageDown);
    let last = screen(&mut ui, 80, 25);
    assert!(last.lines().nth(20).unwrap().contains("Utf-8"));
    assert!(!last.contains("As Is"));
    key(&mut ui, KeyCode::PageUp);
    assert_eq!(screen(&mut ui, 80, 25), standard);

    let short = screen(&mut ui, 80, 24);
    assert!(
        short
            .lines()
            .nth(3)
            .unwrap()
            .contains("║                    ║")
    );
    assert!(short.lines().nth(4).unwrap().contains("As Is"));
    assert!(short.lines().nth(19).unwrap().contains("Table 15"));
    assert!(
        short
            .lines()
            .nth(20)
            .unwrap()
            .contains("║                    ║")
    );
    assert!(!short.contains("Unicode OEM/Even"));

    key(&mut ui, KeyCode::End);
    let narrow = screen(&mut ui, 48, 10);
    assert!(narrow.contains("Table 15") && narrow.contains("Utf-8"));
    key(&mut ui, KeyCode::Home);
    let first = screen(&mut ui, 48, 10);
    assert!(first.contains("As Is") && first.contains("Table 01"));
    key(&mut ui, KeyCode::Esc);
    assert!(!screen(&mut ui, 80, 25).contains("Select table"));
}

#[test]
fn text_byte_chart_matches_the_reference_grid_and_keeps_preview_state_separate() {
    use hiewbie_core::codepage::pc_glyph;
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};
    use ratatui::style::Color;

    let fixture = b"\x80Z\n";
    let mut ui = ui(fixture);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    let original = screen(&mut ui, 80, 25);
    control(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(9));

    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let cells = terminal.backend().buffer();
    for ((x, y), symbol) in [
        ((66, 2), "["),
        ((13, 3), "╔"),
        ((37, 3), "A"),
        ((66, 3), "╗"),
        ((18, 4), "0"),
        ((63, 4), "0"),
        ((13, 21), "╚"),
        ((35, 21), "C"),
        ((66, 21), "╝"),
        ((2, 24), "H"),
    ] {
        assert_eq!(cells[(x, y)].symbol(), symbol, "cell {x},{y}");
    }
    for byte in 0..=u8::MAX {
        let (x, y) = (19 + 3 * u16::from(byte & 0xf), 5 + u16::from(byte >> 4));
        let cell = &cells[(x, y)];
        assert_eq!(cell.symbol(), pc_glyph(byte).to_string(), "byte {byte:02X}");
        assert_eq!((cell.fg, cell.bg), (Color::Black, Color::Gray));
    }

    key(&mut ui, KeyCode::Left);
    assert!(screen(&mut ui, 80, 25).contains("Color: 7F"));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Right);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let cells = terminal.backend().buffer();
    assert_eq!(cells[(43, 21)].symbol(), "0");
    assert_eq!(cells[(35, 21)].bg, Color::DarkGray);
    assert_eq!(cells[(19, 13)].bg, Color::Gray);

    key(&mut ui, KeyCode::PageUp);
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .nth(3)
            .unwrap()
            .contains("As Is")
    );
    key(&mut ui, KeyCode::PageDown);
    key(&mut ui, KeyCode::PageDown);
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .nth(3)
            .unwrap()
            .contains("CP866")
    );
    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 80, 25);
    assert!(help.contains("[XlatChart]") && help.contains("Color: 80"));
    key(&mut ui, KeyCode::Esc);
    assert!(!screen(&mut ui, 80, 25).contains("[XlatChart]"));
    assert_eq!(
        pointer(&mut ui, Down(Left), 66, 2),
        Some(UiAction::Continue)
    );
    assert!(screen(&mut ui, 80, 25).contains("Encoding"));

    key(&mut ui, KeyCode::F(9));
    let reopened = screen(&mut ui, 80, 25);
    assert!(reopened.lines().nth(3).unwrap().contains("As Is"));
    assert!(reopened.contains("Color: 80"));
    screen(&mut ui, 23, 5);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(screen(&mut ui, 80, 25), original);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn text_explicit_profiles_switch_between_legacy_and_multibyte_display() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};

    let fixture = b"\xc3\xa9\x80";
    let mut ui = ui(fixture);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut ui, 80, 25);
    control(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .ends_with('А')
    );
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::Enter);
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .ends_with("éÇ")
    );
    assert_eq!(pointer(&mut ui, Down(Left), 2, 1), Some(UiAction::Continue));
    assert_eq!(ui.editor.cursor().get(), 2);
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn table_help_runs_available_functions_in_the_existing_rows() {
    let mut fixture = vec![b'!'];
    fixture.extend(utf16_fixture("First\r\nЖé", Endian::Little));
    let mut direct = ui(&fixture);
    let mut fallback = ui(&fixture);
    for editor in [&mut direct, &mut fallback] {
        editor.dispatch(Command::SetMode(ViewMode::Text));
        key(editor, KeyCode::F(8));
    }
    let original_picker = screen(&mut direct, 80, 25);
    key(&mut fallback, KeyCode::F(1));
    // HIEW's order: F4, F6, F8 and F9, then Native and Detect (FK-45).
    let blocked = screen(&mut fallback, 100, 25);
    assert!(blocked.contains("Code page is available for Unicode OEM"));
    assert!(blocked.contains("Alignment is available for UTF-16"));
    key(&mut fallback, KeyCode::Char(' '));
    assert_eq!(screen(&mut fallback, 100, 25), blocked);
    for _ in 0..3 {
        key(&mut fallback, KeyCode::Down);
    }
    key(&mut fallback, KeyCode::Char(' '));
    key(&mut direct, KeyCode::F(9));
    assert_eq!(screen(&mut fallback, 80, 25), screen(&mut direct, 80, 25));
    for editor in [&mut direct, &mut fallback] {
        key(editor, KeyCode::Esc);
        assert_eq!(screen(editor, 80, 25), original_picker);
        key(editor, KeyCode::Down);
    }

    key(&mut fallback, KeyCode::F(1));
    key(&mut fallback, KeyCode::Down);
    assert!(screen(&mut fallback, 100, 25).contains("F6       - Odd"));
    key(&mut fallback, KeyCode::Char(' '));
    key(&mut direct, KeyCode::F(6));
    assert_eq!(screen(&mut fallback, 80, 25), screen(&mut direct, 80, 25));
    key(&mut fallback, KeyCode::F(1));
    key(&mut fallback, KeyCode::Char(' '));
    key(&mut direct, KeyCode::F(4));
    for editor in [&mut direct, &mut fallback] {
        assert!(editor.has_input_caret());
        editor.paste("1251");
        key(editor, KeyCode::Enter);
        assert!(screen(editor, 80, 25).contains("1251/Odd"));
        assert_eq!(editor.editor.cursor().get(), 0);
    }
    assert_eq!(screen(&mut fallback, 80, 25), screen(&mut direct, 80, 25));
    key(&mut fallback, KeyCode::Esc);
    key(&mut direct, KeyCode::Esc);
    assert_eq!(screen(&mut fallback, 80, 25), screen(&mut direct, 80, 25));
    assert_eq!(bytes(&mut fallback), fixture);
    assert_eq!(fallback.editor.document().generation(), 0);
    assert!(!fallback.editor.document().is_dirty());
}

#[test]
fn text_code_page_stages_changes_and_preserves_physical_utf16_offsets() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};
    use ratatui::style::Color;

    let mut fixture = vec![b'!'];
    fixture.extend(utf16_fixture("First\r\nЖé€░\r\n🙂", Endian::Little));
    let mut ui = ui(&fixture);
    ui.text.encoding.use_portable_code_pages();
    ui.dispatch(Command::SetMode(ViewMode::Text));
    let initial = screen(&mut ui, 80, 25);
    let open = |ui: &mut Ui<MemorySource>| {
        key(ui, KeyCode::F(8));
        key(ui, KeyCode::Down);
    };
    open(&mut ui);
    assert!(screen(&mut ui, 80, 25).contains("Unicode OEM/Even"));
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::F(4));
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((47, 12));
    assert!(ui.has_input_caret());
    let fill = &terminal.backend().buffer()[(47, 12)];
    assert_eq!(
        (fill.symbol(), fill.fg, fill.bg),
        ("░", Color::White, Color::Cyan)
    );
    type_text(&mut ui, "1251");
    key(&mut ui, KeyCode::Left);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert!(terminal.backend().cursor_visible());
    let draft_caret = terminal.get_cursor_position().unwrap();
    let draft = terminal.backend().buffer().clone();
    key(&mut ui, KeyCode::F(1));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert!(!terminal.backend().cursor_visible());
    assert!(!ui.has_input_caret());
    key(&mut ui, KeyCode::Esc);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(*terminal.backend().buffer(), draft);
    assert!(terminal.backend().cursor_visible());
    assert_eq!(terminal.get_cursor_position().unwrap(), draft_caret);
    control(&mut ui, KeyCode::Char('u'));
    type_text(&mut ui, "99999");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Invalid codepage"));
    assert!(!ui.has_input_caret());
    key(&mut ui, KeyCode::Enter);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((51, 12));
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("Unicode OEM/Odd"));
    key(&mut ui, KeyCode::F(4));
    type_text(&mut ui, "1251");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Unicode 1251/Odd"));
    assert_eq!(ui.editor.cursor().get(), 0);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), initial);

    open(&mut ui);
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::F(4));
    type_text(&mut ui, "1251");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 1);
    let view = screen(&mut ui, 80, 25);
    assert!(view.lines().nth(1).unwrap().ends_with("First"));
    assert!(view.lines().nth(2).unwrap().ends_with("╞eê-"));
    key(&mut ui, KeyCode::Down);
    assert_eq!(ui.editor.cursor().get(), 15);
    key(&mut ui, KeyCode::Up);
    assert_eq!(ui.editor.cursor().get(), 1);

    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(4));
    key(&mut ui, KeyCode::PageDown);
    assert!(screen(&mut ui, 80, 25).contains("No history exists"));
    assert!(!ui.has_input_caret());
    ui.paste("65001");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.has_input_caret());
    assert!(screen(&mut ui, 80, 25).contains("codepage:1251░"));
    key(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::Right);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((47, 12));
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[StringEdit]"));
    assert!(!ui.has_input_caret());
    key(&mut ui, KeyCode::Esc);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((47, 12));
    ui.paste("1\r");
    assert!(screen(&mut ui, 80, 25).contains("Paste contains control characters"));
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("codepage:1251░"));
    key(&mut ui, KeyCode::PageUp);
    ui.paste("65001");
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((51, 12));
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Enter);
    let view = screen(&mut ui, 80, 25);
    assert!(view.lines().nth(2).unwrap().ends_with("╨û├⌐Γé¼Γûæ"));
    assert_eq!(pointer(&mut ui, Down(Left), 2, 2), Some(UiAction::Continue));
    assert_eq!(ui.editor.cursor().get(), 15);
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn ansi_and_oem_views_search_the_same_physical_utf16_bytes() {
    let prefix = "First\r\nSpot ";
    let fixture = utf16_fixture(&format!("{prefix}Ж\r\nLast"), Endian::Little);
    let expected = 2 * prefix.encode_utf16().count() as u64;
    for (number, label) in [("0", "ANSI"), ("1", "OEM")] {
        let mut ui = ui(&fixture);
        ui.dispatch(Command::SetMode(ViewMode::Text));
        for code in [KeyCode::F(8), KeyCode::Down, KeyCode::F(4)] {
            key(&mut ui, code);
        }
        type_text(&mut ui, number);
        key(&mut ui, KeyCode::Enter);
        assert!(screen(&mut ui, 80, 25).contains(&format!("Unicode {label}/Even")));
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::F(7));
        type_text(&mut ui, "Ж");
        assert!(screen(&mut ui, 80, 25).contains("Unic: Ж"));
        key(&mut ui, KeyCode::Enter);
        ui.advance_search();
        assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(expected)));
        assert_eq!(ui.editor.document().generation(), 0);
        assert_eq!(bytes(&mut ui), fixture);
    }
}

#[test]
fn text_code_page_empty_history_uses_the_registered_alert_and_keeps_the_draft() {
    let mut ui = ui(b"\xff\xfeA\0");
    ui.dispatch(Command::SetMode(ViewMode::Text));
    for code in [KeyCode::F(8), KeyCode::Down, KeyCode::F(4)] {
        key(&mut ui, code);
    }
    type_text(&mut ui, "1251");
    key(&mut ui, KeyCode::Left);
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((59, 15));
    let initial = terminal.backend().buffer().clone();

    key(&mut ui, KeyCode::PageDown);
    ui.paste("866");
    assert!(!ui.has_input_caret());
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let cells = terminal.backend().buffer();
    assert_eq!(cells[(28, 14)].symbol(), "╔");
    assert_eq!(cells[(71, 13)].symbol(), "[");
    assert_eq!(cells[(26, 13)].bg, Color::Red);
    let message: String = (41..58).map(|x| cells[(x, 15)].symbol()).collect();
    assert_eq!(message, "No history exists");
    assert_eq!(cells[(41, 15)].fg, Color::LightYellow);
    assert_eq!(cells[(74, 15)].fg, Color::Cyan);
    assert_eq!(cells[(74, 15)].bg, Color::Black);

    for dismiss in [KeyCode::Up, KeyCode::Esc] {
        key(&mut ui, dismiss);
        terminal.draw(|frame| ui.render(frame)).unwrap();
        terminal.backend_mut().assert_cursor_position((59, 15));
        assert_eq!(terminal.backend().buffer(), &initial);
        if dismiss == KeyCode::Up {
            key(&mut ui, KeyCode::PageDown);
        }
    }
    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 100, 30);
    assert!(help.contains("[StringEdit]"));
    assert!(!help.contains("Recall a previous input"));
    key(&mut ui, KeyCode::Esc);
    let draft = screen(&mut ui, 100, 30);
    assert!(draft.lines().last().unwrap().contains("Help"));
    control(&mut ui, KeyCode::Char('g'));
    assert_eq!(screen(&mut ui, 100, 30), help);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(screen(&mut ui, 100, 30), draft);
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 100, 30).contains("Unicode 1251/Even"));
    assert_eq!(bytes(&mut ui), b"\xff\xfeA\0");
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn text_utf16_bom_decodes_graphemes_and_navigates_by_physical_bytes() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};

    for endian in [Endian::Little, Endian::Big] {
        let data = utf16_fixture("\u{feff}A\t界🙂e\u{301}\r\nB\nC\rD", endian);
        let mut ui = ui(&data);
        ui.dispatch(Command::SetMode(ViewMode::Text));
        let frame = screen(&mut ui, 80, 25);
        assert!(
            frame
                .lines()
                .nth(1)
                .unwrap()
                .ends_with("A       界 🙂 e\u{301}")
        );
        for (column, offset) in [(7, 4), (10, 6), (12, 8), (13, 12)] {
            assert_eq!(
                pointer(&mut ui, Down(Left), column, 1),
                Some(UiAction::Continue)
            );
            assert_eq!(ui.editor.cursor().get(), offset);
        }
        ui.dispatch(Command::Goto(FileOffset::new(0)));
        for (offset, next) in [(20, 'B'), (24, 'C'), (28, 'D')] {
            key(&mut ui, KeyCode::Down);
            assert_eq!(ui.editor.cursor().get(), offset);
            assert!(
                screen(&mut ui, 80, 25)
                    .lines()
                    .nth(1)
                    .unwrap()
                    .ends_with(next)
            );
        }
        key(&mut ui, KeyCode::Up);
        assert_eq!(ui.editor.cursor().get(), 24);
        assert_eq!(bytes(&mut ui), data);
        assert!(!ui.editor.document().is_dirty());
    }
}

fn utf16_fixture(text: &str, endian: Endian) -> Vec<u8> {
    text.encode_utf16()
        .flat_map(|word| match endian {
            Endian::Little => word.to_le_bytes(),
            Endian::Big => word.to_be_bytes(),
        })
        .collect()
}

#[test]
fn text_entry_respects_utf16_words_and_leaves_malformed_bytes_for_hex() {
    for endian in [Endian::Little, Endian::Big] {
        let data = utf16_fixture("\u{feff}🙂X", endian);
        let mut ui = ui(&data);
        ui.dispatch(Command::SetMode(ViewMode::Text));
        ui.dispatch(Command::Goto(FileOffset::new(4)));
        control(&mut ui, KeyCode::Char('e'));
        key(&mut ui, KeyCode::Char('Ж'));
        assert_eq!(bytes(&mut ui), data);
        assert!(!ui.editor.document().is_dirty());
        assert_eq!(ui.editor.cursor(), FileOffset::new(4));

        ui.dispatch(Command::Goto(FileOffset::new(2)));
        key(&mut ui, KeyCode::Char('Ж'));
        assert_eq!(bytes(&mut ui), utf16_fixture("\u{feff}ЖX", endian));
        assert_eq!(ui.editor.cursor(), FileOffset::new(4));
        key(&mut ui, KeyCode::Insert);
        key(&mut ui, KeyCode::Char('🦀'));
        assert_eq!(bytes(&mut ui), utf16_fixture("\u{feff}Ж🦀X", endian));
        assert_eq!(ui.editor.cursor(), FileOffset::new(8));
        key(&mut ui, KeyCode::Esc);
        assert_eq!(bytes(&mut ui), data);
    }

    let malformed = [0xff, 0xfe, 0x00, 0xd8, 0, 0, 0x78];
    let mut terminal = ui(&malformed);
    terminal.dispatch(Command::SetMode(ViewMode::Text));
    terminal.dispatch(Command::Goto(FileOffset::new(2)));
    control(&mut terminal, KeyCode::Char('e'));
    key(&mut terminal, KeyCode::Char('Ж'));
    assert_eq!(bytes(&mut terminal), malformed);
    assert!(!terminal.editor.document().is_dirty());
    key(&mut terminal, KeyCode::Tab);
    let mut frame = Terminal::new(TestBackend::new(80, 25)).unwrap();
    frame.draw(|surface| terminal.render(surface)).unwrap();
    assert_eq!(frame.get_cursor_position().unwrap(), (23, 2).into());
    key(&mut terminal, KeyCode::Char('F'));
    frame.draw(|surface| terminal.render(surface)).unwrap();
    assert_eq!(frame.backend().buffer()[(23, 2)].symbol(), "F");
    assert_eq!(frame.backend().buffer()[(24, 2)].symbol(), "_");
    assert_eq!(bytes(&mut terminal), malformed);
    key(&mut terminal, KeyCode::Char('1'));
    assert_eq!(bytes(&mut terminal), [0xff, 0xfe, 0xf1, 0xd8, 0, 0, 0x78]);
}

#[test]
fn text_raw_edit_selects_a_low_nibble_inside_malformed_unicode() {
    for (original, offset, utf8) in [
        (&b"\xc0\xae|e\xcc\x81"[..], 0, true),
        (&b"\xff\xfe\x00\xd8x\x00"[..], 2, false),
    ] {
        let mut ui = ui(original);
        ui.dispatch(Command::SetMode(ViewMode::Text));
        if utf8 {
            for code in [KeyCode::F(8), KeyCode::End, KeyCode::Enter] {
                key(&mut ui, code);
            }
        }
        ui.dispatch(Command::Goto(FileOffset::new(offset)));
        control(&mut ui, KeyCode::Char('e'));
        key(&mut ui, KeyCode::Char('Z'));
        assert!(ui.message.contains("malformed"));
        assert!(!ui.editor.document().is_dirty());

        key(&mut ui, KeyCode::Tab);
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let high = terminal.get_cursor_position().unwrap();
        key(&mut ui, KeyCode::Right);
        terminal.draw(|frame| ui.render(frame)).unwrap();
        assert_eq!(
            terminal.get_cursor_position().unwrap(),
            (high.x + 1, high.y).into()
        );
        assert_eq!(ui.editor.cursor(), FileOffset::new(offset));
        assert!(!ui.editor.document().is_dirty());

        key(&mut ui, KeyCode::Char('2'));
        let mut edited = original.to_vec();
        edited[offset as usize] = (edited[offset as usize] & 0xf0) | 2;
        assert_eq!(bytes(&mut ui), edited);
        assert_eq!(ui.editor.cursor(), FileOffset::new(offset + 1));
        key(&mut ui, KeyCode::Esc);
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn text_entry_uses_cp866_without_best_fit_substitution() {
    let mut ui = ui(b"XY");
    ui.dispatch(Command::SetMode(ViewMode::Text));
    control(&mut ui, KeyCode::F(8));
    for code in [KeyCode::Home, KeyCode::Down, KeyCode::Enter] {
        key(&mut ui, code);
    }
    control(&mut ui, KeyCode::Char('e'));
    key(&mut ui, KeyCode::Char('é'));
    assert_eq!(bytes(&mut ui), b"XY");
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    key(&mut ui, KeyCode::Char('Ж'));
    assert_eq!(bytes(&mut ui), b"\x86Y");
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
}

#[test]
fn text_utf16_manual_alignment_and_malformed_units_preserve_each_byte() {
    use hiewbie_core::codepage::pc_glyph;
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};

    let data = [b'~', 4, 0x16, 0xd8, 0, 0, b'B', 0x1b];
    let mut ui = ui(&data);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    let before = screen(&mut ui, 80, 25);
    control(&mut ui, KeyCode::F(8));
    for code in [KeyCode::End, KeyCode::F(6)] {
        key(&mut ui, code);
    }
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .last()
            .unwrap()
            .contains("Even")
    );
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), before);
    control(&mut ui, KeyCode::F(8));
    for code in [KeyCode::End, KeyCode::F(6), KeyCode::Enter] {
        key(&mut ui, code);
    }
    assert_eq!(ui.editor.cursor().get(), 0);
    let view = screen(&mut ui, 80, 25);
    let invalid = pc_glyph(0xd8);
    assert_eq!(view.lines().nth(1).unwrap(), format!("↑~Ж{invalid} B←"));
    for (column, offset) in [(2, 1), (3, 3), (4, 4), (5, 5), (6, 7)] {
        assert_eq!(
            pointer(&mut ui, Down(Left), column, 1),
            Some(UiAction::Continue)
        );
        assert_eq!(ui.editor.cursor().get(), offset);
    }
    ui.dispatch(Command::Goto(FileOffset::new(2)));
    let view = screen(&mut ui, 80, 25);
    assert_eq!(
        view.lines().nth(1).unwrap(),
        format!("↑{}{invalid} B←", pc_glyph(0x16))
    );
    assert_eq!(bytes(&mut ui), data);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn text_utf16_null_delimiter_is_a_code_unit_and_page_navigation_crosses_read_windows() {
    let data = utf16_fixture("\u{feff}A\0B", Endian::Big);
    let mut null = ui(&data);
    null.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut null, 80, 25);
    key(&mut null, KeyCode::F(6));
    key(&mut null, KeyCode::F(4));
    assert_eq!(screen(&mut null, 80, 25).lines().nth(1).unwrap(), "↑A");
    key(&mut null, KeyCode::Down);
    assert_eq!(null.editor.cursor().get(), 6);

    let lines: Vec<_> = (0..100)
        .map(|row| format!("Line {row:03}: {}\r\n", "𐐀".repeat(490)))
        .collect();
    let data = utf16_fixture(&format!("\u{feff}{}", lines.concat()), Endian::Little);
    let offset = |row: usize| {
        2 + 2 * lines[..row]
            .iter()
            .map(|line| line.encode_utf16().count())
            .sum::<usize>() as u64
    };
    let mut long = ui(&data);
    long.dispatch(Command::SetMode(ViewMode::Text));
    assert!(
        screen(&mut long, 80, 51)
            .lines()
            .nth(49)
            .unwrap()
            .contains("Line 048:")
    );
    key(&mut long, KeyCode::Down);
    assert_eq!(long.editor.cursor().get(), offset(1));
    key(&mut long, KeyCode::PageDown);
    assert_eq!(long.editor.cursor().get(), offset(50));
    assert!(
        screen(&mut long, 80, 51)
            .lines()
            .nth(49)
            .unwrap()
            .contains("Line 098:")
    );
    key(&mut long, KeyCode::PageUp);
    assert_eq!(long.editor.cursor().get(), offset(1));
    for (index, expected) in data.chunks(hiewbie_core::MAX_READ_BYTES).enumerate() {
        let mut actual = vec![0; expected.len()];
        let start = FileOffset::new((index * hiewbie_core::MAX_READ_BYTES) as u64);
        let count = long
            .editor
            .document_mut()
            .read_at(start, &mut actual)
            .unwrap();
        assert_eq!(count, expected.len());
        assert_eq!(actual, expected);
    }
    assert!(!long.editor.document().is_dirty());
}

#[test]
fn text_fills_tall_windows_and_pages_by_displayed_rows() {
    let lines: Vec<_> = (0..100)
        .map(|i| format!("Line {i:03}: {}\r\n", "€".repeat(500)))
        .collect();
    let fixture = lines.concat();
    let mut ui = ui(fixture.as_bytes());
    ui.dispatch(Command::SetMode(ViewMode::Text));

    let last_body_row = 49;
    let offset = |row: usize| lines[..row].iter().map(String::len).sum::<usize>() as u64;
    let bottom_row = |ui: &mut Ui<_>| {
        screen(ui, 80, 51)
            .lines()
            .nth(last_body_row)
            .unwrap()
            .to_owned()
    };
    assert!(bottom_row(&mut ui).contains("Line 048:"));
    key(&mut ui, KeyCode::Down);
    assert_eq!(ui.editor.cursor(), FileOffset::new(offset(1)));
    assert!(bottom_row(&mut ui).contains("Line 049:"));

    key(&mut ui, KeyCode::PageDown);
    assert_eq!(ui.editor.cursor(), FileOffset::new(offset(50)));
    assert!(bottom_row(&mut ui).contains("Line 098:"));
    key(&mut ui, KeyCode::PageUp);
    assert_eq!(ui.editor.cursor(), FileOffset::new(offset(1)));
    assert!(bottom_row(&mut ui).contains("Line 049:"));

    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn hex_control_shift_preserves_unaligned_rows_and_keeps_the_cursor_visible() {
    let mut ui = ui(&[0; 0x2300]);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    screen(&mut ui, 80, 25);
    for (key, top, cursor) in [
        (KeyCode::Right, 1, 1),
        (KeyCode::PageUp, 1, 1),
        (KeyCode::PageDown, 0x11, 0x11),
        (KeyCode::PageUp, 1, 0x11),
        (KeyCode::Left, 0, 0x11),
        (KeyCode::Left, 0, 0x10),
        (KeyCode::PageDown, 0x10, 0x10),
        (KeyCode::PageDown, 0x20, 0x20),
        (KeyCode::PageUp, 0x10, 0x20),
        (KeyCode::PageUp, 0, 0x20),
    ] {
        control(&mut ui, key);
        let frame = screen(&mut ui, 80, 25);
        assert_eq!(ui.top, top);
        assert_eq!(ui.editor.cursor(), FileOffset::new(cursor));
        assert!(
            frame
                .lines()
                .nth(1)
                .unwrap()
                .contains(&format!("{top:08X}:"))
        );
    }

    ui.dispatch(Command::Goto(FileOffset::new(0x234)));
    ui.top = 0xd2;
    screen(&mut ui, 80, 25);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x234));
    control(&mut ui, KeyCode::PageUp);
    screen(&mut ui, 80, 25);
    assert_eq!(ui.top, 0xc2);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x224));
    key(&mut ui, KeyCode::End);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x22f));
    assert_eq!(ui.top, 0xc2);
    key(&mut ui, KeyCode::Home);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x22f));
    assert_eq!(ui.top, 0xc0);
    key(&mut ui, KeyCode::Home);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x220));

    ui.dispatch(Command::Goto(FileOffset::new(0x22ff)));
    ui.top = 0x2242;
    ui.hex_unaligned = true;
    screen(&mut ui, 80, 25);
    control(&mut ui, KeyCode::PageDown);
    assert_eq!(ui.top, 0x2242);
    control(&mut ui, KeyCode::PageUp);
    screen(&mut ui, 80, 25);
    assert_eq!(ui.top, 0x2232);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x22ff));
}

#[test]
fn high_hex_digit_survives_help_and_can_be_saved_without_a_second_digit() {
    let source = [0x00, 0x01, 0x02];
    let mut ui = ui(&source);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('F'));
    assert!(ui.editor.is_editing());
    assert_eq!(ui.pending_nibble, Some(0xF));
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());

    key(&mut ui, KeyCode::F(1));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.pending_nibble, Some(0xF));
    assert!(ui.hex_caret_on_low_digit());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));

    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
    assert_eq!(ui.pending_nibble, None);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(bytes(&mut ui), [0xF0, 0x01, 0x02]);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn hex_backspace_at_zero_keeps_the_high_digit_and_low_caret() {
    let source = [0x00, 0x01, 0x02];
    let mut ui = ui(&source);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('F'));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let preview = terminal.backend().buffer().clone();
    key(&mut ui, KeyCode::Backspace);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.backend().buffer(), &preview);
    terminal.backend_mut().assert_cursor_position((14, 1));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(ui.pending_nibble, Some(0xF));
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());

    key(&mut ui, KeyCode::Char('1'));
    assert_eq!(bytes(&mut ui), [0xF1, 0x01, 0x02]);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert!(ui.editor.document().is_dirty());
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn hex_control_shift_leaves_an_incomplete_edit_in_place() {
    let mut ui = ui(&[0; 0x400]);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    screen(&mut ui, 80, 25);
    control(&mut ui, KeyCode::Right);
    assert_eq!(ui.top, 1);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('a'));
    for code in [
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::PageUp,
        KeyCode::PageDown,
    ] {
        control(&mut ui, code);
        screen(&mut ui, 80, 25);
        assert_eq!(ui.top, 1);
        assert_eq!(ui.editor.cursor(), FileOffset::new(1));
        assert_eq!(ui.pending_nibble, Some(10));
        assert!(!ui.editor.document().is_dirty());
    }
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), [0; 0x400]);
}

#[test]
fn hex_goto_centers_and_escape_restores_the_edit_origin() {
    let fixture = [0; 0x2300];
    let mut ui = ui(&fixture);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    screen(&mut ui, 80, 25);
    for _ in 0..3 {
        control(&mut ui, KeyCode::Right);
    }
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "234");
    key(&mut ui, KeyCode::Enter);
    let view = screen(&mut ui, 80, 25);
    assert!(view.lines().nth(1).unwrap().contains("00000170:"));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x234));

    control(&mut ui, KeyCode::Right);
    let before = screen(&mut ui, 80, 25);
    assert!(before.lines().nth(1).unwrap().contains("00000171:"));
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "44");
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Home);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x221));
    assert_eq!(ui.top, 0x171);
    assert!(ui.editor.document().is_dirty());

    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x234));
    assert_eq!(ui.top, 0x171);
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());

    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x235));
    assert_eq!(ui.top, 0x171);
    assert_eq!(bytes(&mut ui), fixture);
}

#[test]
fn hex_edit_paging_keeps_the_shift_column_digit_and_transaction() {
    let source = [0x35; 0x400];
    let mut app = ui(&source);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    screen(&mut app, 80, 25);
    control(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::F(3));
    type_text(&mut app, "a");
    for (code, top, cursor) in [
        (KeyCode::PageDown, 0x171, 0x172),
        (KeyCode::PageUp, 1, 0x162),
        (KeyCode::PageUp, 1, 2),
    ] {
        key(&mut app, code);
        screen(&mut app, 80, 25);
        assert_eq!((app.top, app.editor.cursor().get()), (top, cursor));
        assert!(app.hex_caret_on_low_digit());
        assert!(app.editor.is_editing());
        assert!(app.editor.document().is_dirty());
        assert_eq!(bytes(&mut app)[2], 0xa5);
    }
    key(&mut app, KeyCode::Esc);
    assert_eq!(bytes(&mut app), source);
    assert!(!app.editor.document().is_dirty());
}

#[test]
fn hex_edit_paging_can_return_from_a_single_byte_page() {
    let mut app = ui(&[0; 369]);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(3));
    screen(&mut app, 80, 25);
    key(&mut app, KeyCode::PageDown);
    screen(&mut app, 80, 25);
    assert_eq!((app.top, app.editor.cursor().get()), (368, 368));
    key(&mut app, KeyCode::End);
    key(&mut app, KeyCode::PageDown);
    assert_eq!(app.editor.cursor().get(), 369);
    key(&mut app, KeyCode::Left);
    key(&mut app, KeyCode::PageUp);
    assert_eq!((app.top, app.editor.cursor().get()), (0, 352));
    assert!(!app.editor.document().is_dirty());
}

#[test]
fn hex_edit_paging_waits_for_both_digits_of_an_insert() {
    let mut app = ui(&[0; 512]);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Insert);
    screen(&mut app, 80, 25);
    type_text(&mut app, "a");
    key(&mut app, KeyCode::PageDown);
    assert_eq!(app.editor.cursor().get(), 0);
    assert_eq!(app.pending_nibble, Some(10));
    assert!(!app.editor.document().is_dirty());
    type_text(&mut app, "1");
    key(&mut app, KeyCode::PageDown);
    assert_eq!((app.top, app.editor.cursor().get()), (368, 369));
    assert!(app.editor.is_inserting());
    assert_eq!(bytes(&mut app)[0], 0xa1);
    key(&mut app, KeyCode::Esc);
    assert_eq!(bytes(&mut app), [0; 512]);
}

#[test]
fn hex_paging_preserves_the_column_across_pages_and_byte_shifts() {
    let mut ui = ui(&[0; 0x2300]);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    screen(&mut ui, 80, 25);
    for _ in 0..3 {
        control(&mut ui, KeyCode::Right);
    }
    key(&mut ui, KeyCode::Right);
    for (code, top, cursor) in [
        (KeyCode::PageDown, 0x173, 0x174),
        (KeyCode::PageDown, 0x2e3, 0x2e4),
    ] {
        key(&mut ui, code);
        screen(&mut ui, 80, 25);
        assert_eq!(ui.top, top);
        assert_eq!(ui.editor.cursor(), FileOffset::new(cursor));
    }
    control(&mut ui, KeyCode::PageUp);
    for (top, cursor) in [(0x163, 0x2c4), (3, 4), (3, 4)] {
        key(&mut ui, KeyCode::PageUp);
        screen(&mut ui, 80, 25);
        assert_eq!(ui.top, top);
        assert_eq!(ui.editor.cursor(), FileOffset::new(cursor));
    }

    control(&mut ui, KeyCode::Home);
    screen(&mut ui, 100, 35);
    ui.dispatch(Command::Goto(FileOffset::new(0x22)));
    key(&mut ui, KeyCode::PageDown);
    screen(&mut ui, 100, 35);
    assert_eq!(ui.top, 0x210);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x212));
    key(&mut ui, KeyCode::PageUp);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x202));
}

#[test]
fn hex_paging_and_scrollbar_follow_short_and_partial_pages() {
    for (length, first_fill, top, cursor, last_top) in [
        (0, 0, 0, 0, 0),
        (18, 20, 0, 0x00f, 0),
        (355, 20, 0, 0x15f, 0),
        (368, 20, 0, 0x16f, 0),
        (369, 20, 0, 0x16f, 0x10),
        (385, 20, 0x170, 0x17f, 0x20),
        (700, 10, 0x170, 0x17f, 0x150),
        (1105, 6, 0x170, 0x17f, 0x2f0),
    ] {
        let mut ui = ui(&vec![0; length]);
        ui.dispatch(Command::SetMode(ViewMode::Hex));
        let frame = screen(&mut ui, 80, 25);
        assert_eq!(
            frame.lines().filter(|row| row.starts_with('▓')).count(),
            first_fill
        );
        key(&mut ui, KeyCode::End);
        key(&mut ui, KeyCode::PageDown);
        screen(&mut ui, 80, 25);
        assert_eq!(ui.top, top, "length {length}");
        assert_eq!(
            ui.editor.cursor(),
            FileOffset::new(cursor),
            "length {length}"
        );
        control(&mut ui, KeyCode::End);
        let end = screen(&mut ui, 80, 25);
        assert_eq!(ui.top, last_top, "length {length}");
        assert_eq!(ui.editor.cursor().get(), length.saturating_sub(1) as u64);
        assert_eq!(
            end.lines().filter(|row| row.starts_with('▓')).count(),
            if length == 0 { 0 } else { 20 }
        );
        assert!(!ui.editor.document().is_dirty());
    }

    for (length, after_up_top, after_up_cursor) in [(369, 0x170, 0x170), (370, 0, 0x160)] {
        let mut edge = ui(&vec![0; length]);
        edge.dispatch(Command::SetMode(ViewMode::Hex));
        screen(&mut edge, 80, 25);
        key(&mut edge, KeyCode::PageDown);
        assert_eq!(edge.top, 0x170);
        key(&mut edge, KeyCode::PageUp);
        assert_eq!(edge.top, after_up_top);
        assert_eq!(edge.editor.cursor(), FileOffset::new(after_up_cursor));
    }

    let mut short = ui(&[0; 18]);
    short.dispatch(Command::SetMode(ViewMode::Hex));
    screen(&mut short, 80, 25);
    short.dispatch(Command::Goto(FileOffset::new(15)));
    key(&mut short, KeyCode::Down);
    key(&mut short, KeyCode::Up);
    assert_eq!(short.editor.cursor(), FileOffset::new(15));
    short.dispatch(Command::Goto(FileOffset::new(1)));
    key(&mut short, KeyCode::Down);
    assert_eq!(short.editor.cursor(), FileOffset::new(17));
    key(&mut short, KeyCode::Up);
    assert_eq!(short.editor.cursor(), FileOffset::new(1));
}

#[test]
fn text_control_shift_uses_columns_or_the_wrapped_byte_origin() {
    let row = format!(
        "row-000-{} end-000\r\n",
        (0..48)
            .map(|column| format!("{column:02}"))
            .collect::<Vec<_>>()
            .join(" ")
    );
    assert_eq!(row.len(), 0xa1);
    let fixture = row.repeat(26);
    let mut ui = ui(fixture.as_bytes());
    ui.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut ui, 80, 25);
    assert_eq!(ui.text.horizontal(), Some(0));

    control(&mut ui, KeyCode::Right);
    assert_eq!(ui.text.horizontal(), Some(20));
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .starts_with("↑04 05")
    );
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    for _ in 0..25 {
        control(&mut ui, KeyCode::Right);
    }
    assert_eq!(ui.text.horizontal(), Some(433));
    screen(&mut ui, 90, 25);
    assert_eq!(ui.text.horizontal(), Some(423));
    control(&mut ui, KeyCode::Left);
    assert_eq!(ui.text.horizontal(), Some(403));

    key(&mut ui, KeyCode::Home);
    screen(&mut ui, 80, 25);
    control(&mut ui, KeyCode::PageDown);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0xa1));
    control(&mut ui, KeyCode::PageUp);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));

    key(&mut ui, KeyCode::F(2));
    assert_eq!(ui.text.horizontal(), None);
    for (key, cursor) in [
        (KeyCode::Left, 1),
        (KeyCode::Left, 2),
        (KeyCode::PageDown, 0x51),
        (KeyCode::PageUp, 2),
        (KeyCode::PageUp, 0),
        (KeyCode::Right, 0),
        (KeyCode::PageDown, 0x4f),
    ] {
        control(&mut ui, key);
        assert_eq!(ui.editor.cursor(), FileOffset::new(cursor));
    }
    assert_eq!(bytes(&mut ui), fixture.as_bytes());
}

#[test]
fn entering_decode_retains_the_first_page_only_when_it_contains_the_byte() {
    let source = [0xcd, 0x21].repeat(256);
    for (width, height, offset, top) in [(80, 25, 9, 0), (80, 25, 0x31, 0x31), (100, 35, 0x31, 0)] {
        let mut ui = ui(&source);
        ui.dispatch(Command::Goto(FileOffset::new(offset)));
        screen(&mut ui, width, height);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        let code = screen(&mut ui, width, height);
        assert_eq!(ui.editor.cursor(), FileOffset::new(offset));
        assert_eq!(ui.top, top);
        let first = code.lines().nth(1).unwrap();
        let opcode = if top == 0 { "CD21" } else { "21CD" };
        assert!(first.contains(&format!("{top:08X}: {opcode}")), "{first}");
        assert_eq!(bytes(&mut ui), source);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn text_mode_shows_the_line_and_restores_the_binary_position_on_return() {
    let source = b"01234567890123456789012345678901234567\r\n".repeat(60);
    let offset = FileOffset::new(0x241);
    let line = FileOffset::new(0x230);
    for (mode, choice) in [(ViewMode::Hex, 2), (ViewMode::Code, 3)] {
        let mut ui = ui(&source);
        ui.dispatch(Command::SetMode(mode));
        screen(&mut ui, 80, 25);
        ui.dispatch(Command::Goto(offset));
        let binary = screen(&mut ui, 80, 25);
        let binary_top = ui.top;
        key(&mut ui, KeyCode::F(4));
        key(&mut ui, KeyCode::F(1));
        assert_eq!(ui.editor.mode(), ViewMode::Text);
        assert_eq!(ui.editor.cursor(), line);
        let text = screen(&mut ui, 80, 25);
        assert!(text.lines().next().unwrap().contains("00000230"));
        assert!(text.lines().nth(1).unwrap().contains("0123456789"));

        key(&mut ui, KeyCode::F(4));
        key(&mut ui, KeyCode::F(choice));
        assert_eq!(ui.editor.mode(), mode);
        assert_eq!(ui.editor.cursor(), offset);
        assert_eq!(ui.top, binary_top);
        let returned = screen(&mut ui, 80, 25);
        assert_eq!(returned.lines().nth(1), binary.lines().nth(1));
        assert_eq!(bytes(&mut ui), source);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn text_mode_uses_the_view_width_or_unwrapped_limit_to_find_the_line_start() {
    let wrapped = [0; 1500];
    let unwrapped = [b'Y'; 1500];
    for (source, width, offset, origin) in [
        (&wrapped, 80, 79, 0),
        (&wrapped, 80, 80, 80),
        (&wrapped, 100, 80, 0),
        (&wrapped, 100, 100, 100),
        (&unwrapped, 80, 512, 0),
        (&unwrapped, 80, 513, 513),
    ] {
        let mut ui = ui(source);
        ui.dispatch(Command::SetMode(ViewMode::Hex));
        ui.dispatch(Command::Goto(FileOffset::new(offset)));
        screen(&mut ui, width, 25);
        key(&mut ui, KeyCode::F(4));
        key(&mut ui, KeyCode::F(1));
        assert_eq!(ui.editor.cursor(), FileOffset::new(origin));
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor(), FileOffset::new(offset));
    }
}

#[test]
fn text_navigation_clears_the_remembered_binary_byte() {
    for key_code in [KeyCode::Up, KeyCode::Right, KeyCode::F(2)] {
        let mut ui = ui(&[b'x'; 800]);
        ui.dispatch(Command::SetMode(ViewMode::Hex));
        ui.dispatch(Command::Goto(FileOffset::new(0x180)));
        screen(&mut ui, 80, 25);
        key(&mut ui, KeyCode::F(4));
        key(&mut ui, KeyCode::F(1));
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        key(&mut ui, key_code);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn text_search_starts_at_the_aligned_line_after_a_mode_change() {
    let mut source = [b'x'; 200];
    source[0x20..0x25].copy_from_slice(b"HELLO");
    source[0xa0..0xa5].copy_from_slice(b"HELLO");
    let mut ui = ui(&source);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Goto(FileOffset::new(0x50)));
    screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(4));
    key(&mut ui, KeyCode::F(1));
    screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "HELLO");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x20));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x20));
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn text_goto_centers_the_requested_row_and_switches_modes_at_the_viewport_origin() {
    let source: Vec<u8> = (0..120)
        .flat_map(|line| format!("row-{line:03}-{}\r\n", "x".repeat(30)).into_bytes())
        .collect();
    for (width, height, top) in [(80, 25, 0x348), (100, 35, 0x280)] {
        for target in ["500", "518"] {
            let mut ui = ui(&source);
            ui.dispatch(Command::SetMode(ViewMode::Text));
            let initial = screen(&mut ui, width, height);
            key(&mut ui, KeyCode::F(5));
            type_text(&mut ui, target);
            key(&mut ui, KeyCode::Enter);
            assert_eq!(ui.editor.cursor(), FileOffset::new(top));
            let centered = screen(&mut ui, width, height);
            assert!(
                centered
                    .lines()
                    .nth(1)
                    .unwrap()
                    .contains(&format!("row-{:03}-", top / 40))
            );
            assert!(
                centered
                    .lines()
                    .nth(1 + usize::from((height - 2) / 2))
                    .unwrap()
                    .contains("row-032-")
            );
            key(&mut ui, KeyCode::F(4));
            key(&mut ui, KeyCode::F(2));
            assert_eq!(ui.editor.cursor(), FileOffset::new(top));
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.mode(), ViewMode::Text);
            assert_eq!(ui.editor.cursor(), FileOffset::new(0));
            assert_eq!(screen(&mut ui, width, height), initial);
            assert_eq!(bytes(&mut ui), source);
        }
    }
}

#[test]
fn decode_up_scrolls_over_the_top_row_without_losing_instruction_boundaries() {
    let source = [0x83, 0xc0, 0x01].repeat(600);
    for (width, height, origin) in [(80, 25, 0x6c6), (100, 35, 0x6a8), (120, 30, 0x6b7)] {
        let mut app = ui(&source);
        app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)));
        app.dispatch(Command::SetMode(ViewMode::Code));
        screen(&mut app, width, height);
        control(&mut app, KeyCode::End);
        let mut frame = screen(&mut app, width, height);
        assert_eq!(app.top, origin);
        assert_eq!(app.editor.cursor().get(), 0x707);
        for _ in 0..height - 4 {
            key(&mut app, KeyCode::Up);
            frame = screen(&mut app, width, height);
        }
        assert_eq!(app.editor.cursor().get(), origin);
        for step in 1..=8 {
            let previous = frame;
            key(&mut app, KeyCode::Up);
            frame = screen(&mut app, width, height);
            let top = origin - 3 * step;
            assert_eq!(app.top, top);
            assert_eq!(app.editor.cursor().get(), top);
            assert!(
                frame
                    .lines()
                    .nth(1)
                    .unwrap()
                    .contains(&format!("{top:08X}: 83C001"))
            );
            // Exclude the scrollbar from the instruction comparison.
            for (old, new) in previous
                .lines()
                .skip(1)
                .zip(frame.lines().skip(2))
                .take(usize::from(height - 3))
            {
                assert_eq!(
                    old.chars().skip(1).collect::<String>(),
                    new.chars().skip(1).collect::<String>()
                );
            }
        }
        key(&mut app, KeyCode::Down);
        screen(&mut app, width, height);
        assert_eq!(app.editor.cursor().get(), origin - 21);
        assert_eq!(app.top, origin - 24);
        assert_eq!(bytes(&mut app), source);
        assert!(!app.editor.document().is_dirty());
    }
}

#[test]
fn decode_up_keeps_the_pe64_row_addresses_after_ctrl_end() {
    // A nonrepeating boundary before the zero tail fixes its alignment.
    let mut image = pe_fixture();
    image[0x190..0x194].copy_from_slice(&0x200_u32.to_le_bytes());
    image[0x200..0x3a4].fill(0xc3);
    let mut app = ui(&image);
    app.dispatch(Command::SetMode(ViewMode::Code));
    screen(&mut app, 120, 30);
    control(&mut app, KeyCode::End);
    screen(&mut app, 120, 30);
    assert_eq!(app.top, 0x3ca);
    for _ in 0..26 {
        key(&mut app, KeyCode::Up);
        screen(&mut app, 120, 30);
    }
    assert_eq!(app.editor.cursor().get(), 0x3ca);
    for top in (0x3a4u16..0x3ca)
        .step_by(2)
        .rev()
        .chain([0x3a3, 0x3a2])
        .map(u64::from)
    {
        let old = app.top;
        key(&mut app, KeyCode::Up);
        let frame = screen(&mut app, 120, 30);
        assert_eq!(app.top, top);
        assert_eq!(app.editor.cursor().get(), top);
        for (row, offset) in frame.lines().skip(1).zip([top, old]) {
            assert!(
                row.contains(&format!(".00000001`{:08X}:", 0x4000_0e00 + offset)),
                "{row}"
            );
        }
    }
    assert_eq!(bytes(&mut app), image);
    assert!(!app.editor.document().is_dirty());
}

#[test]
fn decode_end_places_the_exact_byte_in_the_last_page() {
    use crate::startup::{FileStartup, InitialPosition};

    let nops = vec![0x90; 0x708];
    let mixed = [0x90, 0x83, 0xC0, 0x01, 0xCC, 0xCD, 0x21].repeat(257);
    let interrupt = [0xCD, 0x21].repeat(900);
    let mut padded = interrupt.clone();
    padded.push(0x90);
    let startup = FileStartup {
        mode: Some(ViewMode::Code),
        position: InitialPosition::End,
        ..FileStartup::default()
    };
    for (source, width, height, top, last_instruction) in [
        (nops.as_slice(), 80, 25, 0x5BD, 0x707),
        (nops.as_slice(), 100, 35, 0x527, 0x707),
        (&nops[..180], 80, 25, 0, 0xA5),
        (mixed.as_slice(), 80, 25, 0x6E1, 0x705),
        (interrupt.as_slice(), 80, 25, 0x6DC, 0x706),
        // From 6DDh, the final `21 90` is one cut instruction.
        (padded.as_slice(), 80, 25, 0x6DD, 0x707),
    ] {
        let mut ui = ui(source);
        startup.apply(&mut ui.editor).unwrap();
        ui.apply_startup_viewport(&startup, Rect::new(0, 0, width, height));
        let frame = screen(&mut ui, width, height);
        assert_eq!(ui.editor.cursor().get(), source.len() as u64 - 1);
        assert_eq!(ui.top, top);
        assert!(
            frame
                .lines()
                .nth(1)
                .unwrap()
                .contains(&format!("{top:08X}:"))
        );
        control(&mut ui, KeyCode::Home);
        screen(&mut ui, width, height);
        control(&mut ui, KeyCode::End);
        assert_eq!(screen(&mut ui, width, height), frame);
        for _ in 0..3 {
            key(&mut ui, KeyCode::Left);
            screen(&mut ui, width, height);
        }
        for _ in 0..2 {
            key(&mut ui, KeyCode::PageDown);
            screen(&mut ui, width, height);
            assert_eq!(ui.editor.cursor().get(), last_instruction);
            assert_eq!(ui.top, top);
        }
        assert!(!ui.editor.document().is_dirty());
        assert_eq!(bytes(&mut ui), source);
    }
}

#[test]
fn alt_backspace_goes_forward_with_the_rows_of_the_place() {
    let source: Vec<u8> = (0..0x2000_u32).map(|at| (at / 16) as u8).collect();
    let alt_backspace = KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT);
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&source);
        app.dispatch(Command::SetMode(ViewMode::Hex));
        let first = screen(&mut app, width, height);
        key(&mut app, KeyCode::F(5));
        type_text(&mut app, "1234");
        key(&mut app, KeyCode::Enter);
        screen(&mut app, width, height);
        // Three rows and a page from the target.
        for code in [
            KeyCode::Down,
            KeyCode::Down,
            KeyCode::Down,
            KeyCode::PageDown,
        ] {
            key(&mut app, code);
            screen(&mut app, width, height);
        }
        let place = screen(&mut app, width, height);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(screen(&mut app, width, height), first);
        app.key(alt_backspace);
        assert_eq!(screen(&mut app, width, height), place);
        app.key(alt_backspace);
        assert_eq!(app.message, "There is no place to go forward to");
        key(&mut app, KeyCode::Backspace);
        assert_eq!(screen(&mut app, width, height), first);
        // The command index has it too, for a terminal without the key.
        key(&mut app, KeyCode::F(1));
        key(&mut app, KeyCode::Char('/'));
        type_text(&mut app, "forward");
        key(&mut app, KeyCode::Enter);
        assert_eq!(screen(&mut app, width, height), place);
    }
}

#[test]
fn help_lists_the_differences_from_hiew_and_filters_them() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(b"A");
        key(&mut app, KeyCode::F(1));
        let help = screen(&mut app, width, height);
        key(&mut app, KeyCode::Char('d'));
        let list = screen(&mut app, width, height);
        assert!(
            list.contains("Differences from HIEW 8.63, type to search"),
            "{list}"
        );
        assert!(
            list.contains("--- Files ---") && list.contains("Why: "),
            "{list}"
        );
        // No row is cut.
        assert!(!list.contains('►'), "{list}");
        type_text(&mut app, "home end");
        let list = screen(&mut app, width, height);
        assert!(list.contains("HIEW 8.63: home end_ (1)"), "{list}");
        assert!(list.contains("DEC-16"), "{list}");
        for _ in 0..4 {
            key(&mut app, KeyCode::Backspace);
        }
        type_text(&mut app, "zzz");
        let list = screen(&mut app, width, height);
        assert!(list.contains("No difference has these words."), "{list}");
        key(&mut app, KeyCode::Down);
        // Esc returns to the Help that it was opened from.
        key(&mut app, KeyCode::Esc);
        assert_eq!(screen(&mut app, width, height), help);
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none());
        index_command(&mut app, "view.hiew-changes");
        assert!(screen(&mut app, width, height).contains("--- Files ---"));
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none());
    }
}

#[test]
fn decode_goto_and_search_center_rows_and_keep_the_exact_return() {
    let source = [0x90; 0x708];
    let mut app = ui(&source);
    app.dispatch(Command::SetMode(ViewMode::Code));
    let first = screen(&mut app, 80, 25);
    key(&mut app, KeyCode::F(5));
    type_text(&mut app, "707");
    key(&mut app, KeyCode::Enter);
    let centered = screen(&mut app, 80, 25);
    assert!(centered.lines().nth(1).unwrap().contains("00000662:"));
    assert!(centered.lines().nth(12).unwrap().contains("00000707:"));
    assert_eq!(app.editor.cursor().get(), 0x707);
    key(&mut app, KeyCode::Left);
    screen(&mut app, 80, 25);
    key(&mut app, KeyCode::Left);
    screen(&mut app, 80, 25);
    key(&mut app, KeyCode::Up);
    assert_eq!(app.editor.cursor().get(), 0x6E9);
    key(&mut app, KeyCode::Backspace);
    assert_eq!(screen(&mut app, 80, 25), first);
    control(&mut app, KeyCode::F(7));
    app.advance_search();
    assert_eq!(screen(&mut app, 80, 25), centered);
    key(&mut app, KeyCode::Backspace);
    assert_eq!(screen(&mut app, 80, 25), first);
    assert_eq!(bytes(&mut app), source);

    let mut source = source;
    source[700] = b'A';
    let mut app = ui(&source);
    app.dispatch(Command::SetMode(ViewMode::Code));
    screen(&mut app, 80, 25);
    key(&mut app, KeyCode::F(7));
    type_text(&mut app, "41");
    key(&mut app, KeyCode::Enter);
    app.advance_search();
    assert_eq!(app.editor.cursor().get(), 700);
    assert!(
        screen(&mut app, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .contains("00000217:")
    );
    control(&mut app, KeyCode::F(7));
    app.advance_search();
    assert_eq!(app.editor.cursor().get(), 701);
    assert!(
        screen(&mut app, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .contains("00000227:")
    );
    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.editor.cursor().get(), 700);
    assert!(
        screen(&mut app, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .contains("00000217:")
    );
    assert_eq!(bytes(&mut app), source);
}

#[test]
fn hex_startup_keeps_the_first_page_or_anchors_the_selected_row() {
    use crate::startup::{FileStartup, InitialPosition};

    let source = [0x90; 0x708];
    for (position, width, height, cursor, top) in [
        (InitialPosition::Offset("16F".into()), 80, 25, 0x16F, 0),
        (InitialPosition::Offset("170".into()), 80, 25, 0x170, 0x170),
        (InitialPosition::Offset("241".into()), 80, 25, 0x241, 0x240),
        (InitialPosition::Offset("241".into()), 100, 40, 0x241, 0),
        (InitialPosition::Offset("707".into()), 80, 25, 0x707, 0x700),
        (InitialPosition::End, 80, 25, 0x707, 0x5A0),
    ] {
        let mut ui = ui(&source);
        let startup = FileStartup {
            mode: Some(ViewMode::Hex),
            position,
            ..FileStartup::default()
        };
        startup.apply(&mut ui.editor).unwrap();
        ui.apply_startup_viewport(&startup, Rect::new(0, 0, width, height));
        let frame = screen(&mut ui, width, height);
        assert_eq!(ui.editor.cursor(), FileOffset::new(cursor));
        assert_eq!(ui.top, top);
        assert!(
            frame
                .lines()
                .nth(1)
                .unwrap()
                .contains(&format!("{top:08X}:"))
        );
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(screen(&mut ui, width, height), frame);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn legacy_text_startup_aligns_numeric_offsets_to_the_physical_line() {
    use crate::startup::{FileStartup, InitialPosition};

    let source = b"01234567890123456789012345678901234567\r\n".repeat(10);
    let area = Rect::new(0, 0, 80, 25);
    for (offset, origin) in [(0x18, 0), (0x27, 40), (0x30, 40)] {
        let mut ui = ui(&source);
        let startup = FileStartup {
            mode: Some(ViewMode::Text),
            position: InitialPosition::TextOffset(format!("{offset:X}")),
            ..FileStartup::default()
        };
        startup.apply(&mut ui.editor).unwrap();
        ui.apply_text_startup(&startup.position, area);
        assert_eq!(ui.editor.cursor(), FileOffset::new(origin));
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        assert_eq!(ui.editor.cursor(), FileOffset::new(offset));
        assert_eq!(bytes(&mut ui), source);
    }
}

#[test]
fn text_goto_keeps_context_in_wrapped_tabbed_lines() {
    let source: Vec<u8> = (0..130)
        .flat_map(|line| {
            format!("row-{line:03}\t{}\r\n", "x".repeat(10 + line * 47 % 575)).into_bytes()
        })
        .collect();
    for (target, top) in [("500", 0x57), ("6DA", 0x172)] {
        let mut ui = ui(&source);
        ui.dispatch(Command::SetMode(ViewMode::Text));
        key(&mut ui, KeyCode::F(2));
        screen(&mut ui, 100, 35);
        key(&mut ui, KeyCode::F(5));
        type_text(&mut ui, target);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor(), FileOffset::new(top));
        assert!(screen(&mut ui, 100, 35).contains(&format!("{top:08X}")));
        if target == "6DA" {
            key(&mut ui, KeyCode::Up);
            assert_eq!(ui.editor.cursor(), FileOffset::new(0x16A));
            key(&mut ui, KeyCode::Down);
            assert_eq!(ui.editor.cursor(), FileOffset::new(0x1CD));
            control(&mut ui, KeyCode::PageUp);
            assert_eq!(ui.editor.cursor(), FileOffset::new(0x16E));
        }
        assert_eq!(bytes(&mut ui), source);
    }
}

#[test]
fn text_goto_and_reverse_motion_agree_on_the_tabbed_row_boundary() {
    let source: Vec<u8> = (0..130)
        .flat_map(|line| {
            format!(
                "row-{line:03}{}\t{}\t{}\r\n",
                "p".repeat(line % 9),
                "x".repeat(10 + line * 47 % 575),
                "y".repeat(10 + line * 7 % 45),
            )
            .into_bytes()
        })
        .collect();
    let mut ui = ui(&source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut ui, KeyCode::F(2));
    screen(&mut ui, 100, 35);
    for (target, top) in [
        ("850", 0x2C1),
        ("877", 0x2CC),
        ("8D7", 0x2CC),
        ("8D8", 0x32F),
    ] {
        key(&mut ui, KeyCode::F(5));
        type_text(&mut ui, target);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor(), FileOffset::new(top), "Goto {target}");
    }
    key(&mut ui, KeyCode::Up);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x2CC));
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn backward_text_rows_count_five_columns_per_tab() {
    let tail = "trailing line with fixed width and no tabs\r\n".repeat(60);
    for (width, height) in [(80, 31), (100, 35)] {
        for tabs in 0..=3 {
            let line = format!(
                "{}{}\r\n",
                "P".repeat(240 - 12 * tabs),
                "\tXXXXXXXXXXX".repeat(tabs)
            );
            let source = format!("{line}{tail}");
            let mut ui = ui(source.as_bytes());
            ui.dispatch(Command::SetMode(ViewMode::Text));
            key(&mut ui, KeyCode::F(2));
            screen(&mut ui, width, height);
            ui.dispatch(Command::Goto(FileOffset::new(line.len() as u64)));

            let row_width = u64::from(width - 1);
            let previous = 240 - row_width + 4 * tabs as u64;
            key(&mut ui, KeyCode::Up);
            assert_eq!(ui.editor.cursor(), FileOffset::new(previous));
            control(&mut ui, KeyCode::PageUp);
            assert_eq!(ui.editor.cursor(), FileOffset::new(previous - row_width));
            assert!(!ui.editor.document().is_dirty());
        }
    }

    for y in (32..=42).step_by(2) {
        let line = format!("PPPPPPPPPPP\t{}\t{}\r\n", "X".repeat(198), "Y".repeat(y));
        let source = format!("{line}{tail}");
        let mut ui = ui(source.as_bytes());
        ui.dispatch(Command::SetMode(ViewMode::Text));
        key(&mut ui, KeyCode::F(2));
        screen(&mut ui, 100, 35);
        ui.dispatch(Command::Goto(FileOffset::new(line.len() as u64)));
        key(&mut ui, KeyCode::Up);
        assert_eq!(
            ui.editor.cursor(),
            FileOffset::new((line.len() - 97) as u64)
        );
        assert_eq!(bytes(&mut ui), source.as_bytes());
    }
}

#[test]
fn text_previous_row_completes_the_crlf_at_either_unit() {
    let lengths = [20, 200, 75, 79, 80, 158, 159, 209];
    let mut fixture = Vec::new();
    for line in 0..120 {
        if line != 0 {
            fixture.extend_from_slice(b"\r\n");
        }
        fixture.extend(std::iter::repeat_n(
            b'A' + (line % 26) as u8,
            lengths[line % lengths.len()],
        ));
    }
    let split = FileOffset::new(0xdf);
    let following = FileOffset::new(0xe0);
    let mut ui = ui(&fixture);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut ui, 80, 25);

    for wrapped in [false, true] {
        if wrapped {
            key(&mut ui, KeyCode::F(2));
        }
        assert_eq!(ui.text.horizontal().is_none(), wrapped);
        for origin in [FileOffset::new(0xde), split] {
            ui.dispatch(Command::Goto(origin));
            key(&mut ui, KeyCode::Up);
            assert_eq!(ui.editor.cursor(), following);
            ui.dispatch(Command::Goto(origin));
            control(&mut ui, KeyCode::PageUp);
            assert_eq!(ui.editor.cursor(), following);
        }
    }
    ui.dispatch(Command::Goto(split));
    key(&mut ui, KeyCode::Down);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x12d));

    for origin in [0x3502, 0x3503] {
        ui.dispatch(Command::Goto(FileOffset::new(origin)));
        key(&mut ui, KeyCode::PageUp);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0x2f90));
    }

    screen(&mut ui, 100, 35);
    ui.dispatch(Command::Goto(FileOffset::new(0x12c)));
    key(&mut ui, KeyCode::Up);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x12d));

    screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::F(3));
    ui.dispatch(Command::Goto(split));
    key(&mut ui, KeyCode::Up);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x90));
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn text_previous_row_can_complete_a_final_crlf_at_eof() {
    let fixture = b"One\r\nTwo\r\n";
    let mut ui = ui(fixture);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut ui, 80, 25);
    ui.dispatch(Command::Goto(FileOffset::new(9)));
    key(&mut ui, KeyCode::Up);
    assert_eq!(ui.editor.cursor(), FileOffset::new(10));
    assert_eq!(screen(&mut ui, 80, 25).lines().nth(1).unwrap(), "↑");
    key(&mut ui, KeyCode::Up);
    assert_eq!(ui.editor.cursor(), FileOffset::new(5));
    assert_eq!(bytes(&mut ui), fixture);
}

#[test]
fn text_utf16_previous_row_completes_the_split_crlf_in_code_units() {
    for order in [Endian::Little, Endian::Big] {
        let fixture = utf16_fixture("\u{feff}A\r\nB\r\nC", order);
        let mut ui = ui(&fixture);
        ui.dispatch(Command::SetMode(ViewMode::Text));
        screen(&mut ui, 80, 25);
        ui.dispatch(Command::Goto(FileOffset::new(6)));
        key(&mut ui, KeyCode::Up);
        assert_eq!(ui.editor.cursor(), FileOffset::new(8));
        assert_eq!(screen(&mut ui, 80, 25).lines().nth(1).unwrap(), "↑B");
        assert_eq!(bytes(&mut ui), fixture);
    }
}

#[test]
fn text_view_wraps_legacy_rows_and_scrolls_by_original_byte_offset() {
    let mut fixture = b"Alpha\tBeta\r\nBravo\nCharlie\rDelta\r\n".to_vec();
    fixture.extend([b'X'; 76]);
    fixture.extend(b"1234567890YZ\r\nnext\tend\xff");
    let mut ui = ui(&fixture);
    ui.dispatch(Command::SetMode(ViewMode::Text));

    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    assert_eq!(
        (1..15).map(|x| buffer[(x, 1)].symbol()).collect::<String>(),
        "Alpha   Beta  "
    );
    assert!(
        (0..80)
            .map(|x| buffer[(x, 24)].symbol())
            .collect::<String>()
            .contains("2Wrap ")
    );
    assert_eq!(
        (1..5).map(|x| buffer[(x, 4)].symbol()).collect::<String>(),
        "next"
    );
    key(&mut ui, KeyCode::F(2));
    ui.key(KeyEvent::new(KeyCode::F(6), KeyModifiers::CONTROL));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    let lines: Vec<_> = buffer
        .content
        .chunks(80)
        .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
        .collect();
    assert_eq!(lines[1].trim_end(), "↑Alpha○Beta");
    assert_eq!(lines[2].trim_end(), "▓Bravo◙Charlie♪Delta");
    assert_eq!(lines[3], format!("▓{}123", "X".repeat(76)));
    assert_eq!(lines[4].trim_end(), "▓4567890YZ");
    assert!(lines[5].starts_with("▓next○end\u{a0}"));
    assert!(lines[23].starts_with('▼'));
    assert_eq!(
        lines[24],
        " 1Help   2Unwrap 3       4Mode   5Goto   6LnFeed 7Search 8Table  9Files 10Quit  "
    );
    assert_eq!(buffer[(1, 1)].fg, ratatui::style::Color::LightCyan);
    assert_eq!(buffer[(79, 23)].bg, ratatui::style::Color::Blue);
    assert!(!ui.has_input_caret());

    key(&mut ui, KeyCode::Right);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    for offset in [12, 33, 112] {
        key(&mut ui, KeyCode::Down);
        assert_eq!(ui.editor.cursor(), FileOffset::new(offset));
    }
    key(&mut ui, KeyCode::Up);
    assert_eq!(ui.editor.cursor(), FileOffset::new(33));
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::Right);
    assert_eq!(ui.editor.cursor(), FileOffset::new(33));
    let output = screen(&mut ui, 80, 25);
    assert!(output.lines().next().unwrap().contains("1     00000021│"));
    assert_eq!(
        output.lines().nth(1).unwrap(),
        format!("↑{}1234", "X".repeat(75))
    );
    assert_eq!(output.lines().nth(2).unwrap(), "▓ext○end");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(33));
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn text_view_uses_the_first_kibibyte_for_default_wrapping() {
    for (nul_at, label, next_row) in [(1023, "2Unwrap", 79), (1024, "2Wrap ", 512)] {
        let mut fixture = vec![0xcf; 1600];
        fixture[nul_at] = 0;
        let mut ui = ui(&fixture);
        ui.dispatch(Command::SetMode(ViewMode::Text));

        let output = screen(&mut ui, 80, 25);
        assert!(output.lines().last().unwrap().contains(label));
        key(&mut ui, KeyCode::Down);
        assert_eq!(ui.editor.cursor(), FileOffset::new(next_row));
        assert_eq!(bytes(&mut ui), fixture);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn text_line_feed_palette_selection_and_tabs_preserve_the_file_anchor() {
    use ratatui::style::Color;

    let fixture = b"run\tX\r\nsecond\tYZ\r\nlast\tW";
    let mut ui = ui(fixture);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    assert_eq!(
        screen(&mut ui, 80, 25).lines().nth(1).unwrap(),
        "↑run     X"
    );
    key(&mut ui, KeyCode::F(6));
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    let row = |y| {
        (26..53)
            .map(|x| buffer[(x, y)].symbol())
            .collect::<String>()
    };
    assert_eq!(row(9), "                        [x]");
    assert_eq!(row(10), "  ╔═ Select \"LineFeed\" ═╗  ");
    assert_eq!(buffer[(30, 11)].bg, Color::Black);
    assert_eq!(buffer[(30, 11)].fg, Color::White);
    assert_eq!(buffer[(37, 12)].fg, Color::Blue);
    assert_eq!(buffer[(54, 16)].bg, Color::Black);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(
        screen(&mut ui, 80, 25).lines().nth(2).unwrap(),
        "▓second  YZ"
    );

    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::F(3));
    assert_eq!(
        screen(&mut ui, 80, 25).lines().nth(1).unwrap(),
        "↑run     X♪"
    );
    key(&mut ui, KeyCode::Down);
    assert_eq!(ui.editor.cursor(), FileOffset::new(7));
    control(&mut ui, KeyCode::F(6));
    assert_eq!(
        screen(&mut ui, 80, 25).lines().nth(1).unwrap(),
        "↑second○YZ♪"
    );
    key(&mut ui, KeyCode::F(3));
    assert!(!ui.editor.is_editing());
    assert_eq!(bytes(&mut ui), fixture);
}

#[test]
fn text_null_line_feed_uses_zero_bytes_and_displays_crlf_as_glyphs() {
    let fixture = b"A\0B\0C\r\nD\0E";
    let mut ui = ui(fixture);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    assert_eq!(screen(&mut ui, 80, 25).lines().nth(1).unwrap(), "↑A B C");
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::F(4));
    let output = screen(&mut ui, 80, 25);
    assert_eq!(output.lines().nth(1).unwrap(), "↑A");
    assert_eq!(output.lines().nth(2).unwrap(), "▓B");
    assert_eq!(output.lines().nth(3).unwrap(), "▓C♪◙D");
    key(&mut ui, KeyCode::Down);
    assert_eq!(ui.editor.cursor(), FileOffset::new(2));
    assert_eq!(bytes(&mut ui), fixture);
}

#[test]
fn text_scrollbar_matches_reference_thresholds_with_and_without_soft_wraps() {
    let filled = |ui: &mut Ui<MemorySource>, width, height| {
        screen(ui, width, height)
            .lines()
            .filter(|row| row.starts_with('▓'))
            .count()
    };

    let mut empty = ui(b"");
    empty.dispatch(Command::SetMode(ViewMode::Text));
    assert_eq!(filled(&mut empty, 80, 25), 0);

    let short = (0..40)
        .map(|row| format!("Short {row:03} characters\r\n"))
        .collect::<String>();
    let mut short_text = ui(short.as_bytes());
    short_text.dispatch(Command::SetMode(ViewMode::Text));
    assert_eq!(filled(&mut short_text, 80, 25), 12);
    control(&mut short_text, KeyCode::End);
    assert_eq!(filled(&mut short_text, 80, 25), 20);

    let long = format!("{}\r\n", "a".repeat(159)).repeat(90);
    let mut long_text = ui(long.as_bytes());
    long_text.dispatch(Command::SetMode(ViewMode::Text));
    assert_eq!(filled(&mut long_text, 80, 25), 4);
    key(&mut long_text, KeyCode::Down);
    for _ in 0..2 {
        control(&mut long_text, KeyCode::PageDown);
    }
    key(&mut long_text, KeyCode::PageDown);
    assert_eq!(long_text.editor.cursor(), FileOffset::new(0x105a));
    assert_eq!(filled(&mut long_text, 80, 25), 10);
    control(&mut long_text, KeyCode::Home);
    key(&mut long_text, KeyCode::F(2));
    assert_eq!(filled(&mut long_text, 80, 25), 0);
    control(&mut long_text, KeyCode::End);
    assert_eq!(filled(&mut long_text, 80, 25), 20);

    let mixed = (0..90)
        .map(|row| format!("Mixed row {row:03} / {}\r\n", ".".repeat(row * 29 % 200)))
        .collect::<String>();
    let mut mixed_text = ui(mixed.as_bytes());
    mixed_text.dispatch(Command::SetMode(ViewMode::Text));
    assert_eq!(filled(&mut mixed_text, 100, 35), 9);
    key(&mut mixed_text, KeyCode::F(2));
    assert_eq!(filled(&mut mixed_text, 100, 35), 5);
    key(&mut mixed_text, KeyCode::Down);
    control(&mut mixed_text, KeyCode::PageDown);
    control(&mut mixed_text, KeyCode::PageDown);
    assert_eq!(mixed_text.editor.cursor(), FileOffset::new(0x8d));
    assert_eq!(filled(&mut mixed_text, 100, 35), 5);

    control(&mut mixed_text, KeyCode::Home);
    assert_eq!(filled(&mut mixed_text, 80, 25), 0);
    key(&mut mixed_text, KeyCode::PageDown);
    control(&mut mixed_text, KeyCode::Home);
    assert_eq!(filled(&mut mixed_text, 80, 25), 0);
    assert!(!mixed_text.editor.document().is_dirty());

    let short_unterminated = (0..50)
        .map(|row| format!("Line-{row:02}\t{}\r\n", "Z".repeat(row % 11)))
        .chain(["END".to_owned()])
        .collect::<String>();
    let mut short_text = ui(short_unterminated.as_bytes());
    short_text.dispatch(Command::SetMode(ViewMode::Text));
    assert_eq!(filled(&mut short_text, 80, 25), 9);
    key(&mut short_text, KeyCode::Down);
    key(&mut short_text, KeyCode::Down);
    assert_eq!(short_text.editor.cursor(), FileOffset::new(0x15));
    assert_eq!(filled(&mut short_text, 80, 25), 10);
    key(&mut short_text, KeyCode::F(2));
    assert_eq!(filled(&mut short_text, 80, 25), 10);
}

#[test]
fn text_percentbar_advances_at_measured_file_byte_thresholds() {
    use crate::startup::{FileStartup, InitialPosition};

    // Licensed HIEW 8.63 raw ConPTY measurements. Each position is the
    // first byte where the next filled cell appears.
    let cases = [
        (32_782, 80, 25, false, 0x31fc, 16),
        (32_782, 100, 25, false, 0x31fc, 16),
        (61_486, 100, 35, false, 0x3608, 15),
        (40_001, 120, 45, false, 0x1c02, 30),
        (32_782, 100, 35, true, 0x30a6, 14),
    ];
    for (length, width, height, wrap, threshold, filled) in cases {
        let mut fixture = b"Header\r\n".to_vec();
        fixture.resize(length - b"\r\nEnd\r\n".len(), b'a');
        fixture.extend_from_slice(b"\r\nEnd\r\n");
        for (offset, expected) in [(threshold - 1, filled - 1), (threshold, filled)] {
            let mut view = ui(&fixture);
            let startup = FileStartup {
                mode: Some(ViewMode::Text),
                position: InitialPosition::TextOffset(format!("{offset:X}")),
                ..FileStartup::default()
            };
            startup.apply(&mut view.editor).unwrap();
            view.apply_startup_viewport(&startup, Rect::new(0, 0, width, height));
            if wrap {
                key(&mut view, KeyCode::F(2));
            }
            let frame = screen(&mut view, width, height);
            let track = frame.lines().filter(|row| row.starts_with('▓')).count();
            assert_eq!(view.editor.cursor(), FileOffset::new(offset));
            assert_eq!(
                track, expected,
                "{width}×{height}, {length} bytes at {offset:X}h"
            );
        }
    }
}

#[test]
fn text_page_navigation_respects_display_height_and_the_unwrapped_line_limit() {
    let line = b"0123456789\n";
    let fixture = line.repeat(55);
    let mut ui = ui(&fixture);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::PageDown);
    assert_eq!(
        ui.editor.cursor(),
        FileOffset::new((23 * line.len()) as u64)
    );
    key(&mut ui, KeyCode::PageUp);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));

    let mut long = self::ui(&[b'A'; 2048]);
    long.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut long, 80, 25);
    key(&mut long, KeyCode::Down);
    assert_eq!(long.editor.cursor(), FileOffset::new(512));
    key(&mut long, KeyCode::Up);
    assert_eq!(long.editor.cursor(), FileOffset::new(0));
    key(&mut long, KeyCode::F(2));
    screen(&mut long, 40, 10);
    key(&mut long, KeyCode::PageDown);
    assert_eq!(long.editor.cursor(), FileOffset::new(39 * 8));
    key(&mut long, KeyCode::PageUp);
    assert_eq!(long.editor.cursor(), FileOffset::new(0));
}

#[test]
fn text_page_down_requires_a_full_step_and_ctrl_end_shows_the_final_page() {
    let mut empty = ui(b"");
    empty.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut empty, 80, 25);
    assert_eq!(empty.text.horizontal(), None);
    key(&mut empty, KeyCode::PageDown);
    control(&mut empty, KeyCode::End);
    assert_eq!(empty.editor.cursor(), FileOffset::new(0));

    let fixture = b"Short 000 characters\r\n".repeat(24);
    let mut short = ui(&fixture);
    short.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut short, 80, 25);
    key(&mut short, KeyCode::PageDown);
    assert_eq!(short.editor.cursor(), FileOffset::new(23 * 22));
    key(&mut short, KeyCode::PageDown);
    assert_eq!(short.editor.cursor(), FileOffset::new(23 * 22));
    control(&mut short, KeyCode::End);
    assert_eq!(short.editor.cursor(), FileOffset::new(22));
    key(&mut short, KeyCode::PageDown);
    assert_eq!(short.editor.cursor(), FileOffset::new(22));
    key(&mut short, KeyCode::PageUp);
    assert_eq!(short.editor.cursor(), FileOffset::new(0));
    assert_eq!(bytes(&mut short), fixture);
}

#[test]
fn text_ctrl_end_counts_wrapped_rows_back_from_eof_at_the_current_width() {
    let line = format!("{}\r\n", "A".repeat(159));
    let fixture = line.repeat(90);
    let mut ui = ui(fixture.as_bytes());
    ui.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut ui, 80, 25);
    control(&mut ui, KeyCode::End);
    assert_eq!(ui.editor.cursor(), FileOffset::new(67 * 161));

    key(&mut ui, KeyCode::F(2));
    control(&mut ui, KeyCode::End);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x3393));
    key(&mut ui, KeyCode::Up);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x3392));

    screen(&mut ui, 100, 35);
    control(&mut ui, KeyCode::End);
    assert_eq!(ui.editor.cursor(), FileOffset::new(73 * 161 + 60));
    key(&mut ui, KeyCode::PageDown);
    assert_eq!(ui.editor.cursor(), FileOffset::new(73 * 161 + 60));
    assert_eq!(bytes(&mut ui), fixture.as_bytes());
}

/// Independently generated PE32+ headers and bytes; no executable is distributed.
fn pe_fixture() -> Vec<u8> {
    let mut bytes = vec![0; 0x400];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[0x3c..0x40].copy_from_slice(&0x80_u32.to_le_bytes());
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    bytes[0x84..0x86].copy_from_slice(&0x8664_u16.to_le_bytes());
    bytes[0x86..0x88].copy_from_slice(&1_u16.to_le_bytes());
    bytes[0x94..0x96].copy_from_slice(&0xf0_u16.to_le_bytes());
    let optional = 0x98;
    bytes[optional..optional + 2].copy_from_slice(&0x20b_u16.to_le_bytes());
    bytes[optional + 16..optional + 20].copy_from_slice(&0x1000_u32.to_le_bytes());
    bytes[optional + 24..optional + 32].copy_from_slice(&0x1_4000_0000_u64.to_le_bytes());
    bytes[optional + 32..optional + 36].copy_from_slice(&0x1000_u32.to_le_bytes());
    bytes[optional + 36..optional + 40].copy_from_slice(&0x200_u32.to_le_bytes());
    bytes[optional + 56..optional + 60].copy_from_slice(&0x2000_u32.to_le_bytes());
    bytes[optional + 60..optional + 64].copy_from_slice(&0x200_u32.to_le_bytes());
    let section = optional + 0xf0;
    bytes[section..section + 5].copy_from_slice(b".text");
    bytes[section + 8..section + 12].copy_from_slice(&0x20_u32.to_le_bytes());
    bytes[section + 12..section + 16].copy_from_slice(&0x1000_u32.to_le_bytes());
    bytes[section + 16..section + 20].copy_from_slice(&0x200_u32.to_le_bytes());
    bytes[section + 20..section + 24].copy_from_slice(&0x200_u32.to_le_bytes());
    bytes[section + 36..section + 40].copy_from_slice(&0x6000_0020_u32.to_le_bytes());
    bytes[0x200..0x208].copy_from_slice(&[0xeb, 0x04, 0x90, 0x90, 0x90, 0x90, 0xc3, 0x90]);
    bytes
}

#[test]
fn nop_over_the_dos_signature_keeps_the_cursor_and_the_opened_format() {
    let original = pe_fixture();
    let mut ui = ui(&original);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    key(&mut ui, KeyCode::F(3));
    let before = screen(&mut ui, 80, 25);
    assert!(
        before.lines().next().unwrap().contains("EDITMODE a64 PE+"),
        "{before}"
    );
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));

    // HIEW 8.63 writes 90 90 over `MZ`, stays on offset 0 and keeps decoding as a64.
    ui.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    let view = screen(&mut ui, 80, 25);
    let title = view.lines().next().unwrap();
    assert!(
        title.contains("EDITMODE a64 PE+ 00000000`00000000"),
        "{view}"
    );
    assert!(view.lines().nth(1).unwrap().contains("nop"), "{view}");
    assert!(view.lines().nth(2).unwrap().contains("[rax],al"), "{view}");
    let mut expected = original.clone();
    expected[..2].copy_from_slice(&[0x90, 0x90]);
    assert_eq!(bytes(&mut ui), expected);

    // Discarding the edit inspects the restored header again.
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), original);
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .next()
            .unwrap()
            .contains("a64 PE+.00000001`40000000")
    );
}

#[test]
fn hex_pe_uses_the_full_title_address_and_raw_offsets_during_edit() {
    let mut ui = ui(&pe_fixture());
    let compact = screen(&mut ui, 80, 25);
    assert!(
        compact
            .lines()
            .next()
            .unwrap()
            .contains("PE+.00000001`40000000│")
    );
    assert!(
        compact
            .lines()
            .nth(1)
            .unwrap()
            .starts_with("↑.40000000:  4D 5A")
    );
    let last_compact = screen(&mut ui, 88, 25);
    assert!(
        last_compact
            .lines()
            .nth(1)
            .unwrap()
            .starts_with("↑.40000000:")
    );
    assert!(
        last_compact
            .lines()
            .last()
            .unwrap()
            .ends_with(HEM_BAR_LABEL)
    );
    let first_wide = screen(&mut ui, 89, 25);
    assert!(
        first_wide
            .lines()
            .nth(1)
            .unwrap()
            .starts_with("↑.00000001`40000000:")
    );
    assert!(first_wide.lines().last().unwrap().ends_with(HEM_BAR_LABEL));

    let wide = screen(&mut ui, 100, 32);
    assert!(
        wide.lines()
            .nth(1)
            .unwrap()
            .starts_with("↑.00000001`40000000:  4D 5A")
    );
    assert_eq!(ui.bytes_per_row, 16);

    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "12");
    let edit = screen(&mut ui, 100, 32);
    assert!(
        edit.lines()
            .next()
            .unwrap()
            .contains("FWO EDITMODE     PE+ 00000000`00000001│")
    );
    assert!(
        edit.lines()
            .nth(1)
            .unwrap()
            .starts_with("↑ 00000000`00000000:  12 5A")
    );
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), pe_fixture());
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .starts_with("↑.40000000:  4D 5A")
    );
}

#[test]
fn pe_padding_uses_the_displayed_va_until_the_raw_section_ends() {
    let mut original = pe_fixture();
    original.resize(0x420, 0);
    original[0x220] = 0x52;
    original[0x3ff] = 0x54;
    original[0x400] = 0x55;
    let mut ui = ui(&original);
    screen(&mut ui, 160, 50);

    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, ".140001020");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x220));
    ui.top = 0x200;
    let hex = screen(&mut ui, 160, 50);
    assert!(
        hex.lines()
            .next()
            .unwrap()
            .contains("PE+.00000001`40001020│")
    );
    assert!(hex.contains(".00000001`40001020:  52 "));
    // The final mapped byte is at the end of the last complete row.
    assert!(hex.contains(".00000001`400011E0:"));
    assert!(hex.contains(" 00000000`00000400:  55 "));
    assert_eq!(screen_cells(&mut ui, 160, 50)[(150, 16)].symbol(), "T");
    ui.hex_rows.wide = false;
    let classic = screen(&mut ui, 160, 50);
    assert!(classic.contains(".00000001`400011F0:"));
    assert!(classic.contains(" 00000000`00000400:  55 "));
    assert_eq!(screen_cells(&mut ui, 160, 50)[(86, 32)].symbol(), "T");
    ui.hex_rows.wide = true;

    key(&mut ui, KeyCode::F(3));
    let edit = screen(&mut ui, 160, 50);
    assert!(
        edit.lines()
            .next()
            .unwrap()
            .contains("PE+ 00000000`00000220│")
    );
    assert!(edit.contains(" 00000000`00000220:  52 "));
    key(&mut ui, KeyCode::Esc);

    ui.dispatch(Command::SetMode(ViewMode::Code));
    let code = screen(&mut ui, 160, 50);
    assert!(code.contains(".00000001`40001020: 52"));
    ui.dispatch(Command::SetMode(ViewMode::Text));
    let text = screen(&mut ui, 160, 50);
    assert!(
        text.lines()
            .next()
            .unwrap()
            .contains("PE+.00000001`40001020│")
    );
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x220));
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn hex_marks_only_the_selected_and_changed_cells_in_the_reference_columns() {
    use ratatui::style::Color;

    let mut ui = ui(&(0..=u8::MAX).cycle().take(4096).collect::<Vec<_>>());
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let frame = terminal.backend().buffer();
    for column in [13, 14, 62] {
        assert_eq!(frame[(column, 1)].fg, Color::Blue);
        assert_eq!(frame[(column, 1)].bg, Color::Gray);
    }
    assert_eq!(frame[(15, 1)].fg, Color::LightCyan);
    assert_eq!(frame[(9, 23)].symbol(), "0");
    assert_eq!(frame[(0, 23)].symbol(), "▼");
    assert_eq!(ui.visible_rows, 23);

    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "A");
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let frame = terminal.backend().buffer();
    assert_eq!(frame[(62, 1)].symbol(), "á");
    for column in [13, 14, 15, 62] {
        assert_eq!(frame[(column, 1)].fg, Color::LightYellow);
        assert_eq!(frame[(column, 1)].bg, Color::Blue);
    }
    assert!(!ui.editor.document().is_dirty());

    type_text(&mut ui, "F");
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let frame = terminal.backend().buffer();
    assert_eq!(frame[(62, 1)].symbol(), "»");
    assert_eq!(frame[(62, 1)].fg, Color::LightYellow);
    assert_eq!(frame[(63, 1)].fg, Color::LightCyan);
    assert_eq!(bytes(&mut ui)[0], 0xAF);
}

/// Give Decode the 15-byte opcode column that HIEW 8.63 has at every width, for
/// a comparison with its rows.
fn hiew_opcode_column(ui: &mut Ui<MemorySource>) {
    ui.code_opcode_bytes = Some(15);
}

/// The Decode rows of HIEW at 80 columns, without the first two cells. The
/// right edge cuts a long row there, and hiewbie marks the cut. So the rows
/// come from a wide screen.
fn hiew_code_rows(ui: &mut Ui<MemorySource>) -> Vec<String> {
    hiew_opcode_column(ui);
    screen(ui, 120, 25)
        .lines()
        .skip(1)
        .take(23)
        .map(|line| {
            let row: String = line.chars().take(80).skip(2).collect();
            row.trim_end().to_owned()
        })
        .collect()
}

fn code_at_entry() -> Ui<MemorySource> {
    let mut ui = ui(&pe_fixture());
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(5));
    key(&mut ui, KeyCode::F(4));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    ui
}

#[test]
fn decode_view_keeps_the_selected_byte_and_pages_over_compact_nops() {
    let mut ui = ui(&[0x90, 0xC3, 0xF8, 0xF9, 0xCC, 0x90, 0x90, 0xC3].repeat(8));
    key(&mut ui, KeyCode::Enter);
    let initial = screen(&mut ui, 80, 25);
    assert_eq!(
        initial.lines().nth(1),
        Some("↑ 00000000: 90                     nop"),
    );
    assert!(initial.lines().nth(6).unwrap().contains("00000005: 9090"));
    assert!(initial.lines().last().unwrap().contains("6Refer"));
    key(&mut ui, KeyCode::Down);
    assert_eq!(ui.editor.cursor().get(), 1);
    assert_eq!(
        screen(&mut ui, 80, 25).lines().nth(1),
        initial.lines().nth(1)
    );
    key(&mut ui, KeyCode::PageDown);
    assert_eq!(ui.editor.cursor().get(), 0x1a);
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .nth(1)
            .unwrap()
            .contains("0000001A: F8")
    );
    key(&mut ui, KeyCode::PageUp);
    assert_eq!(ui.editor.cursor().get(), 0x19);
    assert_eq!(
        screen(&mut ui, 80, 25).lines().nth(1),
        initial.lines().nth(1)
    );
}

#[test]
fn raw_code_opens_in_x86_and_explicit_profiles_can_override_it() {
    let mut ui = ui(&[0x90, 0xc3]);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .next()
            .unwrap()
            .contains("a32")
    );
    let output = screen(&mut ui, 80, 25);
    assert!(
        output
            .lines()
            .nth(1)
            .unwrap()
            .contains("90                     nop")
    );
    control(&mut ui, KeyCode::Char('a'));
    assert!(screen(&mut ui, 80, 25).contains("═ Decoder ═"));
    key(&mut ui, KeyCode::Char('3'));
    key(&mut ui, KeyCode::Enter);
    let output = screen(&mut ui, 80, 25);
    assert!(output.lines().next().unwrap().contains("64     00000000"));
    assert!(output.contains(" 00000000: 90"));
    assert!(output.contains("nop"));
    assert!(output.contains("ret"));
    control(&mut ui, KeyCode::Char('b'));
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .next()
            .unwrap()
            .contains("16     00000000")
    );
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::CONTROL));
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .next()
            .unwrap()
            .contains("32     00000000")
    );
    // Shift+F1 switches to ARM at the same width and back, as in HIEW 8.63.
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::SHIFT));
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.decode_context().mode, Some(DecodeMode::Arm));
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .next()
            .unwrap()
            .contains("32     00000000")
    );
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::SHIFT));
    assert_eq!(ui.editor.decode_mode_override(), Some(DecodeMode::X86_32));
    control(&mut ui, KeyCode::Char('a'));
    assert!(matches!(ui.dialog, Some(Dialog::Analysis(_))));
}

#[test]
fn hiew_profile_starts_arm_looking_raw_files_in_a32_below_explicit_choices() {
    use crate::settings::{Decoder, Profile};
    use crate::startup::FileStartup;

    // RAW-01: HIEW 8.63 opens 64 `mov r0,r0` words in A32 with ArmCodeDetection On.
    let arm = [0x00, 0x00, 0xA0, 0xE1].repeat(64);
    let nops = [0x90; 256];
    let mut hiew = Profile::default();
    hiew.raw_decoder = Decoder::X86_16;
    hiew.arm_code_detection = true;
    let mut detection_off = hiew.clone();
    detection_off.arm_code_detection = false;
    let open = |bytes: &[u8], profile: &Profile, startup: FileStartup| {
        let mut startup = startup;
        startup.apply_profile(profile);
        let mut ui = ui(bytes);
        startup.apply_interactive(&mut ui.editor).unwrap();
        ui.dispatch(Command::SetMode(ViewMode::Code));
        ui
    };
    let explicit = |mode| FileStartup {
        architecture: mode,
        architecture_requested: true,
        ..FileStartup::default()
    };
    for (name, bytes, profile, startup, expected) in [
        (
            "detected",
            &arm[..],
            &hiew,
            FileStartup::default(),
            DecodeMode::Arm,
        ),
        (
            "x86 bytes",
            &nops[..],
            &hiew,
            FileStartup::default(),
            DecodeMode::X86_16,
        ),
        (
            "switch off",
            &arm[..],
            &detection_off,
            FileStartup::default(),
            DecodeMode::X86_16,
        ),
        (
            "classic",
            &arm[..],
            &Profile::default(),
            FileStartup::default(),
            DecodeMode::X86_32,
        ),
        (
            "--arch x86-16",
            &arm[..],
            &hiew,
            explicit(Some(DecodeMode::X86_16)),
            DecodeMode::X86_16,
        ),
        (
            "--arch auto",
            &arm[..],
            &hiew,
            explicit(None),
            DecodeMode::X86_32,
        ),
    ] {
        let mut ui = open(bytes, profile, startup);
        assert_eq!(ui.editor.decode_context().mode, Some(expected), "{name}");
        let row = screen(&mut ui, 80, 25).lines().nth(1).unwrap().to_owned();
        assert_eq!(
            row.contains("mov         r0,r0"),
            expected == DecodeMode::Arm,
            "{name}: {row}"
        );
    }
    // Shift+F1 is an explicit choice, so detection no longer applies.
    let mut ui = open(&arm, &hiew, FileStartup::default());
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::SHIFT));
    let chosen = ui.editor.decode_mode_override();
    assert!(
        chosen.is_some_and(|mode| mode != DecodeMode::Arm),
        "{chosen:?}"
    );
    assert_eq!(ui.editor.decode_context().mode, chosen);
}

#[test]
fn standard_profile_starts_raw_code_in_its_detected_architecture() {
    use crate::settings::Profile;
    use crate::startup::FileStartup;

    let code = include_bytes!("../../../../tests/fixtures/raw_code/aarch64.bin");
    let arm = include_bytes!("../../../../tests/fixtures/raw_code/a32-v7.bin");
    let thumb = include_bytes!("../../../../tests/fixtures/raw_code/thumb-v7m.bin");
    let x86 = include_bytes!("../../../../tests/fixtures/raw_code/x86-32.bin");
    let standard = Profile::default();
    let mut off = Profile::default();
    off.raw_code_detection = false;
    let open = |bytes: &[u8], profile: &Profile, mut startup: FileStartup| {
        startup.apply_profile(profile);
        let mut ui = ui(bytes);
        startup.apply_interactive(&mut ui.editor).unwrap();
        ui.dispatch(Command::SetMode(ViewMode::Code));
        ui
    };
    let default = FileStartup::default;
    let explicit = |architecture| FileStartup {
        architecture,
        architecture_requested: true,
        ..FileStartup::default()
    };
    let x86_64 = explicit(Some(DecodeMode::X86_64));
    for (name, bytes, profile, startup, expected, tag) in [
        (
            "A64",
            &code[..],
            &standard,
            default(),
            DecodeMode::Aarch64,
            "A64",
        ),
        (
            "Thumb",
            &thumb[..],
            &standard,
            default(),
            DecodeMode::Thumb,
            "THM",
        ),
        // HIEW 8.63 titles automatic ARM with its width (H21-16).
        (
            "A32",
            &arm[..],
            &standard,
            default(),
            DecodeMode::Arm,
            "a32",
        ),
        (
            "x86",
            &x86[..],
            &standard,
            default(),
            DecodeMode::X86_32,
            "a32",
        ),
        ("off", &code[..], &off, default(), DecodeMode::X86_32, "a32"),
        (
            "--arch x86-64",
            &code[..],
            &standard,
            x86_64,
            DecodeMode::X86_64,
            "64",
        ),
        (
            "--arch auto",
            &code[..],
            &standard,
            explicit(None),
            DecodeMode::X86_32,
            "a32",
        ),
    ] {
        let mut ui = open(bytes, profile, startup);
        assert_eq!(ui.editor.decode_context().mode, Some(expected), "{name}");
        let title = screen(&mut ui, 80, 25).lines().next().unwrap().to_owned();
        assert_eq!(
            title.split_whitespace().nth(4),
            Some(tag),
            "{name}: {title}"
        );
    }
    // Shift+F1 is an explicit choice, so detection no longer applies.
    let mut ui = open(code, &standard, FileStartup::default());
    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::SHIFT));
    let chosen = ui.editor.decode_mode_override();
    assert!(
        chosen.is_some_and(|mode| mode != DecodeMode::Aarch64),
        "{chosen:?}"
    );
    assert_eq!(ui.editor.decode_context().mode, chosen);
}

#[test]
fn raw_base_prompt_returns_to_the_same_decoder_selection() {
    use hiewbie_core::instructions::DecodeMode;

    let original = [0x90, 0x90, 0x90, 0x90];
    let mut ui = ui(&original);
    let cursor = ui.editor.cursor();
    let generation = ui.editor.document().generation();
    let initial_base = ui.editor.decode_context().base;
    control(&mut ui, KeyCode::Char('a'));
    type_text(&mut ui, "6v3000");
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[StringEdit]"));
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("3000"));
    key(&mut ui, KeyCode::Esc);
    assert!(matches!(
        ui.dialog.as_ref(),
        Some(Dialog::Analysis(dialog))
            if dialog.page == AnalysisPage::Profiles && dialog.selected == 6
    ));
    assert_eq!(ui.editor.decode_context().base, initial_base);

    type_text(&mut ui, "v4000");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 90, 27).contains("Raw base              4000"));
    assert!(matches!(
        ui.dialog.as_ref(),
        Some(Dialog::Analysis(dialog)) if dialog.selected == 6
    ));
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[Decoder]"));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.decode_context().mode, Some(DecodeMode::Aarch64));
    assert_eq!(ui.editor.decode_context().base.get(), 0x4000);
    assert_eq!(ui.editor.cursor(), cursor);
    assert_eq!(ui.editor.document().generation(), generation);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn pe_header_navigates_checked_signature_entry_sections_and_field_bytes() {
    let mut ui = ui(&pe_fixture());
    control(&mut ui, KeyCode::Char('o'));
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("Machine                   AMD64"));
    assert!(output.contains("Entry point             00001000"));
    key(&mut ui, KeyCode::F(5));
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), 0x200);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(6));
    let sections = screen(&mut ui, 80, 25);
    assert!(sections.contains(".text"));
    assert!(sections.contains("00000020 00001000 00000200 00000200 60000020"));
    assert!(!sections.contains("headers FO"));
    key(&mut ui, KeyCode::F(5));
    assert!(screen(&mut ui, 80, 25).contains(" Shift RVA "));
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("VirtSize"));
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[PE Object]"));
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("VirtSize"));
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("Count of sections"));
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x200);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('h'));
    assert!(screen(&mut ui, 80, 25).contains("0000003C: DOS.e_lfanew"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x3c);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(4));
    assert_eq!(ui.editor.cursor().get(), 0x80);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[HeaderPE]"));
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Count of sections"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert_eq!(bytes(&mut ui), pe_fixture());
}

#[test]
fn pe_help_executes_header_actions_and_keeps_unavailable_rows_inert() {
    let fixture = pe_fixture();
    let mut ui = ui(&fixture);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 80, 25);
    assert!(help.contains("Toggle UTC timestamp display"));
    assert!(help.contains("No stored TLS callback is available"));
    assert!(help.contains("Show the set bits of the header flags"));

    // The first row runs F2 Flags.
    key(&mut ui, KeyCode::Char(' '));
    assert!(screen(&mut ui, 80, 25).contains("=Characteristics"));
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(1));
    // F7 Import is unavailable and keeps the help open.
    for _ in 0..5 {
        key(&mut ui, KeyCode::Down);
    }
    key(&mut ui, KeyCode::Char(' '));
    assert!(screen(&mut ui, 80, 25).contains("[HeaderPE]"));
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Char(' '));
    assert!(screen(&mut ui, 80, 25).contains("VirtSize"));
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("Shift this and later section RVAs"));
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("VirtSize"));
    key(&mut ui, KeyCode::Esc);

    key(&mut ui, KeyCode::F(1));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Char(' '));
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), 0x80);
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(bytes(&mut ui), fixture);
}

#[test]
fn pe_header_snapshot_preserves_two_columns_frame_and_shadow() {
    use ratatui::style::Color;

    let mut fixture = pe_fixture();
    fixture[0x98 + 2] = 3;
    fixture[0x98 + 3] = 14;
    fixture[0x98 + 68..0x98 + 70].copy_from_slice(&3_u16.to_le_bytes());
    fixture[0x98 + 72..0x98 + 80].copy_from_slice(&0x8_0020_0000_u64.to_le_bytes());
    let mut ui = ui(&fixture);
    key(&mut ui, KeyCode::F(8));
    ui.key(KeyEvent::new(KeyCode::F(9), KeyModifiers::ALT));
    let output = screen(&mut ui, 80, 25);
    let lines = output.lines().collect::<Vec<_>>();
    assert!(
        lines[5].contains("Count of sections              1 │ Machine                   AMD64")
    );
    assert!(lines[6].contains("00000000[00000000] │ UTC    Thu Jan 01 00:00:00 1970"));
    assert!(lines[8].contains("Linker version              3.14"));
    assert!(lines[14].contains("00000001`40000000 │ Subsystem               Console"));
    assert!(lines[16].contains("Stack          00000008`00200000"));
    for label in ["4GoHdr", "5Entry", "6ObjTbl", "8OldHdr"] {
        assert!(lines[24].contains(label), "{}", lines[24]);
    }
    let rule = format!("╟{}┴{}╢", "─".repeat(34), "─".repeat(33));
    assert!(lines[19].contains(&rule), "{}", lines[19]);
    assert!(lines[20].contains("║ Decoder        x86-64 (built-in)  "));
    // Cells measured in HIEW 8.63 at 80x25: a 70-cell frame in a 74x18 panel
    // with a dimmed shadow. The decoder row (DEC-02) adds two rows.
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(5, 4)].symbol(), "╔");
    assert_eq!(buffer[(74, 21)].symbol(), "╝");
    assert_eq!(buffer[(40, 5)].symbol(), "│");
    assert_eq!(buffer[(74, 3)].symbol(), "[");
    assert_eq!(buffer[(3, 3)].bg, Color::Gray);
    assert_eq!(buffer[(76, 22)].bg, Color::Gray);
    assert_eq!(buffer[(2, 10)].bg, Color::Blue);
    assert_eq!(buffer[(77, 2)].bg, Color::Blue);
    for (x, y) in [(77, 4), (78, 22), (5, 23), (78, 23)] {
        assert_eq!(buffer[(x, y)].bg, Color::Black, "{x},{y}");
        assert_eq!(buffer[(x, y)].fg, Color::Cyan, "{x},{y}");
    }
    assert_eq!(buffer[(79, 10)].bg, Color::Blue);
    assert!(screen(&mut ui, 52, 17).contains("Count of sections"));
    assert!(!screen(&mut ui, 2, 2).contains('\x1b'));
    assert_eq!(bytes(&mut ui), fixture);
}

#[test]
fn pe_summary_reports_the_overlay_and_names_subsystems_as_hiew_does() {
    use ratatui::style::Color;

    let mut fixture = pe_fixture();
    fixture.extend(std::iter::repeat_n(0x5a, 0x120));
    let mut view = ui(&fixture);
    key(&mut view, KeyCode::F(8));
    let output = screen(&mut view, 80, 25);
    let lines = output.lines().collect::<Vec<_>>();
    assert!(
        lines[18].contains("║ Overlay        00000400[00000120/288/0,281 Kb]"),
        "{output}"
    );
    assert!(
        lines[13].contains("│ Subsystem                   (0) ║"),
        "{output}"
    );
    // HIEW 8.63 grows the panel upward by the overlay row.
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| view.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(5, 3)].symbol(), "╔");
    assert_eq!(buffer[(74, 21)].symbol(), "╝");
    assert_eq!(buffer[(74, 2)].symbol(), "[");
    assert_eq!(buffer[(3, 2)].bg, Color::Gray);
    assert_eq!(bytes(&mut view), fixture);

    for (value, name) in [
        (1_u16, "Native"),
        (2, "GUI"),
        (3, "Console"),
        (5, "OS/2 char"),
        (7, "Posix char"),
        (9, "WindowsCE"),
        (10, "EFI app"),
        (11, "EFI boot"),
        (12, "EFI driver"),
        (13, "EFI ROM"),
        (14, "(14)"),
        (16, "(16)"),
        (0x1234, "(4660)"),
    ] {
        let mut image = pe_fixture();
        image[0x98 + 68..0x98 + 70].copy_from_slice(&value.to_le_bytes());
        let mut ui = ui(&image);
        key(&mut ui, KeyCode::F(8));
        let output = screen(&mut ui, 80, 25);
        let row = output.lines().nth(14).unwrap();
        assert!(row.ends_with(&format!(" {name} ║")), "{value}: {row}");
    }
}

#[test]
fn pe_header_jumps_put_the_target_on_the_first_hex_row() {
    let mut fixture = pe_fixture();
    fixture.resize(0x2000, 0x90);
    fixture[0x98 + 16..0x98 + 20].copy_from_slice(&0x1100_u32.to_le_bytes());
    let section = 0x98 + 0xf0;
    fixture[section + 8..section + 12].copy_from_slice(&0x1e00_u32.to_le_bytes());
    fixture[section + 16..section + 20].copy_from_slice(&0x1e00_u32.to_le_bytes());
    fixture[0x98 + 56..0x98 + 60].copy_from_slice(&0x3000_u32.to_le_bytes());
    for (keys, target, row) in [
        (&[KeyCode::F(4)][..], 0x80, ".40000080:"),
        (&[KeyCode::F(5)][..], 0x300, ".40001100:"),
        (&[KeyCode::F(6), KeyCode::Enter][..], 0x200, ".40001000:"),
    ] {
        let mut view = ui(&fixture);
        key(&mut view, KeyCode::F(8));
        for code in keys {
            key(&mut view, *code);
        }
        assert!(view.dialog.is_none(), "{keys:?}");
        assert_eq!(view.editor.cursor().get(), target);
        let output = screen(&mut view, 80, 25);
        let first = output.lines().nth(1).unwrap();
        assert!(first.contains(row), "{keys:?}: {first}");
        assert_eq!(bytes(&mut view), fixture);
    }
}

#[test]
fn pe_old_header_replaces_the_summary_with_the_dos_stub() {
    let mut fixture = pe_fixture();
    for (offset, value) in [
        (2, 0x90_u16),
        (4, 2),
        (8, 4),
        (12, 0xffff),
        (16, 0xb8),
        (24, 0x40),
    ] {
        fixture[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }
    let mut view = ui(&fixture);
    key(&mut view, KeyCode::F(8));
    let summary = screen(&mut view, 80, 25);
    key(&mut view, KeyCode::F(8));
    let old = screen(&mut view, 80, 25);
    assert!(!old.contains("Count of sections"), "{old}");
    for row in [
        "═ at 00000000 ═",
        " Signature                           5A4D ",
        " Pages in file                       0002 ",
        " SS:SP setting                  0000:00B8 ",
        " NewExe offset                   00000080 ",
    ] {
        assert!(old.contains(row), "{row}\n{old}");
    }
    let footer = old.lines().last().unwrap();
    for label in ["6NewExe", "8NewHdr"] {
        assert!(footer.contains(label), "{footer}");
    }
    key(&mut view, KeyCode::F(8));
    assert_eq!(screen(&mut view, 80, 25), summary);
    key(&mut view, KeyCode::F(8));
    key(&mut view, KeyCode::Esc);
    assert!(view.dialog.is_none());
    assert!(!view.editor.document().is_dirty());
    assert_eq!(bytes(&mut view), fixture);

    // HIEW 8.63 also opens a stub that DOS could not load.
    let plain = pe_fixture();
    let mut view = ui(&plain);
    key(&mut view, KeyCode::F(8));
    key(&mut view, KeyCode::F(8));
    let output = screen(&mut view, 80, 25);
    assert!(!output.contains("Count of sections"), "{output}");
    let length = format!(" Overlay length                  {:08X} ", plain.len());
    assert!(output.contains(&length), "{output}");
    assert_eq!(bytes(&mut view), plain);
}

#[test]
fn pe32_summary_includes_the_data_base_and_32_bit_values() {
    let mut fixture = pe_fixture();
    let optional = 0x98;
    fixture[0x84..0x86].copy_from_slice(&0x014c_u16.to_le_bytes());
    fixture[0x94..0x96].copy_from_slice(&0x00e0_u16.to_le_bytes());
    fixture[optional..optional + 2].copy_from_slice(&0x010b_u16.to_le_bytes());
    fixture[optional + 24..optional + 28].copy_from_slice(&0x2000_u32.to_le_bytes());
    fixture[optional + 28..optional + 32].copy_from_slice(&0x400000_u32.to_le_bytes());
    fixture[optional + 72..optional + 76].copy_from_slice(&0xa023_4567_u32.to_le_bytes());
    fixture.copy_within(optional + 0xf0..optional + 0xf0 + 40, optional + 0xe0);

    let mut ui = ui(&fixture);
    key(&mut ui, KeyCode::F(8));
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("Machine                Intel386"));
    assert!(output.contains("Base of data           00002000"));
    assert!(output.contains("Image base              00400000"));
    assert!(output.contains("Stack          A0234567/"));
    assert!(!output.contains("Stack commit"));
    key(&mut ui, KeyCode::F(6));
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    let name = (16..21)
        .map(|x| buffer[(x, 7)].symbol())
        .collect::<String>();
    assert_eq!(name, ".text");
    use ratatui::style::Color;
    assert_eq!(buffer[(16, 7)].fg, Color::White);
    assert_eq!(buffer[(16, 7)].bg, Color::Black);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x200);
}

#[test]
fn virtual_goto_refuses_unmapped_addresses_without_moving() {
    let mut ui = ui(&pe_fixture());
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, ".140001006");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x206);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, ".140002000");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x206);
    let alert = screen(&mut ui, 80, 25);
    assert!(alert.contains("Offset is out of file"));
    assert!(alert.contains("no file-backed mapping"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), pe_fixture());
}

#[test]
fn code_branch_follow_return_and_instruction_steps_use_shared_commands() {
    let mut ui = code_at_entry();
    let output = screen(&mut ui, 100, 25);
    assert!(output.contains(".00000001`40001000: EB04"));
    assert!(output.contains("jmps"));
    assert!(output.lines().next().unwrap().contains("a64 PE+"));
    assert!(output.contains("--↓1"));
    key(&mut ui, KeyCode::Char('1'));
    assert_eq!(ui.editor.cursor().get(), 0x206);
    let destination = screen(&mut ui, 100, 25);
    assert!(
        destination
            .lines()
            .nth(1)
            .unwrap()
            .contains(".00000001`40001006:")
    );
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 0x200);
    let origin = screen(&mut ui, 100, 25);
    assert!(
        origin
            .lines()
            .nth(1)
            .unwrap()
            .contains(".00000001`40001000: EB04")
    );
    key(&mut ui, KeyCode::Down);
    assert_eq!(ui.editor.cursor().get(), 0x202);
    key(&mut ui, KeyCode::Up);
    assert_eq!(ui.editor.cursor().get(), 0x200);
    key(&mut ui, KeyCode::Right);
    assert_eq!(ui.editor.cursor().get(), 0x201);
    key(&mut ui, KeyCode::Char('/'));
    assert_eq!(ui.editor.cursor().get(), 0x201);
    assert_eq!(bytes(&mut ui), pe_fixture());
}

#[test]
fn code_operands_match_observed_x86_extension_rows() {
    for (mode, bytes, expected) in [
        (
            DecodeMode::X86_16,
            &[0x64, 0x8b, 0x40, 2][..],
            "mov          ax,fs:[bx][si][2]",
        ),
        (
            DecodeMode::X86_16,
            &[0x64, 0xa1, 0x34, 0x12],
            "mov          ax,fs:[01234]",
        ),
        (DecodeMode::X86_16, &[0xf3, 0xa4], "rep movsb"),
        (
            DecodeMode::X86_16,
            &[0x0f, 0x44, 0xc3],
            "cmovz        ax,bx",
        ),
        (
            DecodeMode::X86_32,
            &[0x8b, 0x44, 0x8b, 0xe0],
            "mov          eax,[ebx][ecx]*4[-020]",
        ),
        (
            DecodeMode::X86_32,
            &[0x64, 0xa1, 0x34, 0x12, 0, 0],
            "mov          eax,fs:[000001234]",
        ),
        (
            DecodeMode::X86_32,
            &[0xdb, 0x6c, 0x24, 0x10],
            "fld          t,[esp][010]",
        ),
        (
            DecodeMode::X86_64,
            &[0xdd, 0x44, 0x24, 0x10],
            "fld          q,[rsp][010]",
        ),
        (DecodeMode::X86_64, &[0xfe, 0x00], "inc          b,[rax]"),
        (
            DecodeMode::X86_64,
            &[0x66, 0xc7, 0x00, 0x34, 0x12],
            "mov          w,[rax],01234 ;'↕4'",
        ),
        (
            DecodeMode::X86_64,
            &[0xc7, 0x00, 0x34, 0x12, 0x00, 0x00],
            "mov          d,[rax],000001234 ;'  ↕4'",
        ),
        (
            DecodeMode::X86_64,
            &[0x48, 0xf7, 0x00, 0x34, 0x12, 0x00, 0x00],
            "test         q,[rax],000001234 ;'  ↕4'",
        ),
        (
            DecodeMode::X86_64,
            &[0x4c, 0x8b, 0x0d, 0x20, 0, 0, 0],
            "mov          r9,[000000027]",
        ),
        (
            DecodeMode::X86_64,
            &[0x66, 0x0f, 0x3a, 0x63, 0xca, 0],
            "pcmpistri    xmm1,xmm2,0",
        ),
        (
            DecodeMode::X86_64,
            &[0x66, 0x0f, 0x3a, 0x44, 0xca, 1],
            "pclmulqdq    xmm1,xmm2,1",
        ),
        (
            DecodeMode::X86_64,
            &[0xc4, 0xe2, 0x6d, 0x98, 0xcb],
            "vfmadd132ps  ymm1,ymm2,ymm3",
        ),
        (DecodeMode::X86_64, &[0x60], "#UD(64)"),
    ] {
        let mut ui = ui(bytes);
        ui.editor
            .dispatch(Command::SetDecodeMode(Some(mode)))
            .unwrap();
        ui.editor
            .dispatch(Command::SetMode(ViewMode::Code))
            .unwrap();
        let output = screen(&mut ui, 120, 25);
        let row = output.lines().nth(1).unwrap();
        let instruction: String = row.chars().skip(43).collect();
        assert_eq!(instruction, expected, "{mode:?} {bytes:02X?}");
    }
}

#[test]
fn decode_scalar_immediates_match_windows_instruction_cells() {
    let mut differences = Vec::new();
    for record in include_str!("../../../../tests/fixtures/x86-immediates-hiew-8.63.tsv").lines() {
        if record.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = record.split('\t').collect();
        let [bits, _, _, input, shown, expected] = fields.as_slice() else {
            panic!("malformed fixture row: {record}");
        };
        let mut bytes = [0x90; 16];
        for (index, value) in bytes.iter_mut().take(input.len() / 2).enumerate() {
            *value = u8::from_str_radix(&input[index * 2..index * 2 + 2], 16).unwrap();
        }
        let mut ui = ui(&bytes);
        let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
        ui.editor
            .dispatch(Command::SetDecodeMode(Some(mode)))
            .unwrap();
        ui.editor
            .dispatch(Command::SetMode(ViewMode::Code))
            .unwrap();
        let output = screen(&mut ui, 100, 25);
        let row: Vec<_> = output.lines().nth(1).unwrap().chars().collect();
        let opcodes = row[12..42].iter().collect::<String>();
        let text = row[43..].iter().collect::<String>();
        if (opcodes.trim_end(), text.as_str()) != (*shown, *expected) {
            differences.push(format!("{record} | actual: {opcodes}{text:?}"));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn decode_group_rows_match_observed_instruction_text() {
    let mut differences = Vec::new();
    for record in include_str!("../../../../tests/fixtures/x86-groups-hiew-8.63.tsv").lines() {
        if record.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = record.split('\t').collect();
        let [bits, _, _, input, _, expected] = fields.as_slice() else {
            panic!("malformed fixture row: {record}");
        };
        let mut bytes = [0x90; 16];
        for (index, value) in bytes.iter_mut().take(input.len() / 2).enumerate() {
            *value = u8::from_str_radix(&input[index * 2..index * 2 + 2], 16).unwrap();
        }
        let mut ui = ui(&bytes);
        let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
        ui.editor
            .dispatch(Command::SetDecodeMode(Some(mode)))
            .unwrap();
        ui.editor
            .dispatch(Command::SetMode(ViewMode::Code))
            .unwrap();
        let output = screen(&mut ui, 100, 25);
        let row: String = output.lines().nth(1).unwrap().chars().skip(43).collect();
        let actual = row.split_whitespace().collect::<Vec<_>>().join(" ");
        let expected = expected.split_whitespace().collect::<Vec<_>>().join(" ");
        if actual != expected {
            differences.push(format!("{record} | actual: {actual}"));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn decode_follows_the_intel_sdm_where_hiew_8_63_differs() {
    // X86-SDM-1 and X86-SDM-2: the owner kept the SDM decoding on 2026-12-19.
    // HIEW shows `C5F890 #UD` for the first two and `[r8d]` for the third.
    for (bits, input, expected) in [
        (
            "32",
            &[0xc5, 0xf8, 0x90][..],
            "00000000: C5F8909090909090               kmovw        k2,[eax][-06F6F6F70]",
        ),
        (
            "64",
            &[0xc5, 0xf8, 0x90],
            "00000000: C5F8909090909090               kmovw        k2,[rax][-06F6F6F70]",
        ),
        (
            "32",
            &[0xc4, 0xc1, 0x7d, 0x58],
            "00000000: C4C17D589090909090             vaddpd       ymm2,ymm0,[eax][-06F6F6F",
        ),
    ] {
        let mut bytes = input.to_vec();
        bytes.extend([0x90; 8]);
        let mut ui = ui(&bytes);
        let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
        ui.editor
            .dispatch(Command::SetDecodeMode(Some(mode)))
            .unwrap();
        ui.editor
            .dispatch(Command::SetMode(ViewMode::Code))
            .unwrap();
        let row = hiew_code_rows(&mut ui).remove(0);
        assert_eq!(row, expected, "x86-{bits} {input:02X?}");
        assert_unchanged(&mut ui, &bytes);
    }
}

#[test]
fn a_prefix_that_changes_nothing_does_not_hide_a_branch() {
    let records = include_str!("../../../../tests/fixtures/x86-prefixed-branches-hiew-8.63.tsv");
    for record in records.lines().filter(|record| !record.starts_with('#')) {
        let fields: Vec<_> = record.split('\t').collect();
        let [bits, input, name, end] = fields[..] else {
            panic!("malformed fixture row: {record}");
        };
        let mut bytes: Vec<u8> = (0..input.len() / 2)
            .map(|index| u8::from_str_radix(&input[index * 2..index * 2 + 2], 16).unwrap())
            .collect();
        bytes.extend([0x90; 8]);
        // The same prefixes are idle in 16-bit code, where JECXZ is JCXZ and
        // an address size changes the counter.
        let modes: &[(&str, &str)] = match (bits, name) {
            ("32", "jecxz") => &[("x86-32", "jecxz"), ("x86-16", "jcxz")],
            ("32", _) => &[("x86-32", name), ("x86-16", name)],
            _ => &[("x86-64", name)],
        };
        for &(mode, name) in modes {
            let mut ui = ui(&bytes);
            ui.dispatch(Command::SetDecodeMode(Some(mode.parse().unwrap())));
            ui.dispatch(Command::SetMode(ViewMode::Code));
            let output = screen(&mut ui, 100, 25);
            let row: Vec<_> = output.lines().nth(1).unwrap().split_whitespace().collect();
            let opcode = row
                .iter()
                .position(|word| input.starts_with(word) && word.len() >= 4)
                .unwrap_or_else(|| panic!("{mode} {record}: {row:?}"));
            assert_eq!(row[opcode + 1], name, "{mode} {record}");
            assert_eq!(
                row.last().is_some_and(|word| word.starts_with("-^-^")),
                end == "separator",
                "{mode} {record}"
            );
        }
    }
}

#[test]
fn a_prefixed_return_ends_its_procedure_like_a_plain_one() {
    let separator = "retn         ; -^-^-^-^-^-^-^-^-^-^-^-^-^-^-^-";
    for (input, name) in [
        (&[0xc3][..], "C3"),
        (&[0x66, 0xc3], "66C3"),
        (&[0xf2, 0xc3], "F2C3"),
        (&[0xf3, 0xc3], "F3C3"),
    ] {
        let mut bytes = input.to_vec();
        bytes.extend([0x90; 8]);
        let mut ui = ui(&bytes);
        ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
        ui.dispatch(Command::SetMode(ViewMode::Code));
        let output = screen(&mut ui, 100, 25);
        let row: String = output.lines().nth(1).unwrap().chars().skip(12).collect();
        let row: Vec<_> = row.split_whitespace().collect();
        let expected: Vec<_> = separator.split_whitespace().collect();
        assert_eq!((row[0], &row[1..]), (name, &expected[..]));
    }
}

#[test]
fn string_instructions_have_no_operands_like_the_windows_reference() {
    for record in include_str!("../../../../tests/fixtures/x86-string-hiew-8.63.tsv").lines() {
        if record.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = record.split('\t').collect();
        let [bits, input, expected] = fields[..] else {
            panic!("malformed fixture row: {record}");
        };
        let mut bytes: Vec<u8> = (0..input.len() / 2)
            .map(|index| u8::from_str_radix(&input[index * 2..index * 2 + 2], 16).unwrap())
            .collect();
        bytes.extend([0x90; 8]);
        let mut ui = ui(&bytes);
        let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
        ui.dispatch(Command::SetDecodeMode(Some(mode)));
        ui.dispatch(Command::SetMode(ViewMode::Code));
        hiew_opcode_column(&mut ui);
        let output = screen(&mut ui, 80, 25);
        let row: String = output.lines().nth(1).unwrap().chars().skip(12).collect();
        assert_eq!(
            row.trim_end(),
            format!("{input:<31}{expected}"),
            "x86-{bits}"
        );
    }
    // The XMM instructions with the same names keep their operands.
    for (input, expected) in [
        (&[0xF2, 0x0F, 0x10, 0xC1][..], "movsd        xmm0,xmm1"),
        (&[0xF2, 0x0F, 0xC2, 0xC1, 0x03], "cmpunordsd   xmm0,xmm1"),
    ] {
        let mut ui = ui(input);
        ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)));
        ui.dispatch(Command::SetMode(ViewMode::Code));
        assert!(screen(&mut ui, 80, 25).contains(expected), "{expected}");
    }
}

#[test]
fn decode_raw_rows_match_windows_reference_screens() {
    let mut differences = Vec::new();
    for record in include_str!("../../../../tests/fixtures/x86-raw-rows-hiew-8.63.tsv").lines() {
        if record.starts_with('#') {
            continue;
        }
        let mut fields = record.split('\t');
        let (Some(bits), Some(input)) = (fields.next(), fields.next()) else {
            panic!("malformed fixture row: {record}");
        };
        let expected: Vec<_> = fields.collect();
        let mut bytes: Vec<u8> = (0..input.len() / 2)
            .map(|index| u8::from_str_radix(&input[index * 2..index * 2 + 2], 16).unwrap())
            .collect();
        bytes.extend([0x90; 8]);
        let mut ui = ui(&bytes);
        let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
        ui.editor
            .dispatch(Command::SetDecodeMode(Some(mode)))
            .unwrap();
        ui.editor
            .dispatch(Command::SetMode(ViewMode::Code))
            .unwrap();
        let mut actual = hiew_code_rows(&mut ui);
        actual.retain(|row| !row.is_empty());
        assert_unchanged(&mut ui, &bytes);
        if actual != expected {
            differences.push(format!(
                "{bits} {input}\n  HIEW:    {expected:?}\n  hiewbie: {actual:?}"
            ));
        }
    }
    assert!(
        differences.is_empty(),
        "{} rows differ:\n{}",
        differences.len(),
        differences.join("\n")
    );
}

#[test]
fn decode_extension_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-extensions-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_vector_predicates_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-predicate-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_fma3_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-fma3-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_avx_lane_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-avx-lanes-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_avx_move_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-avx-moves-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_avx_arithmetic_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-avx-arithmetic-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_lane_operand_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-lane-operands-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_bit_manipulation_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-bit-manipulation-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_group_nine_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-group-nine-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_rtm_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-rtm-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_crc_movbe_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-crc-movbe-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_sse4a_vmx_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-sse4a-vmx-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_sse_legacy_controls_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-sse-legacy-controls-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_sha_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-sha-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_prefetch_and_long_nop_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-hints-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_group_two_rows_preserve_aliases_and_memory_operands() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-group-two-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_packed_shift_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-packed-shifts-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_sse42_string_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-sse42-strings-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_system_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-system-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_invalidation_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-invalidation-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_special_registers_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-special-registers-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_extended_prefix_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-extension-boundaries-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_3dnow_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x86-3dnow-hiew-8.63.tsv"
    ));
}

#[test]
fn decode_3dnow_unknown_register_keeps_the_register_color() {
    let mut ui = ui(&[0x41, 0x0f, 0x0f, 0xca, 0x9e, 0x41, 0x0f, 0x0f, 0xca, 0]);
    ui.editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
        .unwrap();
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    let mut terminal = Terminal::new(TestBackend::new(100, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    for row in [1, 2] {
        assert_eq!(buffer[(62, row)].symbol(), "?");
        assert_eq!(buffer[(62, row)].fg, ratatui::style::Color::Reset);
    }
}

#[test]
fn decode_x87_wait_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x87-wait-hiew-8.63.tsv"
    ));
}

/// The decoder chooser's CPU row with `value` on the right.
fn cpu_row(value: &str) -> String {
    format!("║ CPU{value:>23} ║")
}

#[test]
fn cpu_catalog_does_not_displace_code_or_navigation_on_resize() {
    let original = [0xdf, 0xc3, 0xdd, 0xc9, 0xeb, 0x00, 0xc3, 0xda, 0xc1];
    let mut app = ui(&original);
    control(&mut app, KeyCode::Char('a'));
    key(&mut app, KeyCode::Enter);
    let before = screen(&mut app, 80, 25);
    assert!(before.contains("fxch4"));
    control(&mut app, KeyCode::Char('a'));
    key(&mut app, KeyCode::Char('c'));
    assert!(screen(&mut app, 80, 25).contains(&cpu_row("intel-x87")));
    key(&mut app, KeyCode::Enter);
    let wide = screen(&mut app, 80, 25);
    assert!(wide.contains("CPU intel-x87"), "{wide}");
    assert!(wide.contains("ffreep st(3) ; Intel free + pop"), "{wide}");
    assert!(wide.contains("fxch st(1) ; Intel reserved alias"), "{wide}");
    assert!(screen(&mut app, 100, 35).contains("ffreep st(3) ; Intel free + pop"));
    let small = screen(&mut app, 42, 10);
    assert!(
        small.contains("DFC3") && small.contains("ffreep st(3)"),
        "{small}"
    );
    assert!(!small.contains(" ; Intel"));
    assert_eq!(screen(&mut app, 80, 25), wide);
    key(&mut app, KeyCode::Down);
    assert_eq!(app.editor.cursor().get(), 2);
    key(&mut app, KeyCode::Char('1'));
    assert_eq!(app.editor.cursor().get(), 6);
    key(&mut app, KeyCode::Char('0'));
    for (profile, reserved, risk) in [
        ("intel-90672", "db 0xdf, 0xc3 ; reserved x87", false),
        ("amd-x87", "db 0xdf, 0xc3 ; AMD reserved x87", false),
        ("amd-800f12", "db 0xdf, 0xc3 ; AMD reserved x87", true),
        ("x86-strict", "db 0xdf, 0xc3 ; reserved x87", false),
    ] {
        control(&mut app, KeyCode::Char('a'));
        key(&mut app, KeyCode::Char('c'));
        let picker = screen(&mut app, 80, 25);
        assert!(picker.contains(&cpu_row(profile)), "{picker}");
        key(&mut app, KeyCode::Enter);
        app.dispatch(Command::Goto(FileOffset::new(0)));
        let rows = screen(&mut app, 80, 25);
        assert!(rows.contains(reserved), "{rows}");
        assert_eq!(rows.contains(" ; FCOMI/FCMOV risk"), risk, "{rows}");
    }
    control(&mut app, KeyCode::Char('a'));
    key(&mut app, KeyCode::Char('c'));
    key(&mut app, KeyCode::Enter);
    assert_eq!(screen(&mut app, 80, 25), before);
    assert_eq!(bytes(&mut app), original);
    assert!(!app.editor.document().is_dirty());
}

#[test]
fn arm_core_notes_follow_the_selected_architecture_on_resize() {
    // AArch64 NOP, PACIASP, BTI C and TSB CSYNC.
    let original = [
        0x1f, 0x20, 0x03, 0xd5, 0x3f, 0x23, 0x03, 0xd5, 0x5f, 0x24, 0x03, 0xd5, 0x5f, 0x22, 0x03,
        0xd5,
    ];
    let mut app = ui(&original);
    control(&mut app, KeyCode::Char('a'));
    key(&mut app, KeyCode::Char('6'));
    key(&mut app, KeyCode::Enter);
    let before = screen(&mut app, 80, 25);
    assert!(
        before.contains("paciasp") && !before.contains(" ; NOP"),
        "{before}"
    );
    for (profile, caption, pauth, risk) in [
        ("cortex-a53-r0p4", "CPU A53 r0p4", true, false),
        ("cortex-a710-r2p0", "CPU A710 r2p0", false, true),
        ("cortex-a710-r2p1", "CPU A710 r2p1", false, false),
    ] {
        // Enter applies the selected row, so keep AArch64 selected.
        control(&mut app, KeyCode::Char('a'));
        key(&mut app, KeyCode::Char('6'));
        key(&mut app, KeyCode::Char('c'));
        let picker = screen(&mut app, 80, 25);
        assert!(picker.contains(&cpu_row(profile)), "{picker}");
        key(&mut app, KeyCode::Enter);
        app.dispatch(Command::Goto(FileOffset::new(0)));
        let rows = screen(&mut app, 80, 25);
        assert!(rows.contains(caption), "{rows}");
        assert_eq!(
            rows.contains("paciasp ; NOP without PAuth"),
            pauth,
            "{rows}"
        );
        assert_eq!(rows.contains("bti c ; NOP without BTI"), pauth, "{rows}");
        assert_eq!(rows.contains("tsb csync ; TSB trace risk"), risk, "{rows}");
        if pauth {
            let small = screen(&mut app, 42, 10);
            assert!(
                small.contains("3F2303D5") && small.contains("paciasp"),
                "{small}"
            );
            assert!(!small.contains(" ; NOP"), "{small}");
            assert_eq!(screen(&mut app, 80, 25), rows);
        }
    }
    // The Thumb row starts the Cortex-A9 stops. C applies at once, and a
    // Cortex-A9 profile adds nothing to A64 rows.
    control(&mut app, KeyCode::Char('a'));
    key(&mut app, KeyCode::Char('5'));
    key(&mut app, KeyCode::Char('c'));
    assert!(screen(&mut app, 80, 25).contains(&cpu_row("cortex-a9-r2p0")));
    key(&mut app, KeyCode::Esc);
    let a64 = screen(&mut app, 80, 25);
    assert!(a64.contains("A64 ") && a64.contains("│hiewbie "), "{a64}");
    assert!(a64.contains("paciasp") && !a64.contains(" ; "), "{a64}");
    // The AArch64 row restarts its own list and then turns notes off.
    control(&mut app, KeyCode::Char('a'));
    key(&mut app, KeyCode::Char('6'));
    key(&mut app, KeyCode::Char('c'));
    assert!(screen(&mut app, 80, 25).contains(&cpu_row("cortex-a53-r0p4")));
    for _ in 0..3 {
        key(&mut app, KeyCode::Char('c'));
    }
    assert!(screen(&mut app, 80, 25).contains(&cpu_row("off")));
    key(&mut app, KeyCode::Enter);
    app.dispatch(Command::Goto(FileOffset::new(0)));
    assert_eq!(screen(&mut app, 80, 25), before);
    assert_eq!(bytes(&mut app), original);
    assert!(!app.editor.document().is_dirty());
}

#[test]
fn decode_x87_opcode_rows_match_observed_instruction_cells() {
    assert_observed_instruction_cells(include_str!(
        "../../../../tests/fixtures/x87-opcodes-hiew-8.63.tsv"
    ));
}

fn assert_observed_instruction_cells(corpus: &str) {
    let mut differences = Vec::new();
    for record in corpus.lines() {
        if record.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = record.split('\t').collect();
        let [bits, _, offset, _, input, shown, expected] = fields.as_slice() else {
            panic!("malformed fixture row: {record}");
        };
        let offset = usize::from_str_radix(offset, 16).unwrap();
        let mut bytes = vec![0x90; offset + 16];
        for (index, value) in bytes[offset..].iter_mut().take(input.len() / 2).enumerate() {
            *value = u8::from_str_radix(&input[index * 2..index * 2 + 2], 16).unwrap();
        }
        let mut ui = ui(&bytes);
        let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
        ui.editor
            .dispatch(Command::SetDecodeMode(Some(mode)))
            .unwrap();
        ui.editor
            .dispatch(Command::SetMode(ViewMode::Code))
            .unwrap();
        ui.editor
            .dispatch(Command::Goto(FileOffset::new(offset as u64)))
            .unwrap();
        ui.top = offset as u64;
        let output = screen(&mut ui, 100, 25);
        let row: Vec<_> = output.lines().nth(1).unwrap().chars().collect();
        let opcodes = row[12..42].iter().collect::<String>();
        let text = row[43..].iter().collect::<String>();
        if (opcodes.trim_end(), text.trim_end()) != (*shown, *expected) {
            differences.push(format!("{record} | actual: {opcodes}{text:?}"));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn decode_split_immediates_use_the_observed_ini_color() {
    use ratatui::style::Color;

    let directory = tempfile::tempdir().unwrap();
    let ini = directory.path().join("color.ini");
    std::fs::write(
        &ini,
        b"[HiewIni 5.03]\nColorCodeName = 0x1C\nColorCodeNumber = 0x1D\n",
    )
    .unwrap();
    let settings = crate::hiew_ini::load_settings(Some(&ini)).unwrap();
    let mut data = Vec::new();
    for value in [0x9fff_ffff_4433_2211_u64, 0xa000_0000_4433_2211, u64::MAX] {
        data.extend_from_slice(&[0x48, 0xb8]); // MOV RAX, imm64
        data.extend_from_slice(&value.to_le_bytes());
    }
    let mut ui = ui(&data);
    ui.code_colors = settings.code_colors;
    ui.editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
        .unwrap();
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    let mut terminal = Terminal::new(TestBackend::new(100, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    for (row, glyph, color) in [
        (1, "9", Color::LightMagenta),
        (2, "A", Color::LightRed),
        (3, "-", Color::LightMagenta),
    ] {
        let cell = &buffer[(60, row)];
        assert_eq!(cell.symbol(), glyph);
        assert_eq!(cell.fg, color);
        assert_eq!(cell.bg, Color::Blue);
    }
}

#[test]
fn decode_ini_colors_apply_to_memory_and_numeric_cells_independently() {
    use ratatui::style::Color;

    let directory = tempfile::tempdir().unwrap();
    let ini = directory.path().join("color.ini");
    std::fs::write(
        &ini,
        b"[HiewIni 5.03]\nColorCodeMemory = 0x1A\nColorCodeNumber = 0x1D\n",
    )
    .unwrap();
    let settings = crate::hiew_ini::load_settings(Some(&ini)).unwrap();
    // mov eax,[ecx]; push 41h; jz +0
    let mut ui = ui(&[0x8b, 0x01, 0x6a, 0x41, 0x74, 0, 0xc3]);
    ui.code_colors = settings.code_colors;
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(60, 1)].symbol(), "[");
    assert_eq!(buffer[(60, 1)].fg, Color::LightGreen);
    for row in [2, 3] {
        assert_eq!(buffer[(56, row)].symbol(), "0");
        assert_eq!(buffer[(56, row)].fg, Color::LightMagenta);
        assert_eq!(buffer[(56, row)].bg, Color::Blue);
    }
}

#[test]
fn code_names_the_carry_branch_jc_in_32_bit_mode() {
    // HIEW 8.63 shows `jc` for 72h in 16-bit (#920), 32-bit and 64-bit Decode.
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        let mut ui = ui(&[0x72, 0x73, 0x0f, 0x82, 0, 0, 0, 0]);
        ui.editor
            .dispatch(Command::SetDecodeMode(Some(mode)))
            .unwrap();
        ui.editor
            .dispatch(Command::SetMode(ViewMode::Code))
            .unwrap();
        let output = screen(&mut ui, 80, 25);
        let rows: Vec<_> = output.lines().skip(1).take(2).collect();
        for row in &rows {
            let mnemonic = row.split_whitespace().nth(3).unwrap();
            assert_eq!(mnemonic, "jc", "{mode:?}: {row}");
        }
        assert_unchanged(&mut ui, &[0x72, 0x73, 0x0f, 0x82, 0, 0, 0, 0]);
    }
}

#[test]
fn x64_code_preserves_observed_invalid_row_boundaries() {
    let mut ui = ui(&[0xff, 0xff, 0x90, 0x1f, 0x72, 0x00, 0x6d, 0xc3]);
    ui.editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
        .unwrap();
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    let output = screen(&mut ui, 120, 25);
    for (row, (bytes, mnemonic)) in output.lines().skip(1).zip([
        ("00000000: FFFF", "#UD"),
        ("00000002: 90", "nop"),
        ("00000003: 1F", "#UD(64)"),
        ("00000004: 7200", "jc"),
        ("00000006: 6D", "insd"),
        ("00000007: C3", "retn"),
    ]) {
        assert!(row.contains(bytes), "{row}");
        let rendered: String = row.chars().skip(43).collect();
        assert_eq!(rendered.split_whitespace().next(), Some(mnemonic), "{row}");
        if mnemonic == "insd" {
            assert_eq!(rendered.trim_end(), "insd");
        }
    }
}

#[test]
fn decode_opcode_column_wraps_and_restores_after_editing() {
    let original = [0x8d, 0x80, 0x78, 0x56, 0x34, 0x12, 0x74, 0x01, 0xcc, 0xc3];
    let mut ui = ui(&original);
    ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::Goto(FileOffset::new(1)));
    ui.top = 0;
    let assert_column = |ui: &mut Ui<MemorySource>, width, column, visible: &str| {
        let output = screen(ui, width, 25);
        let row: Vec<_> = output.lines().nth(1).unwrap().chars().collect();
        assert_eq!(
            row[12..column - 1].iter().collect::<String>().trim_end(),
            visible
        );
        assert_eq!(row[column..column + 3].iter().collect::<String>(), "lea");
        assert_eq!(
            output.lines().nth(4).unwrap().chars().nth(column - 1),
            Some('1')
        );
        assert_eq!(ui.editor.cursor(), FileOffset::new(1));
        assert_eq!(ui.top, 0);
    };
    // The width of the screen gives the first width, 11 bytes at 80 columns
    // and all 15 at 100, and a step starts from the width in view.
    assert_column(&mut ui, 80, 35, "8D8078563412");
    assert_column(&mut ui, 100, 43, "8D8078563412");
    screen(&mut ui, 80, 25);
    ui.key(KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL));
    assert_column(&mut ui, 80, 33, "8D8078563412");
    assert_column(&mut ui, 100, 33, "8D8078563412");
    // Back at the first width, the column follows the screen again.
    screen(&mut ui, 80, 25);
    index_command(&mut ui, "analysis.widen-opcode-column");
    assert_column(&mut ui, 80, 35, "8D8078563412");
    assert_column(&mut ui, 100, 43, "8D8078563412");

    let generation = ui.editor.document().revision().unwrap();
    ui.key(KeyEvent::new(KeyCode::Right, KeyModifiers::CONTROL));
    assert_column(&mut ui, 100, 13, "");
    ui.key(KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL));
    assert_column(&mut ui, 100, 43, "8D8078563412");
    index_command(&mut ui, "analysis.widen-opcode-column");
    ui.key(KeyEvent::new(KeyCode::Right, KeyModifiers::CONTROL));
    assert_column(&mut ui, 80, 15, "8D");
    assert!(generation.matches(ui.editor.document()));

    key(&mut ui, KeyCode::F(3));
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((14, 1));
    assert!(screen(&mut ui, 80, 25).contains("8D8078563412"));
    ui.key(KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL));
    key(&mut ui, KeyCode::Esc);
    assert_column(&mut ui, 80, 15, "8D");
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn a_narrow_opcode_column_wraps_at_its_widest_one() {
    let mut ui = ui(&[0x8d, 0x80, 0x78, 0x56, 0x34, 0x12]);
    ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
    ui.dispatch(Command::SetMode(ViewMode::Code));
    let bytes = |ui: &mut Ui<MemorySource>| {
        let output = screen(ui, 50, 25);
        let row = output.lines().nth(1).unwrap();
        let mnemonic = row.chars().position(|cell| cell == 'l').unwrap();
        (mnemonic - 13) / 2
    };
    let widest = 12;
    assert_eq!(bytes(&mut ui), 5);
    for expected in (6..=widest).chain(0..=5) {
        ui.key(KeyEvent::new(KeyCode::Right, KeyModifiers::CONTROL));
        assert_eq!(bytes(&mut ui), expected);
    }
    for expected in (0..5).rev().chain([widest, widest - 1]) {
        ui.key(KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL));
        assert_eq!(bytes(&mut ui), expected);
    }
}

#[test]
fn code_columns_stay_in_place_where_raw_addresses_pass_four_gib() {
    // The file passes 4 GiB, ends one byte before it, or lies behind it.
    for (base, wide) in [
        (0xffff_ff00, true),
        (0xffff_fda8, false),
        (0x1_0000_0000, true),
    ] {
        for (width, height) in [(80, 25), (100, 35)] {
            let mut app = ui(&[0x48, 0x89, 0xc8].repeat(200));
            app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)));
            app.dispatch(Command::SetRawBase(VirtualAddress::new(base)));
            app.dispatch(Command::SetMode(ViewMode::Code));
            let mut columns = Vec::new();
            for _ in 0..12 {
                let output = screen(&mut app, width, height);
                for row in output.lines().filter(|row| row.contains("rax,rcx")) {
                    assert_eq!(row.contains('`'), wide, "{row}");
                    let cells: Vec<char> = row.chars().collect();
                    let at = |text: &str| {
                        let text: Vec<char> = text.chars().collect();
                        cells.windows(text.len()).position(|cells| cells == text)
                    };
                    columns.push((at("4889C8"), at("mov"), at("rax,rcx")));
                }
                key(&mut app, KeyCode::PageDown);
            }
            assert_eq!(app.editor.cursor().get(), 597);
            assert!(columns.len() > 200);
            columns.dedup();
            assert_eq!(columns.len(), 1, "{base:X} {width}: {columns:?}");
        }
    }
}

#[test]
fn pe32_decode_writes_mapped_branch_targets_with_nine_digits_like_hiew() {
    // HIEW 8.63 writes `jmps .000401030` and `call .000401034` in a PE32
    // image at 100×35: a dot and nine digits, like a raw target.
    let mut image = vec![0; 0x400];
    image[..2].copy_from_slice(b"MZ");
    image[0x3c..0x40].copy_from_slice(&0x80_u32.to_le_bytes());
    image[0x80..0x84].copy_from_slice(b"PE\0\0");
    image[0x84..0x86].copy_from_slice(&0x14c_u16.to_le_bytes());
    image[0x86..0x88].copy_from_slice(&1_u16.to_le_bytes());
    image[0x94..0x96].copy_from_slice(&0xe0_u16.to_le_bytes());
    let optional = 0x98;
    image[optional..optional + 2].copy_from_slice(&0x10b_u16.to_le_bytes());
    image[optional + 16..optional + 20].copy_from_slice(&0x1000_u32.to_le_bytes());
    image[optional + 28..optional + 32].copy_from_slice(&0x40_0000_u32.to_le_bytes());
    image[optional + 32..optional + 36].copy_from_slice(&0x1000_u32.to_le_bytes());
    image[optional + 36..optional + 40].copy_from_slice(&0x200_u32.to_le_bytes());
    image[optional + 56..optional + 60].copy_from_slice(&0x2000_u32.to_le_bytes());
    image[optional + 60..optional + 64].copy_from_slice(&0x200_u32.to_le_bytes());
    let section = optional + 0xe0;
    image[section..section + 5].copy_from_slice(b".text");
    image[section + 8..section + 12].copy_from_slice(&0x20_u32.to_le_bytes());
    image[section + 12..section + 16].copy_from_slice(&0x1000_u32.to_le_bytes());
    image[section + 16..section + 20].copy_from_slice(&0x200_u32.to_le_bytes());
    image[section + 20..section + 24].copy_from_slice(&0x200_u32.to_le_bytes());
    image[section + 36..section + 40].copy_from_slice(&0x6000_0020_u32.to_le_bytes());
    // jmps .00401006; call .00401008; nop; nop; retn
    image[0x200..0x209].copy_from_slice(&[0xeb, 0x04, 0xe8, 0x01, 0, 0, 0, 0x90, 0x90]);
    image[0x208] = 0xc3;
    let mut ui = ui(&image);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::Goto(FileOffset::new(0x200)));
    ui.top = 0x200;
    let output = screen(&mut ui, 100, 35);
    let rows: Vec<&str> = output.lines().skip(1).take(2).collect();
    assert!(rows[0].contains(".00401000: EB04"), "{}", rows[0]);
    assert!(
        rows[0].contains("jmps        .000401006 --↓1"),
        "{}",
        rows[0]
    );
    assert!(
        rows[1].contains("call        .000401008 --↓2"),
        "{}",
        rows[1]
    );
}

#[test]
fn pe64_decode_matches_compact_and_wide_windows_instruction_cells() {
    let mut image = pe_fixture();
    let instructions = [
        0xff, 0xff, 0x1f, 0x62, 0x6c, 0x66, 0x6d, 0x6d, 0x6e, 0x66, 0x6f, 0x6f, 0xf3, 0x6e, 0xb8,
        0x78, 0x56, 0x34, 0x01, 0x72, 0x00, 0x8b, 0x43, 0x57, 0xcd, 0x21, 0x80, 0x00, 0x00, 0x90,
    ];
    let start = 0x1c;
    image[start..start + instructions.len()].copy_from_slice(&instructions);
    for (width, opcode_column) in [(80, 12), (88, 12), (89, 21), (100, 21)] {
        let mut ui = ui(&image);
        ui.dispatch(Command::SetMode(ViewMode::Code));
        ui.dispatch(Command::Goto(FileOffset::new(start as u64)));
        ui.top = start as u64;
        hiew_opcode_column(&mut ui);
        let output = screen(&mut ui, width, 25);
        assert!(
            output
                .lines()
                .next()
                .unwrap()
                .contains("PE+.00000001`4000001C")
        );
        let mnemonic_column = opcode_column + 31;
        for (row, (offset, opcode, instruction)) in output.lines().skip(1).zip([
            (0x1c, "FFFF", "#UD"),
            (0x1e, "1F", "#UD(64)"),
            (0x1f, "62", "#UD(64)"),
            (0x20, "6C", "insb"),
            (0x21, "666D", "insw"),
            (0x23, "6D", "insd"),
            (0x24, "6E", "outsb"),
            (0x25, "666F", "outsw"),
            (0x27, "6F", "outsd"),
            (0x28, "F36E", "rep outsb"),
            (0x2a, "B878563401", "mov          eax,001345678 ;'☺4Vx'"),
            (0x2f, "7200", "jc          .00000001`40000031 --↓1"),
            (0x31, "8B4357", "mov          eax,[rbx][057]"),
            (0x34, "CD21", "int          021 ;'!'"),
            (0x36, "800000", "add          b,[rax],0"),
        ]) {
            let address = if opcode_column == 12 {
                format!(".400000{offset:02X}:")
            } else {
                format!(".00000001`400000{offset:02X}:")
            };
            assert!(
                row.chars()
                    .skip(1)
                    .collect::<String>()
                    .starts_with(&address),
                "{row}"
            );
            assert_eq!(
                row.chars()
                    .skip(opcode_column)
                    .take(opcode.len())
                    .collect::<String>(),
                opcode
            );
            assert_eq!(
                row.chars()
                    .skip(mnemonic_column)
                    .collect::<String>()
                    .trim_end(),
                instruction,
                "{row}"
            );
        }
        key(&mut ui, KeyCode::F(3));
        let mut terminal = Terminal::new(TestBackend::new(width, 25)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        terminal
            .backend_mut()
            .assert_cursor_position((opcode_column as u16, 1));
        let edit = screen(&mut ui, width, 25);
        let branch: String = edit
            .lines()
            .nth(12)
            .unwrap()
            .chars()
            .skip(mnemonic_column)
            .collect();
        assert_eq!(branch.trim_end(), "jc           000000031");
        let destination = edit.lines().nth(13).unwrap();
        assert_eq!(destination.chars().nth(mnemonic_column - 1), Some(' '));
        assert!(!edit.contains("--↓1"));
    }
}

#[test]
fn wide_text_bar_shows_the_module_slot_and_the_twelfth_key() {
    let mut ui = ui(b"hello");
    ui.dispatch(Command::SetMode(ViewMode::Text));
    let wide = screen(&mut ui, 100, 25);
    let expected = if cfg!(target_os = "macos") {
        "C-n Hem 12"
    } else {
        "11Hem   12"
    };
    assert!(wide.lines().last().unwrap().ends_with(expected));
    let compact = screen(&mut ui, 80, 25);
    assert!(compact.lines().last().unwrap().ends_with("10Quit"));
    key(&mut ui, KeyCode::F(1));
    let chord = if cfg!(target_os = "macos") {
        "C-n"
    } else {
        "F11"
    };
    let help = screen(&mut ui, 100, 50);
    assert!(help.contains(&format!("{chord:<8} - Hem")));
    key(&mut ui, KeyCode::Tab);
    key(&mut ui, KeyCode::Left);
    assert!(screen(&mut ui, 100, 35).contains(&format!("{chord} Hem")));
    for _ in 0..9 {
        key(&mut ui, KeyCode::Down);
    }
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(ui.dialog, Some(Dialog::Extensions(_))));
    assert_eq!(bytes(&mut ui), b"hello");
}

#[test]
fn names_is_bound_in_hex_and_decode_view() {
    let mut ui = ui(b"hello");
    for mode in [ViewMode::Hex, ViewMode::Code] {
        ui.dispatch(Command::SetMode(mode));
        assert!(
            screen(&mut ui, 100, 25)
                .lines()
                .last()
                .unwrap()
                .ends_with("12Names")
        );
        key(&mut ui, KeyCode::F(12));
        let list = screen(&mut ui, 80, 25);
        assert!(list.lines().nth(3).unwrap().contains("╔═+;═══"), "{list}");
        key(&mut ui, KeyCode::Esc);
    }
    ui.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut ui, KeyCode::F(12));
    assert!(ui.dialog.is_none());
}

#[test]
fn names_help_uses_the_same_bindings_and_availability_as_the_list() {
    use hiewbie_core::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};

    let fixture = b"ABCD";
    for (row, slot, modifiers, label) in [
        (0, 2, KeyModifiers::NONE, "Coment"),
        (3, 5, KeyModifiers::NONE, "Names"),
        (5, 8, KeyModifiers::NONE, "Clear"),
        (9, 12, KeyModifiers::NONE, "Import"),
        (10, 12, KeyModifiers::SHIFT, "Export"),
        (11, 2, KeyModifiers::CONTROL, "Colors"),
        (12, 3, KeyModifiers::CONTROL, "Bkmark"),
    ] {
        let mut direct = ui(fixture);
        let mut help = ui(fixture);
        for ui in [&mut direct, &mut help] {
            ui.dispatch(Command::SetAnnotationText {
                kind: TextAnnotation::Name,
                domain: AnnotationDomain::File,
                text: AnnotationText::new("entry").unwrap(),
                id: None,
            });
            key(ui, KeyCode::F(12));
        }
        let list = screen(&mut help, 100, 25);
        let footer = list.lines().last().unwrap();
        assert!(footer.contains("12Import"));
        assert!(!footer.contains("10Quit"));
        if modifiers.is_empty() {
            assert!(footer.contains(&format!("{slot}{label}")));
        } else {
            direct.update_held_modifiers(modifiers, true);
            let held = screen(&mut direct, 100, 25);
            let footer = held.lines().last().unwrap();
            assert!(footer.contains(&format!("{slot}{label}")), "{footer}");
            assert!(!footer.contains("12Import"));
            direct.update_held_modifiers(KeyModifiers::NONE, false);
        }
        key(&mut help, KeyCode::F(1));
        let index = screen(&mut help, 100, 25);
        assert!(index.contains("[Names]"));
        assert!(index.contains(label));
        for _ in 0..row {
            key(&mut help, KeyCode::Down);
        }
        assert_eq!(
            key(&mut help, KeyCode::Char(' ')),
            direct.key(KeyEvent::new(KeyCode::F(slot), modifiers)),
            "{label}"
        );
        assert_eq!(screen(&mut help, 100, 25), screen(&mut direct, 100, 25));
        assert_eq!(bytes(&mut help), fixture);
        assert!(!help.editor.document().is_dirty());
    }

    let mut empty = ui(fixture);
    key(&mut empty, KeyCode::F(12));
    key(&mut empty, KeyCode::F(1));
    for _ in 0..3 {
        key(&mut empty, KeyCode::Down);
    }
    let inactive = screen(&mut empty, 100, 25);
    assert!(inactive.contains("The sidecar is current"));
    assert!(inactive.contains("Names is empty"));
    for action in [KeyCode::Char(' '), KeyCode::Enter] {
        assert_eq!(key(&mut empty, action), UiAction::Continue);
        if action == KeyCode::Char(' ') {
            assert_eq!(screen(&mut empty, 100, 25), inactive);
        }
    }
    assert!(matches!(empty.dialog, Some(Dialog::Annotations(_))));
}

#[test]
fn ctrl_g_opens_help_in_the_encoding_chooser_and_not_in_a_name_prompt() {
    use hiewbie_core::annotations::{AnnotationDialog, TextAnnotation};

    let fixture = b"\xff\xfeA\0";
    let mut direct = ui(fixture);
    let mut fallback = ui(fixture);
    for ui in [&mut direct, &mut fallback] {
        ui.dispatch(Command::SetMode(ViewMode::Text));
        key(ui, KeyCode::F(8));
        assert!(matches!(ui.dialog, Some(Dialog::TextEncoding(_))));
    }
    key(&mut direct, KeyCode::F(1));
    control(&mut fallback, KeyCode::Char('g'));
    assert!(fallback.active_help().is_some());
    assert_eq!(screen(&mut fallback, 100, 30), screen(&mut direct, 100, 30));
    key(&mut fallback, KeyCode::Esc);
    assert!(fallback.active_help().is_none());
    assert!(matches!(fallback.dialog, Some(Dialog::TextEncoding(_))));

    // HIEW's name and comment prompts have no Help (FK-13).
    for kind in [TextAnnotation::Name, TextAnnotation::Comment] {
        let mut prompt = ui(b"ABCD");
        prompt.dispatch(Command::OpenAnnotations(AnnotationDialog::Text(kind)));
        prompt.paste("entry");
        let draft = screen(&mut prompt, 100, 30);
        for help in [KeyCode::F(1), KeyCode::F(2)] {
            key(&mut prompt, help);
            assert_eq!(screen(&mut prompt, 100, 30), draft, "{kind:?}");
        }
        control(&mut prompt, KeyCode::Char('g'));
        assert!(prompt.active_help().is_none());
        assert_eq!(screen(&mut prompt, 100, 30), draft, "{kind:?}");
    }
}

#[test]
fn name_and_path_prompts_limit_explicit_clipboard_reads() {
    use hiewbie_core::annotations::{AnnotationDialog, MAX_ANNOTATION_TEXT, TextAnnotation};

    let fixture = b"ABCD";
    let paste = KeyEvent::new(KeyCode::Insert, KeyModifiers::SHIFT);
    let mut ui = ui(fixture);
    ui.dispatch(Command::OpenAnnotations(AnnotationDialog::Text(
        TextAnnotation::Comment,
    )));
    assert!(ui.clipboard_key(paste, |limit| {
        assert_eq!(limit, MAX_ANNOTATION_TEXT);
        Ok("Café".into())
    }));
    assert!(ui.has_input_caret());
    assert!(screen(&mut ui, 100, 25).contains("Café"));
    assert!(ui.editor.annotations().entries().is_empty());
    key(&mut ui, KeyCode::Esc);

    // HIEW 8.63's path prompt has no Help: the pasted path replaces the
    // proposed one, and Enter submits it.
    key(&mut ui, KeyCode::F(12));
    key(&mut ui, KeyCode::F(12));
    assert!(ui.clipboard_key(paste, |limit| {
        assert!(limit > 0);
        Ok("source.namet".into())
    }));
    let path_draft = screen(&mut ui, 100, 25);
    assert!(path_draft.contains("source.namet░"), "{path_draft}");
    let UiAction::NamesFile(request) = key(&mut ui, KeyCode::Enter) else {
        panic!("expected a Names file request");
    };
    assert_eq!(request.transfer, name_transfer::Transfer::Import);
    assert_eq!(request.typed, "source.namet");
    assert_eq!(bytes(&mut ui), fixture);
}

#[test]
fn text_pe_title_displays_a_mapped_address_without_moving_the_raw_cursor() {
    let mut ui = ui(&pe_fixture());
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Text))
        .unwrap();
    let before = ui.editor.cursor();
    let output = screen(&mut ui, 133, 25);
    assert!(
        output
            .lines()
            .next()
            .unwrap()
            .contains("PE+.00000001`40000000")
    );
    assert_eq!(before, FileOffset::new(0));
    assert_eq!(ui.editor.cursor(), before);
}

#[test]
fn code_matches_the_observed_16_bit_instruction_rows() {
    for row in include_str!("../../../../tests/fixtures/x86-16-hiew-8.63.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = row.split('\t').collect();
        let [_, _, _, hex, _, _, opcodes, expected] = fields.as_slice() else {
            panic!("malformed fixture row: {row}");
        };
        let bytes: Vec<_> = (0..hex.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap())
            .collect();
        let mut ui = ui(&bytes);
        ui.editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)))
            .unwrap();
        key(&mut ui, KeyCode::Enter);
        let output = screen(&mut ui, 120, 25);
        let instruction = output.lines().nth(1).unwrap();
        let opcode_cells: String = instruction.chars().skip(12).take(30).collect();
        let operand_cells: String = instruction.chars().skip(43).collect();
        assert_eq!(opcode_cells.trim_end(), *opcodes, "{row}");
        assert_eq!(operand_cells.trim_end(), *expected, "{row}");
    }
}

#[test]
fn code_matches_observed_legacy_simd_opcode_and_operand_cells() {
    for row in include_str!("../../../../tests/fixtures/x86-sse-map-hiew-8.63.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let [bits, _, _, _, hex, opcodes, expected]: [&str; 7] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
        let mut bytes = [0x90; 16];
        for (index, byte) in bytes.iter_mut().take(hex.len() / 2).enumerate() {
            *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).unwrap();
        }
        let mut ui = ui(&bytes);
        ui.editor
            .dispatch(Command::SetDecodeMode(Some(mode)))
            .unwrap();
        key(&mut ui, KeyCode::Enter);
        let output = screen(&mut ui, 100, 8);
        let instruction = output.lines().nth(1).unwrap();
        let opcode_cells: String = instruction.chars().skip(12).take(30).collect();
        let operand_cells: String = instruction.chars().skip(43).collect();
        assert_eq!(opcode_cells.trim_end(), opcodes, "{row}");
        assert_eq!(operand_cells.trim_end(), expected, "{row}");
    }
}

/// #1582: also the default segment, and one that long mode ignores.
#[test]
fn code_shows_each_segment_prefix_of_a_memory_operand() {
    for row in include_str!("../../../../tests/fixtures/x86-segment-prefixes-hiew-8.63.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let [bits, address, hex, expected]: [&str; 4] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
        let address = u64::from_str_radix(address, 16).unwrap();
        let mut bytes = [0x90; 16];
        for (index, byte) in bytes.iter_mut().take(hex.len() / 2).enumerate() {
            *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).unwrap();
        }
        let mut ui = ui(&bytes);
        for command in [
            Command::SetDecodeMode(Some(mode)),
            Command::SetRawBase(VirtualAddress::new(address)),
        ] {
            ui.editor.dispatch(command).unwrap();
        }
        key(&mut ui, KeyCode::Enter);
        let output = screen(&mut ui, 110, 8);
        // An address above 32 bits takes nine more cells.
        let column = if bits == "64" { 52 } else { 43 };
        let shown: String = output
            .lines()
            .nth(1)
            .unwrap()
            .chars()
            .skip(column)
            .collect();
        let shown = shown.split(" --").next().unwrap();
        assert_eq!(shown.trim_end(), expected, "{row}");
    }
}

#[test]
fn code_uses_encoded_x86_displacements_and_hides_implicit_fld_destination() {
    for (mode, bytes, expected) in [
        (DecodeMode::X86_16, &[0xd9, 0xc0][..], "fld          st(0)"),
        (
            DecodeMode::X86_16,
            &[0x8b, 0x40, 0x0a],
            "mov          ax,[bx][si][00A]",
        ),
        (
            DecodeMode::X86_16,
            &[0x8b, 0x80, 0x0a, 0],
            "mov          ax,[bx][si][0000A]",
        ),
        (
            DecodeMode::X86_16,
            &[0xc5, 0xb8, 0x89, 0xff],
            "lds          di,[bx][si][-00077]",
        ),
        (
            DecodeMode::X86_16,
            &[0x8b, 0x80, 0, 0],
            "mov          ax,[bx][si][0]",
        ),
        (DecodeMode::X86_16, &[0x8b, 6, 4, 0], "mov          ax,[4]"),
        (
            DecodeMode::X86_16,
            &[0x67, 0x8b, 5, 0x34, 0x12, 0, 0],
            "mov          ax,[000001234]",
        ),
        (
            DecodeMode::X86_16,
            &[0x67, 0x8b, 0x80, 0x0a, 0, 0, 0],
            "mov          ax,[eax][00000000A]",
        ),
        (
            DecodeMode::X86_32,
            &[0x67, 0x8b, 6, 0x34, 0x12],
            "mov          eax,[01234]",
        ),
    ] {
        let mut ui = ui(bytes);
        ui.editor
            .dispatch(Command::SetDecodeMode(Some(mode)))
            .unwrap();
        key(&mut ui, KeyCode::Enter);
        let output = screen(&mut ui, 120, 25);
        let displayed: String = output.lines().nth(1).unwrap().chars().skip(43).collect();
        assert_eq!(displayed.trim_end(), expected, "{bytes:02X?}");
    }
}

#[test]
fn code_scrollbar_fills_from_the_top_like_hex() {
    // HIEW 8.63 filled these Decode scrollbar cells on 1,800 NOPs with 41h
    // at 2BCh, before and after a Hex search for 41h and at the end.
    let filled = |ui: &mut Ui<MemorySource>, width, height| {
        let output = screen(ui, width, height);
        let lines: Vec<_> = output.lines().collect();
        let column: String = lines
            .iter()
            .filter_map(|line| line.chars().next())
            .collect();
        let top: String = lines[1].chars().skip(2).take(8).collect();
        (top, column.matches('▓').count())
    };
    for (width, height, first, found, found_top) in
        [(80, 25, 2, 9, "00000217"), (100, 35, 7, 16, "000001CC")]
    {
        let mut original = vec![0x90; 1800];
        original[0x2bc] = 0x41;
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(filled(&mut ui, width, height), ("00000000".into(), first));
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::Tab);
        key(&mut ui, KeyCode::Tab);
        type_text(&mut ui, "41");
        key(&mut ui, KeyCode::Enter);
        ui.advance_search();
        assert_eq!(ui.editor.cursor(), FileOffset::new(0x2bc));
        assert_eq!(filled(&mut ui, width, height), (found_top.into(), found));
        control(&mut ui, KeyCode::End);
        assert_eq!(filled(&mut ui, width, height).1, usize::from(height) - 5);
        assert_unchanged(&mut ui, &original);
    }
}

#[test]
fn code_shows_an_x86_instruction_cut_off_by_the_end_of_the_file_as_one_row() {
    // HIEW 8.63 adds zeros and shows `and [bx][si][0],dx` for the first tail.
    for (tail, expected) in [
        (&[0x21, 0x90][..], "2190                           #TRUNC"),
        (&[0x21, 0x90, 0x90], "219090                         #TRUNC"),
        (&[0xcd], "CD                             #TRUNC"),
        (
            &[0xe8, 0x01, 0x00][..2],
            "E801                           #TRUNC",
        ),
        (&[0x0f], "0F                             #TRUNC"),
        (&[0x66], "66                             #TRUNC"),
        (&[0x83, 0xc0], "83C0                           #TRUNC"),
        (&[0x0f, 0xba], "0FBA                           #TRUNC"),
        (&[0x8e], "8E                             #TRUNC"),
        // Undefined opcodes with any next byte (#1454), as in HIEW.
        (&[0x0f, 0x04], "0F04                           #UD"),
        (&[0x0f, 0x38, 0xff], "0F38FF                         #UD"),
        (
            &[0xf0, 0x0f, 0x04],
            "F00F04                         #UD(lock)",
        ),
    ] {
        let mut original = vec![0x90; 64];
        original.extend_from_slice(tail);
        for mode in [DecodeMode::X86_16, DecodeMode::X86_32] {
            let mut ui = ui(&original);
            ui.editor
                .dispatch(Command::SetDecodeMode(Some(mode)))
                .unwrap();
            key(&mut ui, KeyCode::Enter);
            hiew_opcode_column(&mut ui);
            control(&mut ui, KeyCode::End);
            let output = screen(&mut ui, 80, 25);
            let rows: Vec<_> = output
                .lines()
                .skip(1)
                .take(23)
                .map(|line| line.chars().skip(1).collect::<String>())
                .filter(|line| !line.trim().is_empty())
                .collect();
            let last = rows.last().unwrap();
            assert_eq!(
                last.trim_end(),
                format!(" 00000040: {expected}"),
                "{tail:02X?} {mode:?}"
            );
            assert_eq!(
                rows[rows.len() - 2].trim_end(),
                " 0000003C: 90909090                       nop"
            );
            assert_eq!(
                ui.editor.cursor(),
                FileOffset::new(original.len() as u64 - 1)
            );
            key(&mut ui, KeyCode::Up);
            assert_eq!(ui.editor.cursor(), FileOffset::new(0x3c));
            assert_unchanged(&mut ui, &original);
        }
    }
}

#[test]
fn code_matches_the_observed_32_and_64_bit_extension_rows() {
    for row in include_str!("../../../../tests/fixtures/x86-32-64-hiew-8.63.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = row.split('\t').collect();
        let [bits, _, offset, _, hex, _, _, opcodes, expected] = fields.as_slice() else {
            panic!("malformed fixture row: {row}");
        };
        let mode = match *bits {
            "32" => DecodeMode::X86_32,
            "64" => DecodeMode::X86_64,
            _ => panic!("unexpected fixture bitness: {bits}"),
        };
        let offset = usize::from_str_radix(offset, 16).unwrap();
        let mut bytes = vec![0x90; offset];
        bytes.extend(
            (0..hex.len())
                .step_by(2)
                .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap()),
        );
        let mut ui = ui(&bytes);
        ui.editor
            .dispatch(Command::SetDecodeMode(Some(mode)))
            .unwrap();
        ui.editor
            .dispatch(Command::Goto(FileOffset::new(offset as u64)))
            .unwrap();
        key(&mut ui, KeyCode::Enter);
        ui.top = offset as u64;
        let output = screen(&mut ui, 120, 25);
        let instruction = output.lines().nth(1).unwrap();
        let opcode_cells: String = instruction.chars().skip(12).take(30).collect();
        let operand_cells: String = instruction.chars().skip(43).collect();
        assert_eq!(opcode_cells.trim_end(), *opcodes, "{row}");
        assert_eq!(operand_cells.trim_end(), *expected, "{row}");
        assert_unchanged(&mut ui, &bytes);
    }
}

#[test]
fn code_pe64_absolute_memory_uses_split_addresses_only_when_wide() {
    let mut image = pe_fixture();
    let instructions = [
        0x4c, 0x8b, 0x0d, 0x20, 0, 0, 0, 0x65, 0x8b, 0x04, 0x25, 0x34, 0x12, 0, 0,
    ];
    image[0x200..0x200 + instructions.len()].copy_from_slice(&instructions);
    let mut ui = ui(&image);
    ui.editor.dispatch(Command::GotoEntry).unwrap();
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    let output = screen(&mut ui, 120, 25);
    assert!(output.contains("mov          r9,[00000001`40001027]"));
    assert!(output.contains("mov          eax,gs:[000001234]"));
}

#[test]
fn code_pe64_operand_labels_open_hex_at_the_byte_and_restore_the_code_window() {
    let mut image = pe_fixture();
    // Data at an unaligned byte followed by a near-jump slot at offset 0x218.
    image[0x200..0x20d].copy_from_slice(&[0x4c, 0x8b, 0x0d, 10, 0, 0, 0, 0xff, 0x25, 11, 0, 0, 0]);
    image[0x211] = 0x5a;
    image[0x217] = 0xc3;
    image[0x218..0x220].copy_from_slice(&0x1_4000_1017_u64.to_le_bytes());
    let mut ui = ui(&image);
    ui.editor.dispatch(Command::GotoEntry).unwrap();
    key(&mut ui, KeyCode::Enter);
    let code = screen(&mut ui, 120, 25);
    assert!(code.contains("mov          r9,[00000001`40001011] --↓1"));
    assert!(code.contains("jmp          q,[00000001`40001018] --↓2"));
    key(&mut ui, KeyCode::Down);
    let _ = screen(&mut ui, 120, 25);
    key(&mut ui, KeyCode::Char('1'));
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor().get(), 0x211);
    assert!(
        screen(&mut ui, 120, 25)
            .lines()
            .nth(1)
            .unwrap()
            .starts_with("↑.00000001`40001010:  00 5A")
    );
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(ui.editor.cursor().get(), 0x207);
    assert_eq!(ui.top, 0x200);
    let _ = screen(&mut ui, 120, 25);
    key(&mut ui, KeyCode::Char('2'));
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(ui.editor.cursor().get(), 0x217);
    assert_eq!(bytes(&mut ui), image);
}

#[test]
fn code_edit_restore_keys_leave_the_explicit_physical_branch_return_available() {
    let original = pe_fixture();
    let mut ui = code_at_entry();
    screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::Char('1'));
    assert_eq!(ui.editor.cursor().get(), 0x206);

    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "CC");
    assert_eq!(ui.editor.cursor().get(), 0x207);
    assert_eq!(bytes(&mut ui)[0x206], 0xcc);
    key(&mut ui, KeyCode::Backspace);
    assert!(ui.editor.is_editing());
    assert_eq!(ui.editor.cursor().get(), 0x206);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());

    type_text(&mut ui, "CC");
    key(&mut ui, KeyCode::Left);
    key(&mut ui, KeyCode::F(3));
    assert_eq!(ui.editor.cursor().get(), 0x207);
    assert_eq!(bytes(&mut ui), original);
    assert!(screen(&mut ui, 80, 25).contains("EDITMODE"));
    assert!(ui.editor.is_editing());

    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.cursor().get(), 0x206);
    key(&mut ui, KeyCode::Backspace);
    assert!(!ui.editor.is_editing());
    assert_eq!(ui.editor.cursor().get(), 0x206);
    key(&mut ui, KeyCode::Char('0'));
    assert_eq!(ui.editor.cursor().get(), 0x200);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn decode_edit_scrolls_one_row_at_either_edge_and_keeps_the_digit() {
    // A one-byte push followed by a three-byte add. The last row is a push.
    let original = [0x50, 0x83, 0xc0, 0x01].repeat(80);
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = ui(&original);
        app.dispatch(Command::SetMode(ViewMode::Code));
        app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
        key(&mut app, KeyCode::F(3));
        screen(&mut app, width, height);
        let last = u64::from(height - 3) * 2;
        for _ in 0..height - 3 {
            key(&mut app, KeyCode::Down);
        }
        let frame = screen(&mut app, width, height);
        assert_eq!(app.editor.cursor().get(), last);
        assert!(frame.lines().nth(1).unwrap().contains("00000000: 50"));

        // The high digit turns PUSH into a two-byte short branch (70 83).
        type_text(&mut app, "7");
        key(&mut app, KeyCode::Down);
        let after = screen(&mut app, width, height);
        assert_eq!((app.top, app.editor.cursor().get()), (1, last + 2));
        assert!(after.lines().nth(1).unwrap().contains("00000001: 83C001"));
        assert!(
            after
                .lines()
                .nth(usize::from(height - 2))
                .unwrap()
                .contains(&format!("{:08X}: C0", last + 2))
        );
        assert!(app.hex_caret_on_low_digit());
        let mut edited = original.clone();
        edited[last as usize] = 0x70;
        assert_eq!(bytes(&mut app), edited);
        assert!(app.editor.document().is_dirty());

        for _ in 0..height - 2 {
            key(&mut app, KeyCode::Up);
        }
        let back = screen(&mut app, width, height);
        assert_eq!((app.top, app.editor.cursor().get()), (0, 0));
        assert!(back.lines().nth(1).unwrap().contains("00000000: 50"));
        assert!(app.hex_caret_on_low_digit());
        assert_eq!(bytes(&mut app), edited);
        key(&mut app, KeyCode::Up);
        assert_eq!(app.editor.cursor().get(), 0);
        key(&mut app, KeyCode::Esc);
        assert_eq!(bytes(&mut app), original);
        assert!(!app.editor.is_editing());
        assert!(!app.editor.document().is_dirty());
    }
}

#[test]
fn decode_edit_up_above_a_fresh_screen_uses_the_previous_instruction() {
    let source = [0x83, 0xc0, 0x01].repeat(600);
    let mut app = ui(&source);
    app.dispatch(Command::SetMode(ViewMode::Code));
    app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
    app.dispatch(Command::Goto(FileOffset::new(900)));
    app.top = 900;
    key(&mut app, KeyCode::F(3));
    screen(&mut app, 80, 25);
    for offset in [897, 894, 891] {
        key(&mut app, KeyCode::Up);
        let frame = screen(&mut app, 80, 25);
        assert_eq!((app.top, app.editor.cursor().get()), (offset, offset));
        assert!(
            frame
                .lines()
                .nth(1)
                .unwrap()
                .contains(&format!("{offset:08X}: 83C001"))
        );
    }
    assert!(app.editor.is_editing());
    assert!(!app.editor.document().is_dirty());
    assert_eq!(bytes(&mut app), source);
}

#[test]
fn decode_edit_paging_uses_the_new_instruction_length_and_keeps_the_digit() {
    let source = [0x50, 0x83, 0xc0, 1].repeat(64);
    let mut app = ui(&source);
    app.dispatch(Command::SetMode(ViewMode::Code));
    app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
    app.dispatch(Command::Goto(FileOffset::new(44)));
    key(&mut app, KeyCode::F(3));
    screen(&mut app, 80, 25);
    // The last one-byte PUSH becomes a two-byte branch before we page.
    type_text(&mut app, "7");
    key(&mut app, KeyCode::PageDown);
    assert_eq!((app.top, app.editor.cursor().get()), (46, 46));
    assert!(app.hex_caret_on_low_digit());
    assert_eq!(bytes(&mut app)[44], 0x70);
    assert!(app.editor.document().is_dirty());
    // Another key may arrive before the first redraw.
    key(&mut app, KeyCode::PageUp);
    screen(&mut app, 80, 25);
    assert_eq!((app.top, app.editor.cursor().get()), (0, 44));
    assert!(app.hex_caret_on_low_digit());
    assert!(app.editor.is_editing());
    key(&mut app, KeyCode::Esc);
    assert_eq!(bytes(&mut app), source);
    assert!(!app.editor.document().is_dirty());
}

#[test]
fn decode_edit_paging_stops_on_the_last_instruction_and_returns_to_the_first() {
    let source = [0x83, 0xc0, 1].repeat(25);
    let mut app = ui(&source);
    app.dispatch(Command::SetMode(ViewMode::Code));
    app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
    key(&mut app, KeyCode::F(3));
    screen(&mut app, 80, 25);
    for (code, top, cursor) in [
        (KeyCode::PageDown, 69, 69),
        (KeyCode::PageDown, 69, 72),
        (KeyCode::PageDown, 69, 72),
        (KeyCode::PageUp, 0, 66),
        (KeyCode::PageUp, 0, 0),
    ] {
        key(&mut app, code);
        screen(&mut app, 80, 25);
        assert_eq!((app.top, app.editor.cursor().get()), (top, cursor));
    }
    assert!(app.editor.is_editing());
    assert!(!app.editor.document().is_dirty());
    assert_eq!(bytes(&mut app), source);
}

#[test]
fn decode_edit_retraces_ambiguous_rows_on_a_large_file_with_bounded_reads() {
    // Every byte can start a two-byte MOV. Starting an odd number of bytes
    // earlier would lose the alignment of the rows we just saw.
    #[derive(Default)]
    struct Large {
        calls: usize,
        bytes: usize,
    }

    impl ByteSource for Large {
        fn len(&self) -> u64 {
            1 << 34
        }

        fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> io::Result<usize> {
            let count = self
                .len()
                .saturating_sub(offset.get())
                .min(output.len() as u64) as usize;
            output[..count].fill(0xb0);
            self.calls += 1;
            self.bytes += count;
            Ok(count)
        }
    }

    let mut app = Ui::new(
        Editor::new(Document::new(Large::default()), false),
        "large.bin".into(),
    );
    app.dispatch(Command::SetRaw(true));
    app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)));
    app.dispatch(Command::SetMode(ViewMode::Code));
    let origin = 1 << 33;
    app.dispatch(Command::Goto(FileOffset::new(origin)));
    app.top = origin;
    key(&mut app, KeyCode::F(3));
    screen(&mut app, 80, 25);
    let reads = |app: &Ui<Large>| {
        let source = app.editor.document().source();
        (source.calls, source.bytes)
    };
    let before = reads(&app);
    key(&mut app, KeyCode::PageDown);
    assert_eq!(
        (app.top, app.editor.cursor().get()),
        (origin + 46, origin + 46)
    );
    assert_eq!(reads(&app), before);
    screen(&mut app, 80, 25);
    let before = reads(&app);
    key(&mut app, KeyCode::PageUp);
    assert_eq!((app.top, app.editor.cursor().get()), (origin, origin + 44));
    assert_eq!(reads(&app), before);
    key(&mut app, KeyCode::PageDown);
    key(&mut app, KeyCode::PageUp);
    assert_eq!((app.top, app.editor.cursor().get()), (origin, origin + 44));
    app.dispatch(Command::Goto(FileOffset::new(origin)));
    screen(&mut app, 80, 25);
    let before = reads(&app);
    for _ in 0..23 {
        key(&mut app, KeyCode::Down);
    }
    assert_eq!(reads(&app), before);
    screen(&mut app, 80, 25);
    assert_eq!(
        (app.top, app.editor.cursor().get()),
        (origin + 2, origin + 46)
    );
    let before = reads(&app);
    for _ in 0..23 {
        key(&mut app, KeyCode::Up);
    }
    assert_eq!(app.editor.cursor().get(), origin);
    assert_eq!(reads(&app), before);
    screen(&mut app, 80, 25);
    for code in [KeyCode::Up, KeyCode::PageUp] {
        let before = reads(&app);
        key(&mut app, code);
        let after = reads(&app);
        assert!(app.editor.cursor().get() < origin);
        // One lookbehind plus at most 14 instructions that can span its end.
        assert!(after.0 - before.0 <= 15, "{before:?} -> {after:?}");
        assert!(
            after.1 - before.1 <= (23 + 14) * 15,
            "{before:?} -> {after:?}"
        );
        screen(&mut app, 80, 25);
    }
    assert!(app.editor.is_editing());
    assert!(!app.editor.document().is_dirty());
}

#[test]
fn decode_edit_steps_across_the_edges_by_digit_and_back_from_eof() {
    let source = [0x83, 0xc0, 0x01].repeat(24);
    let mut app = ui(&source);
    app.dispatch(Command::SetMode(ViewMode::Code));
    app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
    key(&mut app, KeyCode::F(3));
    screen(&mut app, 80, 25);
    app.dispatch(Command::Goto(FileOffset::new(68)));
    for _ in 0..2 {
        key(&mut app, KeyCode::Right);
    }
    screen(&mut app, 80, 25);
    assert_eq!((app.top, app.editor.cursor().get()), (3, 69));
    for _ in 0..22 {
        key(&mut app, KeyCode::Up);
    }
    key(&mut app, KeyCode::Left);
    let frame = screen(&mut app, 80, 25);
    assert_eq!((app.top, app.editor.cursor().get()), (0, 2));
    assert!(app.hex_caret_on_low_digit());
    assert!(frame.lines().nth(1).unwrap().contains("00000000: 83C001"));
    // Keep the last instruction visible as we select its last byte.
    app.top = 3;
    app.dispatch(Command::Goto(FileOffset::new(71)));
    screen(&mut app, 80, 25);
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Right);
    screen(&mut app, 80, 25);
    assert_eq!(app.editor.cursor().get(), 72);
    key(&mut app, KeyCode::Up);
    assert_eq!(app.editor.cursor().get(), 69);
    key(&mut app, KeyCode::Down);
    assert_eq!(app.editor.cursor().get(), 69);
    assert!(app.editor.is_editing());
    assert!(!app.editor.document().is_dirty());
    assert_eq!(bytes(&mut app), source);
}

#[test]
fn decode_edit_moves_by_real_instruction_boundaries_and_retains_the_digit() {
    let original = b"\x90\x83\x00\x01\x90\x83\xC0\x01\x93";
    let mut ui = ui(original);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "F");
    for code in [KeyCode::Home, KeyCode::End] {
        key(&mut ui, code);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        assert_eq!(ui.pending_nibble, Some(0xF));
    }
    key(&mut ui, KeyCode::Down);
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));
    assert!(ui.hex_caret_on_low_digit());
    assert_eq!(bytes(&mut ui), b"\xF0\x83\x00\x01\x90\x83\xC0\x01\x93");
    key(&mut ui, KeyCode::Up);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert!(ui.hex_caret_on_low_digit());
    key(&mut ui, KeyCode::F(3));
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert!(ui.hex_caret_on_low_digit());
    assert_eq!(bytes(&mut ui), original);

    ui.dispatch(Command::Goto(FileOffset::new(6)));
    key(&mut ui, KeyCode::Down);
    assert_eq!(ui.editor.cursor(), FileOffset::new(8));
    key(&mut ui, KeyCode::Up);
    assert_eq!(ui.editor.cursor(), FileOffset::new(5));
    key(&mut ui, KeyCode::Right);
    assert!(ui.hex_caret_on_low_digit());
    key(&mut ui, KeyCode::Tab);
    assert!(matches!(ui.dialog, Some(Dialog::Assembly(_))));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.cursor(), FileOffset::new(5));
    assert!(!ui.hex_caret_on_low_digit());
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn decode_edit_steps_over_a_rejected_lock_opcode_as_one_row() {
    let original = b"\x90\x91\x92";
    let editor = Editor::new(Document::new(MemorySource::new(original.to_vec())), false)
        .with_hiew_x86_decode();
    let mut ui = Ui::new(editor, "fixture.bin".into());
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "F");
    key(&mut ui, KeyCode::Down);
    let frame = screen(&mut ui, 80, 25);
    assert!(frame.contains("00000000: F091"));
    assert!(frame.contains("#UD(lock)"));
    assert!(frame.contains("00000002: 92"));
    assert_eq!(ui.editor.cursor(), FileOffset::new(2));
    assert!(ui.hex_caret_on_low_digit());
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
    assert_eq!(bytes(&mut ui), b"\xF0\x91\x92");
}

#[test]
fn code_edit_refreshes_branch_bytes_and_undo_without_assembly() {
    let mut ui = code_at_entry();
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Right);
    type_text(&mut ui, "02");
    ui.dispatch(Command::Goto(FileOffset::new(0x200)));
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("EDITMODE"));
    assert!(ui.editor.document().is_dirty());
    assert!(output.contains("EB02"));
    assert!(output.contains("2Asm"));
    assert_eq!(
        ui.editor.code_rows(1).unwrap()[0]
            .instruction
            .direct_branch
            .unwrap()
            .address
            .get(),
        0x1_4000_1004
    );
    control(&mut ui, KeyCode::Char('z'));
    assert!(screen(&mut ui, 80, 25).contains("EB04"));
    assert_eq!(
        ui.editor.code_rows(1).unwrap()[0]
            .instruction
            .direct_branch
            .unwrap()
            .address
            .get(),
        0x1_4000_1006
    );
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), pe_fixture());
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn code_edit_keeps_raw_bytes_visible_when_header_changes_break_detection() {
    let mut ui = code_at_entry();
    ui.dispatch(Command::Goto(FileOffset::new(0x80)));
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "00");
    ui.dispatch(Command::Goto(FileOffset::new(0x80)));
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("EDITMODE"));
    assert!(ui.editor.document().is_dirty());
    assert!(output.contains("Code unavailable; raw bytes:"));
    assert!(output.contains("0000000000000080  00"));
    assert!(ui.editor.is_editing());
    control(&mut ui, KeyCode::Char('z'));
    let output = screen(&mut ui, 80, 25);
    assert!(output.lines().next().unwrap().contains("a64 PE+"));
    assert!(!output.contains("Code unavailable; raw bytes:"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), pe_fixture());
}

#[test]
fn raw_base_endian_and_malformed_headers_remain_explicit() {
    let mut malformed = vec![0; 64];
    malformed[..2].copy_from_slice(b"MZ");
    let mut ui = ui(&malformed);
    key(&mut ui, KeyCode::F(8));
    // HIEW's MZ window over the stored words, with the parser's message
    // (HDR-05).
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("Pages in file                       0000"));
    assert!(output.contains("DOS page count must be nonzero"));
    key(&mut ui, KeyCode::Esc);
    control(&mut ui, KeyCode::Char('a'));
    key(&mut ui, KeyCode::Char('v'));
    type_text(&mut ui, "100000000");
    key(&mut ui, KeyCode::Enter);
    control(&mut ui, KeyCode::Char('a'));
    key(&mut ui, KeyCode::Char('6'));
    key(&mut ui, KeyCode::Char('b'));
    key(&mut ui, KeyCode::Enter);
    let output = screen(&mut ui, 80, 25);
    assert!(output.lines().next().unwrap().contains("A64"));
    assert!(output.contains("unsupported"));
    control(&mut ui, KeyCode::Char('a'));
    let picker = screen(&mut ui, 100, 25);
    for row in [
        "Endian                 big",
        "Raw                     on",
        "Raw base         100000000",
    ] {
        assert!(picker.contains(row), "{row}: {picker}");
    }
    assert_eq!(ui.editor.decode_mode_override(), Some(DecodeMode::Aarch64));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, ".100000004");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 4);
    assert_eq!(bytes(&mut ui), malformed);
    for invalid in ["", "+1", "-1", "10000000000000000", "١"] {
        assert!(analysis::parse_base(invalid).is_err(), "accepted {invalid}");
    }
    assert_eq!(
        analysis::parse_base("18446744073709551615t").unwrap(),
        u64::MAX
    );
    assert_eq!(analysis::parse_base(".10").unwrap(), 0x10);
}

pub(super) fn mapped_universal_macho() -> Vec<u8> {
    let mut bytes = vec![0; 768];
    bytes[..4].copy_from_slice(&0xcafe_babe_u32.to_be_bytes());
    bytes[4..8].copy_from_slice(&2_u32.to_be_bytes());
    for (index, cpu) in [0x0100_0007_u32, 0x0100_000c].into_iter().enumerate() {
        let table = 8 + index * 20;
        let offset = (index + 1) * 256;
        bytes[table..table + 4].copy_from_slice(&cpu.to_be_bytes());
        bytes[table + 8..table + 12].copy_from_slice(&(offset as u32).to_be_bytes());
        bytes[table + 12..table + 16].copy_from_slice(&256_u32.to_be_bytes());
        bytes[table + 16..table + 20].copy_from_slice(&8_u32.to_be_bytes());
        let slice = &mut bytes[offset..offset + 256];
        slice[..4].copy_from_slice(&0xfeed_facf_u32.to_le_bytes());
        slice[4..8].copy_from_slice(&cpu.to_le_bytes());
        slice[12..16].copy_from_slice(&2_u32.to_le_bytes());
        slice[16..20].copy_from_slice(&1_u32.to_le_bytes());
        slice[20..24].copy_from_slice(&72_u32.to_le_bytes());
        slice[32..36].copy_from_slice(&0x19_u32.to_le_bytes());
        slice[36..40].copy_from_slice(&72_u32.to_le_bytes());
        slice[40..46].copy_from_slice(b"__TEXT");
        let address = ((index + 1) as u64) << 32;
        slice[56..64].copy_from_slice(&address.to_le_bytes());
        slice[64..72].copy_from_slice(&256_u64.to_le_bytes());
        slice[80..88].copy_from_slice(&256_u64.to_le_bytes());
        slice[92..96].copy_from_slice(&5_u32.to_le_bytes());
    }
    bytes
}

#[test]
fn universal_slice_picker_updates_the_actual_image_and_file_cursor() {
    let mut ui = ui(&mapped_universal_macho());
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('s'));
    assert!(screen(&mut ui, 80, 25).contains("Offset    Size   Align  Cputype"));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    // The header window now shows the selected AArch64 member.
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("CPU:                 ARM64"), "{output}");
    assert!(!output.contains("X86_64"), "{output}");
    assert_eq!(ui.editor.cursor().get(), 512);
    assert_eq!(ui.editor.executable().unwrap().selected_slice, Some(1));
}

#[test]
fn code_at_minimum_size_keeps_profile_and_selected_opcode_visible() {
    let original = [0x81, 0xc0, 0x11, 0x22, 0x33, 0x44, 0xcc];
    let mut ui = ui(&original);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
    ui.dispatch(Command::SetRawBase(VirtualAddress::new(0x1_0000_0000)));
    ui.dispatch(Command::Move(5));

    let wide = screen(&mut ui, 100, 35);
    assert!(wide.contains("81C011223344"), "{wide}");
    let small = screen(&mut ui, 23, 5);
    let mut lines = small.lines();
    let title = lines.next().unwrap();
    assert!(title.contains("32 .00000001`00000005"), "{small}");
    assert!(
        lines.next().unwrap().contains("…00000000: 44 add"),
        "{small}"
    );
    assert_eq!(ui.editor.cursor(), FileOffset::new(5));
    assert_eq!(screen(&mut ui, 100, 35), wide);

    key(&mut ui, KeyCode::F(3));
    let backend = TestBackend::new(23, 5);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap().x, 12);
    assert_eq!(terminal.get_cursor_position().unwrap().y, 1);
    key(&mut ui, KeyCode::Char('5'));
    assert!(screen(&mut ui, 23, 5).contains("54 add"));
    key(&mut ui, KeyCode::Right);
    assert!(ui.editor.document().is_dirty());
    assert_eq!(bytes(&mut ui)[5], 0x54);
    assert!(screen(&mut ui, 23, 5).lines().next().unwrap().contains('*'));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn code_viewport_and_small_windows_keep_reads_and_allocations_bounded() {
    let largest = Rc::new(Cell::new(0));
    let source = LargeSource {
        len: u64::MAX,
        largest_read: Rc::clone(&largest),
    };
    let mut ui = Ui::new(
        Editor::new(Document::new(source), false),
        "large raw image".into(),
    );
    ui.dispatch(Command::SetDecodeMode(Some(
        hiewbie_core::instructions::DecodeMode::X86_64,
    )));
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::Goto(FileOffset::new(0x1_0000_0010)));
    for (width, height) in [(0, 0), (1, 1), (22, 4), (23, 5), (80, 25), (300, 300)] {
        screen(&mut ui, width, height);
    }
    assert!(largest.get() <= 15);
    assert!(ui.visible_rows <= hiewbie_core::MAX_CODE_ROWS);
    assert!(screen(&mut ui, 80, 25).contains("00000001`00000010"));
}

#[test]
fn search_cells_show_both_representations_direction_and_context() {
    let mut ui = ui(b"ABC abc AbC");
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "41 62 43");
    key(&mut ui, KeyCode::Tab);
    key(&mut ui, KeyCode::F(2));
    let cells = screen(&mut ui, 80, 25);
    let panel = cells
        .lines()
        .skip(10)
        .take(5)
        .map(|line| line.chars().skip(4).take(71).collect::<String>())
        .collect::<Vec<_>>();
    let title = "══[Backward•File •noCase•UTF8]";
    let text_field = format!("  Text: AbC{}", "░".repeat(17));
    let hex_field = format!("   Hex: 41 62 43 {}", "░".repeat(51));
    assert_eq!(
        panel,
        [
            format!("╔{title}{}╗", "═".repeat(69 - title.chars().count())),
            format!("║{text_field:<69}║"),
            format!("║{:69}║", ""),
            format!("║{hex_field:<69}║"),
            format!("╚{}╝", "═".repeat(69)),
        ]
    );
    assert_eq!(
        cells.lines().last(),
        Some(" 1Help   2Direct 3Case   4Area   5GoLast 6Utf16  7Asm    8GoStop 9Bytes 10Files")
    );
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("Text uses the active encoding"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), cells);
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
}

#[test]
fn search_help_runs_available_commands_without_consuming_the_draft() {
    let mut shortcut = ui(b"ABCD");
    let mut ui = ui(b"ABCD");
    for editor in [&mut ui, &mut shortcut] {
        key(editor, KeyCode::F(7));
        type_text(editor, "41 42");
        key(editor, KeyCode::Left);
    }
    key(&mut shortcut, KeyCode::F(4));

    key(&mut ui, KeyCode::F(1));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Char(' '));
    assert!(ui.has_input_caret());
    assert_eq!(screen(&mut ui, 80, 25), screen(&mut shortcut, 80, 25));
    assert_eq!(ui.editor.cursor().get(), 0);
    assert_eq!(bytes(&mut ui), b"ABCD");
}

#[test]
fn function_bar_distributes_complete_slots_on_wide_terminals() {
    let labels = [
        "Help", "Wrap", "Edit", "Mode", "Goto", "", "Search", "Table", "Files", "Quit", "Hem", "",
    ];
    for (width, slots) in [(80, 10), (81, 10), (95, 11), (96, 12), (127, 12), (160, 12)] {
        let mut terminal = Terminal::new(TestBackend::new(width, 1)).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                super::render::render_full_function_bar(frame, area, &labels, &[]);
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let mut x = 0;
        for slot in 1..=slots {
            let number = format!("{slot:>2}");
            let actual = format!("{}{}", buffer[(x, 0)].symbol(), buffer[(x + 1, 0)].symbol());
            assert_eq!(actual, number, "{width} columns");
            x += width / slots + u16::from(slot <= width % slots);
            assert_eq!(buffer[(x - 1, 0)].bg, Color::Cyan);
            assert_ne!(buffer[(x - 1, 0)].symbol(), "▒");
        }
        assert_eq!(x, width);
    }
}

#[test]
fn wide_document_bar_clicks_match_the_rendered_slot_and_respect_dialog_focus() {
    use ratatui::crossterm::event::{
        MouseButton::Left,
        MouseEventKind::{Down, Up},
    };

    let mut ui = ui(b"ABCD");
    for mode in [ViewMode::Text, ViewMode::Hex, ViewMode::Code] {
        ui.dispatch(Command::SetMode(mode));
        let footer = 24;
        assert!(
            !screen(&mut ui, 81, 25)
                .lines()
                .last()
                .unwrap()
                .contains(HEM_BAR_LABEL)
        );
        assert!(ui.dialog.is_none());

        for (width, hem_start, hem_last) in [(88, 80_u16, 87), (96, 80, 87), (127, 107, 116)] {
            let view = screen(&mut ui, width, 25);
            assert!(
                view.lines().last().unwrap()[usize::from(hem_start)..].starts_with(HEM_BAR_LABEL)
            );
            assert_eq!(
                pointer(&mut ui, Down(Left), hem_last, footer),
                Some(UiAction::Continue)
            );
            screen(&mut ui, width, 25);
            assert_eq!(
                pointer(&mut ui, Up(Left), hem_last, footer),
                Some(UiAction::Continue)
            );
            assert!(matches!(ui.dialog, Some(Dialog::Extensions(_))));
            key(&mut ui, KeyCode::Esc);
        }

        if mode == ViewMode::Text {
            let view = screen(&mut ui, 127, 25);
            assert_eq!(&view.lines().last().unwrap()[22..33], " 3         ");
            assert!(pointer(&mut ui, Down(Left), 32, footer).is_none());
        }
        key(&mut ui, KeyCode::F(7));
        screen(&mut ui, 127, 25);
        assert!(pointer(&mut ui, Down(Left), 107, footer).is_none());
        assert!(matches!(ui.dialog, Some(Dialog::Search(_))));
        key(&mut ui, KeyCode::Esc);

        screen(&mut ui, 80, 25);
        control(&mut ui, KeyCode::Char('n'));
        assert!(matches!(ui.dialog, Some(Dialog::Extensions(_))));
        key(&mut ui, KeyCode::Esc);
    }
    assert_eq!(bytes(&mut ui), b"ABCD");
}

#[test]
fn modal_function_bar_agrees_with_search_capabilities_and_nested_history() {
    use ratatui::style::Color;

    let mut ui = ui(b"-A-A");
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    let slot_color = |terminal: &Terminal<TestBackend>, slot: usize| {
        let label = (slot - 1) * 8 + 2;
        terminal.backend().buffer().content[24 * 80 + label].fg
    };
    key(&mut ui, KeyCode::F(7));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(slot_color(&terminal, 4), Color::Black);
    // HIEW 8.63 draws the inactive GoLast caption gray on cyan.
    assert_eq!(slot_color(&terminal, 5), Color::Gray);
    let before = terminal.backend().buffer().clone();
    key(&mut ui, KeyCode::F(5));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.backend().buffer(), &before);

    type_text(&mut ui, "41");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    control(&mut ui, KeyCode::Char('k'));
    control(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::F(7));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(slot_color(&terminal, 4), Color::Black);
    assert_eq!(slot_color(&terminal, 5), Color::Black);
    type_text(&mut ui, "42");
    key(&mut ui, KeyCode::PageDown);
    let overlay = screen(&mut ui, 80, 25);
    assert!(overlay.contains("History"));
    assert!(!overlay.lines().last().unwrap().contains("Direct"));
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::Esc);
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search))
        if search.input() == "42 " && search.caret() == 3));
    let restored = screen(&mut ui, 80, 25);
    assert!(restored.contains("[Forward"));
    assert!(restored.lines().last().unwrap().contains("2Direct"));
    key(&mut ui, KeyCode::F(4));
    assert!(screen(&mut ui, 80, 25).contains("•Block"));
    key(&mut ui, KeyCode::F(5));
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert_eq!(bytes(&mut ui), b"-A-A");
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn block_output_picker_preserves_the_draft_and_requires_explicit_export() {
    let mut ui = ui(b"ABCD");
    control(&mut ui, KeyCode::Char('k'));
    key(&mut ui, KeyCode::F(2));
    type_text(&mut ui, "draft.bin");
    key(&mut ui, KeyCode::Left);
    let before = screen(&mut ui, 80, 25);
    assert!(before.lines().last().unwrap().contains("9Files"));
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let caret = terminal.get_cursor_position().unwrap();

    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::BrowseBlockOutput);
    assert!(!ui.has_input_caret());
    let Some(Dialog::BlockWrite(prompt)) = &mut ui.dialog else {
        panic!("the picker must retain the export form");
    };
    prompt.finish_output_choice(None);
    assert_eq!(screen(&mut ui, 80, 25), before);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap(), caret);

    control(&mut ui, KeyCode::Char('g'));
    assert!(screen(&mut ui, 80, 25).contains("Choose an output file"));
    // F8 Xor is the first command.
    key(&mut ui, KeyCode::Down);
    assert_eq!(
        key(&mut ui, KeyCode::Char(' ')),
        UiAction::BrowseBlockOutput
    );
    let selected = Path::new("path with spaces").join("out.bin");
    let Some(Dialog::BlockWrite(prompt)) = &mut ui.dialog else {
        panic!("the Help command must retain the same export form");
    };
    prompt.finish_output_choice(Some(&selected));
    assert_eq!(prompt.output_draft(), selected);
    assert!(ui.has_input_caret());
    assert_eq!(bytes(&mut ui), b"ABCD");
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    let UiAction::ExportBlock(request) = key(&mut ui, KeyCode::Enter) else {
        panic!("the form must only export after confirming its format");
    };
    assert_eq!(request.path, selected);
    assert_eq!(request.range.offset, FileOffset::new(0));
    assert_eq!(request.range.len, 4);
    assert!(!request.replace_existing);
}

#[test]
fn search_keeps_exact_hex_separate_and_rejects_unconvertible_input() {
    let mut ui = ui(b"ABC abc AbC\xff");
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "FF");
    key(&mut ui, KeyCode::Tab);
    assert!(screen(&mut ui, 80, 25).contains("Hex query is not valid UTF-8"));
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(11));

    control(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "61 62 63");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));
    control(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(5));
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));
}

#[test]
fn shared_oem_search_maps_preserve_the_native_character_field_for_every_byte() {
    use super::text_encoding::TextByteEncoding;
    use hiewbie_core::codepage::{cp437, cp437_case_map, cp866, cp866_case_map};

    for (encoding, decode, map) in [
        (
            TextByteEncoding::Cp437,
            cp437 as fn(u8) -> char,
            cp437_case_map(),
        ),
        (TextByteEncoding::Cp866, cp866, cp866_case_map()),
    ] {
        for byte in 0..=u8::MAX {
            let mut lower = decode(byte).to_lowercase();
            let expected = match (lower.next(), lower.next()) {
                (Some(single), None) => encoding
                    .encode(single)
                    .map_or(byte, |encoded| encoded.bytes()[0]),
                _ => byte,
            };
            let actual = map[usize::from(byte)];
            assert_eq!(actual, expected, "{encoding:?} byte {byte:02X}");
            assert_eq!(map[usize::from(actual)], actual);
        }
    }
}

#[test]
fn text_search_uses_the_selected_dos_encoding_and_retains_its_case_policy() {
    let cases = [
        (false, b"!\x8f\x86\x8f".as_slice(), 'å', 'Ж', "86"),
        (true, b"!\x86\xa6\x86".as_slice(), 'ж', 'é', "A6"),
    ];
    for (cyrillic, fixture, lowercase, invalid, encoded) in cases {
        let mut ui = ui(fixture);
        ui.dispatch(Command::SetMode(ViewMode::Text));
        if cyrillic {
            control(&mut ui, KeyCode::F(8));
            for code in [KeyCode::Home, KeyCode::Down, KeyCode::Enter] {
                key(&mut ui, code);
            }
        }
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::Char(lowercase));
        key(&mut ui, KeyCode::Char(invalid));
        let fields = screen(&mut ui, 80, 25);
        assert!(fields.contains(&format!("Hex: {encoded} ")));
        assert!(fields.contains("Character is unavailable in the selected Text encoding"));
        key(&mut ui, KeyCode::Tab);
        key(&mut ui, KeyCode::Tab);
        key(&mut ui, KeyCode::Enter);
        ui.advance_search();
        assert_eq!(ui.editor.cursor(), FileOffset::new(1));

        control(&mut ui, KeyCode::Home);
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::PageDown);
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::F(3));
        assert!(screen(&mut ui, 80, 25).contains("•Case  •"));
        key(&mut ui, KeyCode::Enter);
        ui.advance_search();
        assert_eq!(ui.editor.cursor(), FileOffset::new(2));
        assert!(!ui.editor.document().is_dirty());
        assert_eq!(bytes(&mut ui), fixture);
    }
}

#[test]
fn a_single_search_high_nibble_previews_and_accepts_a_zero_low_nibble() {
    let source = [0x41, 0x04, 0x42, 0x40, 0x40];
    let mut ui = ui(&source);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::Char('4'));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let frame = terminal.backend().buffer();
    assert_eq!(
        (frame[(13, 13)].symbol(), frame[(14, 13)].symbol()),
        ("4", "0")
    );
    terminal.backend_mut().assert_cursor_position((14, 13));
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(3)));
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    key(&mut ui, KeyCode::F(7));
    assert!(
        matches!(&ui.dialog, Some(Dialog::Search(search)) if search.input().trim_end() == "40")
    );
    key(&mut ui, KeyCode::Esc);
    ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
    ui.advance_search();
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(4)));
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn search_prefills_the_last_completed_pattern_without_changing_repeat() {
    let source = b"A--A--B";
    let mut ui = ui(source);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "41");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));

    key(&mut ui, KeyCode::F(7));
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search))
        if search.input() == "41 " && search.caret() == 3));
    ui.paste("invalid hex");
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search)) if search.input() == "41 "));
    type_text(&mut ui, "42");
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search)) if search.input() == "42 "));
    key(&mut ui, KeyCode::Esc);
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));

    key(&mut ui, KeyCode::F(7));
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search)) if search.input() == "41 "));
    type_text(&mut ui, "43");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert!(matches!(ui.dialog, Some(Dialog::SearchMiss(_))));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(7));
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search)) if search.input() == "43 "));
    key(&mut ui, KeyCode::PageUp);
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search)) if search.input().is_empty()));
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn search_prefills_the_last_field_and_live_block_in_the_current_direction() {
    let source = b"A--a--B";
    let mut ui = ui(source);
    control(&mut ui, KeyCode::Char('k'));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(4));
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::Tab);
    type_text(&mut ui, "a");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();

    ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::ALT));
    key(&mut ui, KeyCode::F(7));
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search))
        if search.field == SearchField::Text
            && search.input() == "a"
            && search.direction == SearchDirection::Forward
            && search.block_area));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Char('*'));
    key(&mut ui, KeyCode::F(7));
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search))
        if search.input().is_empty() && !search.block_area));
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn search_hex_field_moves_typed_text_to_the_text_field_like_hiew() {
    // Registered HIEW 8.63 (FK-43, #920): the Hex field shows typed hex digits
    // in uppercase and ignores other characters. The third character that is
    // not a hex digit, a space included, moves everything typed since the
    // field was empty to the Text field, which then reads noCase.
    fn fields(app: &mut Ui<MemorySource>) -> (String, String, String, (u16, u16)) {
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        let rows: Vec<String> = terminal
            .backend()
            .buffer()
            .content
            .chunks(80)
            .map(|cells| cells.iter().map(|cell| cell.symbol()).collect())
            .collect();
        let field = |row: &str, width: usize| {
            let cells: String = row.chars().skip(13).take(width).collect();
            cells.trim_end_matches('░').to_owned()
        };
        let caret = terminal.get_cursor_position().unwrap();
        (
            rows[10].clone(),
            field(&rows[11], 20),
            field(&rows[13], 60).trim_end().to_owned(),
            (caret.x, caret.y),
        )
    }
    let fixture = b"Line 00 abcdefgh\r\nLine 05 ijklmnop\r\n12 34 56 78\r\n";
    // (typed, Text field, Hex field, caret) as measured at 80x25.
    let cases: [(&str, &str, &str, (u16, u16)); 9] = [
        ("abcAF", "", "AB CA F0", (20, 13)),
        ("gh", "", "", (13, 13)),
        ("ghi", "ghi", "67 68 69", (16, 11)),
        ("1ghi", "1ghi", "31 67 68 69", (17, 11)),
        ("41 4zq", "41 4zq", "34 31 20 34 7A 71", (19, 11)),
        ("4zq", "", "40", (14, 13)),
        ("ab cd x", "ab cd x", "61 62 20 63 64 20 78", (20, 11)),
        (
            "12 34 56 ",
            "12 34 56 ",
            "31 32 20 33 34 20 35 36 20",
            (22, 11),
        ),
        ("ine ", "ine ", "69 6E 65 20", (17, 11)),
    ];
    for (typed, ascii, hex, caret) in cases {
        let mut app = ui(fixture);
        key(&mut app, KeyCode::F(7));
        type_text(&mut app, typed);
        let (title, text, bytes_field, at) = fields(&mut app);
        assert_eq!((bytes_field.as_str(), at), (hex, caret), "{typed}");
        // Before the move the Text field previews the Hex bytes.
        if !ascii.is_empty() {
            assert_eq!(text, ascii, "{typed}");
        }
        let case = if ascii.is_empty() { "Case  " } else { "noCase" };
        assert!(title.contains(case), "{typed}: {title}");
        assert!(
            app.dialog
                .as_ref()
                .is_some_and(|dialog| matches!(dialog, Dialog::Search(_)))
        );
        key(&mut app, KeyCode::Esc);
        assert_eq!(bytes(&mut app), fixture);
    }

    // Backspace before the move forgets an ignored character; after it, the
    // caret stays in the Text field.
    let mut app = ui(fixture);
    key(&mut app, KeyCode::F(7));
    type_text(&mut app, "gh");
    key(&mut app, KeyCode::Backspace);
    type_text(&mut app, "i");
    assert_eq!(fields(&mut app).1, "");
    type_text(&mut app, " ");
    assert_eq!(fields(&mut app).1, "gi ");
    for _ in 0..4 {
        key(&mut app, KeyCode::Backspace);
    }
    type_text(&mut app, "1");
    let (_, text, hex, caret) = fields(&mut app);
    assert_eq!((text.as_str(), hex.as_str(), caret), ("1", "31", (14, 11)));
    key(&mut app, KeyCode::Esc);

    // The moved text is searched as text.
    let mut app = ui(fixture);
    key(&mut app, KeyCode::F(7));
    type_text(&mut app, "ine 05");
    key(&mut app, KeyCode::Enter);
    app.advance_search();
    assert!(app.dialog.is_none(), "{}", screen(&mut app, 80, 25));
    assert_eq!(app.editor.cursor(), FileOffset::new(19));
    assert_eq!(bytes(&mut app), fixture);
    assert!(!app.editor.document().is_dirty());
}

#[test]
fn search_ascii_preview_shows_hex_bytes_as_hex_view_glyphs() {
    // Registered HIEW 8.63 (FK-51, #920): with the caret in the Hex field the
    // Text field shows every byte as its console glyph, 10h as `►` and ABh
    // as `½`, in the style of a printable preview.
    let fixture = b"Line 00 abcdefgh\r\nLine 05 ijklmnop\r\n";
    for (width, height) in [(80, 25), (100, 35)] {
        let preview = |typed: &str| {
            let mut app = ui(fixture);
            key(&mut app, KeyCode::F(7));
            type_text(&mut app, typed);
            let cells = screen_cells(&mut app, width, height);
            let row = (0..height)
                .find(|&y| {
                    (0..width)
                        .map(|x| cells[(x, y)].symbol())
                        .collect::<String>()
                        .contains("  Text: ")
                })
                .expect("Text field");
            let label = (0..width)
                .find(|&x| {
                    (x..width.min(x + 8))
                        .map(|x| cells[(x, row)].symbol())
                        .collect::<String>()
                        == "  Text: "
                })
                .expect("label");
            let start = label + 8;
            let shown: Vec<(String, ratatui::style::Style)> = (start..start + 3)
                .map(|x| (cells[(x, row)].symbol().to_owned(), cells[(x, row)].style()))
                .collect();
            key(&mut app, KeyCode::Esc);
            assert_eq!(bytes(&mut app), fixture);
            shown
        };
        let printable = preview("41");
        assert_eq!(printable[0].0, "A");
        let control = preview("10");
        assert_eq!(
            control[0],
            ("►".to_owned(), printable[0].1),
            "{width}x{height}"
        );
        let both = preview("10 AB");
        assert_eq!(
            (both[0].0.as_str(), both[1].0.as_str()),
            ("►", "½"),
            "{width}x{height}"
        );
        assert_eq!((both[0].1, both[1].1), (printable[0].1, printable[0].1));
        assert_eq!(both[2].0, "░", "{width}x{height}");
    }
}

#[test]
fn search_hex_backspace_deletes_one_digit() {
    // FK-50, approved by the owner on 2026-12-18: Backspace in the Search Hex
    // field deletes the digit before the caret. HIEW 8.63 deletes a whole
    // byte instead.
    let fixture = b"Line 00 abcdefgh\r\n";
    for (typed, field, column) in [("123", "12", 16), ("12", "10", 14), ("1", "", 13)] {
        let mut app = ui(fixture);
        key(&mut app, KeyCode::F(7));
        type_text(&mut app, typed);
        key(&mut app, KeyCode::Backspace);
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        let row: String = (13..73)
            .map(|x| terminal.backend().buffer()[(x, 13)].symbol().to_owned())
            .collect();
        let caret = terminal.get_cursor_position().unwrap();
        assert_eq!(
            (row.trim_end_matches('░').trim_end(), caret.x, caret.y),
            (field, column, 13),
            "{typed}"
        );
        key(&mut app, KeyCode::Esc);
        assert_eq!(bytes(&mut app), fixture);
    }
}

#[test]
fn search_history_window_uses_the_hiew_frame_with_or_without_patterns() {
    // Registered HIEW 8.63 (FK-44, #920): Page Down in Search opens History
    // as a 64-cell frame centered on the screen, 11,8 64x3 with one pattern
    // and 12,8 64x2 with none at 80x25 (16,18 and 17,18 at 100x35). Rows
    // list every pattern, newest first, in the representation of the field
    // that opened the list; the caret is hidden and the footer is blank.
    let fixture = b"Line 00 abcdefgh\r\nLine 05 ijklmnop\r\n";
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        let left = usize::from((width - 64) / 2);
        let mut app = ui(fixture);
        key(&mut app, KeyCode::F(7));
        key(&mut app, KeyCode::PageDown);
        assert!(!app.has_input_caret());
        let empty = screen(&mut app, width, height);
        let rows: Vec<&str> = empty.lines().collect();
        let top = usize::from((height - 2).div_ceil(2));
        let cell = |rows: &[&str], x: usize, y: usize| rows[y].chars().nth(x).unwrap();
        assert_eq!(
            (
                cell(&rows, left, top),
                cell(&rows, left + 63, top),
                cell(&rows, left, top + 1)
            ),
            ('╔', '╗', '╚'),
            "{empty}"
        );
        assert!(rows[top].contains(" History "), "{empty}");
        assert!(
            !rows[usize::from(height) - 1]
                .chars()
                .any(char::is_alphabetic),
            "{empty}"
        );
        key(&mut app, KeyCode::Enter);
        assert!(app.has_input_caret());
        assert!(matches!(app.dialog, Some(Dialog::Search(ref dialog)) if dialog.history.is_none()));

        // A Hex query, then a text query; F7 reopens in the field that
        // submitted the last query, and after Tab the first character typed
        // still replaces the recalled query, as in HIEW.
        type_text(&mut app, "4C 69");
        key(&mut app, KeyCode::Enter);
        app.advance_search();
        key(&mut app, KeyCode::F(7));
        key(&mut app, KeyCode::Tab);
        type_text(&mut app, "ijk");
        key(&mut app, KeyCode::Enter);
        app.advance_search();
        key(&mut app, KeyCode::F(7));
        key(&mut app, KeyCode::Tab);
        key(&mut app, KeyCode::PageDown);
        let hex = screen(&mut app, width, height);
        assert!(hex.contains("║ 69 6A 6B "), "{hex}");
        assert!(hex.contains("║ 4C 69 "), "{hex}");
        key(&mut app, KeyCode::Esc);
        key(&mut app, KeyCode::Tab);
        key(&mut app, KeyCode::PageDown);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        let buffer = terminal.backend().buffer();
        let top = (height - 4).div_ceil(2);
        let left = (width - 64) / 2;
        let text = |y: u16| -> String {
            (left + 2..left + 62)
                .map(|x| buffer[(x, y)].symbol().to_owned())
                .collect()
        };
        assert_eq!(buffer[(left, top)].symbol(), "╔");
        assert_eq!(buffer[(left, top + 3)].symbol(), "╚");
        assert_eq!(text(top + 1).trim_end(), "ijk");
        assert_eq!(text(top + 2).trim_end(), "Li");
        let selected = &buffer[(left + 2, top + 1)];
        assert_eq!((selected.fg, selected.bg), (Color::White, Color::Black));
        let other = &buffer[(left + 2, top + 2)];
        assert_eq!((other.fg, other.bg), (Color::Blue, Color::Cyan));
        assert_eq!(buffer[(left + 1, top + 1)].bg, Color::Cyan);
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Enter);
        assert!(screen(&mut app, width, height).contains("Hex: 4C 69"));
        key(&mut app, KeyCode::Esc);
        assert_eq!(bytes(&mut app), fixture);
        assert!(!app.editor.document().is_dirty());
    }
}

#[test]
fn search_history_keeps_the_newest_32_patterns_like_hiew() {
    // Registered HIEW 8.63 (#920, FK-55): after 93 accepted queries of five
    // and six characters, and again after 39 of twenty, Search history listed
    // the newest 32, newest first. Each query here finds the next byte value.
    let fixture: Vec<u8> = (0..=255).collect();
    let mut app = ui(&fixture);
    for value in 0x11..=0x38u8 {
        key(&mut app, KeyCode::F(7));
        type_text(&mut app, &format!("{value:02X}"));
        key(&mut app, KeyCode::Enter);
        app.advance_search();
        assert_eq!(app.editor.cursor(), FileOffset::new(u64::from(value)));
    }
    // Pattern N of the list, newest first.
    let pattern = |index: u8| format!("║ {:02X} ", 0x38 - index);
    let open = |app: &mut Ui<MemorySource>| {
        key(app, KeyCode::F(7));
        key(app, KeyCode::PageDown);
    };
    // FK-55: up to the screen height minus 8 rows, in a frame from row 3.
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        open(&mut app);
        let frame = screen(&mut app, width, height);
        let rows: Vec<&str> = frame.lines().collect();
        let visible = usize::from(height) - 8;
        assert!(rows[3].contains(" History "), "{frame}");
        assert!(rows[4].contains(&pattern(0)), "{frame}");
        assert!(
            rows[3 + visible].contains(&pattern(visible as u8 - 1)),
            "{frame}"
        );
        assert!(rows[4 + visible].contains('╚'), "{frame}");
        key(&mut app, KeyCode::End);
        let frame = screen(&mut app, width, height);
        assert!(frame.contains(&pattern(31)), "{frame}");
        assert!(!frame.contains("║ 18 "), "{frame}");
        key(&mut app, KeyCode::Esc);
        key(&mut app, KeyCode::Esc);
    }
    // The selected pattern, recalled into the Hex field.
    let pick = |app: &mut Ui<MemorySource>| {
        key(app, KeyCode::Enter);
        let frame = screen(app, 80, 25);
        key(app, KeyCode::Esc);
        frame
    };
    // Page Down shows the next page and selects its last row; Page Up the
    // previous page and its first row. At 80x25 each reaches an end.
    open(&mut app);
    screen(&mut app, 80, 25);
    for _ in 0..5 {
        key(&mut app, KeyCode::Down);
    }
    key(&mut app, KeyCode::PageDown);
    let frame = screen(&mut app, 80, 25);
    assert!(
        frame.lines().nth(4).unwrap().contains(&pattern(15)),
        "{frame}"
    );
    assert!(pick(&mut app).contains("Hex: 19"));
    open(&mut app);
    screen(&mut app, 80, 25);
    key(&mut app, KeyCode::End);
    screen(&mut app, 80, 25);
    for _ in 0..10 {
        key(&mut app, KeyCode::Up);
    }
    // Moving up inside the page keeps it.
    let frame = screen(&mut app, 80, 25);
    assert!(
        frame.lines().nth(4).unwrap().contains(&pattern(15)),
        "{frame}"
    );
    key(&mut app, KeyCode::PageUp);
    let frame = screen(&mut app, 80, 25);
    assert!(
        frame.lines().nth(4).unwrap().contains(&pattern(0)),
        "{frame}"
    );
    assert!(pick(&mut app).contains("Hex: 38"));
    open(&mut app);
    screen(&mut app, 80, 25);
    for _ in 0..20 {
        key(&mut app, KeyCode::Down);
        screen(&mut app, 80, 25);
    }
    let frame = screen(&mut app, 80, 25);
    assert!(
        frame.lines().nth(4).unwrap().contains(&pattern(4)),
        "{frame}"
    );
    key(&mut app, KeyCode::PageUp);
    assert!(pick(&mut app).contains("Hex: 38"));
    assert_eq!(bytes(&mut app), fixture);
}

#[test]
fn search_history_only_remembers_accepted_queries() {
    let fixture = b"!A-X-A";
    let mut ui = ui(fixture);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "41");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));

    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "58");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(
        ui.editor.scan_search(64).unwrap(),
        Some(hiewbie_core::SearchProgress::Found(FileOffset::new(3)))
    );
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(1)));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::PageDown);
    let history = screen(&mut ui, 80, 25);
    assert!(history.contains("║ 41 "));
    assert!(!history.contains("║ 58 "));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);

    // Esc retains the interrupted request for repeat without adding a
    // provisional result to history or moving the cursor.
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(3)));
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "5A");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert!(matches!(ui.dialog, Some(Dialog::SearchMiss(_))));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::PageDown);
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Hex: 5A"));
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn repeat_after_cancel_uses_the_interrupted_mask_direction_and_area() {
    let cross_chunk = SEARCH_STEP_BYTES + 2;
    let outside = 2 * SEARCH_STEP_BYTES + 2;
    let mut source = vec![b'x'; 3 * SEARCH_STEP_BYTES];
    source[..3].copy_from_slice(b"AQA");
    source[cross_chunk..cross_chunk + 3].copy_from_slice(b"ABA");
    source[outside..outside + 3].copy_from_slice(b"AZA");
    let mut ui = ui(&source);
    let captured = FileRange {
        offset: FileOffset::new(0),
        len: (cross_chunk + 3) as u64,
    };
    ui.dispatch(Command::SelectFileBlock(captured));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(4));
    type_text(&mut ui, "41 ?? 41");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    let first = ui.editor.highlighted_search_match().unwrap();
    assert_eq!((first.offset.get(), first.len), (0, 3));

    let end = FileOffset::new(source.len() as u64 - 1);
    ui.dispatch(Command::Goto(end));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::F(4));
    type_text(&mut ui, "5A ?? 5A");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert!(ui.editor.is_searching());
    assert!(!ui.editor.search_uses_block());
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.cursor(), end);
    assert_eq!(ui.editor.highlighted_search_match(), Some(first));
    assert_eq!(ui.editor.search_direction(), SearchDirection::Backward);
    assert!(!ui.editor.search_uses_block());
    key(&mut ui, KeyCode::Esc);

    ui.dispatch(Command::SelectFileBlock(FileRange {
        offset: FileOffset::new(outside as u64),
        len: 3,
    }));
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert!(ui.editor.is_searching());
    for _ in 0..4 {
        if ui.editor.is_searching() {
            ui.advance_search();
        }
    }
    assert!(matches!(ui.dialog, Some(Dialog::SearchMiss(_))));
    assert_eq!(ui.editor.search_miss_boundary().unwrap().get(), 0);
    assert!(!ui.editor.search_uses_block());
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .next()
            .unwrap()
            .contains("00000000│")
    );
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.cursor().get(), outside as u64);
    assert_eq!(ui.editor.last_search_match(), Some(first));
    assert_eq!(ui.editor.document().generation(), 0);
    assert_unchanged(&mut ui, &source);
}

#[test]
fn invalid_utf8_conversion_keeps_the_exact_hex_query() {
    let source = b"A\xc3\xa9\xc3";
    let mut ui = ui(source);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "C3");
    key(&mut ui, KeyCode::Tab);
    assert!(screen(&mut ui, 80, 25).contains("Hex query is not valid UTF-8"));
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search))
        if search.field == SearchField::Hex && search.input().trim_end() == "C3"));
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(1)));
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(3)));
    assert_eq!(bytes(&mut ui), source);
}

fn text_at_first_xlt_hit(fixture: &[u8], fold_case: [bool; 2]) -> Ui<MemorySource> {
    let mut ui = ui(fixture);
    let mut xlt = b"HiewXlat\0\0\0\0\0\0\x05\x40".to_vec();
    for ((name, glyph), fold) in [(b"Map Q", b'Q'), (b"Map Z", b'Z')]
        .into_iter()
        .zip(fold_case)
    {
        let output = xlt.len() + 16;
        xlt.extend(name);
        xlt.resize(output, 0);
        for _ in 0..3 {
            xlt.extend(0..=u8::MAX);
        }
        xlt[output + 0x80] = glyph;
        xlt[output + 0x81] = glyph.to_ascii_lowercase();
        xlt[output + 256 + usize::from(glyph)] = 0x80;
        xlt[output + 256 + usize::from(glyph.to_ascii_lowercase())] = 0x81;
        if fold {
            xlt[output + 512 + 0x80..=output + 512 + 0x81].fill(0x90);
        }
    }
    let tables = hiewbie_core::translation::parse_xlt(&xlt).unwrap();
    assert_eq!(
        tables[0].search_case() == tables[1].search_case(),
        fold_case[0] == fold_case[1]
    );
    ui.text.encoding.set_tables(Ok(tables.into()));
    ui.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "Q");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    ui
}

#[test]
fn xlt_search_prefill_shows_stored_bytes_in_the_current_table() {
    let fixture = b"!\x80-\x80";
    let mut ui = text_at_first_xlt_hit(fixture, [false, false]);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(7));
    let prefilled = screen(&mut ui, 80, 25);
    assert!(prefilled.contains("Text: Z░") && prefilled.contains("Hex: 80 ░"));
    type_text(&mut ui, "X");
    key(&mut ui, KeyCode::PageDown);
    key(&mut ui, KeyCode::Enter);
    let rejected = screen(&mut ui, 80, 25);
    assert!(rejected.contains("Switch to the same translation table to recall this input"));
    assert!(rejected.contains("Text: X"));
    key(&mut ui, KeyCode::Esc);

    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(7));
    let as_is = screen(&mut ui, 80, 25);
    assert!(as_is.contains("Text: Ç░") && as_is.contains("Hex: 80 ░"));
    key(&mut ui, KeyCode::Esc);
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    assert_eq!(bytes(&mut ui), fixture);
}

#[test]
fn search_history_restores_direction_and_a_live_matching_block_scope() {
    let mut ui = ui(b"!AbcAbc|abc");
    ui.dispatch(Command::Goto(FileOffset::new(1)));
    key(&mut ui, KeyCode::Char('*'));
    ui.dispatch(Command::Goto(FileOffset::new(6)));
    key(&mut ui, KeyCode::Char('*'));

    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::F(4));
    type_text(&mut ui, "41 62 63");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));

    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::PageDown);
    assert!(screen(&mut ui, 80, 25).contains("║ 41 62 63 "));
    key(&mut ui, KeyCode::Enter);
    let recalled = screen(&mut ui, 80, 25);
    assert!(recalled.contains("[Backward•Block•Case"));
    assert!(recalled.contains("Hex: 41 62 63"));
    key(&mut ui, KeyCode::Esc);

    ui.dispatch(Command::ClearBlock);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "7c");
    key(&mut ui, KeyCode::PageDown);
    key(&mut ui, KeyCode::Enter);
    let rejected = screen(&mut ui, 80, 25);
    assert!(rejected.contains("Mark the same block to recall this scoped query"));
    assert!(rejected.contains("[Backward•File •Case"));
    assert!(rejected.contains("Hex: 7C"));
    key(&mut ui, KeyCode::Esc);

    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    assert_eq!(bytes(&mut ui), b"!AbcAbc|abc");
}

#[test]
fn text_utf16_search_round_trips_surrogates_and_preserves_alignment_on_repeat() {
    for endian in [Endian::Little, Endian::Big] {
        let mut fixture = utf16_fixture("\u{feff}", endian);
        fixture.push(0xff);
        fixture.extend(utf16_fixture("A🙂a🙂", endian));
        fixture.push(0xff);
        fixture.extend(utf16_fixture("a🙂", endian));

        let mut ui = ui(&fixture);
        ui.dispatch(Command::SetMode(ViewMode::Text));
        key(&mut ui, KeyCode::F(7));
        assert!(
            screen(&mut ui, 80, 25)
                .lines()
                .last()
                .unwrap()
                .contains("6Odd")
        );
        key(&mut ui, KeyCode::F(6));
        assert!(
            screen(&mut ui, 80, 25)
                .lines()
                .last()
                .unwrap()
                .contains("6Both")
        );
        type_text(&mut ui, "a🙂");
        let hex = match endian {
            Endian::Little => "61 00 3D D8 42 DE",
            Endian::Big => "00 61 D8 3D DE 42",
        };
        assert!(screen(&mut ui, 80, 25).contains(&format!("Hex: {hex}")));
        key(&mut ui, KeyCode::Tab);
        key(&mut ui, KeyCode::Tab);
        let fields = screen(&mut ui, 80, 25);
        assert!(fields.contains("Text: a🙂"));
        assert!(fields.contains("•noCase•Odd]"));
        key(&mut ui, KeyCode::Enter);
        ui.advance_search();
        assert_eq!(ui.editor.cursor(), FileOffset::new(3));

        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::PageDown);
        key(&mut ui, KeyCode::Enter);
        assert!(screen(&mut ui, 80, 25).contains("•noCase•Odd]"));
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::Tab);
        type_text(&mut ui, "D8");
        key(&mut ui, KeyCode::Tab);
        assert!(screen(&mut ui, 80, 25).contains("Hex query is not valid UTF-16"));
        control(&mut ui, KeyCode::Char('u'));
        type_text(&mut ui, "??");
        key(&mut ui, KeyCode::Tab);
        let fields = screen(&mut ui, 80, 25);
        assert!(fields.contains("Single-byte wildcards require the Hex field for UTF-16"));
        assert!(fields.contains("Hex: ??"));
        key(&mut ui, KeyCode::Esc);
        ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
        ui.advance_search();
        assert_eq!(ui.editor.cursor(), FileOffset::new(9));
        ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
        ui.advance_search();
        assert!(matches!(ui.dialog, Some(Dialog::SearchMiss(_))));
        assert_eq!(ui.editor.cursor(), FileOffset::new(9));
        assert_eq!(bytes(&mut ui), fixture);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn hex_and_decode_search_typed_text_as_utf16_at_any_offset() {
    for (presses, endian, label) in [(1, Endian::Little, "U16L"), (2, Endian::Big, "U16B")] {
        // The word at 10h starts at an even offset and the one at 41h at an odd one.
        let word = utf16_fixture("Hello", endian);
        let mut fixture = vec![0; 128];
        fixture[0x10..0x1A].copy_from_slice(&word);
        fixture[0x41..0x4B].copy_from_slice(&word);
        for mode in [ViewMode::Hex, ViewMode::Code] {
            let mut ui = ui(&fixture);
            ui.dispatch(Command::SetMode(mode));
            key(&mut ui, KeyCode::F(7));
            type_text(&mut ui, "hello");
            key(&mut ui, KeyCode::Enter);
            ui.advance_search();
            assert!(matches!(ui.dialog, Some(Dialog::SearchMiss(_))), "UTF-8");
            key(&mut ui, KeyCode::Esc);

            key(&mut ui, KeyCode::F(7));
            for _ in 0..presses {
                key(&mut ui, KeyCode::F(6));
            }
            let fields = screen(&mut ui, 80, 25);
            assert!(fields.contains(&format!("•noCase•{label}]")), "{fields}");
            assert!(fields.contains("Text: hello"));
            let bytes = utf16_fixture("hello", endian);
            let hex = bytes
                .iter()
                .map(|byte| format!("{byte:02X} "))
                .collect::<String>();
            assert!(fields.contains(&format!("Hex: {hex}")), "{fields}");
            key(&mut ui, KeyCode::Enter);
            ui.advance_search();
            assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(0x10)));
            ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
            ui.advance_search();
            assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(0x41)));

            // The next Search keeps the encoding of the last query, also
            // after a switch between Hex and Decode.
            ui.dispatch(Command::SetMode(if mode == ViewMode::Hex {
                ViewMode::Code
            } else {
                ViewMode::Hex
            }));
            key(&mut ui, KeyCode::F(7));
            let fields = screen(&mut ui, 80, 25);
            assert!(fields.contains(&format!("•noCase•{label}]")), "{fields}");
            assert!(!ui.editor.document().is_dirty());
        }
    }
}

#[test]
fn f11_in_search_counts_the_area_and_returns_to_the_same_window() {
    let source = b"ab ab ab ab".repeat(3);
    let mut ui = ui(&source);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "61 62");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    ui.dispatch(Command::Goto(FileOffset::new(5)));
    let view = screen(&mut ui, 80, 25);

    for count_key in [
        KeyEvent::new(KeyCode::F(11), KeyModifiers::NONE),
        KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL),
    ] {
        key(&mut ui, KeyCode::F(7));
        type_text(&mut ui, "20 61");
        let search = screen(&mut ui, 80, 25);
        assert!(
            screen(&mut ui, 100, 25)
                .lines()
                .last()
                .unwrap()
                .contains("11Count")
        );
        ui.key(count_key);
        ui.advance_search();
        let cells = screen_cells(&mut ui, 80, 25);
        let result = screen(&mut ui, 80, 25);
        assert!(result.contains("Total matches: 9"), "{result}");
        let (x, y) = (0..80)
            .flat_map(|x| (0..25).map(move |y| (x, y)))
            .find(|&(x, y)| cells[(x, y)].symbol() == "T")
            .unwrap();
        assert_ne!(cells[(x, y)].bg, ratatui::style::Color::Red);
        key(&mut ui, KeyCode::Char('x'));
        assert_eq!(
            screen(&mut ui, 80, 25),
            result,
            "only Enter and Esc close it"
        );
        key(&mut ui, KeyCode::Enter);
        assert_eq!(screen(&mut ui, 80, 25), search, "the draft is still there");
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 80, 25), view);
    }
    // Repeat and GoLast still belong to the search before the counts.
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(0)));
    ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
    ui.advance_search();
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(3)));

    ui.dispatch(Command::ViewControl(ViewControl::CountMatches));
    ui.advance_search();
    assert!(screen(&mut ui, 80, 25).contains("Total matches: 12"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());

    // Only the marked block: the bytes 0 to 4 have one match.
    ui.dispatch(Command::Goto(FileOffset::new(0)));
    key(&mut ui, KeyCode::Char('*'));
    ui.dispatch(Command::Goto(FileOffset::new(3)));
    key(&mut ui, KeyCode::Char('*'));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(4));
    type_text(&mut ui, "61 62");
    key(&mut ui, KeyCode::F(11));
    ui.advance_search();
    assert!(screen(&mut ui, 80, 25).contains("Total matches: 1"));
}

#[test]
fn a_stopped_count_says_how_far_it_came() {
    let mut ui = ui(&vec![0x41; 3 * SEARCH_STEP_BYTES]);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "41");
    key(&mut ui, KeyCode::F(11));
    ui.advance_search();
    key(&mut ui, KeyCode::Esc);
    let stopped = screen(&mut ui, 80, 25);
    assert!(
        stopped.contains("Stopped at 00010000, matches so far: 65536"),
        "{stopped}"
    );
    assert!(!ui.editor.is_searching());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    key(&mut ui, KeyCode::Esc);
    assert!(matches!(ui.dialog, Some(Dialog::Search(_))));
}

#[test]
fn f6_offers_text_encodings_in_hex_only_while_text_can_be_typed() {
    let mut ui = ui(&[0; 32]);
    key(&mut ui, KeyCode::F(7));
    // The empty Hex field of a new Search becomes the Text field.
    for (footer, title) in [
        ("6Utf16", "•U16L]"),
        ("6Utf16B", "•U16B]"),
        ("6Utf8", "•UTF8]"),
    ] {
        let frame = screen(&mut ui, 80, 25);
        assert!(frame.lines().last().unwrap().contains(footer), "{frame}");
        key(&mut ui, KeyCode::F(6));
        assert!(screen(&mut ui, 80, 25).contains(title));
    }
    type_text(&mut ui, "ab");
    key(&mut ui, KeyCode::Tab);
    let hex = screen(&mut ui, 80, 25);
    assert!(hex.contains("Hex: 61 62"));
    key(&mut ui, KeyCode::F(6));
    assert_eq!(screen(&mut ui, 80, 25), hex, "exact bytes have no encoding");
    key(&mut ui, KeyCode::Tab);
    key(&mut ui, KeyCode::F(6));
    assert!(screen(&mut ui, 80, 25).contains("Hex: 61 00 62 00"));
}

#[test]
fn text_utf16_search_can_look_at_even_and_odd_offsets_at_once() {
    let fixture = b"\xff\xfeA\0\xbbA\0\xbba\0\xbba\0";
    let mut ui = ui(fixture);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut ui, KeyCode::F(7));
    for title in ["•Odd]", "•Both]"] {
        key(&mut ui, KeyCode::F(6));
        assert!(screen(&mut ui, 80, 25).contains(title));
    }
    type_text(&mut ui, "a");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    for offset in [2, 5, 8, 11] {
        assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(offset)));
        ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
        ui.advance_search();
    }
    assert!(matches!(ui.dialog, Some(Dialog::SearchMiss(_))));
}

#[test]
fn unicode_oem_search_uses_the_registered_field_and_keys() {
    let fixture = b"\xff\xfeA\0\xbbA\0\xbba\0\xbba\0";
    let mut ui = ui(fixture);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    for code in [KeyCode::F(8), KeyCode::Down, KeyCode::Enter, KeyCode::F(7)] {
        key(&mut ui, code);
    }
    assert!(ui.text.encoding.uses_legacy_unicode());

    for (width, height, left, top) in [(80, 25, 2, 10), (100, 30, 12, 13), (140, 35, 32, 15)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        terminal
            .backend_mut()
            .assert_cursor_position((left + 11, top + 2));
        let cells = terminal.backend().buffer();
        assert_eq!(cells[(left + 2, top + 1)].symbol(), "╔");
        assert_eq!(cells[(left + 72, top)].symbol(), "[");
        assert_eq!(cells[(left + 74, top)].symbol(), "]");
        assert_eq!(cells[(left + 11, top + 2)].bg, Color::Cyan);
        assert_eq!(cells[(left + 30, top + 2)].fg, Color::White);
        assert_eq!(cells[(left + 30, top + 2)].symbol(), "░");
        assert_eq!(cells[(left + 31, top + 2)].bg, Color::Gray);
        assert_eq!(cells[(left + 11, top + 5)].bg, Color::Black);
        assert_eq!(cells[(left + 11, top + 5)].fg, Color::Cyan);
        let footer = &cells.content[usize::from(width) * usize::from(height - 1)..];
        let asm = footer
            .windows(3)
            .find(|cells| {
                cells[0].symbol() == "A" && cells[1].symbol() == "s" && cells[2].symbol() == "m"
            })
            .unwrap();
        assert!(
            asm.iter()
                .all(|cell| cell.fg == Color::Gray && cell.bg == Color::Cyan)
        );
    }
    let fields = screen(&mut ui, 80, 25);
    assert!(!fields.contains("Hex:"));
    assert!(fields.contains("Unic: ░"));
    let footer = fields.lines().last().unwrap();
    assert!(footer.contains("6Odd"));
    assert!(footer.contains("7Asm"));
    assert!(!footer.contains("3Case"));
    assert!(screen(&mut ui, 23, 5).contains("Unic:"));

    type_text(&mut ui, "a");
    for (code, case) in [
        (KeyCode::F(3), "noCase"),
        (KeyCode::F(7), "noCase"),
        (KeyCode::Tab, "Case  "),
        (KeyCode::Up, "noCase"),
        (KeyCode::Down, "Case  "),
        (KeyCode::Tab, "noCase"),
    ] {
        key(&mut ui, code);
        assert!(matches!(&ui.dialog, Some(Dialog::Search(search))
            if search.input() == "a" && search.caret() == 1
                && search.case_label() == case));
    }
    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 80, 25);
    assert!(help.contains("Toggle Unicode case comparison"));
    assert!(!help.contains("Switch between Text and Hex"));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(2));
    ui.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(8));

    control(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::Tab);
    assert!(screen(&mut ui, 80, 25).contains("•Case  •Odd ]"));
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(11));

    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::Tab);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.cursor(), FileOffset::new(11));
    key(&mut ui, KeyCode::F(7));
    let fields = screen(&mut ui, 80, 25);
    assert!(fields.contains("•Case  •Odd ]"));
    assert!(fields.contains("Unic: a"));
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn unicode_oem_search_keeps_raw_byte_history_in_hex() {
    let mut ui = ui(b"\xff\xfeA\0");
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "41");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(2));

    ui.dispatch(Command::SetMode(ViewMode::Text));
    for code in [KeyCode::F(8), KeyCode::Down, KeyCode::Enter, KeyCode::F(7)] {
        key(&mut ui, code);
    }
    assert!(screen(&mut ui, 80, 25).contains("Unic: ░"));
    key(&mut ui, KeyCode::PageDown);
    key(&mut ui, KeyCode::Enter);
    let fields = screen(&mut ui, 80, 25);
    assert!(fields.contains("Open Search in Hex to recall this byte query"));
    assert!(fields.contains("Unic: ░"));
    assert!(!fields.contains("Hex:"));
    key(&mut ui, KeyCode::Esc);

    ui.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut ui, KeyCode::F(7));
    assert!(screen(&mut ui, 80, 25).contains("Hex: 41"));
    assert_eq!(ui.editor.last_search_hit(), Some(FileOffset::new(2)));
}

#[test]
fn text_xlt_search_preserves_raw_bytes_across_fields_and_retains_the_case_map() {
    let fixture = b"Q\x81\x80\x82\x80\x82\x90\x80";
    let mut ui = ui(fixture);
    let mut xlt = b"HiewXlat\0\0\0\0\0\0\x05\x40Search map\0\0\0\0\0\0".to_vec();
    for _ in 0..3 {
        xlt.extend(0..=u8::MAX);
    }
    xlt[32 + 0x80..32 + 0x83].copy_from_slice(b"QqQ");
    xlt[288 + usize::from(b'Q')] = 0x80;
    xlt[544 + 0x80] = 0x90;
    xlt[544 + 0x81] = 0x90;
    ui.text
        .encoding
        .set_tables(Ok(hiewbie_core::translation::parse_xlt(&xlt)
            .unwrap()
            .into()));
    ui.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);

    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "QQ");
    key(&mut ui, KeyCode::Backspace);
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "Ж");
    let fields = screen(&mut ui, 80, 25);
    assert!(fields.contains("Text: Q░"));
    assert!(fields.contains("Hex: 80 ░"));
    assert!(fields.contains("noCase"));
    assert!(!fields.lines().last().unwrap().contains("3Case"));
    assert!(fields.contains("Character is outside the PC console map"));
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));

    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::Enter);
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(2));

    control(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "Q");
    key(&mut ui, KeyCode::Tab);
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(2));

    control(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::F(7));
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search)) if search.field == SearchField::Hex));
    type_text(&mut ui, "82");
    key(&mut ui, KeyCode::Tab);
    let fields = screen(&mut ui, 80, 25);
    assert!(fields.contains("Text: Q░") && fields.contains("Hex: 82 ░"));
    key(&mut ui, KeyCode::Tab);
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    control(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::F(7));
    assert!(matches!(&ui.dialog, Some(Dialog::Search(search)) if search.field == SearchField::Hex));
    type_text(&mut ui, "82 ?? 80");
    key(&mut ui, KeyCode::Tab);
    let fields = screen(&mut ui, 80, 25);
    assert!(fields.contains("Text: Q?Q") && fields.contains("Hex: 82 ?? 80"));
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(5));
    assert_eq!(ui.editor.last_search_match().unwrap().len, 3);
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn backward_text_search_uses_last_hit_and_explicit_origin_resets() {
    let mut fixture = b"ABC\nabc\nAbC\n".to_vec();
    fixture.extend(b"Padding\n".repeat(22));
    let mut ui = ui(&fixture);
    key(&mut ui, KeyCode::F(4));
    key(&mut ui, KeyCode::F(1));
    screen(&mut ui, 80, 25);
    control(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "aBc");
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(8));

    key(&mut ui, KeyCode::Up);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(4));

    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "9");
    key(&mut ui, KeyCode::Enter);
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));

    control(&mut ui, KeyCode::Home);
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(8));

    control(&mut ui, KeyCode::End);
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(8));
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn text_scroll_after_search_moves_the_displayed_page() {
    let fixture: String = (0..70)
        .map(|line| {
            let body = if matches!(line, 6 | 35 | 65) {
                "xyzNEEDLEtail"
            } else {
                "plain text"
            };
            format!("line {line:02} {body}\r\n")
        })
        .collect();
    let mut ui = ui(fixture.as_bytes());
    key(&mut ui, KeyCode::F(4));
    key(&mut ui, KeyCode::F(1));
    screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "NEEDLE");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x83));
    let first = screen(&mut ui, 80, 25);
    assert!(first.lines().nth(1).unwrap().contains("line 00 plain text"));
    key(&mut ui, KeyCode::Down);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x14));
    let down = screen(&mut ui, 80, 25);
    assert!(down.lines().nth(1).unwrap().contains("line 01 plain text"));

    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x2CA));
    let second = screen(&mut ui, 80, 25);
    assert!(
        second
            .lines()
            .nth(1)
            .unwrap()
            .contains("line 24 plain text")
    );
    key(&mut ui, KeyCode::Up);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x1CF));
    let up = screen(&mut ui, 80, 25);
    assert!(up.lines().nth(1).unwrap().contains("line 23 plain text"));

    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x525));

    control(&mut ui, KeyCode::End);
    let tail = screen(&mut ui, 80, 25);
    assert!(tail.lines().nth(1).unwrap().contains("line 47 plain text"));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x525));
    let centered = screen(&mut ui, 80, 25);
    assert!(
        centered
            .lines()
            .nth(1)
            .unwrap()
            .contains("line 54 plain text")
    );
    key(&mut ui, KeyCode::PageUp);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x26F));
    let previous_page = screen(&mut ui, 80, 25);
    assert!(
        previous_page
            .lines()
            .nth(1)
            .unwrap()
            .contains("line 31 plain text")
    );
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x2CA));
    let repeated = screen(&mut ui, 80, 25);
    assert!(
        repeated
            .lines()
            .nth(1)
            .unwrap()
            .contains("line 24 plain text")
    );
    assert_eq!(bytes(&mut ui), fixture.as_bytes());
}

#[test]
fn new_backward_text_search_uses_the_file_end_from_the_last_page() {
    let fixture = b"A0\r\nxA1\r\nxyA\r\nA3\r\nAA4\r\nend\r\n";
    let mut ui = ui(fixture);
    key(&mut ui, KeyCode::F(4));
    key(&mut ui, KeyCode::F(1));
    let first_page = screen(&mut ui, 80, 25);
    control(&mut ui, KeyCode::End);
    assert_eq!(screen(&mut ui, 80, 25), first_page);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "a");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(
        ui.editor.last_search_match().unwrap().offset,
        FileOffset::new(0)
    );

    control(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "a");
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x13));

    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "0");
    key(&mut ui, KeyCode::Enter);
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x12));

    for edge in [KeyCode::Home, KeyCode::End] {
        control(&mut ui, edge);
        control(&mut ui, KeyCode::Char('r'));
        ui.advance_search();
        assert_eq!(ui.editor.cursor(), FileOffset::new(0x13));
    }

    // Equal page offsets do not interact with the new search start.
    control(&mut ui, KeyCode::End);
    control(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "a");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn structural_prompts_stage_only_confirmed_lengths_and_keep_focus() {
    let mut ui = ui(b"ABCDE");
    key(&mut ui, KeyCode::F(3));
    for _ in 0..4 {
        key(&mut ui, KeyCode::Right);
    }
    key(&mut ui, KeyCode::F(10));
    assert!(screen(&mut ui, 80, 25).contains("Truncate file"));
    assert!(!ui.has_input_caret());
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), b"ABCDE");
    assert!(ui.has_input_caret());

    control(&mut ui, KeyCode::Char('b'));
    assert!(screen(&mut ui, 80, 25).contains("INSERT"));
    key(&mut ui, KeyCode::Char('5'));
    key(&mut ui, KeyCode::Char('8'));
    assert_eq!(bytes(&mut ui), b"ABXCDE");
    key(&mut ui, KeyCode::F(10));
    let confirmation = screen(&mut ui, 80, 25);
    let generation = ui.editor.document().generation();
    // Only Y and N answer HIEW's question; F1, F9 and Enter keep it.
    for code in [KeyCode::F(1), KeyCode::F(9), KeyCode::Enter] {
        key(&mut ui, code);
        assert_eq!(screen(&mut ui, 80, 25), confirmation, "{code:?}");
    }
    assert_eq!(ui.editor.document().generation(), generation);
    assert_eq!(bytes(&mut ui), b"ABXCDE");
    key(&mut ui, KeyCode::Char('y'));
    assert_eq!(bytes(&mut ui), b"ABX");
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), b"ABXCDE");
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(bytes(&mut ui), b"ABX");
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), b"ABCDE");
    assert!(!ui.editor.is_editing());

    key(&mut ui, KeyCode::Home);
    ui.key(KeyEvent::new(KeyCode::F(3), KeyModifiers::SHIFT));
    assert!(screen(&mut ui, 80, 25).contains("Insert 1"));
    for character in "2 A5".chars() {
        key(&mut ui, KeyCode::Char(character));
    }
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), b"\xA5\xA5ABCDE");
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), b"ABCDE");
    key(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::Char('*'));
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Char('*'));
    ui.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::SHIFT));
    assert!(screen(&mut ui, 80, 25).contains("Delete block"));
    key(&mut ui, KeyCode::Char('Y'));
    assert_eq!(bytes(&mut ui), b"CDE");
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
}

#[test]
fn block_transfer_preserves_confirmation_cells_cancellation_and_undo() {
    use ratatui::style::Color;

    let original = b"ABCDEFGHIJKL";
    let mut ui = ui(original);
    let shifted = |ui: &mut Ui<MemorySource>, function| {
        ui.key(KeyEvent::new(KeyCode::F(function), KeyModifiers::SHIFT))
    };
    for code in [
        KeyCode::Right,
        KeyCode::Right,
        KeyCode::Char('*'),
        KeyCode::Right,
        KeyCode::Right,
        KeyCode::Char('*'),
        KeyCode::Left,
    ] {
        key(&mut ui, code);
    }
    let block = ui.editor.block_selection().unwrap();
    assert_eq!(block.range.offset.get(), 2);
    assert_eq!(block.range.len, 3);

    shifted(&mut ui, 5);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let cells = terminal.backend().buffer();
    assert_eq!(cells[(61, 10)].symbol(), "[");
    assert_eq!(cells[(18, 11)].symbol(), "╔");
    assert_eq!(cells[(61, 13)].symbol(), "╝");
    // Undo takes a transfer back, so its question is an ordinary one.
    assert_eq!(cells[(18, 11)].fg, Color::Black);
    assert_eq!(cells[(18, 11)].bg, Color::Gray);
    let text = screen(&mut ui, 80, 25);
    assert!(
        text.lines()
            .nth(12)
            .unwrap()
            .contains("Copy and overwrite block")
    );
    assert!(text.lines().nth(13).unwrap().contains("(Y)es or (N)o ?"));
    let generation = ui.editor.document().generation();
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[Block transfer]"));
    key(&mut ui, KeyCode::Char('y'));
    control(&mut ui, KeyCode::Char('b'));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(screen(&mut ui, 80, 25), text);
    assert!(ui.editor.block_transfer_position().is_none());
    assert_eq!(ui.editor.document().generation(), generation);
    control(&mut ui, KeyCode::Char('b'));
    assert!(screen(&mut ui, 80, 25).contains("Copy and insert block"));
    control(&mut ui, KeyCode::Char('b'));
    assert!(matches!(ui.dialog, Some(Dialog::BlockTransfer(_))));
    key(&mut ui, KeyCode::Char('n'));
    assert_eq!(ui.editor.block_selection(), Some(block));
    assert!(!ui.editor.is_editing());
    assert_eq!(bytes(&mut ui), original);

    shifted(&mut ui, 5);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.editor.check_block_transfer().unwrap());
    ui.publish_transfer();
    assert!(ui.editor.is_editing());
    assert_eq!(ui.editor.cursor().get(), 3);
    assert!(ui.editor.block_selection().is_none());
    assert_eq!(bytes(&mut ui), b"ABCCDEGHIJKL");
    control(&mut ui, KeyCode::Char('z'));
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(bytes(&mut ui), original);
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(bytes(&mut ui), b"ABCCDEGHIJKL");
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), original);

    let mut ui = self::ui(original);
    ui.dispatch(Command::Goto(FileOffset::new(4)));
    key(&mut ui, KeyCode::Char('*'));
    key(&mut ui, KeyCode::Left);
    key(&mut ui, KeyCode::Left);
    key(&mut ui, KeyCode::Char('*'));
    ui.dispatch(Command::Goto(FileOffset::new(8)));
    key(&mut ui, KeyCode::Insert);
    assert!(screen(&mut ui, 80, 25).contains("FRI"));
    shifted(&mut ui, 6);
    let insert = screen(&mut ui, 80, 25);
    assert_eq!(
        insert
            .lines()
            .nth(12)
            .unwrap()
            .chars()
            .skip(18)
            .take(44)
            .collect::<String>(),
        "║          Move and insert block           ║"
    );
    key(&mut ui, KeyCode::Char('y'));
    assert!(ui.editor.check_block_transfer().unwrap());
    ui.publish_transfer();
    assert!(ui.editor.is_inserting());
    assert_eq!(ui.editor.cursor().get(), 8);
    assert_eq!(bytes(&mut ui), b"ABFGHCDEIJKL");
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
}

#[test]
fn block_marking_updates_hex_and_text_cells_and_escape_cancels_tracking() {
    use ratatui::style::Color;

    let mut ui = ui(b"abcdefghijklmnop");
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Char('*'));
    key(&mut ui, KeyCode::Left);
    key(&mut ui, KeyCode::Left);
    let frame = screen(&mut ui, 80, 25);
    assert!(frame.lines().nth(23).unwrap().ends_with("00000003/3"));

    key(&mut ui, KeyCode::Char('*'));
    key(&mut ui, KeyCode::Left);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    for column in [16, 17, 18, 19, 20, 21, 22, 23, 24, 63, 64, 65] {
        let cell = &buffer[(column, 1)];
        assert_eq!(cell.fg, Color::LightYellow, "column {column}");
        assert_eq!(cell.bg, Color::Magenta, "column {column}");
    }
    let frame = screen(&mut ui, 80, 25);
    assert!(!frame.lines().nth(23).unwrap().contains("00000003/3"));
    assert!(frame.lines().last().unwrap().contains("2PutBlk"));

    key(&mut ui, KeyCode::Char(']'));
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    key(&mut ui, KeyCode::Char('['));
    assert_eq!(ui.editor.cursor(), FileOffset::new(1));
    key(&mut ui, KeyCode::Char('*'));
    key(&mut ui, KeyCode::Char('*'));
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::Continue);
    assert!(ui.editor.block_selection().is_none());
    assert!(screen(&mut ui, 80, 25).contains("Block marking canceled"));
    assert_eq!(bytes(&mut ui), b"abcdefghijklmnop");
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn scoped_search_keeps_the_completed_block_and_its_original_bounds_for_repeat() {
    let mut ui = ui(b"A--A--A--A");
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "41");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(4));
    assert!(screen(&mut ui, 80, 25).contains("[Forward •Block•Case  •UTF8]"));
    type_text(&mut ui, "2D");
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(
        ui.dialog,
        Some(Dialog::SearchNotice("Block not marked"))
    ));
    assert!(!ui.editor.is_searching());
    key(&mut ui, KeyCode::Enter);
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    control(&mut ui, KeyCode::Home);
    for _ in 0..3 {
        key(&mut ui, KeyCode::Right);
    }
    key(&mut ui, KeyCode::Char('*'));
    for _ in 0..3 {
        key(&mut ui, KeyCode::Right);
    }
    key(&mut ui, KeyCode::Char('*'));
    key(&mut ui, KeyCode::Char('['));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(4));
    let frame = screen(&mut ui, 80, 25);
    assert!(frame.contains("[Forward •Block•Case  •UTF8]"));
    assert!(frame.lines().last().unwrap().contains("4Area"));
    type_text(&mut ui, "41");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(6));
    key(&mut ui, KeyCode::Char('*'));
    assert!(ui.editor.block_selection().is_none());
    control(&mut ui, KeyCode::Char('r'));
    ui.advance_search();
    assert_eq!(ui.editor.cursor(), FileOffset::new(6));
    assert!(ui.message.contains("No match"));
    assert_eq!(bytes(&mut ui), b"A--A--A--A");
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn block_export_form_preserves_range_and_requires_explicit_existing_file_confirmation() {
    use hiewbie::file::{ExportFormat, ExportOffset};
    use std::path::PathBuf;

    let mut ui = ui(b"abcdef");
    control(&mut ui, KeyCode::Char('k'));
    assert_eq!(key(&mut ui, KeyCode::F(2)), UiAction::Continue);
    let frame = screen(&mut ui, 80, 25);
    assert!(frame.contains("Write block"));
    assert!(frame.lines().nth(9).unwrap().contains(" Write block "));
    assert!(
        frame
            .lines()
            .nth(10)
            .unwrap()
            .contains("Block: 00000000-00000005")
    );
    assert!(
        frame
            .lines()
            .nth(11)
            .unwrap()
            .contains("BlkLen: 00000006/6")
    );
    assert_eq!(
        frame
            .lines()
            .nth(13)
            .unwrap()
            .chars()
            .skip(39)
            .take(14)
            .collect::<String>(),
        "('*' = append)"
    );
    assert!(frame.lines().nth(14).unwrap().contains("Table: As Is"));
    assert!(frame.lines().last().unwrap().contains("9Files"));
    type_text(&mut ui, "část.bin");
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    type_text(&mut ui, "*");
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    let picker = screen(&mut ui, 80, 25);
    let frame_at = |line| {
        picker
            .lines()
            .nth(line)
            .unwrap()
            .chars()
            .skip(29)
            .take(22)
            .collect::<String>()
    };
    assert_eq!(frame_at(10), "╔════════════════════╗");
    assert_eq!(frame_at(11), "║ As Is              ║");
    assert_eq!(frame_at(12), "║ Unicode OEM/Even   ║");
    assert_eq!(frame_at(13), "║ Utf-8              ║");
    assert!(!ui.has_input_caret());
    let UiAction::ExportBlock(first) = key(&mut ui, KeyCode::Enter) else {
        panic!("the form must emit an export request");
    };
    assert_eq!(first.offset, ExportOffset::Append);
    assert_eq!(first.path, PathBuf::from("část.bin"));
    assert_eq!(first.range.len, 6);
    assert_eq!(first.format, ExportFormat::Raw);
    assert!(!first.replace_existing);

    ui.confirm_block_output();
    assert!(screen(&mut ui, 80, 25).contains("Write into the existing file"));
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[Update export file]"));
    ui.paste("\r");
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    assert!(screen(&mut ui, 80, 25).contains("Write into the existing file"));
    assert!(screen(&mut ui, 80, 25).contains("část.bin"));
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    let UiAction::ExportBlock(confirmed) = key(&mut ui, KeyCode::Char('y')) else {
        panic!("the confirmation must emit an export request");
    };
    assert!(confirmed.replace_existing);
    ui.export_in_progress = true;
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::CancelBlockExport);
    ui.report_export_failure("Block export canceled");
    assert!(screen(&mut ui, 80, 25).contains("Block export canceled"));
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::Continue);
    assert!(ui.dialog.is_none());
    assert_eq!(bytes(&mut ui), b"abcdef");
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn block_import_help_restores_the_active_field_and_cannot_stage_a_review() {
    use hiewbie_core::formats::FileRange;

    let mut ui = ui(b"abcd");
    ui.dispatch(Command::OpenBlockImport);
    type_text(&mut ui, "source.bin");
    key(&mut ui, KeyCode::Tab);
    type_text(&mut ui, "12");
    key(&mut ui, KeyCode::Left);
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[Read block]"));
    assert!(!ui.has_input_caret());
    ui.paste("FFFF");
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    assert!(ui.has_input_caret());
    type_text(&mut ui, "0");
    key(&mut ui, KeyCode::Tab);
    type_text(&mut ui, "2");
    let UiAction::ReviewBlockImport(request) = key(&mut ui, KeyCode::Enter) else {
        panic!("the active field and caret should be restored");
    };
    assert_eq!(
        request.source,
        ImportSource::Path {
            path: PathBuf::from("source.bin"),
            start: FileOffset::new(0x10),
            len: Some(2),
        },
    );

    ui.review_block_import(
        FileRange {
            offset: FileOffset::new(0x10),
            len: 2,
        },
        0x20,
        FileOffset::new(0),
    );
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[Review block import]"));
    ui.paste("\r");
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::StartBlockImport);
    assert_eq!(bytes(&mut ui), b"abcd");
}

#[test]
fn binary_block_export_reaches_utf8_and_preserves_every_selected_byte() {
    use hiewbie::file::ExportFormat;

    for mode in [ViewMode::Hex, ViewMode::Code] {
        for start in [0, 1] {
            let mut original = vec![b'#'; start];
            original.extend_from_slice(b"A\0\xe9\0\x93\x03B\0#");
            let mut view = ui(&original);
            view.dispatch(Command::Goto(FileOffset::new(start as u64)));
            view.dispatch(Command::ToggleBlock);
            view.dispatch(Command::Move(7));
            view.dispatch(Command::ToggleBlock);
            view.dispatch(Command::SetMode(mode));
            let mark = view.editor.block_selection().unwrap();
            let position = (view.editor.cursor(), view.top);

            for cancel in [true, false] {
                key(&mut view, KeyCode::F(2));
                type_text(&mut view, "block.bin");
                key(&mut view, KeyCode::Enter);
                key(&mut view, KeyCode::Enter);
                for (action, y) in [
                    (KeyCode::Down, 12),
                    (KeyCode::Down, 13),
                    (KeyCode::Home, 11),
                    (KeyCode::End, 13),
                ] {
                    key(&mut view, action);
                    let cells = screen_cells(&mut view, 80, 25);
                    assert_eq!(cells[(31, y)].bg, Color::Black, "{mode:?} after {action:?}");
                    assert_eq!(cells[(31, y)].fg, Color::White);
                    assert_eq!(cells[(31, 13)].symbol(), "U");
                }
                let UiAction::ExportBlock(request) = key(&mut view, KeyCode::Enter) else {
                    panic!("expected an export request");
                };
                assert_eq!(request.range.offset.get(), start as u64);
                assert_eq!(request.range.len, 8);
                assert_eq!(request.format, ExportFormat::Raw);
                if cancel {
                    view.confirm_block_output();
                    assert!(screen(&mut view, 80, 25).contains("Table: Utf-8"));
                    // No leads back to the form, where the name can change.
                    key(&mut view, KeyCode::Esc);
                    assert!(screen(&mut view, 80, 25).contains("Write block"));
                    key(&mut view, KeyCode::Esc);
                } else {
                    view.report_export_success(8);
                }
                assert!(view.dialog.is_none());
                assert_eq!(view.editor.block_selection(), Some(mark));
                assert_eq!((view.editor.cursor(), view.top), position);
                assert_eq!(view.editor.document().generation(), 0);
                assert!(!view.editor.document().is_dirty());
                assert_eq!(bytes(&mut view), original);
            }
        }
    }
}

#[test]
fn block_export_from_text_offers_utf8_with_the_active_file_alignment() {
    use hiewbie_core::strings::StringEncoding;

    let mut fixture = vec![0xff];
    fixture.extend(utf16_fixture("word", Endian::Big));
    let mut ui = ui(&fixture);
    ui.dispatch(Command::Goto(FileOffset::new(1)));
    ui.dispatch(Command::ToggleBlock);
    ui.dispatch(Command::Goto(FileOffset::new(8)));
    ui.dispatch(Command::ToggleBlock);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    control(&mut ui, KeyCode::F(8));
    for action in [KeyCode::End, KeyCode::F(6), KeyCode::Enter] {
        key(&mut ui, action);
    }

    assert_eq!(index_command(&mut ui, "block.export"), UiAction::Continue);
    type_text(&mut ui, "export.txt");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Utf-8"));
    key(&mut ui, KeyCode::End);
    let UiAction::ExportBlock(request) = key(&mut ui, KeyCode::Enter) else {
        panic!("expected an explicit text export");
    };
    assert_eq!(request.range.offset, FileOffset::new(1));
    assert_eq!(request.range.len, 8);
    assert_eq!(
        request.format,
        hiewbie::file::ExportFormat::Utf8Text(StringEncoding::AlignedUtf16 {
            endian: Endian::Big,
            odd: true,
            output_page: None,
        })
    );
    // Text keeps the cursor at the start of the line that holds the block.
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn block_export_confirmation_keeps_the_selected_oem_format_visible() {
    use hiewbie::file::ExportFormat;

    let fixture = b"A\0B\0";
    let mut ui = ui(fixture);
    control(&mut ui, KeyCode::Char('k'));
    key(&mut ui, KeyCode::F(2));
    type_text(&mut ui, "output.txt");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Down);
    let UiAction::ExportBlock(request) = key(&mut ui, KeyCode::Enter) else {
        panic!("the chooser must stage the selected OEM format");
    };
    assert!(matches!(request.format, ExportFormat::UnicodeOem(_)));
    ui.confirm_block_output();
    assert!(screen(&mut ui, 80, 25).contains("Table: Unicode OEM/Even"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), fixture);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn block_export_xlt_picker_warns_and_captures_the_selected_output_map() {
    use hiewbie::file::ExportFormat;
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};

    let mut ui = ui(b"\x80\x81");
    let mut xlt = b"HiewXlat\0\0\0\0\0\0\x05\x40Demo\0\0\0\0\0\0\0\0\0\0\0\0".to_vec();
    for _ in 0..3 {
        xlt.extend(0..=u8::MAX);
    }
    xlt[32 + 0x80] = 0x81;
    ui.text
        .encoding
        .set_tables(Ok(hiewbie_core::translation::parse_xlt(&xlt)
            .unwrap()
            .into()));
    control(&mut ui, KeyCode::Char('k'));
    key(&mut ui, KeyCode::F(2));
    type_text(&mut ui, "output.bin");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Enter);
    let picker = screen(&mut ui, 80, 25);
    assert!(picker.lines().nth(12).unwrap().contains("Demo"));
    assert_eq!(pointer(&mut ui, Down(Left), 32, 15), None);
    assert_eq!(
        pointer(&mut ui, Down(Left), 32, 14),
        Some(UiAction::Continue)
    );
    assert_eq!(screen_cells(&mut ui, 80, 25)[(32, 14)].bg, Color::Black);
    assert_eq!(
        pointer(&mut ui, Down(Left), 32, 13),
        Some(UiAction::Continue)
    );
    assert_eq!(
        pointer(&mut ui, Down(Left), 32, 12),
        Some(UiAction::Continue)
    );
    assert!(screen(&mut ui, 80, 25).contains("distinct source bytes"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.has_input_caret());
    assert!(!screen(&mut ui, 80, 25).contains("Unicode OEM"));
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Down);
    let UiAction::ExportBlock(request) = key(&mut ui, KeyCode::Enter) else {
        panic!("the chooser must emit an export request");
    };
    let ExportFormat::Xlt(map) = request.format else {
        panic!("the selected map must be captured by the request");
    };
    assert_eq!(map[0x80], 0x81);
    assert_eq!(map[0x81], 0x81);
    assert_eq!(request.range.len, 2);
    assert_eq!(bytes(&mut ui), b"\x80\x81");
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn code_block_highlight_uses_individual_instruction_bytes() {
    use hiewbie_core::instructions::DecodeMode;
    use ratatui::style::Color;

    let mut ui = ui(&[0xE9, 0, 0, 0, 0, 0xCC]);
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Char('*'));
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Char('*'));
    ui.editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
        .unwrap();
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(0)))
        .unwrap();
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let cells = terminal.backend().buffer();
    assert_eq!(cells[(12, 1)].symbol(), "E");
    for column in 12..22 {
        let bg = cells[(column, 1)].bg;
        assert_eq!(
            bg == Color::Magenta,
            (14..18).contains(&column),
            "column {column}"
        );
    }
}

#[test]
fn native_caret_follows_hex_nibbles_ascii_and_focused_search_field() {
    let mut ui = ui(&[0; 32]);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    assert!(!ui.has_input_caret());
    key(&mut ui, KeyCode::F(3));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert!(ui.has_input_caret());
    terminal.backend_mut().assert_cursor_position((13, 1));

    key(&mut ui, KeyCode::Char('A'));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((14, 1));
    assert_eq!(ui.pending_nibble, Some(0xA));
    assert!(!ui.editor.document().is_dirty());

    key(&mut ui, KeyCode::Char('F'));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((16, 1));
    assert_eq!(bytes(&mut ui)[0], 0xAF);
    key(&mut ui, KeyCode::Tab);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert!(ui.has_input_caret());
    terminal.backend_mut().assert_cursor_position((63, 1));

    key(&mut ui, KeyCode::Esc);
    assert!(!ui.has_input_caret());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(bytes(&mut ui), [0; 32]);
    key(&mut ui, KeyCode::F(7));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert!(ui.has_input_caret());
    terminal.backend_mut().assert_cursor_position((13, 13));
    key(&mut ui, KeyCode::Tab);
    type_text(&mut ui, "界");
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((15, 11));
    key(&mut ui, KeyCode::Esc);
    assert!(!ui.has_input_caret());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    key(&mut ui, KeyCode::F(5));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert!(ui.has_input_caret());
    terminal.backend_mut().assert_cursor_position((1, 1));
    key(&mut ui, KeyCode::Esc);
    assert!(!ui.has_input_caret());
}

#[test]
fn picker_help_keeps_the_visible_row_and_remembered_binary_offset() {
    use ratatui::style::Color;

    let mut ui = ui(b"abcdefgh");
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::F(4));
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let cells = terminal.backend().buffer();
    assert_eq!(cells[(28, 12)].bg, Color::Cyan);
    assert_eq!(cells[(29, 12)].bg, Color::Black);
    assert_eq!(cells[(49, 12)].bg, Color::Black);
    assert_eq!(cells[(50, 12)].bg, Color::Cyan);
    assert_eq!(cells[(54, 10)].bg, Color::Black);
    assert_eq!(cells[(51, 9)].symbol(), "[");

    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::F(4));
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert!(ui.dialog.is_none());
    key(&mut ui, KeyCode::F(4));
    for (choice, mode) in [
        (1, ViewMode::Text),
        (2, ViewMode::Hex),
        (3, ViewMode::Code),
        (4, ViewMode::Text),
    ] {
        key(&mut ui, KeyCode::F(choice));
        assert_eq!(ui.editor.mode(), mode);
        assert!(ui.dialog.is_none());
        assert_eq!(
            ui.editor.cursor(),
            FileOffset::new(u64::from(mode != ViewMode::Text))
        );
        key(&mut ui, KeyCode::F(4));
    }
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 55, 12).contains("[Text]"));
    let help = screen(&mut ui, 80, 25);
    assert!(help.contains("F2       - Wrap   - Toggle line wrapping"));
    assert!(help.contains("F6       - LnFeed - Choose the line delimiter"));
    key(&mut ui, KeyCode::End);
    assert!(screen(&mut ui, 55, 12).contains("Exit this view"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    let text_view = screen(&mut ui, 80, 25);
    assert!(text_view.lines().last().unwrap().contains("2Wrap"));
    key(&mut ui, KeyCode::F(2));
    let text_view = screen(&mut ui, 80, 25);
    assert!(text_view.lines().last().unwrap().contains("2Unwrap"));
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("F2       - Unwrap - Toggle line wrapping"));
}

#[test]
fn calculator_modal_evaluates_on_enter_and_restores_the_edit_context() {
    let mut ui = ui(&[0xFE, 0x80]);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('A'));
    ui.key(KeyEvent::new(KeyCode::Char('='), KeyModifiers::ALT));

    let initial = screen(&mut ui, 80, 25);
    let lines: Vec<_> = initial.lines().collect();
    assert_eq!(lines[9].chars().nth(4), Some('╔'));
    assert!(lines[9].contains("═ Calculator ═"));
    assert!(lines[10].contains(&"░".repeat(68)));
    assert!(lines[13].contains(&format!("Bin:{:064b}", 0)));
    assert!(ui.has_input_caret());

    type_text(&mut ui, "1+2");
    assert!(screen(&mut ui, 80, 25).contains("Sig:0"));
    key(&mut ui, KeyCode::Enter);
    let evaluated = screen(&mut ui, 80, 25);
    assert!(evaluated.contains("Hex:00000000`00000003     \"       ♥\""));
    key(&mut ui, KeyCode::F(2));
    assert!(screen(&mut ui, 80, 25).contains("Sig:3"));
    key(&mut ui, KeyCode::F(1));
    assert!(!ui.has_input_caret());
    assert!(screen(&mut ui, 80, 25).contains("[Calculator]"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.has_input_caret());

    key(&mut ui, KeyCode::PageUp);
    type_text(&mut ui, "12");
    key(&mut ui, KeyCode::Home);
    type_text(&mut ui, "9");
    key(&mut ui, KeyCode::Insert);
    type_text(&mut ui, "8");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Hex:00000000`00000982"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.pending_nibble, Some(0xA));
    assert_eq!(bytes(&mut ui), [0xFE, 0x80]);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));

    control(&mut ui, KeyCode::Char('l'));
    assert!(screen(&mut ui, 80, 25).contains("982░"));
    key(&mut ui, KeyCode::PageUp);
    type_text(&mut ui, "7FFFFFFFFFFFFFFF+1");
    control(&mut ui, KeyCode::Char('e'));
    let checked = screen(&mut ui, 80, 25);
    assert_eq!(checked.lines().nth(11).unwrap().chars().nth(22), Some('^'));
    assert!(checked.contains("Error: Signed 64-bit arithmetic overflow"));
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Sig:-9223372036854775808"));
    key(&mut ui, KeyCode::PageUp);
    type_text(&mut ui, "1/0");
    key(&mut ui, KeyCode::Enter);
    let error = screen(&mut ui, 80, 25);
    assert_eq!(error.lines().nth(11).unwrap().chars().nth(9), Some('^'));
    assert!(error.contains("Error: Division by zero"));
    assert!(!error.contains("Bin:"));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Char('5'));
    assert_eq!(bytes(&mut ui), [0xA5, 0x80]);
}

#[test]
fn byte_editing_keeps_its_caret_until_bytes_are_inserted() {
    let mut ui = ui(&[0; 16]);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut ui, KeyCode::F(3));
    assert_eq!(ui.input_caret(), Some(CaretMode::Edit));
    key(&mut ui, KeyCode::Tab);
    assert_eq!(ui.input_caret(), Some(CaretMode::Edit));
    for (inserting, caret) in [(true, CaretMode::Insert), (false, CaretMode::Edit)] {
        key(&mut ui, KeyCode::Insert);
        assert_eq!(ui.editor.is_inserting(), inserting);
        assert_eq!(ui.input_caret(), Some(caret));
    }
}

/// Evaluate `expression` in the Calculator and close it.
fn calculate(ui: &mut Ui<MemorySource>, expression: &str) {
    control(ui, KeyCode::Char('l'));
    key(ui, KeyCode::PageUp);
    type_text(ui, expression);
    key(ui, KeyCode::Enter);
    key(ui, KeyCode::Esc);
}

#[test]
fn a_dollar_sign_in_goto_enters_the_last_calculator_result() {
    let original = pe_navigation::pe32();
    let mut ui = ui(&original);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    let entry = |ui: &Ui<MemorySource>| {
        let Some(Dialog::Input(prompt)) = &ui.dialog else {
            panic!("Goto prompt expected")
        };
        assert_eq!(prompt.input.caret(), prompt.input.values().len());
        prompt.input.text()
    };
    // HIEW 8.63 enters zero before the first result.
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "$");
    assert_eq!(entry(&ui), "0000000000000000h");
    key(&mut ui, KeyCode::Esc);

    calculate(&mut ui, "5*4");
    // An error does not erase the result.
    calculate(&mut ui, "1/0");
    for (typed, expected) in [
        ("$", "0000000000000014h"),
        ("$$", "0000000000000014h"),
        ("10$", "0000000000000014h"),
        ("5%$", "0000000000000014h"),
        ("+$", "+0000000000000014h"),
        ("+5$", "+0000000000000014h"),
        ("-5$", "-0000000000000014h"),
        (".$", ".0000000000000014h"),
    ] {
        for insert in [false, true] {
            key(&mut ui, KeyCode::F(5));
            if insert {
                key(&mut ui, KeyCode::Insert);
            }
            type_text(&mut ui, typed);
            assert_eq!(entry(&ui), expected, "{typed}, insert {insert}");
            key(&mut ui, KeyCode::Esc);
            key(&mut ui, KeyCode::F(5));
            ui.paste(typed);
            assert_eq!(entry(&ui), expected, "pasted {typed}");
            key(&mut ui, KeyCode::Esc);
        }
    }
    // The first character stays also when the caret is before it.
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "+5");
    key(&mut ui, KeyCode::Home);
    type_text(&mut ui, "$");
    assert_eq!(entry(&ui), "+0000000000000014h");
    key(&mut ui, KeyCode::Esc);

    for (typed, expected) in [("$", 0x14), ("+$", 0x28), ("-$", 0x14)] {
        key(&mut ui, KeyCode::F(5));
        type_text(&mut ui, typed);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor(), FileOffset::new(expected), "{typed}");
    }
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x28));

    // The entry of the previous Goto gives its sign only after a caret key.
    key(&mut ui, KeyCode::F(5));
    assert_eq!(entry(&ui), "-0000000000000014h");
    key(&mut ui, KeyCode::Home);
    type_text(&mut ui, "$");
    assert_eq!(entry(&ui), "-0000000000000014h");
    key(&mut ui, KeyCode::Esc);
    calculate(&mut ui, "-1");
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "$");
    assert_eq!(entry(&ui), "FFFFFFFFFFFFFFFFh");
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(ui.dialog, Some(Dialog::Input(_))));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x28));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn a_dollar_sign_in_the_calculator_and_base_is_the_last_result() {
    let mut ui = ui(&[0; 0x40]);
    calculate(&mut ui, "5*4");
    for (expression, expected) in [
        ("$+10", 0x24),
        ("$*$", 0x510),
        ("1/0", 0x510),
        ("$-500", 0x10),
    ] {
        calculate(&mut ui, expression);
        assert_eq!(ui.calculator.last_result(), expected, "{expression}");
    }
    control(&mut ui, KeyCode::Char('l'));
    key(&mut ui, KeyCode::PageUp);
    type_text(&mut ui, "$$");
    key(&mut ui, KeyCode::Enter);
    let shown = screen(&mut ui, 80, 25);
    assert!(shown.contains("Syntax error"), "{shown}");
    key(&mut ui, KeyCode::Esc);

    // The Base field takes eight digits.
    for (typed, expected, base) in [("$", "00000010h", 0x10), ("+5$", "+00000010h", 0x10)] {
        control(&mut ui, KeyCode::F(5));
        type_text(&mut ui, typed);
        let shown = screen(&mut ui, 80, 25);
        assert!(shown.contains(expected), "{shown}");
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.display_base().delta(), base);
    }
    control(&mut ui, KeyCode::F(5));
    ui.paste("-$");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.display_base().delta(), -0x10);
}

#[test]
fn address_copy_uses_the_mapped_label_and_exposes_clipboard_failure() {
    let original = pe_navigation::pe32();
    let mut ui = ui(&original);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Goto(FileOffset::new(0x200)));
    let order = ui.editor.navigation_order();
    ui.copy_address_with(|address| {
        assert_eq!(address, ".00401000");
        Ok(crate::clipboard::Copied::Clipboard)
    });
    assert!(screen(&mut ui, 80, 25).contains("Address copied: .00401000"));

    ui.copy_address_with(|address| {
        assert_eq!(address, ".00401000");
        Err(io::Error::other("clipboard denied"))
    });
    assert!(screen(&mut ui, 80, 25).contains("Clipboard unavailable"));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x200));
    assert_eq!(ui.editor.navigation_order(), order);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn goto_paste_normalizes_only_hex_prefix_and_keeps_dotted_addresses() {
    let original = pe_navigation::pe32();
    let mut ui = ui(&original);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut ui, KeyCode::F(5));
    ui.paste("0x200");
    let Dialog::Input(prompt) = ui.dialog.as_ref().unwrap() else {
        panic!("Goto prompt expected")
    };
    assert_eq!(prompt.input.text(), "200");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x200));

    key(&mut ui, KeyCode::F(5));
    ui.paste(".00401000");
    let Dialog::Input(prompt) = ui.dialog.as_ref().unwrap() else {
        panic!("Goto prompt expected")
    };
    assert_eq!(prompt.input.text(), ".00401000");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x200));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn calculator_endian_reads_preserve_pending_bytes_and_modal_state() {
    let original = [0xFE, 0x80, 1, 2];
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "A5");
    key(&mut ui, KeyCode::Left);
    key(&mut ui, KeyCode::Left);
    key(&mut ui, KeyCode::Char('B'));
    let generation = ui.editor.document().generation();
    control(&mut ui, KeyCode::Char('l'));

    for (expression, expected) in [
        ("@W:le", 0x80A5_u64),
        ("@W:be", 0xA580),
        ("@w:be", (-0x5A80_i64) as u64),
        ("@D:BE", 0xA580_0102),
    ] {
        control(&mut ui, KeyCode::Char('u'));
        type_text(&mut ui, expression);
        key(&mut ui, KeyCode::Enter);
        let output = screen(&mut ui, 80, 25);
        assert!(output.contains(expression));
        assert!(output.contains(&format!(
            "Hex:{:08X}`{:08X}",
            expected >> 32,
            expected as u32
        )));
        assert!(output.contains("═ Calculator ═"));
    }
    for (expression, diagnostic, marker) in [
        ("@Q:be", "No value under cursor", 6),
        ("@W:middle", "Use :le or :be on a value tag", 8),
        ("@O:be", "Use :le or :be on a value tag", 8),
    ] {
        control(&mut ui, KeyCode::Char('u'));
        type_text(&mut ui, expression);
        key(&mut ui, KeyCode::Enter);
        let output = screen(&mut ui, 80, 25);
        assert!(output.contains(&format!("Error: {diagnostic}")));
        assert_eq!(
            output.lines().nth(11).unwrap().chars().nth(marker),
            Some('^')
        );
    }

    control(&mut ui, KeyCode::Char('u'));
    type_text(&mut ui, "@W:be");
    control(&mut ui, KeyCode::Char('e'));
    let checked = screen(&mut ui, 80, 25);
    assert!(checked.contains("Calculator [checked i64]"));
    assert!(checked.contains("Sig:42368"));
    key(&mut ui, KeyCode::F(1));
    assert!(!ui.has_input_caret());
    // Help can be scrolled without dispatching its keys to the expression.
    key(&mut ui, KeyCode::End);
    let help = screen(&mut ui, 80, 25);
    assert!(help.contains("@W:le / @W:be"));
    assert!(help.contains("Ctrl-E checks signed overflow (hiewbie)"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), checked);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((11, 10));

    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.pending_nibble, Some(0xB));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(ui.editor.document().generation(), generation);
    assert_eq!(bytes(&mut ui), [0xA5, 0x80, 1, 2]);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((14, 1));

    control(&mut ui, KeyCode::Char('l'));
    assert_eq!(screen(&mut ui, 80, 25), checked);
    key(&mut ui, KeyCode::PageUp);
    assert!(screen(&mut ui, 80, 25).contains("Calculator [checked i64]"));
    type_text(&mut ui, "1");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("═ Calculator ═"));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Char('6'));
    assert_eq!(bytes(&mut ui), [0xB6, 0x80, 1, 2]);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), [0xA5, 0x80, 1, 2]);
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(bytes(&mut ui), [0xB6, 0x80, 1, 2]);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn calculator_is_read_only_in_every_view_and_resizes_with_endian_input() {
    for mode in [ViewMode::Text, ViewMode::Hex, ViewMode::Code] {
        let mut ui = Ui::new(
            Editor::new(Document::new(MemorySource::new(vec![0x80, 0xFE])), true),
            "fixture.bin".into(),
        );
        ui.editor.dispatch(Command::SetMode(mode)).unwrap();
        control(&mut ui, KeyCode::Char('l'));
        type_text(&mut ui, "@w:be");
        key(&mut ui, KeyCode::Enter);
        for (width, height) in [(80, 25), (100, 30)] {
            let output = screen(&mut ui, width, height);
            assert!(output.contains("@w:be"));
            assert!(output.contains("Sig:-32514"));
            assert!(output.contains("Hex:FFFFFFFF`FFFF80FE"));
        }
        screen(&mut ui, 20, 4);
        screen(&mut ui, 1, 1);
        assert!(screen(&mut ui, 80, 25).contains("Sig:-32514"));
        key(&mut ui, KeyCode::Esc);
        assert_eq!(ui.editor.mode(), mode);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        assert_eq!(ui.editor.document().generation(), 0);
        assert!(!ui.editor.document().is_dirty());
        assert_eq!(bytes(&mut ui), [0x80, 0xFE]);
    }
}

#[test]
fn aarch64_code_labels_backed_data_and_restores_code_after_hex() {
    use aarch64_images::{ARM64_CODE_OFFSET, arm64_elf};
    let original = arm64_elf(true);
    let mut ui = ui(&original);
    ui.editor.dispatch(Command::GotoEntry).unwrap();
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    let code = screen(&mut ui, 120, 25);
    assert!(code.contains("adrp x1, 0x140002000 --↑2"), "{code}");
    assert!(code.contains("ldr x3, 0x140002030 --↓3"), "{code}");
    let prefetch = code.lines().find(|line| line.contains("prfm")).unwrap();
    assert!(prefetch.ends_with("0x140002050"), "{prefetch}");

    key(&mut ui, KeyCode::Char('3'));
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(
        ui.editor.cursor(),
        FileOffset::new(ARM64_CODE_OFFSET + 0x30)
    );
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(ui.editor.cursor(), FileOffset::new(ARM64_CODE_OFFSET));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[path = "assembly_tests.rs"]
mod assembly_tests;

#[path = "contract_binding_tests.rs"]
mod contract_bindings;
#[path = "dialog_inventory_tests.rs"]
pub(super) mod dialog_inventory;

#[path = "strings_tests.rs"]
mod strings_tests;

#[path = "extensions_tests.rs"]
mod extensions_tests;

/// A cartridge whose plugin maps its addresses, in one of the views.
pub(super) fn mapped_cartridge(mode: ViewMode) -> Ui<MemorySource> {
    let mut app = ui(&nes_images::homebrew());
    extensions_tests::load(
        &mut app,
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../plugins/nes-cartridge/nes-cartridge.hxe"),
    );
    key(&mut app, KeyCode::Esc);
    app.dispatch(Command::SetMode(mode));
    app.editor.refresh_analysis();
    app
}

#[path = "hem_tests.rs"]
mod hem_tests;

#[path = "crypt_trace_tests.rs"]
mod crypt_trace_tests;
#[path = "f11_catalog_tests.rs"]
mod f11_catalog_tests;
#[path = "fk_help_tests.rs"]
pub(super) mod fk_help_tests;
#[path = "fk_integer_tests.rs"]
mod fk_integer_tests;
#[path = "fk_prompt_tests.rs"]
mod fk_prompt_tests;
#[path = "hex_clipboard_tests.rs"]
mod hex_clipboard_tests;
#[path = "installed_plugin_tests.rs"]
mod installed_plugin_tests;
#[path = "pending_tests.rs"]
mod pending_tests;
#[path = "pixel_view_tests.rs"]
mod pixel_view_tests;
#[path = "replace_run_tests.rs"]
mod replace_run_tests;
#[path = "replace_spill_tests.rs"]
mod replace_spill_tests;
#[path = "replace_window_tests.rs"]
mod replace_window_tests;
#[path = "saved_undo_tests.rs"]
mod saved_undo_tests;
#[path = "window_key_tests.rs"]
mod window_key_tests;

#[path = "native_encoding_tests.rs"]
mod native_encoding_tests;

#[path = "block_xor_tests.rs"]
mod block_xor_tests;
#[path = "compare_tests.rs"]
mod compare_tests;
#[path = "parser_fields_tests.rs"]
mod parser_fields_tests;
#[path = "patches_tests.rs"]
mod patches_tests;

#[path = "hex_rows_tests.rs"]
mod hex_rows_tests;
#[path = "license_tests.rs"]
mod license_tests;
#[path = "list_form_tests.rs"]
mod list_form_tests;
#[path = "movement_tests.rs"]
mod movement_tests;

#[test]
fn display_base_shifts_hex_decode_and_interactive_goto() {
    let original = [0xeb, 4, 0x90, 0x90, 0x90, 0x90, 0xc3, 0x90];
    let mut ui = ui(&original);
    control(&mut ui, KeyCode::F(5));
    assert!(!ui.has_input_caret());
    let prompt = screen(&mut ui, 80, 25);
    assert!(prompt.contains("╔") && prompt.contains(" Base "));
    assert!(prompt.contains("+00000000"));
    assert!(prompt.lines().last().unwrap().contains("5This"));
    type_text(&mut ui, "100");
    assert!(ui.has_input_caret());
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    let hex = screen(&mut ui, 80, 25);
    assert!(hex.lines().next().unwrap().contains("+00000100"));
    assert!(hex.contains("00000100:  EB 04"));
    key(&mut ui, KeyCode::Enter);
    let code = screen(&mut ui, 80, 25);
    assert!(code.contains("00000100: EB04"), "{code}");
    assert!(code.contains("000000106 --↓1"), "{code}");
    key(&mut ui, KeyCode::Char('1'));
    assert_eq!(ui.editor.cursor().get(), 6);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 0);

    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "106");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 6);
    control(&mut ui, KeyCode::Char('x'));
    control(&mut ui, KeyCode::Char('x'));
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.display_base().delta(), -6);
    assert_eq!(ui.editor.cursor().get(), 6);
    let anchored = screen(&mut ui, 80, 25);
    assert!(anchored.lines().next().unwrap().contains("00000000"));
    assert!(anchored.contains("-00000006: EB04"), "{anchored}");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    let text = screen(&mut ui, 80, 25);
    let title = text.lines().next().unwrap();
    assert!(title.contains("-00000006"), "{title}");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor(), FileOffset::new(6));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn display_base_uses_file_offsets_for_pe_rows_and_preserves_dotted_goto() {
    let mut ui = code_at_entry();
    let original = bytes(&mut ui);
    assert_eq!(ui.editor.cursor().get(), 0x200);
    control(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "100");
    key(&mut ui, KeyCode::Enter);
    let decode = screen(&mut ui, 80, 25);
    assert!(
        decode
            .lines()
            .next()
            .unwrap()
            .contains("PE++00000000`00000300")
    );
    assert!(decode.contains("00000300: EB04"), "{decode}");
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, ".140001006");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x206);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "300");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x200);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 0x206);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn read_block_help_runs_prevblk_only_when_the_previous_mark_exists() {
    let fixture = b"ABCD";
    for previous in [None, Some(std::path::Path::new("prior.bin"))] {
        let open = |ui: &mut Ui<MemorySource>| {
            ui.dialog = Some(Dialog::BlockRead(BlockRead::new(
                FileOffset::new(1),
                true,
                previous,
            )));
            type_text(ui, "draft.bin");
        };
        let mut direct = ui(fixture);
        let mut fallback = ui(fixture);
        open(&mut direct);
        open(&mut fallback);
        let form = screen(&mut fallback, 80, 25);
        assert_eq!(
            form.lines().last().unwrap().contains("2PrevBlk"),
            previous.is_some()
        );
        key(&mut fallback, KeyCode::F(1));
        let help = screen(&mut fallback, 100, 25);
        assert!(help.contains("F2       - PrevBlk"));
        fallback.paste(" \r\u{1b}[21~");
        assert_eq!(screen(&mut fallback, 100, 25), help);
        let action = key(&mut direct, KeyCode::F(2));
        if previous.is_some() {
            assert!(matches!(action, UiAction::ReviewBlockImport(_)));
            assert_eq!(key(&mut fallback, KeyCode::Char(' ')), action);
            assert_eq!(screen(&mut fallback, 80, 25), screen(&mut direct, 80, 25));
        } else {
            assert!(help.contains("No completed mark from the previous file"));
            assert_eq!(key(&mut fallback, KeyCode::Char(' ')), UiAction::Continue);
            assert_eq!(screen(&mut fallback, 100, 25), help);
            key(&mut fallback, KeyCode::Esc);
            assert_eq!(screen(&mut fallback, 80, 25), form);
            assert!(
                screen(&mut direct, 80, 25).contains("No completed mark from the previous file")
            );
        }
        assert_eq!(bytes(&mut fallback), fixture);
        assert!(!fallback.editor.is_editing());
    }
}

#[test]
fn display_base_help_runs_the_this_binding_for_each_input_state() {
    let fixture = b"ABCD";
    for (draft, modifiers) in [("", KeyModifiers::NONE), ("*95", KeyModifiers::CONTROL)] {
        let mut direct = ui(fixture);
        let mut fallback = ui(fixture);
        let mut legacy = ui(fixture);
        for ui in [&mut direct, &mut fallback, &mut legacy] {
            ui.dispatch(Command::Goto(FileOffset::new(2)));
            control(ui, KeyCode::F(5));
            type_text(ui, draft);
            key(ui, KeyCode::Left);
        }
        let before = screen(&mut fallback, 80, 25);
        assert!(before.lines().last().unwrap().contains("1Help"));
        assert_eq!(
            before.lines().last().unwrap().contains("5This"),
            draft.is_empty()
        );
        fallback.update_held_modifiers(KeyModifiers::CONTROL, true);
        let control_footer = screen(&mut fallback, 80, 25);
        let control_footer = control_footer.lines().last().unwrap();
        assert!(control_footer.contains("5This"));
        assert!(!control_footer.contains("1Help"));
        fallback.update_held_modifiers(KeyModifiers::NONE, false);

        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        terminal.draw(|frame| fallback.render(frame)).unwrap();
        let caret = terminal.get_cursor_position().unwrap();
        key(&mut fallback, KeyCode::F(1));
        let help = screen(&mut fallback, 80, 25);
        assert!(help.contains("[Base]"));
        assert!(help.contains("Ctrl-F5  - This"));
        fallback.paste(" \r\u{1b}[21~");
        assert_eq!(screen(&mut fallback, 80, 25), help);
        key(&mut fallback, KeyCode::Esc);
        assert_eq!(screen(&mut fallback, 80, 25), before);
        terminal.draw(|frame| fallback.render(frame)).unwrap();
        assert_eq!(terminal.get_cursor_position().unwrap(), caret);
        control(&mut fallback, KeyCode::Char('g'));
        assert_eq!(screen(&mut fallback, 80, 25), help);
        assert_eq!(
            key(&mut fallback, KeyCode::Char(' ')),
            direct.key(KeyEvent::new(KeyCode::F(5), modifiers))
        );
        control(&mut legacy, KeyCode::Char('x'));
        assert_eq!(screen(&mut fallback, 80, 25), screen(&mut direct, 80, 25));
        assert_eq!(screen(&mut fallback, 80, 25), screen(&mut legacy, 80, 25));
        assert_eq!(fallback.editor.display_base().delta(), -2);
        assert_eq!(fallback.editor.cursor(), FileOffset::new(2));
        assert_eq!(bytes(&mut fallback), fixture);
        assert!(!fallback.editor.document().is_dirty());

        for ui in [&mut direct, &mut fallback, &mut legacy] {
            control(ui, KeyCode::Char('x'));
            key(ui, KeyCode::Up);
            key(ui, KeyCode::Enter);
            assert_eq!(ui.editor.display_base().delta(), -2);
            assert_eq!(ui.editor.cursor(), FileOffset::new(2));
        }
    }
}

#[test]
fn display_base_rejects_bad_input_preserves_caret_geometry_and_can_reset() {
    let original = [0x90; 64];
    let mut ui = ui(&original);
    control(&mut ui, KeyCode::Char('x'));
    type_text(&mut ui, "-10");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.display_base().delta(), -16);
    assert!(screen(&mut ui, 80, 25).contains("-00000010:  90"));
    control(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "*xyz");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.has_input_caret());
    let invalid = screen(&mut ui, 80, 25);
    assert!(invalid.contains("expected hexadecimal"), "{invalid}");
    let (line, column) = invalid
        .lines()
        .enumerate()
        .find_map(|(line, text)| {
            let before = text.split_once("*xyz")?.0;
            Some((line as u16, before.chars().count() as u16))
        })
        .unwrap();
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal
        .backend_mut()
        .assert_cursor_position((column + 4, line));
    control(&mut ui, KeyCode::Char('g'));
    assert!(screen(&mut ui, 80, 25).contains("[Base]"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), invalid);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal
        .backend_mut()
        .assert_cursor_position((column + 4, line));
    assert!(!screen(&mut ui, 2, 2).contains('\x1b'));
    key(&mut ui, KeyCode::Esc);
    assert!(!ui.has_input_caret());
    assert!(ui.dialog.is_some());
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.display_base().delta(), -16);
    control(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "FFFFFFFFFFFFFFFF");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Right);
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .next()
            .unwrap()
            .contains("!????????`????????")
    );
    control(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "0");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.display_base().delta(), 0);
    assert!(screen(&mut ui, 80, 25).contains("00000000:  90"));
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn pe64_base_opens_with_wide_zero_presets_and_keeps_glyphs_under_the_shadow() {
    use ratatui::style::Color;

    let original = pe_fixture();
    let mut ui = ui(&original);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let before = terminal.backend().buffer().clone();
    control(&mut ui, KeyCode::F(5));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let cells = terminal.backend().buffer();
    let row = |y, first, last| {
        (first..last)
            .map(|x| cells[(x, y)].symbol())
            .collect::<String>()
    };
    assert_eq!(row(7, 50, 53), "[x]");
    assert_eq!(row(8, 28, 51), "╔═══════ Base ════════╗");
    for y in 9..17 {
        assert_eq!(row(y, 30, 48), "+00000000`00000000");
    }
    assert_eq!(
        (cells[(30, 9)].fg, cells[(30, 9)].bg),
        (Color::White, Color::Black)
    );
    assert_eq!(
        (cells[(30, 10)].fg, cells[(30, 10)].bg),
        (Color::Blue, Color::Cyan)
    );
    assert_eq!(cells[(53, 8)].symbol(), before[(53, 8)].symbol());
    assert_eq!(
        (cells[(53, 8)].fg, cells[(53, 8)].bg),
        (Color::Cyan, Color::Black)
    );
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn display_base_preset_cells_and_resolved_anchor_survive_mode_switches() {
    use ratatui::crossterm::event::{MouseButton, MouseEventKind};
    use ratatui::style::Color;

    let original = [0x90; 64];
    let mut ui = ui(&original);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    control(&mut ui, KeyCode::F(5));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let cells = terminal.backend().buffer();
    assert_eq!(cells[(31, 7)].bg, Color::Cyan);
    assert_eq!(cells[(33, 8)].symbol(), "╔");
    assert_eq!(cells[(46, 17)].symbol(), "╝");
    assert_eq!(cells[(46, 7)].symbol(), "[");
    assert_eq!(cells[(47, 7)].symbol(), "x");
    assert_eq!(cells[(48, 7)].symbol(), "]");
    assert_eq!(cells[(49, 8)].bg, Color::Black);
    assert_eq!(cells[(35, 9)].fg, Color::White);
    assert_eq!(cells[(44, 9)].bg, Color::Black);
    assert_eq!(cells[(35, 10)].fg, Color::Blue);

    pointer(&mut ui, MouseEventKind::Down(MouseButton::Left), 47, 7);
    pointer(&mut ui, MouseEventKind::Up(MouseButton::Left), 47, 7);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.display_base().delta(), 0);
    ui.dispatch(Command::Goto(FileOffset::new(0x10)));
    control(&mut ui, KeyCode::F(5));
    ui.paste("*95");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.display_base().delta(), 0x85);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    ui.dispatch(Command::Goto(FileOffset::new(0x20)));
    control(&mut ui, KeyCode::F(5));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let cells = terminal.backend().buffer();
    assert_eq!(cells[(35, 9)].fg, Color::Blue);
    assert_eq!(cells[(35, 10)].fg, Color::White);
    assert!(screen(&mut ui, 80, 25).contains("+00000085"));

    key(&mut ui, KeyCode::F(5));
    assert_eq!(ui.editor.display_base().delta(), -0x20);
    control(&mut ui, KeyCode::F(5));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    pointer(&mut ui, MouseEventKind::ScrollUp, 35, 10);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.backend().buffer()[(35, 10)].fg, Color::White);
    assert_eq!(ui.editor.display_base().delta(), -0x20);

    let now = Instant::now();
    for _ in 0..2 {
        for kind in [
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            ui.base_mouse(
                ratatui::crossterm::event::MouseEvent {
                    kind,
                    column: 35,
                    row: 9,
                    modifiers: KeyModifiers::NONE,
                },
                now,
            );
        }
    }
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.display_base().delta(), 0x85);
    assert_eq!(ui.editor.cursor().get(), 0x20);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());

    let mut next = self::ui(&[0x90; 64]);
    control(&mut next, KeyCode::F(5));
    let frame = screen(&mut next, 80, 25);
    assert!(!frame.contains("+00000085"));
    assert_eq!(next.editor.display_base().delta(), 0);
}

#[test]
fn jump_table_controls_decode_cells_input_and_contextual_help() {
    let original = [
        0xeb, 6, 0xeb, 6, 0xeb, 6, 0xcc, 0xcc, 0xc3, 0xcc, 0xc3, 0xcc, 0xc3,
    ];
    let mut ui = ui(&original);
    ui.editor.set_jump_table("ZQS".parse().unwrap());
    key(&mut ui, KeyCode::Enter);
    let code = screen(&mut ui, 80, 25);
    assert!(code.contains("--↓Q"), "{code}");
    assert!(code.contains("--↓S"), "{code}");
    assert!(!code.contains("--↓1") && !code.contains("--↓3"), "{code}");
    let incoming = code
        .lines()
        .find(|line| line.contains("00000008:"))
        .unwrap();
    assert!(incoming.contains("Qret"), "{incoming}");

    key(&mut ui, KeyCode::Char('Ы'));
    assert_eq!(ui.editor.cursor().get(), 10);
    key(&mut ui, KeyCode::Char('0'));
    assert_eq!(ui.editor.cursor().get(), 10);
    key(&mut ui, KeyCode::Char('z'));
    assert_eq!(ui.editor.cursor().get(), 0);
    key(&mut ui, KeyCode::Char('q'));
    assert_eq!(ui.editor.cursor().get(), 8);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 0);

    key(&mut ui, KeyCode::F(1));
    let mut help = String::new();
    for _ in 0..8 {
        help.push_str(&screen(&mut ui, 100, 25));
        key(&mut ui, KeyCode::PageDown);
    }
    for (label, text) in [
        ("QS ", "Follow a displayed destination label"),
        ("Z ", "Return from a reference or branch"),
    ] {
        assert!(
            help.lines()
                .any(|line| line.contains(label) && line.contains(text)),
            "Help of Decode has the configured {label}"
        );
    }
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn jump_table_can_reassign_zero_and_return_from_a_mapped_data_operand() {
    let mut original = pe_fixture();
    original[0x200..0x207].copy_from_slice(&[0x4c, 0x8b, 0x0d, 10, 0, 0, 0]);
    original[0x211] = 0x5a;
    let mut ui = ui(&original);
    ui.editor.set_jump_table("Z0".parse().unwrap());
    ui.editor.dispatch(Command::GotoEntry).unwrap();
    key(&mut ui, KeyCode::Enter);
    let before = screen(&mut ui, 120, 25);
    assert!(before.contains("--↓0"));

    key(&mut ui, KeyCode::Char('0'));
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor().get(), 0x211);
    key(&mut ui, KeyCode::Char('0'));
    assert_eq!(ui.editor.cursor().get(), 0x211);
    key(&mut ui, KeyCode::Char('Z'));
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(ui.editor.cursor().get(), 0x200);
    assert_eq!(screen(&mut ui, 120, 25), before);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn navigation_return_recovers_the_previous_hex_cells_and_edit_backspace() {
    let mut fixture = vec![0x90; 0x900];
    fixture[0x738..0x73a].copy_from_slice(&[0xe7, 0x4b]);
    let mut ui = ui(&fixture);
    ui.top = 0x200;
    ui.dispatch(Command::Goto(FileOffset::new(0x24a)));
    let before = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "600");
    key(&mut ui, KeyCode::Enter);
    screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "E74B");
    key(&mut ui, KeyCode::Enter);
    ui.advance_search();
    assert_eq!(ui.editor.cursor().get(), 0x738);
    let match_frame = screen(&mut ui, 80, 25);
    let match_top = ui.top;
    key(&mut ui, KeyCode::F(4));
    key(&mut ui, KeyCode::F(3));
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 0x738);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.top, match_top);
    assert_eq!(screen(&mut ui, 80, 25), match_frame);

    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, ".99999999");
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(ui.dialog, Some(Dialog::Input(_))));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(5));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 0x24a);
    assert_eq!(ui.top, 0x200);
    assert_eq!(screen(&mut ui, 80, 25), before);

    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "40");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "b7");
    assert!(ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 0x40);
    assert!(ui.editor.is_editing());
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(bytes(&mut ui), fixture);
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 0x40);
    assert_eq!(bytes(&mut ui), fixture);
}

#[test]
fn navigation_return_keeps_the_current_base_and_address_presentation() {
    use crate::startup::{FileStartup, InitialPosition};

    let source = pe_fixture();
    for raw_at_start in [false, true] {
        let mut ui = ui(&source);
        let startup = FileStartup {
            mode: Some(ViewMode::Hex),
            position: InitialPosition::Entry,
            ..FileStartup::default()
        };
        startup.apply(&mut ui.editor).unwrap();
        ui.apply_startup_viewport(&startup, Rect::new(0, 0, 80, 25));
        if raw_at_start {
            ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::ALT));
        }
        let entry = screen(&mut ui, 80, 25);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0x200));
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(screen(&mut ui, 80, 25), entry);

        key(&mut ui, KeyCode::F(5));
        type_text(&mut ui, ".140001020");
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0x220));
        control(&mut ui, KeyCode::F(5));
        type_text(&mut ui, "100");
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.display_base().delta(), 0x100);
        assert!(ui.editor.shows_file_offsets());
        if raw_at_start {
            ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::ALT));
        }

        for _ in 0..2 {
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor(), FileOffset::new(0x200));
            assert_eq!(ui.editor.shows_file_offsets(), !raw_at_start);
            let address = if raw_at_start {
                ".00000001`40001000"
            } else {
                "+00000000`00000300"
            };
            let frame = screen(&mut ui, 80, 25);
            assert!(frame.lines().next().unwrap().contains(address));
        }
        if raw_at_start {
            ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::ALT));
            assert_eq!(ui.editor.display_base().delta(), 0x100);
            assert!(ui.editor.shows_file_offsets());
        }
        assert_eq!(bytes(&mut ui), source);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn global_switch_temporarily_hides_base_but_goto_retains_it() {
    let source = pe_fixture();
    let mut ui = ui(&source);
    ui.dispatch(Command::Goto(FileOffset::new(0x200)));
    let set_base = |ui: &mut Ui<MemorySource>, text| {
        control(ui, KeyCode::F(5));
        type_text(ui, text);
        key(ui, KeyCode::Enter);
    };
    let global = KeyEvent::new(KeyCode::F(1), KeyModifiers::ALT);
    let check_title = |ui: &mut Ui<MemorySource>, text| {
        assert!(screen(ui, 100, 35).lines().next().unwrap().contains(text));
    };

    set_base(&mut ui, "100");
    check_title(&mut ui, "+00000000`00000300");
    ui.key(global);
    check_title(&mut ui, ".00000001`40001000");
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "210");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x110);
    check_title(&mut ui, ".00000001`40000110");
    ui.key(global);
    check_title(&mut ui, "+00000000`00000210");
    ui.key(global);
    set_base(&mut ui, "0");
    check_title(&mut ui, "00000000`00000110");
    ui.key(global);
    check_title(&mut ui, ".00000001`40000110");
    assert!(!ui.editor.decode_context().raw);
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn hex_search_centers_even_when_the_hit_is_already_visible() {
    for (width, height, start, hit, top, other) in [
        (80, 25, 0, 0xC1, 0, false),
        (80, 25, 0, 0x12C, 0x70, false),
        (100, 35, 0, 0x1C0, 0xB0, false),
        (80, 25, 0x400, 0x405, 0x340, false),
        (80, 25, 0x400, 0x4D1, 0x410, false),
        (80, 25, 0x400, 0x405, 0x340, true),
    ] {
        let mut source = [0x58; 0x800];
        source[hit] = 0x81;
        let mut ui = ui(&source);
        ui.dispatch(Command::Goto(FileOffset::new(start)));
        ui.top = start;
        screen(&mut ui, width, height);
        if other {
            control(&mut ui, KeyCode::F(7));
        } else {
            key(&mut ui, KeyCode::F(7));
            type_text(&mut ui, "81");
            key(&mut ui, KeyCode::Enter);
        }
        ui.advance_search();
        let found = screen(&mut ui, width, height);
        assert_eq!(ui.editor.cursor(), FileOffset::new(hit as u64));
        assert_eq!(ui.top, top);
        assert!(
            found
                .lines()
                .nth(1)
                .unwrap()
                .contains(&format!("{top:08X}:"))
        );
        key(&mut ui, KeyCode::Backspace);
        if other {
            assert_eq!(ui.editor.cursor(), FileOffset::new(start));
            assert_eq!(ui.top, start);
        } else {
            assert_eq!(screen(&mut ui, width, height), found);
        }
        assert_eq!(bytes(&mut ui), source);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn navigation_return_restores_text_horizontal_scroll() {
    let source = b"0123456789ABCDEFGHIJ\r\n".repeat(16);
    let mut ui = ui(&source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut ui, 80, 25);
    if ui.text.horizontal().is_none() {
        key(&mut ui, KeyCode::F(2));
    }
    for _ in 0..5 {
        key(&mut ui, KeyCode::Right);
    }
    let before = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "30");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    assert_eq!(ui.editor.cursor().get(), 0);
    assert_eq!(ui.text.horizontal(), Some(5));
    assert_eq!(screen(&mut ui, 80, 25), before);
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn navigation_return_rebuilds_the_saved_decode_window() {
    let source = [0x83, 0xc0, 1].repeat(0x300);
    let mut ui = ui(&source);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::Goto(FileOffset::new(0x21c)));
    ui.top = 0x210;
    let before = screen(&mut ui, 80, 25);
    assert!(before.contains("00000210: 83C001"));
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "600");
    key(&mut ui, KeyCode::Enter);
    let moved = screen(&mut ui, 80, 25);
    assert_ne!(moved, before);
    key(&mut ui, KeyCode::F(4));
    key(&mut ui, KeyCode::F(2));
    assert_eq!(ui.editor.mode(), ViewMode::Hex);

    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(ui.editor.cursor().get(), 0x21c);
    assert_eq!(ui.top, 0x210);
    assert_eq!(screen(&mut ui, 80, 25), before);
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn pe_section_goto_keeps_the_viewport_on_rejection() {
    let original = pe_navigation::pe32();
    let mut ui = ui(&original);
    let start = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "..20");
    key(&mut ui, KeyCode::Enter);
    assert!(!ui.has_input_caret());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert!(screen(&mut ui, 80, 25).contains("outside a backed PE section"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.has_input_caret());
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), start);

    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, ".401001");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x201);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "..20");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x220);
    assert!(ui.dialog.is_none());
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .next()
            .unwrap()
            .contains(".00401020")
    );
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert!(screen(&mut ui, 80, 25).contains("EB04"));
    control(&mut ui, KeyCode::Char('g'));
    type_text(&mut ui, "..200");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x220);
    assert!(screen(&mut ui, 80, 25).contains("zero-fill memory"));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::PageUp);
    type_text(&mut ui, ".402010");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x410);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "..20");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x420);
    assert!(ui.dialog.is_none());
    assert_eq!(bytes(&mut ui), original);
    assert_eq!(ui.editor.document().generation(), 0);
}

#[test]
fn large_block_copy_can_cancel_after_a_bounded_step_then_commit_once() {
    let chunk = hiewbie_core::MAX_READ_BYTES;
    let total = chunk + 4;
    let destination = chunk * 2;
    let mut input = vec![0x11; destination + total];
    input[..total].fill(0xA5);
    let mut ui = ui(&input);
    key(&mut ui, KeyCode::Char('*'));
    ui.dispatch(Command::Goto(FileOffset::new((total - 1) as u64)));
    key(&mut ui, KeyCode::Char('*'));
    ui.dispatch(Command::Goto(FileOffset::new(destination as u64)));
    let selection = ui.editor.block_selection();
    let copy = |ui: &mut Ui<MemorySource>| {
        ui.key(KeyEvent::new(KeyCode::F(5), KeyModifiers::SHIFT));
        key(ui, KeyCode::Char('y'));
    };

    copy(&mut ui);
    assert!(!ui.editor.check_block_transfer().unwrap());
    assert_eq!(
        ui.editor.block_transfer_position(),
        Some((chunk as u64, total as u64))
    );
    assert!(screen(&mut ui, 80, 25).contains(&format!("{chunk} / {total} bytes")));
    assert!(!ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::Right);
    assert_eq!(ui.editor.cursor().get(), destination as u64);
    key(&mut ui, KeyCode::Esc);
    assert!(ui.editor.block_transfer_position().is_none());
    assert_eq!(ui.editor.block_selection(), selection);
    assert!(!ui.editor.document().is_dirty());

    copy(&mut ui);
    assert!(!ui.editor.check_block_transfer().unwrap());
    assert!(ui.editor.check_block_transfer().unwrap());
    ui.publish_transfer();
    assert!(ui.editor.block_transfer_position().is_none());
    assert!(ui.editor.is_editing());
    let tail = FileOffset::new((destination + chunk - 1) as u64);
    let mut observed = [0; 5];
    ui.editor
        .document_mut()
        .read_at(tail, &mut observed)
        .unwrap();
    assert_eq!(observed, [0xA5; 5]);
    control(&mut ui, KeyCode::Char('z'));
    assert!(!ui.editor.document().is_dirty());
    ui.editor
        .document_mut()
        .read_at(tail, &mut observed)
        .unwrap();
    assert_eq!(observed, [0x11; 5]);
}

#[test]
fn block_fill_draws_the_reference_frame_focus_and_shadow() {
    use ratatui::style::Color;

    let mut ui = ui(b"012345");
    ui.dispatch(Command::SelectWholeBlock);
    ui.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT));
    assert!(ui.has_input_caret());
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap(), (13, 13).into());
    let buffer = terminal.backend().buffer();
    for (x, y, symbol) in [
        (4, 10, "╔"),
        (74, 10, "╗"),
        (4, 14, "╚"),
        (74, 14, "╝"),
        (74, 9, "["),
    ] {
        assert_eq!(buffer[(x, y)].symbol(), symbol);
    }
    assert_eq!(buffer[(78, 15)].bg, Color::Black);
    assert_eq!(buffer[(13, 11)].bg, Color::Gray);
    assert_eq!(buffer[(13, 13)].bg, Color::Cyan);

    type_text(&mut ui, "A B1");
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap(), (17, 13).into());
    assert!(screen(&mut ui, 80, 25).contains("Hex: AB 10 ░"));
    key(&mut ui, KeyCode::Tab);
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap(), (14, 11).into());
    assert_eq!(terminal.backend().buffer()[(13, 11)].bg, Color::Cyan);
    assert_eq!(terminal.backend().buffer()[(13, 13)].bg, Color::Gray);

    key(&mut ui, KeyCode::Enter);
    assert!(!ui.has_input_caret());
    assert!(ui.editor.check_block_fill().unwrap());
    ui.publish_fill();
    assert_eq!(bytes(&mut ui), [0xAB, 0x10, 0xAB, 0x10, 0xAB, 0x10]);
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), b"012345");
}

#[test]
fn edit_help_runs_xor_actions_through_the_active_function_bindings() {
    use dialog_inventory::{help_binding_index, select_help_binding};

    fn choose_xor(app: &mut Ui<MemorySource>, modifiers: KeyModifiers) -> UiAction {
        control(app, KeyCode::Char('/'));
        let event = KeyEvent::new(KeyCode::F(8), modifiers);
        let row = help_binding_index(app.active_help().expect("Edit Help is open"), event);
        let mut action = UiAction::Continue;
        select_help_binding(row, |code| action = key(app, code));
        action
    }

    let original = [0x00, 0x01, 0x7f, 0x80, 0xaa, 0x55, 0xfe, 0xff];
    let edited = [0x00, 0x01, 0x7f, 0xd1, 0xf0, 0x55, 0xfe, 0xff];
    for mode in [ViewMode::Hex, ViewMode::Code] {
        let mut direct = ui(&original);
        let mut via_help = ui(&original);
        for app in [&mut direct, &mut via_help] {
            app.dispatch(Command::SetMode(mode));
            app.dispatch(Command::Goto(FileOffset::new(3)));
            key(app, KeyCode::F(3));
        }
        assert_eq!(
            choose_xor(&mut via_help, KeyModifiers::NONE),
            key(&mut direct, KeyCode::F(8))
        );
        for app in [&mut direct, &mut via_help] {
            assert!(screen(app, 80, 25).contains("XOR string"));
            type_text(app, "QZ");
            key(app, KeyCode::Enter);
            assert_eq!(bytes(app), original);
            assert!(!app.editor.document().is_dirty());
        }
        assert_eq!(
            choose_xor(&mut via_help, KeyModifiers::NONE),
            key(&mut direct, KeyCode::F(8))
        );
        assert_eq!(
            choose_xor(&mut via_help, KeyModifiers::CONTROL),
            control(&mut direct, KeyCode::F(8))
        );
        assert_eq!(screen(&mut via_help, 80, 25), screen(&mut direct, 80, 25));
        assert!(screen(&mut via_help, 80, 25).contains("Hex: 51 5A"));
        for app in [&mut direct, &mut via_help] {
            key(app, KeyCode::Esc);
            assert_eq!(bytes(app), edited);
            assert_eq!(app.editor.cursor(), FileOffset::new(5));
            assert!(app.editor.is_editing());
            app.dispatch(Command::Goto(FileOffset::new(7)));
        }
        assert_eq!(
            choose_xor(&mut via_help, KeyModifiers::NONE),
            key(&mut direct, KeyCode::F(8))
        );
        assert_eq!(via_help.message, direct.message);
        assert_eq!(bytes(&mut via_help), edited);
        assert_eq!(via_help.editor.cursor(), FileOffset::new(7));
        key(&mut via_help, KeyCode::Esc);
        assert_eq!(bytes(&mut via_help), original);
    }
}

#[test]
fn xor_applies_at_the_cursor_outside_a_reverse_mark_in_hex_and_decode() {
    let source = [0x00, 0x01, 0x7f, 0x80, 0xaa, 0x55, 0xfe, 0xff];
    let expected = [0x00, 0x01, 0x7f, 0xd1, 0xf0, 0x55, 0xfe, 0xff];
    for mode in [ViewMode::Hex, ViewMode::Code] {
        let mut view = ui(&source);
        view.dispatch(Command::SetMode(mode));
        view.dispatch(Command::Goto(FileOffset::new(1)));
        view.dispatch(Command::ToggleBlock);
        view.dispatch(Command::Move(-1));
        view.dispatch(Command::ToggleBlock);
        let mark = view.editor.block_selection().unwrap();
        view.dispatch(Command::Goto(FileOffset::new(3)));
        key(&mut view, KeyCode::F(3));
        control(&mut view, KeyCode::F(8));
        type_text(&mut view, "QZ");
        key(&mut view, KeyCode::Enter);
        assert_eq!(bytes(&mut view), source);
        assert!(!view.editor.document().is_dirty());
        key(&mut view, KeyCode::F(8));
        assert_eq!(bytes(&mut view), expected);
        assert_eq!(view.editor.cursor(), FileOffset::new(5));
        assert_eq!(view.editor.block_selection(), Some(mark));
        assert!(view.editor.document().is_dirty());
        control(&mut view, KeyCode::Char('z'));
        assert_eq!(bytes(&mut view), source);
        assert!(!view.editor.document().is_dirty());
        control(&mut view, KeyCode::Char('y'));
        assert_eq!(bytes(&mut view), expected);
        view.dispatch(Command::Goto(FileOffset::new(7)));
        let revision = view.editor.document().generation();
        key(&mut view, KeyCode::F(8));
        assert_eq!(view.editor.document().generation(), revision);
        assert_eq!(view.editor.cursor(), FileOffset::new(7));
        assert_eq!(view.editor.block_selection(), Some(mark));
        assert_eq!(bytes(&mut view), expected);
        key(&mut view, KeyCode::Esc);
        assert_unchanged(&mut view, &source);
    }
}

#[test]
fn xor_pattern_acceptance_and_repeat_preserve_the_mark_and_edit_transaction() {
    let original = [0x00, 0x01, 0x7f, 0x80, 0xaa, 0x55, 0xfe, 0xff];
    let mut ui = ui(&original);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::SelectFileBlock(FileRange {
        offset: FileOffset::new(0),
        len: 4,
    }));
    ui.dispatch(Command::Goto(FileOffset::new(3)));
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Right);
    let mark = ui.editor.block_selection();
    assert!(ui.hex_caret_on_low_digit());

    key(&mut ui, KeyCode::F(8));
    let frame = screen(&mut ui, 80, 25);
    assert!(frame.contains("XOR string"));
    assert!(frame.lines().last().unwrap().contains("7Asm"));
    type_text(&mut ui, "QZ");
    assert!(screen(&mut ui, 80, 25).contains("Hex: 51 5A"));
    let typed = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(1));
    assert_eq!(screen(&mut ui, 80, 25), typed);
    control(&mut ui, KeyCode::Char('g'));
    assert!(screen(&mut ui, 80, 25).contains("[XOR string]"));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), original);
    assert!(ui.hex_caret_on_low_digit());
    assert!(!ui.editor.document().is_dirty());

    key(&mut ui, KeyCode::F(8));
    assert_eq!(
        bytes(&mut ui),
        [0x00, 0x01, 0x7f, 0xd1, 0xf0, 0x55, 0xfe, 0xff]
    );
    assert!(ui.hex_caret_on_low_digit());
    assert_eq!(ui.editor.cursor(), FileOffset::new(5));
    assert_eq!(ui.editor.block_selection(), mark);
    key(&mut ui, KeyCode::F(8));
    assert_eq!(
        bytes(&mut ui),
        [0x00, 0x01, 0x7f, 0xd1, 0xf0, 0x04, 0xa4, 0xff]
    );
    assert_eq!(ui.editor.cursor(), FileOffset::new(7));
    ui.dispatch(Command::Goto(FileOffset::new(7)));
    type_text(&mut ui, "B");
    assert_eq!(ui.pending_nibble, Some(0xb));
    let before = bytes(&mut ui);
    let generation = ui.editor.document().generation();
    key(&mut ui, KeyCode::F(8));
    assert_eq!(ui.pending_nibble, Some(0xb));
    assert_eq!(ui.editor.document().generation(), generation);
    assert_eq!(bytes(&mut ui), before);
    assert_eq!(ui.editor.cursor(), FileOffset::new(7));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.is_editing());
}

/// HIEW 8.63 draws the XOR string frame at 10,5 70×5 on 80×25 and at
/// 15,15 70×5 on 100×35, centers the caption and leaves F1 blank.
#[test]
fn xor_string_window_matches_hiew_geometry() {
    let panel = (Color::Black, Color::Gray);
    let active = (Color::White, Color::Cyan);
    for (width, height, x, y) in [(80, 25, 5, 10), (100, 35, 15, 15)] {
        let mut ui = ui(b"Line 00 abcdefgh");
        key(&mut ui, KeyCode::F(3));
        key(&mut ui, KeyCode::F(8));
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let cells = terminal.backend().buffer().clone();
        let colors = |x: u16, y: u16| (cells[(x, y)].fg, cells[(x, y)].bg);
        assert_eq!(cell_text(&cells, x + 69, x + 71, y - 1), "[x]");
        assert_eq!(colors(x + 69, y - 1), (Color::DarkGray, Color::Gray));
        assert_eq!(
            cell_text(&cells, x, x + 69, y),
            format!("╔{0} XOR string {0}╗", "═".repeat(28))
        );
        assert_eq!(
            cell_text(&cells, x, x + 69, y + 1),
            format!("║ ASCII: {}{}║", "░".repeat(20), " ".repeat(40))
        );
        assert_eq!(
            cell_text(&cells, x, x + 69, y + 2),
            format!("║{}║", " ".repeat(68))
        );
        assert_eq!(
            cell_text(&cells, x, x + 69, y + 3),
            format!("║   Hex: {}║", "░".repeat(60))
        );
        assert_eq!(
            cell_text(&cells, x, x + 69, y + 4),
            format!("╚{}╝", "═".repeat(68))
        );
        for column in x + 9..x + 29 {
            assert_eq!(colors(column, y + 1), active);
        }
        assert_eq!(colors(x + 29, y + 1), panel);
        for column in x + 9..x + 69 {
            assert_eq!(colors(column, y + 3), panel);
        }
        assert_eq!(cells[(x + 72, y)].bg, Color::Black);
        assert_eq!(cells[(x, y + 6)].bg, Color::Black);
        assert_eq!(
            terminal.get_cursor_position().unwrap(),
            (x + 9, y + 1).into()
        );
        let footer = cell_text(&cells, 0, width - 1, height - 1);
        if width == 80 {
            assert_eq!(
                footer,
                " 1       2       3       4       5       6       7Asm    8       9      10      "
            );
            assert_eq!(colors(50, 24), (Color::Black, Color::Cyan));
        } else {
            assert!(footer.starts_with(" 1 "), "{footer}");
            assert!(footer.contains(" 7Asm "), "{footer}");
            assert!(footer.trim_end().ends_with("12"), "{footer}");
        }
        assert_eq!(colors(2, height - 1), (Color::Gray, Color::Cyan));
    }
}

/// HIEW 8.63 XORs "QZ" over 4C 69 to 1D 33 and moves the cursor two bytes.
#[test]
fn xor_string_applies_at_the_cursor_and_undoes_in_one_step() {
    let original = [0x4C, 0x69, 0x6E, 0x65];
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(8));
    type_text(&mut ui, "QZ");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_unchanged_editing(&mut ui, &original);
    key(&mut ui, KeyCode::F(8));
    assert_eq!(bytes(&mut ui), [0x1D, 0x33, 0x6E, 0x65]);
    assert_eq!(ui.editor.cursor(), FileOffset::new(2));
    assert!(ui.editor.document().is_dirty());
    control(&mut ui, KeyCode::F(8));
    let reopened = screen(&mut ui, 80, 25);
    assert!(reopened.contains("ASCII: QZ░"), "{reopened}");
    assert!(reopened.contains("Hex: 51 5A ░"), "{reopened}");
    key(&mut ui, KeyCode::Esc);
    control(&mut ui, KeyCode::Char('z'));
    assert_unchanged_editing(&mut ui, &original);
}

#[test]
fn xor_pattern_reopens_assembles_and_clears_without_writing_a_draft() {
    let original = [0x80, 0x41, 0x42, 0x43];
    let mut ui = ui(&original);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut ui, KeyCode::F(3));
    control(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Tab);
    ui.paste("A5 3C");
    key(&mut ui, KeyCode::Enter);
    control(&mut ui, KeyCode::F(8));
    assert!(screen(&mut ui, 80, 25).contains("Hex: A5 3C"));
    key(&mut ui, KeyCode::PageUp);
    key(&mut ui, KeyCode::F(7));
    assert!(screen(&mut ui, 80, 25).contains("CodeSize: 32, CommandSelect: Off"));
    type_text(&mut ui, "nop");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Hex: 90"));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), original);
    key(&mut ui, KeyCode::F(8));
    assert_eq!(bytes(&mut ui), [0x10, 0x41, 0x42, 0x43]);
    control(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::PageUp);
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(8));
    assert_eq!(bytes(&mut ui), [0x10, 0xd1, 0x42, 0x43]);
    control(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::PageUp);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(8));
    assert!(screen(&mut ui, 80, 25).contains("XOR string"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), [0x10, 0xd1, 0x42, 0x43]);
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
}

#[test]
fn block_fill_tab_leaves_an_unfinished_hex_byte_under_the_ascii_caret() {
    let mut ui = ui(b"01234");
    ui.dispatch(Command::SelectWholeBlock);
    ui.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT));
    type_text(&mut ui, "A");
    key(&mut ui, KeyCode::Tab);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap(), (13, 11).into());
    type_text(&mut ui, "A");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.editor.check_block_fill().unwrap());
    ui.publish_fill();
    assert_eq!(bytes(&mut ui), b"AAAAA");
}

#[test]
fn block_fill_assembles_into_the_draft_and_escape_can_discard_the_form() {
    let mut ui = ui(b"01234");
    ui.dispatch(Command::SelectWholeBlock);
    ui.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT));
    key(&mut ui, KeyCode::F(7));
    let frame = screen(&mut ui, 80, 25);
    assert!(
        frame
            .lines()
            .nth(17)
            .unwrap()
            .contains("CodeSize: 16, CommandSelect: Off")
    );
    type_text(&mut ui, "NOP");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Hex: 90 ░"));
    assert_eq!(bytes(&mut ui), b"01234");
    key(&mut ui, KeyCode::Esc);
    assert!(ui.has_input_caret());
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert!(ui.editor.block_fill_position().is_none());
    assert_eq!(bytes(&mut ui), b"01234");

    ui.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT));
    key(&mut ui, KeyCode::Tab);
    type_text(&mut ui, "é1");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.editor.check_block_fill().unwrap());
    ui.publish_fill();
    assert_eq!(bytes(&mut ui), [0x82, b'1', 0x82, b'1', 0x82]);
}

#[test]
fn block_fill_help_keeps_pattern_insertion_separate_from_document_insertion() {
    let original = b"012345";
    let mut ui = ui(original);
    ui.dispatch(Command::SelectWholeBlock);
    ui.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT));
    key(&mut ui, KeyCode::Tab);
    type_text(&mut ui, "BD");
    key(&mut ui, KeyCode::Left);
    control(&mut ui, KeyCode::Char('t'));
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[Fill block]"));
    assert!(!ui.has_input_caret());
    ui.paste("bad");
    key(&mut ui, KeyCode::Esc);
    assert!(ui.has_input_caret());
    type_text(&mut ui, "C");
    assert!(screen(&mut ui, 80, 25).contains("Hex: 42 43 44"));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.is_inserting());
    assert!(!ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::Enter);
    assert!(ui.editor.check_block_fill().unwrap());
    ui.publish_fill();
    assert_eq!(bytes(&mut ui), b"BCDBCD");
}

#[test]
fn block_fill_paste_and_history_preserve_the_canonical_pattern_and_transaction() {
    let original = b"012345";
    let mut ui = ui(original);
    let open = KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT);
    ui.dispatch(Command::SelectWholeBlock);
    ui.key(open);
    ui.paste("AB 12");
    key(&mut ui, KeyCode::Left);
    ui.key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL));
    assert!(screen(&mut ui, 80, 25).contains("Hex: AB 10"));
    key(&mut ui, KeyCode::PageDown);
    assert!(screen(&mut ui, 80, 25).contains(" History "));
    assert!(!ui.has_input_caret());
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::PageDown);
    ui.paste("CC");
    key(&mut ui, KeyCode::Esc);
    assert!(ui.has_input_caret());
    assert!(screen(&mut ui, 80, 25).contains("Hex: AB 10"));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
    assert!(ui.editor.block_fill_position().is_none());
    key(&mut ui, KeyCode::PageDown);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.has_input_caret());
    assert!(!screen(&mut ui, 80, 25).contains("AB 10"));
    assert!(ui.editor.block_fill_position().is_none());
    ui.paste("AB 10");
    key(&mut ui, KeyCode::Left);
    ui.paste("99?");
    assert!(screen(&mut ui, 80, 25).contains("Hex: AB 10"));
    ui.paste("0".repeat(41).as_str());
    assert!(screen(&mut ui, 80, 25).contains("Hex: AB 10"));
    key(&mut ui, KeyCode::Tab);
    ui.paste("é🙂");
    assert!(screen(&mut ui, 80, 25).contains("Hex: AB 10"));

    key(&mut ui, KeyCode::Enter);
    assert!(ui.fill_history.latest().is_none());
    ui.cancel_fill();
    assert!(ui.fill_history.latest().is_none());
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());

    ui.key(open);
    key(&mut ui, KeyCode::Tab);
    ui.paste("éA");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.editor.check_block_fill().unwrap());
    ui.publish_fill();
    assert_eq!(ui.fill_history.latest().unwrap().bytes(), [0x82, b'A']);
    assert_eq!(bytes(&mut ui), [0x82, b'A', 0x82, b'A', 0x82, b'A']);
    key(&mut ui, KeyCode::Esc);

    ui.dispatch(Command::SelectWholeBlock);
    ui.key(open);
    assert!(screen(&mut ui, 80, 25).contains("Hex: 82 41"));
    ui.paste("FF?");
    assert!(screen(&mut ui, 80, 25).contains("Hex: 82 41"));
    ui.paste("C8");
    assert!(!screen(&mut ui, 80, 25).contains("82 41 C8"));
    key(&mut ui, KeyCode::PageDown);
    assert!(screen(&mut ui, 80, 25).contains(" History "));
    assert!(!ui.has_input_caret());
    ui.paste("B9");
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("Hex: C8"));
    key(&mut ui, KeyCode::PageDown);
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Hex: 82 41"));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::Esc);
}

fn pointer<S: ByteSource>(
    ui: &mut Ui<S>,
    kind: ratatui::crossterm::event::MouseEventKind,
    x: u16,
    y: u16,
) -> Option<UiAction> {
    ui.mouse(ratatui::crossterm::event::MouseEvent {
        kind,
        column: x,
        row: y,
        modifiers: KeyModifiers::NONE,
    })
}

fn close_control(frame: &str) -> (u16, u16) {
    frame
        .lines()
        .enumerate()
        .find_map(|(y, line)| {
            let index = line.find("[x]")?;
            Some((line[..index].chars().count() as u16 + 1, y as u16))
        })
        .expect("visible dialog close control")
}

#[test]
fn mode_picker_mouse_highlights_only_visible_rows_and_cancels_at_the_title() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::*};

    let mut ui = ui(b"0123456789");
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::F(4));
    let close = close_control(&screen(&mut ui, 80, 25));
    // The frame inset belongs to the dialog, but it has no selectable row.
    assert_eq!(pointer(&mut ui, Down(Left), 27, 11), None);
    assert_eq!(
        pointer(&mut ui, Down(Left), 37, 11),
        Some(UiAction::Continue)
    );
    assert_eq!(pointer(&mut ui, Up(Left), 37, 11), None);
    assert!(
        matches!(&ui.dialog, Some(Dialog::Mode(picker)) if picker.selected == ModeChoice::Text)
    );
    assert_eq!(ui.editor.mode(), ViewMode::Hex);

    assert_eq!(
        pointer(&mut ui, ScrollDown, 37, 11),
        Some(UiAction::Continue)
    );
    assert!(matches!(&ui.dialog, Some(Dialog::Mode(picker)) if picker.selected == ModeChoice::Hex));
    assert_eq!(pointer(&mut ui, Down(Left), close.0, close.1), None);
    screen(&mut ui, 22, 4);
    assert_eq!(pointer(&mut ui, Up(Left), close.0, close.1), None);
    screen(&mut ui, 80, 25);
    assert_eq!(pointer(&mut ui, Up(Left), close.0, close.1), None);
    assert_eq!(pointer(&mut ui, Down(Left), close.0, close.1), None);
    assert_eq!(
        pointer(&mut ui, Up(Left), close.0, close.1),
        Some(UiAction::Continue)
    );
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    assert_eq!(ui.editor.cursor().get(), 1);
    assert_eq!(bytes(&mut ui), b"0123456789");
}

#[test]
fn help_mouse_restores_pending_edit_and_search_carets() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::*};

    let mut ui = ui(b"ABCD");
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "A");
    key(&mut ui, KeyCode::F(1));
    let close = close_control(&screen(&mut ui, 80, 25));
    assert!(!ui.has_input_caret());
    assert_eq!(pointer(&mut ui, ScrollDown, 8, 5), Some(UiAction::Continue));
    assert_eq!(pointer(&mut ui, Down(Left), close.0, close.1), None);
    assert_eq!(
        pointer(&mut ui, Up(Left), close.0, close.1),
        Some(UiAction::Continue)
    );
    assert!(ui.has_input_caret());
    assert_eq!(ui.pending_nibble, Some(0xA));
    assert_eq!(ui.editor.cursor().get(), 0);
    assert_eq!(bytes(&mut ui), b"ABCD");
    key(&mut ui, KeyCode::Esc);

    key(&mut ui, KeyCode::F(7));
    type_text(&mut ui, "41 42");
    let before = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(1));
    let close = close_control(&screen(&mut ui, 80, 25));
    assert_eq!(pointer(&mut ui, Down(Left), close.0, close.1), None);
    assert_eq!(
        pointer(&mut ui, Up(Left), close.0, close.1),
        Some(UiAction::Continue)
    );
    assert_eq!(screen(&mut ui, 80, 25), before);
    assert!(ui.has_input_caret());
    assert!(!ui.editor.is_searching());
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn mouse_double_click_uses_the_existing_block_mark_in_hex_and_decode() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEvent, MouseEventKind::*};

    let now = Instant::now();

    for (mode, anchor, edge) in [
        (ViewMode::Hex, (28, 1), (22, 1)),
        (ViewMode::Code, (43, 6), (43, 4)),
    ] {
        let original = [0x50; 80];
        let mut ui = ui(&original);
        ui.dispatch(Command::SetMode(mode));
        let click = |ui: &mut Ui<_>, (x, y)| {
            let event = |kind| MouseEvent {
                kind,
                column: x,
                row: y,
                modifiers: KeyModifiers::NONE,
            };
            screen(ui, 80, 25);
            assert_eq!(
                ui.mouse_at(event(Down(Left)), now),
                Some(UiAction::Continue)
            );
            screen(ui, 80, 25);
            ui.mouse_at(event(Up(Left)), now)
        };

        assert_eq!(click(&mut ui, anchor), None);
        assert_eq!(ui.editor.cursor().get(), 5);
        assert!(ui.editor.block_selection().is_none());
        assert_eq!(click(&mut ui, anchor), Some(UiAction::Continue));
        let tracking = ui.editor.block_selection().unwrap();
        assert!(tracking.is_marking);
        assert_eq!(tracking.range.offset.get(), 5);
        assert_eq!(tracking.range.len, 1);
        assert!(screen(&mut ui, 80, 25).contains("00000001/1"));

        assert_eq!(click(&mut ui, edge), None);
        assert_eq!(ui.editor.cursor().get(), 3);
        assert!(screen(&mut ui, 80, 25).contains("00000003/3"));
        assert_eq!(click(&mut ui, edge), Some(UiAction::Continue));
        let fixed = ui.editor.block_selection().unwrap();
        assert!(!fixed.is_marking);
        assert_eq!(fixed.range.offset.get(), 3);
        assert_eq!(fixed.range.len, 3);
        assert!(!screen(&mut ui, 80, 25).contains("00000003/3"));

        assert_eq!(click(&mut ui, edge), None);
        assert_eq!(click(&mut ui, edge), Some(UiAction::Continue));
        assert!(ui.editor.block_selection().is_none());
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn block_clicks_respect_modal_focus_and_pending_edit_input() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::*};

    let mut ui = ui(&[0x11; 64]);
    screen(&mut ui, 80, 25);
    pointer(&mut ui, Down(Left), 13, 1);
    pointer(&mut ui, Up(Left), 13, 1);
    key(&mut ui, KeyCode::F(7));
    screen(&mut ui, 80, 25);
    assert_eq!(pointer(&mut ui, Down(Left), 13, 1), None);
    assert_eq!(pointer(&mut ui, Up(Left), 13, 1), None);
    assert!(ui.editor.block_selection().is_none());
    key(&mut ui, KeyCode::Esc);

    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "B");
    screen(&mut ui, 80, 25);
    for _ in 0..2 {
        pointer(&mut ui, Down(Left), 13, 1);
        assert_eq!(pointer(&mut ui, Up(Left), 13, 1), None);
    }
    assert_eq!(ui.pending_nibble, Some(0xB));
    assert!(ui.editor.block_selection().is_none());
    assert_eq!(bytes(&mut ui), [0x11; 64]);
}

#[test]
fn mouse_drag_marks_reversed_hex_and_decode_ranges_and_cancels_on_resize() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::*};

    let original = [0x50; 80];
    for (mode, start, end) in [
        (ViewMode::Hex, (28, 1), (22, 1)),
        (ViewMode::Code, (43, 6), (43, 4)),
    ] {
        let mut ui = ui(&original);
        ui.dispatch(Command::SetMode(mode));
        screen(&mut ui, 80, 25);
        pointer(&mut ui, Down(Left), start.0, start.1);
        assert_eq!(ui.editor.cursor().get(), 5);
        screen(&mut ui, 80, 25);
        pointer(&mut ui, Drag(Left), end.0, end.1);
        let width = 100;
        screen(&mut ui, width, 25);
        assert!(pointer(&mut ui, Up(Left), end.0, end.1).is_none());
        assert_eq!(ui.editor.cursor().get(), 5);
        assert!(ui.editor.block_selection().is_none());

        screen(&mut ui, 80, 25);
        pointer(&mut ui, Down(Left), start.0, start.1);
        screen(&mut ui, 80, 25);
        pointer(&mut ui, Drag(Left), end.0, end.1);
        assert_eq!(ui.editor.cursor().get(), 5);
        assert!(ui.editor.block_selection().is_none());
        assert_eq!(
            pointer(&mut ui, Up(Left), end.0, end.1),
            Some(UiAction::Continue)
        );
        let selection = ui.editor.block_selection().unwrap();
        assert_eq!(selection.range.offset.get(), 3);
        assert_eq!(selection.range.len, 3);
        assert!(!selection.is_marking);
        assert_eq!(ui.editor.cursor().get(), 3);

        screen(&mut ui, 80, 25);
        pointer(&mut ui, Down(Left), start.0, start.1);
        pointer(&mut ui, Drag(Left), end.0, end.1);
        pointer(&mut ui, Up(Left), 0, 0);
        assert_eq!(ui.editor.block_selection().unwrap().range, selection.range);
        assert_eq!(ui.editor.cursor().get(), 5);
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn mouse_ctrl_drag_shifts_the_view_without_marking_or_editing_bytes() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEvent, MouseEventKind::*};

    let original = [0x30; 256];
    let mut ui = ui(&original);
    screen(&mut ui, 80, 8);
    let drag = |ui: &mut Ui<MemorySource>, kind, column, row| {
        ui.mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::CONTROL,
        })
    };
    drag(&mut ui, Down(Left), 22, 1);
    drag(&mut ui, Drag(Left), 19, 1);
    assert_eq!(ui.top, 1);
    assert_eq!(ui.editor.cursor().get(), 1);
    screen(&mut ui, 80, 8);
    drag(&mut ui, Drag(Left), 16, 1);
    assert_eq!(ui.top, 2);
    screen(&mut ui, 100, 8);
    drag(&mut ui, Drag(Left), 13, 1);
    assert_eq!(ui.top, 2);
    drag(&mut ui, Up(Left), 13, 1);
    assert!(ui.editor.block_selection().is_none());

    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "B");
    screen(&mut ui, 80, 8);
    drag(&mut ui, Down(Left), 22, 1);
    drag(&mut ui, Drag(Left), 19, 1);
    assert_eq!(ui.pending_nibble, Some(0xB));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn mouse_close_uses_escape_for_integer_and_resize_over_pending_edits() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::*};

    for (width, height) in [(80, 25), (100, 30)] {
        let mut ui = ui(b"abcd");
        key(&mut ui, KeyCode::F(3));
        type_text(&mut ui, "5AB");
        for (command, contains) in [(KeyCode::F(4), "▌"), (KeyCode::F(10), "Truncate file")] {
            key(&mut ui, command);
            let frame = screen(&mut ui, width, height);
            assert!(frame.contains(contains));
            let (y, x) = frame
                .lines()
                .enumerate()
                .find_map(|(line, text)| {
                    let offset = text.find("[x]")?;
                    Some((line as u16, text[..offset].chars().count() as u16))
                })
                .unwrap();
            assert!(pointer(&mut ui, Down(Left), x, y).is_none());
            screen(&mut ui, width, height);
            assert_eq!(pointer(&mut ui, Up(Left), x, y), Some(UiAction::Continue));
            assert!(ui.dialog.is_none());
            assert_eq!(ui.pending_nibble, Some(0xB));
            assert_eq!(bytes(&mut ui), b"Zbcd");
            assert!(ui.editor.document().is_dirty());
        }
    }
}

#[test]
fn mouse_function_keys_require_a_completed_click_without_drag_or_resize() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::*};

    let mut ui = ui(b"abcd");
    screen(&mut ui, 80, 25);
    assert_eq!(
        pointer(&mut ui, Down(Left), 75, 24),
        Some(UiAction::Continue)
    );
    pointer(&mut ui, Drag(Left), 74, 24);
    assert!(pointer(&mut ui, Up(Left), 75, 24).is_none());
    pointer(&mut ui, Down(Left), 75, 24);
    screen(&mut ui, 100, 25);
    assert!(pointer(&mut ui, Up(Left), 75, 24).is_none());

    screen(&mut ui, 80, 25);
    pointer(&mut ui, Down(Left), 75, 24);
    assert_eq!(
        pointer(&mut ui, Up(Left), 76, 24),
        Some(UiAction::ExitKeepTimestamp)
    );

    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "5A");
    screen(&mut ui, 80, 25);
    pointer(&mut ui, Down(Left), 67, 24);
    pointer(&mut ui, Drag(Left), 66, 24);
    assert!(pointer(&mut ui, Up(Left), 67, 24).is_none());
    assert_eq!(bytes(&mut ui), b"Zbcd");
    assert!(ui.editor.is_editing());
    assert!(ui.editor.document().is_dirty());
}

#[test]
fn mouse_selects_rendered_hex_cells_and_represents_a_low_digit_without_an_edit() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};

    let initial: Vec<_> = (0x10..=0x74).collect();
    let mut ui = ui(&initial);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(
        pointer(&mut ui, Down(Left), 13, 2),
        Some(UiAction::Continue)
    );
    assert_eq!(ui.editor.cursor().get(), 16);
    assert_eq!(pointer(&mut ui, Down(Left), 15, 2), None);
    assert_eq!(pointer(&mut ui, Down(Left), 20, 14), None);

    key(&mut ui, KeyCode::F(3));
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(
        pointer(&mut ui, Down(Left), 17, 2),
        Some(UiAction::Continue)
    );
    assert_eq!(ui.editor.cursor().get(), 17);
    assert!(ui.pending_nibble.is_none());
    assert!(!ui.editor.document().is_dirty());
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.get_cursor_position().unwrap(), (17, 2).into());
    key(&mut ui, KeyCode::Char('F'));
    let mut expected = initial.clone();
    expected[17] = 0x2F;
    assert_eq!(bytes(&mut ui), expected);

    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(
        pointer(&mut ui, Down(Left), 65, 2),
        Some(UiAction::Continue)
    );
    assert_eq!(ui.editor.cursor().get(), 19);
    assert_eq!(ui.entry_column, EntryColumn::Ascii);
    key(&mut ui, KeyCode::Char('K'));
    expected[19] = b'K';
    assert_eq!(bytes(&mut ui), expected);
}

#[test]
fn mouse_uses_text_tabs_and_actual_decode_rows_and_respects_modal_focus() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::*};

    let mut text = ui(b"a\tB\r\ncdef\r\ngh");
    text.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut text, 80, 25);
    pointer(&mut text, Down(Left), 6, 1).unwrap();
    assert_eq!(text.editor.cursor().get(), 1);
    screen(&mut text, 80, 25);
    pointer(&mut text, ScrollDown, 4, 1).unwrap();
    assert_eq!(text.editor.cursor().get(), 5);
    screen(&mut text, 20, 4);
    assert_eq!(pointer(&mut text, Down(Left), 2, 1), None);
    assert_eq!(text.editor.cursor().get(), 5);

    let mut code = ui(&[0xb8, 0x34, 0x12, 0x90, 0x90]);
    code.dispatch(Command::SetMode(ViewMode::Code));
    code.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)));
    hiew_opcode_column(&mut code);
    let frame = screen(&mut code, 80, 25);
    assert!(frame.lines().nth(1).unwrap().contains("mov"));
    assert_eq!(pointer(&mut code, Down(Left), 27, 2), None);
    pointer(&mut code, Down(Left), 43, 2).unwrap();
    assert_eq!(code.editor.cursor().get(), 3);
    screen(&mut code, 80, 25);
    pointer(&mut code, ScrollUp, 43, 2).unwrap();
    assert_eq!(code.editor.cursor().get(), 0);

    key(&mut code, KeyCode::F(4));
    screen(&mut code, 80, 25);
    assert_eq!(pointer(&mut code, Down(Left), 43, 2), None);
    assert_eq!(pointer(&mut code, ScrollDown, 43, 2), None);
    assert_eq!(code.editor.cursor().get(), 0);
    assert!(matches!(code.dialog, Some(Dialog::Mode(_))));
    assert!(!code.editor.document().is_dirty());
}

#[test]
fn mouse_ignores_covered_bytes_and_preserves_a_pending_digit_at_its_cell() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::*};

    let mut ui = ui(&[0x11; 64]);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::Char('B'));
    screen(&mut ui, 80, 5);
    assert_eq!(
        pointer(&mut ui, Down(Left), 13, 1),
        Some(UiAction::Continue)
    );
    assert_eq!(ui.pending_nibble, Some(0xB));
    ui.notice("Visible overlay");
    screen(&mut ui, 80, 5);
    assert_eq!(pointer(&mut ui, Down(Left), 13, 3), None);
    assert_eq!(pointer(&mut ui, Moved, 16, 1), None);
    assert_eq!(ui.editor.cursor().get(), 0);
    assert_eq!(ui.pending_nibble, Some(0xB));
    assert_eq!(bytes(&mut ui), [0x11; 64]);
}

#[test]
fn decode_percentbar_keeps_byte_precise_targets_and_return() {
    use ratatui::crossterm::event::{MouseButton, MouseEventKind::Down};

    let mut ui = ui(&[b'A'; 400]);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::Goto(FileOffset::new(48)));
    ui.top = 32;
    let before = screen(&mut ui, 80, 25);
    let left = Down(MouseButton::Left);
    assert_eq!(pointer(&mut ui, left, 0, 1), None);
    assert_eq!(pointer(&mut ui, left, 0, 22), None);
    assert_eq!(pointer(&mut ui, left, 0, 23), None);
    assert_eq!(pointer(&mut ui, left, 0, 12), Some(UiAction::Continue));
    assert_eq!(ui.editor.cursor().get(), 210);
    screen(&mut ui, 80, 25);
    pointer(&mut ui, Down(MouseButton::Middle), 0, 12).unwrap();
    assert_eq!(ui.editor.cursor().get(), 48);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(screen(&mut ui, 80, 25), before);
}

/// The 10007-byte file of the HIEW 8.63 percentage and `Bar` captures.
fn numbered_lines() -> Vec<u8> {
    let mut source: Vec<u8> = (0..625)
        .flat_map(|row| format!("{:06} abcdefg\r\n", row * 16).into_bytes())
        .collect();
    source.extend(b"tail:67");
    source
}

#[test]
fn goto_percentage_places_the_row_like_the_reference() {
    let source = numbered_lines();
    assert_eq!(source.len(), 10_007);
    for (mode, expected) in [
        (
            ViewMode::Hex,
            [
                ("50%", "↑ 00001280:"),
                ("33%", "↑ 00000BD0:"),
                ("99%", "↑ 000025A0:"),
                ("100%", "↑ 00002600:"),
            ],
        ),
        (
            ViewMode::Text,
            [
                ("50%", "↑004736 abc"),
                ("33%", "↑003040 abc"),
                ("99%", "↑009648 abc"),
                ("100%", "↑009744 abc"),
            ],
        ),
        (
            ViewMode::Code,
            [
                ("50%", "↑ 00001355:"),
                ("33%", "↑ 00000CB3:"),
                ("99%", "↑ 00002678:"),
                ("100%", "↑ 000026E3:"),
            ],
        ),
    ] {
        let mut ui = ui(&source);
        ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)));
        ui.dispatch(Command::SetMode(mode));
        screen(&mut ui, 100, 35);
        for (input, row) in expected {
            key(&mut ui, KeyCode::F(5));
            type_text(&mut ui, input);
            key(&mut ui, KeyCode::Enter);
            let output = screen(&mut ui, 100, 35);
            assert!(
                output.lines().nth(1).unwrap().starts_with(row),
                "{mode:?} {input}: {output}"
            );
        }
    }
    let mut ui = ui(&source);
    screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "50%");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 5003);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 0);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "101%");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Jump out of file"));
    assert_eq!(ui.editor.cursor().get(), 0);
    assert_unchanged(&mut ui, &source);
}

#[test]
fn a_signed_goto_percentage_places_the_rows_like_the_reference() {
    // HIEW 8.63 at 80×25. In Text the share counts from the top of the page.
    let source = numbered_lines();
    let text: &[(&str, &str)] = &[
        ("+10%", "↑000816 abc"),
        ("+10%", "↑001632 abc"),
        ("+10%", "↑002448 abc"),
        ("-10%", "↑001264 abc"),
        ("-10%", "↑000080 abc"),
        ("50%", "↑004816 abc"),
        ("+10%", "↑005632 abc"),
        ("+100", "↑005712 abc"),
        ("-50%", "↑000528 abc"),
    ];
    let code: &[(&str, &str)] = &[
        ("+10%", "↑ 000003C3:"),
        ("+10%", "↑ 000007A8:"),
        ("+10%", "↑ 00000B93:"),
        ("-10%", "↑ 000007A8:"),
        ("50%", "↑ 00001367:"),
        ("+10%", "↑ 00001748:"),
    ];
    let hex: &[(&str, &str)] = &[
        ("+10%", "↑ 00000330:"),
        ("+10%", "↑ 00000710:"),
        ("-10%", "↑ 00000330:"),
    ];
    for (mode, expected) in [
        (ViewMode::Text, text),
        (ViewMode::Code, code),
        (ViewMode::Hex, hex),
    ] {
        let mut ui = ui(&source);
        ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)));
        ui.dispatch(Command::SetMode(mode));
        screen(&mut ui, 80, 25);
        for (step, (input, row)) in expected.iter().enumerate() {
            key(&mut ui, KeyCode::F(5));
            type_text(&mut ui, input);
            key(&mut ui, KeyCode::Enter);
            let output = screen(&mut ui, 80, 25);
            assert!(
                output.lines().nth(1).unwrap().starts_with(row),
                "{mode:?} {step} {input}: {output}"
            );
        }
        assert_unchanged(&mut ui, &source);
    }
}

#[test]
fn position_bar_moves_right_or_becomes_a_percentage_like_the_reference() {
    use crate::settings::PositionBar;

    let source = numbered_lines();
    let show = |mode, bar, input: &str, width, height| {
        let mut ui = ui(&source);
        ui.profile_layout.bar = bar;
        ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)));
        ui.dispatch(Command::SetMode(mode));
        screen(&mut ui, width, height);
        key(&mut ui, KeyCode::F(5));
        type_text(&mut ui, input);
        key(&mut ui, KeyCode::Enter);
        let output = screen(&mut ui, width, height);
        output.lines().map(str::to_owned).collect::<Vec<_>>()
    };
    // Title and first row of HIEW 8.63 with `Bar = Percent`.
    for (mode, input, size, percent, row) in [
        (ViewMode::Text, "0", (100, 35), "  5% ", "000000 abcdefg"),
        (ViewMode::Text, "50%", (100, 35), " 52% ", "004736 abcdefg"),
        (ViewMode::Text, "99%", (100, 35), "100% ", "009648 abcdefg"),
        (ViewMode::Text, "50%", (80, 25), " 51% ", "004816 abcdefg"),
        (
            ViewMode::Hex,
            "50%",
            (100, 35),
            " 52% ",
            "  00001280:  30 30",
        ),
        (
            ViewMode::Code,
            "50%",
            (100, 35),
            " 50% ",
            "  00001355: 3420",
        ),
    ] {
        let lines = show(mode, PositionBar::Percent, input, size.0, size.1);
        assert!(
            lines[0].starts_with(percent),
            "{mode:?} {input}: {}",
            lines[0]
        );
        assert!(lines[1].starts_with(row), "{mode:?} {input}: {}", lines[1]);
        assert!(!lines.join("").contains(['▲', '▼', '▓', '░']));
    }
    // With `Bar = Right` the bar takes the last column.
    for (mode, row) in [
        (ViewMode::Text, "004736 abcdefg"),
        (ViewMode::Hex, "  00001280:  30 30"),
        (ViewMode::Code, "  00001355: 3420"),
    ] {
        let left = show(mode, PositionBar::Left, "50%", 100, 35);
        let right = show(mode, PositionBar::Right, "50%", 100, 35);
        let column = |lines: &[String], x: usize| -> String {
            lines[..34]
                .iter()
                .map(|line| line.chars().nth(x).unwrap())
                .collect()
        };
        assert_eq!(column(&left, 0), column(&right, 99), "{mode:?}");
        assert!(right[0].starts_with("     "), "{}", right[0]);
        assert!(right[1].starts_with(row), "{mode:?}: {}", right[1]);
    }
}

#[test]
fn screen_export_leaves_out_only_the_position_bar() {
    use crate::settings::PositionBar;
    use screen_export::{Format, snapshot};

    let source = numbered_lines();
    for (bar, columns) in [
        (PositionBar::Left, 79),
        (PositionBar::Right, 79),
        (PositionBar::Percent, 80),
    ] {
        let mut ui = ui(&source);
        ui.profile_layout.bar = bar;
        ui.dispatch(Command::SetMode(ViewMode::Text));
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        let completed = terminal.draw(|frame| ui.render(frame)).unwrap();
        let captured = snapshot(completed.buffer, bar).unwrap();
        let body = captured.bytes(Format::Hiew).unwrap();
        assert_eq!(body.len(), 23 * (columns + 2), "{bar:?}");
        assert!(body.starts_with(b"000000 abcdefg "), "{bar:?}");
    }
}

#[test]
fn text_wraps_at_the_columns_beside_the_position_bar() {
    use crate::settings::PositionBar;

    let line: String = (0..60).map(|index| format!("{index:05}")).collect();
    let mut source = format!("{line}\r\n").repeat(3).into_bytes();
    source.extend(b"\0\0end");
    for (bar, columns) in [
        (PositionBar::Left, 1..80),
        (PositionBar::Right, 0..79),
        (PositionBar::Percent, 0..80),
    ] {
        let mut ui = ui(&source);
        ui.profile_layout.bar = bar;
        ui.dispatch(Command::SetMode(ViewMode::Text));
        let output = screen(&mut ui, 80, 25);
        let row = |index: usize| -> String {
            output
                .lines()
                .nth(index)
                .unwrap()
                .chars()
                .skip(columns.start)
                .take(columns.len())
                .collect()
        };
        assert_eq!(row(1), line[..columns.len()], "{bar:?}");
        assert_eq!(row(2), line[columns.len()..columns.len() * 2], "{bar:?}");
        // The first and the last cell of a row select their bytes.
        for x in [columns.start, columns.end - 1] {
            use ratatui::crossterm::event::{MouseButton, MouseEventKind::Down};
            pointer(&mut ui, Down(MouseButton::Left), x as u16, 1);
            assert_eq!(
                ui.editor.cursor().get(),
                (x - columns.start) as u64,
                "{bar:?}"
            );
        }
    }
}

#[test]
fn a_bar_on_the_right_takes_the_mouse_from_the_first_column() {
    use crate::settings::PositionBar;
    use ratatui::crossterm::event::{MouseButton, MouseEventKind::Down};

    let source = numbered_lines();
    for mode in [ViewMode::Hex, ViewMode::Text, ViewMode::Code] {
        let clicked = |bar, column| {
            let mut ui = ui(&source);
            ui.profile_layout.bar = bar;
            ui.dispatch(Command::SetMode(mode));
            screen(&mut ui, 80, 25);
            pointer(&mut ui, Down(MouseButton::Left), column, 12);
            ui.editor.cursor().get()
        };
        let expected = clicked(PositionBar::Left, 0);
        assert!(expected > 0x1000, "{mode:?}");
        assert_eq!(clicked(PositionBar::Right, 79), expected, "{mode:?}");
        for bar in [PositionBar::Right, PositionBar::Percent] {
            assert!(clicked(bar, 0) < 0x1000, "{mode:?} {bar:?}");
        }
        assert!(clicked(PositionBar::Percent, 79) < 0x1000, "{mode:?}");
    }
}

#[test]
fn hex_and_text_percentbar_use_the_rendered_rows_and_restore_the_viewport() {
    use ratatui::crossterm::event::{MouseButton, MouseEventKind::Down};

    let cases = [
        (
            (80, 25),
            ViewMode::Hex,
            47,
            [0, 5, 2, 4, 22, 38, 40, 37, 46],
        ),
        (
            (100, 35),
            ViewMode::Hex,
            47,
            [0, 5, 1, 2, 16, 29, 30, 37, 46],
        ),
        ((80, 25), ViewMode::Text, 47, [0; 9]),
        ((100, 35), ViewMode::Text, 47, [0; 9]),
        (
            (80, 25),
            ViewMode::Hex,
            10003,
            [0, 0xf, 0x1dc, 0x3b8, 0x1474, 0x2354, 0x2530, 0x26f, 0x2712],
        ),
        (
            (100, 35),
            ViewMode::Hex,
            10003,
            [0, 0xf, 0x142, 0x284, 0x1420, 0x247a, 0x25bc, 0x2bf, 0x2712],
        ),
        (
            (80, 25),
            ViewMode::Text,
            10003,
            [0, 0, 0xcf, 0x2b2, 0x1368, 0x2252, 0x2435, 0x2b2, 0x2504],
        ),
        (
            (100, 35),
            ViewMode::Text,
            10003,
            [0, 0, 0, 0x114, 0x12b0, 0x230a, 0x244c, 0x325, 0x241e],
        ),
    ];
    for ((width, height), mode, length, expected) in cases {
        let source: Vec<u8> = (0..length)
            .map(|index| match index % 23 {
                21 => b'\r',
                22 => b'\n',
                _ => b'A' + ((index + 7 * (index / 23)) % 26) as u8,
            })
            .collect();
        let rows = [
            0,
            1,
            2,
            3,
            height / 2,
            height - 5,
            height - 4,
            height - 3,
            height - 2,
        ];
        for (row, target) in rows.into_iter().zip(expected) {
            let mut editor_ui = ui(&source);
            editor_ui.dispatch(Command::SetMode(mode));
            screen(&mut editor_ui, width, height);
            key(&mut editor_ui, KeyCode::F(5));
            type_text(&mut editor_ui, if length == 47 { "15" } else { "1af" });
            key(&mut editor_ui, KeyCode::Enter);
            let before = screen(&mut editor_ui, width, height);
            let origin = editor_ui.editor.cursor();
            pointer(&mut editor_ui, Down(MouseButton::Left), 0, row);
            assert_eq!(
                editor_ui.editor.cursor().get(),
                target,
                "{mode:?} at {width}x{height}, row {row}"
            );
            if origin.get() != target {
                screen(&mut editor_ui, width, height);
                pointer(&mut editor_ui, Down(MouseButton::Middle), 0, row).unwrap();
                assert_eq!(editor_ui.editor.cursor(), origin);
                let after = screen(&mut editor_ui, width, height);
                assert_eq!(
                    after.lines().take(2).collect::<Vec<_>>(),
                    before.lines().take(2).collect::<Vec<_>>()
                );
            }
            assert_eq!(bytes(&mut editor_ui), source);
        }
    }
}

#[test]
fn percentbar_handles_large_offsets_resize_and_pending_hex_input() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};

    let largest = Rc::new(Cell::new(0));
    let source = LargeSource {
        len: u64::MAX,
        largest_read: Rc::clone(&largest),
    };
    let mut large = Ui::new(
        Editor::new(Document::new(source), true),
        "large sparse model".into(),
    );
    large.dispatch(Command::SetMode(ViewMode::Hex));
    screen(&mut large, 80, 8);
    assert_eq!(
        pointer(&mut large, Down(Left), 0, 6),
        Some(UiAction::Continue)
    );
    assert_eq!(large.editor.cursor().get(), u64::MAX - 1);
    screen(&mut large, 80, 25);
    assert_eq!(
        pointer(&mut large, Down(Left), 0, 0),
        Some(UiAction::Continue)
    );
    assert_eq!(large.editor.cursor().get(), 0);
    assert!(largest.get() <= hiewbie_core::MAX_READ_BYTES);

    let mut empty = ui(b"");
    screen(&mut empty, 80, 25);
    assert_eq!(pointer(&mut empty, Down(Left), 0, 12), None);

    let mut editing = ui(&[0x11; 400]);
    key(&mut editing, KeyCode::F(3));
    type_text(&mut editing, "A");
    screen(&mut editing, 80, 25);
    assert_eq!(pointer(&mut editing, Down(Left), 0, 12), None);
    assert_eq!(editing.editor.cursor().get(), 0);
    assert_eq!(editing.pending_nibble, Some(0xA));
    assert_eq!(bytes(&mut editing), [0x11; 400]);
    assert!(!editing.editor.document().is_dirty());

    let mut viewing = ui(&[0x11; 400]);
    key(&mut viewing, KeyCode::F(4));
    screen(&mut viewing, 80, 25);
    assert_eq!(pointer(&mut viewing, Down(Left), 0, 12), None);
    assert_eq!(viewing.editor.cursor().get(), 0);
}

#[test]
fn mouse_scrollbar_pages_and_middle_click_returns_only_while_viewing() {
    use ratatui::crossterm::event::{MouseButton::Middle, MouseEventKind::*};

    let mut ui = ui(&[0x11; 256]);
    screen(&mut ui, 80, 8);
    let page = ui.page_step() as u64;
    pointer(&mut ui, ScrollDown, 0, 2).unwrap();
    assert_eq!(ui.editor.cursor().get(), page);
    screen(&mut ui, 80, 8);
    pointer(&mut ui, ScrollUp, 0, 2).unwrap();
    assert_eq!(ui.editor.cursor().get(), 0);

    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "10");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 16);
    screen(&mut ui, 80, 8);
    pointer(&mut ui, Down(Middle), 13, 2).unwrap();
    assert_eq!(ui.editor.cursor().get(), 0);

    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "A");
    screen(&mut ui, 80, 8);
    assert_eq!(pointer(&mut ui, Down(Middle), 13, 1), None);
    assert_eq!(ui.pending_nibble, Some(0xA));
    assert_eq!(bytes(&mut ui), [0x11; 256]);
}

#[test]
fn text_detects_lf_crlf_and_cr_for_utf8_and_preserves_raw_offsets() {
    for delimiter in ["\n", "\r\n", "\r"] {
        let fixture = format!("Привет{delimiter}{delimiter}три{delimiter}конец");
        let mut ui = ui(fixture.as_bytes());
        ui.dispatch(Command::SetMode(ViewMode::Text));
        let output = screen(&mut ui, 80, 25);
        assert_eq!(&output.lines().nth(1).unwrap()[3..], "Привет");
        assert_eq!(output.lines().nth(2).unwrap().chars().count(), 1);
        assert_eq!(&output.lines().nth(3).unwrap()[3..], "три");
        key(&mut ui, KeyCode::Down);
        assert_eq!(
            ui.editor.cursor().get() as usize,
            "Привет".len() + delimiter.len()
        );
        key(&mut ui, KeyCode::Down);
        assert_eq!(
            ui.editor.cursor().get() as usize,
            "Привет".len() + 2 * delimiter.len()
        );
        key(&mut ui, KeyCode::Up);
        assert_eq!(
            ui.editor.cursor().get() as usize,
            "Привет".len() + delimiter.len()
        );
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        assert_eq!(bytes(&mut ui), fixture.as_bytes());
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn mixed_text_delimiters_keep_the_first_line_feed_and_reference_positions() {
    for (delimiters, expected, page_label) in [
        (["\r\n", "\r", "\n"], [0x18, 0xD0, 0x1237], "line-70"),
        (["\n", "\r\n", "\r"], [0x17, 0x42, 0x8DA], "line-35"),
        (["\r", "\r\n", "\n"], [0x17, 0x41, 0x8D9], "◙line-35"),
    ] {
        let source: String = (0..79)
            .map(|line| {
                let glyph = char::from(b'A' + (line % 23) as u8);
                let body = glyph.to_string().repeat(14 + (line * 19) % 88);
                format!("line-{line:02}|{body}{}", delimiters[line % 3])
            })
            .collect();
        let mut ui = ui(source.as_bytes());
        ui.dispatch(Command::SetMode(ViewMode::Text));
        screen(&mut ui, 80, 25);
        for (movement, offset) in [
            (KeyCode::Down, expected[0]),
            (KeyCode::Down, expected[1]),
            (KeyCode::Up, expected[0]),
            (KeyCode::PageDown, expected[2]),
        ] {
            key(&mut ui, movement);
            assert_eq!(ui.editor.cursor(), FileOffset::new(offset));
        }
        let page = screen(&mut ui, 80, 25);
        assert!(page.lines().nth(1).unwrap().contains(page_label));

        key(&mut ui, KeyCode::PageUp);
        assert_eq!(ui.editor.cursor(), FileOffset::new(expected[0]));
        key(&mut ui, KeyCode::Up);
        key(&mut ui, KeyCode::F(5));
        type_text(&mut ui, "321");
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        assert_eq!(bytes(&mut ui), source.as_bytes());
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn text_detects_lf_for_legacy_high_bytes_and_across_the_utf8_sample_boundary() {
    let fixture = b"\x80A\n\x81B";
    let mut legacy = ui(fixture);
    legacy.dispatch(Command::SetMode(ViewMode::Text));
    let output = screen(&mut legacy, 80, 25);
    assert!(output.lines().nth(1).unwrap().ends_with("ÇA"));
    assert!(output.lines().nth(2).unwrap().ends_with("üB"));
    key(&mut legacy, KeyCode::Down);
    assert_eq!(legacy.editor.cursor().get(), 3);

    let mut sample = vec![b'x'; 4095];
    sample.extend_from_slice("я\nпосле\n".as_bytes());
    let mut unicode = ui(&sample);
    unicode.dispatch(Command::SetMode(ViewMode::Text));
    unicode.dispatch(Command::Goto(FileOffset::new(4095)));
    let output = screen(&mut unicode, 80, 25);
    assert!(output.lines().nth(1).unwrap().ends_with("я"));
    assert!(output.lines().nth(2).unwrap().ends_with("после"));
    key(&mut unicode, KeyCode::Down);
    assert_eq!(unicode.editor.cursor().get(), 4098);

    let mut sample = vec![b'x'; 4095];
    sample.extend_from_slice(b"\r\na\r\nb");
    let mut crlf = ui(&sample);
    crlf.dispatch(Command::SetMode(ViewMode::Text));
    crlf.dispatch(Command::Goto(FileOffset::new(4095)));
    let frame = screen(&mut crlf, 80, 25);
    assert!(frame.lines().nth(2).unwrap().ends_with("a"));
    key(&mut crlf, KeyCode::Down);
    assert_eq!(crlf.editor.cursor().get(), 4097);
}

#[test]
fn text_utf8_keeps_combining_and_wide_cells_anchored_to_the_source_bytes() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};

    let fixture = "\u{feff}e\u{301}界🙂\nстрока\n";
    let mut ui = ui(fixture.as_bytes());
    ui.dispatch(Command::SetMode(ViewMode::Text));
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    assert_eq!(buffer[(1, 1)].symbol(), "e\u{301}");
    assert_eq!(buffer[(2, 1)].symbol(), "界");
    assert_eq!(buffer[(4, 1)].symbol(), "🙂");
    pointer(&mut ui, Down(Left), 3, 1).unwrap();
    assert_eq!(ui.editor.cursor().get() as usize, "\u{feff}e\u{301}".len());
    terminal.draw(|frame| ui.render(frame)).unwrap();
    key(&mut ui, KeyCode::Down);
    assert_eq!(
        ui.editor.cursor().get() as usize,
        "\u{feff}e\u{301}界🙂\n".len()
    );
    assert_eq!(bytes(&mut ui), fixture.as_bytes());
}

#[test]
fn h25_wide_text_hits_survive_horizontal_scroll_and_repeated_resize() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};
    let fixture = "\u{feff}e\u{301}界🙂\tZ\r\nok";
    let mut ui = ui(fixture.as_bytes());
    ui.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut ui, 80, 25);
    if ui.text.horizontal().is_none() {
        key(&mut ui, KeyCode::F(2));
    }
    for width in [80, 23, 100, 23, 80] {
        let mut terminal = Terminal::new(TestBackend::new(width, 25)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(1, 1)].symbol(), "e\u{301}");
        assert_eq!(buffer[(2, 1)].symbol(), "界");
        assert_eq!(buffer[(4, 1)].symbol(), "🙂");
        assert_eq!(buffer[(9, 1)].symbol(), "Z");
        for (column, offset) in [
            (1, 3),
            (2, 6),
            (3, 6),
            (4, 9),
            (5, 9),
            (6, 13),
            (8, 13),
            (9, 14),
        ] {
            pointer(&mut ui, Down(Left), column, 1).unwrap();
            assert_eq!(
                ui.editor.cursor().get(),
                offset,
                "column {column} at width {width}"
            );
            // Native Text uses the selected byte as its next page origin.
            ui.dispatch(Command::Goto(FileOffset::new(0)));
            terminal.draw(|frame| ui.render(frame)).unwrap();
        }
        key(&mut ui, KeyCode::Right);
        terminal.draw(|frame| ui.render(frame)).unwrap();
        assert_eq!(terminal.backend().buffer()[(1, 1)].symbol(), "界");
        pointer(&mut ui, Down(Left), 2, 1).unwrap();
        assert_eq!(ui.editor.cursor().get(), 6);
        ui.dispatch(Command::Goto(FileOffset::new(0)));
        key(&mut ui, KeyCode::Left);
    }
    assert_eq!(bytes(&mut ui), fixture.as_bytes());
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn backward_wrapped_text_keeps_unicode_row_boundaries_beyond_the_read_window() {
    let text = "界".repeat(8000);
    for (bom, scalar_bytes, mut source) in [
        (0, 3, text.as_bytes().to_vec()),
        (
            2,
            2,
            utf16_fixture(&format!("\u{feff}{text}"), Endian::Little),
        ),
        (2, 2, utf16_fixture(&format!("\u{feff}{text}"), Endian::Big)),
    ] {
        source.push(0x80);
        let mut ui = ui(&source);
        ui.dispatch(Command::SetMode(ViewMode::Text));
        key(&mut ui, KeyCode::F(2));
        screen(&mut ui, 80, 25);
        let wide_row = 39 * scalar_bytes;
        let start = bom + 100 * wide_row;
        ui.dispatch(Command::Goto(FileOffset::new(start)));
        key(&mut ui, KeyCode::Down);
        assert_eq!(ui.editor.cursor(), FileOffset::new(start + wide_row));
        key(&mut ui, KeyCode::Up);
        assert_eq!(ui.editor.cursor(), FileOffset::new(start));

        screen(&mut ui, 23, 25);
        key(&mut ui, KeyCode::Up);
        let narrow_start = start - 11 * scalar_bytes;
        assert_eq!(ui.editor.cursor(), FileOffset::new(narrow_start));
        let frame = screen(&mut ui, 23, 25);
        assert!(frame.lines().nth(1).unwrap().starts_with("↑界"));
        assert_eq!(bytes(&mut ui), source);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn backward_unicode_rows_handle_a_clipped_tab_and_a_trailing_crlf() {
    let row = format!("{}x\t", "界".repeat(38));
    let mut source = row.repeat(820).into_bytes();
    let next_line = (source.len() + 2) as u64;
    source.extend_from_slice(b"\r\nend");
    let mut ui = ui(&source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut ui, KeyCode::F(2));
    screen(&mut ui, 80, 25);
    let row_bytes = row.len() as u64;
    let start = 600 * row_bytes;
    ui.dispatch(Command::Goto(FileOffset::new(start)));
    key(&mut ui, KeyCode::PageDown);
    assert_eq!(ui.editor.cursor(), FileOffset::new(start + 23 * row_bytes));
    key(&mut ui, KeyCode::PageUp);
    assert_eq!(ui.editor.cursor(), FileOffset::new(start));

    ui.dispatch(Command::Goto(FileOffset::new(next_line)));
    key(&mut ui, KeyCode::Up);
    assert_eq!(
        ui.editor.cursor(),
        FileOffset::new(next_line - row_bytes - 2)
    );
    key(&mut ui, KeyCode::Down);
    assert_eq!(ui.editor.cursor(), FileOffset::new(next_line));
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn text_resize_retires_mouse_targets_before_redrawing_raw_fallback_bytes() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::Down};

    let source = b"ABC\x80D\nlast";
    let mut ui = ui(source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::Enter);
    let original = screen(&mut ui, 80, 25);
    assert!(original.lines().nth(1).unwrap().ends_with("ABCÇD"));

    let small = screen(&mut ui, 22, 25);
    assert!(small.contains("Resize: at least 23"));
    assert_eq!(pointer(&mut ui, Down(Left), 4, 1), None);
    let footer = 24;
    assert_eq!(pointer(&mut ui, Down(Left), 4, footer), None);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));

    screen(&mut ui, 23, 25);
    assert_eq!(pointer(&mut ui, Down(Left), 4, 1), Some(UiAction::Continue));
    assert_eq!(ui.editor.cursor(), FileOffset::new(3));
    assert_eq!(bytes(&mut ui), source);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn text_utf8_replaces_directional_controls_and_keeps_malformed_bytes_visible() {
    let mut source = "abc\n".repeat(1050).into_bytes();
    let at = source.len() as u64;
    source.extend_from_slice("AB\u{202e}CD\n".as_bytes());
    source.extend_from_slice(b"X\x80Y\nlast");
    let mut ui = ui(&source);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    ui.dispatch(Command::Goto(FileOffset::new(at)));
    let frame = screen(&mut ui, 80, 25);
    assert!(!frame.contains('\u{202e}'));
    assert!(frame.lines().nth(1).unwrap().ends_with("AB�CD"));
    assert!(frame.lines().nth(2).unwrap().ends_with("XÇY"));
    key(&mut ui, KeyCode::Down);
    assert_eq!(ui.editor.cursor().get(), at + "AB\u{202e}CD\n".len() as u64);
    assert_eq!(bytes(&mut ui), source);
}

#[test]
fn extension_catalog_loads_explicit_manifest_and_preserves_edit_and_dialog_context() {
    let mut ui = ui(&[0x10, 0x20, 0x30]);
    let directory = tempfile::tempdir().unwrap();
    let manifest = directory.path().join("café.hxe");
    std::fs::write(
        &manifest,
        hiewbie_core::extensions::pack("hiewbie-extension 4\nkind=operation\nid=example\nname=Test complement\noperation=invert-block\n", None).unwrap(),
    )
    .unwrap();
    control(&mut ui, KeyCode::Char('k'));
    key(&mut ui, KeyCode::F(11));
    let layout = screen(&mut ui, 80, 25);
    for expected in [
        "╔",
        "╝",
        "[x]",
        "Extensions",
        "First block byte",
        "HEM helper is not installed",
    ] {
        assert!(layout.contains(expected), "{expected} missing in {layout}");
    }
    let _ = screen(&mut ui, 2, 3);
    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 80, 25);
    assert!(
        help.lines().any(|row| row.contains("F2")
            && row.contains("Path")
            && row.contains("Load an .hxe file or add a native library")),
        "F2 Help must show both path choices at 80 columns:\n{help}"
    );
    key(&mut ui, KeyCode::Char(' '));
    assert!(ui.has_input_caret());
    let path = manifest.to_str().unwrap();
    ui.paste(&format!("{path}\n"));
    assert!(screen(&mut ui, 80, 25).contains("Paste contains control characters"));
    ui.paste(path);
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[StringEdit]"));
    assert!(!ui.has_input_caret());
    ui.paste("bad.hxe");
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("café.hxe"));
    assert!(!screen(&mut ui, 80, 25).contains("Test complement"));
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Test complement"));
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::PageDown);
    assert!(screen(&mut ui, 80, 25).contains("History"));
    key(&mut ui, KeyCode::Enter);
    assert!(ui.has_input_caret());
    assert!(screen(&mut ui, 80, 25).contains("café.hxe"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), [0x10, 0x20, 0x30]);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), [0xef, 0xdf, 0xcf]);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), [0x10, 0x20, 0x30]);
    key(&mut ui, KeyCode::Char('A'));
    assert_eq!(ui.pending_nibble, Some(0xa));
    control(&mut ui, KeyCode::Char('n'));
    assert!(ui.dialog.is_none());
    assert_eq!(ui.pending_nibble, Some(0xa));
}

#[path = "../../../../tests/fixtures/pe_directories.rs"]
mod pe_checksum_fixture;

#[test]
fn pe_checksum_preview_cancels_from_header_and_undoes_as_one_edit() {
    let mut original = pe_checksum_fixture::sample(0x8664);
    original.resize(2 * hiewbie_core::MAX_READ_BYTES + 1, 0);
    pe_checksum_fixture::dword(&mut original, 0xd8, 0x1200_0000);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('c'));
    assert!(ui.checksum_scanning());
    let progress = screen(&mut ui, 80, 25);
    assert!(progress.contains("0 / 131073 bytes"));
    // A press on the close box stops a run, as Esc does. The next frame has no
    // such window, so the same press goes to the document again.
    let (close_row, line) = progress
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains("[x]"))
        .unwrap();
    let column = line[..line.find("[x]").unwrap()].chars().count() as u16 + 1;
    let press = |column| {
        use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
        mouse::progress_click(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row: close_row as u16,
            modifiers: KeyModifiers::NONE,
        }))
    };
    assert_eq!(
        press(column),
        Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
    );
    assert!(matches!(press(column + 2), Event::Mouse(_)));
    screen(&mut self::ui(&original), 80, 25);
    assert!(matches!(press(column), Event::Mouse(_)));
    let footer = progress.lines().last().unwrap();
    assert!(!footer.contains("Edit"), "{footer}");
    assert!(!footer.contains("Search"), "{footer}");
    assert!(!footer.contains("Help"), "{footer}");
    key(&mut ui, KeyCode::F(1));
    assert!(ui.checksum_scanning());
    key(&mut ui, KeyCode::Enter);
    assert!(ui.checksum_scanning());
    key(&mut ui, KeyCode::Esc);
    assert!(matches!(ui.dialog, Some(Dialog::Analysis(_))));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.is_editing());

    key(&mut ui, KeyCode::Char('c'));
    let result = pe_checksum::calculate(&mut ui.editor, |_| Ok(None), |_, _| Ok(())).unwrap();
    ui.complete_checksum(result);
    let ready = screen(&mut ui, 80, 25);
    assert!(ready.contains("FO 0xD8  12000000 ->"));
    assert!(ready.contains("Certificate present."));
    assert!(!ready.contains("F9 saves"));
    let footer = ready.lines().last().unwrap();
    assert!(footer.contains("Help"), "{footer}");
    assert!(!footer.contains("Edit"), "{footer}");
    assert!(!footer.contains("Search"), "{footer}");
    key(&mut ui, KeyCode::F(9));
    assert_eq!(screen(&mut ui, 80, 25), ready);
    assert!(!ui.editor.is_editing());
    control(&mut ui, KeyCode::Char('g'));
    assert!(screen(&mut ui, 80, 25).contains("[PE checksum review]"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(screen(&mut ui, 80, 25), ready);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.is_editing());
    key(&mut ui, KeyCode::F(1));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), ready);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    let edited = bytes(&mut ui);
    assert_eq!(edited[..0xd8], original[..0xd8]);
    assert_ne!(edited[0xd8..0xdc], original[0xd8..0xdc]);
    assert_eq!(edited[0xdc..], original[0xdc..]);
    assert_eq!(ui.editor.cursor().get(), 0);
    control(&mut ui, KeyCode::Char('u'));
    let review = screen(&mut ui, 100, 25);
    assert!(review.contains("excluded from the Authenticode"));
    key(&mut ui, KeyCode::Esc);
    ui.editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn offset_dialogs_match_reference_dimensions_and_follow_checked_targets() {
    let mut original = vec![0; 0x400];
    original[0x20] = 0x40;
    original[0x80..0x84].copy_from_slice(&[0xf0, 0xff, 0xff, 0xff]);
    original[0x40..0x44].copy_from_slice(b"TEST");
    let mut ui = ui(&original);
    ui.dispatch(Command::Goto(FileOffset::new(0x20)));
    let shift_f = |ui: &mut Ui<MemorySource>, number| {
        ui.key(KeyEvent::new(KeyCode::F(number), KeyModifiers::SHIFT));
    };

    shift_f(&mut ui, 9);
    let table = screen(&mut ui, 80, 25);
    assert!(table.lines().last().unwrap().contains("Help"));
    assert_eq!(table.lines().nth(3).unwrap().chars().nth(19), Some('╔'));
    assert!(table.lines().nth(4).unwrap().contains("00000020: 00000040"));
    assert!(
        table
            .lines()
            .nth(12)
            .unwrap()
            .contains("00000040: 54534554")
    );
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.cursor().get(), 0x20);
    shift_f(&mut ui, 9);
    key(&mut ui, KeyCode::Down);
    let selection = screen(&mut ui, 80, 25);
    control(&mut ui, KeyCode::Char('g'));
    let help = screen(&mut ui, 80, 25);
    assert!(help.contains("[Offset table]"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), selection);
    key(&mut ui, KeyCode::F(1));
    assert_eq!(screen(&mut ui, 80, 25), help);
    key(&mut ui, KeyCode::Backspace);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(screen(&mut ui, 80, 25), selection);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 0x24);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 0x20);
    shift_f(&mut ui, 9);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x40);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 0x20);

    shift_f(&mut ui, 10);
    let go = screen(&mut ui, 80, 25);
    assert!(go.lines().last().unwrap().contains("Help"));
    assert_eq!(go.lines().nth(10).unwrap().chars().nth(25), Some('╔'));
    assert!(go.lines().nth(10).unwrap().contains(" Go to "));
    assert!(go.lines().nth(11).unwrap().contains("0040 │ Hex"));
    assert!(go.lines().nth(12).unwrap().contains("0040 │ Code"));
    control(&mut ui, KeyCode::Char('g'));
    assert!(screen(&mut ui, 80, 25).contains("[Go to cursor offset]"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), go);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(
        (ui.editor.mode(), ui.editor.cursor().get()),
        (ViewMode::Code, 0x40)
    );
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(
        (ui.editor.mode(), ui.editor.cursor().get()),
        (ViewMode::Hex, 0x20)
    );

    ui.dispatch(Command::Goto(FileOffset::new(0x80)));
    shift_f(&mut ui, 11);
    let jump = screen(&mut ui, 80, 25);
    assert!(jump.lines().last().unwrap().contains("Help"));
    assert_eq!(jump.lines().nth(9).unwrap().chars().nth(33), Some('╔'));
    for (index, digits) in ["F0", "FFF0", "F0FF", "FFFFFFF0", "F0FFFFFF"]
        .into_iter()
        .enumerate()
    {
        let row: String = jump
            .lines()
            .nth(10 + index)
            .unwrap()
            .chars()
            .skip(35)
            .take(10)
            .collect();
        assert_eq!(row, format!("{digits:>9} "));
    }
    control(&mut ui, KeyCode::Char('g'));
    assert!(screen(&mut ui, 80, 25).contains("[Go to cursor offset]"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), jump);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Jump out of file"));
    assert_eq!(ui.editor.cursor().get(), 0x80);
    key(&mut ui, KeyCode::Esc);
    shift_f(&mut ui, 11);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x170);
    assert_unchanged(&mut ui, &original);
}

#[test]
fn offset_pickers_use_pointer_selection_and_checked_keyboard_actions() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEventKind::*};

    let mut original = vec![0; 0x403];
    original[0x20] = 0x40;
    original[0x24] = 0x50;
    original[0x80..0x82].copy_from_slice(&[0x40, 0x01]);
    original[0x3fd] = 0x50;

    let find_cell = |frame: &str, needle: &str| {
        frame
            .lines()
            .enumerate()
            .find_map(|(y, line)| {
                let x = line.find(needle)?;
                Some((line[..x].chars().count() as u16, y as u16))
            })
            .unwrap_or_else(|| panic!("missing {needle:?} in {frame}"))
    };
    let click = |ui: &mut Ui<MemorySource>, (x, y)| {
        pointer(ui, Down(Left), x, y);
        pointer(ui, Up(Left), x, y)
    };
    let open = |ui: &mut Ui<MemorySource>, slot, offset| {
        ui.dispatch(Command::Goto(FileOffset::new(offset)));
        ui.key(KeyEvent::new(KeyCode::F(slot), KeyModifiers::SHIFT));
    };

    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = ui(&original);
        for (slot, origin, needle, target, mode) in [
            (9, 0x20, "00000024: 00000050", 0x50, ViewMode::Hex),
            (10, 0x20, "0040 │ Code", 0x40, ViewMode::Code),
            (11, 0x80, " 0140 ", 0x1c0, ViewMode::Hex),
        ] {
            open(&mut ui, slot, origin);
            let start = ui.top;
            let position = find_cell(&screen(&mut ui, width, height), needle);
            click(&mut ui, position);
            assert!(matches!(ui.dialog, Some(Dialog::CursorOffsets(_))));
            assert_eq!(ui.editor.cursor().get(), origin);
            click(&mut ui, position);
            if slot == 9 {
                assert!(matches!(ui.dialog, Some(Dialog::CursorOffsets(_))));
                key(&mut ui, KeyCode::Enter);
            }
            assert!(ui.dialog.is_none());
            assert_eq!(ui.editor.cursor().get(), target);
            assert_eq!(ui.editor.mode(), mode);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), origin);
            assert_eq!(ui.editor.mode(), ViewMode::Hex);
            assert_eq!(ui.top, start);
        }

        open(&mut ui, 9, 0x401);
        let frame = screen(&mut ui, width, height);
        let last = find_cell(&frame, "000003FD: 00000050");
        assert!(!frame.contains("00000401: 00000000"));
        let blank = (last.0, last.1 + 1);
        assert!(click(&mut ui, blank).is_none());
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor().get(), 0x50);

        open(&mut ui, 10, 0x20);
        let frame = screen(&mut ui, width, height);
        let code_row = find_cell(&frame, "0040 │ Code");
        let close = find_cell(&frame, "[x]");
        let start = ui.top;
        click(&mut ui, code_row);
        key(&mut ui, KeyCode::F(1));
        screen(&mut ui, width, height);
        click(&mut ui, code_row);
        click(&mut ui, code_row);
        assert!(ui.active_help().is_some());
        key(&mut ui, KeyCode::Esc);
        click(&mut ui, close);
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor().get(), 0x20);
        assert_eq!(ui.top, start);

        open(&mut ui, 10, 0x20);
        let position = find_cell(&screen(&mut ui, width, height), "0040 │ Code");
        pointer(&mut ui, Down(Left), position.0, position.1);
        let resized = find_cell(&screen(&mut ui, width + 4, height), "0040 │ Code");
        assert!(pointer(&mut ui, Up(Left), resized.0, resized.1).is_none());
        click(&mut ui, resized);
        assert!(matches!(ui.dialog, Some(Dialog::CursorOffsets(_))));
        key(&mut ui, KeyCode::Esc);
        assert_eq!(ui.editor.cursor().get(), 0x20);
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn alt_f1_shows_raw_pe_coordinates_and_preserves_dotted_goto() {
    let original = pe_fixture();
    let mut ui = ui(&original);
    let alt_f1 = |ui: &mut Ui<MemorySource>| {
        ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::ALT));
    };
    ui.dispatch(Command::Goto(FileOffset::new(0x200)));
    let title = |ui: &mut Ui<MemorySource>| screen(ui, 80, 25).lines().next().unwrap().to_owned();
    assert!(title(&mut ui).contains("PE+.00000001`40001000"));
    alt_f1(&mut ui);
    assert!(title(&mut ui).contains("PE+ 00000000`00000200"));
    assert_eq!(ui.editor.cursor().get(), 0x200);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    let code = screen(&mut ui, 80, 25);
    assert!(code.lines().nth(1).unwrap().starts_with("↑ 00000200: EB04"));
    assert!(code.contains("000000206 --↓1"));
    key(&mut ui, KeyCode::Char('1'));
    assert_eq!(ui.editor.cursor().get(), 0x206);
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), 0x200);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    assert!(title(&mut ui).contains("PE+ 00000000`00000200"));
    alt_f1(&mut ui);
    assert!(title(&mut ui).contains("PE+ 00000000`00000200"));

    ui.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, ".1040");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x240);
    assert!(title(&mut ui).contains("PE+ 00000000`00000240"));
    alt_f1(&mut ui);
    assert!(title(&mut ui).contains("PE+.00000001`40001040"));

    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "A");
    alt_f1(&mut ui);
    assert_eq!(ui.pending_nibble, Some(0xa));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn pe32_title_keeps_format_and_address_together_in_each_view() {
    let mut ui = ui(&pe_navigation::pe32());
    ui.dispatch(Command::Goto(FileOffset::new(0x200)));
    for mode in [ViewMode::Hex, ViewMode::Code, ViewMode::Text] {
        ui.dispatch(Command::SetMode(mode));
        let frame = screen(&mut ui, 80, 25);
        let title = frame.lines().next().unwrap();
        let expected = if mode == ViewMode::Code {
            "a32 PE .00401000│"
        } else {
            "PE .00401000│"
        };
        assert!(title.contains(expected), "{title}");
    }
}

#[test]
fn document_help_and_modifier_menu_use_the_active_function_bindings() {
    use hiewbie_core::FileNavigation;

    let mut ui = ui(b"ABCD");
    ui.file_choices.other_argument = true;
    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 132, 100);
    assert!(help.contains("F2       - PutBlk - Finish marking a block with * before exporting"));
    assert!(help.contains("Shift-F5 - CpyBlk - Finish marking a block first"));
    assert!(help.contains("Alt-F4   - ReLoad - Reopen the current path"));
    assert!(help.contains("Ctrl-F3  - Replac"));
    assert!(
        help.contains("Ctrl-F10 - SavSta - Save analysis metadata and native session positions")
    );
    ui.state_enabled = true;
    for (slot, row, description, navigation) in [
        (
            11,
            7,
            "Ctrl-F11 - PrvFil - Open the previous command-line file",
            FileNavigation::PreviousArgument,
        ),
        (
            12,
            8,
            "Ctrl-F12 - NxtFil - Open the next command-line file",
            FileNavigation::NextArgument,
        ),
    ] {
        assert!(help.contains(description));
        key(&mut ui, KeyCode::Esc);
        assert_eq!(
            control(&mut ui, KeyCode::F(slot)),
            UiAction::NavigateFile(navigation)
        );
        key(&mut ui, KeyCode::F(1));
        key(&mut ui, KeyCode::Tab);
        key(&mut ui, KeyCode::Right);
        for _ in 0..row {
            key(&mut ui, KeyCode::Down);
        }
        assert_eq!(
            key(&mut ui, KeyCode::Enter),
            UiAction::NavigateFile(navigation)
        );
        key(&mut ui, KeyCode::F(1));
    }
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Char('*'));
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Char('*'));
    key(&mut ui, KeyCode::F(1));
    let marked = screen(&mut ui, 132, 100);
    assert!(marked.contains("F2       - PutBlk - Request platform export of the fixed file range"));
    assert!(marked.contains("Shift-F5 - CpyBlk - Copy the marked block"));
    assert_eq!(bytes(&mut ui), b"ABCD");
    assert!(!ui.editor.document().is_dirty());

    let editor = Editor::new(Document::new(MemorySource::new(b"ABCD".to_vec())), true);
    let mut read_only = Ui::new(editor, "read-only".into());
    key(&mut read_only, KeyCode::F(1));
    let help = screen(&mut read_only, 132, 100);
    assert!(help.contains("F3       - Edit   - the document is open read-only"));
    assert!(help.contains("Ctrl-F2  - GetBlk - The document is read-only"));
}

#[test]
fn document_help_runs_available_function_rows_through_document_dispatch() {
    use ratatui::crossterm::event::KeyEventKind;

    let fixture = b"ABCD";
    let mut direct = ui(fixture);
    let mut fallback = ui(fixture);

    key(&mut fallback, KeyCode::F(1));
    for _ in 0..10 {
        key(&mut fallback, KeyCode::Down);
    }
    let unavailable = screen(&mut fallback, 100, 25);
    assert!(unavailable.contains("Finish marking a block"));
    key(&mut fallback, KeyCode::Char(' '));
    assert_eq!(screen(&mut fallback, 100, 25), unavailable);
    key(&mut fallback, KeyCode::Esc);

    for (row, slot, modifiers) in [(13, 5, KeyModifiers::NONE), (40, 3, KeyModifiers::SHIFT)] {
        key(&mut fallback, KeyCode::F(1));
        for _ in 0..row {
            key(&mut fallback, KeyCode::Down);
        }
        let selected = screen(&mut fallback, 100, 25);
        fallback.key(KeyEvent::new_with_kind(
            KeyCode::Char(' '),
            KeyModifiers::NONE,
            KeyEventKind::Repeat,
        ));
        assert_eq!(screen(&mut fallback, 100, 25), selected);

        assert_eq!(
            key(&mut fallback, KeyCode::Char(' ')),
            direct.key(KeyEvent::new(KeyCode::F(slot), modifiers))
        );
        assert!(fallback.has_input_caret());
        assert_eq!(screen(&mut fallback, 80, 25), screen(&mut direct, 80, 25));
        key(&mut fallback, KeyCode::Esc);
        key(&mut direct, KeyCode::Esc);
    }
    assert_eq!(bytes(&mut fallback), fixture);
    assert_eq!(fallback.editor.cursor(), FileOffset::new(0));
    assert_eq!(fallback.editor.document().generation(), 0);
    assert!(!fallback.editor.document().is_dirty());
}

#[test]
fn modifier_layers_run_contextual_keys_and_explain_missing_block() {
    let mut ui = ui(b"ABCD");
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("Tab lists modifier keys"));
    key(&mut ui, KeyCode::Tab);
    let shift = screen(&mut ui, 80, 25);
    assert!(shift.contains("Shift function keys"));
    assert!(shift.contains("Finish marking a block first"));
    assert!(shift.lines().last().unwrap().contains("3Insert"));
    // Hex has no Shift+F1, so the first row is the unavailable DelBlk.
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(ui.dialog, Some(Dialog::KeyHints(_))));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(
        ui.dialog,
        Some(Dialog::Input(InputDialog {
            kind: PromptKind::Insert,
            ..
        }))
    ));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(1));
    key(&mut ui, KeyCode::Tab);
    key(&mut ui, KeyCode::Right);
    let control = screen(&mut ui, 80, 25);
    assert!(control.contains("Ctrl function keys"));
    assert!(control.lines().last().unwrap().contains("5Base"));
    key(&mut ui, KeyCode::Right);
    let alt = screen(&mut ui, 80, 25);
    assert!(alt.contains("Alt function keys"));
    assert!(alt.lines().last().unwrap().contains("6String"));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(bytes(&mut ui), b"ABCD");
    assert!(!ui.editor.document().is_dirty());
}

fn plain_command_menu<S: ByteSource>(ui: &mut Ui<S>) {
    key(ui, KeyCode::F(1));
    key(ui, KeyCode::Tab);
    key(ui, KeyCode::Left);
}

#[test]
fn plain_commands_share_edit_effects_with_shortcuts_and_the_core() {
    let mut shortcut = ui(b"ABCD");
    let mut menu = ui(b"ABCD");
    for ui in [&mut shortcut, &mut menu] {
        key(ui, KeyCode::F(3));
        type_text(ui, "FE");
        key(ui, KeyCode::Left);
        assert_eq!(bytes(ui), b"\xfeBCD");
    }

    assert_eq!(key(&mut shortcut, KeyCode::F(3)), UiAction::Continue);
    plain_command_menu(&mut menu);
    let view = screen(&mut menu, 100, 29);
    assert!(view.contains("Plain function keys"));
    assert!(view.contains("Restore the source byte at the cursor"));
    assert!(view.lines().last().unwrap().contains("3Undo"));
    key(&mut menu, KeyCode::Down);
    assert!(screen(&mut menu, 100, 29).contains("edit.restore-byte"));
    assert_eq!(key(&mut menu, KeyCode::Enter), UiAction::Continue);

    let mut core = Editor::new(Document::new(MemorySource::new(b"ABCD".to_vec())), false);
    for (name, arguments) in [
        ("edit.begin", serde_json::json!({})),
        ("edit.write-byte", serde_json::json!({"byte": 0xfe})),
        ("navigate.move", serde_json::json!({"delta": -1})),
        ("edit.restore-byte", serde_json::json!({})),
        ("navigate.move", serde_json::json!({"delta": 1})),
    ] {
        assert!(matches!(
            core.dispatch_named(name, arguments.as_object().unwrap()),
            Ok(Effect::None)
        ));
    }
    for ui in [&mut shortcut, &mut menu] {
        assert_eq!(bytes(ui), b"ABCD");
        assert_eq!(ui.editor.cursor(), core.cursor());
        assert_eq!(
            ui.editor.document().generation(),
            core.document().generation()
        );
        assert_eq!(ui.editor.document().is_dirty(), core.document().is_dirty());
        assert!(ui.dialog.is_none());
        control(ui, KeyCode::Char('z'));
        assert_eq!(bytes(ui), b"\xfeBCD");
    }
}

#[test]
fn plain_commands_route_context_collisions_and_keep_unavailable_rows_visible() {
    let mut shortcut = ui(b"ABCD");
    let mut menu = ui(b"ABCD");
    let width = 100;
    let height = 29;
    let bar = screen(&mut shortcut, width, height);
    assert!(bar.lines().last().unwrap().contains(HEM_BAR_LABEL));
    assert_eq!(key(&mut shortcut, KeyCode::F(2)), UiAction::Continue);
    assert!(shortcut.message.contains("Finish marking a block"));

    plain_command_menu(&mut menu);
    assert!(screen(&mut menu, width, height).contains("Finish marking a block"));
    key(&mut menu, KeyCode::Down);
    key(&mut menu, KeyCode::Enter);
    assert!(matches!(menu.dialog, Some(Dialog::KeyHints(_))));
    key(&mut menu, KeyCode::Esc);
    key(&mut menu, KeyCode::Esc);

    assert_eq!(key(&mut shortcut, KeyCode::F(11)), UiAction::Continue);
    assert!(matches!(shortcut.dialog, Some(Dialog::Extensions(_))));
    plain_command_menu(&mut menu);
    for _ in 0..10 {
        key(&mut menu, KeyCode::Down);
    }
    assert_eq!(key(&mut menu, KeyCode::Enter), UiAction::Continue);
    assert!(matches!(menu.dialog, Some(Dialog::Extensions(_))));

    let mut text = ui(b"ABCD");
    text.dispatch(Command::SetMode(ViewMode::Text));
    assert_eq!(key(&mut text, KeyCode::F(8)), UiAction::Continue);
    assert!(matches!(text.dialog, Some(Dialog::TextEncoding(_))));
    key(&mut text, KeyCode::Esc);
    plain_command_menu(&mut text);
    // Text viewing has no F3 command.
    for _ in 0..6 {
        key(&mut text, KeyCode::Down);
    }
    assert_eq!(key(&mut text, KeyCode::Enter), UiAction::Continue);
    assert!(matches!(text.dialog, Some(Dialog::TextEncoding(_))));
}

fn index_command(ui: &mut Ui<MemorySource>, command: &str) -> UiAction {
    key(ui, KeyCode::F(1));
    key(ui, KeyCode::Char('/'));
    type_text(ui, command);
    key(ui, KeyCode::Enter)
}

pub(super) fn pe_relocation_view() -> Ui<MemorySource> {
    let mut app = ui(&pe_checksum_fixture::sample(0x14c));
    app.dispatch(Command::SetMode(ViewMode::Code));
    app
}

#[test]
fn relocation_digits_cover_only_the_loader_write_in_decode_and_hex() {
    use ratatui::style::Color;

    let mut dos = structures::dos::far_jump_mz();
    dos[0x74] = 0x9a;
    let (pe, _, _) = pe_checksum_fixture::many_base_relocations(0x14c);
    let (wide, _, _) = pe_checksum_fixture::many_base_relocations(0x8664);
    for (image, at, digits, prefix) in [
        (dos, 0x74, "9A04000100", 3),
        (pe, 0x92a0, "B8B0104000", 1),
        (wide, 0x92a0, "48B8B010400000000000", 2),
    ] {
        for mode in [ViewMode::Code, ViewMode::Hex] {
            let mut app = ui(&image);
            app.dispatch(Command::SetMode(mode));
            app.dispatch(Command::Goto(FileOffset::new(at)));
            app.code_opcode_bytes = Some(12);
            let mut terminal = Terminal::new(TestBackend::new(120, 25)).unwrap();
            for editing in [false, true] {
                if editing {
                    key(&mut app, KeyCode::F(3));
                }
                assert_eq!(app.editor.is_editing(), editing);
                terminal.draw(|frame| app.render(frame)).unwrap();
                let cells = terminal.backend().buffer();
                let step = if mode == ViewMode::Hex { 3 } else { 2 };
                let (x, y) = (1..24)
                    .find_map(|y| {
                        (1..120 - (digits.len() as u16 / 2) * step)
                            .find(|&x| {
                                digits.chars().enumerate().all(|(i, c)| {
                                    let col = x + (i / 2) as u16 * step + (i % 2) as u16;
                                    cells[(col, y)].symbol().starts_with(c)
                                })
                            })
                            .map(|x| (x, y))
                    })
                    .expect("visible instruction bytes");
                for i in 0..digits.len() / 2 {
                    let col = x + i as u16 * step;
                    for digit in [col, col + 1] {
                        let cell = &cells[(digit, y)];
                        if i == 0 && !editing {
                            assert_eq!(cell.bg, Color::Gray);
                        } else {
                            let fg = if i >= prefix {
                                Color::Cyan
                            } else {
                                Color::LightCyan
                            };
                            assert_eq!(
                                (cell.fg, cell.bg),
                                (fg, Color::Blue),
                                "{mode:?} {editing} {digits} byte {i}"
                            );
                        }
                    }
                    if mode == ViewMode::Hex {
                        assert_eq!(cells[(col + 2, y)].fg, Color::LightCyan);
                    }
                }
            }
        }
    }
}

#[test]
fn relocation_digits_follow_physical_bytes_in_word_view_and_after_an_edit() {
    use crate::settings::Theme;
    use ratatui::style::{Color, Modifier};

    let mut app = ui(&structures::dos::far_jump_mz());
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app.dispatch(Command::Goto(FileOffset::new(0x74)));
    app.key(KeyEvent::new(KeyCode::F(8), KeyModifiers::ALT));
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::F(3));
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    // 77h is the high byte of one displayed word, 78h the low byte of the next.
    for (record, expected) in [
        (7, [true, false, false, true]),
        (9, [false, false, true, false]),
    ] {
        if record == 9 {
            app.editor
                .document_mut()
                .overwrite(FileOffset::new(0x1c), &[record])
                .unwrap();
        }
        terminal.draw(|frame| app.render(frame)).unwrap();
        let cells = terminal.backend().buffer();
        let (x, y) = (1..24)
            .find_map(|y| {
                let line: String = (0..80).map(|x| cells[(x, y)].symbol()).collect();
                line.find("04EA 0100")
                    .map(|at| (line[..at].chars().count() as u16 + 5, y))
            })
            .expect("word containing the segment");
        for (i, col) in [x, x + 2, x + 5, x + 7].into_iter().enumerate() {
            assert_eq!(cells[(col, y)].fg == Color::Cyan, expected[i]);
        }
    }

    for theme in [Theme::Forest, Theme::Monochrome, Theme::HighContrast] {
        let style = hex_view::relocation_style(hex_view::BYTE_BODY, true, theme);
        let mut cell = ratatui::buffer::Cell::default();
        cell.set_symbol("A").set_style(style);
        assert!(
            palette::adapted(theme, &cell)
                .modifier
                .contains(Modifier::UNDERLINED)
        );
        assert_eq!(
            hex_view::relocation_style(render::MARK, true, theme),
            render::MARK
        );
    }
}

#[test]
fn shift_f8_reaches_large_pe_base_relocation_tables_in_both_widths() {
    for (machine, label) in [(0x14c, "HIGHLOW"), (0x8664, "DIR64")] {
        let (image, at, record) = pe_checksum_fixture::many_base_relocations(machine);
        let mut app = ui(&image);
        app.dispatch(Command::SetMode(ViewMode::Code));
        app.dispatch(Command::Goto(FileOffset::new(at as u64)));
        screen(&mut app, 80, 25);
        let top = app.top;
        app.key(KeyEvent::new(KeyCode::F(8), KeyModifiers::SHIFT));
        let list = screen(&mut app, 80, 25);
        assert!(list.contains(label), "{list}");
        assert!(list.contains(&format!("record {record:08X}")), "{list}");
        assert!(!list.contains("incomplete"));
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.editor.mode(), ViewMode::Hex);
        assert_eq!(app.editor.cursor().get(), record as u64);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.mode(), ViewMode::Code);
        assert_eq!(app.editor.cursor().get(), at as u64);
        assert_eq!(app.top, top);
        assert!(!app.editor.document().is_dirty());
    }
}

#[test]
fn instruction_relocations_open_the_selected_record_and_return_to_decode() {
    let mut image = structures::dos::far_jump_mz();
    image[6..8].copy_from_slice(&2u16.to_le_bytes());
    image[0x20..0x22].copy_from_slice(&5u16.to_le_bytes());
    image[0x22..0x24].copy_from_slice(&3u16.to_le_bytes());
    let mut app = ui(&image);
    app.dispatch(Command::SetMode(ViewMode::Code));
    app.dispatch(Command::Goto(FileOffset::new(0x74)));
    screen(&mut app, 80, 25);
    let cursor = app.editor.cursor();
    let top = app.top;

    app.key(KeyEvent::new(KeyCode::F(8), KeyModifiers::SHIFT));
    let list = screen(&mut app, 80, 25);
    assert!(
        list.contains("Instruction relocations @ 00000074"),
        "{list}"
    );
    assert!(
        list.contains("00000077–00000078  record 0000001C"),
        "{list}"
    );
    assert!(
        list.contains("00000075–00000076  record 00000020"),
        "{list}"
    );
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.editor.cursor(), cursor);
    assert_eq!(app.top, top);

    index_command(&mut app, "analysis.instruction-relocations");
    screen(&mut app, 60, 16);
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.mode(), ViewMode::Hex);
    assert_eq!(app.editor.cursor(), FileOffset::new(0x20));
    assert!(!app.editor.document().is_dirty());
    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.editor.mode(), ViewMode::Code);
    assert_eq!(app.editor.cursor(), cursor);
    assert_eq!(app.top, top);
}

#[test]
fn command_index_runs_the_same_document_controls_as_function_keys() {
    use ViewMode::{Code, Hex, Text};
    let plain = KeyModifiers::NONE;
    let ctrl = KeyModifiers::CONTROL;
    let shift = KeyModifiers::SHIFT;
    let fixture = b"first\tline\nsecond line\nlast line\n";
    for (id, mode, key_code, modifiers) in [
        ("view.help", Hex, KeyCode::F(1), plain),
        ("view.choose-mode", Hex, KeyCode::F(4), plain),
        ("navigate.open-goto", Hex, KeyCode::F(5), plain),
        ("search.open", Hex, KeyCode::F(7), plain),
        ("search.repeat", Hex, KeyCode::F(7), shift),
        ("analysis.open-header", Hex, KeyCode::F(8), plain),
        ("analysis.toggle-x86-arm", Code, KeyCode::F(1), shift),
        ("analysis.choose-profile", Code, KeyCode::Char('a'), ctrl),
        ("analysis.cycle-x86-width", Code, KeyCode::F(1), ctrl),
        ("edit.open-insert", Hex, KeyCode::F(3), shift),
        ("view.quit", Hex, KeyCode::F(10), plain),
        ("text.toggle-wrap", Text, KeyCode::F(2), plain),
        ("text.choose-line-feed", Text, KeyCode::F(6), plain),
        ("text.choose-table", Text, KeyCode::F(8), plain),
        ("text.choose-encoding", Text, KeyCode::F(8), ctrl),
        ("text.toggle-tabs", Text, KeyCode::F(6), ctrl),
    ] {
        let mut physical = ui(fixture);
        let mut catalog = ui(fixture);
        for editor in [&mut physical, &mut catalog] {
            editor.dispatch(Command::SetMode(mode));
            editor.dispatch(Command::SetDecodeMode(Some(
                hiewbie_core::instructions::DecodeMode::X86_64,
            )));
            screen(editor, 80, 25);
        }
        assert_eq!(
            index_command(&mut catalog, id),
            physical.key(KeyEvent::new(key_code, modifiers)),
            "{id}"
        );
        assert_eq!(
            screen(&mut catalog, 80, 25),
            screen(&mut physical, 80, 25),
            "{id}"
        );
        assert_eq!(catalog.editor.cursor(), physical.editor.cursor(), "{id}");
        assert_eq!(catalog.editor.document().generation(), 0, "{id}");
        assert!(!catalog.editor.document().is_dirty(), "{id}");
        assert_eq!(bytes(&mut catalog), fixture, "{id}");
    }
}

#[test]
fn analysis_catalog_and_help_report_the_same_unavailable_commands_as_dispatch() {
    let fixture = [0xcc; 0x40];
    let plain = KeyModifiers::NONE;
    let alt = KeyModifiers::ALT;
    for (id, slot, modifiers, profile, editing, reason) in [
        (
            "analysis.find-references",
            6,
            plain,
            DecodeMode::Aarch64,
            false,
            "AArch64 reference search requires little-endian instruction bytes",
        ),
        (
            "edit.open-assembly",
            2,
            plain,
            DecodeMode::Aarch64,
            true,
            "No assembler for this architecture and byte order",
        ),
        (
            "edit.nop-instruction",
            2,
            alt,
            DecodeMode::Aarch64,
            true,
            "No assembler for this architecture and byte order",
        ),
    ] {
        let mut terminal = ui(&fixture);
        terminal.dispatch(Command::SetMode(ViewMode::Code));
        terminal.dispatch(Command::SetDecodeMode(Some(profile)));
        if profile == DecodeMode::Aarch64 {
            terminal.dispatch(Command::SetEndian(Some(hiewbie_core::formats::Endian::Big)));
        }
        if editing {
            key(&mut terminal, KeyCode::F(3));
        }
        assert_eq!(
            terminal
                .editor
                .dispatch_named(id, &serde_json::Map::new())
                .unwrap_err()
                .to_string(),
            reason,
            "{id}",
        );
        key(&mut terminal, KeyCode::F(1));
        let help = screen(&mut terminal, 140, 87);
        assert!(
            help.contains(reason),
            "{id} did not appear with its reason in Help:\n{help}"
        );
        key(&mut terminal, KeyCode::Esc);

        index_command(&mut terminal, id);
        assert!(
            matches!(terminal.dialog, Some(Dialog::CommandIndex(_))),
            "{id}"
        );
        assert!(screen(&mut terminal, 100, 25).contains(reason), "{id}");
        key(&mut terminal, KeyCode::Esc);
        key(&mut terminal, KeyCode::Esc);

        terminal.key(KeyEvent::new(KeyCode::F(slot), modifiers));
        assert!(screen(&mut terminal, 100, 25).contains(reason), "{id}");
        assert!(terminal.dialog.is_none());
        assert!(!terminal.editor.is_searching());
        assert_eq!(terminal.editor.is_editing(), editing);
        assert_eq!(terminal.editor.document().generation(), 0);
        assert_eq!(bytes(&mut terminal), fixture);
    }
}

#[test]
fn analysis_catalog_and_shortcuts_produce_the_same_hits_and_instruction_edit() {
    let mut fixture = [0xcc; 0x40];
    fixture[..2].copy_from_slice(&[0xeb, 0x1e]);
    fixture[8..13].copy_from_slice(&[0xe8, 0x13, 0, 0, 0]);
    let mut physical = ui(&fixture);
    let mut catalog = ui(&fixture);
    for terminal in [&mut physical, &mut catalog] {
        terminal.dispatch(Command::Goto(FileOffset::new(0x20)));
    }
    for (id, modifiers, hit) in [
        ("analysis.find-references", KeyModifiers::NONE, 0),
        ("analysis.next-reference", KeyModifiers::CONTROL, 8),
    ] {
        physical.key(KeyEvent::new(KeyCode::F(6), modifiers));
        index_command(&mut catalog, id);
        assert_eq!(screen(&mut catalog, 80, 25), screen(&mut physical, 80, 25));
        for terminal in [&mut physical, &mut catalog] {
            assert!(terminal.editor.is_searching_references());
            terminal.advance_search();
            assert_eq!(terminal.editor.mode(), ViewMode::Code);
            assert_eq!(terminal.editor.cursor(), FileOffset::new(hit));
        }
    }

    for terminal in [&mut physical, &mut catalog] {
        terminal.dispatch(Command::Goto(FileOffset::new(0x20)));
        key(terminal, KeyCode::F(3));
    }
    key(&mut physical, KeyCode::F(2));
    index_command(&mut catalog, "edit.open-assembly");
    assert!(matches!(catalog.dialog, Some(Dialog::Assembly(_))));
    assert_eq!(screen(&mut catalog, 80, 25), screen(&mut physical, 80, 25));
    for terminal in [&mut physical, &mut catalog] {
        key(terminal, KeyCode::Esc);
    }
    physical.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT));
    index_command(&mut catalog, "edit.nop-instruction");
    let mut expected = fixture;
    expected[0x20] = 0x90;
    for terminal in [&mut physical, &mut catalog] {
        assert!(terminal.dialog.is_none());
        assert!(terminal.editor.is_editing());
        // HIEW 8.63 leaves the cursor on the NOPs.
        assert_eq!(terminal.editor.cursor(), FileOffset::new(0x20));
        assert_eq!(terminal.editor.document().generation(), 1);
        assert_eq!(bytes(terminal), expected);
        control(terminal, KeyCode::Char('z'));
        assert_eq!(bytes(terminal), fixture);
    }
}

#[test]
fn command_index_view_controls_report_context_and_keep_pending_input() {
    let mut ui = ui(b"ABCD");
    index_command(&mut ui, "text.choose-encoding");
    assert!(screen(&mut ui, 100, 25).contains("Available in Text view"));
    for _ in 0..2 {
        key(&mut ui, KeyCode::Esc);
    }
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "A");
    index_command(&mut ui, "view.choose-mode");
    assert!(screen(&mut ui, 100, 25).contains("Finish the edit transaction first"));
    for _ in 0..2 {
        key(&mut ui, KeyCode::Esc);
    }
    index_command(&mut ui, "view.help");
    assert!(screen(&mut ui, 80, 25).contains("[HexEdit]"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.pending_nibble, Some(0xA));
    index_command(&mut ui, "edit.open-insert");
    assert!(matches!(
        ui.dialog,
        Some(Dialog::Input(InputDialog {
            kind: PromptKind::Insert,
            ..
        }))
    ));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.pending_nibble, Some(0xA));
    assert!(ui.editor.is_editing());
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(bytes(&mut ui), b"ABCD");
}

#[test]
fn integer_catalog_uses_the_same_transaction_guard_as_dispatch_and_help() {
    let original = b"ABCDEFGH";
    for (mode, editing, read_only, reason) in [
        (
            ViewMode::Hex,
            false,
            false,
            "begin an edit transaction first",
        ),
        (ViewMode::Hex, false, true, "the document is open read-only"),
        (
            ViewMode::Text,
            true,
            false,
            "integer editors are available in Hex and Decode edit",
        ),
    ] {
        let mut editor = Editor::new(
            Document::new(MemorySource::new(original.to_vec())),
            read_only,
        );
        editor.dispatch(Command::SetMode(mode)).unwrap();
        if editing {
            editor.dispatch(Command::BeginEdit).unwrap();
        }
        let mut terminal = Ui::new(editor, "numeric fixture".into());
        for (id, arguments) in [
            (
                "edit.open-integer",
                serde_json::json!({"editor": "byte-bits"}),
            ),
            (
                "edit.write-integer",
                serde_json::json!({
                    "offset": 0, "width": "byte", "order": "little", "value": 0
                }),
            ),
        ] {
            let error = terminal
                .editor
                .dispatch_named(id, arguments.as_object().unwrap())
                .unwrap_err();
            assert_eq!(error.to_string(), reason, "{id} in {mode:?}");
            index_command(&mut terminal, id);
            let frame = screen(&mut terminal, 100, 25);
            assert!(frame.contains(reason), "{id} in {mode:?}: {frame}");
            assert!(!frame.contains("(required)"), "{id} in {mode:?}");
            key(&mut terminal, KeyCode::Esc);
            key(&mut terminal, KeyCode::Esc);
            assert_eq!(bytes(&mut terminal), original);
            assert_eq!(terminal.editor.document().generation(), 0);
        }
    }
}

#[test]
fn integer_catalog_and_shortcuts_preserve_the_pending_digit_until_a_write() {
    let original = b"ABCDEFGH";
    let mut physical = ui(original);
    let mut catalog = ui(original);
    for terminal in [&mut physical, &mut catalog] {
        key(terminal, KeyCode::F(3));
        type_text(terminal, "A");
    }

    for (slot, modifiers, kind) in [
        (4, KeyModifiers::NONE, "byte-bits"),
        (5, KeyModifiers::NONE, "word-bits"),
        (6, KeyModifiers::NONE, "dword-bits"),
        (3, KeyModifiers::ALT, "dword-value"),
        (4, KeyModifiers::ALT, "qword-value"),
    ] {
        physical.key(KeyEvent::new(KeyCode::F(slot), modifiers));
        index_command(&mut catalog, "edit.open-integer");
        control(&mut catalog, KeyCode::Char('u'));
        catalog.paste(&format!(r#"{{"editor":"{kind}"}}"#));
        key(&mut catalog, KeyCode::Enter);
        assert!(matches!(catalog.dialog, Some(Dialog::Integer(_))), "{kind}");
        assert_eq!(screen(&mut catalog, 80, 25), screen(&mut physical, 80, 25));
        for terminal in [&mut physical, &mut catalog] {
            key(terminal, KeyCode::Esc);
            assert_eq!(terminal.pending_nibble, Some(10));
            assert_eq!(terminal.editor.document().generation(), 0);
            assert_eq!(bytes(terminal), original);
        }
    }

    index_command(&mut catalog, "edit.write-integer");
    control(&mut catalog, KeyCode::Char('u'));
    catalog.paste(r#"{"offset":0,"width":"byte","order":"little","value":256}"#);
    key(&mut catalog, KeyCode::Enter);
    assert!(screen(&mut catalog, 100, 25).contains("value does not fit the selected width"));
    assert_eq!(catalog.pending_nibble, Some(10));
    assert_eq!(catalog.editor.document().generation(), 0);
    assert_eq!(bytes(&mut catalog), original);

    control(&mut catalog, KeyCode::Char('u'));
    catalog.paste(r#"{"offset":0,"width":"byte","order":"little","value":65}"#);
    key(&mut catalog, KeyCode::Enter);
    assert_eq!(catalog.pending_nibble, Some(10));
    assert_eq!(catalog.editor.document().generation(), 0);

    index_command(&mut catalog, "edit.write-integer");
    control(&mut catalog, KeyCode::Char('u'));
    catalog.paste(r#"{"offset":0,"width":"byte","order":"little","value":33}"#);
    key(&mut catalog, KeyCode::Enter);
    key(&mut physical, KeyCode::F(4));
    key(&mut physical, KeyCode::F(2));
    key(&mut physical, KeyCode::Enter);
    let mut headless = ui(original).editor;
    headless.dispatch(Command::BeginEdit).unwrap();
    headless
        .dispatch_named(
            "edit.write-integer",
            serde_json::json!({
                "offset": 0, "width": "byte", "order": "little", "value": 33
            })
            .as_object()
            .unwrap(),
        )
        .unwrap();
    // The panel advances past its field. Explicit-target writes do not move.
    assert_eq!(physical.editor.cursor().get(), 1);
    assert_eq!(catalog.editor.cursor(), headless.cursor());
    for terminal in [&mut physical, &mut catalog] {
        assert_eq!(terminal.pending_nibble, None);
        assert!(terminal.dialog.is_none());
        assert!(terminal.editor.is_editing());
        assert_eq!(
            terminal.editor.document().generation(),
            headless.document().generation()
        );
        assert_eq!(bytes(terminal), b"\x21BCDEFGH");
        control(terminal, KeyCode::Char('z'));
        assert_eq!(bytes(terminal), original);
    }
}

#[test]
fn command_index_validates_arguments_and_matches_keyboard_editing() {
    let mut menu = ui(b"ABCD");
    let mut shortcut = ui(b"ABCD");
    assert_eq!(index_command(&mut menu, "edit.begin"), UiAction::Continue);
    key(&mut shortcut, KeyCode::F(3));

    index_command(&mut menu, "navigate.goto");
    let form = screen(&mut menu, 80, 25);
    assert!(form.contains("offset (required)"));
    let generation = menu.editor.document().generation();
    key(&mut menu, KeyCode::Enter);
    assert!(screen(&mut menu, 80, 25).contains("missing command argument offset"));
    assert_eq!(menu.editor.document().generation(), generation);

    control(&mut menu, KeyCode::Char('u'));
    menu.paste("{\"offset\":\"0x1\"}");
    assert_eq!(menu.editor.cursor(), FileOffset::new(0));
    key(&mut menu, KeyCode::Enter);
    key(&mut shortcut, KeyCode::Right);
    key(&mut shortcut, KeyCode::Right);
    assert_eq!(menu.editor.cursor(), shortcut.editor.cursor());

    index_command(&mut menu, "edit.write-byte");
    control(&mut menu, KeyCode::Char('u'));
    menu.paste("{\"byte\":254}\x1bOP\n");
    assert!(screen(&mut menu, 80, 25).contains("Paste contains control characters"));
    assert_eq!(bytes(&mut menu), b"ABCD");
    menu.paste("{\"byte\":254}");
    key(&mut menu, KeyCode::Enter);
    type_text(&mut shortcut, "FE");
    assert_eq!(bytes(&mut menu), bytes(&mut shortcut));
    assert_eq!(menu.editor.cursor(), shortcut.editor.cursor());
    assert_eq!(
        menu.editor.document().generation(),
        shortcut.editor.document().generation()
    );

    index_command(&mut menu, "edit.undo");
    control(&mut shortcut, KeyCode::Char('z'));
    assert_eq!(bytes(&mut menu), b"ABCD");
    assert_eq!(bytes(&mut menu), bytes(&mut shortcut));
    index_command(&mut menu, "edit.redo");
    control(&mut shortcut, KeyCode::Char('y'));
    assert_eq!(bytes(&mut menu), b"A\xfeCD");
    assert_eq!(bytes(&mut menu), bytes(&mut shortcut));
}

#[test]
fn command_index_prefers_the_exact_id_over_a_longer_match() {
    let mut ui = ui(b"ABCD");
    index_command(&mut ui, "navigate.file-target");
    control(&mut ui, KeyCode::Char('u'));
    ui.paste(r#"{"offset":2}"#);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(2));

    index_command(&mut ui, "navigate.return");
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(ui.editor.document().generation(), 0);
    assert_eq!(bytes(&mut ui), b"ABCD");
}

#[test]
fn command_index_history_recalls_without_running_and_keeps_argument_context() {
    let mut ui = ui(b"ABCD");
    let paste = KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL);
    let no_read = |_| panic!("covered command fields must not read the clipboard");
    index_command(&mut ui, "navigate.goto");
    assert!(ui.has_input_caret());
    control(&mut ui, KeyCode::Char('u'));
    ui.paste(r#"{"offset":2}"#);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(2));
    ui.dispatch(Command::Goto(FileOffset::new(0)));

    key(&mut ui, KeyCode::F(1));
    key(&mut ui, KeyCode::Char('/'));
    type_text(&mut ui, "view.");
    key(&mut ui, KeyCode::Left);
    let filter_draft = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[Command filter]"));
    assert!(!ui.has_input_caret());
    assert!(!ui.clipboard_key(paste, no_read));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), filter_draft);

    key(&mut ui, KeyCode::PageDown);
    assert!(!ui.has_input_caret());
    assert!(screen(&mut ui, 80, 25).contains(" History "));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), filter_draft);
    key(&mut ui, KeyCode::PageDown);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.has_input_caret());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert!(screen(&mut ui, 80, 25).contains("navigate.goto"));
    key(&mut ui, KeyCode::Enter);

    control(&mut ui, KeyCode::Char('u'));
    ui.paste(r#"{"offset":"invalid"}"#);
    key(&mut ui, KeyCode::Enter);
    let rejected = screen(&mut ui, 80, 25);
    assert!(rejected.contains("offset") && rejected.contains("invalid"));
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[Command arguments]"));
    ui.paste(r#"{"offset":3}"#);
    assert!(!ui.clipboard_key(paste, no_read));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(screen(&mut ui, 80, 25), rejected);
    key(&mut ui, KeyCode::PageDown);
    assert!(!ui.has_input_caret());
    ui.paste(r#"{"offset":3}"#);
    assert!(!ui.clipboard_key(paste, no_read));
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains(r#"{"offset":2}"#));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(2));

    index_command(&mut ui, "view.set-mode");
    let other_command = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::PageDown);
    assert!(ui.has_input_caret());
    assert_eq!(screen(&mut ui, 80, 25), other_command);
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(bytes(&mut ui), b"ABCD");
}

#[test]
fn command_index_preserves_pending_input_and_native_confirmations() {
    let mut ui = ui(b"ABCD");
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "A");
    key(&mut ui, KeyCode::F(1));
    key(&mut ui, KeyCode::Tab);
    key(&mut ui, KeyCode::Char('/'));
    type_text(&mut ui, "edit.delete-bytes");
    key(&mut ui, KeyCode::Enter);
    control(&mut ui, KeyCode::Char('u'));
    ui.paste("{\"length\":2}");
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 80, 25).contains("Complete the pending Hex byte"));
    assert_eq!(ui.pending_nibble, Some(10));
    assert!(!ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::Esc);
    assert!(matches!(ui.dialog, Some(Dialog::CommandIndex(_))));
    key(&mut ui, KeyCode::Esc);
    assert!(matches!(ui.dialog, Some(Dialog::KeyHints(_))));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.pending_nibble, Some(10));
    type_text(&mut ui, "5");

    index_command(&mut ui, "edit.delete-bytes");
    control(&mut ui, KeyCode::Char('u'));
    ui.paste("{\"length\":2}");
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(ui.dialog, Some(Dialog::Resize(_))));
    assert_eq!(bytes(&mut ui), b"\xa5BCD");
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), b"\xa5BCD");
    assert!(ui.editor.is_editing());
}

#[test]
fn license_and_modifier_menu_restore_pending_hex_input() {
    let mut ui = ui(b"ABCD");
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "A");
    key(&mut ui, KeyCode::F(1));
    key(&mut ui, KeyCode::Char('i'));
    let license = screen(&mut ui, 80, 25);
    assert!(license.contains("License: MIT"));
    assert!(license.contains(concat!(" hiewbie ", env!("CARGO_PKG_VERSION"), " ")));
    for code in [KeyCode::F(2), KeyCode::Char('i')] {
        assert_eq!(key(&mut ui, code), UiAction::FileInformation);
        assert_eq!(screen(&mut ui, 80, 25), license);
        assert_eq!(ui.pending_nibble, Some(10));
        assert_eq!(bytes(&mut ui), b"ABCD");
    }
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::Continue);
    assert!(matches!(ui.dialog, Some(Dialog::Help(_))));
    key(&mut ui, KeyCode::Tab);
    key(&mut ui, KeyCode::Left);
    key(&mut ui, KeyCode::Left);
    let alt_edit = screen(&mut ui, 80, 25);
    assert!(alt_edit.lines().last().unwrap().contains("3Dword"));
    assert!(alt_edit.lines().last().unwrap().contains("4Qword"));
    assert!(!alt_edit.lines().last().unwrap().contains("6String"));
    key(&mut ui, KeyCode::Char('i'));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(screen(&mut ui, 80, 25), alt_edit);
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.pending_nibble, Some(10));
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(bytes(&mut ui), b"ABCD");
    type_text(&mut ui, "5");
    assert_eq!(bytes(&mut ui), b"\xa5BCD");
    assert!(ui.editor.is_editing());
    assert!(ui.editor.document().is_dirty());
}

#[test]
fn held_modifier_transitions_display_contextual_bar_until_release() {
    let mut ui = ui(b"ABCD");
    let baseline = screen(&mut ui, 80, 25);
    for (held, label) in [
        (KeyModifiers::SHIFT, "3Insert"),
        (KeyModifiers::CONTROL, "5Base"),
        (KeyModifiers::ALT, "6String"),
    ] {
        ui.update_held_modifiers(held, true);
        let frame = screen(&mut ui, 80, 25);
        assert!(frame.lines().last().unwrap().contains(label), "{frame}");
        assert_eq!(
            frame.lines().take(24).collect::<Vec<_>>(),
            baseline.lines().take(24).collect::<Vec<_>>()
        );

        ui.update_held_modifiers(KeyModifiers::empty(), false);
        assert_eq!(screen(&mut ui, 80, 25), baseline);
    }

    ui.update_held_modifiers(KeyModifiers::ALT, true);
    ui.key(KeyEvent::new(KeyCode::F(6), KeyModifiers::ALT));
    assert!(matches!(ui.dialog, Some(Dialog::Strings(_))));
    ui.update_held_modifiers(KeyModifiers::empty(), false);
    key(&mut ui, KeyCode::Esc);
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(bytes(&mut ui), b"ABCD");
}

#[test]
fn held_layers_use_the_hiew_863_labels_and_toggle_states() {
    use KeyModifiers as Mod;

    // Labels measured with registered HIEW 8.63 in a Windows console (#907).
    fn held_row(ui: &mut Ui<MemorySource>, held: KeyModifiers) -> String {
        ui.update_held_modifiers(held, true);
        let frame = screen(ui, 80, 25);
        ui.update_held_modifiers(Mod::NONE, false);
        frame.lines().last().unwrap().to_owned()
    }
    let fixture = b"Line 00 abcdefgh\r\nLine 01 abcdefgh\r\n";
    let mut ui = ui(fixture);
    ui.dispatch(Command::SetMode(ViewMode::Text));
    let control = held_row(&mut ui, Mod::CONTROL);
    assert!(
        control.contains("3Replac") && control.contains("6TabOff"),
        "{control}"
    );
    ui.key(KeyEvent::new(KeyCode::F(6), Mod::CONTROL));
    assert!(held_row(&mut ui, Mod::CONTROL).contains("6TabOn"));
    ui.key(KeyEvent::new(KeyCode::F(6), Mod::CONTROL));
    assert!(held_row(&mut ui, Mod::CONTROL).contains("6TabOff"));

    ui.dispatch(Command::SetMode(ViewMode::Code));
    let alt = held_row(&mut ui, Mod::ALT);
    assert!(alt.contains("5OrdLdr") && alt.contains("91byte"), "{alt}");
    ui.key(KeyEvent::new(KeyCode::F(9), Mod::ALT));
    assert!(ui.editor.reference_bytewise());
    assert!(held_row(&mut ui, Mod::ALT).contains("9Comand"));
    ui.key(KeyEvent::new(KeyCode::F(9), Mod::ALT));
    assert!(!ui.editor.reference_bytewise());

    key(&mut ui, KeyCode::F(3));
    assert!(ui.editor.is_editing());
    assert!(held_row(&mut ui, Mod::ALT).contains("2NOPs"));
    assert!(held_row(&mut ui, Mod::CONTROL).contains("8XorSet"));
    key(&mut ui, KeyCode::Esc);
    assert_unchanged(&mut ui, fixture);
}

#[test]
fn held_pairs_in_edit_use_the_control_and_alt_layers() {
    use KeyModifiers as Mod;

    // Registered HIEW 8.63 (#920): in Hex and Decode edit, held Ctrl+Shift
    // shows the Ctrl bar and Alt+Shift the Alt bar, and their function keys
    // act as the single-modifier chords.
    fn bar(ui: &mut Ui<MemorySource>, width: u16, height: u16) -> String {
        screen(ui, width, height).lines().last().unwrap().to_owned()
    }
    let fixture = b"Line 00 abcdefgh\r\nLine 01 abcdefgh\r\n";
    for (width, height) in [(80, 25), (100, 35)] {
        for mode in [ViewMode::Hex, ViewMode::Code] {
            let mut ui = ui(fixture);
            ui.dispatch(Command::SetMode(mode));
            key(&mut ui, KeyCode::F(3));
            assert!(ui.editor.is_editing());
            for (single, pair) in [
                (Mod::CONTROL, Mod::CONTROL | Mod::SHIFT),
                (Mod::ALT, Mod::ALT | Mod::SHIFT),
            ] {
                ui.update_held_modifiers(single, true);
                let expected = bar(&mut ui, width, height);
                ui.update_held_modifiers(pair, true);
                assert_eq!(bar(&mut ui, width, height), expected, "{mode:?} {pair:?}");
                ui.update_held_modifiers(Mod::NONE, false);
            }

            ui.update_held_modifiers(Mod::CONTROL | Mod::SHIFT, true);
            ui.key(KeyEvent::new(KeyCode::F(8), Mod::CONTROL | Mod::SHIFT));
            ui.update_held_modifiers(Mod::NONE, false);
            assert!(
                matches!(ui.dialog, Some(Dialog::BytePattern(_))),
                "{mode:?}"
            );
            key(&mut ui, KeyCode::Esc);
            assert!(ui.dialog.is_none() && ui.editor.is_editing());

            ui.update_held_modifiers(Mod::ALT | Mod::SHIFT, true);
            ui.key(KeyEvent::new(KeyCode::F(8), Mod::ALT | Mod::SHIFT));
            ui.update_held_modifiers(Mod::NONE, false);
            assert!(
                matches!(ui.dialog, Some(Dialog::TextEncoding(_))),
                "{mode:?}"
            );
            key(&mut ui, KeyCode::Esc);
            assert!(ui.dialog.is_none() && ui.editor.is_editing());
            assert_eq!(bytes(&mut ui), fixture);
            key(&mut ui, KeyCode::Esc);
            assert_unchanged(&mut ui, fixture);
        }
    }
}

#[test]
fn open_search_shows_its_direction_and_area_in_the_title() {
    fn title(ui: &mut Ui<MemorySource>) -> String {
        screen(ui, 80, 25).lines().next().unwrap().to_owned()
    }
    let fixture = b"ABCDEFGH";
    let mut ui = ui(fixture);
    assert!(title(&mut ui).contains("\u{2193}F"));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(2));
    // HIEW 8.63 shows the reversed direction while Search is open.
    assert!(title(&mut ui).contains("\u{2191}F"));
    key(&mut ui, KeyCode::F(4));
    assert!(title(&mut ui).contains("\u{2191}B"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    // FK-42: HIEW 8.63 keeps the canceled direction for the repeat and the
    // canceled direction and area in the title.
    assert_eq!(ui.editor.search_direction(), SearchDirection::Backward);
    assert!(title(&mut ui).contains("\u{2191}B"));
    assert_unchanged(&mut ui, fixture);
}

#[test]
fn canceled_search_keeps_its_direction_and_area_like_hiew() {
    // Registered HIEW 8.63 (FK-42, #920): after F7, F2, F4 and Esc the title
    // shows the canceled direction and area, in Hex and Text and also after
    // an accepted query, Shift+F7 repeats in the canceled direction, and the
    // next Search opens with them.
    let fixture = b"Line 00 abcdefgh\r\nLine 05 ijklmnop\r\n";
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        for mode in [ViewMode::Hex, ViewMode::Text] {
            for accepted in [false, true] {
                let mut app = ui(fixture);
                app.dispatch(Command::SetMode(mode));
                let repeat = KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT);
                if accepted {
                    key(&mut app, KeyCode::F(7));
                    // Search opens in the Hex field in Hex and in the Text field in Text.
                    if mode == ViewMode::Hex {
                        key(&mut app, KeyCode::Tab);
                    }
                    type_text(&mut app, "ne 0");
                    key(&mut app, KeyCode::Enter);
                    app.advance_search();
                    assert!(app.dialog.is_none());
                    assert_eq!(app.editor.last_search_hit(), Some(FileOffset::new(2)));
                    app.key(repeat);
                    app.advance_search();
                    assert_eq!(app.editor.last_search_hit(), Some(FileOffset::new(20)));
                }
                let title = |app: &mut Ui<MemorySource>| {
                    screen(app, width, height)
                        .lines()
                        .next()
                        .unwrap()
                        .to_owned()
                };
                assert!(title(&mut app).contains("\u{2193}F"), "{}", title(&mut app));
                key(&mut app, KeyCode::F(7));
                key(&mut app, KeyCode::F(2));
                key(&mut app, KeyCode::F(4));
                key(&mut app, KeyCode::Esc);
                assert!(app.dialog.is_none());
                assert!(title(&mut app).contains("\u{2191}B"), "{}", title(&mut app));
                if accepted {
                    // Shift+F7 repeats in the canceled direction, as in HIEW.
                    app.key(repeat);
                    app.advance_search();
                    assert_eq!(app.editor.last_search_hit(), Some(FileOffset::new(2)));
                    assert!(title(&mut app).contains("\u{2191}B"), "{}", title(&mut app));
                }
                key(&mut app, KeyCode::F(7));
                let reopened = screen(&mut app, width, height);
                assert!(reopened.contains("[Backward•Block"), "{reopened}");
                key(&mut app, KeyCode::F(2));
                key(&mut app, KeyCode::F(4));
                key(&mut app, KeyCode::Esc);
                assert!(title(&mut app).contains("\u{2193}F"), "{}", title(&mut app));
                assert_unchanged(&mut app, fixture);
            }
        }
    }
}

#[test]
fn canceled_search_area_applies_to_the_repeat_like_hiew() {
    // Registered HIEW 8.63 (FK-42, #920): Shift+F7 after Esc searches the
    // area the canceled Search showed. A File query canceled in Block finds
    // nothing past the block, and a Block query canceled in File finds the
    // next match outside the block.
    let fixture = b"Line 00 abcdefgh\r\nLine 05 ijklmnop\r\n";
    let repeat = KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT);
    for mode in [ViewMode::Hex, ViewMode::Text] {
        for block_query in [false, true] {
            let mut app = ui(fixture);
            // Mark 2..6 in Hex, then view it in the mode under test.
            app.dispatch(Command::Goto(FileOffset::new(2)));
            key(&mut app, KeyCode::Char('*'));
            app.dispatch(Command::Goto(FileOffset::new(5)));
            key(&mut app, KeyCode::Char('*'));
            app.dispatch(Command::SetMode(mode));
            app.dispatch(Command::Goto(FileOffset::new(0)));
            key(&mut app, KeyCode::F(7));
            // Search opens in the Hex field in Hex and in the Text field in Text.
            if mode == ViewMode::Hex {
                key(&mut app, KeyCode::Tab);
            }
            type_text(&mut app, "ne 0");
            if block_query {
                key(&mut app, KeyCode::F(4));
            }
            key(&mut app, KeyCode::Enter);
            app.advance_search();
            assert!(app.dialog.is_none());
            assert_eq!(app.editor.last_search_hit(), Some(FileOffset::new(2)));
            assert_eq!(app.editor.search_uses_block(), block_query);

            key(&mut app, KeyCode::F(7));
            key(&mut app, KeyCode::F(4));
            key(&mut app, KeyCode::Esc);
            assert!(app.dialog.is_none());
            assert_eq!(app.editor.search_uses_block(), !block_query);
            app.key(repeat);
            app.advance_search();
            let frame = screen(&mut app, 80, 25);
            if block_query {
                assert_eq!(app.editor.last_search_hit(), Some(FileOffset::new(20)));
                assert!(
                    frame.lines().next().unwrap().contains("\u{2193}F"),
                    "{frame}"
                );
            } else {
                assert!(frame.contains("Target not found"), "{frame}");
                assert_ne!(app.editor.cursor(), FileOffset::new(20));
                assert!(
                    frame.lines().next().unwrap().contains("\u{2193}B"),
                    "{frame}"
                );
            }
            assert_unchanged(&mut app, fixture);
        }
    }
}

#[test]
fn global_is_unavailable_without_virtual_addresses() {
    let fixture = b"ABCD";
    let mut raw = ui(fixture);
    screen(&mut raw, 80, 25);
    raw.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::ALT));
    assert!(
        raw.message
            .contains("Available for images with virtual addresses")
    );
    assert!(!raw.editor.shows_file_offsets());
    assert_unchanged(&mut raw, fixture);

    let source = pe_fixture();
    let mut image = ui(&source);
    screen(&mut image, 80, 25);
    let before = image.editor.shows_file_offsets();
    image.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::ALT));
    assert_ne!(image.editor.shows_file_offsets(), before);
    assert!(!image.message.contains("virtual addresses"));
    assert_unchanged(&mut image, &source);
}

#[test]
fn shifted_control_and_alt_use_their_view_layer() {
    use KeyModifiers as Mod;

    for mode in [ViewMode::Text, ViewMode::Hex, ViewMode::Code] {
        let mut ui = ui(b"ABCD");
        ui.dispatch(Command::SetMode(mode));
        let generation = ui.editor.document().generation();

        for (modifier, slot) in [(Mod::CONTROL, 5), (Mod::ALT, 8)] {
            for (width, height) in [(80, 25), (100, 35)] {
                ui.update_held_modifiers(Mod::NONE, false);
                let plain = screen(&mut ui, width, height);
                ui.update_held_modifiers(modifier, true);
                let single = screen(&mut ui, width, height);
                assert_ne!(plain.lines().last(), single.lines().last());
                ui.update_held_modifiers(modifier | Mod::SHIFT, true);
                assert_eq!(screen(&mut ui, width, height), single);
                ui.update_held_modifiers(modifier, false);
                assert_eq!(screen(&mut ui, width, height), single);
                ui.update_held_modifiers(Mod::NONE, false);
                assert_eq!(screen(&mut ui, width, height), plain);
            }

            ui.update_held_modifiers(modifier, true);
            ui.update_held_modifiers(modifier | Mod::SHIFT, true);
            ui.key(KeyEvent::new(KeyCode::F(slot), modifier | Mod::SHIFT));
            ui.update_held_modifiers(Mod::NONE, false);
            match (modifier, mode) {
                (Mod::ALT, _) => assert!(matches!(ui.dialog, Some(Dialog::TextEncoding(_)))),
                (_, ViewMode::Text) => assert!(ui.dialog.is_none()),
                _ => assert!(matches!(ui.dialog, Some(Dialog::Base(_)))),
            }
            if ui.dialog.is_some() {
                key(&mut ui, KeyCode::Esc);
            }
            assert_eq!(ui.editor.cursor(), FileOffset::new(0));
            assert_eq!(ui.editor.document().generation(), generation);
            assert!(!ui.editor.document().is_dirty());
        }
        assert_eq!(bytes(&mut ui), b"ABCD");
    }
}

#[test]
fn shifted_alt_view_layer_advertises_alias_overrides() {
    use KeyModifiers as Mod;

    let mut ui = ui(b"ABCD");
    ui.aliases.push(crate::settings::Alias {
        context: crate::settings::Context::HexView,
        slot: 8,
        command: Command::OpenCalculator,
    });
    ui.update_held_modifiers(Mod::ALT | Mod::SHIFT, true);
    let view = screen(&mut ui, 100, 35);
    let footer = view.lines().last().unwrap();
    assert!(footer.contains("8Alias"));
    assert!(footer.contains("6String"));
    assert!(!footer.contains("8Table"));
    ui.key(KeyEvent::new(KeyCode::F(8), Mod::ALT | Mod::SHIFT));
    assert!(matches!(ui.dialog, Some(Dialog::Calculator)));
    key(&mut ui, KeyCode::Esc);
    ui.update_held_modifiers(Mod::NONE, false);

    // The view alias does not apply in edit, where held Alt+Shift shows the
    // Alt layer as HIEW 8.63 does (#920).
    key(&mut ui, KeyCode::F(3));
    ui.update_held_modifiers(Mod::ALT, true);
    let alt_edit = screen(&mut ui, 100, 35);
    ui.update_held_modifiers(Mod::ALT | Mod::SHIFT, true);
    let shifted_edit = screen(&mut ui, 100, 35);
    assert_eq!(shifted_edit.lines().last(), alt_edit.lines().last());
    assert!(!shifted_edit.lines().last().unwrap().contains("8Alias"));
    ui.key(KeyEvent::new(KeyCode::F(8), Mod::ALT | Mod::SHIFT));
    assert!(matches!(ui.dialog, Some(Dialog::TextEncoding(_))));
    key(&mut ui, KeyCode::Esc);
    ui.update_held_modifiers(Mod::NONE, false);
    assert!(ui.dialog.is_none());
    assert!(ui.editor.is_editing());
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(bytes(&mut ui), b"ABCD");
}

#[test]
fn escape_is_acknowledged_while_a_checksum_read_is_blocked() {
    use hiewbie_core::MAX_READ_BYTES;
    use std::sync::mpsc;

    struct SlowRead {
        source: MemorySource,
        started: mpsc::Sender<()>,
        resume: mpsc::Receiver<()>,
    }

    impl ByteSource for SlowRead {
        fn len(&self) -> u64 {
            self.source.len()
        }

        fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> io::Result<usize> {
            if output.len() == MAX_READ_BYTES {
                self.started.send(()).map_err(io::Error::other)?;
                self.resume
                    .recv_timeout(Duration::from_secs(3))
                    .map_err(io::Error::other)?;
            }
            self.source.read_at(offset, output)
        }
    }

    let mut bytes = pe_checksum_fixture::runtime_sample(0x8664);
    bytes.resize(MAX_READ_BYTES * 2, 0);
    let total = bytes.len() as u64;
    let (started, reading) = mpsc::channel();
    let (resume, waiting) = mpsc::channel();
    let source = SlowRead {
        source: MemorySource::new(bytes),
        started,
        resume: waiting,
    };
    let mut editor = Editor::new(Document::new(source), false);
    let before = editor.document().generation();
    let mut escape_sent = false;
    let mut acknowledged = false;
    let result = pe_checksum::calculate(
        &mut editor,
        |timeout| {
            if !escape_sent && reading.recv_timeout(timeout).is_ok() {
                escape_sent = true;
                return Ok(Some(Event::Key(KeyEvent::new(
                    KeyCode::Esc,
                    KeyModifiers::NONE,
                ))));
            }
            Ok(None)
        },
        |progress, canceled| {
            assert!(canceled);
            assert_eq!(progress, (0, total));
            acknowledged = true;
            resume.send(()).unwrap();
            Ok(())
        },
    )
    .unwrap();

    assert!(matches!(result, Err(hiewbie::file::SaveError::Canceled)));
    assert!(escape_sent && acknowledged);
    assert_eq!(editor.document().generation(), before);
    assert!(!editor.document().is_dirty());
    assert!(!editor.is_editing());
}

#[test]
fn synchronous_viewport_reads_are_bounded_per_event_and_survive_a_failed_read() {
    use hiewbie_core::MAX_READ_BYTES;
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    #[derive(Default)]
    struct Log {
        reads: RefCell<Vec<usize>>,
        fail: Cell<bool>,
    }

    /// A 16 GiB source with synthetic bytes. A frame must not scale with it.
    struct Viewport(Rc<Log>);

    impl ByteSource for Viewport {
        fn len(&self) -> u64 {
            1 << 34
        }

        fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> io::Result<usize> {
            self.0.reads.borrow_mut().push(output.len());
            if self.0.fail.get() {
                return Err(io::Error::other("stalled device"));
            }
            let available = self.len().saturating_sub(offset.get());
            let count = output
                .len()
                .min(usize::try_from(available).unwrap_or(usize::MAX));
            for (index, byte) in output[..count].iter_mut().enumerate() {
                *byte = ((offset.get() + index as u64) % 251) as u8;
            }
            Ok(count)
        }
    }

    fn event_reads(
        ui: &mut Ui<Viewport>,
        log: &Log,
        keys: &[KeyEvent],
        (width, height): (u16, u16),
    ) -> (Vec<usize>, String) {
        log.reads.borrow_mut().clear();
        for event in keys {
            ui.key(*event);
        }
        let text = screen(ui, width, height);
        (log.reads.take(), text)
    }

    let plain = |code| KeyEvent::new(code, KeyModifiers::NONE);
    let control = |code| KeyEvent::new(code, KeyModifiers::CONTROL);
    let log = Rc::new(Log::default());
    let document = Document::new(Viewport(Rc::clone(&log)));
    let mut ui = Ui::new(Editor::new(document, false), "device.bin".into());
    for size @ (_, height) in [(80, 25), (200, 60)] {
        let rows = usize::from(height);
        for (mode, enter) in [
            ("Text", [plain(KeyCode::F(4)), plain(KeyCode::F(1))]),
            ("Hex", [plain(KeyCode::F(4)), plain(KeyCode::F(2))]),
            ("Decode", [plain(KeyCode::F(4)), plain(KeyCode::F(3))]),
        ] {
            for (step, keys) in [
                ("enter", &enter[..]),
                ("PgDn", &[plain(KeyCode::PageDown)][..]),
                ("Ctrl+End", &[control(KeyCode::End)][..]),
                ("PgUp", &[plain(KeyCode::PageUp)][..]),
                ("Ctrl+Home", &[control(KeyCode::Home)][..]),
            ] {
                let (reads, _) = event_reads(&mut ui, &log, keys, size);
                let context = format!("{mode} {step} at {size:?}: {reads:?}");
                if step == "Ctrl+End" {
                    let end = ui.editor.document().len();
                    assert!(ui.editor.cursor().get() + 64 * 1024 >= end, "{context}");
                }
                assert!(!reads.is_empty(), "{context}");
                assert!(reads.iter().all(|&len| len <= MAX_READ_BYTES), "{context}");
                if mode == "Decode" {
                    // The context lookbehind spans at most 15 bytes per row and
                    // decodes it one instruction-sized read at a time.
                    assert!(reads.len() <= 16 * rows, "{context}");
                    assert!(reads.iter().all(|&len| len <= 15), "{context}");
                } else {
                    assert!(reads.len() <= 2, "{context}");
                    assert!(reads.iter().sum::<usize>() <= MAX_READ_BYTES, "{context}");
                }
            }
        }
    }

    key(&mut ui, KeyCode::F(4));
    key(&mut ui, KeyCode::F(2));
    let _ = screen(&mut ui, 80, 25);
    let cursor = ui.editor.cursor();
    log.fail.set(true);
    let page_down = [plain(KeyCode::PageDown)];
    let (reads, text) = event_reads(&mut ui, &log, &page_down, (80, 25));
    assert!(text.contains("<bytes unavailable>"), "{text}");
    assert!(
        text.contains("Read failed: byte source: stalled device"),
        "{text}"
    );
    assert!(reads.len() <= 2, "a failed frame retried: {reads:?}");
    let moved = ui.editor.cursor();
    assert!(moved > cursor);
    log.fail.set(false);
    let (_, text) = event_reads(&mut ui, &log, &page_down, (80, 25));
    assert!(!text.contains("Read failed"), "{text}");
    assert!(!text.contains("<bytes unavailable>"), "{text}");
    assert!(ui.editor.cursor() > moved);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn home_and_end_in_code_stay_on_the_screen() {
    // One-byte instructions, so each row is one offset (DEC-16).
    let fixture = [0x90, 0x50].repeat(0x200);
    for (width, height) in [(80, 25), (100, 35)] {
        let rows = u64::from(height) - 2;
        let mut app = ui(&fixture);
        app.dispatch(Command::SetMode(ViewMode::Code));
        app.dispatch(Command::Goto(FileOffset::new(0x40)));
        key(&mut app, KeyCode::Char('/'));
        for _ in 0..3 {
            key(&mut app, KeyCode::Down);
        }
        let before = screen(&mut app, width, height);
        let top = app.top;
        assert_eq!(app.editor.cursor().get(), 0x43);

        key(&mut app, KeyCode::End);
        let end = screen(&mut app, width, height);
        assert_eq!(app.top, top, "{width}x{height}");
        assert_eq!(app.editor.cursor().get(), top + rows - 1);
        key(&mut app, KeyCode::End);
        assert_eq!(screen(&mut app, width, height), end);

        key(&mut app, KeyCode::Home);
        let home = screen(&mut app, width, height);
        assert_eq!((app.top, app.editor.cursor().get()), (top, top));
        // Only the address in the title follows the cursor.
        let body = |screen: &str| {
            screen
                .lines()
                .skip(1)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        assert_eq!(body(&home), body(&before));
        assert_eq!(body(&end), body(&before));

        app.key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL));
        assert_eq!(app.editor.cursor().get(), fixture.len() as u64 - 1);
        app.key(KeyEvent::new(KeyCode::Home, KeyModifiers::CONTROL));
        assert_eq!(app.editor.cursor().get(), 0);
        assert_unchanged(&mut app, &fixture);
    }
}
#[path = "unfinished_tests.rs"]
mod unfinished_tests;

#[test]
fn a_long_message_shows_its_whole_text_and_keeps_the_edited_row() {
    let reason = "Save failed; pending edits retained: The process cannot access the file \
        because it is being used by another process. (os error 32)";
    let squeezed = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    for mode in [ViewMode::Hex, ViewMode::Text, ViewMode::Code] {
        for (width, height, rows) in [(80, 25, 2), (50, 25, 3), (160, 40, 1)] {
            let mut app = ui(&[0x90; 1024]);
            app.dispatch(Command::SetMode(mode));
            let before = screen(&mut app, width, height);
            app.notice(reason);
            let after = screen(&mut app, width, height);
            let last = usize::from(height) - 2;
            let message: String = after
                .lines()
                .skip(last + 1 - rows)
                .take(rows)
                .map(|row| row.chars().skip(1).collect::<String>() + " ")
                .collect();
            assert!(
                squeezed(&message).starts_with(&squeezed(reason)),
                "{mode:?} {width}: {after}"
            );
            // The rows above and the function bar are the same.
            for y in (1..=last - rows).chain([last + 1]) {
                assert_eq!(before.lines().nth(y), after.lines().nth(y), "{mode:?} {y}");
            }
        }
    }

    // The cursor of an edit is in one of the last two rows.
    for y in [22_u64, 23] {
        let mut app = ui(&[0x90; 23 * 16]);
        app.dispatch(Command::SetMode(ViewMode::Hex));
        app.dispatch(Command::Goto(FileOffset::new((y - 1) * 16)));
        key(&mut app, KeyCode::F(3));
        key(&mut app, KeyCode::Char('4'));
        screen(&mut app, 80, 25);
        app.notice(reason);
        let shown = screen(&mut app, 80, 25);
        let row = shown.lines().nth(y as usize).unwrap();
        assert!(row.contains(&format!("{:08X}:", (y - 1) * 16)), "{shown}");
        assert!(shown.contains("(os error 32)"), "{shown}");
    }
}

/// A message takes at most a third of the screen. A longer one opens in a window
/// with the whole text (WIN-04).
#[test]
fn a_message_longer_than_a_third_of_the_screen_scrolls_in_a_window() {
    let words = |count: usize| {
        let words: Vec<_> = (0..count).map(|word| format!("word{word:04}")).collect();
        words.join(" ")
    };
    for (width, height) in [(80, 25), (50, 20), (160, 40)] {
        for mode in [ViewMode::Hex, ViewMode::Text, ViewMode::Code] {
            let mut app = ui(&[0x90; 1024]);
            app.dispatch(Command::SetMode(mode));
            let before = screen(&mut app, width, height);
            // The longest message without a window, and one word more.
            let count = (1..2000)
                .find(|count| {
                    app.message = words(*count);
                    app.message_rows(width) > usize::from(height / 3)
                })
                .unwrap();
            app.notice(words(count - 1));
            let rows = screen(&mut app, width, height);
            assert!(!rows.contains(" Message "), "{rows}");
            let free = usize::from(height) - 2 - usize::from(height / 3);
            for y in 1..=free {
                assert_eq!(before.lines().nth(y), rows.lines().nth(y), "{y}\n{rows}");
            }

            app.notice(words(600));
            let first = screen(&mut app, width, height);
            assert!(first.contains(" Message "), "{first}");
            assert!(first.contains(" of "), "{first}");
            assert!(
                first.contains("word0000") && !first.contains("word0599"),
                "{first}"
            );
            assert!(!app.has_input_caret());
            // The keys and the wheel scroll, and every word can be read.
            let mut seen = first.clone();
            for _ in 0..600 {
                key(&mut app, KeyCode::PageDown);
                seen += &screen(&mut app, width, height);
                if seen.contains("word0599") {
                    break;
                }
            }
            for word in words(600).split(' ') {
                assert!(seen.contains(word), "{width}x{height} {word}");
            }
            key(&mut app, KeyCode::Home);
            assert_eq!(screen(&mut app, width, height), first);
            // Another key closes the window and does no more.
            key(&mut app, KeyCode::F(5));
            assert!(app.dialog.is_none());
            assert_eq!(screen(&mut app, width, height), before);
        }
    }

    // The window covers another one, and the key goes to the upper one.
    let mut app = ui(&[0x90; 64]);
    screen(&mut app, 80, 25);
    key(&mut app, KeyCode::F(5));
    type_text(&mut app, "12");
    app.notice(words(600));
    assert!(screen(&mut app, 80, 25).contains(" Message "));
    app.paste("34");
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_some());
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.cursor(), FileOffset::new(0x12));

    // No size of the terminal breaks it.
    for (width, height) in [(1, 1), (10, 3), (23, 5), (30, 7), (80, 4)] {
        app.notice(words(600));
        screen(&mut app, width, height);
        key(&mut app, KeyCode::Down);
        screen(&mut app, width, height);
        key(&mut app, KeyCode::Esc);
    }
}

#[test]
fn command_index_finds_a_task_and_shows_its_steps() {
    let mut ui = ui(&[0x90; 64]);
    screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(1));
    key(&mut ui, KeyCode::Char('/'));
    type_text(&mut ui, "export block");
    let list = screen(&mut ui, 80, 25);
    let rows: Vec<_> = list.lines().collect();
    // Name, function key of the view behind the window, and ID.
    assert!(
        rows[5].contains("║ Export selected block               F2        block.export "),
        "{list}"
    );
    // It needs a block. The list keeps it with the reason.
    assert!(list.contains("block.export: Request platform export of the fixed file range"));
    assert!(list.contains("Finish marking a block first"), "{list}");
    assert!(
        rows[24].contains("1Help") && rows[24].contains("2Steps"),
        "{list}"
    );

    key(&mut ui, KeyCode::F(2));
    let steps = screen(&mut ui, 80, 25);
    for text in [
        "Write 16 bytes from offset 10h to a file of their own",
        "Before: Hex or Code, no edit in progress",
        "1 Select a range of offsets",
        r#"block.select-file-range {"offset":"0x10","length":"0x10"}"#,
        "2 Export selected block             F2",
    ] {
        assert!(steps.contains(text), "{text}: {steps}");
    }
    // Enter and Esc only close the steps, and the draft stays.
    for close in [KeyCode::Enter, KeyCode::Esc, KeyCode::F(2)] {
        key(&mut ui, close);
        assert_eq!(screen(&mut ui, 80, 25), list, "{close:?}");
        key(&mut ui, KeyCode::F(2));
    }
    key(&mut ui, KeyCode::Esc);

    // A command without an example says so.
    control(&mut ui, KeyCode::Char('u'));
    type_text(&mut ui, "undo");
    screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(2));
    assert!(screen(&mut ui, 80, 25).contains("The selected command has no example"));

    // An entry that works now comes before one that needs a block.
    control(&mut ui, KeyCode::Char('u'));
    type_text(&mut ui, "copy");
    let list = screen(&mut ui, 80, 25);
    let place = |text: &str| list.find(text).unwrap();
    assert!(place("Copy current address") < place("Copy selected block"));
    assert_eq!(ui.editor.document().generation(), 0);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));

    // The task leads to the command: search, read, run.
    control(&mut ui, KeyCode::Char('u'));
    type_text(&mut ui, "mark file");
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    let block = ui.editor.block_selection().unwrap();
    assert_eq!((block.range.offset.get(), block.range.len), (0, 64));
}
