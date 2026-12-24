use super::{pe_loader_fixture as fixture, *};

#[test]
fn pe_import_dialog_follows_the_delay_slot_or_lookup_record() {
    let original = fixture::image(64, false);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    assert!(ui.editor.symbols().is_none());
    key(&mut ui, KeyCode::F(7));
    let output = screen(&mut ui, 100, 25);
    assert!(
        output.contains("named_symbol") && output.contains("║probe.dll ║"),
        "{output}"
    );
    let info = row_info(&mut ui);
    for row in [
        "Target   slot VA 401250 ",
        "Record   FO 420+8 ",
        "Details  hint 7;",
    ] {
        assert!(info.contains(row), "{row}: {info}");
    }
    key(&mut ui, KeyCode::Char('j'));
    assert_eq!(ui.editor.cursor().get(), fixture::IAT as u64);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), fixture::LOOKUP as u64);
    assert_unchanged(&mut ui, &original);
}

#[test]
fn pe_dll_pickers_filter_same_named_tables_and_preserve_the_editor_position() {
    for bits in [32, 64] {
        let original = fixture::with_ordinary_import(bits, false, false);
        let mut ui = ui(&original);
        ui.dispatch(Command::SetMode(ViewMode::Code));
        let origin = FileOffset::new(fixture::CODE as u64);
        ui.dispatch(Command::Goto(origin));
        let history = ui.editor.navigation_order();
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(7));
        let all = screen(&mut ui, 100, 25);
        assert!(all.contains("ordinary_symbol") && all.contains("named_symbol"));
        key(&mut ui, KeyCode::F(7));
        let ordinary = screen(&mut ui, 80, 25);
        assert!(ordinary.contains("═ Import DLLs ═"));
        let info = row_info(&mut ui);
        assert!(info.contains("║ Name     probe.dll "), "{info}");
        assert!(info.contains("║ Record   FO 700+14 "), "{info}");
        assert_eq!(screen(&mut ui, 80, 25), ordinary);
        key(&mut ui, KeyCode::Enter);
        let filtered = screen(&mut ui, 80, 25);
        assert!(filtered.contains("═probe.dll═") && filtered.contains("ordinary_symbol"));
        // The first row belongs to the code behind the list.
        let list: String = filtered.lines().skip(2).collect();
        assert!(!list.contains("named_symbol") && !list.contains("forward.dll"));

        key(&mut ui, KeyCode::F(8));
        let delay = screen(&mut ui, 100, 25);
        assert!(delay.contains("═ Delay DLLs ═"));
        assert!(row_info(&mut ui).contains("║ Record   FO 300+20 "));
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 80, 25), filtered);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Enter);
        let filtered = screen(&mut ui, 100, 25);
        assert!(filtered.contains("═probe.dll═"));
        assert!(filtered.contains("named_symbol") && filtered.contains("   17  "));
        assert!(!filtered.contains("ordinary_symbol") && !filtered.contains("forward.dll"));

        ui.key(KeyEvent::new(KeyCode::F(6), KeyModifiers::ALT));
        assert_eq!(screen(&mut ui, 100, 25), all);
        key(&mut ui, KeyCode::Esc);
        let header = screen(&mut ui, 100, 25);
        assert!(header.contains("Import") && !header.contains("byOrd"));
        assert_eq!(ui.editor.cursor(), origin);
        assert_eq!(ui.editor.navigation_order(), history);
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('r'));
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor().get(), fixture::DELAY as u64);
        assert_eq!(bytes(&mut ui), original);
    }
}

#[test]
fn pe_dll_picker_help_preserves_the_selected_descriptor() {
    for bits in [32, 64] {
        let original = fixture::with_three_ordinary_imports(bits);
        for (width, height) in [(80, 25), (100, 35)] {
            for (slot, title, symbol) in [
                (7, "Import DLLs", "middle_fn"),
                (8, "Delay DLLs", "named_symbol"),
            ] {
                let mut ui = ui(&original);
                ui.dispatch(Command::SetMode(ViewMode::Code));
                let origin = FileOffset::new(fixture::CODE as u64);
                ui.dispatch(Command::Goto(origin));
                let history = ui.editor.navigation_order();
                for action in [KeyCode::F(8), KeyCode::F(7), KeyCode::F(slot)] {
                    key(&mut ui, action);
                }
                if slot == 7 {
                    key(&mut ui, KeyCode::Down);
                }
                let picker = screen(&mut ui, width, height);
                assert!(picker.contains(title));
                key(&mut ui, KeyCode::F(1));
                let help = screen(&mut ui, width, height);
                assert!(help.contains("[PE import DLL picker]"), "{help}");
                assert!(picker.lines().last().unwrap().contains("1Help"));
                assert!(help.contains("Select the highlighted DLL"));
                assert!(!help.contains("Go to the checked import pointer slot"));
                key(&mut ui, KeyCode::Esc);
                assert_eq!(screen(&mut ui, width, height), picker);
                control(&mut ui, KeyCode::Char('g'));
                assert_eq!(screen(&mut ui, width, height), help);
                key(&mut ui, KeyCode::Esc);
                assert_eq!(screen(&mut ui, width, height), picker);
                ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::SHIFT));
                assert_eq!(screen(&mut ui, width, height), picker);
                key(&mut ui, KeyCode::Enter);
                let filtered = screen(&mut ui, width, height);
                assert!(!filtered.contains(title));
                assert!(filtered.contains(symbol), "{filtered}");
                assert_eq!(ui.editor.cursor(), origin);
                assert_eq!(ui.editor.navigation_order(), history);
                assert_eq!(bytes(&mut ui), original);
                assert!(!ui.editor.document().is_dirty());
            }
        }
    }
}

#[test]
fn pe_dll_picker_handles_empty_and_stale_descriptors() {
    let original = fixture::image(64, false);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(7));
    let list = screen(&mut ui, 80, 25);
    // HIEW opens no window without descriptors.
    key(&mut ui, KeyCode::F(7));
    assert_eq!(screen(&mut ui, 80, 25), list);
    key(&mut ui, KeyCode::F(8));
    let origin = ui.editor.cursor();
    let history = ui.editor.navigation_order();
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(0x380), b"X")
        .unwrap();
    for action in [KeyCode::Enter, KeyCode::Char('j'), KeyCode::Char('r')] {
        ui.message.clear();
        key(&mut ui, action);
        assert!(ui.message.contains("stale"));
        assert_eq!(ui.editor.cursor(), origin);
        assert_eq!(ui.editor.navigation_order(), history);
    }
    let stale = screen(&mut ui, 80, 25);
    assert!(stale.contains("Metadata selection is stale"), "{stale}");
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::F(8));
    let info = row_info(&mut ui);
    assert!(info.contains("Name     Xrobe.dll ") && info.contains("FO 300+20 "));
}

#[test]
fn malformed_ordinary_dll_has_a_raw_record_and_no_slot_in_the_native_picker() {
    for (bits, terminal_width) in [(32, 80), (32, 100), (64, 80), (64, 100)] {
        let original = fixture::with_empty_ordinary_dll_name(bits);
        let mut ui = ui(&original);
        let cursor = ui.editor.cursor();
        let history = ui.editor.navigation_order();
        // The substitute name sorts before the stored names.
        for action in [KeyCode::F(8), KeyCode::F(7), KeyCode::F(7)] {
            key(&mut ui, action);
        }
        let picker = screen(&mut ui, terminal_width, 30);
        for row in ["alpha.dll", "<ordinary DLL descriptor 2>", "omega.dll"] {
            assert!(picker.contains(row), "{row}: {picker}");
        }
        key(&mut ui, KeyCode::Enter);
        let selected = screen(&mut ui, terminal_width, 30);
        assert!(selected.contains("<names unavailable>"), "{selected}");
        assert!(row_info(&mut ui).contains("║ Record   FO 714+14 "));
        assert!(!selected.contains("middle_fn"), "{selected}");
        key(&mut ui, KeyCode::Enter);
        assert!(ui.message.contains("no checked import pointer slot"));
        assert_eq!(ui.editor.cursor(), cursor);
        assert_eq!(ui.editor.navigation_order(), history);
        key(&mut ui, KeyCode::Esc);
        assert!(screen(&mut ui, terminal_width, 30).contains("Dir"));

        for action in [KeyCode::F(7), KeyCode::F(7), KeyCode::Char('r')] {
            key(&mut ui, action);
        }
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor(), FileOffset::new(0x714));
        assert_eq!(bytes(&mut ui), original);
    }
}

#[test]
fn bound_dependency_can_follow_its_record_with_no_runtime_target() {
    let mut original = fixture::image(32, true);
    let delay_descriptor = 0x98 + 96 + 13 * 8;
    original[delay_descriptor..delay_descriptor + 8].fill(0);
    // On the summary a bound-only table leaves F7 gray. N still lists
    // the dependencies and R can follow the forwarder record.
    let mut summary = ui(&original);
    key(&mut summary, KeyCode::F(8));
    key(&mut summary, KeyCode::F(7));
    assert!(
        matches!(&summary.dialog, Some(Dialog::Analysis(d)) if d.page == AnalysisPage::Overview)
    );
    key(&mut summary, KeyCode::Char('n'));
    key(&mut summary, KeyCode::Down);
    assert!(screen(&mut summary, 100, 25).contains("forward.dll"));
    key(&mut summary, KeyCode::Char('r'));
    assert_eq!(summary.editor.cursor().get(), (fixture::BOUND + 8) as u64);
    assert_unchanged(&mut summary, &original);

    // HIEW lists no bound DLL among the imports. N keeps its record.
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('n'));
    key(&mut ui, KeyCode::Down);
    let output = screen(&mut ui, 100, 25);
    assert!(
        row_info(&mut ui).contains("bound forwarder from probe.dll"),
        "{output}"
    );
    key(&mut ui, KeyCode::Enter);
    assert!(ui.message.contains("no file-backed target"));
    assert_eq!(ui.editor.cursor().get(), 0);
    key(&mut ui, KeyCode::F(7));
    let output = screen(&mut ui, 100, 25);
    assert!(!output.contains("forward.dll"), "{output}");
    assert!(output.contains("The parsed tables have no entries"));
    for action in [KeyCode::Enter, KeyCode::Char('j'), KeyCode::Char('r')] {
        key(&mut ui, action);
        assert!(ui.dialog.is_some() && !ui.editor.is_searching_references());
        assert_eq!(ui.editor.cursor().get(), 0);
    }
    assert_unchanged(&mut ui, &original);
}

#[test]
fn decode_names_pe_import_operands_and_preserves_checked_slots() {
    for bits in [32, 64] {
        let mut original = fixture::image(bits, false);
        let wide = bits == 64;
        let width = usize::from(bits / 8);
        let jump = fixture::CODE + 16;
        let mov = fixture::CODE + 24;
        let pointer = |field: usize, slot: usize| {
            if wide {
                (slot - field - 4) as u32
            } else {
                fixture::BASE as u32 + fixture::rva(slot)
            }
        };
        original[jump + 1] = 0x25;
        fixture::dword(
            &mut original,
            jump + 2,
            pointer(jump + 2, fixture::IAT + width),
        );
        original[mov..mov + 2].copy_from_slice(&[0x8b, 0x05]);
        fixture::dword(&mut original, mov + 2, pointer(mov + 2, fixture::IAT));
        if !wide {
            // Exercise the same slots through the ordinary PE import directory.
            let dirs = 0x98 + 96;
            original[dirs + 13 * 8..dirs + 14 * 8].fill(0);
            fixture::dword(&mut original, dirs + 8, fixture::rva(fixture::DELAY));
            fixture::dword(&mut original, dirs + 12, 40);
            original[fixture::DELAY..fixture::DELAY + 64].fill(0);
            for (field, offset) in [(0, fixture::LOOKUP), (12, 0x380), (16, fixture::IAT)] {
                fixture::dword(&mut original, fixture::DELAY + field, fixture::rva(offset));
            }
        }
        let mut ui = ui(&original);
        let origin = FileOffset::new(fixture::CODE as u64);
        ui.dispatch(Command::SetMode(ViewMode::Code));
        ui.dispatch(Command::Goto(origin));
        ui.top = origin.get();
        let labels = screen(&mut ui, 130, 25);
        assert!(
            labels
                .lines()
                .any(|row| row.contains("call         named_symbol")),
            "{labels}"
        );
        assert!(
            labels
                .lines()
                .any(|row| row.contains("jmp          probe.17")),
            "{labels}"
        );
        assert!(
            labels.lines().any(|row| row.contains("eax,named_symbol")),
            "{labels}"
        );
        assert!(ui.editor.symbols().is_none());

        let revision = ui.editor.document().revision().unwrap();
        ui.key(KeyEvent::new(KeyCode::F(11), KeyModifiers::ALT));
        let numeric = screen(&mut ui, 130, 25);
        assert!(!numeric.contains("named_symbol") && !numeric.contains("probe.17"));
        assert!(numeric.contains(if wide { "q,[" } else { "d,[" }));
        index_command(&mut ui, "analysis.toggle-import-names");
        assert_eq!(screen(&mut ui, 130, 25), labels);
        assert_eq!(ui.editor.cursor(), origin);
        assert!(revision.matches(ui.editor.document()));
        // The loader fills the slot, so the key opens it in Hex.
        assert!(
            labels
                .lines()
                .any(|row| row.ends_with("named_symbol --↓1*"))
        );
        ui.dispatch(Command::FollowBranch(1));
        assert_eq!(ui.editor.cursor().get(), fixture::IAT as u64);
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(ui.editor.cursor(), origin);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        ui.dispatch(Command::OpenBranchSlot(1));
        assert_eq!(ui.editor.cursor().get(), fixture::IAT as u64);
        assert_eq!(bytes(&mut ui), original);
    }
}

#[test]
fn decode_import_names_refresh_after_mutation_and_clear_on_raw_view() {
    let original = fixture::image(64, false);
    let mut ui = ui(&original);
    let origin = FileOffset::new(fixture::CODE as u64);
    let slot = VirtualAddress::new(fixture::BASE + u64::from(fixture::rva(fixture::IAT)));
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::Goto(origin));
    assert!(screen(&mut ui, 130, 25).contains("named_symbol"));
    key(&mut ui, KeyCode::F(3));
    assert!(!screen(&mut ui, 130, 25).contains("named_symbol"));
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(0x4e2), b"newer_symbol")
        .unwrap();
    assert!(ui.editor.code_import_name(slot).is_none());
    let rows = ui.editor.code_rows(1).unwrap();
    ui.editor.prepare_code_imports(&rows);
    assert_eq!(
        ui.editor.code_import_name(slot).unwrap().name,
        "newer_symbol"
    );
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 130, 25).contains("named_symbol"));
    assert_eq!(bytes(&mut ui), original);
    ui.dispatch(Command::SetRaw(true));
    assert!(!screen(&mut ui, 130, 25).contains("named_symbol"));
    assert!(ui.editor.code_import_name(slot).is_none());
}

#[test]
fn decode_suppresses_ambiguous_imports_and_escapes_control_bytes() {
    let mut original = fixture::image(64, false);
    original[0x4e2..0x4e8].copy_from_slice(b"bad\x1b!\0");
    let mut ui = ui(&original);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::Goto(FileOffset::new(fixture::CODE as u64)));
    let frame = screen(&mut ui, 130, 25);
    assert!(frame.contains("bad\\u{1b}!"), "{frame}");
    assert!(!frame.contains('\x1b'));

    // A second directory claims the same IAT through identical lookup records.
    let descriptor = fixture::DELAY + 64;
    fixture::dword(&mut original, 0x98 + 112 + 8, fixture::rva(descriptor));
    fixture::dword(&mut original, 0x98 + 112 + 12, 40);
    for (field, offset) in [(0, fixture::LOOKUP), (12, 0x380), (16, fixture::IAT)] {
        fixture::dword(&mut original, descriptor + field, fixture::rva(offset));
    }
    let mut ambiguous = super::ui(&original);
    ambiguous.dispatch(Command::SetMode(ViewMode::Code));
    ambiguous.dispatch(Command::Goto(FileOffset::new(fixture::CODE as u64)));
    let frame = screen(&mut ambiguous, 130, 25);
    assert!(!frame.contains("bad\\u{1b}!"));
    assert!(frame.contains("q,["));
}

#[test]
fn pe_import_sort_and_both_masks_follow_checked_records() {
    for bits in [32, 64] {
        let mut original = fixture::with_ordinary_import(bits, false, false);
        fixture::dword(&mut original, fixture::ORDINARY + 12, fixture::rva(0x7b0));
        original[0x7b0..0x7b8].copy_from_slice(b"alp.dll\0");
        original[0x792..0x798].copy_from_slice(b"zebra\0");
        let mut ui = ui(&original);
        ui.dispatch(Command::SetMode(ViewMode::Code));
        let cursor = ui.editor.cursor();
        let history = ui.editor.navigation_order();
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(7));

        for (sort, order) in [
            (3, ["zebra", "named_symbol", "   17  "]),
            (4, ["   17  ", "named_symbol", "zebra"]),
            (5, ["zebra", "named_symbol", "   17  "]),
        ] {
            key(&mut ui, KeyCode::Down);
            key(&mut ui, KeyCode::F(sort));
            key(&mut ui, KeyCode::F(sort));
            let panel = screen(&mut ui, 100, 25);
            let positions = order.map(|name| panel.find(name).unwrap());
            assert!(
                positions.windows(2).all(|pair| pair[0] < pair[1]),
                "{panel}"
            );
            let Some(Dialog::Analysis(dialog)) = &ui.dialog else {
                panic!("expected PE Imports");
            };
            assert_eq!(dialog.selected, 0);
        }

        key(&mut ui, KeyCode::F(9));
        assert!(ui.has_input_caret());
        ui.paste("N*");
        key(&mut ui, KeyCode::Enter);
        let named = screen(&mut ui, 100, 25);
        assert!(named.contains("═N*═") && named.contains("named_symbol"));
        assert!(!named.contains("zebra") && !named.contains("   17  "));

        key(&mut ui, KeyCode::F(10));
        assert!(screen(&mut ui, 80, 25).contains("Enter filter"));
        ui.paste("ALP*");
        key(&mut ui, KeyCode::Enter);
        let empty = screen(&mut ui, 100, 25);
        assert!(empty.contains("═N*═") && empty.contains("═ALP*═"));
        assert!(!empty.contains("named_symbol"));
        for code in [KeyCode::Enter, KeyCode::Char('r'), KeyCode::F(11)] {
            key(&mut ui, code);
            assert_eq!(ui.editor.cursor(), cursor);
            assert_eq!(ui.editor.navigation_order(), history);
        }

        key(&mut ui, KeyCode::F(9));
        ui.paste("z*");
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 100, 25), empty);
        key(&mut ui, KeyCode::F(9));
        ui.paste("*");
        key(&mut ui, KeyCode::Enter);
        let dll_only = screen(&mut ui, 100, 25);
        assert!(dll_only.contains("═ALP*═") && dll_only.contains("zebra"));
        assert!(!dll_only.contains("named_symbol"));
        key(&mut ui, KeyCode::Char('r'));
        assert_eq!(ui.editor.cursor().get(), 0x730);
        assert_unchanged(&mut ui, &original);
    }
}

#[test]
fn pe_import_masks_keep_the_selected_record_among_duplicate_names_in_both_orders() {
    // Two ordinary descriptors and one delay descriptor import the same
    // name. The DLL mask drops the first duplicate. The name mask drops
    // the ordinal-only row and the unrelated third ordinary import.
    for bits in [32, 64] {
        let mut original = fixture::with_three_ordinary_imports(bits);
        for at in [0x6da, 0x6e6, 0x4e2] {
            original[at..at + 5].copy_from_slice(b"Twin\0");
        }
        let count = |app: &mut Ui<MemorySource>, text: &str| {
            screen(app, 100, 25)
                .lines()
                .filter(|row| row.contains(text))
                .count()
        };
        // The delay import is the third record with the name.
        let selected = |app: &mut Ui<MemorySource>| row_info(app).contains("Record   FO 420+");
        for order in [[9, 10], [10, 9]] {
            let mut app = ui(&original);
            let origin = app.editor.cursor();
            let history = app.editor.navigation_order();
            key(&mut app, KeyCode::F(8));
            key(&mut app, KeyCode::F(7));
            let mut steps = 0;
            while !selected(&mut app) {
                key(&mut app, KeyCode::Down);
                steps += 1;
                assert!(steps < 8);
            }
            assert_eq!(count(&mut app, " Twin "), 3);
            for slot in order {
                key(&mut app, KeyCode::F(slot));
                app.paste(if slot == 9 { "T?I*" } else { "*E.DLL" });
                key(&mut app, KeyCode::Enter);
                assert!(selected(&mut app));
                // The first duplicate stays until the DLL mask, and the
                // ordinal until the name mask.
                let first = slot == order[0];
                assert_eq!(
                    count(&mut app, "alpha.dll"),
                    usize::from(first && slot == 9)
                );
                assert_eq!(count(&mut app, "   17 "), usize::from(first && slot == 10));
            }
            let both = screen(&mut app, 100, 25);
            assert!(
                both.contains("═T?I*═") && both.contains("═*E.DLL═"),
                "{both}"
            );
            assert_eq!(count(&mut app, " Twin "), 2);

            // The stored tables and an abandoned mask change nothing.
            key(&mut app, KeyCode::F(6));
            assert_ne!(screen(&mut app, 100, 25), both);
            key(&mut app, KeyCode::Esc);
            assert_eq!(screen(&mut app, 100, 25), both);
            for slot in order {
                key(&mut app, KeyCode::F(slot));
                app.paste("missing*");
                key(&mut app, KeyCode::Esc);
                assert_eq!(screen(&mut app, 100, 25), both);
            }
            key(&mut app, KeyCode::F(10));
            app.paste("*");
            key(&mut app, KeyCode::Enter);
            assert_eq!(count(&mut app, " Twin "), 3);
            assert_eq!(count(&mut app, "   17 "), 0);
            assert!(selected(&mut app));
            assert_eq!(app.editor.cursor(), origin);
            assert_eq!(app.editor.navigation_order(), history);
            key(&mut app, KeyCode::Char('r'));
            assert_eq!(app.editor.cursor().get(), fixture::LOOKUP as u64);
            assert_unchanged(&mut app, &original);
        }
    }
}

#[test]
fn pe_import_refer_finds_the_first_slot_instruction_and_preserves_a_miss() {
    for bits in [32, 64] {
        let mut original = fixture::with_ordinary_import(bits, false, false);
        for at in [fixture::CODE, fixture::CODE + 16] {
            original[at..at + 2].copy_from_slice(&[0xff, 0x15]);
            let operand = if bits == 64 {
                (fixture::IAT - at - 6) as u32
            } else {
                fixture::BASE as u32 + fixture::rva(fixture::IAT)
            };
            fixture::dword(&mut original, at + 2, operand);
        }
        let mut ui = ui(&original);
        ui.dispatch(Command::SetMode(ViewMode::Code));
        let start = ui.editor.cursor();
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(7));
        // The ordinary import has a checked slot and no referencing instruction.
        key(&mut ui, KeyCode::F(11));
        assert!(ui.editor.is_searching_references());
        for _ in 0..16 {
            if !ui.editor.is_searching_references() {
                break;
            }
            ui.advance_search();
        }
        assert_eq!(ui.editor.cursor(), start);
        let miss = screen(&mut ui, 100, 25);
        assert!(miss.contains("Target not found"), "{miss}");
        key(&mut ui, KeyCode::Esc);

        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(7));
        key(&mut ui, KeyCode::Down);
        assert!(screen(&mut ui, 100, 25).contains("11Refer"));
        key(&mut ui, KeyCode::F(11));
        assert!(ui.editor.is_searching_references());
        for _ in 0..16 {
            if !ui.editor.is_searching_references() {
                break;
            }
            ui.advance_search();
        }
        assert_eq!(ui.editor.cursor().get(), fixture::CODE as u64);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        assert!(ui.dialog.is_none());
        assert_eq!(bytes(&mut ui), original);
    }
}

#[test]
fn pe_import_enter_uses_the_first_reference_for_ordinary_and_delay_slots() {
    for bits in [32, 64] {
        let mut original = fixture::with_ordinary_import(bits, false, false);
        for (at, opcode, slot) in [
            (fixture::CODE, [0x8b, 0x05], fixture::ORDINARY_IAT),
            (fixture::CODE + 8, [0xff, 0x15], fixture::ORDINARY_IAT),
            (fixture::CODE + 16, [0xff, 0x15], fixture::IAT),
        ] {
            original[at..at + 2].copy_from_slice(&opcode);
            let operand = if bits == 64 {
                (slot - at - 6) as u32
            } else {
                fixture::BASE as u32 + fixture::rva(slot)
            };
            fixture::dword(&mut original, at + 2, operand);
        }
        for (rows, expected) in [
            (0, Some(fixture::CODE)),
            (1, Some(fixture::CODE + 16)),
            (2, None),
        ] {
            let mut ui = ui(&original);
            ui.dispatch(Command::SetMode(ViewMode::Code));
            let origin = FileOffset::new((fixture::CODE + 0x20) as u64);
            ui.dispatch(Command::Goto(origin));
            let history = ui.editor.navigation_order();
            key(&mut ui, KeyCode::F(8));
            key(&mut ui, KeyCode::F(7));
            for _ in 0..rows {
                key(&mut ui, KeyCode::Down);
            }
            key(&mut ui, KeyCode::Enter);
            assert!(ui.editor.is_searching_references(), "PE{bits}, row {rows}");
            for _ in 0..16 {
                if !ui.editor.is_searching_references() {
                    break;
                }
                ui.advance_search();
            }
            if let Some(expected) = expected {
                assert_eq!(ui.editor.cursor().get(), expected as u64);
                assert!(ui.dialog.is_none());
            } else {
                assert!(screen(&mut ui, 100, 25).contains("Target not found"));
                key(&mut ui, KeyCode::Esc);
                assert_eq!(ui.editor.cursor(), origin);
                assert_eq!(ui.editor.navigation_order(), history);
            }
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            assert_unchanged(&mut ui, &original);
        }
    }
}

#[test]
fn pe_refany_scans_any_checked_slot_after_a_multi_match_name_filter() {
    for bits in [32, 64] {
        let mut original = fixture::with_ordinary_import(bits, false, false);
        let width = usize::from(bits / 8);
        let code = fixture::CODE;
        // A non-branch access to a valid slot must not hide a later call.
        for (at, opcode, operand, slot) in [
            (code, 0x8b, 0x05, fixture::IAT),
            (code + 8, 0xff, 0x15, fixture::IAT + width),
            (code + 16, 0xff, 0x15, fixture::ORDINARY_IAT),
            (code + 24, 0xff, 0x25, fixture::IAT),
        ] {
            original[at..at + 2].copy_from_slice(&[opcode, operand]);
            let displacement = if bits == 64 {
                (slot - at - 6) as u32
            } else {
                fixture::BASE as u32 + fixture::rva(slot)
            };
            fixture::dword(&mut original, at + 2, displacement);
        }
        let mut ui = ui(&original);
        ui.dispatch(Command::SetMode(ViewMode::Code));
        let origin = FileOffset::new((code + 24) as u64);
        ui.dispatch(Command::Goto(origin));
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(7));

        // RefAny is inactive with the default mask and with one named match.
        for mask in ["*", "n*"] {
            key(&mut ui, KeyCode::F(9));
            ui.paste(mask);
            key(&mut ui, KeyCode::Enter);
            key(&mut ui, KeyCode::F(12));
            assert!(screen(&mut ui, 100, 25).contains("byOrd"));
            assert!(!ui.editor.is_searching_references());
            assert_eq!(ui.editor.cursor(), origin);
        }

        key(&mut ui, KeyCode::F(9));
        ui.paste("*symbol");
        key(&mut ui, KeyCode::Enter);
        let panel = screen(&mut ui, 100, 25);
        assert!(panel.lines().last().unwrap().contains("12RefAny"));
        assert!(!panel.contains("   17 "), "{panel}");
        key(&mut ui, KeyCode::F(12));
        assert!(ui.editor.is_searching_references());
        assert_eq!(ui.editor.cursor(), origin);

        // The first branch uses the ordinal slot, which the visible list hides.
        // Ctrl+Enter resumes the same scan and changes the hit's target slot.
        for (source, slot) in [
            (code + 8, fixture::IAT + width),
            (code + 16, fixture::ORDINARY_IAT),
            (code + 24, fixture::IAT),
        ] {
            for _ in 0..16 {
                if !ui.editor.is_searching_references() {
                    break;
                }
                ui.advance_search();
            }
            assert_eq!(ui.editor.cursor().get(), source as u64);
            let hit = ui.editor.reference_hit().unwrap();
            assert_eq!(
                hit.destination.get(),
                fixture::BASE + u64::from(fixture::rva(slot))
            );
            control(&mut ui, KeyCode::Enter);
        }
        key(&mut ui, KeyCode::Esc);
        assert_eq!(ui.editor.cursor().get(), (code + 24) as u64);
        assert!(!ui.editor.is_searching_references());
        assert_unchanged(&mut ui, &original);
    }
}
