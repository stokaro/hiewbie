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
    text(&frame, 43, 8 + row, 18).trim_start().to_owned()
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
        "  ╚═══════════════════════════════════════════════╝  ",
        "                                                     ",
    ];
    let original = images::te32();
    let mut app = header(&original);
    // HIEW centers the 53-column panel; at 100×35 it moves to (23,11).
    for (width, height, left, top) in [(80, 25, 13, 6), (100, 35, 23, 11)] {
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
