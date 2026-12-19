//! The PE window over the tolerant reading of a PE header that strict
//! parsing refused (UX register HDR-05, #1037).
//!
//! The window keeps HIEW 8.63's PE summary frame, colors and keys. Missing
//! bytes show as `??`, a stored value that fails its check is red, and the
//! parser's message is on the status row.

use ratatui::buffer::Buffer;

use super::analysis::AnalysisPage;
use super::pe_navigation::{OPTIONAL, TEXT_HEADER, pe32};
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

/// The status row of a header window, from column 1.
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
fn gray_keys(app: &mut Ui<MemorySource>, page_now: AnalysisPage, keys: &[(KeyCode, &str)]) {
    for (code, reason) in keys {
        let selected = page(app).map(|(_, selected)| selected);
        key(app, *code);
        assert_eq!(page(app).map(|(page, _)| page), Some(page_now), "{code:?}");
        assert_eq!(page(app).map(|(_, selected)| selected), selected);
        let frame = screen_cells(app, 80, 25);
        assert_eq!(status(&frame, 25, 80), *reason, "{code:?}");
        assert_eq!(app.editor.cursor(), FileOffset::new(0));
    }
}

#[test]
fn a_truncated_pe_opens_the_pe_window_with_the_missing_bytes_marked() {
    let mut truncated = pe32();
    truncated.truncate(OPTIONAL + 58);
    let mut app = header(&truncated);
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    for (width, height, left, top) in [(80, 25, 5, 5), (100, 35, 15, 10)] {
        let frame = screen_cells(&mut app, width, height);
        let row = |index: u16| text(&frame, left, top + 1 + index, 70);
        assert_eq!(
            row(0),
            "║ Count of sections              2 │ Machine                Intel386 ║"
        );
        assert_eq!(
            row(5),
            "║ Entry point             00001000 │ Size of code           00000000 ║"
        );
        // SizeOfImage keeps the two bytes that the file stores.
        assert_eq!(
            row(7),
            "║ Size of image           ????3000 │ Size of header         ???????? ║"
        );
        assert_eq!(
            row(9),
            "║ Image base              00400000 │ Subsystem                  ???? ║"
        );
        assert_eq!(
            row(11),
            "║ Stack          ????????/???????? │ Heap          ????????/???????? ║"
        );
        assert_eq!(
            row(12),
            "║ Checksum                ???????? │ Number of dirs         ???????? ║"
        );
        assert_eq!(row(13), format!("╚{}╝", "═".repeat(68)));
        // No stored value fails a check, so all keep the window's colors.
        for (x, y) in [(left + 32, top + 8), (left + 66, top + 8)] {
            assert_eq!(frame[(x, y)].fg, Color::Black, "{width}x{height}");
            assert_eq!(frame[(x, y)].bg, Color::Gray, "{width}x{height}");
        }
        assert_eq!(
            status(&frame, height, width),
            "truncated or out-of-range structure at file offset 0x98"
        );
        assert_eq!(frame[(1, height - 2)].fg, Color::Yellow);
        assert_eq!(frame[(1, height - 2)].bg, Color::Blue);
        // HIEW's keys stay in place; those without a checked structure are
        // gray.
        for label in [
            "Flags", "Edit", "Entry", "ObjTbl", "Import", "Export", "Dir",
        ] {
            assert!(!active(&frame, height, width, label), "{label}");
        }
        for label in ["GoHdr", "OldHdr"] {
            assert!(active(&frame, height, width, label), "{label}");
        }
    }
    gray_keys(
        &mut app,
        AnalysisPage::Overview,
        &[
            (
                KeyCode::F(2),
                "The header flags are not stored or not valid",
            ),
            (KeyCode::F(3), UNCHECKED),
            (
                KeyCode::F(5),
                "The entry point is in no section that the file stores",
            ),
            (KeyCode::F(6), "The section table is not stored"),
            (KeyCode::F(7), UNCHECKED),
            (KeyCode::F(10), UNCHECKED),
            (KeyCode::F(12), UNCHECKED),
        ],
    );
    // OldHdr reads the stored DOS header; Esc returns to the view.
    key(&mut app, KeyCode::F(8));
    assert_eq!(page(&app), Some((AnalysisPage::DosStubHeader, 0)));
    let frame = screen(&mut app, 80, 25);
    assert!(
        frame.contains("Signature                           5A4D"),
        "{frame}"
    );
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    // GoHdr follows the stored signature offset, as in HIEW.
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(4));
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0x80));
    assert_eq!(app.top, 0x80);
    assert_unchanged(&mut app, &truncated);
}

#[test]
fn a_pe_section_table_past_the_end_lists_the_stored_rows() {
    let mut table = pe32();
    table[0x86] = 3;
    table.truncate(TEXT_HEADER + 60);
    let mut app = header(&table);
    gray_keys(
        &mut app,
        AnalysisPage::Overview,
        &[(
            KeyCode::F(5),
            "The entry point is in no section that the file stores",
        )],
    );
    key(&mut app, KeyCode::F(6));
    assert_eq!(page(&app), Some((AnalysisPage::Regions, 0)));
    for (width, height, left, top) in [(100, 35, 16, 10), (80, 25, 6, 5)] {
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(
            text(&frame, left, top + 2, 67),
            "  ║     1 .text    00000280 00001000 00000200 00000200 60000020 ║  "
        );
        // The second header ends after SizeOfRawData; the third is not
        // stored at all.
        assert_eq!(
            text(&frame, left, top + 3, 67),
            "  ║     2 .data    00000100 00002000 00000200 ???????? ???????? ║  "
        );
        assert_eq!(
            text(&frame, left, top + 4, 67),
            "  ║     3 ???????? ???????? ???????? ???????? ???????? ???????? ║  "
        );
        // The data of .text starts past the end of the file.
        assert_eq!(frame[(left + 47, top + 2)].fg, Color::Red);
        assert_eq!(frame[(left + 47, top + 2)].bg, Color::Black);
        assert_eq!(frame[(left + 38, top + 2)].fg, Color::White);
        assert_eq!(frame[(left + 47, top + 3)].fg, Color::Blue);
        assert_eq!(
            status(&frame, height, width),
            "truncated or out-of-range structure at file offset 0xF8"
        );
    }
    // The rows map nothing, so Enter stays; F2 explains stored flags.
    key(&mut app, KeyCode::Enter);
    assert_eq!(page(&app), Some((AnalysisPage::Regions, 0)));
    key(&mut app, KeyCode::F(2));
    assert_eq!(page(&app), Some((AnalysisPage::TeSectionFlags, 0)));
    let frame = screen(&mut app, 80, 25);
    assert!(frame.contains("20000000:Executable"), "{frame}");
    key(&mut app, KeyCode::Esc);
    assert_eq!(page(&app), Some((AnalysisPage::Regions, 0)));
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Down);
    gray_keys(
        &mut app,
        AnalysisPage::Regions,
        &[(
            KeyCode::F(2),
            "The characteristics of this section are not stored or not valid",
        )],
    );
    key(&mut app, KeyCode::Esc);
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    assert_unchanged(&mut app, &table);
}

#[test]
fn a_pe_section_table_at_the_section_limit_draws_in_bounded_time() {
    // 4095 declared headers, almost none of them stored: every frame of
    // ObjTbl reads about 41,000 fields by name.
    let mut table = pe32();
    table[0x86..0x88].copy_from_slice(&4095_u16.to_le_bytes());
    table.truncate(TEXT_HEADER + 60);
    let mut app = header(&table);
    let started = std::time::Instant::now();
    key(&mut app, KeyCode::F(6));
    key(&mut app, KeyCode::End);
    assert_eq!(page(&app), Some((AnalysisPage::Regions, 4094)));
    let frame = screen(&mut app, 80, 25);
    assert!(
        frame.contains("4095 ???????? ???????? ???????? ???????? ???????? ????????"),
        "{frame}"
    );
    // A scan per value took about ten seconds here in a debug build; the
    // index by name takes a fraction of a second.
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert_unchanged(&mut app, &table);
}

#[test]
fn a_pe_image_range_past_4_gib_marks_the_base_and_keeps_the_entry() {
    let mut base = pe32();
    base[OPTIONAL + 28..OPTIONAL + 32].copy_from_slice(&0xffff_f000_u32.to_le_bytes());
    let mut app = header(&base);
    for (width, height, left, top) in [(80, 25, 5, 5), (100, 35, 15, 10)] {
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(
            text(&frame, left, top + 10, 70),
            "║ Image base              FFFFF000 │ Subsystem                   (0) ║"
        );
        assert_eq!(frame[(left + 32, top + 10)].fg, Color::Red);
        assert_eq!(frame[(left + 32, top + 10)].bg, Color::Gray);
        assert_eq!(frame[(left + 2, top + 10)].fg, Color::Black);
        assert_eq!(frame[(left + 32, top + 8)].fg, Color::Black);
        assert_eq!(
            status(&frame, height, width),
            "PE32 virtual image range exceeds 32 bits at file offset 0xB4"
        );
        for label in ["Flags", "GoHdr", "Entry", "ObjTbl", "OldHdr"] {
            assert!(active(&frame, height, width, label), "{label}");
        }
        for label in ["Edit", "Import", "Export", "Dir"] {
            assert!(!active(&frame, height, width, label), "{label}");
        }
    }
    // F2 lists the valid header flags over the window, with its own keys.
    key(&mut app, KeyCode::F(2));
    let frame = screen_cells(&mut app, 80, 25);
    assert!(!text(&frame, 0, 24, 80).contains("GoHdr"));
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    key(&mut app, KeyCode::Esc);
    let frame = screen_cells(&mut app, 80, 25);
    assert!(text(&frame, 0, 24, 80).contains("GoHdr"));
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    // ObjTbl lists the valid section headers.
    key(&mut app, KeyCode::F(6));
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(
        text(&frame, 6, 8, 67),
        "  ║     2 .data    00000100 00002000 00000200 00000400 C0000040 ║  "
    );
    assert_eq!(frame[(6 + 47, 8)].fg, Color::Blue);
    key(&mut app, KeyCode::Esc);
    // The entry maps through .text, so F5 goes to its file offset.
    key(&mut app, KeyCode::F(5));
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0x200));
    assert_unchanged(&mut app, &base);
}

#[test]
fn a_pe_pointer_past_the_end_of_the_file_keeps_hiews_mz_window() {
    // Nothing names PE, so the file is a DOS program, and its MZ window
    // explains the pointer.
    let mut far = pe32();
    far[0x3c..0x40].copy_from_slice(&0x10_0000_u32.to_le_bytes());
    far[4] = 3;
    far[8] = 4;
    let mut app = header(&far);
    for (width, height) in [(80, 25), (100, 35)] {
        let frame = screen(&mut app, width, height);
        assert!(
            frame.contains("Pages in file                       0003"),
            "{frame}"
        );
        assert!(
            frame.contains("Invalid newer-header pointer at 0x3C: no"),
            "{frame}"
        );
    }
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, &far);
}
