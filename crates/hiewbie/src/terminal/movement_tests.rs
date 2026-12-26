//! Shift and Alt held with a movement key, and the Text column ruler, as
//! registered HIEW 8.63 showed them at 80×25 and 100×35 (#1181, #1182).
use super::*;

const PANEL_CHORD: KeyModifiers = KeyModifiers::CONTROL.union(KeyModifiers::ALT);
const MOVEMENT: [KeyCode; 8] = [
    KeyCode::Right,
    KeyCode::Down,
    KeyCode::PageDown,
    KeyCode::End,
    KeyCode::Left,
    KeyCode::Up,
    KeyCode::PageUp,
    KeyCode::Home,
];

fn state(ui: &mut Ui<MemorySource>) -> (u64, u64, Option<usize>, bool, String) {
    let screen = screen(ui, 80, 25);
    (
        ui.editor.cursor().get(),
        ui.top,
        ui.text.horizontal(),
        ui.pointed_low_nibble,
        screen,
    )
}

/// Send the same movement keys with and without `held` and compare every step.
fn assert_same(mut make: impl FnMut() -> Ui<MemorySource>, held: KeyModifiers, base: KeyModifiers) {
    let (mut plain, mut chord) = (make(), make());
    assert_eq!(state(&mut plain), state(&mut chord));
    for code in MOVEMENT.into_iter().chain(MOVEMENT) {
        if base == KeyModifiers::CONTROL && matches!(code, KeyCode::Up | KeyCode::Down) {
            continue;
        }
        plain.key(KeyEvent::new(code, base));
        chord.key(KeyEvent::new(code, held));
        assert_eq!(state(&mut plain), state(&mut chord), "{held:?} {code:?}");
    }
}

fn lines() -> Vec<u8> {
    (0..60)
        .flat_map(|row| format!("{row:<8}{}\r\n", "0123456789".repeat(60)).into_bytes())
        .collect()
}

#[test]
fn shift_and_alt_do_not_change_a_movement_key() {
    let shift = KeyModifiers::SHIFT;
    let alt = KeyModifiers::ALT;
    for mode in [ViewMode::Hex, ViewMode::Code, ViewMode::Text] {
        let view = || {
            let mut ui = ui(&lines());
            ui.editor.dispatch(Command::SetMode(mode)).unwrap();
            screen(&mut ui, 80, 25);
            ui
        };
        for held in [shift, alt, shift | alt] {
            assert_same(view, held, KeyModifiers::NONE);
        }
        assert_same(view, KeyModifiers::CONTROL | shift, KeyModifiers::CONTROL);
        if mode != ViewMode::Text {
            let edit = || {
                let mut ui = view();
                ui.key(KeyEvent::new(KeyCode::F(3), KeyModifiers::NONE));
                assert!(ui.editor.is_editing());
                ui
            };
            assert_same(edit, shift, KeyModifiers::NONE);
            assert_same(edit, alt, KeyModifiers::NONE);
        }
    }
}

#[test]
fn shift_and_alt_move_in_the_goto_field() {
    let mut ui = ui(&lines());
    key(&mut ui, KeyCode::F(5));
    for ch in "12345".chars() {
        key(&mut ui, KeyCode::Char(ch));
    }
    let caret = |ui: &Ui<MemorySource>| match &ui.dialog {
        Some(Dialog::Input(input)) => input.input.caret(),
        _ => panic!("Goto is closed"),
    };
    for (code, held, at) in [
        (KeyCode::Left, KeyModifiers::SHIFT, 4),
        (KeyCode::Left, KeyModifiers::ALT, 3),
        (KeyCode::Home, KeyModifiers::SHIFT, 0),
        (KeyCode::End, KeyModifiers::ALT, 5),
    ] {
        ui.key(KeyEvent::new(code, held));
        assert_eq!(caret(&ui), at, "{held:?} {code:?}");
    }
}

#[test]
fn end_shows_the_last_text_column() {
    for (width, last) in [(80, 433), (100, 413)] {
        let mut ui = ui(&lines());
        ui.editor
            .dispatch(Command::SetMode(ViewMode::Text))
            .unwrap();
        screen(&mut ui, width, 25);
        if ui.text.horizontal().is_none() {
            key(&mut ui, KeyCode::F(2));
        }
        let cursor = ui.editor.cursor();
        key(&mut ui, KeyCode::End);
        assert_eq!(ui.text.horizontal(), Some(last));
        key(&mut ui, KeyCode::Left);
        assert_eq!(ui.text.horizontal(), Some(last - 1));
        key(&mut ui, KeyCode::Home);
        assert_eq!(ui.text.horizontal(), Some(0));
        assert_eq!(ui.editor.cursor(), cursor);
        // Wrapped rows have no column to move to.
        key(&mut ui, KeyCode::F(2));
        key(&mut ui, KeyCode::End);
        assert_eq!(ui.text.horizontal(), None);
        assert_eq!(ui.editor.cursor(), cursor);
    }
}

#[test]
fn home_and_end_find_the_ends_of_the_widest_row_of_a_text_edit() {
    for (width, row) in [(80, 62), (273, 255), (274, 256), (400, 256)] {
        let mut ui = ui(&[b'a'; 1000]);
        ui.dispatch(Command::SetMode(ViewMode::Text));
        control(&mut ui, KeyCode::Char('e'));
        screen(&mut ui, width, 25);
        assert_eq!(ui.bytes_per_row, row);
        key(&mut ui, KeyCode::Down);
        for _ in 0..5 {
            key(&mut ui, KeyCode::Right);
        }
        key(&mut ui, KeyCode::Home);
        assert_eq!(ui.editor.cursor().get(), row as u64, "{width}");
        key(&mut ui, KeyCode::End);
        assert_eq!(ui.editor.cursor().get(), 2 * row as u64 - 1, "{width}");
    }
}

#[test]
fn the_held_panel_numbers_the_text_columns() {
    use crate::settings::PositionBar::{Left, Percent, Right};
    for (bar, x, start, end) in [
        (Left, 1, "5<..10....+...20", "...70....+...80>83"),
        (Right, 0, "5<..10....+...20", "...70....+...80>83"),
        (Percent, 0, "5<..10....+...20", "...70....+...80.>84"),
    ] {
        let mut ui = ui(&lines());
        ui.profile_layout.bar = bar;
        ui.editor
            .dispatch(Command::SetMode(ViewMode::Text))
            .unwrap();
        screen(&mut ui, 80, 25);
        if ui.text.horizontal().is_none() {
            key(&mut ui, KeyCode::F(2));
        }
        for _ in 0..4 {
            key(&mut ui, KeyCode::Right);
        }
        let title = |ui: &mut Ui<MemorySource>| {
            let cells = screen_cells(ui, 80, 25);
            (0..80).map(|x| cells[(x, 0)].symbol()).collect::<String>()
        };
        let plain = title(&mut ui);
        for held in [PANEL_CHORD, PANEL_CHORD | KeyModifiers::SHIFT] {
            ui.update_held_modifiers(held, true);
            let ruled = title(&mut ui);
            let row: String = ruled.chars().skip(x).collect();
            assert!(row.starts_with(start), "{bar:?} {held:?}: {ruled}");
            assert!(row.trim_end_matches(['▲', ' ']).ends_with(end), "{ruled}");
            assert!(screen(&mut ui, 80, 25).contains("Copyright (c) 2026 Stokaro"));
            ui.update_held_modifiers(KeyModifiers::NONE, false);
            assert_eq!(title(&mut ui), plain);
        }
        // F1 and I open the same panel where key releases are not reported.
        key(&mut ui, KeyCode::F(1));
        key(&mut ui, KeyCode::Char('i'));
        assert!(title(&mut ui).contains(start));
        // Hex and Decode keep the title row.
        for mode in [ViewMode::Hex, ViewMode::Code] {
            let mut ui = super::ui(&lines());
            ui.editor.dispatch(Command::SetMode(mode)).unwrap();
            let plain = title(&mut ui);
            ui.update_held_modifiers(PANEL_CHORD, true);
            assert_eq!(title(&mut ui), plain);
        }
    }
}

#[test]
fn home_and_end_stay_on_the_screen_when_code_shows_raw_bytes() {
    // An image for an instruction set, whose code Raw shows as bytes.
    let mut image = pe_header_edits::image(32, 0x14c);
    image[0x400..0x500].fill(0xb8);
    let mut ui = ui(&image);
    ui.dispatch(Command::Goto(FileOffset::new(0x400)));
    ui.dispatch(Command::SetMode(ViewMode::Code));
    let code = screen(&mut ui, 80, 25);
    assert!(code.contains("mov "), "{code}");
    ui.dispatch(Command::SetRaw(true));
    let raw = screen(&mut ui, 80, 25);
    assert!(raw.contains("Code unavailable; raw bytes"), "{raw}");
    for code in [KeyCode::End, KeyCode::Home] {
        key(&mut ui, code);
        let frame = screen(&mut ui, 80, 25);
        assert_eq!(ui.editor.cursor().get(), 0x400, "{code:?}: {frame}");
        assert_eq!(frame.lines().nth(1), raw.lines().nth(1), "{code:?}");
    }
}
