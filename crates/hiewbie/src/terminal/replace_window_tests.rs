//! Ctrl+F3 opens HIEW 8.63's Search window with a replacement part (FK-10).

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

/// The console attribute of a cell, as HIEW's screen buffer stores it.
pub(super) fn attribute(frame: &Buffer, x: u16, y: u16) -> u8 {
    let cell = &frame[(x, y)];
    let index = |color: Color| {
        PALETTE
            .iter()
            .position(|known| *known == color)
            .unwrap_or_else(|| panic!("{color:?} at {x},{y}")) as u8
    };
    index(cell.bg) << 4 | index(cell.fg)
}

pub(super) fn text(frame: &Buffer, y: u16, from: u16, to: u16) -> String {
    (from..to).map(|x| frame[(x, y)].symbol()).collect()
}

pub(super) fn lines() -> Vec<u8> {
    (0..32)
        .flat_map(|line| {
            format!("Line {line:02} abcdefghijklmnopqrstuvwxyz 0123456789\r\n").into_bytes()
        })
        .collect()
}

fn hex_view() -> Ui<MemorySource> {
    let mut app = ui(&lines());
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app
}

fn text_view() -> Ui<MemorySource> {
    let mut app = ui(&lines());
    app.dispatch(Command::SetMode(ViewMode::Text));
    app
}

/// Renders the frame and returns the cells and the input caret.
pub(super) fn draw<S: ByteSource>(
    app: &mut Ui<S>,
    width: u16,
    height: u16,
) -> (Buffer, Option<(u16, u16)>) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let caret = app.has_input_caret().then(|| {
        let position = terminal.get_cursor_position().unwrap();
        (position.x, position.y)
    });
    (terminal.backend().buffer().clone(), caret)
}

/// The window corners measured in HIEW 8.63: the 74x11 surface and its 70x9
/// frame at 8,5 for 80x25 and 13,15 for 100x35 (row, column).
struct Window {
    left: u16,
    top: u16,
}

impl Window {
    fn at(width: u16) -> Self {
        if width == 80 {
            Self { left: 5, top: 8 }
        } else {
            Self { left: 15, top: 13 }
        }
    }

    fn right(&self) -> u16 {
        self.left + 69
    }

    fn bottom(&self) -> u16 {
        self.top + 8
    }

    /// The first column of every field.
    fn field(&self) -> u16 {
        self.left + 9
    }
}

/// Ctrl+F3 in Hex opens HIEW's Search window with a replacement part:
/// the Search title, Text and Hex fields, the `Replace` separator, the
/// replacement fields, a 78h close glyph, a 03h shadow, the Search footer,
/// and the caret in the search Hex field.
#[test]
fn fk_10_ctrl_f3_opens_the_hiew_replace_window_at_80x25_and_100x35() {
    for (width, height) in [(80_u16, 25_u16), (100, 35)] {
        let mut app = hex_view();
        control(&mut app, KeyCode::F(3));
        let window = Window::at(width);
        let (frame, caret) = draw(&mut app, width, height);
        assert_eq!(caret, Some((window.field(), window.top + 3)));

        type_text(&mut app, "4C");
        let (frame_typed, _) = draw(&mut app, width, height);
        let (left, right, top, bottom) = (window.left, window.right(), window.top, window.bottom());
        let rows = [
            (top, "╔══[Forward •File •Case  •UTF8]".to_owned()),
            (top + 1, format!("║  Text: {}", "░".repeat(20))),
            (top + 3, format!("║   Hex: {}║", "░".repeat(60))),
            (
                top + 4,
                format!("║ {} Replace {} ║", "─".repeat(29), "─".repeat(28)),
            ),
            (top + 5, format!("║  Text: {}", "░".repeat(20))),
            (top + 7, format!("║   Hex: {}║", "░".repeat(60))),
            (bottom, format!("╚{}╝", "═".repeat(68))),
        ];
        for (y, expected) in rows {
            let width = expected.chars().count() as u16;
            assert_eq!(text(&frame, y, left, left + width), expected, "row {y}");
        }
        assert_eq!(text(&frame, top, right, right + 1), "╗");
        assert_eq!(text(&frame, top - 1, right, right + 3), "[x]");
        assert_eq!(text(&frame_typed, top + 1, left, left + 12), "║  Text: L░░");
        assert_eq!(
            text(&frame_typed, top + 3, left, left + 13),
            "║   Hex: 4C ░"
        );

        // The surface extends two columns and one row past the frame; the
        // shadow covers two columns right of it and the row below it.
        for y in top - 1..=bottom + 2 {
            for x in left - 2..=right + 4 {
                let surface = y <= bottom + 1 && x <= right + 2;
                let expected = if y == top - 1 && (right..=right + 2).contains(&x) {
                    0x78
                } else if y == top + 3 && (window.field()..right).contains(&x) {
                    0x3F
                } else if surface {
                    0x70
                } else if (x > right + 2 && y >= top) || (y == bottom + 2 && x >= left) {
                    0x03
                } else {
                    continue;
                };
                assert_eq!(
                    attribute(&frame, x, y),
                    expected,
                    "{width}x{height} at {x},{y}"
                );
            }
        }
    }

    // The footer of HIEW's Search window at 80x25: 30h for available keys
    // and 37h for the blank or unavailable ones.
    let mut app = hex_view();
    control(&mut app, KeyCode::F(3));
    let (frame, _) = draw(&mut app, 80, 25);
    assert_eq!(
        text(&frame, 24, 0, 80),
        " 1Help   2Direct 3       4Area   5GoLast 6Utf16  7Asm    8       9      10      "
    );
    for (x, expected) in [
        (2, 0x30),
        (10, 0x30),
        (18, 0x37),
        (26, 0x30),
        (34, 0x37),
        // The encoding of typed text, where HIEW has a gray Even (H01-09).
        (42, 0x30),
        (50, 0x30),
        (58, 0x37),
        (66, 0x37),
        (74, 0x37),
    ] {
        assert_eq!(attribute(&frame, x, 24), expected, "footer at {x}");
    }
}

/// Both parts use the encoding that F6 selects, in Hex as in Search.
#[test]
fn f6_takes_both_parts_of_a_replacement_as_utf16() {
    let wide = |text: &str| {
        text.encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>()
    };
    let mut source = vec![0; 64];
    source[0x10..0x1A].copy_from_slice(&wide("Hello"));
    source[0x21..0x2B].copy_from_slice(&wide("Hello"));
    let mut app = ui(&source);
    control(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::F(6));
    type_text(&mut app, "hello");
    key(&mut app, KeyCode::Enter);
    type_text(&mut app, "World");
    let window = screen(&mut app, 80, 25);
    assert!(
        window.contains("Hex: 57 00 6F 00 72 00 6C 00 64 00"),
        "{window}"
    );
    key(&mut app, KeyCode::Enter);
    app.advance_search();
    key(&mut app, KeyCode::Char('a'));
    while app.editor.is_searching() {
        app.advance_search();
    }
    source[0x10..0x1A].copy_from_slice(&wide("World"));
    source[0x21..0x2B].copy_from_slice(&wide("World"));
    assert_eq!(bytes(&mut app), source);
}

/// Enter moves the caret to the same field of the replacement part, which
/// then owns Tab, Up and Down; Esc closes the whole window unchanged. Text
/// starts in the Text field with HIEW's `noCase` title.
#[test]
fn fk_10_enter_moves_to_the_replacement_part_and_escape_closes_the_window() {
    let mut app = hex_view();
    control(&mut app, KeyCode::F(3));
    type_text(&mut app, "4C");
    assert_eq!(key(&mut app, KeyCode::Enter), UiAction::Continue);
    let (frame, caret) = draw(&mut app, 80, 25);
    assert_eq!(caret, Some((14, 15)));
    assert_eq!(text(&frame, 11, 5, 13), "║   Hex:");
    assert_eq!(text(&frame, 11, 14, 17), "4C ");
    for x in 14..74 {
        assert_eq!(attribute(&frame, x, 11), 0x70, "search Hex at {x}");
        assert_eq!(attribute(&frame, x, 15), 0x3F, "replacement Hex at {x}");
    }

    key(&mut app, KeyCode::Up);
    let (frame, caret) = draw(&mut app, 80, 25);
    assert_eq!(caret, Some((14, 13)));
    assert_eq!(text(&frame, 8, 5, 36), "╔══[Forward •File •noCase•UTF8]");
    type_text(&mut app, "x");
    key(&mut app, KeyCode::Tab);
    let (frame, caret) = draw(&mut app, 80, 25);
    assert_eq!(caret, Some((17, 15)));
    assert_eq!(text(&frame, 13, 14, 16), "x░");
    assert_eq!(text(&frame, 15, 14, 17), "78 ");
    assert_eq!(text(&frame, 8, 5, 36), "╔══[Forward •File •Case  •UTF8]");

    assert_eq!(key(&mut app, KeyCode::Esc), UiAction::Continue);
    assert!(app.dialog.is_none());
    assert_eq!(bytes(&mut app), lines());
    assert!(!app.editor.is_editing());
    assert!(!app.editor.document().is_dirty());

    let mut app = text_view();
    control(&mut app, KeyCode::F(3));
    let (frame, caret) = draw(&mut app, 80, 25);
    assert_eq!(caret, Some((14, 9)));
    assert_eq!(text(&frame, 8, 5, 36), "╔══[Forward •File •noCase•Even]");
    type_text(&mut app, "L");
    key(&mut app, KeyCode::Enter);
    assert_eq!(draw(&mut app, 80, 25).1, Some((14, 13)));
}

/// HIEW closes the window on Enter without a search pattern and ignores
/// Enter while the replacement is empty. A replacement has no byte masks.
#[test]
fn fk_10_enter_without_a_pattern_or_replacement_and_masks_follow_hiew() {
    let mut app = hex_view();
    control(&mut app, KeyCode::F(3));
    assert_eq!(key(&mut app, KeyCode::Enter), UiAction::Continue);
    assert!(app.dialog.is_none());

    control(&mut app, KeyCode::F(3));
    type_text(&mut app, "4C");
    key(&mut app, KeyCode::Enter);
    assert_eq!(key(&mut app, KeyCode::Enter), UiAction::Continue);
    assert_eq!(draw(&mut app, 80, 25).1, Some((14, 15)));

    type_text(&mut app, "??");
    assert_eq!(key(&mut app, KeyCode::Enter), UiAction::Continue);
    let (frame, _) = draw(&mut app, 80, 25);
    assert!(
        text(&frame, 14, 6, 74).contains("Replacement bytes cannot contain ?? masks"),
        "{}",
        text(&frame, 14, 6, 74)
    );
    assert!(matches!(app.dialog, Some(Dialog::Search(_))));
    assert_eq!(bytes(&mut app), lines());
    assert!(!app.editor.document().is_dirty());
}

/// F1 opens HIEW's [FindEdit] Help for the window. As in HIEW, slots 3 and
/// 10 stay blank in every field: F3 Case and F10 Files belong to F7 Search.
#[test]
fn fk_10_footer_and_help_follow_the_search_window() {
    let mut app = hex_view();
    control(&mut app, KeyCode::F(3));
    for (index, step) in ["", "\t", "L\r", "\t"].into_iter().enumerate() {
        for character in step.chars() {
            match character {
                '\t' => key(&mut app, KeyCode::Tab),
                '\r' => key(&mut app, KeyCode::Enter),
                _ => key(&mut app, KeyCode::Char(character)),
            };
        }
        let footer = screen(&mut app, 80, 25);
        let footer = footer.lines().last().unwrap();
        assert_eq!(&footer[17..25], "3       ", "{footer}");
        // F9 Review appears in the replacement part (FK-52).
        let slot = if index < 2 {
            " 9      10"
        } else {
            " 9Review10"
        };
        assert!(footer.trim_end().ends_with(slot), "{footer}");
        key(&mut app, KeyCode::F(3));
        key(&mut app, KeyCode::F(10));
        assert!(matches!(app.dialog, Some(Dialog::Search(_))));
    }

    key(&mut app, KeyCode::F(1));
    let help = screen(&mut app, 80, 25);
    assert!(help.contains("[FindEdit]"), "{help}");
    assert!(help.contains("Move to the replacement"), "{help}");
    key(&mut app, KeyCode::Esc);
    assert_eq!(draw(&mut app, 80, 25).1, Some((14, 15)));
}

/// F7 in the replacement part opens the assembler where HIEW does and
/// appends the instruction bytes to the replacement.
#[test]
fn fk_10_assembler_appends_to_the_part_with_the_caret() {
    for (width, height, frame_top) in [(80_u16, 25_u16, 15_u16), (100, 35, 20)] {
        let mut app = hex_view();
        control(&mut app, KeyCode::F(3));
        type_text(&mut app, "4C");
        key(&mut app, KeyCode::Enter);
        key(&mut app, KeyCode::F(7));
        let (frame, _) = draw(&mut app, width, height);
        let left = (width - 72) / 2 + 2;
        assert_eq!(
            text(&frame, frame_top, left, left + 1),
            "╔",
            "{width}x{height}"
        );
        assert_eq!(text(&frame, frame_top + 2, left, left + 1), "╚");
        type_text(&mut app, "nop");
        key(&mut app, KeyCode::Enter);
        key(&mut app, KeyCode::Esc);
        let window = Window::at(width);
        let (frame, caret) = draw(&mut app, width, height);
        assert_eq!(caret, Some((window.field() + 3, window.top + 7)));
        assert_eq!(
            text(&frame, window.top + 7, window.field(), window.field() + 3),
            "90 "
        );
        assert_eq!(
            text(&frame, window.top + 3, window.field(), window.field() + 3),
            "4C "
        );
    }
}

/// Ctrl+F3, a Hex query, Enter, a Hex replacement and Enter feed hiewbie's
/// replacement review. F9 and Enter write the reviewed bytes, keep a
/// recovery copy, and leave the active document saved.
#[test]
fn fk52_f9_review_writes_the_reviewed_bytes_and_saves_the_document() {
    use hiewbie::file::multi_search::{FileSet, ScanState};
    use std::sync::atomic::AtomicBool;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("lines.txt");
    let original = b"Line 00 abc\r\nLine 01 abc\r\n";
    std::fs::write(&path, original).unwrap();
    let document = Document::new(FileSource::open(&path).unwrap());
    let mut app = Ui::new(Editor::new(document, false), "lines.txt".into());
    app.dispatch(Command::SetMode(ViewMode::Hex));

    control(&mut app, KeyCode::F(3));
    type_text(&mut app, "616263");
    assert_eq!(key(&mut app, KeyCode::Enter), UiAction::Continue);
    type_text(&mut app, "58595A");
    assert_eq!(key(&mut app, KeyCode::F(9)), UiAction::ReviewMultiFiles);

    // The session prepares the current file and scans it.
    app.notice("Reviewing file set · Esc cancels");
    let Some(Dialog::MultiSearch(panel)) = &mut app.dialog else {
        panic!("F9 in the replacement part must start the review");
    };
    let query = panel.query().unwrap();
    let set = FileSet::prepare(vec![path.clone()], None, || false).unwrap();
    panel.reviewed(Ok((set, query)));
    let cancel = AtomicBool::new(false);
    while panel
        .scan()
        .is_some_and(|scan| scan.state() == ScanState::Running)
    {
        panel.scan_slice(&cancel);
    }
    assert!(app.continue_current_replacement());

    // The session builds the review of both matches.
    let read_only = app.editor.is_read_only();
    let Some(Dialog::Replacement(panel)) = &mut app.dialog else {
        panic!("a completed scan with hits must open the replacement review");
    };
    let batch = panel.prepare(None, read_only);
    panel.reviewed(batch);
    let review = screen(&mut app, 80, 25);
    assert!(
        review.contains("Replacement: 3 bytes  58 59 5A"),
        "{review}"
    );
    assert!(!review.contains("Reviewing file set"), "{review}");
    assert!(
        review.contains("0000000000000008 · 3 bytes · 61 62 63"),
        "{review}"
    );
    assert!(
        review.contains("0000000000000015 · 3 bytes · 61 62 63"),
        "{review}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), original);

    key(&mut app, KeyCode::F(9));
    assert!(screen(&mut app, 80, 25).contains("Apply the selected ranges"));
    key(&mut app, KeyCode::Enter);
    assert_eq!(std::fs::read(&path).unwrap(), original);
    key(&mut app, KeyCode::Char('y'));
    super::replacement::apply_working_file(&mut app);

    let replaced = b"Line 00 XYZ\r\nLine 01 XYZ\r\n";
    assert_eq!(std::fs::read(&path).unwrap(), replaced);
    assert_eq!(
        std::fs::read(directory.path().join(".lines.txt.hiewbie-replace-backup")).unwrap(),
        original
    );
    assert_eq!(bytes(&mut app), replaced);
    assert!(!app.editor.is_editing());
    assert!(!app.editor.document().is_dirty());
    assert!(screen(&mut app, 80, 25).contains("Selected files finished."));
}

/// Without a match the scan ends in HIEW's "Target not found" notice and
/// leaves the file alone.
#[test]
fn fk52_f9_review_without_a_match_reports_target_not_found() {
    use hiewbie::file::multi_search::{FileSet, ScanState};
    use std::sync::atomic::AtomicBool;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("lines.txt");
    std::fs::write(&path, b"Line 00\r\n").unwrap();
    let document = Document::new(FileSource::open(&path).unwrap());
    let mut app = Ui::new(Editor::new(document, false), "lines.txt".into());
    app.dispatch(Command::SetMode(ViewMode::Hex));
    control(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Tab);
    type_text(&mut app, "zzz");
    key(&mut app, KeyCode::Enter);
    type_text(&mut app, "y");
    assert_eq!(key(&mut app, KeyCode::F(9)), UiAction::ReviewMultiFiles);
    let Some(Dialog::MultiSearch(panel)) = &mut app.dialog else {
        panic!("F9 in the replacement part must start the review");
    };
    let query = panel.query().unwrap();
    panel.reviewed(Ok((
        FileSet::prepare(vec![path.clone()], None, || false).unwrap(),
        query,
    )));
    while panel
        .scan()
        .is_some_and(|scan| scan.state() == ScanState::Running)
    {
        panel.scan_slice(&AtomicBool::new(false));
    }
    assert!(!app.continue_current_replacement());
    assert!(matches!(app.dialog, Some(Dialog::SearchMiss(None))));
    assert!(screen(&mut app, 80, 25).contains("Target not found"));
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    assert_eq!(std::fs::read(&path).unwrap(), b"Line 00\r\n");
    assert!(!app.editor.document().is_dirty());
}
