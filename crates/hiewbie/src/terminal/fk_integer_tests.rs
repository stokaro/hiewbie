//! HIEW 8.63's untitled one-line bit panel (FK-22) and value fields (FK-23)
//! in Hex edit. The cells are the ones measured in HIEW 8.63 at 80x25 and
//! 100x35 for #920; see `docs/evidence/hiew-8.63-windows-function-key-sweep.json`.

use super::*;
use ratatui::buffer::Buffer;

const PALETTE: [Color; 16] = [
    Color::Black,
    Color::Blue,
    Color::Green,
    Color::Cyan,
    Color::Red,
    Color::Magenta,
    Color::Yellow,
    Color::Gray,
    Color::DarkGray,
    Color::LightBlue,
    Color::LightGreen,
    Color::LightCyan,
    Color::LightRed,
    Color::LightMagenta,
    Color::LightYellow,
    Color::White,
];

const SIZES: [(u16, u16); 2] = [(80, 25), (100, 35)];

/// The console attribute of a cell, as HIEW's screen buffer stores it.
fn attribute(frame: &Buffer, x: u16, y: u16) -> u8 {
    let cell = &frame[(x, y)];
    let index = |color: Color| {
        PALETTE
            .iter()
            .position(|known| *known == color)
            .unwrap_or_else(|| panic!("{color:?} at {x},{y}")) as u8
    };
    index(cell.bg) << 4 | index(cell.fg)
}

fn text(frame: &Buffer, y: u16, from: u16, to: u16) -> String {
    (from..to).map(|x| frame[(x, y)].symbol()).collect()
}

fn assert_attributes(frame: &Buffer, y: u16, from: u16, to: u16, expected: u8) {
    for x in from..to {
        assert_eq!(attribute(frame, x, y), expected, "{x},{y}");
    }
}

/// An untitled gray surface `width` by 5 with `[x]` (78h) in its top right
/// corner, a 03h shadow two columns right and one row down, and the frame.
fn assert_panel(frame: &Buffer, left: u16, top: u16, width: u16) {
    let right = left + width;
    assert_attributes(frame, top, left, right - 3, 0x70);
    assert_eq!(text(frame, top, right - 3, right), "[x]");
    assert_attributes(frame, top, right - 3, right, 0x78);
    for y in top + 1..top + 5 {
        assert_attributes(frame, y, right, right + 2, 0x03);
    }
    assert_attributes(frame, top + 5, left + 2, right + 2, 0x03);
    let inner = usize::from(width - 6);
    assert_eq!(
        text(frame, top + 1, left + 2, right - 2),
        format!("╔{}╗", "═".repeat(inner))
    );
    assert_eq!(
        text(frame, top + 3, left + 2, right - 2),
        format!("╚{}╝", "═".repeat(inner))
    );
    assert_attributes(frame, top + 2, left, left + 3, 0x70);
    assert_attributes(frame, top + 2, right - 3, right, 0x70);
}

/// The footer labels by slot number; the slots spread at 100 columns (BAR-01).
fn footer(frame: &Buffer, width: u16, height: u16) -> Vec<(u16, String, u8)> {
    let y = height - 1;
    let row = text(frame, y, 0, width);
    let mut starts = Vec::new();
    let mut from = 0;
    for slot in 1..=if width > 80 { 12 } else { 10 } {
        let number = format!("{slot:>2}");
        let at = row[from..].find(&number).unwrap() + from;
        starts.push(at as u16);
        from = at + number.len();
    }
    starts.push(width);
    starts
        .windows(2)
        .enumerate()
        .map(|(index, pair)| {
            let label = text(frame, y, pair[0] + 2, pair[1]).trim_end().to_owned();
            (index as u16 + 1, label, attribute(frame, pair[0] + 2, y))
        })
        .collect()
}

fn hex_edit() -> Ui<MemorySource> {
    let mut ui = ui(b"Line 00 abcdefghijklmnopqrstuvwxyz 0123456789\r\n");
    key(&mut ui, KeyCode::F(3));
    ui
}

/// HIEW 8.63 at 80x25 and 100x35: a 50 by 3 frame (54 by 5 with its margin)
/// centered on the screen, the bits in groups of eight on 70h ending twelve
/// cells right of center, then ` ▌ ` and the value in hex. The footer keeps
/// Help, Not, Undo and Update, and F9 applies the bits and moves on.
/// FK-57: the owner kept hiewbie's BitsEdit Help, which shows all eight
/// rows in a 68x10 frame at 8,6 on 80x25 and 88x10 at 13,6 on 100x35, where
/// HIEW 8.63 uses a 9-row frame for its seven rows.
#[test]
fn fk57_bits_help_keeps_its_eight_rows_visible() {
    for (width, height, top) in [(80u16, 25u16, 8u16), (100, 35, 13)] {
        let mut ui = hex_edit();
        key(&mut ui, KeyCode::F(4));
        key(&mut ui, KeyCode::F(1));
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let frame = terminal.backend().buffer().clone();
        let right = width - 6;
        let top_row = text(&frame, top, 6, right);
        assert!(
            top_row.starts_with('╔') && top_row.ends_with('╗'),
            "{top_row}"
        );
        assert!(top_row.contains("[BitsEdit]"), "{top_row}");
        let bottom = text(&frame, top + 9, 6, right);
        assert!(bottom.starts_with('╚') && bottom.ends_with('╝'), "{bottom}");
        let rows: Vec<_> = (top + 1..top + 9)
            .map(|y| text(&frame, y, 7, right - 1).trim().to_owned())
            .collect();
        assert!(rows.iter().all(|row| !row.is_empty()), "{rows:#?}");
        assert!(rows[0].starts_with("Escape"), "{rows:#?}");
        assert!(rows[7].starts_with("Enter, Ctrl-S"), "{rows:#?}");
    }
}

#[test]
fn fk22_bit_panels_use_hiews_one_line_window_at_80x25_and_100x35() {
    let original = b"Line 00 abcdefghijklmnopqrstuvwxyz 0123456789\r\n";
    for (width, height) in SIZES {
        for (function, bits, value, next) in [
            (4, "01001100", "4C", 1_u64),
            (5, "01101001 01001100", "694C", 2),
            (6, "01100101 01101110 01101001 01001100", "656E694C", 4),
        ] {
            let mut ui = hex_edit();
            key(&mut ui, KeyCode::F(function));
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let frame = terminal.backend().buffer().clone();
            let (left, top) = ((width - 54) / 2, (height - 5) / 2);
            assert_panel(&frame, left, top, 54);
            let y = top + 2;
            let end = left + 3 + 36;
            let first = end - bits.len() as u16;
            assert_attributes(&frame, y, left, left + 54, 0x70);
            assert_eq!(text(&frame, y, left + 3, first).trim(), "");
            assert_eq!(
                text(&frame, y, first, left + 51).trim_end(),
                format!("{bits} ▌ {value}")
            );
            assert!(terminal.backend().cursor_visible());
            terminal.backend_mut().assert_cursor_position((first, y));
            let labels: Vec<_> = footer(&frame, width, height)
                .into_iter()
                .filter(|(_, label, _)| !label.is_empty())
                .collect();
            assert_eq!(
                labels,
                [
                    (1, "Help".to_owned(), 0x30),
                    (2, "Not".to_owned(), 0x30),
                    (3, "Undo".to_owned(), 0x30),
                    (9, "Update".to_owned(), 0x30),
                ]
            );

            key(&mut ui, KeyCode::End);
            terminal.draw(|frame| ui.render(frame)).unwrap();
            terminal.backend_mut().assert_cursor_position((end - 1, y));
            key(&mut ui, KeyCode::Home);
            key(&mut ui, KeyCode::Char('1'));
            terminal.draw(|frame| ui.render(frame)).unwrap();
            terminal
                .backend_mut()
                .assert_cursor_position((first + 1, y));
            key(&mut ui, KeyCode::F(9));
            assert!(ui.dialog.is_none());
            let mut expected = original.to_vec();
            expected[usize::try_from(next).unwrap() - 1] |= 0x80;
            assert_eq!(bytes(&mut ui), expected, "F{function}");
            assert_eq!(ui.editor.cursor(), FileOffset::new(next));
            key(&mut ui, KeyCode::Esc);
            assert_eq!(bytes(&mut ui), original);
            assert!(!ui.editor.document().is_dirty());
        }
    }
}

/// HIEW 8.63 at 80x25 and 100x35: an untitled 15 by 3 dword or 26 by 3
/// qword frame centered on the screen with an 11- or 22-cell shaded field
/// holding the value, the caret after it and every footer slot blank. F1
/// and F9 do nothing; the first digit replaces the value and Enter applies.
#[test]
fn fk23_value_fields_use_hiews_one_line_window_at_80x25_and_100x35() {
    let original = b"Line 00 abcdefghijklmnopqrstuvwxyz 0123456789\r\n";
    for (width, height) in SIZES {
        for (function, surface, cells, value, written) in [
            (3, 19_u16, 11_u16, "656E694C", &[0x12_u8, 0, 0, 0][..]),
            (
                4,
                30,
                22,
                "20303020656E694C",
                &[0x12, 0, 0, 0, 0, 0, 0, 0][..],
            ),
        ] {
            let mut ui = hex_edit();
            ui.key(KeyEvent::new(KeyCode::F(function), KeyModifiers::ALT));
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let frame = terminal.backend().buffer().clone();
            let (left, top) = ((width - surface) / 2, (height - 5) / 2);
            assert_panel(&frame, left, top, surface);
            let y = top + 2;
            let field = left + 4;
            assert_eq!(
                text(&frame, y, field, field + cells),
                format!("{value}{}", "░".repeat(usize::from(cells) - value.len()))
            );
            assert_attributes(&frame, y, field, field + cells, 0x3F);
            assert_attributes(&frame, y, left, field, 0x70);
            assert_attributes(&frame, y, field + cells, left + surface, 0x70);
            terminal
                .backend_mut()
                .assert_cursor_position((field + value.len() as u16, y));
            assert!(
                footer(&frame, width, height)
                    .iter()
                    .all(|(_, label, style)| label.is_empty() && *style == 0x37)
            );

            for code in [KeyCode::F(1), KeyCode::F(9)] {
                assert_eq!(key(&mut ui, code), UiAction::Continue);
                terminal.draw(|frame| ui.render(frame)).unwrap();
                assert_eq!(terminal.backend().buffer(), &frame, "{code:?}");
            }
            type_text(&mut ui, "12");
            terminal.draw(|frame| ui.render(frame)).unwrap();
            terminal
                .backend_mut()
                .assert_cursor_position((field + 2, y));
            key(&mut ui, KeyCode::Enter);
            assert!(ui.dialog.is_none());
            let mut expected = original.to_vec();
            expected[..written.len()].copy_from_slice(written);
            assert_eq!(bytes(&mut ui), expected);
            assert_eq!(ui.editor.cursor(), FileOffset::new(written.len() as u64));
            control(&mut ui, KeyCode::Char('z'));
            assert_eq!(bytes(&mut ui), original);

            ui.key(KeyEvent::new(KeyCode::F(function), KeyModifiers::ALT));
            key(&mut ui, KeyCode::Esc);
            assert!(ui.dialog.is_none());
            key(&mut ui, KeyCode::Esc);
            assert_eq!(bytes(&mut ui), original);
            assert!(!ui.editor.document().is_dirty());
        }
    }
}
