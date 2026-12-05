use super::pe_loader_fixture::coff_auxiliary as coff;
use super::*;

#[path = "../../../../tests/fixtures/symbol_images.rs"]
mod fixtures;
#[path = "../../../../tests/fixtures/aarch64_ilp32_imports.rs"]
mod ilp32;

#[test]
fn coff_auxiliary_dialog_follows_only_the_selected_records_current_bytes() {
    for bits in [32, 64] {
        let original = coff::image(bits, false);
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('n'));
        assert!(screen(&mut ui, 100, 25).contains("A COFF auxiliary"));
        key(&mut ui, KeyCode::Char('a'));
        let panel = screen(&mut ui, 100, 25);
        assert!(panel.contains("3 auxiliary records for .file"), "{panel}");
        assert!(panel.contains(coff::FILE_NAME), "{panel}");
        key(&mut ui, KeyCode::End);
        let panel = screen(&mut ui, 80, 25);
        assert!(panel.contains("3  FO 936+12"), "{panel}");
        assert!(panel.contains("File name continuation"), "{panel}");
        key(&mut ui, KeyCode::Esc);
        assert!(screen(&mut ui, 80, 25).contains("Record FO 900+12"));
        key(&mut ui, KeyCode::Char('a'));
        key(&mut ui, KeyCode::End);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0x936));
        assert!(ui.dialog.is_none());
        assert_eq!(bytes(&mut ui), original);

        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('n'));
        key(&mut ui, KeyCode::Char('a'));
        let cursor = ui.editor.cursor();
        let history = ui.editor.navigation_order();
        ui.editor
            .document_mut()
            .overwrite(FileOffset::new(0x912), b"X")
            .unwrap();
        key(&mut ui, KeyCode::Enter);
        assert!(ui.message.contains("stale"));
        assert_eq!(ui.editor.cursor(), cursor);
        assert_eq!(ui.editor.navigation_order(), history);
        assert!(ui.dialog.is_some());
    }
}

#[test]
fn header_import_export_and_metadata_keys_follow_exact_bytes() {
    let original = fixtures::pe64();
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    assert!(
        ui.editor.symbols().is_none(),
        "headers must not read symbol tables"
    );
    key(&mut ui, KeyCode::F(7));
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("Parsed imports"));
    assert!(output.contains("slot VA 140001160 demo.dll!external"));
    assert!(output.contains("Record FO 340+8"));
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), 0x360);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(9));
    assert!(screen(&mut ui, 80, 25).contains("entry_symbol"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x200);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(9));
    key(&mut ui, KeyCode::Down);
    assert!(screen(&mut ui, 100, 25).contains("forwarder FO 490"));
    key(&mut ui, KeyCode::Char('r'));
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), 0x444);
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(9));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), 0x490);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    let hex = screen(&mut ui, 100, 25);
    assert!(
        hex.lines().nth(1).unwrap().contains("other.forward"),
        "{hex}"
    );
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('n'));
    assert!(screen(&mut ui, 80, 25).contains("3 parsed entries"));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), 0x340);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn edited_pe_forwarder_cannot_be_followed_from_a_stale_row() {
    let original = fixtures::pe64();
    let mut ui = ui(&original);
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(9));
    key(&mut ui, KeyCode::Down);
    assert!(screen(&mut ui, 100, 25).contains("forwarder FO 490"));
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(0x490), b"X")
        .unwrap();
    let history = ui.editor.navigation_order();
    key(&mut ui, KeyCode::Enter);
    assert!(ui.message.contains("stale"));
    assert!(ui.dialog.is_some());
    assert_eq!(ui.editor.cursor().get(), 0);
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(ui.editor.navigation_order(), history);
}

#[test]
fn symbol_dialog_refreshes_saved_names_and_escapes_untrusted_text() {
    let mut original = fixtures::pe64();
    original[0x460] = 0x1b;
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(9));
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains(&escaped_text("\x1bntry_symbol")));
    assert!(!output.contains('\x1b'));
    assert!(screen(&mut ui, 80, 9).contains(&escaped_text("\x1bntry_symbol")));
    for (width, height) in [(30, 10), (1, 1), (120, 40)] {
        let output = screen(&mut ui, width, height);
        assert!(!output.contains('\x1b'));
    }
    key(&mut ui, KeyCode::Esc);
    original[0x460] = b'E';
    ui.editor.complete_save(MemorySource::new(original));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(9));
    assert!(screen(&mut ui, 80, 25).contains("Entry_symbol"));
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn symbol_errors_do_not_disable_header_or_code_navigation() {
    let mut original = fixtures::pe64();
    fixtures::put32(&mut original, 0x300, u32::MAX);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(7));
    assert!(screen(&mut ui, 80, 25).contains("symbol inspection unavailable"));
    key(&mut ui, KeyCode::F(8));
    assert!(screen(&mut ui, 80, 25).contains("No DLL descriptors available"));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(5));
    assert_eq!(ui.editor.cursor().get(), 0x200);
    assert!(ui.dialog.is_none());
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn sectionless_elf_dialog_keeps_slot_record_and_failed_refresh_distinct() {
    let original = fixtures::sectionless_elf64();
    let mut ui = ui(&original);

    key(&mut ui, KeyCode::F(8));
    assert!(ui.editor.symbols().is_none());
    key(&mut ui, KeyCode::F(7));
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("slot VA 400300 external"));
    assert!(output.contains("Record FO 238+18"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x300);

    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), 0x238);
    assert_eq!(bytes(&mut ui), original);

    let mut broken = original;
    fixtures::put32(&mut broken, 0x2b4, u32::MAX);
    ui.editor.complete_save(MemorySource::new(broken.clone()));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(7));
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("<no entries in the parsed tables>"));
    assert!(output.contains("ELF DT_HASH unavailable"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x238);
    assert_eq!(bytes(&mut ui), broken);
}

#[test]
fn sectionless_aarch64_ilp32_dialog_follows_the_last_four_file_bytes() {
    for big in [false, true] {
        let original = ilp32::sectionless(big);
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(7));
        let output = screen(&mut ui, 100, 25);
        assert!(output.contains("slot VA 400300 core_call"), "{output}");
        assert!(output.contains("Record FO 1D0+10"));
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor().get(), 0x300);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::Char('r'));
        assert_eq!(ui.editor.cursor().get(), 0x1d0);
        assert_eq!(bytes(&mut ui), original);
    }
}

#[test]
fn macho_dyld_lists_slots_and_export_records_in_the_existing_header_dialogs() {
    let original = dyld::modern(6);
    let mut ui = ui(&original);

    key(&mut ui, KeyCode::F(8));
    assert!(ui.editor.symbols().is_none());
    key(&mut ui, KeyCode::F(7));
    let output = screen(&mut ui, 100, 25);
    assert!(output.contains("slot VA 100000800"));
    assert!(output.contains("_target"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), dyld::SLOT as u64);

    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(9));
    let output = screen(&mut ui, 100, 25);
    assert!(output.contains("_def"));
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), (dyld::EXPORT + 23) as u64);

    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(9));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.message.contains("no file-backed target"));
    assert_eq!(ui.editor.cursor().get(), (dyld::EXPORT + 23) as u64);
    assert_eq!(bytes(&mut ui), original);
}
