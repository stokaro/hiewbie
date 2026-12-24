//! HIEW 8.63's one-line prompts and Yes or No questions: the name prompt
//! (FK-13), the Insert count (FK-14), Truncate (FK-26), Delete block (FK-27)
//! and the print prompt (FK-28). The cells are the ones measured in HIEW 8.63
//! at 80x25 and 100x35; see `docs/evidence/hiew-8.63-windows-function-key-sweep.json`.

use super::*;
use hiewbie::file::ExportFormat;
use hiewbie_core::annotations::AnnotationValue;
use hiewbie_core::formats::FileRange;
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

/// A gray or red surface `width` by 5 at `left`,`top` with `[x]` in its top
/// right corner and a 03h shadow two columns right and one row down.
fn assert_surface(frame: &Buffer, left: u16, top: u16, width: u16, body: u8, close: u8) {
    let right = left + width;
    for y in top + 1..top + 5 {
        assert_attributes(frame, y, left, left + 2, body);
        assert_attributes(frame, y, right - 2, right, body);
        assert_attributes(frame, y, right, right + 2, 0x03);
    }
    assert_attributes(frame, top, left, right - 3, body);
    assert_eq!(text(frame, top, right - 3, right), "[x]");
    assert_attributes(frame, top, right - 3, right, close);
    assert_attributes(frame, top + 5, left + 2, right + 2, 0x03);
    assert_eq!(text(frame, top + 1, left + 2, left + 3), "╔");
    assert_eq!(text(frame, top + 3, right - 3, right - 2), "╝");
}

/// The function bar with every label blank (37h) except `shown` (30h). The
/// slots are found by their numbers: at 100 columns the twelve slots spread
/// over the window under BAR-01, where HIEW keeps eight cells each.
fn assert_footer(frame: &Buffer, width: u16, height: u16, shown: &[(u16, &str)]) {
    let y = height - 1;
    let row = text(frame, y, 0, width);
    let mut starts = Vec::new();
    let mut from = 0;
    for slot in 1..=if width > 80 { 12 } else { 10 } {
        let number = format!("{slot:>2}");
        let at = row[from..]
            .find(&number)
            .unwrap_or_else(|| panic!("slot {slot} in {row:?}"))
            + from;
        starts.push(at as u16);
        from = at + number.len();
    }
    if width == 80 {
        assert_eq!(starts, (0..10).map(|slot| slot * 8).collect::<Vec<_>>());
    }
    starts.push(width);
    for (index, pair) in starts.windows(2).enumerate() {
        let slot = index as u16 + 1;
        let (left, right) = (pair[0], pair[1]);
        assert_attributes(frame, y, left, left + 2, 0x07);
        let label = shown
            .iter()
            .find(|(shown, _)| *shown == slot)
            .map_or("", |(_, label)| *label);
        assert_eq!(
            text(frame, y, left + 2, right).trim_end(),
            label,
            "slot {slot}"
        );
        let style = if label.is_empty() { 0x37 } else { 0x30 };
        assert_attributes(frame, y, left + 2, right, style);
    }
}

fn shifted(ui: &mut Ui<MemorySource>, function: u8) -> UiAction {
    ui.key(KeyEvent::new(KeyCode::F(function), KeyModifiers::SHIFT))
}

fn lines() -> Vec<u8> {
    (0..32)
        .flat_map(|line| {
            format!("Line {line:02} abcdefghijklmnopqrstuvwxyz 0123456789\r\n").into_bytes()
        })
        .collect()
}

/// The Truncate and Delete block questions: 44 by 3 yellow on red (4Eh), the
/// message centered, `(Y)es or (N)o ?` in the lower frame, `[x]` 48h, every
/// footer slot blank and no caret. F1, x and Enter keep the question.
fn assert_question(ui: &mut Ui<MemorySource>, width: u16, height: u16, message: &str) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert!(!terminal.backend().cursor_visible());
    let frame = terminal.backend().buffer().clone();
    let (left, top) = ((width - 48) / 2, (height - 5) / 2);
    assert_surface(&frame, left, top, 48, 0x4E, 0x48);
    let inset = (42 - message.len() as u16) / 2;
    assert_eq!(
        text(&frame, top + 2, left + 3, left + 45),
        format!(
            "{:inset$}{message:<rest$}",
            "",
            inset = inset.into(),
            rest = (42 - inset).into()
        )
    );
    assert_eq!(
        text(&frame, top + 3, left + 2, left + 46),
        "╚════════════ (Y)es or (N)o ? ═════════════╝"
    );
    assert_footer(&frame, width, height, &[]);
    for code in [KeyCode::F(1), KeyCode::Char('x'), KeyCode::Enter] {
        key(ui, code);
        assert!(matches!(ui.dialog, Some(Dialog::Resize(_))), "{code:?}");
    }
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.backend().buffer(), &frame);
}

#[test]
fn fk26_truncate_asks_hiews_yes_or_no_question_at_80x25_and_100x35() {
    let original = lines();
    for (width, height) in SIZES {
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::F(3));
        key(&mut ui, KeyCode::Right);
        key(&mut ui, KeyCode::Right);
        key(&mut ui, KeyCode::F(10));
        assert_question(&mut ui, width, height, "Truncate file");
        let generation = ui.editor.document().generation();
        key(&mut ui, KeyCode::Char('n'));
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.document().generation(), generation);
        assert_eq!(bytes(&mut ui), original);

        key(&mut ui, KeyCode::F(10));
        key(&mut ui, KeyCode::Esc);
        assert!(ui.dialog.is_none());
        assert_eq!(bytes(&mut ui), original);

        key(&mut ui, KeyCode::F(10));
        key(&mut ui, KeyCode::Char('y'));
        assert!(ui.dialog.is_none());
        assert_eq!(bytes(&mut ui), &original[..1]);
        assert!(ui.editor.is_editing());
        control(&mut ui, KeyCode::Char('z'));
        assert_eq!(bytes(&mut ui), original);
        control(&mut ui, KeyCode::Char('y'));
        assert_eq!(bytes(&mut ui), &original[..1]);
        key(&mut ui, KeyCode::Esc);
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn fk27_delete_block_asks_hiews_yes_or_no_question_at_80x25_and_100x35() {
    let original = lines();
    for (width, height) in SIZES {
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::Char('*'));
        key(&mut ui, KeyCode::Right);
        key(&mut ui, KeyCode::Right);
        key(&mut ui, KeyCode::Char('*'));
        shifted(&mut ui, 2);
        assert_question(&mut ui, width, height, "Delete block");
        key(&mut ui, KeyCode::Char('N'));
        assert!(ui.dialog.is_none());
        assert_eq!(bytes(&mut ui), original);

        shifted(&mut ui, 2);
        ui.key(KeyEvent::new(KeyCode::Char('Y'), KeyModifiers::SHIFT));
        assert!(ui.dialog.is_none());
        assert_eq!(bytes(&mut ui), &original[3..]);
        assert!(ui.editor.document().is_dirty());
        control(&mut ui, KeyCode::Char('z'));
        assert_eq!(bytes(&mut ui), original);
    }
}

/// `Insert`, a 22-cell shaded field holding 1 and `byte(s)` on one row of an
/// untitled 46 by 3 frame; the first digit replaces the 1 and later digits
/// overwrite. HIEW leaves every footer slot blank and ignores F1.
#[test]
fn fk14_insert_count_uses_hiews_one_line_prompt_at_80x25_and_100x35() {
    let original = lines();
    for (width, height) in SIZES {
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::Right);
        shifted(&mut ui, 3);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let frame = terminal.backend().buffer().clone();
        let (left, top) = ((width - 50) / 2, (height - 5) / 2);
        assert_surface(&frame, left, top, 50, 0x70, 0x78);
        assert_eq!(
            text(&frame, top + 1, left + 2, left + 48),
            format!("╔{}╗", "═".repeat(44))
        );
        let y = top + 2;
        assert_eq!(text(&frame, y, left + 3, left + 13), "   Insert ");
        assert_attributes(&frame, y, left + 3, left + 13, 0x70);
        assert_eq!(
            text(&frame, y, left + 13, left + 35),
            format!("1{}", "░".repeat(21))
        );
        assert_attributes(&frame, y, left + 13, left + 35, 0x3F);
        assert_eq!(text(&frame, y, left + 35, left + 47), " byte(s)    ");
        assert_attributes(&frame, y, left + 35, left + 47, 0x70);
        assert!(terminal.backend().cursor_visible());
        terminal
            .backend_mut()
            .assert_cursor_position((left + 14, y));
        assert_footer(&frame, width, height, &[]);

        for slot in [1, 2, 3, 8, 9, 10] {
            assert_eq!(key(&mut ui, KeyCode::F(slot)), UiAction::Continue);
        }
        control(&mut ui, KeyCode::Char('g'));
        terminal.draw(|frame| ui.render(frame)).unwrap();
        assert_eq!(terminal.backend().buffer(), &frame);

        key(&mut ui, KeyCode::Char('2'));
        key(&mut ui, KeyCode::Left);
        key(&mut ui, KeyCode::Char('3'));
        terminal.draw(|frame| ui.render(frame)).unwrap();
        assert_eq!(
            text(terminal.backend().buffer(), y, left + 13, left + 35),
            format!("3{}", "░".repeat(21))
        );
        terminal
            .backend_mut()
            .assert_cursor_position((left + 14, y));
        key(&mut ui, KeyCode::Enter);
        assert!(ui.dialog.is_none());
        let mut expected = original.clone();
        expected.splice(1..1, [0; 3]);
        assert_eq!(bytes(&mut ui), expected);
        assert!(ui.editor.is_editing());
        key(&mut ui, KeyCode::Esc);
        assert_eq!(bytes(&mut ui), original);

        shifted(&mut ui, 3);
        key(&mut ui, KeyCode::Esc);
        assert!(ui.dialog.is_none());
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

/// `Name at offset` and the cursor offset centered in the top frame of a
/// prompt ten columns narrower than the screen, a shaded field with one
/// blank cell on each side and every footer slot blank. F1 and F2 do nothing.
#[test]
fn fk13_name_prompt_uses_hiews_title_field_and_footer_at_80x25_and_100x35() {
    for (width, height) in SIZES {
        let mut ui = ui(&lines());
        for _ in 0..0x12 {
            key(&mut ui, KeyCode::Right);
        }
        shifted(&mut ui, 12);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let frame = terminal.backend().buffer().clone();
        let (left, top) = (5, (height - 5) / 2);
        let right = width - 5;
        assert_surface(&frame, left, top, width - 10, 0x70, 0x78);
        let inner = usize::from(width - 16);
        let title = " Name at offset 00000012 ";
        let before = (inner - title.chars().count()) / 2;
        assert_eq!(
            text(&frame, top + 1, left + 2, right - 2),
            format!(
                "╔{}{title}{}╗",
                "═".repeat(before),
                "═".repeat(inner - before - title.chars().count())
            )
        );
        assert_eq!(
            text(&frame, top + 3, left + 2, right - 2),
            format!("╚{}╝", "═".repeat(inner))
        );
        let y = top + 2;
        assert_attributes(&frame, y, left, left + 4, 0x70);
        assert_eq!(
            text(&frame, y, left + 4, right - 4),
            "░".repeat(usize::from(width - 18))
        );
        assert_attributes(&frame, y, left + 4, right - 4, 0x3F);
        assert_attributes(&frame, y, right - 4, right, 0x70);
        terminal.backend_mut().assert_cursor_position((left + 4, y));
        assert_footer(&frame, width, height, &[]);

        for code in [KeyCode::F(1), KeyCode::F(2)] {
            key(&mut ui, code);
            terminal.draw(|frame| ui.render(frame)).unwrap();
            assert_eq!(terminal.backend().buffer(), &frame, "{code:?}");
        }
        type_text(&mut ui, "abc");
        terminal.draw(|frame| ui.render(frame)).unwrap();
        terminal.backend_mut().assert_cursor_position((left + 7, y));
        key(&mut ui, KeyCode::Enter);
        assert!(ui.dialog.is_none());
        let entries = ui.editor.annotations().entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].anchor.address, 0x12);
        assert!(matches!(&entries[0].value, AnnotationValue::Name(name) if name.as_str() == "abc"));
        assert_eq!(bytes(&mut ui), lines());
    }
}

/// The prompts for a name and a comment show the address as the title of the
/// view does: mapped in an image, and the file offset after Alt+F1.
#[test]
fn name_and_comment_prompts_show_the_address_of_the_view() {
    use super::code_names::named_dll;

    let names = ["Start", "Alpha", "Zeta", "Last", "gCounter", "NoFileBytes"];
    let image = named_dll(false, &[0xc3], names);
    for (width, height) in SIZES {
        for (open, word) in [
            (KeyEvent::new(KeyCode::F(12), KeyModifiers::SHIFT), "Name"),
            (
                KeyEvent::new(KeyCode::Char(';'), KeyModifiers::NONE),
                "Comment",
            ),
        ] {
            for mode in [ViewMode::Hex, ViewMode::Code] {
                let mut ui = ui(&image);
                ui.dispatch(Command::SetMode(mode));
                ui.dispatch(Command::Goto(FileOffset::new(0x210)));
                for address in [".00401010", "00000210"] {
                    let title = screen(&mut ui, width, height);
                    assert!(title.lines().next().unwrap().contains(address), "{title}");
                    ui.key(open);
                    let prompt = screen(&mut ui, width, height);
                    let expected = format!("═ {word} at offset {address} ═");
                    assert!(prompt.contains(&expected), "{expected}: {prompt}");
                    key(&mut ui, KeyCode::Esc);
                    ui.key(KeyEvent::new(KeyCode::F(1), KeyModifiers::ALT));
                }
            }
        }
    }
}

/// The clipboard choice in the title, the working directory in the lower
/// frame, a 62-cell shaded field and F9 Files as the only footer label.
#[test]
fn fk28_print_prompt_uses_hiews_file_name_prompt_at_80x25_and_100x35() {
    let directory = escaped_text(&std::env::current_dir().unwrap().to_string_lossy());
    for (width, height) in SIZES {
        let mut ui = ui(&lines());
        key(&mut ui, KeyCode::Char('*'));
        key(&mut ui, KeyCode::Right);
        key(&mut ui, KeyCode::Right);
        key(&mut ui, KeyCode::Char('*'));
        shifted(&mut ui, 4);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let frame = terminal.backend().buffer().clone();
        let (left, top) = ((width - 70) / 2, (height - 5) / 2);
        assert_surface(&frame, left, top, 70, 0x70, 0x78);
        assert_eq!(
            text(&frame, top + 1, left + 2, left + 68),
            "╔═══════════ Enter filename, '*' = save to clipboard ════════════╗"
        );
        let shown = render::visible_tail(&directory, 64);
        let before = (64 - shown.chars().count()) / 2;
        assert_eq!(
            text(&frame, top + 3, left + 3, left + 67).trim_matches('═'),
            shown
        );
        assert_eq!(
            text(&frame, top + 3, left + 3 + before as u16, left + 67),
            format!("{shown}{}", "═".repeat(64 - before - shown.chars().count()))
        );
        let y = top + 2;
        assert_attributes(&frame, y, left, left + 4, 0x70);
        assert_eq!(text(&frame, y, left + 4, left + 66), "░".repeat(62));
        assert_attributes(&frame, y, left + 4, left + 66, 0x3F);
        assert_attributes(&frame, y, left + 66, left + 70, 0x70);
        terminal.backend_mut().assert_cursor_position((left + 4, y));
        assert_footer(&frame, width, height, &[(9, "Files")]);

        key(&mut ui, KeyCode::F(1));
        terminal.draw(|frame| ui.render(frame)).unwrap();
        assert_eq!(terminal.backend().buffer(), &frame);
        assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::BrowseBlockOutput);
        if let Some(Dialog::BlockWrite(dialog)) = &mut ui.dialog {
            dialog.finish_output_choice(None);
        }

        type_text(&mut ui, "*");
        let UiAction::ExportBlock(request) = key(&mut ui, KeyCode::Enter) else {
            panic!("the print prompt did not request an export");
        };
        assert!(request.clipboard);
        assert_eq!(request.format, ExportFormat::PrintHex);
        assert_eq!(
            request.range,
            FileRange {
                offset: FileOffset::new(0),
                len: 3
            }
        );
        ui.report_block_copy(Ok(Copied::Clipboard));
        assert!(ui.dialog.is_none());
        assert!(screen(&mut ui, width, height).contains("Block copied to the clipboard"));
        assert_eq!(bytes(&mut ui), lines());
        assert!(!ui.editor.document().is_dirty());
    }
}
