use super::*;

#[path = "../../../../tests/fixtures/pe_loader.rs"]
mod fixture;

#[test]
fn pe_import_dialog_follows_the_delay_slot_or_lookup_record() {
    let original = fixture::image(64, false);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    assert!(ui.editor.symbols().is_none());
    key(&mut ui, KeyCode::F(7));
    let output = screen(&mut ui, 100, 25);
    assert!(output.contains("Parsed imports"));
    assert!(output.contains("slot VA 401250 probe.dll!named_symbol"));
    assert!(output.contains("Record FO 420+8"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), fixture::IAT as u64);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), fixture::LOOKUP as u64);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn bound_dependency_can_follow_its_record_with_no_runtime_target() {
    let mut original = fixture::image(32, true);
    let delay_descriptor = 0x98 + 96 + 13 * 8;
    original[delay_descriptor..delay_descriptor + 8].fill(0);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(7));
    key(&mut ui, KeyCode::Down);
    let output = screen(&mut ui, 100, 25);
    assert!(output.contains("forward.dll"));
    assert!(output.contains("bound forwarder from probe.dll"));
    key(&mut ui, KeyCode::Enter);
    assert!(ui.message.contains("no file-backed target"));
    assert_eq!(ui.editor.cursor().get(), 0);
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), (fixture::BOUND + 8) as u64);
    assert_eq!(bytes(&mut ui), original);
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
        let error = ui.editor.dispatch(Command::FollowBranch(1)).unwrap_err();
        assert!(error.to_string().contains("runtime loader state"));
        assert_eq!(ui.editor.cursor(), origin);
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
