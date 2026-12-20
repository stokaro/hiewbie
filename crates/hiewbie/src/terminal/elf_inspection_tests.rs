//! The ELF window over the tolerant reading of an ELF header that strict
//! parsing refused (UX register HDR-05, #1037).
//!
//! The window and its tables keep HIEW 8.63's frames and keys. Missing bytes
//! show as `??`, a stored value that fails its check is red, and the
//! parser's message is on the status row.

use ratatui::buffer::Buffer;

use super::analysis::AnalysisPage;
use super::structures::corpus::elf as images;
use super::*;

const UNCHECKED: &str = "The header failed its checks; the status row says why";

fn text(frame: &Buffer, x: u16, y: u16, width: u16) -> String {
    (x..x + width).map(|x| frame[(x, y)].symbol()).collect()
}

fn header(bytes: &[u8]) -> Ui<MemorySource> {
    let mut app = ui(bytes);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    app
}

fn page(app: &Ui<MemorySource>) -> Option<(AnalysisPage, usize)> {
    match &app.dialog {
        Some(Dialog::Analysis(dialog)) => Some((dialog.page, dialog.selected)),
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

/// Press each key and check that it only explains why it is gray.
fn gray_keys(app: &mut Ui<MemorySource>, keys: &[(KeyCode, &str)]) {
    for (code, reason) in keys {
        let before = page(app);
        key(app, *code);
        assert_eq!(page(app), before, "{code:?}");
        let frame = screen_cells(app, 80, 25);
        assert_eq!(status(&frame, 25, 80), *reason, "{code:?}");
        assert_eq!(app.editor.cursor(), FileOffset::new(0));
    }
}

/// The header window's rows at 80×25 and 100×35, with the frame position
/// that the ELF header tests measured for HIEW.
const SIZES: [(u16, u16, u16, u16); 2] = [(80, 25, 11, 3), (100, 35, 21, 8)];

#[test]
fn an_elf_with_another_header_version_keeps_its_tables_and_entry() {
    let mut version = images::elf(64, false, 2);
    images::put32(&mut version, 20, 2, false);
    // Version 2 alone is readable. Keep exercising the fallback with an
    // inconsistent declared size and the same stored tables.
    images::put16(&mut version, 52, 63, false);
    let mut app = header(&version);
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    for (width, height, left, top) in SIZES {
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(
            text(&frame, left, top + 7, 58),
            "  ║ Module version                      00000002       ║  "
        );
        assert_eq!(
            text(&frame, left, top + 8, 58),
            "  ║ Entry point                00000000`00400200       ║  "
        );
        assert_eq!(frame[(left + 40, top + 7)].fg, Color::Red);
        assert_eq!(frame[(left + 40, top + 7)].bg, Color::Gray);
        assert_eq!(frame[(left + 4, top + 7)].fg, Color::Black);
        assert_eq!(frame[(left + 40, top + 8)].fg, Color::Black);
        assert_eq!(
            status(&frame, height, width),
            "invalid ELF declared header size at file offset 0x34"
        );
        assert_eq!(frame[(1, height - 2)].fg, Color::Yellow);
        for label in ["PrgTbl", "Entry", "SecTbl"] {
            assert!(active(&frame, height, width, label), "{label}");
        }
        for label in ["Edit", "Librar", "SymTbl", "Export"] {
            assert!(!active(&frame, height, width, label), "{label}");
        }
    }
    gray_keys(
        &mut app,
        &[
            (KeyCode::F(3), UNCHECKED),
            (KeyCode::F(7), UNCHECKED),
            (KeyCode::F(8), UNCHECKED),
            (KeyCode::F(9), UNCHECKED),
        ],
    );
    // PrgTbl and SecTbl list the stored headers over the window.
    key(&mut app, KeyCode::F(4));
    assert_eq!(page(&app), Some((AnalysisPage::ElfPrograms, 0)));
    let load = "║    0 LOAD RWX 00000000`00000000 00000000`00400000 00000000`00400000  ║";
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(text(&frame, 4, 6, 72), load);
    assert!(screen(&mut app, 100, 35).contains(load));
    gray_keys(&mut app, &[(KeyCode::F(3), UNCHECKED)]);
    key(&mut app, KeyCode::Enter);
    assert_eq!(page(&app), Some((AnalysisPage::ElfPrograms, 0)));
    key(&mut app, KeyCode::Esc);
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    key(&mut app, KeyCode::F(6));
    assert_eq!(page(&app), Some((AnalysisPage::ElfSections, 0)));
    let text_row = "║    1 .text             PROG XA. 00000000`00400200 00000000`00000200  ║";
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(text(&frame, 4, 7, 72), text_row);
    assert!(screen(&mut app, 100, 35).contains(text_row));
    gray_keys(
        &mut app,
        &[(KeyCode::F(6), UNCHECKED), (KeyCode::F(7), UNCHECKED)],
    );
    key(&mut app, KeyCode::Esc);
    // The entry maps through the stored PT_LOAD.
    key(&mut app, KeyCode::F(5));
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(images::TEXT as u64));
    assert_unchanged(&mut app, &version);
}

#[test]
fn a_truncated_elf_header_marks_missing_bytes() {
    let mut truncated = images::elf(64, false, 2);
    truncated.truncate(50);
    let mut app = header(&truncated);
    for (width, height, left, top) in SIZES {
        let frame = screen_cells(&mut app, width, height);
        let row = |index: u16| text(&frame, left, top + 2 + index, 58);
        assert_eq!(
            row(7),
            "  ║ Flags                               ????0000       ║  "
        );
        assert_eq!(
            row(10),
            "  ║         entry count                 ????           ║  "
        );
        assert_eq!(
            row(15),
            "  ║ String table index                  ????           ║  "
        );
        assert_eq!(frame[(left + 40, top + 9)].fg, Color::Black);
        assert_eq!(
            status(&frame, height, width),
            "truncated or out-of-range structure at file offset 0x10"
        );
        for label in ["PrgTbl", "Entry", "SecTbl"] {
            assert!(!active(&frame, height, width, label), "{label}");
        }
    }
    gray_keys(
        &mut app,
        &[
            (
                KeyCode::F(4),
                "The program header table is not stored or not valid",
            ),
            (
                KeyCode::F(5),
                "The program headers that map the entry are not stored or not valid",
            ),
            (
                KeyCode::F(6),
                "The section header table is not stored or not valid",
            ),
        ],
    );
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    assert_unchanged(&mut app, &truncated);
}

#[test]
fn an_elf_program_table_past_the_end_marks_the_count_and_lists_the_rows() {
    let mut count = images::elf(32, false, 2);
    images::put16(&mut count, 44, 100, false);
    let mut app = header(&count);
    for (width, height, left, top) in SIZES {
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(
            text(&frame, left, top + 12, 58),
            "  ║         entry count                 100            ║  "
        );
        assert_eq!(frame[(left + 40, top + 12)].fg, Color::Red);
        assert_eq!(
            status(&frame, height, width),
            "invalid ELF header table extent or stride at file offset 0x40"
        );
    }
    key(&mut app, KeyCode::F(4));
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(
        text(&frame, 4, 6, 72),
        "║    0 LOAD     00000000 00400000 00400000 00000800 00001000 RWX  4096 ║"
    );
    // The headers past the end of the file show as `??`.
    key(&mut app, KeyCode::End);
    assert_eq!(page(&app), Some((AnalysisPage::ElfPrograms, 99)));
    let last = "║   99 ???????? ???????? ???????? ???????? ???????? ???????? ???     ? ║";
    let frame = screen_cells(&mut app, 80, 25);
    assert!((6..20).any(|y| text(&frame, 4, y, 72) == last));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(5));
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(images::TEXT as u64));
    assert_unchanged(&mut app, &count);
}
