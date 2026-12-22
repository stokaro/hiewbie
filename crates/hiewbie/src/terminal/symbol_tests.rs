use super::pe_loader_fixture::coff_auxiliary as coff;
use super::*;

#[path = "../../../../tests/fixtures/symbol_images.rs"]
pub(super) mod fixtures;
#[path = "../../../../tests/fixtures/aarch64_ilp32_imports.rs"]
mod ilp32;

#[test]
fn pe_summary_labels_utc_for_the_shortcut_and_help_action() {
    use super::dialog_inventory::{help_binding_index, select_help_binding};

    let timestamp = KeyEvent::new(KeyCode::F(9), KeyModifiers::ALT);
    for (bits, width, height) in [(32, 80, 25), (64, 100, 35)] {
        let mut original = coff::image(bits, false);
        original[0x88..0x8c].copy_from_slice(&1_704_164_645_u32.to_le_bytes());
        let mut viewer = ui(&original);
        let selected = FileOffset::new(0x24);
        viewer.editor.dispatch(Command::Goto(selected)).unwrap();
        let viewport = screen(&mut viewer, width, height);
        let generation = viewer.editor.document().generation();

        key(&mut viewer, KeyCode::F(8));
        let local = screen(&mut viewer, width, height);
        assert!(!local.contains("│ UTC"));
        viewer.key(timestamp);
        let utc = screen(&mut viewer, width, height);
        assert!(utc.contains("│ UTC    Tue Jan 02 03:04:05 2024"), "{utc}");
        for expected in [local, utc] {
            control(&mut viewer, KeyCode::Char('g'));
            let index = help_binding_index(viewer.active_help().unwrap(), timestamp);
            select_help_binding(index, |code| {
                key(&mut viewer, code);
            });
            assert_eq!(screen(&mut viewer, width, height), expected);
        }

        key(&mut viewer, KeyCode::Esc);
        assert_eq!(screen(&mut viewer, width, height), viewport);
        assert_eq!(viewer.editor.cursor(), selected);
        assert_eq!(viewer.editor.document().generation(), generation);
        assert!(!viewer.editor.document().is_dirty());
        assert_eq!(bytes(&mut viewer), original);
    }
}

#[test]
fn pe_symbol_mask_prompts_restore_drafts_and_share_the_help_fallback() {
    let image = fixtures::pe64();
    for (list_slot, filter_slot, row) in [(7, 9, 7), (7, 10, 8), (9, 9, 5)] {
        assert_symbol_mask_prompt(&image, list_slot, filter_slot, row);
    }
}

#[test]
fn pe_metadata_help_runs_the_same_actions_as_the_footer() {
    use super::dialog_inventory::{help_binding_index, select_help_binding};

    let original = fixtures::pe64();
    for (open, slot, label) in [
        ('h', 3, "Edit"),
        ('g', 2, "Block"),
        ('t', 7, "Import"),
        ('n', 8, "Header"),
        ('n', 4, "Fields"),
    ] {
        let open_page = || {
            let mut view = ui(&original);
            key(&mut view, KeyCode::F(8));
            key(&mut view, KeyCode::Char(open));
            view
        };
        let mut physical = open_page();
        let mut fallback = open_page();
        let before = screen(&mut fallback, 100, 35);
        let footer = before.lines().last().unwrap();
        assert!(
            footer.contains("Help") && footer.contains(label),
            "{open}: {footer}"
        );
        key(&mut fallback, KeyCode::F(1));
        let help = screen(&mut fallback, 100, 35);
        assert!(help.contains("[PE metadata]"));
        key(&mut fallback, KeyCode::Esc);
        assert_eq!(screen(&mut fallback, 100, 35), before);

        control(&mut fallback, KeyCode::Char('g'));
        assert_eq!(screen(&mut fallback, 100, 35), help);
        let function = KeyCode::F(slot);
        let index = help_binding_index(
            fallback.active_help().unwrap(),
            KeyEvent::new(function, KeyModifiers::NONE),
        );
        select_help_binding(index, |code| {
            key(&mut fallback, code);
        });
        key(&mut physical, function);
        assert_eq!(
            screen(&mut fallback, 100, 35),
            screen(&mut physical, 100, 35)
        );
        assert_eq!(fallback.editor.cursor(), physical.editor.cursor());
        assert_eq!(
            fallback.editor.navigation_order(),
            physical.editor.navigation_order()
        );
        assert!(!fallback.editor.document().is_dirty());
        assert_eq!(bytes(&mut fallback), original);
    }
}

#[test]
fn coff_auxiliary_dialog_follows_only_the_selected_records_current_bytes() {
    for bits in [32, 64] {
        let original = coff::image(bits, false);
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('n'));
        assert!(row_info(&mut ui).contains("COFF     3 auxiliary, A lists them"));
        key(&mut ui, KeyCode::Char('a'));
        let panel = screen(&mut ui, 100, 25);
        assert!(panel.contains(" COFF auxiliary "), "{panel}");
        assert!(panel.contains(coff::FILE_NAME), "{panel}");
        key(&mut ui, KeyCode::End);
        let panel = screen(&mut ui, 80, 25);
        assert!(panel.contains("3  FO 936+12"), "{panel}");
        assert!(panel.contains("File name continuation"), "{panel}");
        let footer = panel.lines().last().unwrap();
        assert!(footer.contains("Help") && !footer.contains("Import"));
        let generation = ui.editor.document().generation();
        for slot in [3, 5, 6, 8, 9, 10] {
            key(&mut ui, KeyCode::F(slot));
        }
        assert_eq!(screen(&mut ui, 80, 25), panel);
        key(&mut ui, KeyCode::F(1));
        let help = screen(&mut ui, 80, 25);
        assert!(help.contains("[COFF auxiliary records]"));
        assert!(help.contains("Follow the selected auxiliary record's bytes"));
        key(&mut ui, KeyCode::Enter);
        assert_eq!(screen(&mut ui, 80, 25), panel);
        control(&mut ui, KeyCode::Char('g'));
        assert_eq!(screen(&mut ui, 80, 25), help);
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(screen(&mut ui, 80, 25), help);
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 80, 25), panel);
        let info = row_info(&mut ui);
        assert!(info.contains("║ Record   FO 936+12 "), "{info}");
        assert!(info.contains("║ Details  File name continuation"), "{info}");
        assert_eq!(screen(&mut ui, 80, 25), panel);
        assert_eq!(ui.editor.document().generation(), generation);
        key(&mut ui, KeyCode::Esc);
        assert!(row_info(&mut ui).contains("║ Record   FO 900+12 "));
        key(&mut ui, KeyCode::Char('a'));
        key(&mut ui, KeyCode::End);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0x936));
        assert!(ui.dialog.is_none());
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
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
fn coff_truncated_auxiliary_group_can_follow_its_last_stored_record() {
    for bits in [32, 64] {
        let original = coff::with_partial_auxiliary_group(bits);
        for (width, height) in [(80, 25), (100, 35)] {
            let mut ui = ui(&original);
            key(&mut ui, KeyCode::F(8));
            key(&mut ui, KeyCode::Char('n'));
            key(&mut ui, KeyCode::End);
            let owner = screen(&mut ui, width, height);
            assert!(owner.contains("long_final_symbol"), "{owner}");
            assert!(row_info(&mut ui).contains("║ Record   FO A0E+12 "));
            key(&mut ui, KeyCode::Char('a'));
            key(&mut ui, KeyCode::End);
            let panel = screen(&mut ui, width, height);
            assert!(panel.contains("2  FO A32+12"), "{panel}");
            assert!(panel.contains("Raw auxiliary record"), "{panel}");
            assert!(!panel.contains("FO A44"), "{panel}");
            key(&mut ui, KeyCode::Enter);
            assert_eq!(ui.editor.cursor(), FileOffset::new(0xa32));
            assert!(ui.dialog.is_none());
            assert_eq!(bytes(&mut ui), original);
        }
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
    assert!(output.contains("external") && output.contains("│demo.dll ║"));
    let info = row_info(&mut ui);
    for row in [
        "Target   slot VA 140001160 ",
        "Record   FO 340+8 ",
        "Details  hint ",
    ] {
        assert!(info.contains(row), "{row}: {info}");
    }
    key(&mut ui, KeyCode::Char('j'));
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
    let forwarder = screen(&mut ui, 100, 25);
    assert!(forwarder.contains("= .00000001`40001290 "), "{forwarder}");
    assert!(row_info(&mut ui).contains("Target   forwarder FO 490 "));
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
    assert!(screen(&mut ui, 80, 25).contains("═ 3 symbols "));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), 0x340);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn malformed_pe_forwarder_preserves_export_selection_and_record_navigation() {
    for bits in [32, 64] {
        let original = super::pe_loader_fixture::with_unterminated_forwarder(bits);
        for width in [80, 100] {
            let mut ui = ui(&original);
            ui.editor
                .dispatch(Command::SetMode(ViewMode::Code))
                .unwrap();
            let cursor = ui.editor.cursor();
            let history = ui.editor.navigation_order();
            key(&mut ui, KeyCode::F(8));
            key(&mut ui, KeyCode::F(9));
            key(&mut ui, KeyCode::Down);
            let panel = screen(&mut ui, width, 25);
            assert!(row_info(&mut ui).contains("Target   no target "));
            assert!(panel.contains("route"), "{panel}");
            assert!(panel.contains("zulu") && panel.contains("delta"), "{panel}");

            key(&mut ui, KeyCode::Enter);
            assert!(ui.message.contains("no file-backed target"));
            assert!(matches!(&ui.dialog, Some(Dialog::Analysis(dialog)) if dialog.selected == 1));
            assert_eq!(ui.editor.cursor(), cursor);
            assert_eq!(ui.editor.navigation_order(), history);
            key(&mut ui, KeyCode::Esc);
            assert!(screen(&mut ui, width, 25).contains("Dir"));

            key(&mut ui, KeyCode::F(9));
            key(&mut ui, KeyCode::Down);
            key(&mut ui, KeyCode::Char('r'));
            assert!(ui.dialog.is_none());
            assert_eq!(ui.editor.cursor(), FileOffset::new(0x744));
            assert_eq!(bytes(&mut ui), original);
        }
    }
}

#[test]
fn pe_exports_sort_and_mask_keep_the_checked_selected_row() {
    use super::pe_loader_fixture as pe;
    for bits in [32, 64] {
        let original = pe::with_sorted_exports(bits, false);
        let mut ui = ui(&original);
        ui.editor
            .dispatch(Command::SetMode(ViewMode::Code))
            .unwrap();
        let cursor = ui.editor.cursor();
        let history = ui.editor.navigation_order();
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(9));
        let initial = screen(&mut ui, 100, 25);
        assert!(initial.contains("byOrd") && initial.contains("byOffs"));
        assert!(initial.contains("byName") && initial.contains("Filter"));
        key(&mut ui, KeyCode::Down);

        for (sort, order, selected) in [
            (3, ["alpha", "zulu", "delta", "other.forward"], 3),
            (4, ["other.forward", "alpha", "delta", "zulu"], 0),
            (2, ["zulu", "other.forward", "alpha", "delta"], 1),
        ] {
            key(&mut ui, KeyCode::F(sort));
            key(&mut ui, KeyCode::F(sort));
            let panel = screen(&mut ui, 100, 25);
            let positions = order.map(|name| panel.find(name).unwrap());
            assert!(
                positions.windows(2).all(|pair| pair[0] < pair[1]),
                "{panel}"
            );
            assert!(
                matches!(&ui.dialog, Some(Dialog::Analysis(dialog)) if dialog.selected == selected)
            );
        }

        key(&mut ui, KeyCode::F(9));
        assert!(ui.has_input_caret());
        ui.paste("A*");
        key(&mut ui, KeyCode::Enter);
        let filtered = screen(&mut ui, 100, 25);
        assert!(filtered.contains("═A*═") && filtered.contains("alpha"));
        assert!(!filtered.contains("zulu") && !filtered.contains("other.forward"));
        key(&mut ui, KeyCode::F(9));
        ui.paste("z*");
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 100, 25), filtered);

        key(&mut ui, KeyCode::F(9));
        ui.paste("#2");
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Enter);
        let empty = screen(&mut ui, 100, 25);
        assert!(empty.contains("═#2═") && !empty.contains("alpha"));
        assert_eq!(ui.editor.cursor(), cursor);
        assert_eq!(ui.editor.navigation_order(), history);

        key(&mut ui, KeyCode::F(9));
        key(&mut ui, KeyCode::PageUp);
        key(&mut ui, KeyCode::Enter);
        let all = screen(&mut ui, 100, 25);
        assert!(all.contains("═*═") && all.contains("zulu") && all.contains("alpha"));
        key(&mut ui, KeyCode::F(9));
        ui.paste("*forward*");
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor().get(), 0x790);
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        assert_unchanged(&mut ui, &original);
    }
}

#[test]
fn pe_exports_match_a_named_forwarder_by_either_stored_string() {
    use super::pe_loader_fixture as pe;
    for bits in [32, 64] {
        let original = pe::with_sorted_exports(bits, true);
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(9));
        for mask in ["r*", "*forward*"] {
            key(&mut ui, KeyCode::F(9));
            ui.paste(mask);
            key(&mut ui, KeyCode::Enter);
            let text = screen(&mut ui, 100, 25);
            assert!(
                text.contains("route = other.forward") && !text.contains("alpha"),
                "{text}"
            );
        }
        key(&mut ui, KeyCode::Char('r'));
        assert_eq!(ui.editor.cursor().get(), 0x744);
        assert_eq!(bytes(&mut ui), original);
    }
}

#[test]
fn pe_exports_reject_a_stale_mask_and_keep_the_cursor() {
    let original = super::pe_loader_fixture::with_sorted_exports(64, false);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(9));
    key(&mut ui, KeyCode::F(9));
    ui.paste("a*");
    let history = ui.editor.navigation_order();
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(0x768), b"X")
        .unwrap();
    key(&mut ui, KeyCode::Enter);
    assert!(ui.message.contains("stale"));
    assert_eq!(ui.editor.cursor().get(), 0);
    assert_eq!(ui.editor.navigation_order(), history);

    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(9));
    assert!(screen(&mut ui, 100, 25).contains("Xlpha"));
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
    assert!(row_info(&mut ui).contains("forwarder FO 490"));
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
    // Escape returns to the summary, and a second Escape closes it.
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    original[0x460] = b'E';
    ui.editor.complete_save(MemorySource::new(original));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(9));
    assert!(screen(&mut ui, 80, 25).contains("Entry_symbol"));
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn damaged_import_thunks_preserve_header_and_code_navigation() {
    let mut original = fixtures::pe64();
    fixtures::put32(&mut original, 0x300, u32::MAX);
    // Without its lookup table, the address table still has the names.
    let mut restored = ui(&original);
    key(&mut restored, KeyCode::F(8));
    key(&mut restored, KeyCode::F(7));
    let imports = screen(&mut restored, 80, 25);
    assert!(imports.contains("0 external") && imports.contains("│demo.dll ║"));
    let info = row_info(&mut restored);
    assert!(info.contains("║ Note  "), "{info}");

    // A slot that holds an address of another image has no name.
    fixtures::put32(&mut original, 0x360, 0x8000_1234);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(7));
    let imports = screen(&mut ui, 80, 25);
    assert!(
        imports.contains("<names unavailable>") && imports.contains("│demo.dll ║"),
        "{imports}"
    );
    let info = row_info(&mut ui);
    assert!(info.contains("║ Record   FO 300+14 "), "{info}");
    assert!(
        info.contains("║ Note     Malformed ordinary PE imports"),
        "{info}"
    );
    // HIEW opens no window without delay imports.
    key(&mut ui, KeyCode::F(8));
    assert_eq!(screen(&mut ui, 80, 25), imports);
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
    alt(&mut ui, KeyCode::F(7));
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("slot VA 400300    external"));
    assert!(row_info(&mut ui).contains("║ Record   FO 238+18 "));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x300);

    key(&mut ui, KeyCode::F(8));
    alt(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), 0x238);
    assert_eq!(bytes(&mut ui), original);

    let mut broken = original;
    fixtures::put32(&mut broken, 0x2b4, u32::MAX);
    ui.editor.complete_save(MemorySource::new(broken.clone()));
    key(&mut ui, KeyCode::F(8));
    alt(&mut ui, KeyCode::F(7));
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("No entries. ELF DT_HASH unavailable"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x238);
    assert_eq!(bytes(&mut ui), broken);
}

#[test]
fn sectionless_aarch64_ilp32_dialog_follows_checked_slots_and_rejects_conflicts() {
    for big in [false, true] {
        let original = ilp32::sectionless(big);
        let mut viewer = ui(&original);
        key(&mut viewer, KeyCode::F(8));
        alt(&mut viewer, KeyCode::F(7));
        let output = screen(&mut viewer, 100, 25);
        assert!(output.contains("slot VA 400300    core_call"), "{output}");
        assert!(row_info(&mut viewer).contains("║ Record   FO 1D0+10 "));
        key(&mut viewer, KeyCode::Enter);
        assert_eq!(viewer.editor.cursor().get(), 0x300);
        key(&mut viewer, KeyCode::F(8));
        alt(&mut viewer, KeyCode::F(7));
        key(&mut viewer, KeyCode::Char('r'));
        assert_eq!(viewer.editor.cursor().get(), 0x1d0);
        assert_eq!(bytes(&mut viewer), original);

        let shared = ilp32::with_shared_slot(big);
        let mut viewer = ui(&shared);
        key(&mut viewer, KeyCode::F(8));
        alt(&mut viewer, KeyCode::F(7));
        let history = viewer.editor.navigation_order();
        for name in ["core_call", "core_data"] {
            let frame = screen(&mut viewer, 100, 25);
            assert!(
                frame.contains(&format!("no target         {name}")),
                "{frame}"
            );
            key(&mut viewer, KeyCode::Enter);
            assert!(viewer.message.contains("no file-backed target"));
            assert_eq!(viewer.editor.cursor(), FileOffset::new(0));
            assert_eq!(viewer.editor.navigation_order(), history);
            key(&mut viewer, KeyCode::Down);
        }
        key(&mut viewer, KeyCode::Char('r'));
        assert_eq!(viewer.editor.cursor(), FileOffset::new(0x1e0));
        assert_eq!(bytes(&mut viewer), shared);
    }
}

#[test]
fn macho_dyld_lists_slots_and_export_records_in_the_existing_header_dialogs() {
    let original = dyld::modern(6);
    let mut ui = ui(&original);

    key(&mut ui, KeyCode::F(8));
    assert!(ui.editor.symbols().is_none());
    alt(&mut ui, KeyCode::F(7));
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

pub(super) fn record_pe_inventory(output: &mut String) {
    use super::dialog_inventory::{
        help_binding_index, observe, record_editor_help, select_help_binding,
    };
    use crate::terminal::analysis::AnalysisPage;

    let image = fixtures::pe64();
    let mut viewer = ui(&image);
    key(&mut viewer, KeyCode::F(8));
    assert!(
        matches!(&viewer.dialog, Some(Dialog::Analysis(dialog)) if dialog.page == AnalysisPage::Overview)
    );
    observe(
        output,
        &mut viewer,
        "PE header without TLS callback",
        "H21",
        1,
    );

    control(&mut viewer, KeyCode::Char('g'));
    let active = record_editor_help(output, "PE header Help shortcuts", "H21", &mut viewer);
    let timestamp = KeyEvent::new(KeyCode::F(9), KeyModifiers::ALT);
    let index = help_binding_index(active, timestamp);
    select_help_binding(index, |code| {
        key(&mut viewer, code);
    });
    let enabled = |viewer: &Ui<_>| matches!(&viewer.dialog, Some(Dialog::Analysis(dialog)) if dialog.uses_utc_timestamp());
    assert!(
        enabled(&viewer),
        "Help should toggle the displayed timestamp to UTC"
    );
    viewer.key(timestamp);
    assert!(
        !enabled(&viewer),
        "the physical chord should restore local time"
    );
    assert_eq!(viewer.editor.cursor(), FileOffset::new(0));
    assert!(!viewer.editor.document().is_dirty());
    assert_eq!(bytes(&mut viewer), image);

    let mut viewer = ui(&image);
    key(&mut viewer, KeyCode::F(8));
    key(&mut viewer, KeyCode::F(3));
    observe(output, &mut viewer, "PE header field list", "H21", 1);
    for _ in 0..7 {
        key(&mut viewer, KeyCode::Down);
    }
    key(&mut viewer, KeyCode::F(3));
    assert!(viewer.has_input_caret());
    observe(output, &mut viewer, "PE header bits editor", "H21", 1);
    key(&mut viewer, KeyCode::Esc);
    key(&mut viewer, KeyCode::Esc);
    key(&mut viewer, KeyCode::F(6));
    key(&mut viewer, KeyCode::F(3));
    observe(output, &mut viewer, "PE section header fields", "H21", 1);
    assert!(!viewer.editor.document().is_dirty());

    // #958: OldHdr F3 opens HIEW's DOS header list over the stub panel.
    let mut viewer = ui(&image);
    key(&mut viewer, KeyCode::F(8));
    key(&mut viewer, KeyCode::F(8));
    observe(output, &mut viewer, "PE DOS stub header", "H21", 1);
    key(&mut viewer, KeyCode::F(3));
    observe(output, &mut viewer, "PE DOS header field list", "H21", 1);
    assert!(!viewer.editor.document().is_dirty());

    for (slot, page, context) in [
        (6, AnalysisPage::Regions, "PE section list"),
        (10, AnalysisPage::PeDirectories, "PE data directory list"),
        (7, AnalysisPage::Imports, "PE import list"),
        (9, AnalysisPage::Exports, "PE export list"),
    ] {
        let mut viewer = ui(&image);
        key(&mut viewer, KeyCode::F(8));
        key(&mut viewer, KeyCode::F(slot));
        assert!(matches!(&viewer.dialog, Some(Dialog::Analysis(dialog)) if dialog.page == page));
        observe(output, &mut viewer, context, "H21", 1);

        if page == AnalysisPage::Imports {
            key(&mut viewer, KeyCode::F(6));
            observe(output, &mut viewer, "PE raw import tables", "H21", 1);
            key(&mut viewer, KeyCode::Esc);
            key(&mut viewer, KeyCode::F(7));
            assert!(
                matches!(&viewer.dialog, Some(Dialog::Analysis(dialog)) if dialog.pe_import_picker.is_some())
            );
            observe(output, &mut viewer, "PE import DLL chooser", "H21", 1);
            key(&mut viewer, KeyCode::Esc);
            let delay = super::pe_loader_fixture::image(64, false);
            let mut delay = ui(&delay);
            key(&mut delay, KeyCode::F(8));
            key(&mut delay, KeyCode::F(7));
            observe(output, &mut delay, "PE delay import list", "H21", 1);
            key(&mut delay, KeyCode::F(8));
            observe(output, &mut delay, "PE delay DLL chooser", "H21", 1);
            key(&mut viewer, KeyCode::F(7));
            key(&mut viewer, KeyCode::Enter);
            assert!(matches!(&viewer.dialog, Some(Dialog::Analysis(dialog))
                    if dialog.pe_imports.as_ref().and_then(|list| list.library()).is_some()));
            observe(
                output,
                &mut viewer,
                "PE imports filtered by DLL descriptor",
                "H21",
                1,
            );

            for (slot, context) in [(9, "PE import name mask"), (10, "PE import DLL mask")] {
                key(&mut viewer, KeyCode::F(slot));
                assert!(viewer.has_input_caret(), "{context}");
                observe(output, &mut viewer, context, "H10, H21", 1);
                key(&mut viewer, KeyCode::Esc);
            }
        } else if page == AnalysisPage::Exports {
            key(&mut viewer, KeyCode::F(9));
            assert!(viewer.has_input_caret());
            observe(output, &mut viewer, "PE export name mask", "H10, H21", 1);
        }
    }

    let mut viewer = ui(&super::pe_exceptions_ui::amd64());
    key(&mut viewer, KeyCode::F(8));
    viewer.key(KeyEvent::new(KeyCode::F(4), KeyModifiers::ALT));
    observe(output, &mut viewer, "PE exception table", "H21", 1);

    let image = coff::image(64, false);
    for (open, page, context) in [
        ('h', AnalysisPage::Fields, "PE numeric header fields"),
        ('g', AnalysisPage::FileLayout, "PE file ranges"),
        ('t', AnalysisPage::Structures, "PE structure records"),
        ('n', AnalysisPage::Symbols, "PE symbol list"),
    ] {
        let mut viewer = ui(&image);
        key(&mut viewer, KeyCode::F(8));
        key(&mut viewer, KeyCode::Char(open));
        assert!(matches!(&viewer.dialog, Some(Dialog::Analysis(dialog)) if dialog.page == page));
        observe(output, &mut viewer, context, "H21", 1);
        if page == AnalysisPage::Symbols {
            key(&mut viewer, KeyCode::Char('a'));
            assert!(
                matches!(&viewer.dialog, Some(Dialog::Analysis(dialog)) if dialog.coff_auxiliary.is_some())
            );
            observe(output, &mut viewer, "PE COFF auxiliary records", "H21", 1);
        }
    }
}
