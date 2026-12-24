//! HIEW 8.63's F11 Trace and the Plus and Minus keys of the Crypt window
//! (#937). The cells are the ones measured in HIEW 8.63 at 80x25 and 100x35;
//! see `docs/evidence/hiew-8.63-windows-crypt-trace.json`.

use super::*;
use hiewbie_core::transform::{TransformDirection, TransformSource, TransformWidth};
use ratatui::buffer::Buffer;

const SIZES: [(u16, u16); 2] = [(80, 25), (100, 35)];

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

fn draw(ui: &mut Ui<MemorySource>, width: u16, height: u16) -> (Buffer, bool) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let caret = terminal.backend().cursor_visible();
    (terminal.backend().buffer().clone(), caret)
}

/// The left border of the Crypt frame: 3,10 at 80x25 and 3,20 at 100x35.
const fn left(width: u16) -> u16 {
    (width - 60) / 2
}

/// The 32-byte fixture of the HIEW replay, 00 to 1F, in CrySet at `offset`.
fn cryset(offset: u64, program: &str) -> Ui<MemorySource> {
    let fixture: Vec<u8> = (0..32).collect();
    let mut ui = ui(&fixture);
    ui.dispatch(Command::Goto(FileOffset::new(offset)));
    key(&mut ui, KeyCode::F(3));
    control(&mut ui, KeyCode::F(7));
    assert!(matches!(ui.dialog, Some(Dialog::Crypt(_))));
    if !program.is_empty() {
        ui.paste(program);
    }
    ui
}

/// The program row `line` (zero-based) of the window: its number, the start
/// arrow and the instruction, up to the register bar.
fn program_row(frame: &Buffer, width: u16, line: u16) -> String {
    let x = left(width);
    text(frame, 4 + line, x + 1, x + 35)
}

/// The register column cell of row `line`: ` rax=00000000`00000000 `.
fn register_row(frame: &Buffer, width: u16, line: u16) -> String {
    let x = left(width);
    text(frame, 4 + line, x + 35, x + 59)
}

/// The row of the start arrow among the program rows.
fn arrow(frame: &Buffer, width: u16, rows: u16) -> Option<u16> {
    let x = left(width);
    (0..rows).find(|line| frame[(x + 4, 4 + line)].symbol() == "→")
}

fn register(name: &str, value: u64) -> String {
    format!(
        "│ {name:<3}={:08X}`{:08X} ",
        value >> 32,
        value & 0xFFFF_FFFF
    )
}

/// The label of footer slot `slot` and its attribute, found by its number.
fn footer_slot(frame: &Buffer, width: u16, height: u16, slot: u16) -> Option<(String, u8)> {
    let y = height - 1;
    let row = text(frame, y, 0, width);
    let number = format!("{slot:>2}");
    let at = row.find(&number)? as u16 + 2;
    let label: String = row[usize::from(at)..]
        .chars()
        .take_while(|ch| ch.is_ascii_alphabetic())
        .collect();
    Some((label, attribute(frame, at, y)))
}

/// F11 runs the instruction at the arrow on the registers only, at 80
/// columns too. The six presses of the HIEW replay at offset 1 leave the
/// bytes, the cursor and the edit transaction as they were; Escape keeps
/// the registers and the arrow, and F7 then continues from the arrow.
#[test]
fn trace_steps_the_registers_and_the_arrow_at_80x25_and_100x35() {
    for (width, height) in SIZES {
        let mut ui = cryset(1, "add bl,1\nxor al,55\nloop 2");
        let (frame, _) = draw(&mut ui, width, height);
        assert_eq!(
            program_row(&frame, width, 0),
            format!("  1→add bl,1{}", " ".repeat(22))
        );
        assert_eq!(program_row(&frame, width, 1).trim_end(), "  2 xor al,55");
        assert_eq!(program_row(&frame, width, 2).trim_end(), "  3 loop 2");
        // RAX, RBX and the arrow after each F11, as HIEW showed them.
        for (rax, rbx, line) in [
            (0, 1, 1),
            (0x55, 1, 2),
            (0x55, 1, 1),
            (0, 1, 2),
            (0, 1, 1),
            (0x55, 1, 2),
        ] {
            key(&mut ui, KeyCode::F(11));
            let (frame, caret) = draw(&mut ui, width, height);
            assert!(!caret);
            assert_eq!(arrow(&frame, width, 4), Some(line), "{width}");
            assert_eq!(register_row(&frame, width, 0), register("rax", rax));
            assert_eq!(register_row(&frame, width, 1), register("rbx", rbx));
            assert_eq!(register_row(&frame, width, 2), register("rcx", 0));
        }
        let fixture: Vec<u8> = (0..32).collect();
        assert_eq!(bytes(&mut ui), fixture);
        assert!(!ui.editor.document().is_dirty());
        assert_eq!(ui.editor.cursor(), FileOffset::new(1));

        key(&mut ui, KeyCode::Esc);
        assert!(ui.dialog.is_none());
        control(&mut ui, KeyCode::F(7));
        let (frame, _) = draw(&mut ui, width, height);
        assert_eq!(arrow(&frame, width, 4), Some(2));
        assert_eq!(register_row(&frame, width, 0), register("rax", 0x55));
        key(&mut ui, KeyCode::Esc);

        // F7 loads 01 at the cursor, runs LOOP 2 at the arrow and stores it.
        key(&mut ui, KeyCode::F(7));
        let finished = ui.editor.advance_transform().unwrap();
        ui.report_transform_progress(Ok(finished));
        key(&mut ui, KeyCode::Enter);
        assert!(ui.dialog.is_none());
        assert_eq!(bytes(&mut ui), fixture);
        assert_eq!(ui.editor.cursor(), FileOffset::new(2));
        control(&mut ui, KeyCode::F(7));
        let (frame, _) = draw(&mut ui, width, height);
        assert_eq!(arrow(&frame, width, 4), Some(1));
        assert_eq!(register_row(&frame, width, 0), register("rax", 1));
        assert_eq!(register_row(&frame, width, 1), register("rbx", 1));
    }
}

/// HIEW draws `11Trace` at 100 columns: gray (37h) with an empty program and
/// black (30h) with one. At 80 columns the bar keeps ten slots. With an empty
/// program F11 does nothing.
#[test]
fn trace_label_follows_the_program_at_100_columns() {
    for (width, height) in SIZES {
        let mut ui = cryset(0, "");
        let (empty, _) = draw(&mut ui, width, height);
        key(&mut ui, KeyCode::F(11));
        let (after, _) = draw(&mut ui, width, height);
        assert_eq!(empty, after);
        assert_eq!(arrow(&after, width, 1), Some(0));
        ui.paste("; only a comment");
        let (comment, _) = draw(&mut ui, width, height);
        ui.paste("xor al,55");
        let (program, _) = draw(&mut ui, width, height);
        if width == 80 {
            for frame in [&empty, &program] {
                assert_eq!(
                    text(frame, height - 1, 0, width),
                    " 1Help   2Size   3Direct 4Clear  5ClrReg 6GoErr  7Exit   8       9Store 10Load  "
                );
            }
            continue;
        }
        let trace = |frame: &Buffer| footer_slot(frame, width, height, 11);
        assert_eq!(trace(&empty), Some(("Trace".to_owned(), 0x37)));
        assert_eq!(trace(&comment), Some(("Trace".to_owned(), 0x37)));
        assert_eq!(trace(&program), Some(("Trace".to_owned(), 0x30)));
        assert_eq!(
            footer_slot(&program, width, height, 12),
            Some((String::new(), 0x37))
        );
        // The instruction field has only F1 Help.
        key(&mut ui, KeyCode::Enter);
        let (field, caret) = draw(&mut ui, width, height);
        assert!(caret);
        assert_eq!(trace(&field), Some((String::new(), 0x37)));
    }
}

/// Plus and Minus, on the keypad or typed, move the arrow one instruction
/// and stop at the first and the last. They leave the selected line and do
/// not open the field. Blank and comment lines hold no instruction, so the
/// arrow passes them, and LOOP 2 goes to the second instruction.
#[test]
fn plus_and_minus_move_the_start_line_at_80x25_and_100x35() {
    let plus = KeyEvent::new(KeyCode::Char('+'), KeyModifiers::NONE);
    let typed_plus = KeyEvent::new(KeyCode::Char('+'), KeyModifiers::SHIFT);
    let minus = KeyEvent::new(KeyCode::Char('-'), KeyModifiers::NONE);
    for (width, height) in SIZES {
        let mut ui = cryset(0, "add bl,1\nxor al,55\nloop 2");
        key(&mut ui, KeyCode::Up);
        let selected = |frame: &Buffer| {
            let x = left(width);
            (0..4)
                .find(|line| attribute(frame, x + 2, 4 + line) == 0x3F)
                .unwrap()
        };
        let mut arrows = Vec::new();
        for event in [plus, typed_plus, plus, plus, minus, minus, minus, minus] {
            ui.key(event);
            let (frame, caret) = draw(&mut ui, width, height);
            assert!(!caret);
            assert_eq!(selected(&frame), 2);
            arrows.push(arrow(&frame, width, 4).unwrap());
        }
        assert_eq!(arrows, [1, 2, 2, 2, 1, 0, 0, 0]);
        // From line 2 F11 runs XOR AL,55 without loading the unit.
        ui.key(plus);
        key(&mut ui, KeyCode::F(11));
        let (frame, _) = draw(&mut ui, width, height);
        assert_eq!(arrow(&frame, width, 4), Some(2));
        assert_eq!(register_row(&frame, width, 0), register("rax", 0x55));
        // In the field they are characters.
        key(&mut ui, KeyCode::Enter);
        ui.key(plus);
        ui.key(minus);
        assert!(screen(&mut ui, width, height).contains("║ loop 2+-░"));
        key(&mut ui, KeyCode::Esc);

        let source = "; counter\nadd bl,1\n\nxor al,55 ; mask\nloop 2";
        let mut ui = cryset(0, source);
        let mut arrows = Vec::new();
        for event in [plus, plus, plus, minus, minus, minus] {
            ui.key(event);
            arrows.push(arrow(&draw(&mut ui, width, height).0, width, 6).unwrap());
        }
        assert_eq!(arrows, [3, 4, 4, 3, 1, 1]);
        ui.key(plus);
        ui.key(plus);
        key(&mut ui, KeyCode::F(11));
        let (frame, _) = draw(&mut ui, width, height);
        assert_eq!(arrow(&frame, width, 6), Some(3));
        // The gutter numbers instructions as LOOP does (CRY-01).
        let rows: Vec<_> = (0..6)
            .map(|line| program_row(&frame, width, line).trim_end().to_owned())
            .collect();
        assert_eq!(
            rows,
            [
                "    ; counter",
                "  1 add bl,1",
                "",
                "  2→xor al,55 ; mask",
                "  3 loop 2",
                "  4",
            ]
        );
    }
}

/// HIEW keeps the arrow on its line when the program changes. After the
/// line under it is deleted, the arrow stays on the empty line, F11 does
/// nothing and Minus returns to the last instruction. Load clears the
/// registers and the arrow.
#[test]
fn the_start_line_survives_edits_and_load_resets_it() {
    for (width, height) in SIZES {
        let mut ui = cryset(0, "add bl,1\nxor al,55\nloop 2");
        key(&mut ui, KeyCode::F(11));
        let plus = KeyEvent::new(KeyCode::Char('+'), KeyModifiers::NONE);
        ui.key(plus);
        key(&mut ui, KeyCode::Home);
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Backspace);
        type_text(&mut ui, "2");
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Esc);
        let (frame, _) = draw(&mut ui, width, height);
        assert_eq!(program_row(&frame, width, 0).trim_end(), "  1 add bl,2");
        assert_eq!(arrow(&frame, width, 4), Some(2));
        key(&mut ui, KeyCode::End);
        key(&mut ui, KeyCode::Up);
        key(&mut ui, KeyCode::Delete);
        let (deleted, _) = draw(&mut ui, width, height);
        assert_eq!(program_row(&deleted, width, 2).trim_end(), "  3→");
        key(&mut ui, KeyCode::F(11));
        assert_eq!(draw(&mut ui, width, height).0, deleted);
        ui.key(KeyEvent::new(KeyCode::Char('-'), KeyModifiers::NONE));
        assert_eq!(arrow(&draw(&mut ui, width, height).0, width, 4), Some(1));
        assert_eq!(
            register_row(&draw(&mut ui, width, height).0, width, 1),
            register("rbx", 1)
        );

        ui.report_transform_load(Ok(TransformSource {
            source: "neg al\nloop 1".to_owned(),
            width: TransformWidth::Byte,
            direction: TransformDirection::Forward,
        }));
        let (frame, _) = draw(&mut ui, width, height);
        assert_eq!(program_row(&frame, width, 0).trim_end(), "  1→neg al");
        assert_eq!(register_row(&frame, width, 1), register("rbx", 0));
    }
}

/// A division by zero under Trace: HIEW's red `Division by 0` alert, 48 by 5
/// in the middle of the screen with a blank bar. The arrow and the registers
/// stay; the next key only closes the alert, and GoErr stays unavailable.
#[test]
fn trace_reports_a_division_by_zero_in_hiews_alert() {
    for (width, height) in SIZES {
        let mut ui = cryset(0, "mov bl,0\ndiv bl\nloop 1");
        key(&mut ui, KeyCode::F(11));
        key(&mut ui, KeyCode::F(11));
        let (frame, caret) = draw(&mut ui, width, height);
        assert!(!caret);
        let (x, y) = ((width - 48) / 2, (height - 5) / 2);
        assert_eq!(x, if width == 80 { 16 } else { 26 });
        for row in y..y + 5 {
            for column in x..x + 48 {
                if row == y && column >= x + 45 {
                    continue;
                }
                assert_eq!(attribute(&frame, column, row), 0x4E, "{column},{row}");
            }
        }
        assert_eq!(text(&frame, y, x + 45, x + 48), "[x]");
        assert_eq!(attribute(&frame, x + 45, y), 0x48);
        assert_eq!(
            text(&frame, y + 2, x + 2, x + 46),
            format!("║{:14}Division by 0{:15}║", "", "")
        );
        // Its shadow dims the gray window to 00h.
        for row in y + 1..y + 5 {
            assert_eq!(attribute(&frame, x + 48, row), 0x00, "{row}");
            assert_eq!(attribute(&frame, x + 49, row), 0x00, "{row}");
        }
        for column in x + 2..x + 50 {
            assert_eq!(attribute(&frame, column, y + 5), 0x00, "{column}");
        }
        for slot in [1, 7, 11] {
            if let Some((label, _)) = footer_slot(&frame, width, height, slot) {
                assert_eq!(label, "", "{slot}");
            }
        }
        assert_eq!(arrow(&frame, width, 3), Some(1));

        key(&mut ui, KeyCode::F(11));
        let (closed, _) = draw(&mut ui, width, height);
        assert!(!text(&closed, y + 2, 0, width).contains("Division by 0"));
        assert_eq!(arrow(&closed, width, 3), Some(1));
        assert_eq!(
            footer_slot(&closed, width, height, 6),
            Some(("GoErr".to_owned(), 0x37))
        );
        key(&mut ui, KeyCode::F(11));
        let (again, _) = draw(&mut ui, width, height);
        assert_eq!(again, frame);
        assert!(!ui.editor.document().is_dirty());
    }
}

/// Every slot of the bar is blank and drawn unavailable (37h).
fn assert_blank_bar(frame: &Buffer, width: u16, height: u16) {
    let slots = if width > 80 { 12 } else { 10 };
    for slot in 1..=slots {
        assert_eq!(
            footer_slot(frame, width, height, slot),
            Some((String::new(), 0x37)),
            "slot {slot} at {width}"
        );
    }
}

/// HIEW's red alert: 48 by 5 in the middle, 4Eh with `[x]` 48h, the message
/// centered and a 00h shadow two columns right and one row down.
fn assert_alert(frame: &Buffer, width: u16, height: u16, message: &str) {
    let (x, y) = ((width - 48) / 2, (height - 5) / 2);
    for row in y..y + 5 {
        for column in x..x + 48 {
            if row == y && column >= x + 45 {
                continue;
            }
            assert_eq!(attribute(frame, column, row), 0x4E, "{column},{row}");
        }
    }
    assert_eq!(text(frame, y, x + 45, x + 48), "[x]");
    assert_eq!(attribute(frame, x + 45, y), 0x48);
    let left = (42 - message.len()) / 2;
    let right = 42 - message.len() - left;
    assert_eq!(
        text(frame, y + 2, x + 2, x + 46),
        format!("║{:left$}{message}{:right$}║", "", "")
    );
    for row in y + 1..y + 5 {
        assert_eq!(attribute(frame, x + 48, row), 0x00, "{row}");
        assert_eq!(attribute(frame, x + 49, row), 0x00, "{row}");
    }
    for column in x + 2..x + 50 {
        assert_eq!(attribute(frame, column, y + 5), 0x00, "{column}");
    }
    assert_blank_bar(frame, width, height);
}

/// Enter checks the line as HIEW 8.63 does. `foo` and `loop 0` raise the red
/// `Illegal instruction` alert over the field; the next key only closes it,
/// and the field keeps its text. Blank and comment lines are valid (CRY-01).
#[test]
fn enter_refuses_an_illegal_instruction_with_hiews_alert() {
    for (width, height) in SIZES {
        let mut ui = cryset(0, "");
        key(&mut ui, KeyCode::Enter);
        for wrong in ["foo", "loop 0", "mov al,[bx]"] {
            type_text(&mut ui, wrong);
            key(&mut ui, KeyCode::Enter);
            let (frame, caret) = draw(&mut ui, width, height);
            assert!(!caret);
            assert_alert(&frame, width, height, "Illegal instruction");
            key(&mut ui, KeyCode::Esc);
            let (field, caret) = draw(&mut ui, width, height);
            assert!(caret, "{wrong}");
            assert!(
                screen(&mut ui, width, height).contains(&format!("║ {wrong}░")),
                "{wrong}"
            );
            assert_eq!(program_row(&field, width, 0).trim_end(), "  1→");
            for _ in 0..wrong.len() {
                key(&mut ui, KeyCode::Backspace);
            }
        }
        // A comment, an instruction with a comment and a blank line pass.
        for line in ["; note", "add bl,1 ; inc"] {
            type_text(&mut ui, line);
            key(&mut ui, KeyCode::Enter);
            assert!(ui.has_input_caret(), "{line}");
        }
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::Home);
        key(&mut ui, KeyCode::Enter);
        for _ in 0.."; note".len() {
            key(&mut ui, KeyCode::Backspace);
        }
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::Esc);
        let (frame, _) = draw(&mut ui, width, height);
        let rows: Vec<_> = (0..3)
            .map(|line| program_row(&frame, width, line).trim_end().to_owned())
            .collect();
        assert_eq!(rows, ["", "  1→add bl,1 ; inc", "  2"]);
        assert_eq!(bytes(&mut ui), (0..32).collect::<Vec<u8>>());
        assert!(!ui.editor.document().is_dirty());
    }
}

/// HIEW's Insert adds an empty line after the selected one at once and edits
/// it; Enter stores it and closes the field. The blank line has no number and
/// no error count (CRY-01), so the arrow stays on its instruction until the
/// line holds one.
#[test]
fn insert_adds_an_empty_line_and_enter_closes_its_field() {
    for (width, height) in SIZES {
        let mut ui = cryset(0, "add bl,1\nxor al,55\nloop 2");
        ui.key(KeyEvent::new(KeyCode::Char('+'), KeyModifiers::NONE));
        key(&mut ui, KeyCode::Home);
        // A Mac keyboard has no Insert key: Ctrl+B does the same (CRY-02).
        if width == 80 {
            key(&mut ui, KeyCode::Insert);
        } else {
            control(&mut ui, KeyCode::Char('b'));
        }
        let (frame, caret) = draw(&mut ui, width, height);
        assert!(caret);
        let rows = |frame: &Buffer| {
            (0..5)
                .map(|line| program_row(frame, width, line).trim_end().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            rows(&frame),
            ["  1 add bl,1", "", "  2→xor al,55", "  3 loop 2", "  4"]
        );
        assert!(screen(&mut ui, width, height).contains("║ ░░░"));
        // HIEW shows `Errors: 1` under R15 here; a blank line is valid.
        assert!(
            register_row(&frame, width, 16)
                .trim_start_matches('│')
                .trim()
                .is_empty()
        );
        assert_eq!(
            footer_slot(&frame, width, height, 1),
            Some(("Help".to_owned(), 0x30))
        );

        type_text(&mut ui, "mov cl,1");
        key(&mut ui, KeyCode::Enter);
        let (frame, caret) = draw(&mut ui, width, height);
        assert!(!caret);
        assert_eq!(
            rows(&frame),
            [
                "  1 add bl,1",
                "  2→mov cl,1",
                "  3 xor al,55",
                "  4 loop 2",
                "  5"
            ]
        );
        assert_eq!(attribute(&frame, left(width) + 2, 5), 0x3F);
        key(&mut ui, KeyCode::F(11));
        let (frame, _) = draw(&mut ui, width, height);
        assert_eq!(register_row(&frame, width, 2), register("rcx", 1));
        assert_eq!(arrow(&frame, width, 5), Some(2));

        // Escape keeps the inserted blank line.
        key(&mut ui, KeyCode::Insert);
        key(&mut ui, KeyCode::Esc);
        assert!(ui.dialog.is_some());
        let (frame, _) = draw(&mut ui, width, height);
        assert_eq!(program_row(&frame, width, 2).trim_end(), "");
        assert_eq!(program_row(&frame, width, 3).trim_end(), "  3→xor al,55");
        assert!(!ui.editor.document().is_dirty());
    }
}

/// HIEW 8.63 leaves the Shift, Ctrl or Alt layer of the last key on the
/// program list bar after the release, until the next key: after a typed `+`
/// and after Ctrl+F7. The Crypt window has no labels on those layers.
#[test]
fn the_bar_keeps_the_layer_of_the_last_key_until_the_next_key() {
    for (width, height) in SIZES {
        let fixture: Vec<u8> = (0..32).collect();
        let mut ui = ui(&fixture);
        key(&mut ui, KeyCode::F(3));
        ui.update_held_modifiers(KeyModifiers::CONTROL, true);
        control(&mut ui, KeyCode::F(7));
        ui.update_held_modifiers(KeyModifiers::NONE, false);
        let (opened, _) = draw(&mut ui, width, height);
        assert_blank_bar(&opened, width, height);
        ui.paste("add bl,1\nloop 1");
        key(&mut ui, KeyCode::Left);
        let (plain, _) = draw(&mut ui, width, height);
        assert_eq!(
            footer_slot(&plain, width, height, 2),
            Some(("Size".to_owned(), 0x30))
        );

        ui.update_held_modifiers(KeyModifiers::SHIFT, true);
        ui.key(KeyEvent::new(KeyCode::Char('+'), KeyModifiers::SHIFT));
        ui.update_held_modifiers(KeyModifiers::NONE, false);
        let (shifted, _) = draw(&mut ui, width, height);
        assert_eq!(arrow(&shifted, width, 3), Some(1));
        assert_blank_bar(&shifted, width, height);
        ui.key(KeyEvent::new(KeyCode::Char('-'), KeyModifiers::NONE));
        let (back, _) = draw(&mut ui, width, height);
        assert_eq!(arrow(&back, width, 3), Some(0));
        assert_eq!(
            text(&back, height - 1, 0, width),
            text(&plain, height - 1, 0, width)
        );
    }
}
