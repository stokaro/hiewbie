use super::*;
use hiewbie_core::patch::{PatchEncoder, PatchPlan, PatchProgress};

fn open(ui: &mut Ui<MemorySource>) {
    assert_eq!(control(ui, KeyCode::Char('u')), UiAction::Continue);
    assert!(matches!(ui.dialog, Some(Dialog::Patches(_))));
}

fn changed_ui() -> Ui<MemorySource> {
    let mut ui = ui(b"0123456789ABCDEFGHIJ");
    ui.editor.dispatch(Command::BeginEdit).unwrap();
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(2), &[0xaa])
        .unwrap();
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(17), &[0xbb, 0xcc])
        .unwrap();
    ui.editor
        .dispatch(Command::Goto(FileOffset::new(6)))
        .unwrap();
    ui
}

fn signed_fat_fixture() -> Vec<u8> {
    signed_fat_fixture_with_members(2)
}

fn signed_fat_fixture_with_members(count: usize) -> Vec<u8> {
    assert!(count <= u8::MAX as usize);
    let mut bytes = vec![0; count * 0x1000 + 0x500];
    bytes[..4].copy_from_slice(&0xcafe_babe_u32.to_be_bytes());
    bytes[4..8].copy_from_slice(&(count as u32).to_be_bytes());
    for index in 0..count {
        let cpu = if index % 2 == 0 {
            0x0100_000c_u32
        } else {
            0x0100_0007_u32
        };
        let descriptor = 8 + index * 20;
        let member = (index + 1) * 0x1000;
        for (field, word) in [(0, cpu), (8, member as u32), (12, 0x500), (16, 12)] {
            bytes[descriptor + field..descriptor + field + 4].copy_from_slice(&word.to_be_bytes());
        }
        let mut image = macho_signature::signed_macho(0);
        image[4..8].copy_from_slice(&cpu.to_le_bytes());
        bytes[member..member + image.len()].copy_from_slice(&image);
    }
    bytes
}

#[test]
fn universal_signature_review_is_complete_and_independent_of_selected_member() {
    let mut ui = ui(&signed_fat_fixture());
    ui.editor.dispatch(Command::BeginEdit).unwrap();
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(0x1200), &[0xa1])
        .unwrap();
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(0x2390), &[0xb2])
        .unwrap();
    ui.editor.dispatch(Command::SelectSlice(1)).unwrap();
    let cursor = ui.editor.cursor();
    let generation = ui.editor.document().generation();
    let history = bytes(&mut ui);

    open(&mut ui);
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("Member 0 AArch64 @1000+500: covered code"));
    assert!(output.contains("Member 1 x86-64 @2000+500"));
    assert!(
        output.contains("outside checked ranges; coverage"),
        "{output}"
    );
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.cursor(), cursor);
    assert_eq!(ui.editor.document().generation(), generation);
    assert_eq!(bytes(&mut ui), history);

    ui.editor.dispatch(Command::SelectSlice(0)).unwrap();
    open(&mut ui);
    let changed_selection = screen(&mut ui, 80, 25);
    assert!(changed_selection.contains("Member 0 AArch64 @1000+500: covered code"));
    assert!(changed_selection.contains("Member 1 x86-64 @2000+500"));
}

#[test]
fn universal_signature_review_pages_every_affected_member() {
    let mut ui = ui(&signed_fat_fixture_with_members(10));
    ui.editor.dispatch(Command::BeginEdit).unwrap();
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(7), &[11])
        .unwrap();

    open(&mut ui);
    let first = screen(&mut ui, 80, 25);
    assert!(
        first.contains("Signature outcomes 1-7/11 | Shift+PgUp/PgDn"),
        "{first}"
    );
    assert!(first.contains("Universal Mach-O directory changed"));
    assert!(!first.contains("Member 9 x86-64"));

    // The pages meet, and the last one is full.
    let page_down = KeyEvent::new(KeyCode::PageDown, KeyModifiers::SHIFT);
    let mut seen = first.clone();
    let mut last = first.clone();
    for _ in 0..3 {
        assert_eq!(ui.key(page_down), UiAction::Continue);
        last = screen(&mut ui, 80, 25);
        seen.push_str(&last);
    }
    for member in 0..10 {
        assert!(
            seen.contains(&format!("Member {member} ")),
            "{member}: {seen}"
        );
    }
    assert!(last.contains("/11 | Shift+PgUp/PgDn"), "{last}");
    assert!(last.contains("Member 9 x86-64 @A000+500"), "{last}");
    assert_eq!(ui.key(page_down), UiAction::Continue);
    assert_eq!(screen(&mut ui, 80, 25), last);
    assert_eq!(
        ui.key(KeyEvent::new(KeyCode::Home, KeyModifiers::SHIFT)),
        UiAction::Continue
    );
    assert_eq!(screen(&mut ui, 80, 25), first);
}

#[test]
fn review_shows_exact_ranges_and_preserves_edits_undo_and_redo() {
    let mut ui = changed_ui();
    let generation = ui.editor.document().generation();
    let changed = bytes(&mut ui);
    open(&mut ui);
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("═ Was at   Now at       Length  Before          After ═"));
    assert!(output.contains(" 2 ranges, 20 -> 20 bytes, 'Space' = mark "));
    assert!(
        output.contains("║  00000002 00000002          1  32              AA  "),
        "{output}"
    );
    assert!(output.lines().last().unwrap().contains("2Export"));
    key(&mut ui, KeyCode::Down);
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("2  48 49           BB CC "), "{output}");
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), 6);
    assert_eq!(ui.editor.document().generation(), generation);
    assert_eq!(bytes(&mut ui), changed);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui)[17..19], *b"HI");
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(bytes(&mut ui), changed);
}

#[test]
fn patch_navigation_returns_selected_row_viewport_and_incomplete_hex_digit() {
    let mut ui = changed_ui();
    ui.top = 0;
    ui.pending_nibble = Some(5);
    ui.pointed_low_nibble = true;
    open(&mut ui);
    key(&mut ui, KeyCode::Down);
    let expected = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 17);
    assert_eq!(ui.pending_nibble, None);
    assert!(!ui.pointed_low_nibble);
    assert!(ui.dialog.is_none());
    open(&mut ui);
    assert_eq!(ui.editor.cursor().get(), 6);
    assert_eq!(ui.top, 0);
    assert_eq!(ui.pending_nibble, Some(5));
    assert!(ui.pointed_low_nibble);
    assert_eq!(screen(&mut ui, 80, 25), expected);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.pending_nibble, Some(5));
}

#[test]
fn patch_return_restores_eof_insertion_before_completing_the_pending_byte() {
    let mut ui = ui(b"abc");
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "41");
    assert_eq!(bytes(&mut ui), b"Abc");
    key(&mut ui, KeyCode::Insert);
    control(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::Char('a'));
    assert_eq!(ui.editor.cursor().get(), 3);
    assert!(ui.editor.is_inserting());
    assert_eq!(ui.pending_nibble, Some(10));
    let generation = ui.editor.document().generation();

    open(&mut ui);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0);
    assert_eq!(ui.pending_nibble, None);
    key(&mut ui, KeyCode::Insert);
    assert!(!ui.editor.is_inserting());
    assert_eq!(ui.editor.document().generation(), generation);
    open(&mut ui);
    assert!(ui.editor.is_inserting());
    assert_eq!(ui.editor.cursor().get(), 3);
    assert_eq!(ui.pending_nibble, Some(10));
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Char('5'));
    assert_eq!(bytes(&mut ui), b"Abc\xa5");
    assert_eq!(ui.editor.cursor().get(), 4);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), b"Abc");
}

#[test]
fn help_export_cancel_and_paste_keep_the_active_transaction() {
    let mut ui = changed_ui();
    ui.pending_nibble = Some(0xe);
    let generation = ui.editor.document().generation();
    let changed = bytes(&mut ui);
    open(&mut ui);
    key(&mut ui, KeyCode::F(2));
    type_text(&mut ui, "review.patch");
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[StringEdit]"));
    assert!(!ui.has_input_caret());
    key(&mut ui, KeyCode::Esc);
    let prompt = screen(&mut ui, 80, 25);
    assert!(prompt.contains("Export patch"));
    assert!(prompt.contains("review.patch"));
    assert!(ui.has_input_caret());
    ui.paste("\r\u{1b}[20~");
    assert!(screen(&mut ui, 80, 25).contains("Paste contains control characters"));
    assert_eq!(ui.pending_nibble, Some(0xe));
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("═ Was at   Now at"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.pending_nibble, Some(0xe));
    assert_eq!(ui.editor.document().generation(), generation);
    assert_eq!(bytes(&mut ui), changed);
}

#[test]
fn export_confirmation_and_progress_are_modal_and_do_not_save_the_document() {
    let mut ui = changed_ui();
    ui.pending_nibble = Some(3);
    let generation = ui.editor.document().generation();
    open(&mut ui);
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .last()
            .unwrap()
            .contains("2Export")
    );
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("Export a versioned SHA-256 checked patch"));
    key(&mut ui, KeyCode::Char(' '));
    assert!(ui.has_input_caret());
    assert!(
        !screen(&mut ui, 80, 25)
            .lines()
            .last()
            .unwrap()
            .contains("2Export")
    );
    type_text(&mut ui, "first.patch");
    control(&mut ui, KeyCode::Char('u'));
    type_text(&mut ui, "next.patch");
    let action = key(&mut ui, KeyCode::Enter);
    assert_eq!(
        action,
        UiAction::ExportPatch(patches::PatchExportRequest {
            path: PathBuf::from("next.patch"),
            replace_existing: false,
        })
    );
    ui.confirm_patch_output();
    assert!(screen(&mut ui, 80, 25).contains("Replace the existing file"));
    assert!(!ui.has_input_caret());
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("Replace the existing patch file"));
    assert_eq!(key(&mut ui, KeyCode::Char('y')), UiAction::Continue);
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("Replace the existing file"));
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    assert_eq!(
        key(&mut ui, KeyCode::Char('y')),
        UiAction::ExportPatch(patches::PatchExportRequest {
            path: PathBuf::from("next.patch"),
            replace_existing: true,
        })
    );
    ui.patch_export_in_progress = true;
    ui.patch_export_progress("Hashing source 4/20 bytes | Esc cancels");
    assert!(screen(&mut ui, 80, 25).contains("Hashing source 4/20"));
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Continue);
    assert_eq!(control(&mut ui, KeyCode::Char('z')), UiAction::Continue);
    assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::CancelPatchExport);
    ui.report_patch_export("Patch export canceled; source unchanged");
    assert!(screen(&mut ui, 80, 25).contains("Patch export canceled"));
    assert_eq!(ui.editor.document().generation(), generation);
    assert_eq!(ui.pending_nibble, Some(3));
    assert!(ui.editor.is_editing());
}

#[test]
fn stale_review_rejects_navigation_and_export_before_changing_cursor() {
    let mut ui = changed_ui();
    open(&mut ui);
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(4), &[0xdd])
        .unwrap();
    let generation = ui.editor.document().generation();
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 6);
    assert!(screen(&mut ui, 80, 25).contains("stale"));
    key(&mut ui, KeyCode::F(2));
    assert!(!screen(&mut ui, 80, 25).contains("Export patch"));
    assert_eq!(ui.editor.document().generation(), generation);

    key(&mut ui, KeyCode::Esc);
    open(&mut ui);
    key(&mut ui, KeyCode::F(2));
    type_text(&mut ui, "pending.patch");
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(5), &[0xee])
        .unwrap();
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    assert!(screen(&mut ui, 80, 25).contains("stale"));
}

#[test]
fn readonly_review_exports_through_shared_effects_and_clamps_deleted_eof() {
    let mut document = Document::new(MemorySource::new(b"abcdef".to_vec()));
    document.delete(FileOffset::new(3), 3).unwrap();
    let mut ui = Ui::new(Editor::new(document, true), "readonly.bin".into());
    assert_eq!(
        ui.editor.dispatch(Command::ReviewPatches).unwrap(),
        Effect::ReviewPatches
    );
    assert_eq!(
        ui.editor.dispatch(Command::ExportPatch).unwrap(),
        Effect::ExportPatch
    );
    open(&mut ui);
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("1 range, 6 -> 3 bytes"), "{output}");
    assert!(output.contains(" none "), "{output}");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 2);
    key(&mut ui, KeyCode::Backspace);
    assert!(matches!(ui.dialog, Some(Dialog::Patches(_))));
    key(&mut ui, KeyCode::F(2));
    type_text(&mut ui, "readonly.patch");
    assert!(matches!(
        key(&mut ui, KeyCode::Enter),
        UiAction::ExportPatch(_)
    ));
    assert!(ui.editor.is_read_only());
    assert!(!ui.editor.is_editing());
    assert_eq!(bytes(&mut ui), b"abc");
}

#[test]
fn empty_result_and_narrow_resized_review_remain_usable() {
    let mut ui = ui(b"abc");
    ui.editor
        .document_mut()
        .delete(FileOffset::new(0), 3)
        .unwrap();
    open(&mut ui);
    for (width, height) in [(80, 25), (23, 5), (10, 2), (1, 1), (132, 40)] {
        let _ = screen(&mut ui, width, height);
    }
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0);
    assert!(ui.editor.document().is_empty());
    open(&mut ui);
    key(&mut ui, KeyCode::Esc);
    ui.editor.document_mut().discard();
    open(&mut ui);
    assert!(screen(&mut ui, 80, 25).contains("No pending changes"));
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(ui.dialog, Some(Dialog::Patches(_))));
    assert_eq!(bytes(&mut ui), b"abc");
}

#[test]
fn patch_list_pages_and_alt_shortcut_reach_all_ranges() {
    let mut ui = ui(&[0; 200]);
    for at in (0..200).step_by(2) {
        ui.editor
            .document_mut()
            .overwrite(FileOffset::new(at), &[1])
            .unwrap();
    }
    ui.key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::ALT));
    assert!(matches!(ui.dialog, Some(Dialog::Patches(_))));
    assert!(screen(&mut ui, 80, 25).contains("100 ranges"));
    key(&mut ui, KeyCode::End);
    let end = screen(&mut ui, 80, 25);
    assert!(end.contains(" 000000C6 000000C6 "), "{end}");
    key(&mut ui, KeyCode::PageUp);
    let paged = screen(&mut ui, 80, 25);
    assert_ne!(paged, end);
    key(&mut ui, KeyCode::Home);
    assert!(screen(&mut ui, 80, 25).contains("║  00000000 00000000 "));
}

#[test]
fn failed_source_reads_keep_the_preview_and_navigation_fail_closed() {
    struct FailingSource {
        source: MemorySource,
        fail: Rc<Cell<bool>>,
    }
    impl ByteSource for FailingSource {
        fn len(&self) -> u64 {
            self.source.len()
        }

        fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> io::Result<usize> {
            if self.fail.get() {
                return Err(io::Error::other("source changed"));
            }
            self.source.read_at(offset, output)
        }
    }
    let fail = Rc::new(Cell::new(false));
    let source = FailingSource {
        source: MemorySource::new(b"abcdef".to_vec()),
        fail: Rc::clone(&fail),
    };
    let mut ui = Ui::new(
        Editor::new(Document::new(source), false),
        "source.bin".into(),
    );
    ui.editor.dispatch(Command::BeginEdit).unwrap();
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(3), &[0xff])
        .unwrap();
    ui.pending_nibble = Some(8);
    let generation = ui.editor.document().generation();
    fail.set(true);
    control(&mut ui, KeyCode::Char('u'));
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("source changed"));
    assert!(!output.contains("Before: 64"));
    assert!(!output.contains("After:  FF"));
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(ui.dialog, Some(Dialog::Patches(_))));
    assert_eq!(ui.editor.cursor().get(), 0);
    assert_eq!(ui.editor.document().generation(), generation);
    assert_eq!(ui.pending_nibble, Some(8));
    fail.set(false);
    key(&mut ui, KeyCode::Esc);
    control(&mut ui, KeyCode::Char('z'));
    assert!(ui.editor.document().is_dirty());
    control(&mut ui, KeyCode::Char('z'));
    let mut bytes = [0; 6];
    ui.editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut bytes)
        .unwrap();
    assert_eq!(&bytes, b"abcdef");
}

#[test]
fn f3_takes_back_one_change_and_leaves_the_others() {
    let mut ui = changed_ui();
    let original = b"0123456789ABCDEFGHIJ".to_vec();
    let changed = bytes(&mut ui);
    open(&mut ui);
    let list = screen(&mut ui, 80, 25);
    assert!(list.contains("'Space' = mark"), "{list}");
    assert!(list.contains("3Undo"), "{list}");
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::F(3));
    let mut expected = changed.clone();
    expected[17..19].copy_from_slice(&original[17..19]);
    assert_eq!(bytes(&mut ui), expected);
    let list = screen(&mut ui, 80, 25);
    assert!(list.contains("1 range,"), "{list}");
    assert!(list.contains("Took back 1 change."), "{list}");
    // Undo works in the list and after it.
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), changed);
    assert!(screen(&mut ui, 80, 25).contains("2 ranges"));
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(bytes(&mut ui), expected);
    key(&mut ui, KeyCode::Esc);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), changed);
    assert!(ui.editor.is_editing());
}

#[test]
fn marked_changes_are_taken_back_together() {
    let mut ui = ui(b"0123456789ABCDEFGHIJ");
    ui.editor.dispatch(Command::BeginEdit).unwrap();
    for (offset, removed, text) in [
        (16, 1, &b"xy"[..]),
        (10, 3, b""),
        (5, 1, b"!"),
        (0, 0, b"++"),
    ] {
        ui.editor
            .document_mut()
            .replace_literal(FileOffset::new(offset), removed, text)
            .unwrap();
    }
    let changed = bytes(&mut ui);
    assert_eq!(changed, b"++01234!6789DEFxyHIJ");
    open(&mut ui);
    // An insertion moves the rest of the file, and the list says so.
    let list = screen(&mut ui, 100, 35);
    assert!(
        list.contains("F3 moves everything behind this change by -2 bytes"),
        "{list}"
    );
    key(&mut ui, KeyCode::Char(' '));
    key(&mut ui, KeyCode::Down);
    assert!(
        screen(&mut ui, 100, 35).contains("F3 moves everything behind this change by +3 bytes")
    );
    key(&mut ui, KeyCode::Char(' '));
    let list = screen(&mut ui, 100, 35);
    assert_eq!(list.matches("*0000").count(), 2, "{list}");
    key(&mut ui, KeyCode::F(3));
    assert_eq!(bytes(&mut ui), b"01234!6789ABCDEFxyHIJ");
    let list = screen(&mut ui, 100, 35);
    assert!(list.contains("Took back 2 changes."), "{list}");
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), changed);

    // Without a mark F3 takes the selected change, until none is left.
    for _ in 0..4 {
        key(&mut ui, KeyCode::F(3));
    }
    assert_eq!(bytes(&mut ui), b"0123456789ABCDEFGHIJ");
    assert!(!ui.editor.document().is_dirty());
    key(&mut ui, KeyCode::F(3));
    assert!(screen(&mut ui, 80, 25).contains("No pending changes"));
}

/// F4 in the list, the path and Enter, then the check as the session does it.
fn import(app: &mut Ui<FileSource>, path: &Path) {
    key(app, KeyCode::F(4));
    let prompt = screen(app, 80, 25);
    assert!(prompt.contains("Import patch"), "{prompt}");
    type_text(app, path.to_str().unwrap());
    let action = app.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(action, UiAction::ImportPatch(path.to_path_buf()));
    let checked = PatchImport::open(path, app.editor.document()).and_then(|mut job| {
        while !job.is_checked() {
            job.step(app.editor.document_mut())?;
        }
        job.finish()
    });
    app.complete_patch_import(checked);
}

#[test]
fn f4_puts_the_changes_of_a_patch_file_into_the_edit() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("file.bin");
    let patch = directory.path().join("changes.hbp");
    std::fs::write(&path, b"0123456789").unwrap();
    let open_file = || {
        let mut app = ui_for_picked_file(FileSource::open(&path).unwrap(), false);
        app.dispatch(Command::SetMode(ViewMode::Hex));
        control(&mut app, KeyCode::Char('u'));
        app
    };
    let mut changed = Document::new(MemorySource::new(b"0123456789".to_vec()));
    changed.overwrite(FileOffset::new(2), b"ab").unwrap();
    changed.replace_literal(FileOffset::new(6), 3, b"").unwrap();
    let mut encoder = PatchEncoder::new(PatchPlan::new(&changed).unwrap());
    let mut text = Vec::new();
    while encoder.step(&mut changed, &mut text).unwrap() != PatchProgress::Complete {}
    std::fs::write(&patch, &text).unwrap();

    let contents = |app: &mut Ui<FileSource>| {
        let mut bytes = vec![0; app.editor.document().len() as usize];
        let document = app.editor.document_mut();
        document.read_at(FileOffset::new(0), &mut bytes).unwrap();
        bytes
    };
    let mut app = open_file();
    import(&mut app, &patch);
    let list = screen(&mut app, 80, 25);
    assert!(list.contains("2 ranges"), "{list}");
    assert!(
        list.contains("2 changes are in the edit. F9 saves them."),
        "{list}"
    );
    assert_eq!(contents(&mut app), b"01ab459");
    assert_eq!(std::fs::read(&path).unwrap(), b"0123456789");
    key(&mut app, KeyCode::Esc);
    assert!(app.editor.is_editing());
    control(&mut app, KeyCode::Char('z'));
    assert!(!app.editor.document().is_dirty());

    // Another byte differs: the patch still fits, and the list says so.
    std::fs::write(&path, b"0123456780").unwrap();
    let mut app = open_file();
    import(&mut app, &patch);
    let list = screen(&mut app, 80, 25);
    assert!(
        list.contains("Other bytes differ from the original."),
        "{list}"
    );
    assert_eq!(contents(&mut app), b"01ab450");
    // A second patch needs a saved file.
    import(&mut app, &patch);
    let list = screen(&mut app, 80, 25);
    assert!(
        list.contains("Save or discard the pending changes"),
        "{list}"
    );
    assert_eq!(contents(&mut app), b"01ab450");

    // A replaced byte differs: nothing changes, and the prompt keeps the path.
    std::fs::write(&path, b"01x3456789").unwrap();
    let mut app = open_file();
    import(&mut app, &patch);
    let list = screen(&mut app, 80, 25);
    assert!(
        list.contains("The 2 bytes at 2h are not the ones"),
        "{list}"
    );
    assert!(list.contains("Import patch"), "{list}");
    assert!(!app.editor.is_editing());
}

/// The window without the groups file, as the main loop opens it.
fn open_groups(app: &mut Ui<MemorySource>) -> String {
    app.open_patches();
    assert!(matches!(key(app, KeyCode::F(5)), UiAction::OpenPatchGroups));
    app.patch_groups.loaded = true;
    app.show_patch_groups(None);
    screen(app, 80, 25)
}

fn add_group(app: &mut Ui<MemorySource>, name: &str) {
    key(app, KeyCode::F(2));
    type_text(app, name);
    assert!(matches!(
        key(app, KeyCode::Enter),
        UiAction::StorePatchGroups
    ));
}

#[test]
fn groups_take_a_name_switch_their_bytes_and_leave_other_edits() {
    let source: Vec<u8> = (0..64).collect();
    let mut app = ui(&source);
    key(&mut app, KeyCode::F(3));
    type_text(&mut app, "A1A2");
    let window = open_groups(&mut app);
    assert!(window.contains("═    Group  "), "{window}");
    assert!(window.contains("No groups."), "{window}");
    // The keys that need a group say so.
    key(&mut app, KeyCode::F(8));
    assert!(screen(&mut app, 80, 25).contains("There are no groups yet"));
    add_group(&mut app, "First check");
    let window = screen(&mut app, 80, 25);
    assert!(window.contains("[x] First check"), "{window}");
    assert!(window.contains(" 2 B    00000000 "), "{window}");
    // Nothing is left for a second group.
    key(&mut app, KeyCode::F(2));
    assert!(screen(&mut app, 80, 25).contains("Every pending change is in a group"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());

    // Another edit, which becomes the second group, and one that stays free.
    app.dispatch(Command::Goto(FileOffset::new(0x10)));
    type_text(&mut app, "B1");
    open_groups(&mut app);
    add_group(&mut app, "Second");
    key(&mut app, KeyCode::F(4));
    type_text(&mut app, "Why it is there");
    assert!(matches!(
        key(&mut app, KeyCode::Enter),
        UiAction::StorePatchGroups
    ));
    assert!(screen(&mut app, 80, 25).contains("Why it is there"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    app.dispatch(Command::Goto(FileOffset::new(0x20)));
    type_text(&mut app, "C1");

    let expected = |first: bool, second: bool| {
        let mut bytes = source.clone();
        bytes[0x20] = 0xC1;
        if first {
            bytes[..2].copy_from_slice(&[0xA1, 0xA2]);
        }
        if second {
            bytes[0x10] = 0xB1;
        }
        bytes
    };
    open_groups(&mut app);
    assert!(matches!(
        key(&mut app, KeyCode::Char(' ')),
        UiAction::StorePatchGroups
    ));
    assert!(screen(&mut app, 80, 25).contains("[ ] First check"));
    assert_eq!(bytes(&mut app), expected(false, true));
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Char(' '));
    assert_eq!(bytes(&mut app), expected(false, false));
    key(&mut app, KeyCode::Up);
    key(&mut app, KeyCode::Char(' '));
    assert_eq!(bytes(&mut app), expected(true, false));

    // Undo in the edit takes the switch back. F5 brings the choice again.
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    app.dispatch(Command::Undo);
    assert_eq!(bytes(&mut app), expected(false, false));
    let window = open_groups(&mut app);
    assert!(window.contains("chosen on"), "{window}");
    key(&mut app, KeyCode::F(5));
    assert_eq!(bytes(&mut app), expected(true, false));
    assert!(!screen(&mut app, 80, 25).contains("chosen on"));

    // Enter goes to the place, and the group stays.
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor().get(), 0x10);

    // To forget a group leaves its bytes, and N keeps the group.
    open_groups(&mut app);
    key(&mut app, KeyCode::F(8));
    assert!(screen(&mut app, 80, 25).contains("Forget the group First check"));
    key(&mut app, KeyCode::Char('n'));
    assert_eq!(app.patch_groups.groups.groups().len(), 2);
    key(&mut app, KeyCode::F(8));
    assert!(matches!(
        key(&mut app, KeyCode::Char('y')),
        UiAction::StorePatchGroups
    ));
    assert_eq!(app.patch_groups.groups.groups().len(), 1);
    assert_eq!(bytes(&mut app), expected(true, false));
}

#[test]
fn groups_of_other_contents_are_not_switched_before_they_are_accepted() {
    let mut app = ui(&[0; 16]);
    key(&mut app, KeyCode::F(3));
    type_text(&mut app, "A1");
    open_groups(&mut app);
    add_group(&mut app, "One");
    app.patch_groups.foreign = true;
    app.show_patch_groups(None);
    let before = bytes(&mut app);
    let window = screen(&mut app, 80, 25);
    assert!(window.contains("other contents of this file"), "{window}");
    for code in [KeyCode::Char(' '), KeyCode::F(5), KeyCode::F(2)] {
        assert!(matches!(key(&mut app, code), UiAction::Continue));
        assert_eq!(bytes(&mut app), before);
        assert!(screen(&mut app, 80, 25).contains("other contents of this file"));
    }
    // A name that is taken or empty keeps the field open.
    key(&mut app, KeyCode::F(3));
    for _ in 0..3 {
        key(&mut app, KeyCode::Backspace);
    }
    assert!(matches!(key(&mut app, KeyCode::Enter), UiAction::Continue));
    assert!(screen(&mut app, 80, 25).contains("a name has 1 to 60 characters"));
    key(&mut app, KeyCode::Esc);

    // The bytes of the group are neither the old nor the new ones.
    app.editor
        .document_mut()
        .overwrite(FileOffset::new(0), &[0x55])
        .unwrap();
    assert!(matches!(key(&mut app, KeyCode::F(7)), UiAction::Continue));
    let window = screen(&mut app, 80, 25);
    assert!(window.contains("One has other bytes at 0"), "{window}");
    assert!(window.contains("[?] One"), "{window}");
    app.editor
        .document_mut()
        .overwrite(FileOffset::new(0), &[0xA1])
        .unwrap();
    assert!(matches!(
        key(&mut app, KeyCode::F(7)),
        UiAction::StorePatchGroups
    ));
    assert!(!app.patch_groups.foreign);
    key(&mut app, KeyCode::Char(' '));
    assert_eq!(bytes(&mut app), [0; 16]);
}

#[test]
fn a_read_only_file_shows_its_groups_and_changes_nothing() {
    let mut app = ui(&[0; 16]);
    key(&mut app, KeyCode::F(3));
    type_text(&mut app, "A1");
    open_groups(&mut app);
    add_group(&mut app, "One");
    let groups = app.patch_groups.groups.clone();
    let mut reader = Ui::new(
        Editor::new(Document::new(MemorySource::new(vec![0; 16])), true),
        "fixture.bin".into(),
    );
    reader.patch_groups.groups = groups;
    let window = open_groups(&mut reader);
    assert!(window.contains("[ ] One"), "{window}");
    assert!(window.contains("chosen on"), "{window}");
    for code in [KeyCode::Char(' '), KeyCode::F(5)] {
        key(&mut reader, code);
        assert_eq!(bytes(&mut reader), [0; 16]);
        assert!(!reader.editor.is_editing());
    }
}
