//! HIEW 8.63 cells of the TE header window and ObjTbl (#957).
//!
//! The expected cells are the ones the licensed Windows console build drew for
//! the same generated files at 80×25 and 100×35;
//! `docs/evidence/hiew-8.63-windows-te-header.json` records the probes.

use ratatui::buffer::Buffer;

use super::analysis::AnalysisPage;
use super::structures::corpus::te as images;
use super::*;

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

/// The value cells of one header row at 80×25, which end in column 60.
fn value(app: &mut Ui<MemorySource>, row: u16) -> String {
    let frame = screen_cells(app, 80, 25);
    text(&frame, 43, 7 + row, 18).trim_start().to_owned()
}

#[test]
fn te_header_uses_the_hiew_frame_labels_and_values() {
    let expected = [
        "                                                  [x]",
        "  ╔═══════════════════════════════════════════════╗  ",
        "  ║ Machine                             Intel386  ║  ",
        "  ║ Count of sections                          2  ║  ",
        "  ║ Subsystem                            EFI app  ║  ",
        "  ║ Stripped size                       00000120  ║  ",
        "  ║ Entry point                         00001010  ║  ",
        "  ║ Base of code                        00001000  ║  ",
        "  ║ Image base                 00000000`00400000  ║  ",
        "  ║ Base relocation directory  00002000[0000000C] ║  ",
        "  ║ Debug directory            00002040[00000038] ║  ",
        "  ╟───────────────────────────────────────────────╢  ",
        "  ║ Decoder                    x86-32 (built-in)  ║  ",
        "  ╚═══════════════════════════════════════════════╝  ",
        "                                                     ",
    ];
    let original = images::te32();
    let mut app = header(&original);
    // HIEW centers the 53-column panel; at 100×35 it moves to (23,10).
    for (width, height, left, top) in [(80, 25, 13, 5), (100, 35, 23, 10)] {
        let frame = screen_cells(&mut app, width, height);
        for (row, line) in expected.iter().enumerate() {
            let y = top + row as u16;
            assert_eq!(text(&frame, left, y, 53), *line, "{width}x{height}");
            for x in left..left + 50 {
                assert_eq!(frame[(x, y)].bg, Color::Gray, "{x},{y}");
                assert_eq!(frame[(x, y)].fg, Color::Black, "{x},{y}");
            }
            assert_eq!(frame[(left + 54, y + 1)].bg, Color::Black);
        }
        assert_eq!(frame[(left + 50, top)].fg, Color::DarkGray);
    }
    // HIEW's keys, hiewbie's Help and the free F9.
    let footer = screen(&mut app, 80, 25);
    let footer = footer.lines().last().unwrap_or_default();
    assert_eq!(
        footer,
        " 1Help   2       3       4       5Entry  6ObjTbl 7       8       9Export10"
    );
    let body = screen(&mut app, 80, 25);
    for prose in ["Esc", "Byte edits", "Coverage", "Format ", "F5 entry"] {
        assert!(!body.contains(prose), "{prose}: {body}");
    }
    // HIEW does nothing on the keys that its TE footer leaves empty.
    for slot in [2, 3, 4, 7, 8] {
        key(&mut app, KeyCode::F(slot));
        assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)), "F{slot}");
    }
    assert_unchanged(&mut app, &original);
}

#[test]
fn te_coverage_notes_move_to_help() {
    let original = images::te64();
    let mut app = header(&original);
    let notes = app
        .editor
        .executable()
        .map(|image| image.notes.clone())
        .unwrap_or_default();
    let note = notes
        .first()
        .expect("the TE64 corpus image has a coverage note");
    let prefix: String = note.chars().take(40).collect();
    assert!(!screen(&mut app, 100, 35).contains(&prefix));
    key(&mut app, KeyCode::F(1));
    assert!(screen(&mut app, 100, 35).contains("Coverage notes"));
    assert!(screen(&mut app, 100, 35).contains(&prefix));
}

#[test]
fn te_header_names_subsystems_as_hiew() {
    for (subsystem, expected) in [
        (1, "Native"),
        (2, "GUI"),
        (3, "Console"),
        (0xa, "EFI app"),
        (0xb, "EFI boot"),
        (0xc, "EFI driver"),
        (0xd, "EFI ROM"),
        (0x63, "(99)"),
    ] {
        let mut bytes = images::te32();
        bytes[5] = subsystem;
        let mut app = header(&bytes);
        assert_eq!(value(&mut app, 2), expected, "subsystem {subsystem:X}");
    }
}

#[test]
fn te_header_names_machines_that_hiew_reads_as_mz() {
    // HIEW 8.63 opens these TE files as MZ (TE-01, TE-02).
    for (bytes, machine, base) in [
        (images::te64(), "AMD64", "00000001`40000000"),
        (images::te(0x01c0), "ARM", "00000000`00400000"),
        (images::te(0xaa64), "ARM64", "00000001`40000000"),
        (images::te(0xffff), "(65535)", "00000000`00400000"),
    ] {
        let mut app = header(&bytes);
        assert_eq!(value(&mut app, 0), machine);
        assert_eq!(value(&mut app, 6), base, "{machine}");
        assert_unchanged(&mut app, &bytes);
    }
}

#[test]
fn objtbl_lists_the_sections_and_their_flags_as_hiew() {
    let table = [
        "                                                                [x]",
        "  ╔═Number  Name   VirtSize   RVA    PhysSize  Offset    Flag═══╗  ",
        "  ║     1 .text    00000100 00001000 00000100 00000F08 60000020 ║  ",
        "  ║     2 .data    00000240 00002000 00000200 00001F08 C0000040 ║  ",
        "  ║                                                             ║  ",
    ];
    let original = images::te32();
    let mut app = header(&original);
    key(&mut app, KeyCode::F(6));
    assert_eq!(page(&app), Some((AnalysisPage::Regions, 0)));
    // HIEW centers the table below the title; at 100×35 it moves to (16,10).
    for (width, height, left, top) in [(100, 35, 16, 10), (80, 25, 6, 5)] {
        let frame = screen_cells(&mut app, width, height);
        for (row, line) in table.iter().enumerate() {
            assert_eq!(text(&frame, left, top + row as u16, 67), *line);
        }
    }
    let frame = screen_cells(&mut app, 80, 25);
    // The cursor lies in the headers, which no section holds.
    assert_eq!(text(&frame, 8, 19, 15), "╚═ Offset out ═");
    assert_eq!(frame[(10, 7)].bg, Color::Black);
    assert_eq!(frame[(10, 7)].fg, Color::White);
    assert_eq!(frame[(10, 8)].bg, Color::Cyan);
    assert_eq!(frame[(10, 8)].fg, Color::Blue);
    assert_eq!(
        screen(&mut app, 80, 25).lines().last().unwrap_or_default(),
        " 1Help   2Flags  3       4       5       6       7       8       9      10"
    );

    // F2 explains the selected section's characteristics over the table.
    key(&mut app, KeyCode::F(2));
    assert_eq!(page(&app), Some((AnalysisPage::TeSectionFlags, 0)));
    for (width, height, left, top) in [(80, 25, 11, 11), (100, 35, 21, 16)] {
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(text(&frame, left + 56, top - 1, 3), "[x]");
        assert_eq!(
            text(&frame, left, top + 1, 57),
            "║ 40000000:Readable         │ 00000020:Code             ║"
        );
        assert_eq!(
            text(&frame, left, top + 2, 57),
            "║ 20000000:Executable       │                           ║"
        );
    }
    assert_eq!(
        screen(&mut app, 80, 25).lines().last().unwrap_or_default(),
        " 1Help   2       3       4       5       6       7       8       9      10"
    );
    key(&mut app, KeyCode::Esc);
    assert_eq!(page(&app), Some((AnalysisPage::Regions, 0)));

    // Enter follows the selected section to its file bytes.
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0x1f08));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(6));
    assert_eq!(page(&app), Some((AnalysisPage::Regions, 1)));
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(text(&frame, 8, 19, 15), "╚══════════════");
    assert_unchanged(&mut app, &original);
}

/// The status row of a header window, from column 1.
fn status(frame: &Buffer, height: u16, width: u16) -> String {
    text(frame, 1, height - 2, width - 1).trim_end().to_owned()
}

#[test]
fn a_truncated_te_opens_its_window_with_the_missing_bytes_marked() {
    let mut truncated = images::te32();
    truncated.truncate(39);
    let mut app = header(&truncated);
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    let rows = [
        "Intel386",
        "2",
        "EFI app",
        "00000120",
        "00001010",
        "00001000",
        "00000000`00400000",
        "00002000[0000000C]",
        "00002040[??000038]",
    ];
    for (width, height, left, top) in [(80, 25, 13, 5), (100, 35, 23, 10)] {
        let frame = screen_cells(&mut app, width, height);
        for (row, value) in rows.iter().enumerate() {
            let y = top + 2 + row as u16;
            // The directory values end one column further right.
            assert_eq!(
                text(&frame, left + 30, y, 19).trim(),
                *value,
                "{width}x{height}"
            );
            // The entry is stored, but past the end of the file: it keeps
            // its digits in the invalid color.
            let fg = if row == 4 { Color::Red } else { Color::Black };
            assert_eq!(frame[(left + 47, y)].fg, fg, "{width}x{height} row {row}");
            assert_eq!(frame[(left + 47, y)].bg, Color::Gray);
        }
        // The parser's message is on the status row.
        assert_eq!(
            status(&frame, height, width),
            "truncated or out-of-range structure at file offset 0x0"
        );
        assert_eq!(frame[(1, height - 2)].fg, Color::Yellow);
        assert_eq!(frame[(1, height - 2)].bg, Color::Blue);
        // HIEW's keys stay in place; the ones without a checked target are
        // gray.
        let bar = text(&frame, 0, height - 1, width);
        assert!(bar.starts_with(" 1Help"), "{bar}");
        let help = bar.find("Help").unwrap() as u16;
        for label in ["Entry", "ObjTbl", "Export"] {
            let x = bar.find(label).unwrap() as u16;
            assert_ne!(
                frame[(x, height - 1)].fg,
                frame[(help, height - 1)].fg,
                "{label}"
            );
        }
    }
    // Each gray key says why and changes nothing.
    for (code, modifiers, reason) in [
        (
            KeyCode::F(5),
            KeyModifiers::NONE,
            "The entry point is past the end of the file",
        ),
        (
            KeyCode::F(6),
            KeyModifiers::NONE,
            "The section table is not stored",
        ),
        (
            KeyCode::F(9),
            KeyModifiers::NONE,
            "The header failed its checks; the status row says why",
        ),
        (
            KeyCode::F(4),
            KeyModifiers::ALT,
            "The header failed its checks; the status row says why",
        ),
    ] {
        app.key(KeyEvent::new(code, modifiers));
        assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
        let frame = screen_cells(&mut app, 80, 25);
        assert_eq!(status(&frame, 25, 80), reason);
        assert_eq!(app.editor.cursor(), FileOffset::new(0));
    }
    // Other keys do nothing; Esc closes the window.
    for code in [KeyCode::Enter, KeyCode::Char('a'), KeyCode::F(3)] {
        key(&mut app, code);
        assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    }
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    assert_unchanged(&mut app, &truncated);
}

#[test]
fn a_te_whose_extent_overflows_keeps_entry_and_objtbl() {
    let mut extent = images::te32();
    images::put32(&mut extent, 56, u32::MAX);
    let mut app = header(&extent);
    for (width, height, left, top) in [(80, 25, 13, 5), (100, 35, 23, 10)] {
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(
            text(&frame, left + 2, top + 6, 49),
            "║ Entry point                         00001010  ║"
        );
        assert_eq!(frame[(left + 47, top + 6)].fg, Color::Black);
        assert_eq!(
            status(&frame, height, width),
            "TE original file range exceeds 32 bits at file offset 0x3C"
        );
    }
    // ObjTbl lists both headers; the size that overflows is in the invalid
    // color, and the rows map nothing, so Enter stays.
    key(&mut app, KeyCode::F(6));
    assert_eq!(page(&app), Some((AnalysisPage::Regions, 0)));
    for (width, height, left, top) in [(100, 35, 16, 10), (80, 25, 6, 5)] {
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(
            text(&frame, left, top + 2, 67),
            "  ║     1 .text    00000100 00001000 FFFFFFFF 00000F08 60000020 ║  "
        );
        assert_eq!(
            text(&frame, left, top + 3, 67),
            "  ║     2 .data    00000240 00002000 00000200 00001F08 C0000040 ║  "
        );
        assert_eq!(frame[(left + 38, top + 2)].fg, Color::Red);
        assert_eq!(frame[(left + 38, top + 2)].bg, Color::Black);
        assert_eq!(frame[(left + 20, top + 2)].fg, Color::White);
        assert_eq!(frame[(left + 20, top + 3)].fg, Color::Blue);
        assert_eq!(
            status(&frame, height, width),
            "TE original file range exceeds 32 bits at file offset 0x3C"
        );
    }
    key(&mut app, KeyCode::Down);
    assert_eq!(page(&app), Some((AnalysisPage::Regions, 1)));
    key(&mut app, KeyCode::Enter);
    assert_eq!(page(&app), Some((AnalysisPage::Regions, 1)));
    // F2 explains the stored flags.
    key(&mut app, KeyCode::F(2));
    assert_eq!(page(&app), Some((AnalysisPage::TeSectionFlags, 1)));
    let frame = screen_cells(&mut app, 80, 25);
    assert!(
        text(&frame, 11, 12, 57).contains("80000000:Writeable"),
        "{}",
        text(&frame, 11, 12, 57)
    );
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    // The entry maps inside the file, so F5 goes there as in HIEW.
    key(&mut app, KeyCode::F(5));
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(images::ENTRY as u64));
    assert_unchanged(&mut app, &extent);
}

#[test]
fn objtbl_marks_a_raw_pointer_past_the_end_of_the_file() {
    let mut bytes = images::te32();
    images::put32(&mut bytes, 60, 0x10_0000);
    let mut app = header(&bytes);
    key(&mut app, KeyCode::F(6));
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(
        text(&frame, 6, 7, 67),
        "  ║     1 .text    00000100 00001000 00000100 000FFF08 60000020 ║  "
    );
    // The Offset column is in the invalid color, the sizes are not.
    assert_eq!(frame[(6 + 47, 7)].fg, Color::Red);
    assert_eq!(frame[(6 + 38, 7)].fg, Color::White);
    assert_unchanged(&mut app, &bytes);
}

#[test]
fn the_decoder_chooser_keeps_its_keys_over_a_te_that_fails_its_checks() {
    // The tolerant window takes only its own keys (HDR-05); Ctrl+A still
    // chooses a decoder.
    let mut truncated = images::te32();
    truncated.truncate(39);
    let mut app = ui(&truncated);
    assert!(app.editor.executable().is_none());
    control(&mut app, KeyCode::Char('a'));
    key(&mut app, KeyCode::Char('6'));
    key(&mut app, KeyCode::Char('b'));
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.decode_mode_override(), Some(DecodeMode::Aarch64));
    assert!(
        screen(&mut app, 80, 25)
            .lines()
            .next()
            .unwrap()
            .contains("A64")
    );
    assert_unchanged(&mut app, &truncated);
}
