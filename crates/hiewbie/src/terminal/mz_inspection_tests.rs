//! HIEW's MZ window over the tolerant reading of a DOS header that strict
//! parsing refused (UX register HDR-05, #1037).
//!
//! The window keeps HIEW 8.63's frame, rows and keys. Missing bytes show as
//! `??`, a stored word that fails its check is red, and the parser's
//! message is on the status row.

use ratatui::buffer::Buffer;

use super::analysis::AnalysisPage;
use super::*;

fn text(frame: &Buffer, x: u16, y: u16, width: u16) -> String {
    (x..x + width).map(|x| frame[(x, y)].symbol()).collect()
}

/// A DOS program of 200h bytes: one page, two header paragraphs, CS:IP 0:10.
fn program() -> Vec<u8> {
    let mut bytes = vec![0; 0x200];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[4] = 1;
    bytes[8] = 2;
    bytes[20] = 0x10;
    bytes
}

fn header(bytes: &[u8]) -> Ui<MemorySource> {
    let mut app = ui(bytes);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    assert_eq!(page(&app), Some(AnalysisPage::Overview));
    app
}

fn page(app: &Ui<MemorySource>) -> Option<AnalysisPage> {
    match &app.dialog {
        Some(Dialog::Analysis(dialog)) => Some(dialog.page),
        _ => None,
    }
}

fn status(frame: &Buffer, height: u16, width: u16) -> String {
    text(frame, 1, height - 2, width - 1).trim_end().to_owned()
}

/// Whether the function-key label is in the color of an active key.
fn active(frame: &Buffer, height: u16, width: u16, label: &str) -> bool {
    let bar = text(frame, 0, height - 1, width);
    let color = |label: &str| frame[(bar.find(label).unwrap() as u16, height - 1)].fg;
    color(label) == color("Help")
}

/// The MZ window's frame at 80×25 and 100×35, where the FK-19 test measured
/// HIEW's, one row higher for the decoder row (DEC-02): rows of 44 cells from
/// `left`, the top border at `top`.
const SIZES: [(u16, u16, u16, u16); 2] = [(80, 25, 18, 4), (100, 35, 28, 9)];

/// Check each row of the window, and which values are red.
fn rows(app: &mut Ui<MemorySource>, expected: &[(u16, &str, bool)], message: &str) {
    for (width, height, left, top) in SIZES {
        let frame = screen_cells(app, width, height);
        assert_eq!(
            text(&frame, left, top, 44),
            "╔══════════════ at 00000000 ═══════════════╗"
        );
        for (line, row, red) in expected {
            assert_eq!(text(&frame, left, top + line, 44), *row, "{width}x{height}");
            let value = &frame[(left + 41, top + line)];
            assert_eq!(
                value.fg,
                if *red { Color::Red } else { Color::Black },
                "{row}"
            );
            assert_eq!(value.bg, Color::Gray);
        }
        assert_eq!(frame[(left + 2, top + 1)].fg, Color::Black);
        assert_eq!(status(&frame, height, width), message);
        assert_eq!(frame[(1, height - 2)].fg, Color::Yellow);
    }
}

/// Press each gray key and check that it only explains why.
fn gray_keys(app: &mut Ui<MemorySource>, keys: &[(u8, &str)]) {
    for (function, reason) in keys {
        key(app, KeyCode::F(*function));
        assert_eq!(page(app), Some(AnalysisPage::Overview), "F{function}");
        let frame = screen_cells(app, 80, 25);
        assert_eq!(status(&frame, 25, 80), *reason, "F{function}");
        assert_eq!(app.editor.cursor(), FileOffset::new(0));
    }
}

#[test]
fn an_mz_without_pages_marks_the_word_and_keeps_its_keys() {
    let mut pages = program();
    pages[4] = 0;
    let mut app = header(&pages);
    rows(
        &mut app,
        &[
            (1, "║ Signature                           5A4D ║", false),
            (3, "║ Pages in file                       0000 ║", true),
            (5, "║ Paragraphs in header                0002 ║", false),
            (10, "║ CS:IP setting                  0000:0010 ║", false),
            (13, "║ Overlay length                  00000200 ║", true),
            (14, "║ Entry point                     00000030 ║", false),
            (15, "╟──────────────────────────────────────────╢", false),
            (16, "║ Decoder                      Unavailable ║", false),
            (17, "╚══════════════════════════════════════════╝", false),
        ],
        "DOS page count must be nonzero at file offset 0x4",
    );
    let frame = screen_cells(&mut app, 80, 25);
    for (label, available) in [
        ("GoOvr", false),
        ("Edit", true),
        ("Image", true),
        ("Entry", true),
        ("NewExe", false),
        ("GoHdr", true),
    ] {
        assert_eq!(active(&frame, 25, 80, label), available, "{label}");
    }
    gray_keys(
        &mut app,
        &[(
            2,
            "The words that locate the overlay are not stored or not valid",
        )],
    );
    // Edit opens HIEW's DOS header list over the stored words.
    key(&mut app, KeyCode::F(3));
    assert!(
        screen(&mut app, 80, 25).contains("00000004: Pages in file                        0000/0")
    );
    key(&mut app, KeyCode::Esc);
    assert_eq!(page(&app), Some(AnalysisPage::Overview));
    key(&mut app, KeyCode::F(4));
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0x20));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(5));
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0x30));
    assert_unchanged(&mut app, &pages);
}

#[test]
fn a_truncated_mz_header_marks_missing_bytes() {
    let mut short = program();
    short.truncate(11);
    let mut app = header(&short);
    rows(
        &mut app,
        &[
            (3, "║ Pages in file                       0001 ║", true),
            (5, "║ Paragraphs in header                0002 ║", false),
            (6, "║ Minimum memory                      ??00 ║", false),
            (7, "║ Maximum memory                      ???? ║", false),
            (8, "║ SS:SP setting                  ????:???? ║", false),
            (10, "║ CS:IP setting                  ????:???? ║", false),
            (13, "║ Overlay length                  FFFFFE0B ║", true),
            (14, "║ Entry point                     ???????? ║", false),
        ],
        "truncated or out-of-range structure at file offset 0x0",
    );
    for (width, height, _, _) in SIZES {
        let frame = screen_cells(&mut app, width, height);
        for (label, available) in [
            ("GoOvr", false),
            ("Edit", false),
            ("Image", false),
            ("Entry", false),
            ("NewExe", false),
            ("GoHdr", true),
        ] {
            assert_eq!(
                active(&frame, height, width, label),
                available,
                "{width}x{height} {label}"
            );
        }
    }
    gray_keys(
        &mut app,
        &[
            (
                2,
                "The words that locate the overlay are not stored or not valid",
            ),
            (3, "Bytes of the DOS header are past the end of the file"),
            (4, "No file-backed DOS load module"),
            (
                5,
                "The words that locate the entry are not stored or not valid",
            ),
        ],
    );
    key(&mut app, KeyCode::F(10));
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0));
    assert_unchanged(&mut app, &short);
}

#[test]
fn a_short_mz_header_size_grays_the_load_module_and_entry() {
    let mut paragraphs = program();
    paragraphs[8] = 1;
    let mut app = header(&paragraphs);
    rows(
        &mut app,
        &[
            (5, "║ Paragraphs in header                0001 ║", true),
            (14, "║ Entry point                     00000020 ║", true),
        ],
        "DOS paragraph header is outside the declared image at file offset 0x8",
    );
    gray_keys(
        &mut app,
        &[
            (4, "The header size is not stored or not valid"),
            (
                5,
                "The words that locate the entry are not stored or not valid",
            ),
        ],
    );
    // Help explains the reading; Esc closes the window, as in HIEW.
    key(&mut app, KeyCode::F(1));
    assert!(screen(&mut app, 80, 25).contains("Header checks"));
    key(&mut app, KeyCode::Esc);
    assert_eq!(page(&app), Some(AnalysisPage::Overview));
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    assert_unchanged(&mut app, &paragraphs);
}

#[test]
fn fixing_the_failing_word_in_the_dos_list_checks_the_header_again() {
    let mut pages = program();
    pages[4] = 0;
    let mut app = header(&pages);
    key(&mut app, KeyCode::F(3));
    for code in [KeyCode::Down, KeyCode::Down] {
        key(&mut app, code);
    }
    for digit in "0001".chars() {
        key(&mut app, KeyCode::Char(digit));
    }
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::F(9));
    assert!(app.dialog.is_none());
    assert_eq!(app.message, "DOS header staged | F9 saves | Esc discards");
    assert_eq!(bytes(&mut app), program());
    assert_eq!(key(&mut app, KeyCode::F(9)), UiAction::Save);
    app.editor.complete_save(MemorySource::new(program()));
    // The saved header passes its checks: the DOS program's own window,
    // without a message.
    key(&mut app, KeyCode::F(8));
    assert!(app.editor.executable().is_some());
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(
        text(&frame, 18, 7, 44),
        "║ Pages in file                       0001 ║"
    );
    assert_eq!(frame[(59, 7)].fg, Color::Black);
    assert!(!screen(&mut app, 80, 25).contains("DOS page count"));
}
