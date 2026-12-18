//! The #920 follow-ups to the HIEW 8.63 function-key sweep of #907 that
//! change when a held-layer command is available and what it does.
use super::*;
use crate::terminal::render::FunctionSlots;

/// The sweep's 32 CRLF lines.
fn lines() -> Vec<u8> {
    (0..32)
        .flat_map(|line| {
            format!("Line {line:02} abcdefghijklmnopqrstuvwxyz 0123456789\r\n").into_bytes()
        })
        .collect()
}

/// The bottom row as slot captions: `_` for a blank slot and a trailing `*`
/// for a caption drawn in the unavailable color.
fn footer(ui: &mut Ui<MemorySource>, width: u16, height: u16) -> String {
    let cells = screen_cells(ui, width, height);
    let y = height - 1;
    let count = if width > 80 { 12 } else { 10 };
    let slots = FunctionSlots::new(width, count);
    let mut captions = vec![(String::new(), true); count];
    let mut seen = vec![0; count];
    for x in 0..width {
        let Some(index) = slots.at(x) else { continue };
        seen[index] += 1;
        // Each slot starts with its number in two cells.
        if seen[index] <= 2 {
            continue;
        }
        let cell = &cells[(x, y)];
        if seen[index] == 3 {
            captions[index].1 = cell.fg == Color::Black;
        }
        captions[index].0.push_str(cell.symbol());
    }
    captions
        .into_iter()
        .map(|(caption, active)| match caption.trim() {
            "" => "_".to_owned(),
            text if active => text.to_owned(),
            text => format!("{text}*"),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The caption of one-based `slot` while `modifiers` are held.
fn held_slot(
    ui: &mut Ui<MemorySource>,
    modifiers: KeyModifiers,
    slot: usize,
    width: u16,
    height: u16,
) -> String {
    ui.update_held_modifiers(modifiers, true);
    let row = footer(ui, width, height);
    ui.update_held_modifiers(KeyModifiers::NONE, false);
    row.split(' ').nth(slot - 1).unwrap().to_owned()
}

/// Open the sweep fixture in `mode`.
fn view(mode: ViewMode) -> Ui<MemorySource> {
    let mut ui = ui(&lines());
    ui.dispatch(Command::SetMode(mode));
    ui
}

fn press(ui: &mut Ui<MemorySource>, modifiers: KeyModifiers, slot: u8) -> UiAction {
    ui.key(KeyEvent::new(KeyCode::F(slot), modifiers))
}

#[test]
fn fk_06_fk_08_file_commands_are_unavailable_without_another_file() {
    for (width, height) in [(80, 25), (100, 35)] {
        for mode in [ViewMode::Text, ViewMode::Hex, ViewMode::Code] {
            let mut ui = view(mode);
            let context = format!("{mode:?} at {width}x{height}");
            assert_eq!(
                held_slot(&mut ui, KeyModifiers::CONTROL, 9, width, height),
                "FilArg*",
                "{context}"
            );
            assert_eq!(
                held_slot(&mut ui, KeyModifiers::ALT, 10, width, height),
                "Leave*",
                "{context}"
            );
            if width > 80 {
                for (slot, label) in [(11, "PrvFil*"), (12, "NxtFil*")] {
                    assert_eq!(
                        held_slot(&mut ui, KeyModifiers::CONTROL, slot, width, height),
                        label,
                        "{context}"
                    );
                }
            }
            for (modifiers, slot) in [
                (KeyModifiers::CONTROL, 9),
                (KeyModifiers::CONTROL, 11),
                (KeyModifiers::CONTROL, 12),
                (KeyModifiers::ALT, 10),
            ] {
                assert_eq!(press(&mut ui, modifiers, slot), UiAction::Continue);
                assert!(ui.dialog.is_none(), "{context}");
            }

            ui.file_choices = file_history::FileChoices {
                other_argument: true,
                other_visit: true,
            };
            assert_eq!(
                held_slot(&mut ui, KeyModifiers::CONTROL, 9, width, height),
                "FilArg"
            );
            assert_eq!(
                held_slot(&mut ui, KeyModifiers::ALT, 10, width, height),
                "Leave"
            );
            for (modifiers, slot, navigation) in [
                (KeyModifiers::CONTROL, 9, FileNavigation::Arguments),
                (KeyModifiers::CONTROL, 11, FileNavigation::PreviousArgument),
                (KeyModifiers::CONTROL, 12, FileNavigation::NextArgument),
                (KeyModifiers::ALT, 10, FileNavigation::Close),
            ] {
                assert_eq!(
                    press(&mut ui, modifiers, slot),
                    UiAction::NavigateFile(navigation),
                    "{context}"
                );
            }
        }
    }
}

#[test]
fn fk_07_savsta_asks_for_a_state_file_name() {
    for (width, height, frame) in [(80, 25, (7, 11)), (100, 35, (17, 16))] {
        let mut ui = view(ViewMode::Hex);
        assert_eq!(
            held_slot(&mut ui, KeyModifiers::CONTROL, 10, width, height),
            "SavSta"
        );
        assert_eq!(
            press(&mut ui, KeyModifiers::CONTROL, 10),
            UiAction::Continue
        );
        let text = screen(&mut ui, width, height);
        let rows = text.lines().collect::<Vec<_>>();
        let (x, y) = frame;
        let top = rows[y].chars().skip(x).take(66).collect::<String>();
        assert!(top.starts_with('╔') && top.ends_with('╗'), "{text}");
        assert!(top.contains(" Save state file name "), "{text}");
        let field = rows[y + 1].chars().skip(x + 2).take(62).collect::<String>();
        assert!(field.starts_with("hiewbie.sav"), "{text}");
        assert!(
            rows.last()
                .unwrap()
                .chars()
                .all(|c| c == ' ' || c.is_ascii_digit()),
            "{text}"
        );
        // The first typed character replaces the proposed name.
        for character in "st2.sav".chars() {
            key(&mut ui, KeyCode::Char(character));
        }
        let path = match ui.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)) {
            UiAction::SaveStateAs(path) => path,
            action => panic!("Enter returned {action:?}"),
        };
        assert!(path.is_absolute() && path.ends_with("st2.sav"), "{path:?}");
        assert!(ui.dialog.is_none());
        // The next Ctrl+F10 proposes the last name; Esc saves nothing.
        press(&mut ui, KeyModifiers::CONTROL, 10);
        let text = screen(&mut ui, width, height);
        let rows = text.lines().collect::<Vec<_>>();
        let field = rows[y + 1].chars().skip(x + 2).take(62).collect::<String>();
        assert!(field.starts_with("st2.sav░"), "{text}");
        assert_eq!(
            ui.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            UiAction::Continue
        );
        assert!(ui.dialog.is_none());
        // A failed save offers the name again with the reason under the field.
        ui.open_state_prompt(Some("Invalid state st2.sav".into()));
        let text = screen(&mut ui, width, height);
        let rows = text.lines().collect::<Vec<_>>();
        assert!(rows[y + 1].contains("st2.sav░"), "{text}");
        assert!(rows[y + 2].contains("Invalid state st2.sav"), "{text}");
        ui.dialog = None;
    }
}

#[test]
fn sav_01_savsta_proposes_the_configured_file_and_lists_the_folder() {
    #[cfg(windows)]
    let (configured, chosen) = (r"C:\work\run.sav", r"C:\work\nop-64.bin");
    #[cfg(not(windows))]
    let (configured, chosen) = ("/work/run.sav", "/work/nop-64.bin");
    for (width, height, (x, y)) in [(80, 25, (7, 11)), (100, 35, (17, 16))] {
        let blank = vec!["_"; if width > 80 { 12 } else { 10 }].join(" ");
        let mut files = blank.split(' ').collect::<Vec<_>>();
        files[8] = "Files";
        let files = files.join(" ");
        let field = |ui: &mut Ui<MemorySource>| {
            let text = screen(ui, width, height);
            let row = text.lines().nth(y + 1).unwrap().to_owned();
            row.chars().skip(x + 2).take(62).collect::<String>()
        };
        // A configured state file is proposed instead of being written at once.
        let mut ui = view(ViewMode::Hex);
        ui.use_state_file(Some(Path::new(configured)));
        assert_eq!(
            press(&mut ui, KeyModifiers::CONTROL, 10),
            UiAction::Continue
        );
        assert!(field(&mut ui).starts_with(&format!("{configured}░")));
        assert_eq!(footer(&mut ui, width, height), blank);
        // HIEW draws F9 Files after the first key, and F1 does nothing else.
        assert_eq!(key(&mut ui, KeyCode::F(1)), UiAction::Continue);
        assert!(matches!(ui.dialog, Some(Dialog::StateFile(_))));
        assert_eq!(footer(&mut ui, width, height), files);
        // F9 lists the folder; the list draws its own footer.
        assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::BrowseStateFile);
        assert_eq!(footer(&mut ui, width, height), blank);
        // Enter in the list puts the full path into the field.
        let Some(Dialog::StateFile(prompt)) = &mut ui.dialog else {
            panic!("the prompt closed for the file list");
        };
        prompt.finish_browsing(Some(Path::new(chosen)));
        assert!(field(&mut ui).starts_with(&format!("{chosen}░")));
        assert_eq!(footer(&mut ui, width, height), files);
        // Esc in the list keeps the name.
        assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::BrowseStateFile);
        let Some(Dialog::StateFile(prompt)) = &mut ui.dialog else {
            panic!("the prompt closed for the file list");
        };
        prompt.finish_browsing(None);
        assert!(field(&mut ui).starts_with(&format!("{chosen}░")));
        match ui.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)) {
            UiAction::SaveStateAs(path) => assert_eq!(path, Path::new(chosen)),
            action => panic!("Enter returned {action:?}"),
        }
        assert!(ui.dialog.is_none());
        // Without a save, the next prompt proposes the configured file again.
        let mut ui = view(ViewMode::Hex);
        ui.use_state_file(Some(Path::new(configured)));
        press(&mut ui, KeyModifiers::CONTROL, 10);
        key(&mut ui, KeyCode::F(9));
        let Some(Dialog::StateFile(prompt)) = &mut ui.dialog else {
            panic!("the prompt closed for the file list");
        };
        prompt.finish_browsing(Some(Path::new(chosen)));
        assert_eq!(key(&mut ui, KeyCode::Esc), UiAction::Continue);
        press(&mut ui, KeyModifiers::CONTROL, 10);
        assert!(field(&mut ui).starts_with(&format!("{configured}░")));
    }
}

#[test]
fn fk_09_getblk_needs_a_marked_block() {
    for (width, height) in [(80, 25), (100, 35)] {
        for mode in [ViewMode::Hex, ViewMode::Code] {
            let mut ui = view(mode);
            assert_eq!(
                held_slot(&mut ui, KeyModifiers::CONTROL, 2, width, height),
                "GetBlk*"
            );
            assert_eq!(press(&mut ui, KeyModifiers::CONTROL, 2), UiAction::Continue);
            assert!(ui.dialog.is_none());

            key(&mut ui, KeyCode::Char('*'));
            key(&mut ui, KeyCode::Right);
            assert_eq!(
                held_slot(&mut ui, KeyModifiers::CONTROL, 2, width, height),
                "GetBlk*",
                "a block being marked is not complete"
            );
            key(&mut ui, KeyCode::Char('*'));
            assert_eq!(
                held_slot(&mut ui, KeyModifiers::CONTROL, 2, width, height),
                "GetBlk"
            );
            press(&mut ui, KeyModifiers::CONTROL, 2);
            assert!(matches!(ui.dialog, Some(Dialog::BlockRead(_))));
        }
    }
}

#[test]
fn blk_01_read_block_fits_its_rows() {
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = view(ViewMode::Hex);
        key(&mut ui, KeyCode::Char('*'));
        key(&mut ui, KeyCode::Right);
        key(&mut ui, KeyCode::Char('*'));
        press(&mut ui, KeyModifiers::CONTROL, 2);
        let text = screen(&mut ui, width, height);
        let rows = text.lines().collect::<Vec<_>>();
        let top = rows
            .iter()
            .position(|row| row.contains(" Read block "))
            .unwrap();
        let x = rows[top].chars().position(|c| c == '╔').unwrap();
        let edge = |y: usize| rows[y].chars().skip(x).take(66).collect::<String>();
        assert!(edge(top).ends_with('╗'), "{text}");
        // Five rows: the destination, three fields and the units or status.
        let body = (top + 1..top + 6).map(edge).collect::<Vec<_>>();
        assert!(
            body.iter()
                .all(|row| row.starts_with('║') && row.ends_with('║')),
            "{text}"
        );
        assert!(
            body[0].contains("At file offset 00000001   Overwrite"),
            "{text}"
        );
        for (row, label) in body[1..4].iter().zip(["File:", "Offset:", "Length:"]) {
            assert!(row.contains(label), "{text}");
        }
        assert!(body[4].contains("Hex offset and length"), "{text}");
        assert!(
            edge(top + 6).starts_with('╚') && edge(top + 6).ends_with('╝'),
            "{text}"
        );
        // The keys are in F1, not in the window.
        assert!(!text.contains("Ins/Ctrl+B"), "{text}");
        assert_eq!(
            footer(&mut ui, width, height).split(' ').next(),
            Some("Help")
        );
        ui.dialog = None;
    }
}

#[test]
fn fk_11_alt_f12_shows_addnam_unavailable() {
    for mode in [ViewMode::Hex, ViewMode::Code] {
        let mut ui = view(mode);
        assert_eq!(
            held_slot(&mut ui, KeyModifiers::ALT, 12, 100, 35),
            "AddNam*"
        );
        assert_eq!(press(&mut ui, KeyModifiers::ALT, 12), UiAction::Continue);
        assert!(ui.dialog.is_none());
    }
    let mut ui = view(ViewMode::Text);
    assert_eq!(held_slot(&mut ui, KeyModifiers::ALT, 12, 100, 35), "_");
}

#[test]
fn fk_12_shift_f12_names_a_decode_row() {
    for (width, height, frame) in [(80, 25, (7, 11, 66)), (100, 35, (7, 16, 86))] {
        let mut ui = view(ViewMode::Code);
        key(&mut ui, KeyCode::Down);
        if width > 80 {
            assert_eq!(
                held_slot(&mut ui, KeyModifiers::SHIFT, 12, width, height),
                "AddNam"
            );
        }
        press(&mut ui, KeyModifiers::SHIFT, 12);
        let screen = screen(&mut ui, width, height);
        let rows = screen.lines().collect::<Vec<_>>();
        let (x, y, frame_width) = frame;
        let top = rows[y]
            .chars()
            .skip(x)
            .take(frame_width)
            .collect::<String>();
        assert!(top.starts_with('╔') && top.ends_with('╗'), "{top}");
        type_text(&mut ui, "nm");
        key(&mut ui, KeyCode::Enter);
        assert!(ui.dialog.is_none());
        let entries = ui.editor.annotations().entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].value.text(), Some("nm"));
        assert_eq!(
            ui.editor
                .annotation_range(entries[0].id)
                .map(|range| range.offset.get()),
            Some(1)
        );
    }
    // Decode Help lists the key with its action.
    let mut ui = view(ViewMode::Code);
    key(&mut ui, KeyCode::F(1));
    let help = screen(&mut ui, 132, 100);
    assert!(
        help.contains("Shift-F12 - AddNam - Enter a name or comment at the current position"),
        "{help}"
    );
}

#[test]
fn fk_17_nextrf_reports_no_target_before_a_reference_search() {
    for (width, height, frame) in [(80, 25, (18, 11)), (100, 35, (28, 16))] {
        let mut ui = view(ViewMode::Code);
        assert_eq!(
            held_slot(&mut ui, KeyModifiers::CONTROL, 6, width, height),
            "NextRf"
        );
        assert_eq!(press(&mut ui, KeyModifiers::CONTROL, 6), UiAction::Continue);
        let screen = screen(&mut ui, width, height);
        let rows = screen.lines().collect::<Vec<_>>();
        let (x, y) = frame;
        let window = rows[y].chars().skip(x).take(44).collect::<String>();
        assert!(window.starts_with('╔') && window.ends_with('╗'), "{window}");
        assert!(rows[y + 1].contains("No target"), "{screen}");
        assert!(
            rows.last()
                .unwrap()
                .chars()
                .all(|c| c == ' ' || c.is_ascii_digit()),
            "{screen}"
        );
        key(&mut ui, KeyCode::Esc);
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor().get(), 0);
    }
}

#[test]
fn fk_18_ordldr_steps_through_its_states_on_any_file() {
    let mut ui = view(ViewMode::Code);
    assert_eq!(held_slot(&mut ui, KeyModifiers::ALT, 5, 80, 25), "OrdLdr");
    let before = screen(&mut ui, 80, 25);
    ui.ne_ordinals.table_for_test();
    assert_eq!(held_slot(&mut ui, KeyModifiers::ALT, 5, 80, 25), "OrdOn");
    press(&mut ui, KeyModifiers::ALT, 5);
    assert_eq!(held_slot(&mut ui, KeyModifiers::ALT, 5, 80, 25), "OrdOff");
    press(&mut ui, KeyModifiers::ALT, 5);
    assert_eq!(held_slot(&mut ui, KeyModifiers::ALT, 5, 80, 25), "OrdOn");
    // Without NE ordinal operands the listing does not change.
    let rows = |frame: &str| {
        frame
            .lines()
            .skip(1)
            .take(23)
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(rows(&screen(&mut ui, 80, 25)), rows(&before));
}

#[test]
fn fk_21_decode_edit_opens_the_bit_editors() {
    let original = lines();
    for (slot, width) in [(4, 1), (5, 2), (6, 4)] {
        let mut ui = view(ViewMode::Code);
        key(&mut ui, KeyCode::F(3));
        for (w, h) in [(80, 25), (100, 35)] {
            let row = footer(&mut ui, w, h);
            assert!(row.contains("Byte Word Dword"), "{row}");
        }
        key(&mut ui, KeyCode::F(slot));
        let Some(Dialog::Integer(panel)) = &ui.dialog else {
            panic!("F{slot} opens the bit editor in Decode edit");
        };
        assert_eq!(panel.target().width.bytes(), width);
        assert_eq!(panel.target().offset.get(), 0);
        key(&mut ui, KeyCode::Esc);
        assert!(ui.editor.is_editing());
        assert_eq!(bytes(&mut ui), original);
    }
    // Setting bit 7 of 4Ch writes CCh, as HIEW does.
    let mut ui = view(ViewMode::Code);
    key(&mut ui, KeyCode::F(3));
    key(&mut ui, KeyCode::F(4));
    type_text(&mut ui, "1");
    key(&mut ui, KeyCode::F(9));
    assert!(ui.editor.is_editing());
    assert_eq!(bytes(&mut ui)[0], 0xcc);
    // The value editors stay in Hex edit.
    assert_eq!(press(&mut ui, KeyModifiers::ALT, 3), UiAction::Continue);
    assert!(ui.dialog.is_none());
}
