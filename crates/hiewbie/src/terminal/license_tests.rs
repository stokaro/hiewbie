//! HIEW 8.63 shows its license panel while Ctrl and Alt are held (FK-47).
//! The cells follow the paired captures of #920; the text is hiewbie's own.
use super::*;

const CHORD: KeyModifiers = KeyModifiers::CONTROL.union(KeyModifiers::ALT);

fn text(cells: &ratatui::buffer::Buffer, x: u16, y: u16, width: u16) -> String {
    (x..x + width).map(|x| cells[(x, y)].symbol()).collect()
}

fn chord(ui: &mut Ui<MemorySource>, code: KeyCode) -> UiAction {
    ui.key(KeyEvent::new(code, CHORD))
}

fn hold(ui: &mut Ui<MemorySource>) {
    ui.update_held_modifiers(KeyModifiers::CONTROL, true);
    ui.update_held_modifiers(CHORD, true);
}

/// A border row of the 62-cell frame with `caption` centered in it.
fn border(left: char, caption: &str, right: char) -> String {
    let inner = 60 - caption.chars().count();
    let before = inner / 2;
    format!(
        "{left}{}{caption}{}{right}",
        "═".repeat(before),
        "═".repeat(inner - before)
    )
}

/// Only the slot numbers remain in a blank footer.
fn footer_is_blank(cells: &ratatui::buffer::Buffer, width: u16, height: u16) -> bool {
    text(cells, 0, height - 1, width)
        .chars()
        .all(|ch| ch.is_ascii_digit() || ch == ' ')
}

#[test]
fn fk_56_a_marked_block_adds_its_range_and_length_like_hiew() {
    // Registered HIEW 8.63 (#920): with a block over 0..2 the held panel adds
    // Block and BlkLen after FileLen, and the frame grows to 7,9 62×12 at
    // 80×25 and 12,19 62×12 at 100×35. The rows are hiewbie's own text.
    let title = concat!(" hiewbie ", env!("CARGO_PKG_VERSION"), " ");
    for (width, height, top, left) in [(80, 25, 7, 9), (100, 35, 12, 19)] {
        let mut ui = ui(&[0x41; 0x400]);
        key(&mut ui, KeyCode::Char('*'));
        key(&mut ui, KeyCode::Right);
        key(&mut ui, KeyCode::Right);
        key(&mut ui, KeyCode::Char('*'));
        hold(&mut ui);
        let cells = screen_cells(&mut ui, width, height);
        assert_eq!(text(&cells, left, top, 62), border('╔', title, '╗'));
        assert_eq!(
            text(&cells, left, top + 11, 62),
            border('╚', " Copyright (c) 2026 Stokaro ", '╝')
        );
        for (row, line) in [
            "   File: fixture.bin",
            "   Size: 1024 bytes (400h)",
            "  Block: 00000000-00000002",
            " Length: 3 bytes (3h)",
            concat!("Version: ", env!("CARGO_PKG_VERSION")),
        ]
        .into_iter()
        .enumerate()
        {
            let row = top + 1 + row as u16;
            assert_eq!(text(&cells, left, row, 2), "║ ");
            assert_eq!(text(&cells, left + 2, row, line.len() as u16), line);
            assert_eq!(text(&cells, left + 61, row, 1), "║");
        }
        assert!(footer_is_blank(&cells, width, height));
        // Without the block the panel takes its 62×10 frame again.
        ui.update_held_modifiers(KeyModifiers::NONE, false);
        key(&mut ui, KeyCode::Char('*'));
        assert!(ui.editor.block_selection().is_none());
        hold(&mut ui);
        let cells = screen_cells(&mut ui, width, height);
        assert_eq!(text(&cells, left, top + 1, 62), border('╔', title, '╗'));
        assert_eq!(text(&cells, left + 2, top + 3, 5), "   Si");
        assert_eq!(text(&cells, left + 2, top + 4, 7), "Version");
    }
}

#[test]
fn held_ctrl_alt_panel_matches_hiew_cells_at_both_sizes() {
    let title = concat!(" hiewbie ", env!("CARGO_PKG_VERSION"), " ");
    // The double frame is 8,9 62×10 at 80×25 and 13,19 62×10 at 100×35.
    for (width, height, top, left) in [(80, 25, 8, 9), (100, 35, 13, 19)] {
        let mut ui = ui(&[0x41; 0x400]);
        let plain = screen_cells(&mut ui, width, height);
        hold(&mut ui);
        let cells = screen_cells(&mut ui, width, height);
        assert_eq!(text(&cells, left, top, 62), border('╔', title, '╗'));
        assert_eq!(
            text(&cells, left, top + 9, 62),
            border('╚', " Copyright (c) 2026 Stokaro ", '╝')
        );
        for (row, line) in [
            "   File: fixture.bin",
            "   Size: 1024 bytes (400h)",
            concat!("Version: ", env!("CARGO_PKG_VERSION")),
            "License: MIT; see the LICENSE file",
            concat!("Project: ", env!("CARGO_PKG_REPOSITORY")),
        ]
        .into_iter()
        .enumerate()
        {
            let row = top + 1 + row as u16;
            assert_eq!(text(&cells, left, row, 2), "║ ");
            assert_eq!(text(&cells, left + 2, row, line.len() as u16), line);
            assert_eq!(text(&cells, left + 61, row, 1), "║");
        }
        // The gray surface has a one-row, two-column margin and no [x].
        for y in top - 1..=top + 10 {
            for x in left - 2..left + 64 {
                assert_eq!(cells[(x, y)].bg, Color::Gray, "{x},{y}");
                assert_eq!(cells[(x, y)].fg, Color::Black, "{x},{y}");
            }
        }
        assert_ne!(text(&cells, left + 59, top - 1, 3), "[x]");
        // The shadow dims the view two columns right and one row down.
        for (x, y) in [(left + 64, top), (left + 65, top + 10), (left, top + 11)] {
            assert_eq!(cells[(x, y)].bg, Color::Black, "{x},{y}");
            assert_eq!(cells[(x, y)].symbol(), plain[(x, y)].symbol());
        }
        assert!(footer_is_blank(&cells, width, height));
        assert!(!footer_is_blank(&plain, width, height));
        assert!(ui.license_hides_caret());
        assert!(!ui.has_input_caret());
        assert!(ui.dialog.is_none());
    }
}

#[test]
fn held_ctrl_alt_panel_hides_on_i_and_release_and_keeps_pending_edits() {
    let mut ui = ui(b"ABCD");
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "A");
    let edit = screen(&mut ui, 80, 25);
    hold(&mut ui);
    let panel = screen(&mut ui, 80, 25);
    assert!(panel.contains("License: MIT"));
    // F2 does nothing; I hides the panel until the next key.
    assert_eq!(chord(&mut ui, KeyCode::F(2)), UiAction::Continue);
    assert_eq!(screen(&mut ui, 80, 25), panel);
    chord(&mut ui, KeyCode::Char('i'));
    assert_eq!(screen(&mut ui, 80, 25), edit);
    assert!(!ui.license_hides_caret());
    chord(&mut ui, KeyCode::Enter);
    assert_eq!(screen(&mut ui, 80, 25), panel);
    // Releasing Alt hides it; pressing Alt again shows it after I.
    chord(&mut ui, KeyCode::Char('i'));
    ui.update_held_modifiers(KeyModifiers::CONTROL, false);
    assert!(!screen(&mut ui, 80, 25).contains("License: MIT"));
    ui.update_held_modifiers(CHORD, true);
    assert_eq!(screen(&mut ui, 80, 25), panel);
    ui.update_held_modifiers(KeyModifiers::empty(), false);
    assert_eq!(screen(&mut ui, 80, 25), edit);
    // No key reached the editor while the chord was held.
    assert_eq!(ui.pending_nibble, Some(10));
    assert!(!ui.editor.document().is_dirty());
    type_text(&mut ui, "5");
    assert_eq!(bytes(&mut ui), b"\xa5BCD");
}

#[test]
fn held_ctrl_alt_panel_covers_every_window_and_leaves_it_open() {
    let mut ui = ui(b"ABCD");
    // Search, Goto and Help stay open under the panel.
    for open in [KeyCode::F(7), KeyCode::F(5), KeyCode::F(1)] {
        key(&mut ui, open);
        let window = screen(&mut ui, 80, 25);
        hold(&mut ui);
        let cells = screen_cells(&mut ui, 80, 25);
        assert_eq!(text(&cells, 9, 8, 1), "╔");
        assert!(footer_is_blank(&cells, 80, 25));
        assert!(!ui.has_input_caret());
        chord(&mut ui, KeyCode::Esc);
        ui.update_held_modifiers(KeyModifiers::empty(), false);
        assert_eq!(screen(&mut ui, 80, 25), window);
        key(&mut ui, KeyCode::Esc);
        assert!(ui.dialog.is_none());
    }
    // A block mark survives as well.
    key(&mut ui, KeyCode::Char('*'));
    hold(&mut ui);
    chord(&mut ui, KeyCode::Down);
    ui.clear_held_modifiers();
    assert!(ui.editor.block_selection().is_some());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
}

#[test]
fn help_i_opens_the_panel_without_release_events_and_closes_on_the_next_key() {
    let mut ui = ui(b"ABCD");
    key(&mut ui, KeyCode::F(1));
    key(&mut ui, KeyCode::Char('i'));
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(
        text(&cells, 9, 8, 62),
        border(
            '╔',
            concat!(" hiewbie ", env!("CARGO_PKG_VERSION"), " "),
            '╗'
        )
    );
    assert!(footer_is_blank(&cells, 80, 25));
    assert!(ui.license_hides_caret());
    // F2 and I keep the route to File information.
    for code in [KeyCode::F(2), KeyCode::Char('i')] {
        assert_eq!(key(&mut ui, code), UiAction::FileInformation);
        assert!(matches!(ui.dialog, Some(Dialog::License(_))));
    }
    key(&mut ui, KeyCode::Down);
    assert!(matches!(ui.dialog, Some(Dialog::Help(_))));
}
