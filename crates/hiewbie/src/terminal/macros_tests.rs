//! HIEW 8.63's Ctrl+Minus list of nine macro slots (FK-48). The cells follow
//! the paired captures of #920. The empty-slot and leaving messages are
//! HIEW's (MAC-06 to MAC-08); the others are hiewbie's own.
use std::time::Duration;

use hiewbie_core::{CommandScript, PlaybackOptions, PlaybackStart};

use super::*;

fn text(cells: &ratatui::buffer::Buffer, x: u16, y: u16, width: u16) -> String {
    (x..x + width).map(|x| cells[(x, y)].symbol()).collect()
}

fn script(steps: serde_json::Value) -> CommandScript {
    CommandScript::decode(
        serde_json::json!({"schema_version": 1, "commands": steps})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
}

fn moves(count: usize) -> CommandScript {
    script(serde_json::Value::Array(vec![
        serde_json::json!({"id": "navigate.move", "arguments": {"delta": 1}});
        count
    ]))
}

fn open_list(ui: &mut Ui<MemorySource>) {
    control(ui, KeyCode::Char('-'));
    assert!(matches!(ui.dialog, Some(Dialog::Macro(_))));
}

/// Record one move into slot 0 with Ctrl+. as HIEW does.
fn record_move(ui: &mut Ui<MemorySource>) {
    control(ui, KeyCode::Char('.'));
    assert!(ui.editor.is_recording());
    key(ui, KeyCode::Right);
    control(ui, KeyCode::Char('.'));
    assert!(!ui.editor.is_recording());
}

fn finish(ui: &mut Ui<MemorySource>) {
    for _ in 0..1000 {
        if ui.macro_replay.is_none() {
            return;
        }
        ui.advance_macro_at(Instant::now() + Duration::from_secs(3600));
    }
    panic!("the macro did not finish");
}

/// Where the drawn frame leaves the caret, if the input shows one.
fn caret(ui: &mut Ui<MemorySource>) -> Option<(u16, u16)> {
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let position = terminal.backend_mut().get_cursor_position().unwrap();
    ui.has_input_caret().then_some((position.x, position.y))
}

fn footer(cells: &ratatui::buffer::Buffer, width: u16, height: u16) -> String {
    text(cells, 0, height - 1, width)
}

#[test]
fn macro_list_matches_hiew_cells_at_both_sizes() {
    // The frame is 7,10 59×11 at 80×25 and 12,20 59×11 at 100×35.
    for (width, height, top, left) in [(80, 25, 7, 10), (100, 35, 12, 20)] {
        let mut ui = ui(&[0x41; 0x400]);
        let plain = screen_cells(&mut ui, width, height);
        open_list(&mut ui);
        let cells = screen_cells(&mut ui, width, height);
        assert_eq!(
            text(&cells, left, top, 59),
            format!("╔═ # LS Keys  Delay(ms) Name {}╗", "═".repeat(29))
        );
        assert_eq!(
            text(&cells, left, top + 10, 59),
            format!("╚{}╝", "═".repeat(57))
        );
        // Fresh slots: slot 0 has HIEW's 400 ms and FailSr; the rest are blank.
        assert_eq!(
            text(&cells, left + 2, top + 1, 22),
            " 0 .S    0        400 "
        );
        for slot in 1..9u16 {
            assert_eq!(
                text(&cells, left + 2, top + 1 + slot, 22),
                format!(" {slot} ..    0          0 ")
            );
        }
        for y in top + 1..=top + 9 {
            assert_eq!(text(&cells, left, y, 1), "║");
            assert_eq!(text(&cells, left + 58, y, 1), "║");
            // One cyan cell stays beside each border; the stripe is 55 cells.
            for x in [left + 1, left + 57] {
                assert_eq!(
                    (cells[(x, y)].fg, cells[(x, y)].bg),
                    (Color::Black, Color::Cyan)
                );
            }
            let (fg, bg) = if y == top + 1 {
                (Color::White, Color::Black)
            } else {
                (Color::Blue, Color::Cyan)
            };
            for x in left + 2..left + 57 {
                assert_eq!((cells[(x, y)].fg, cells[(x, y)].bg), (fg, bg), "{x},{y}");
            }
        }
        // A 63×13 surface with [x] in its top row and a dimmed shadow.
        assert_eq!(text(&cells, left + 58, top - 1, 3), "[x]");
        assert_eq!(cells[(left - 2, top - 1)].bg, Color::Cyan);
        for (x, y) in [(left + 61, top), (left + 62, top + 11), (left, top + 12)] {
            assert_eq!(cells[(x, y)].bg, Color::Black, "{x},{y}");
            assert_eq!(cells[(x, y)].symbol(), plain[(x, y)].symbol());
        }
        let row = footer(&cells, width, height);
        for label in [
            "1Help", "2From 0", "4Delay", "5Rename", "8Unload", "9Store", "10Load",
        ] {
            assert!(row.contains(label), "{label} in {row:?}");
        }
        assert_eq!(row.contains("11Up") && row.contains("12Down"), width > 80);
        // The caret stays hidden in the list.
        assert!(!ui.has_input_caret());
    }
}

#[test]
fn macro_list_footer_layers_and_availability_match_hiew() {
    let mut ui = ui(&[0x41; 0x400]);
    open_list(&mut ui);
    let cells = screen_cells(&mut ui, 80, 25);
    let row = footer(&cells, 80, 25);
    let at = |label: &str| row.find(label).unwrap() as u16 + 1;
    let help = cells[(at("Help"), 24)].fg;
    // An empty slot 0 offers Help, Delay, Rename and Load.
    for label in ["Delay", "Rename", "Load"] {
        assert_eq!(cells[(at(label), 24)].fg, help, "{label}");
    }
    for label in ["From 0", "Apply", "Unload", "Store"] {
        assert_ne!(cells[(at(label), 24)].fg, help, "{label}");
    }
    // Ctrl and Shift clear the footer; Alt shows Loop and FailSr.
    for (held, labels) in [
        (KeyModifiers::CONTROL, &[][..]),
        (KeyModifiers::SHIFT, &[][..]),
        (KeyModifiers::ALT, &["1Loop", "2FailSr"][..]),
    ] {
        ui.update_held_modifiers(held, true);
        let row = footer(&screen_cells(&mut ui, 80, 25), 80, 25);
        ui.update_held_modifiers(KeyModifiers::NONE, false);
        let words: Vec<_> = row
            .split_whitespace()
            .filter(|word| word.chars().any(char::is_alphabetic))
            .collect();
        let expected: Vec<_> = labels
            .iter()
            .flat_map(|label| label.split_whitespace())
            .collect();
        assert_eq!(words, expected, "{held:?}");
    }
    // A recording in slot 0 offers From 0 on slot 1; F12 needs a recording
    // in slot 1 or 2, and slot 1 never trades with slot 0.
    key(&mut ui, KeyCode::Esc);
    record_move(&mut ui);
    open_list(&mut ui);
    key(&mut ui, KeyCode::Down);
    let available = |ui: &mut Ui<MemorySource>| {
        let cells = screen_cells(ui, 100, 35);
        let row = footer(&cells, 100, 35);
        let help = cells[(row.find("Help").unwrap() as u16, 34)].fg;
        ["From 0", "Delay", "Unload", "Store", "Up", "Down"]
            .map(|label| cells[(row.find(label).unwrap() as u16, 34)].fg == help)
    };
    assert_eq!(
        available(&mut ui),
        [true, false, false, false, false, false]
    );
    key(&mut ui, KeyCode::F(2));
    assert_eq!(available(&mut ui), [true, true, true, true, false, true]);
}

/// Whether each slot of the bottom row is drawn in the available color.
fn active_slots(
    ui: &mut Ui<MemorySource>,
    held: KeyModifiers,
    width: u16,
    height: u16,
) -> Vec<bool> {
    let count = if width > 80 { 12 } else { 10 };
    let slots = crate::terminal::render::FunctionSlots::new(width, count);
    ui.update_held_modifiers(held, true);
    let cells = screen_cells(ui, width, height);
    ui.update_held_modifiers(KeyModifiers::NONE, false);
    (0..count)
        .map(|index| {
            let x = (0..width)
                .filter(|x| slots.at(*x) == Some(index))
                .nth(2)
                .unwrap();
            cells[(x, height - 1)].fg == Color::Black
        })
        .collect()
}

/// #920: on an empty slot 0 HIEW 8.63 offers Loop and FailSr on the Alt layer,
/// also while Alt+Shift is held. It also draws the blank F3 slot available, where
/// hiewbie has Apply for a slot with a recording (MAC-12).
/// Alt+F1 and Alt+F2 switch the flags and leaving does not ask, because the
/// slot has nothing to store. An empty slot 1 offers none of them.
#[test]
fn an_empty_slot_0_offers_loop_and_failsr_like_hiew() {
    let ui_with = ui;
    let alt = KeyModifiers::ALT;
    let alt_shift = KeyModifiers::ALT | KeyModifiers::SHIFT;
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = ui(&[0x41; 0x400]);
        open_list(&mut ui);
        let plain = active_slots(&mut ui, KeyModifiers::NONE, width, height);
        assert_eq!(
            plain[..10],
            [
                true, false, false, true, true, false, false, false, false, true
            ]
        );
        for held in [alt, alt_shift] {
            let layer = active_slots(&mut ui, held, width, height);
            assert_eq!(layer[..3], [true, true, false], "{held:?}");
            assert!(layer[2..].iter().all(|active| !active), "{held:?}");
        }
        let row = |ui: &mut Ui<MemorySource>| {
            let cells = screen_cells(ui, width, height);
            text(&cells, 0, if width > 80 { 13 } else { 8 }, width)
        };
        assert!(
            row(&mut ui).contains("  0 .S    0        400"),
            "{}",
            row(&mut ui)
        );
        ui.key(KeyEvent::new(KeyCode::F(1), alt));
        assert!(
            row(&mut ui).contains("  0 LS    0        400"),
            "{}",
            row(&mut ui)
        );
        ui.update_held_modifiers(alt_shift, true);
        ui.key(KeyEvent::new(KeyCode::F(2), alt_shift));
        ui.update_held_modifiers(KeyModifiers::NONE, false);
        assert!(
            row(&mut ui).contains("  0 L.    0        400"),
            "{}",
            row(&mut ui)
        );
        key(&mut ui, KeyCode::Esc);
        assert!(ui.dialog.is_none());

        let mut ui = ui_with(&[0x41; 0x400]);
        open_list(&mut ui);
        key(&mut ui, KeyCode::Down);
        assert_eq!(
            active_slots(&mut ui, KeyModifiers::NONE, width, height)[..10],
            [
                true, false, false, false, true, false, false, false, false, true
            ]
        );
        assert!(
            active_slots(&mut ui, alt, width, height)
                .iter()
                .all(|active| !active)
        );
        ui.key(KeyEvent::new(KeyCode::F(1), alt));
        assert!(!ui.macros.get(1).options.repeat);
    }
}

/// #920: F1 in the macro list opens Help in HIEW 8.63's 68x13 frame at 6,6
/// on 80x25 and 88x13 at 11,6 on 100x35. The further rows scroll.
#[test]
fn macro_list_help_uses_hiews_frame() {
    for (width, height, top) in [(80u16, 25u16, 6u16), (100, 35, 11)] {
        let mut ui = ui(&[0x41; 0x400]);
        open_list(&mut ui);
        key(&mut ui, KeyCode::F(1));
        let cells = screen_cells(&mut ui, width, height);
        let frame_width = width - 12;
        let top_row = text(&cells, 6, top, frame_width);
        assert!(
            top_row.starts_with('╔') && top_row.ends_with('╗'),
            "{top_row}"
        );
        assert!(top_row.contains("[Macro list]"), "{top_row}");
        let bottom = text(&cells, 6, top + 12, frame_width);
        assert!(bottom.starts_with('╚') && bottom.ends_with('╝'), "{bottom}");
        assert!(!text(&cells, 6, top - 1, frame_width).contains('═'));
        // Down past the last row in the frame scrolls the list.
        let first = text(&cells, 6, top + 1, frame_width);
        for _ in 0..11 {
            key(&mut ui, KeyCode::Down);
        }
        let cells = screen_cells(&mut ui, width, height);
        assert_ne!(text(&cells, 6, top + 1, frame_width), first);
    }
}

#[test]
fn macro_prompts_match_hiew_cells() {
    let mut ui = ui(&[0x41; 0x400]);
    open_list(&mut ui);
    key(&mut ui, KeyCode::F(4));
    let cells = screen_cells(&mut ui, 80, 25);
    // Delay: 38×5 at 21,10, frame 11,23 34×3, an 11-cell field at column 31.
    assert_eq!(text(&cells, 56, 10, 3), "[x]");
    assert_eq!(text(&cells, 23, 11, 34), format!("╔{}╗", "═".repeat(32)));
    assert_eq!(
        text(&cells, 23, 12, 34),
        "║ Delay 400░░░░░░░░ milliseconds ║"
    );
    for x in 31..42 {
        assert_eq!(
            (cells[(x, 12)].fg, cells[(x, 12)].bg),
            (Color::White, Color::Cyan)
        );
    }
    assert_eq!(cells[(30, 12)].bg, Color::Gray);
    assert_eq!(caret(&mut ui), Some((34, 12)));
    assert!(footer(&cells, 80, 25).chars().all(|ch| !ch.is_alphabetic()));
    // The first digit replaces the delay.
    type_text(&mut ui, "100");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.macros.get(0).options.delay_ms, 100);

    key(&mut ui, KeyCode::F(5));
    let cells = screen_cells(&mut ui, 80, 25);
    // Rename: 40×5 at 20,10, frame 11,22 36×3 with a 32-cell field.
    assert_eq!(text(&cells, 57, 10, 3), "[x]");
    assert_eq!(
        text(&cells, 22, 11, 36),
        format!("╔{} Macro name {}╗", "═".repeat(11), "═".repeat(11))
    );
    assert_eq!(text(&cells, 22, 12, 36), format!("║ {} ║", "░".repeat(32)));
    assert_eq!(caret(&mut ui), Some((24, 12)));
    key(&mut ui, KeyCode::Esc);

    for (slot, title, left) in [
        (KeyCode::F(10), " Load macro from file: ", 20),
        (KeyCode::F(9), " Store macro to file: ", 21),
    ] {
        if slot == KeyCode::F(9) {
            key(&mut ui, KeyCode::Esc);
            record_move(&mut ui);
            open_list(&mut ui);
        }
        key(&mut ui, slot);
        let cells = screen_cells(&mut ui, 80, 25);
        // Store and Load: 70×5 at 5,10, frame 11,7 66×3 with a 62-cell field.
        assert_eq!(text(&cells, 72, 10, 3), "[x]");
        let right = 64 - left - title.chars().count();
        assert_eq!(
            text(&cells, 7, 11, 66),
            format!("╔{}{title}{}╗", "═".repeat(left), "═".repeat(right))
        );
        assert_eq!(text(&cells, 7, 12, 66), format!("║ {} ║", "░".repeat(62)));
        assert_eq!(caret(&mut ui), Some((9, 12)));
        // The bottom border names the current folder.
        let folder = std::env::current_dir().unwrap().display().to_string();
        let bottom = text(&cells, 8, 13, 64);
        assert!(bottom.contains(&folder[folder.len().saturating_sub(40)..]));
        let words: Vec<_> = footer(&cells, 80, 25)
            .split_whitespace()
            .filter(|word| word.chars().any(char::is_alphabetic))
            .map(str::to_owned)
            .collect();
        assert_eq!(words, ["9Files"]);
        key(&mut ui, KeyCode::Esc);
    }
}

#[test]
fn macro_questions_and_errors_use_hiews_red_windows() {
    let mut ui = ui(&[0x41; 0x400]);
    record_move(&mut ui);
    open_list(&mut ui);
    key(&mut ui, KeyCode::F(8));
    let cells = screen_cells(&mut ui, 80, 25);
    // 48×5 at 16,10 with the answer keys in the bottom border.
    assert_eq!(text(&cells, 61, 10, 3), "[x]");
    assert_eq!(
        text(&cells, 18, 13, 44),
        format!("╚{} (Y)es or (N)o ? {}╝", "═".repeat(12), "═".repeat(13))
    );
    assert!(text(&cells, 19, 12, 42).contains("Store the changes to macro 0?"));
    for x in 16..64 {
        assert_eq!(
            (cells[(x, 12)].fg, cells[(x, 12)].bg),
            (Color::LightYellow, Color::Red)
        );
    }
    key(&mut ui, KeyCode::Esc);
    assert!(ui.macros.get(0).is_loaded());

    // Enter on an empty slot closes the list behind HIEW's error window,
    // with HIEW's text (MAC-07).
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(
        text(&cells, 18, 12, 44),
        format!("║{}Macro 1: not loaded{}║", " ".repeat(11), " ".repeat(12))
    );
    assert_eq!(cells[(16, 10)].bg, Color::Red);
    assert_ne!(text(&cells, 10, 7, 1), "╔");
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    assert!(ui.macro_replay.is_none());

    // A Load error shows the same window; any key returns to the draft.
    open_list(&mut ui);
    key(&mut ui, KeyCode::F(10));
    type_text(&mut ui, "missing-macro.json");
    key(&mut ui, KeyCode::Enter);
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(cells[(16, 12)].bg, Color::Red);
    assert!(!ui.has_input_caret());
    key(&mut ui, KeyCode::Esc);
    let cells = screen_cells(&mut ui, 80, 25);
    assert!(text(&cells, 9, 12, 62).starts_with("missing-macro.json░"));
    assert!(ui.has_input_caret());
}

#[test]
fn macro_slots_keep_hiew_columns_through_list_commands() {
    let mut ui = ui(&[0x41; 0x400]);
    record_move(&mut ui);
    open_list(&mut ui);
    let row = |ui: &mut Ui<MemorySource>, slot: u16| {
        text(&screen_cells(ui, 80, 25), 12, 8 + slot, 55)
            .trim_end()
            .to_owned()
    };
    assert_eq!(row(&mut ui, 0), "*0 .S    1        400");
    // From 0 copies the recording and its columns, not the name.
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "first");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::F(2));
    assert_eq!(row(&mut ui, 1), "*1 .S    1        400");
    assert_eq!(row(&mut ui, 0), "*0 .S    1        400 first");
    // Alt+F1 and Alt+F2 switch Loop and FailSr.
    alt(&mut ui, KeyCode::F(1));
    alt(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::F(4));
    type_text(&mut ui, "25");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(row(&mut ui, 1), "*1 L.    1         25");
    // F12 and F11 move the whole slot and the selection follows.
    key(&mut ui, KeyCode::F(12));
    assert_eq!(row(&mut ui, 1), " 1 ..    0          0");
    assert_eq!(row(&mut ui, 2), "*2 L.    1         25");
    key(&mut ui, KeyCode::F(11));
    assert_eq!(row(&mut ui, 1), "*1 L.    1         25");
    key(&mut ui, KeyCode::F(11));
    assert_eq!(
        row(&mut ui, 0),
        "*0 .S    1        400 first",
        "slot 0 stays"
    );
    // Navigation: End and Page Down select slot 8, Home and Page Up slot 0.
    for (code, slot) in [
        (KeyCode::End, 8),
        (KeyCode::Home, 0),
        (KeyCode::PageDown, 8),
        (KeyCode::PageUp, 0),
    ] {
        key(&mut ui, code);
        let cells = screen_cells(&mut ui, 80, 25);
        assert_eq!(cells[(12, 8 + slot)].bg, Color::Black, "{code:?}");
    }
    // F8 on a changed slot asks first; N unloads to the defaults.
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::F(8));
    type_text(&mut ui, "n");
    assert_eq!(row(&mut ui, 1), " 1 ..    0          0");
    key(&mut ui, KeyCode::Home);
    key(&mut ui, KeyCode::F(8));
    type_text(&mut ui, "n");
    assert_eq!(row(&mut ui, 0), " 0 .S    0        400");
}

#[test]
fn macro_store_and_load_round_trip_the_slot_columns() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("slot.json");
    let mut ui = ui(&[0x41; 0x400]);
    record_move(&mut ui);
    open_list(&mut ui);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "Fixture move");
    key(&mut ui, KeyCode::Enter);
    alt(&mut ui, KeyCode::F(1));
    key(&mut ui, KeyCode::F(4));
    type_text(&mut ui, "7");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(9));
    type_text(&mut ui, path.to_str().unwrap());
    key(&mut ui, KeyCode::Enter);
    // Store clears the change mark and names the slot after the file.
    let slot = ui.macros.get(0);
    assert!(!slot.changed);
    assert_eq!(slot.name, "slot.json");
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["name"], "Fixture move");
    assert_eq!(
        saved["playback"],
        serde_json::json!({"delay_ms": 7, "repeat": true, "stop_on_search_miss": true})
    );
    // Store never replaces a file.
    key(&mut ui, KeyCode::F(9));
    type_text(&mut ui, path.to_str().unwrap());
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(&ui.dialog, Some(Dialog::Macro(_))));
    assert!(!ui.has_input_caret(), "the error window is open");
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);

    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::F(10));
    type_text(&mut ui, path.to_str().unwrap());
    key(&mut ui, KeyCode::Enter);
    let loaded = ui.macros.get(8);
    assert_eq!(loaded.name, "slot.json");
    assert!(!loaded.changed);
    assert_eq!(
        loaded.options,
        PlaybackOptions {
            delay_ms: 7,
            repeat: true,
            stop_on_search_miss: true,
        }
    );
    assert_eq!(loaded.script.as_ref().unwrap().name(), Some("Fixture move"));

    // A file saved before the list loads and plays once without a delay.
    let legacy = directory.path().join("legacy.json");
    std::fs::write(
        &legacy,
        br#"{"schema_version":1,"name":"Old","commands":[{"id":"navigate.move","arguments":{"delta":2}}]}"#,
    )
    .unwrap();
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::F(10));
    type_text(&mut ui, legacy.to_str().unwrap());
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.macros.get(7).options, PlaybackOptions::default());
    let before = ui.editor.cursor();
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    finish(&mut ui);
    assert_eq!(ui.editor.cursor().get(), before.get() + 2);
}

#[test]
fn macro_slots_play_with_their_delay_and_ctrl_digits() {
    let mut ui = ui(&[0x41; 0x400]);
    ui.macros.load(3, moves(2), "two.json".into());
    ui.macros.set_delay(3, 400);
    let start = Instant::now();
    // Ctrl+3 plays slot 3 from the editor; Ctrl+4 reports the empty slot,
    // and the next key only closes the report (MAC-06).
    control(&mut ui, KeyCode::Char('4'));
    assert!(ui.macro_replay.is_none());
    assert!(matches!(ui.dialog, Some(Dialog::MacroNotLoaded(4))));
    control(&mut ui, KeyCode::Char('3'));
    assert!(ui.dialog.is_none());
    assert!(ui.macro_replay.is_none());
    control(&mut ui, KeyCode::Char('3'));
    assert!(ui.macro_replay.is_some());
    ui.advance_macro_at(start);
    assert_eq!(ui.editor.cursor().get(), 1);
    assert_eq!(
        ui.macro_wait(start + Duration::from_millis(100)),
        Some(Duration::from_millis(300))
    );
    ui.advance_macro_at(start + Duration::from_millis(399));
    assert_eq!(
        ui.editor.cursor().get(),
        1,
        "the delay holds the next command"
    );
    ui.advance_macro_at(start + Duration::from_millis(400));
    assert_eq!(ui.editor.cursor().get(), 2);
    finish(&mut ui);
    assert!(ui.message.contains("Replayed 2 commands"));
}

#[test]
fn ctrl_7_plays_slot_7_only_where_the_terminal_tells_it_from_ctrl_slash() {
    // Legacy VT sends Ctrl+/ and Ctrl+7 as 0x1f, which stays the Help alias.
    let mut legacy = ui(&[0x41; 0x400]);
    legacy.macros.load(7, moves(1), "seven.json".into());
    control(&mut legacy, KeyCode::Char('7'));
    assert!(legacy.active_help().is_some());
    assert!(legacy.macro_replay.is_none());
    assert_eq!(legacy.editor.cursor().get(), 0);

    // The Windows console and the kitty keyboard protocol report the keys
    // apart, so Ctrl+7 plays slot 7 there as in HIEW 8.63 and Ctrl+/ is Help.
    let mut distinct = ui(&[0x41; 0x400]);
    distinct.control_digits_differ = true;
    distinct.macros.load(7, moves(1), "seven.json".into());
    control(&mut distinct, KeyCode::Char('7'));
    assert!(distinct.active_help().is_none());
    assert!(distinct.macro_replay.is_some());
    finish(&mut distinct);
    assert_eq!(distinct.editor.cursor().get(), 1);
    control(&mut distinct, KeyCode::Char('/'));
    assert!(distinct.active_help().is_some());

    // An empty slot 7 reports itself as HIEW does (MAC-06).
    let mut empty = ui(&[0x41; 0x400]);
    empty.control_digits_differ = true;
    control(&mut empty, KeyCode::Char('7'));
    assert!(empty.active_help().is_none());
    assert!(matches!(empty.dialog, Some(Dialog::MacroNotLoaded(7))));
}

#[test]
fn macro_list_keeps_hiewbies_steps_names_and_command_counts() {
    let mut ui = ui(&[0x41; 0x400]);
    let row = |ui: &mut Ui<MemorySource>, slot: u16| {
        text(&screen_cells(ui, 80, 25), 12, 8 + slot, 55)
            .trim_end()
            .to_owned()
    };
    // MAC-04: F5, 2, Enter is three keys in HIEW and one accepted Goto here.
    control(&mut ui, KeyCode::Char('.'));
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "2");
    key(&mut ui, KeyCode::Enter);
    control(&mut ui, KeyCode::Char('.'));
    open_list(&mut ui);
    assert_eq!(row(&mut ui, 0), "*0 .S    1        400");

    // MAC-01: I shows the commands of the slot; HIEW ignores the key.
    key(&mut ui, KeyCode::Char('i'));
    let steps = screen(&mut ui, 80, 25);
    assert!(steps.contains(" Macro 0 commands "));
    assert!(steps.contains("navigate.file-target"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(row(&mut ui, 0), "*0 .S    1        400");

    // MAC-02: a name given to an empty slot shows on that slot only. HIEW
    // shows it on every empty slot.
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::F(5));
    type_text(&mut ui, "xy");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Down);
    assert_eq!(row(&mut ui, 1), "*1 ..    0          0 xy");
    for slot in 2..9 {
        assert_eq!(row(&mut ui, slot), format!(" {slot} ..    0          0"));
    }
}

#[test]
fn macro_loop_repeats_until_escape() {
    let mut ui = ui(&[0x41; 0x400]);
    ui.macros.load(0, moves(1), String::new());
    ui.macros.toggle(0, true);
    open_list(&mut ui);
    key(&mut ui, KeyCode::Enter);
    for _ in 0..10 {
        ui.advance_macro_at(Instant::now());
    }
    assert!(ui.macro_replay.is_some());
    assert!(ui.editor.cursor().get() >= 4);
    key(&mut ui, KeyCode::Esc);
    assert!(ui.macro_replay.is_none());
    assert!(ui.message.contains("Macro canceled"));
}

#[test]
fn macro_fail_on_search_stops_only_when_switched_on() {
    // Decode reference scans are the searches a recording can hold.
    let steps = serde_json::json!([
        {"id": "analysis.find-references"},
        {"id": "navigate.move", "arguments": {"delta": 3}}
    ]);
    for stop in [true, false] {
        let mut ui = ui(&[0x90; 0x400]);
        ui.dispatch(Command::SetMode(ViewMode::Code));
        ui.macros.load(0, script(steps.clone()), String::new());
        if stop {
            ui.macros.toggle(0, false);
        }
        control(&mut ui, KeyCode::Char('0'));
        finish(&mut ui);
        let moved = ui.editor.cursor().get() == 3;
        assert_eq!(moved, !stop, "stop on miss: {stop}");
        if stop {
            assert!(
                ui.message.contains("a search found nothing"),
                "{}",
                ui.message
            );
        } else {
            assert!(ui.message.contains("Replayed 2 commands"), "{}", ui.message);
        }
    }
}

#[test]
fn recording_over_a_changed_slot_zero_asks_first() {
    let mut ui = ui(&[0x41; 0x400]);
    record_move(&mut ui);
    control(&mut ui, KeyCode::Char('.'));
    assert!(!ui.editor.is_recording());
    assert!(screen(&mut ui, 80, 25).contains("(Y)es or (N)o"));
    type_text(&mut ui, "n");
    assert!(ui.dialog.is_none());
    assert!(!ui.editor.is_recording());
    control(&mut ui, KeyCode::Char('.'));
    type_text(&mut ui, "y");
    assert!(ui.editor.is_recording());
    // Ctrl+. in the list stops the recording and keeps the list open.
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Right);
    open_list(&mut ui);
    control(&mut ui, KeyCode::Char('.'));
    assert!(!ui.editor.is_recording());
    assert!(matches!(ui.dialog, Some(Dialog::Macro(_))));
    assert_eq!(ui.macros.get(0).commands(), 2);
}

#[test]
fn leaving_asks_to_store_each_changed_slot() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("kept.json");
    let mut ui = ui(&[0x41; 0x400]);
    record_move(&mut ui);
    ui.macros.copy_first(2);
    assert_eq!(key(&mut ui, KeyCode::F(10)), UiAction::Continue);
    // HIEW 8.63 quotes the slot name (MAC-08).
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(
        text(&cells, 18, 12, 44),
        format!(
            "║{}Save macro #0 \"\" changes{}║",
            " ".repeat(9),
            " ".repeat(9)
        )
    );
    assert_eq!(
        text(&cells, 18, 13, 44),
        format!("╚{} (Y)es or (N)o ? {}╝", "═".repeat(12), "═".repeat(13))
    );
    // Esc keeps the session open.
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    key(&mut ui, KeyCode::F(10));
    type_text(&mut ui, "y");
    type_text(&mut ui, path.to_str().unwrap());
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    assert!(path.exists());
    assert!(screen(&mut ui, 80, 25).contains("Save macro #2 \"\" changes"));
    assert_eq!(
        ui.key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE)),
        UiAction::ExitKeepTimestamp
    );
}

#[test]
fn macro_playback_stops_at_the_interactive_error_and_cancel_boundary() {
    let steps = serde_json::json!([
        {"id": "edit.begin"},
        {"id": "edit.write-byte", "arguments": {"byte": 254}},
        {"id": "edit.delete-bytes", "arguments": {"length": 99}},
        {"id": "edit.write-byte", "arguments": {"byte": 255}}
    ]);
    for cancel in [true, false] {
        let mut ui = ui(b"ABCD");
        ui.macros.load(0, script(steps.clone()), String::new());
        key(&mut ui, KeyCode::F(1));
        key(&mut ui, KeyCode::Char('-'));
        key(&mut ui, KeyCode::Enter);
        assert!(ui.macro_replay.is_some());
        ui.advance_macro();
        ui.advance_macro();
        if cancel {
            key(&mut ui, KeyCode::Esc);
            assert!(ui.message.contains("Macro canceled"));
        } else {
            ui.advance_macro();
            assert!(ui.message.contains("command 3 (edit.delete-bytes)"));
        }
        assert!(ui.macro_replay.is_none());
        assert!(ui.editor.is_editing());
        assert_eq!(bytes(&mut ui), b"\xfeBCD");
        assert_eq!(ui.editor.document().source().as_slice(), b"ABCD");
        control(&mut ui, KeyCode::Char('z'));
        assert_eq!(bytes(&mut ui), b"ABCD");
    }
}

#[test]
fn macro_list_help_runs_the_same_commands_as_its_footer() {
    use dialog_inventory::{help_binding_index, select_help_binding};

    fn choose(app: &mut Ui<MemorySource>, input: KeyEvent, available: bool) {
        let help = app.active_help().expect("macro Help is open");
        let index = help_binding_index(help, input);
        let (_, binding) = help.binding_rows().find(|(row, _)| *row == index).unwrap();
        assert_eq!(binding.available, available, "{input:?}");
        select_help_binding(index, |code| {
            key(app, code);
        });
    }

    let mut via_help = ui(b"ABCD");
    let mut direct = ui(b"ABCD");
    for app in [&mut via_help, &mut direct] {
        record_move(app);
        open_list(app);
        key(app, KeyCode::Down);
    }
    control(&mut via_help, KeyCode::Char('g'));
    choose(
        &mut via_help,
        KeyEvent::new(KeyCode::F(8), KeyModifiers::NONE),
        false,
    );
    assert!(via_help.active_help().is_some());
    choose(
        &mut via_help,
        KeyEvent::new(KeyCode::F(2), KeyModifiers::NONE),
        true,
    );
    key(&mut direct, KeyCode::F(2));
    assert_eq!(screen(&mut via_help, 80, 25), screen(&mut direct, 80, 25));
    key(&mut via_help, KeyCode::F(1));
    choose(
        &mut via_help,
        KeyEvent::new(KeyCode::F(1), KeyModifiers::ALT),
        true,
    );
    alt(&mut direct, KeyCode::F(1));
    assert_eq!(screen(&mut via_help, 80, 25), screen(&mut direct, 80, 25));
    assert!(via_help.macros.get(1).options.repeat);

    // I shows the commands of the slot; their Help keeps the step keys.
    for app in [&mut via_help, &mut direct] {
        key(app, KeyCode::Char('i'));
    }
    assert!(screen(&mut direct, 80, 25).contains("navigate.move"));
    key(&mut via_help, KeyCode::F(1));
    assert!(screen(&mut via_help, 80, 25).contains("[Macro steps]"));
    key(&mut via_help, KeyCode::Esc);
    assert_eq!(screen(&mut via_help, 80, 25), screen(&mut direct, 80, 25));
    key(&mut direct, KeyCode::Esc);
    assert!(screen(&mut direct, 80, 25).contains("Delay(ms)"));
}

#[test]
fn ctrl_digit_on_an_empty_slot_shows_hiews_not_loaded_window() {
    // MAC-06: registered HIEW 8.63 at 80×25 reports an empty slot in a 44×3
    // frame at 11,18 with a blank footer. The next key only closes it.
    let mut ui = ui(&[0x41; 0x400]);
    control(&mut ui, KeyCode::Char('1'));
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(text(&cells, 18, 11, 44), format!("╔{}╗", "═".repeat(42)));
    assert_eq!(
        text(&cells, 18, 12, 44),
        format!("║{}Macro 1: not loaded{}║", " ".repeat(11), " ".repeat(12))
    );
    assert_eq!(text(&cells, 18, 13, 44), format!("╚{}╝", "═".repeat(42)));
    assert_eq!(cells[(16, 10)].bg, Color::Red);
    assert!(
        footer(&cells, 80, 25)
            .chars()
            .all(|ch| ch.is_ascii_digit() || ch == ' ')
    );
    key(&mut ui, KeyCode::Down);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), 0);
    // There is no slot 9; Ctrl+9 does nothing in HIEW either.
    control(&mut ui, KeyCode::Char('9'));
    assert!(ui.dialog.is_none());
    assert!(ui.macro_replay.is_none());
}

#[test]
fn a_slot_plays_at_the_cursor_in_the_current_mode_like_hiew() {
    // MAC-05: registered HIEW 8.63 replays a Right recorded at offset 0 from
    // 21h and moves to 22h. Hiewbie went back to the recorded start first.
    let mut ui = ui(&[0x41; 0x400]);
    record_move(&mut ui);
    // Slot 0 starts with HIEW's 400 ms delay, which `finish` does not wait.
    ui.macros.set_delay(0, 0);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    assert_eq!(ui.editor.cursor().get(), 0x21);
    open_list(&mut ui);
    key(&mut ui, KeyCode::Enter);
    finish(&mut ui);
    assert_eq!(ui.editor.cursor().get(), 0x22);
    control(&mut ui, KeyCode::Char('0'));
    finish(&mut ui);
    assert_eq!(ui.editor.cursor().get(), 0x23);
    // The current mode stays; the recording is not switched back to Hex.
    ui.dispatch(Command::SetMode(ViewMode::Text));
    let before = ui.editor.cursor().get();
    control(&mut ui, KeyCode::Char('0'));
    finish(&mut ui);
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    assert_eq!(ui.editor.cursor().get(), before + 1);
    // The slot keeps its recorded start for a replay from the command line.
    let script = ui.macros.get(0).script.clone().unwrap();
    assert!(script.initial.is_some());
    assert_eq!(script.prepare().unwrap().len(), 1);
}

#[test]
fn a_startup_macro_starts_where_it_was_recorded_unless_told_otherwise() {
    // MAC-05: `--macro` keeps the recorded mode and offset; `--replay-mode`
    // and `--replay-offset` replace them.
    let mut ui = ui(&[0x41; 0x400]);
    record_move(&mut ui);
    let script = ui.macros.get(0).script.clone().unwrap();
    key(&mut ui, KeyCode::Down);
    ui.start_macro_replay(Some(script.clone()), PlaybackStart::default())
        .unwrap();
    finish(&mut ui);
    assert_eq!(ui.editor.cursor().get(), 1);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    ui.start_macro_replay(
        Some(script.clone()),
        PlaybackStart::Recorded {
            mode: None,
            offset: Some(FileOffset::new(0x40)),
        },
    )
    .unwrap();
    finish(&mut ui);
    assert_eq!(ui.editor.cursor().get(), 0x41);
    assert_eq!(ui.editor.mode(), ViewMode::Hex);
    ui.start_macro_replay(
        Some(script.clone()),
        PlaybackStart::Recorded {
            mode: Some(ViewMode::Text),
            offset: None,
        },
    )
    .unwrap();
    finish(&mut ui);
    assert_eq!(ui.editor.mode(), ViewMode::Text);
    // An offset past the end fails before anything runs.
    let error = ui
        .start_macro_replay(
            Some(script),
            PlaybackStart::Recorded {
                mode: None,
                offset: Some(FileOffset::new(0x400)),
            },
        )
        .unwrap_err();
    assert!(error.contains("outside the file"), "{error}");
    assert!(ui.macro_replay.is_none());
}

/// Text rows of several lengths.
fn rows_of_text() -> Vec<u8> {
    (0..400)
        .flat_map(|row| format!("{:>width$}\r\n", row, width = 3 + row * 7 % 23).into_bytes())
        .collect()
}

/// Functions of `push ebp`, `mov ebp,esp`, `mov eax`, `pop ebp` and `retn`.
fn rows_of_code() -> Vec<u8> {
    b"\x55\x8b\xec\xb8\x01\x02\x03\x04\x5d\xc3".repeat(400)
}

/// A view of `source` at `cursor`, drawn like after a Goto of the user.
fn opened_at(source: &[u8], mode: ViewMode, cursor: u64) -> Ui<MemorySource> {
    let mut ui = ui(source);
    ui.dispatch(Command::SetMode(mode));
    if mode == ViewMode::Code {
        ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)));
    }
    screen(&mut ui, 80, 25);
    go(&mut ui, cursor);
    ui
}

fn go(ui: &mut Ui<MemorySource>, cursor: u64) {
    ui.dispatch(Command::Goto(FileOffset::new(cursor)));
    screen(ui, 80, 25);
}

fn press(ui: &mut Ui<MemorySource>, codes: &[KeyCode]) {
    for &code in codes {
        key(ui, code);
        screen(ui, 80, 25);
    }
}

/// Play a recording from its own start on a file with these bytes, without a
/// window. The result is the document, the view and the cursor.
fn headless(script: &CommandScript, source: &[u8]) -> (Vec<u8>, ViewMode, u64) {
    let directory = tempfile::tempdir().unwrap();
    let (macro_path, input) = (
        directory.path().join("m.json"),
        directory.path().join("input.bin"),
    );
    std::fs::write(&macro_path, serde_json::to_vec(script).unwrap()).unwrap();
    std::fs::write(&input, source).unwrap();
    let mut editor = crate::command_output::replay_editor(
        &macro_path,
        &input,
        PlaybackStart::default(),
        &mut Vec::new(),
    )
    .unwrap();
    let mut document = vec![0; editor.document().len() as usize];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut document)
        .unwrap();
    (document, editor.mode(), editor.cursor().get())
}

fn state(ui: &mut Ui<MemorySource>) -> (Vec<u8>, ViewMode, u64) {
    (bytes(ui), ui.editor.mode(), ui.editor.cursor().get())
}

/// Record the keys, and return the recording with the state after it.
fn recorded(
    ui: &mut Ui<MemorySource>,
    keys: &[KeyCode],
) -> (Option<CommandScript>, (Vec<u8>, ViewMode, u64)) {
    control(ui, KeyCode::Char('.'));
    press(ui, keys);
    control(ui, KeyCode::Char('.'));
    // `finish` does not wait for the delay of slot 0.
    ui.macros.set_delay(0, 0);
    let state = state(ui);
    (ui.macros.get(0).script.clone(), state)
}

/// The same operation gives the same bytes from the keys, from `--replay-commands`
/// and from `--batch` (#259).
#[test]
fn an_edit_is_the_same_by_hand_in_a_replay_and_in_a_batch() {
    let source: Vec<u8> = (0..64).collect();
    let mut by_hand = opened_at(&source, ViewMode::Hex, 0x10);
    let keys: Vec<KeyCode> = [KeyCode::F(3)]
        .into_iter()
        .chain("a5c3".chars().map(KeyCode::Char))
        .collect();
    let (steps, (expected, ..)) = recorded(&mut by_hand, &keys);
    let steps = steps.unwrap();
    assert_eq!(expected[0x10..0x12], [0xA5, 0xC3]);
    assert_eq!(headless(&steps, &source).0, expected);

    let directory = tempfile::tempdir().unwrap();
    let path = |name: &str| directory.path().join(name);
    std::fs::write(path("steps.json"), serde_json::to_vec(&steps).unwrap()).unwrap();
    std::fs::create_dir(path("out")).unwrap();
    for name in ["a.bin", "b.bin"] {
        std::fs::write(path(name), &source).unwrap();
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "terminal::tests::macros_tests::batch_in_a_process",
        ])
        .env("HIEWBIE_BATCH_TEST", directory.path())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    for name in ["out/a.bin", "out/b.bin"] {
        assert_eq!(std::fs::read(path(name)).unwrap(), expected, "{name}");
    }
}

/// The console has one handler for Ctrl+C, so a batch runs in its own process.
#[test]
#[ignore = "started by an_edit_is_the_same_by_hand_in_a_replay_and_in_a_batch"]
fn batch_in_a_process() {
    let Some(directory) = std::env::var_os("HIEWBIE_BATCH_TEST").map(std::path::PathBuf::from)
    else {
        return;
    };
    let arguments = [
        "--script".into(),
        directory.join("steps.json").into_os_string(),
        "--output-dir".into(),
        directory.join("out").into_os_string(),
        directory.join("a.bin").into_os_string(),
        directory.join("b.bin").into_os_string(),
    ];
    crate::batch_output::Request::parse(arguments.into_iter())
        .unwrap()
        .run(&mut Vec::new())
        .unwrap();
}

/// Like the main loop, which draws the screen before each command.
fn finish_on_screen(ui: &mut Ui<MemorySource>) {
    screen(ui, 80, 25);
    while ui.macro_replay.is_some() {
        ui.advance_macro();
        screen(ui, 80, 25);
    }
}

#[test]
fn a_recorded_movement_is_the_same_from_another_place() {
    use KeyCode::{Down, End, Esc, F, Home, Left, PageDown, PageUp, Right, Up};
    let digit = KeyCode::Char('4');
    let view: &[&[KeyCode]] = &[
        &[Up],
        &[Down],
        &[Home],
        &[Down, Down, Home],
        &[End],
        &[PageUp],
        &[PageUp, PageUp],
        &[PageDown],
        &[PageDown, PageUp],
        &[Down, Down, Right, End],
    ];
    let edit: &[&[KeyCode]] = &[
        &[Home, F(3), digit, digit],
        &[F(3), Up],
        &[F(3), Up, digit, digit],
        &[F(3), Down],
        &[F(3), PageDown, digit, digit],
        &[F(3), PageDown, PageUp, digit, digit],
        &[F(3), Home],
        &[F(3), End],
        &[F(3), Left, Left],
        &[F(3), Right, Right],
        &[F(3), digit, digit, Down],
        &[F(3), digit, digit, Up],
        &[F(3), digit, digit, Down, digit, digit, Home],
    ];
    for mode in [ViewMode::Text, ViewMode::Hex, ViewMode::Code] {
        let source = if mode == ViewMode::Code {
            rows_of_code()
        } else {
            rows_of_text()
        };
        // F3 has no edit in Text.
        let edit = if mode == ViewMode::Text { &[] } else { edit };
        for keys in view.iter().chain(edit) {
            let mut writer = opened_at(&source, mode, 0x50a);
            let (steps, end) = recorded(&mut writer, keys);
            if writer.editor.is_editing() {
                key(&mut writer, KeyCode::Esc);
            }
            let Some(steps) = steps else {
                // Home and End of Text move only the window to the side.
                assert_eq!(mode, ViewMode::Text);
                assert!(matches!(*keys, [Home] | [End]), "{keys:?}");
                continue;
            };
            assert!(
                steps
                    .prepare()
                    .unwrap()
                    .iter()
                    .all(|step| !matches!(step, Command::Goto(_))),
                "{mode:?} {keys:?}"
            );
            assert_eq!(headless(&steps, &source), end, "{mode:?} {keys:?}");
            // The recording started in the middle of the screen.
            for row in [&[][..], &[Down; 5], &[Up; 7]] {
                // A target on the screen would not move the window.
                go(&mut writer, 0);
                go(&mut writer, 0xb0e);
                press(&mut writer, row);
                writer.play_slot(0).unwrap();
                finish_on_screen(&mut writer);

                let mut hand = opened_at(&source, mode, 0xb0e);
                press(&mut hand, row);
                press(&mut hand, keys);
                assert_eq!(
                    state(&mut writer),
                    state(&mut hand),
                    "{mode:?} {keys:?} after {row:?}"
                );
                assert_eq!(writer.top, hand.top, "{mode:?} {keys:?} after {row:?}");
                assert_ne!(hand.editor.cursor(), FileOffset::new(0), "{keys:?}");
                assert_eq!(writer.editor.is_editing(), hand.editor.is_editing());
                if writer.editor.is_editing() {
                    key(&mut writer, Esc);
                }
            }
        }
    }
}

#[test]
fn a_page_key_turns_the_page_from_every_row() {
    // #1479: the recorded key was in the middle of the screen, so its cursor
    // moved by 11 rows only.
    let source = [0x33; 0x4000];
    let mut ui = opened_at(&source, ViewMode::Hex, 0x2005);
    press(&mut ui, &[KeyCode::Up; 11]);
    assert_eq!(ui.editor.cursor().get(), 0x1f55);
    let (steps, (_, _, cursor)) = recorded(&mut ui, &[KeyCode::PageDown]);
    assert_eq!(cursor, 0x2015);
    assert_eq!(headless(&steps.unwrap(), &source).2, 0x2015);
    for expected in [0x2185, 0x22f5] {
        ui.play_slot(0).unwrap();
        finish_on_screen(&mut ui);
        assert_eq!(ui.editor.cursor().get(), expected);
    }
}

#[test]
fn a_key_without_a_row_to_go_to_is_recorded() {
    let source = [0x33; 0x400];
    let digits = [KeyCode::F(3), KeyCode::Char('4'), KeyCode::Char('1')];
    for (start, row, after) in [(0x3f0, KeyCode::Down, 0x120), (0, KeyCode::Up, 0x100)] {
        let mut ui = opened_at(&source, ViewMode::Hex, start);
        let keys = [&digits[..], &[row, KeyCode::Home]].concat();
        let (steps, end) = recorded(&mut ui, &keys);
        assert_eq!(headless(&steps.unwrap(), &source), end);
        key(&mut ui, KeyCode::Esc);
        go(&mut ui, 0x110);
        ui.play_slot(0).unwrap();
        finish_on_screen(&mut ui);
        assert_eq!(bytes(&mut ui)[0x110], 0x41);
        assert_eq!(ui.editor.cursor().get(), after);
    }
}

/// Bytes of UTF-16LE lines, with a word at each even offset.
fn wide_text() -> Vec<u8> {
    "wide text 0123456789\r\n"
        .repeat(100)
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect()
}

#[test]
fn a_recording_adds_no_offset_that_no_key_asked_for() {
    // #1498: each of these recordings had an offset, so the steps after it
    // changed bytes at the place of the recording.
    use KeyCode::{Char, Down, Enter, Esc, F, Right, Tab};
    let lines = b"twenty byte line 01\n".repeat(400);
    let cases = [
        (
            "the panel of a byte",
            vec![0x33; 0x1000],
            0x100,
            0x800,
            &[F(3), F(4), Char('1'), Enter, Down, Char('4'), Char('4')][..],
        ),
        (
            "a change to Text",
            lines.clone(),
            0x205,
            0x1005,
            &[Enter, Enter, Down, Enter, F(3), Char('4'), Char('1')],
        ),
        (
            "Esc in an edit",
            lines,
            0x205,
            0x1005,
            &[
                F(3),
                Char('4'),
                Char('1'),
                Esc,
                Down,
                F(3),
                Char('4'),
                Char('2'),
            ],
        ),
        (
            "the character column of words",
            wide_text(),
            0x104,
            0x400,
            &[F(3), Tab, Char('x'), Right, Char('y')],
        ),
    ];
    for (name, source, start, again, keys) in cases {
        let open = |cursor| {
            let mut ui = ui(&source);
            if name.contains("words") {
                // The first row of the table window is Unicode OEM/Even.
                ui.key(KeyEvent::new(F(8), KeyModifiers::ALT));
                press(&mut ui, &[Down, Enter]);
            }
            screen(&mut ui, 80, 25);
            go(&mut ui, cursor);
            ui
        };
        let mut ui = open(start);
        let (steps, end) = recorded(&mut ui, keys);
        let steps = steps.unwrap();
        let commands = steps.prepare().unwrap();
        assert!(
            commands
                .iter()
                .all(|step| !matches!(step, Command::Goto(_) | Command::WriteInteger { .. })),
            "{name}: {commands:?}"
        );
        assert_ne!(end.0, source, "{name}");
        assert_eq!(headless(&steps, &source), end, "{name}");
        key(&mut ui, Esc);
        for cursor in [again, again + 0x20] {
            go(&mut ui, cursor);
            ui.play_slot(0).unwrap();
            finish_on_screen(&mut ui);
            let mut hand = open(cursor);
            press(&mut hand, keys);
            assert_eq!(state(&mut ui), state(&mut hand), "{name} at {cursor:x}");
            key(&mut ui, Esc);
        }
    }
}

#[test]
fn a_macro_works_in_an_edit_like_hiew() {
    // Registered HIEW 8.63 records and plays in Hex edit. The recorded byte
    // and Down change one byte more in each row.
    let mut ui = opened_at(&[0x33; 0x400], ViewMode::Hex, 0x100);
    ui.macros.set_delay(0, 0);
    key(&mut ui, KeyCode::F(3));
    control(&mut ui, KeyCode::Char('.'));
    assert!(ui.editor.is_recording());
    press(
        &mut ui,
        &[KeyCode::Char('4'), KeyCode::Char('1'), KeyCode::Down],
    );
    control(&mut ui, KeyCode::Char('.'));
    let script = ui.macros.get(0).script.clone().unwrap();
    assert!(script.initial.is_none());
    for _ in 0..2 {
        control(&mut ui, KeyCode::Char('0'));
        finish(&mut ui);
    }
    assert!(ui.editor.is_editing());
    assert_eq!(ui.editor.cursor().get(), 0x133);
    let changed: Vec<_> = bytes(&mut ui)
        .iter()
        .enumerate()
        .filter(|&(_, &byte)| byte == 0x41)
        .map(|(offset, _)| offset)
        .collect();
    assert_eq!(changed, [0x100, 0x111, 0x122]);

    // A recording of the view plays there too, also after half a byte.
    let mut ui = opened_at(&[0x33; 0x400], ViewMode::Hex, 0x100);
    control(&mut ui, KeyCode::Char('.'));
    key(&mut ui, KeyCode::Down);
    control(&mut ui, KeyCode::Char('.'));
    ui.macros.set_delay(0, 0);
    press(&mut ui, &[KeyCode::F(3), KeyCode::Char('7')]);
    control(&mut ui, KeyCode::Char('0'));
    finish(&mut ui);
    assert_eq!(ui.editor.cursor().get(), 0x120);
    assert_eq!(bytes(&mut ui)[0x110], 0x73);
}

#[test]
fn a_macro_with_f3_changes_the_same_column() {
    // MAC-10. Registered HIEW 8.63 plays F3 as Undo in an edit, which moves on
    // by one byte: 100h, 111h, 122h. By hand the keys do that here too.
    let keys = [
        KeyCode::F(3),
        KeyCode::Char('4'),
        KeyCode::Char('1'),
        KeyCode::Down,
        KeyCode::Left,
    ];
    let changed = |ui: &mut Ui<MemorySource>| {
        let source = bytes(ui);
        (0..source.len())
            .filter(|&at| source[at] == 0x41)
            .collect::<Vec<_>>()
    };
    let mut ui = opened_at(&[0x33; 0x400], ViewMode::Hex, 0x100);
    control(&mut ui, KeyCode::Char('.'));
    press(&mut ui, &keys);
    control(&mut ui, KeyCode::Char('.'));
    ui.macros.set_delay(0, 0);
    for _ in 0..2 {
        control(&mut ui, KeyCode::Char('0'));
        finish(&mut ui);
    }
    assert_eq!(changed(&mut ui), [0x100, 0x110, 0x120]);

    let mut ui = opened_at(&[0x33; 0x400], ViewMode::Hex, 0x100);
    for _ in 0..3 {
        press(&mut ui, &keys);
    }
    assert_eq!(changed(&mut ui), [0x100, 0x111, 0x122]);
}

#[test]
fn a_recording_refuses_to_save() {
    // MAC-11. HIEW 8.63 saves and records the key.
    let mut ui = opened_at(&[0x33; 0x40], ViewMode::Hex, 0);
    control(&mut ui, KeyCode::Char('.'));
    press(
        &mut ui,
        &[KeyCode::F(3), KeyCode::Char('4'), KeyCode::Char('1')],
    );
    key(&mut ui, KeyCode::F(9));
    assert!(ui.editor.is_recording());
    assert!(ui.editor.is_editing());
    let text = screen(&mut ui, 80, 25);
    assert!(text.contains("Stop the recording before saving"), "{text}");
}

#[test]
fn a_loop_changes_the_next_row_in_each_pass() {
    let mut ui = opened_at(&[0x33; 0x400], ViewMode::Hex, 0x100);
    control(&mut ui, KeyCode::Char('.'));
    press(
        &mut ui,
        &[
            KeyCode::F(3),
            KeyCode::Char('4'),
            KeyCode::Char('1'),
            KeyCode::Down,
            KeyCode::Home,
        ],
    );
    control(&mut ui, KeyCode::Char('.'));
    ui.macros.set_delay(0, 0);
    ui.macros.toggle(0, true);
    control(&mut ui, KeyCode::Char('0'));
    for _ in 0..300 {
        ui.advance_macro_at(Instant::now());
    }
    ui.cancel_macro();
    let source = bytes(&mut ui);
    let changed: Vec<_> = (0..source.len()).filter(|&at| source[at] == 0x41).collect();
    // The last row has no row below it, so the macro stays there.
    assert_eq!(changed, (0x100..0x400).step_by(16).collect::<Vec<_>>());
}

/// Record `keys` from the cursor into slot 0.
fn record_keys(ui: &mut Ui<MemorySource>, keys: &[KeyCode]) {
    control(ui, KeyCode::Char('.'));
    press(ui, keys);
    control(ui, KeyCode::Char('.'));
}

/// The offsets of the bytes that are not 33h.
fn changed(ui: &mut Ui<MemorySource>) -> Vec<usize> {
    let bytes = bytes(ui);
    (0..bytes.len()).filter(|&at| bytes[at] != 0x33).collect()
}

const ROW_PASS: [KeyCode; 5] = [
    KeyCode::F(3),
    KeyCode::Char('4'),
    KeyCode::Char('1'),
    KeyCode::Down,
    KeyCode::Home,
];

#[test]
fn f3_applies_a_macro_to_the_end_of_the_file_as_one_step_of_undo() {
    let mut ui = opened_at(&[0x33; 0x4000], ViewMode::Hex, 0x100);
    record_keys(&mut ui, &ROW_PASS);
    assert_eq!(changed(&mut ui), [0x100]);
    open_list(&mut ui);
    let footer = footer(&screen_cells(&mut ui, 80, 25), 80, 25);
    assert!(footer.contains("3Apply"), "{footer}");
    key(&mut ui, KeyCode::F(3));
    assert!(ui.dialog.is_none());
    // The delay of slot 0 does not count here.
    ui.advance_macro_at(Instant::now() + Duration::from_secs(1));
    assert!(ui.macro_replay.is_none());
    assert_eq!(
        ui.message,
        "Applied 1007 times, 1007 changes. Ctrl+Z takes it back."
    );
    assert_eq!(
        changed(&mut ui),
        (0x100..0x4000).step_by(16).collect::<Vec<_>>()
    );
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(changed(&mut ui), [0x100]);
    control(&mut ui, KeyCode::Char('z'));
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn f3_applies_a_macro_inside_the_block() {
    let mut ui = opened_at(&[0x33; 0x400], ViewMode::Hex, 0);
    record_keys(&mut ui, &ROW_PASS);
    key(&mut ui, KeyCode::Esc);
    go(&mut ui, 0x120);
    key(&mut ui, KeyCode::Char('*'));
    go(&mut ui, 0x17f);
    key(&mut ui, KeyCode::Char('*'));
    go(&mut ui, 0x300);
    open_list(&mut ui);
    key(&mut ui, KeyCode::F(3));
    finish(&mut ui);
    assert_eq!(
        changed(&mut ui),
        (0x120..0x180).step_by(16).collect::<Vec<_>>()
    );
    assert!(ui.message.starts_with("Applied 6 times"), "{}", ui.message);
    control(&mut ui, KeyCode::Char('z'));
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn an_applied_macro_stops_at_an_error_and_at_escape_after_a_whole_pass() {
    // Three bytes in each pass, and two are left at the end.
    let mut ui = opened_at(&[0x33; 8], ViewMode::Hex, 0);
    let digits = ['4', '1', '4', '2', '4', '3'].map(KeyCode::Char);
    let mut keys = vec![KeyCode::F(3)];
    keys.extend(digits);
    record_keys(&mut ui, &keys);
    key(&mut ui, KeyCode::Esc);
    go(&mut ui, 0);
    open_list(&mut ui);
    key(&mut ui, KeyCode::F(3));
    finish(&mut ui);
    assert_eq!(bytes(&mut ui), b"ABCABC33");
    assert!(ui.message.starts_with("Applied 2 times"), "{}", ui.message);

    let mut ui = opened_at(&[0x33; 0x400], ViewMode::Hex, 0);
    record_keys(&mut ui, &keys);
    key(&mut ui, KeyCode::Esc);
    go(&mut ui, 0);
    open_list(&mut ui);
    key(&mut ui, KeyCode::F(3));
    let commands = ui.macros.get(0).commands();
    // Escape comes one command before the end of the third pass.
    for _ in 0..3 * (commands + 1) - 2 {
        ui.advance_macro_step(Instant::now());
    }
    let started = changed(&mut ui).len();
    ui.cancel_macro();
    assert!(ui.macro_replay.is_none());
    let whole = changed(&mut ui).len();
    assert_eq!((started, whole), (8, 6), "{}", ui.message);
    assert!(ui.message.ends_with("You stopped it."), "{}", ui.message);
    control(&mut ui, KeyCode::Char('z'));
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn page_up_in_decode_shows_the_page_above_the_window_like_hiew() {
    // #1554. Registered HIEW 8.63 at 80x25 gives these first rows and cursors
    // from every row of the screen.
    let code = [0x55, 0x8b, 0xec, 0xb8, 1, 2, 3, 4, 0x5d, 0xc3].repeat(400);
    let random = include_bytes!("../../../../tests/fixtures/decode_pages/random.bin");
    for (source, top, pages) in [
        (
            &code[..],
            0x4f7,
            [(0x4d1, 0x4f6), (0x4ac, 0x4cf), (0x486, 0x4a9)],
        ),
        (
            &random[..],
            0x4ef,
            [(0x4b8, 0x4ec), (0x480, 0x4b4), (0x450, 0x47e)],
        ),
    ] {
        for row in [&[][..], &[KeyCode::Up; 4], &[KeyCode::Down; 9]] {
            let mut ui = ui(source);
            ui.dispatch(Command::SetMode(ViewMode::Code));
            ui.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)));
            screen(&mut ui, 80, 25);
            press(
                &mut ui,
                &[
                    KeyCode::F(5),
                    KeyCode::Char('5'),
                    KeyCode::Char('0'),
                    KeyCode::Char('A'),
                    KeyCode::Enter,
                ],
            );
            assert_eq!(ui.top, top);
            press(&mut ui, row);
            assert_eq!(ui.top, top, "{row:?} stays on the screen");
            for page in pages {
                press(&mut ui, &[KeyCode::PageUp]);
                assert_eq!((ui.top, ui.editor.cursor().get()), page, "{row:?}");
            }
            // Page Down starts with the row after the screen.
            press(&mut ui, &[KeyCode::PageDown]);
            assert_eq!((ui.top, ui.editor.cursor().get()), (pages[1].0, pages[1].0));
        }
    }
}

#[test]
fn a_macro_waits_for_the_second_digit_of_an_inserted_byte() {
    // #1500: the first digit was lost without a message.
    let digits = [KeyCode::Char('4'), KeyCode::Char('1')];
    let mut ui = opened_at(&[0x33; 0x200], ViewMode::Hex, 0x100);
    key(&mut ui, KeyCode::F(3));
    let (steps, _) = recorded(&mut ui, &digits);
    assert_eq!(steps.unwrap().commands.len(), 1);
    press(&mut ui, &[KeyCode::Insert, KeyCode::Char('7')]);
    let before = bytes(&mut ui);
    control(&mut ui, KeyCode::Char('0'));
    assert!(ui.macro_replay.is_none());
    assert!(ui.pending_nibble.is_some());
    assert_eq!(bytes(&mut ui), before);
    assert!(screen(&mut ui, 80, 25).contains("Finish the current byte before playing a macro"));
    // The second digit completes the byte, and then the macro plays.
    key(&mut ui, KeyCode::Char('8'));
    control(&mut ui, KeyCode::Char('0'));
    finish(&mut ui);
    assert_eq!(bytes(&mut ui)[0x100..0x104], [0x41, 0x78, 0x41, 0x33]);
}

/// A file that stops being readable.
struct Failing {
    bytes: MemorySource,
    fails: std::rc::Rc<std::cell::Cell<bool>>,
}

impl ByteSource for Failing {
    fn len(&self) -> u64 {
        self.bytes.len()
    }

    fn read_at(&mut self, position: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
        if self.fails.get() {
            return Err(std::io::Error::other("injected failure"));
        }
        self.bytes.read_at(position, out)
    }
}

#[test]
fn a_macro_stops_when_text_cannot_find_the_next_row() {
    // #1499: the failed movement counted as done, and the next commands
    // changed a byte of the wrong row.
    let source = rows_of_text();
    let steps = script(serde_json::json!([
        {"id": "navigate.text-rows", "arguments": {"rows": 1}},
        {"id": "view.set-mode", "arguments": {"mode": "hex"}},
        {"id": "edit.begin"},
        {"id": "edit.write-byte", "arguments": {"byte": 0x41}},
    ]));
    for broken in [false, true] {
        let fails = std::rc::Rc::new(std::cell::Cell::new(false));
        let document = Document::new(Failing {
            bytes: MemorySource::new(source.clone()),
            fails: fails.clone(),
        });
        let mut ui = Ui::new(Editor::new(document, false), "fixture.bin".into());
        ui.dispatch(Command::SetMode(ViewMode::Text));
        ui.dispatch(Command::Goto(FileOffset::new(0x500)));
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        fails.set(broken);
        ui.macros.load(0, steps.clone(), String::new());
        ui.play_slot(0).unwrap();
        for _ in 0..10 {
            ui.advance_macro_at(Instant::now() + Duration::from_secs(3600));
        }
        assert!(ui.macro_replay.is_none());
        assert_eq!(ui.editor.document().is_dirty(), !broken);
        assert_eq!(ui.editor.mode() == ViewMode::Text, broken);
        if broken {
            fails.set(false);
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let shown = terminal.backend().to_string();
            assert!(shown.contains("injected failure"), "{shown}");
        }
    }
}
