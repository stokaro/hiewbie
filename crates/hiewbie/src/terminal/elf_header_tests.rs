//! HIEW 8.63 cells of the ELF header window (#957).
//!
//! The expected cells are the ones the licensed Windows console build drew for
//! the same generated files at 80×25 and 100×35, higher by the space of
//! the decoder row that hiewbie adds (DEC-02);
//! `docs/evidence/hiew-8.63-windows-elf-header.json` records the probes.

use ratatui::buffer::Buffer;

use super::structures::corpus::elf as images;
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

/// The ELF image with one 16-bit header field replaced.
fn patched(bits: u8, offset: usize, value: u16) -> Vec<u8> {
    let mut bytes = images::elf(bits, false, 2);
    images::put16(&mut bytes, offset, value, false);
    bytes
}

/// The value cells of one header row at 80×25: frame column 38 onward.
fn value(app: &mut Ui<MemorySource>, row: u16) -> String {
    let frame = screen_cells(app, 80, 25);
    text(&frame, 51, 3 + row, 14).trim_end().to_owned()
}

#[test]
fn elf_header_uses_the_hiew_frame_labels_and_values() {
    let linked64 = [
        "                                                       [x]",
        "  ╔════════════════════════════════════════════════════╗  ",
        "  ║ File class                          64-bit         ║  ",
        "  ║ Data encoding                       Little endian  ║  ",
        "  ║ File version                        01             ║  ",
        "  ║ Type                                Executable     ║  ",
        "  ║ Machine                             x86-64         ║  ",
        "  ║ Module version                      00000001       ║  ",
        "  ║ Entry point                00000000`00400200       ║  ",
        "  ║ Flags                               00000000       ║  ",
        "  ║ Program header table       00000000`00000040       ║  ",
        "  ║         entry size                  56             ║  ",
        "  ║         entry count                 2              ║  ",
        "  ║ Section header table       00000000`00000500       ║  ",
        "  ║         entry size                  64             ║  ",
        "  ║         entry count                 10             ║  ",
        "  ║ Size of header                      64             ║  ",
        "  ║ String table index                  6              ║  ",
        "  ╟────────────────────────────────────────────────────╢  ",
        "  ║ Decoder                          x86-64 (built-in) ║  ",
        "  ╚════════════════════════════════════════════════════╝  ",
    ];
    let object32 = [
        "                                                       [x]",
        "  ╔════════════════════════════════════════════════════╗  ",
        "  ║ File class                          32-bit         ║  ",
        "  ║ Data encoding                       Little endian  ║  ",
        "  ║ File version                        01             ║  ",
        "  ║ Type                                Relocatable    ║  ",
        "  ║ Machine                             Intel 386      ║  ",
        "  ║ Module version                      00000001       ║  ",
        "  ║ Entry point                         00000000       ║  ",
        "  ║ Flags                               00000000       ║  ",
        "  ║ Program header table                00000000       ║  ",
        "  ║         entry size                  32             ║  ",
        "  ║         entry count                 0              ║  ",
        "  ║ Section header table                00000500       ║  ",
        "  ║         entry size                  40             ║  ",
        "  ║         entry count                 10             ║  ",
        "  ║ Size of header                      52             ║  ",
        "  ║ String table index                  6              ║  ",
        "  ╟────────────────────────────────────────────────────╢  ",
        "  ║ Decoder                          x86-32 (built-in) ║  ",
        "  ╚════════════════════════════════════════════════════╝  ",
    ];
    for (bits, kind, expected) in [(64, 2, &linked64), (32, 1, &object32)] {
        let original = images::elf(bits, false, kind);
        let mut app = header(&original);
        // HIEW centers the 58-column panel; at 100×35 it moves to (21,7).
        for (width, height, left, top) in [(80, 25, 11, 1), (100, 35, 21, 7)] {
            let frame = screen_cells(&mut app, width, height);
            for (row, line) in expected.iter().enumerate() {
                let y = top + row as u16;
                assert_eq!(text(&frame, left, y, 58), *line, "{bits} {width}x{height}");
                for x in left..left + 55 {
                    assert_eq!(frame[(x, y)].bg, Color::Gray, "{bits} {x},{y}");
                    assert_eq!(frame[(x, y)].fg, Color::Black, "{bits} {x},{y}");
                }
                assert_eq!(frame[(left + 55, top)].fg, Color::DarkGray);
                // The shadow two columns right keeps the glyphs and dims them.
                assert_eq!(frame[(left + 59, y + 1)].bg, Color::Black);
            }
            let bottom = top + expected.len() as u16;
            assert_eq!(text(&frame, left, bottom, 58), " ".repeat(58));
            assert_eq!(frame[(left + 2, bottom + 1)].bg, Color::Black);
        }
        let body = screen(&mut app, 80, 25);
        for prose in ["Esc", "Byte edits", "Coverage", "Format ", "F5 entry"] {
            assert!(!body.contains(prose), "{prose}: {body}");
        }
        assert_unchanged(&mut app, &original);
    }
}

#[test]
fn elf_header_names_types_and_shows_raw_fields_as_hiew() {
    for (kind, expected) in [
        (0, "None"),
        (1, "Relocatable"),
        (2, "Executable"),
        (3, "Shared object"),
        (4, "Core"),
        (0x1234, "(4660)"),
        (0xfe00, "(65024)"),
        (0xff00, "(65280)"),
    ] {
        let mut app = header(&patched(64, 0x10, kind));
        assert_eq!(value(&mut app, 3), expected, "type {kind:X}");
    }
    for (bits, machine, expected) in [(32, 3, "Intel 386"), (32, 40, "ARM"), (64, 62, "x86-64")] {
        let mut app = header(&patched(bits, 0x12, machine));
        assert_eq!(value(&mut app, 4), expected, "machine {machine:X}");
    }
    // e_flags prints as stored. HIEW 8.63 also opens EI_VERSION 7 and
    // e_version 01020304h, which the hiewbie parser refuses.
    let mut bytes = images::elf(64, false, 2);
    images::put32(&mut bytes, 0x30, 0x8000_0001, false);
    let mut app = header(&bytes);
    assert_eq!(value(&mut app, 7), "80000001");
}

#[test]
fn elf_header_opens_machines_and_byte_orders_that_hiew_does_not() {
    // HIEW 8.63 refuses these machines; hiewbie names them (ELF-01).
    for (machine, expected) in [
        (0, "(0)"),
        (2, "SPARC"),
        (8, "MIPS"),
        (20, "PowerPC"),
        (21, "PowerPC64"),
        (22, "S/390"),
        (43, "SPARC V9"),
        (50, "IA-64"),
        (183, "AArch64"),
        (243, "RISC-V"),
        (258, "LoongArch"),
        (0x9026, "(36902)"),
    ] {
        let mut app = header(&patched(32, 0x12, machine));
        assert_eq!(value(&mut app, 4), expected, "machine {machine:X}");
    }
    // HIEW 8.63 reads a big-endian ELF as an MZ file (ELF-02).
    for bits in [32, 64] {
        let original = images::elf(bits, true, 2);
        let mut app = header(&original);
        assert_eq!(value(&mut app, 1), "Big endian", "{bits}");
        assert_eq!(value(&mut app, 3), "Executable", "{bits}");
        assert_unchanged(&mut app, &original);
    }
}

#[test]
fn elf_unusual_version_rows_show_the_stored_bytes_and_keep_the_checked_image() {
    for (bits, big) in [(32, false), (64, false), (32, true), (64, true)] {
        let mut original = images::elf(bits, big, 2);
        original[6] = 7;
        images::put32(&mut original, 20, 0x0102_0304, big);
        let mut app = header(&original);
        let image = app.editor.executable().unwrap();
        assert!(image.inspection.is_none());
        assert!(!image.elf_programs().is_empty());
        for (width, height, left, top) in [(80, 25, 11, 1), (100, 35, 21, 7)] {
            let frame = screen_cells(&mut app, width, height);
            assert_eq!(
                text(&frame, left, top + 4, 58),
                "  ║ File version                        07             ║  "
            );
            assert_eq!(
                text(&frame, left, top + 7, 58),
                "  ║ Module version                      01020304       ║  "
            );
            assert_eq!(frame[(left + 40, top + 4)].fg, Color::Red);
            assert_eq!(frame[(left + 40, top + 7)].fg, Color::Red);
            assert!(
                text(&frame, 1, height - 2, width - 1)
                    .starts_with("ELF EI_VERSION is 0x7, expected 1")
            );
        }
        key(&mut app, KeyCode::F(5));
        assert_eq!(app.editor.cursor(), FileOffset::new(images::TEXT as u64));
        assert_unchanged(&mut app, &original);
    }
}

#[test]
fn coverage_notes_move_from_the_header_body_to_help() {
    // A section-name index past the table leaves an ELF coverage note.
    let mut elf = images::elf(64, false, 2);
    images::put16(&mut elf, 0x3e, 10, false);
    let macho = super::structures::corpus::macho::fat_objects(true, true);
    for original in [elf, macho] {
        let mut app = header(&original);
        let note = app
            .editor
            .executable()
            .and_then(|image| image.notes.first().cloned())
            .expect("coverage note");
        let start: String = note.chars().take(24).collect();
        assert!(!screen(&mut app, 100, 35).contains(&start), "{note}");
        key(&mut app, KeyCode::F(1));
        let help = screen(&mut app, 100, 35);
        assert!(help.contains("Coverage notes"), "{help}");
        assert!(help.contains(&start), "{note}: {help}");
        assert_unchanged(&mut app, &original);
    }
}

#[test]
fn elf_need_library_opens_over_the_header_and_returns_without_jumping() {
    use super::analysis::AnalysisPage;

    let path = "/lib64/ld-linux-x86-64.so.2";
    let names = ["a.so", "libsecond.so", "lib0123456789abcdefghijklmno64.so"];
    let mut broken = images::needed(None, &names[..2], true);
    images::put64(&mut broken, 0x308, 0x5000, false);
    for (original, width, expected) in [
        (
            images::needed(None, &[], false),
            20,
            vec!["[No interpreter]"],
        ),
        (
            images::needed(Some("/ld.so"), &[], false),
            20,
            vec!["/ld.so"],
        ),
        (
            images::needed(None, &names[..1], false),
            20,
            vec!["[No interpreter]", "Idx0_1"],
        ),
        (
            images::needed(Some(path), &names, false),
            31,
            vec![path, "Idx0_1", "Idx0_6", "Idx0_19"],
        ),
        (
            images::needed(Some(path), &names, true),
            37,
            vec![path, names[0], names[1], names[2]],
        ),
        (broken, 20, vec!["[No interpreter]", "*BADPTR*", names[1]]),
    ] {
        for (columns, rows) in [(80, 25), (100, 35)] {
            let mut app = header(&original);
            let start = app.editor.cursor();
            let left = (columns - width) / 2;
            for selected in 0..expected.len() {
                key(&mut app, KeyCode::F(7));
                for _ in 0..selected {
                    key(&mut app, KeyCode::Down);
                }
                let frame = screen_cells(&mut app, columns, rows);
                assert_eq!(text(&frame, left, 3, 1), "╔");
                assert_eq!(text(&frame, left + width - 1, rows - 4, 1), "╝");
                assert_eq!(text(&frame, left + (width - 12) / 2, 3, 12), "Need library");
                for (i, label) in expected.iter().enumerate() {
                    let y = 4 + i as u16;
                    assert_eq!(text(&frame, left + 2, y, width - 4).trim_end(), *label);
                    let colors = if i == selected {
                        (Color::White, Color::Black)
                    } else {
                        (Color::Blue, Color::Cyan)
                    };
                    for x in [left + 2, left + width - 3] {
                        let cell = &frame[(x, y)];
                        assert_eq!((cell.fg, cell.bg), colors);
                    }
                }
                key(&mut app, KeyCode::Enter);
                assert!(
                    matches!(&app.dialog, Some(Dialog::Analysis(dialog)) if dialog.page == AnalysisPage::Overview)
                );
                assert_eq!(app.editor.cursor(), start);
                assert_unchanged(&mut app, &original);
            }
        }
    }
}

#[test]
fn elf_need_library_reads_a_section_only_for_display() {
    let mut original = images::needed(None, &["a.so", "libsecond.so"], true);
    images::put32(&mut original, 0x40 + 56, 0, false); // No PT_DYNAMIC
    let mut app = header(&original);
    key(&mut app, KeyCode::F(7));
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(text(&frame, 32, 5, 4), "a.so");
    assert_eq!(text(&frame, 32, 6, 12), "libsecond.so");
    assert!(app.editor.symbols().unwrap().dependencies.is_empty());
    assert_unchanged(&mut app, &original);

    // Cutting the section short loses DT_NULL. Do not read the trailing
    // bytes or show an unverified list as if they were part of the table.
    images::put64(&mut original, 0x740 + 32, 32, false);
    let mut app = header(&original);
    key(&mut app, KeyCode::F(7));
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(text(&frame, 32, 4, 16), "[No interpreter]");
    assert_eq!(text(&frame, 32, 5, 16), "                ");
    assert_unchanged(&mut app, &original);
}

#[test]
fn elf_need_library_limits_the_width_and_marks_clipped_names() {
    let long = format!("lib{}.so", "Z".repeat(116));
    let original = images::needed(None, &[&long], true);
    let mut app = header(&original);
    key(&mut app, KeyCode::F(7));
    for (columns, rows) in [(80, 25), (100, 35)] {
        let frame = screen_cells(&mut app, columns, rows);
        assert_eq!(text(&frame, 6, 3, 1), "╔");
        assert_eq!(text(&frame, columns - 7, 3, 1), "╗");
        assert_eq!(
            text(&frame, 8, 5, columns - 16),
            long[..usize::from(columns - 16)]
        );
        assert_eq!(text(&frame, columns - 8, 5, 1), "►");
    }
    key(&mut app, KeyCode::Esc);
    assert!(screen(&mut app, 80, 25).contains("Module version"));
    assert_unchanged(&mut app, &original);
}

#[test]
fn elf_tables_open_over_the_header() {
    use super::analysis::AnalysisPage;

    let original = images::elf(64, false, 2);
    for (open, page, (left, top)) in [
        (4, AnalysisPage::ElfPrograms, (4, 5)),
        (6, AnalysisPage::ElfSections, (4, 5)),
        (7, AnalysisPage::ElfLibraries, (30, 3)),
    ] {
        let mut app = header(&original);
        key(&mut app, KeyCode::F(open));
        assert!(
            matches!(&app.dialog, Some(Dialog::Analysis(dialog)) if dialog.page == page),
            "F{open}"
        );
        let frame = screen_cells(&mut app, 80, 25);
        // HIEW leaves the header's top row, with its [x], above the table.
        assert_eq!(text(&frame, 66, 1, 3), "[x]", "F{open}");
        assert_eq!(frame[(20, 1)].bg, Color::Gray, "F{open}");
        assert_eq!(text(&frame, left, top, 1), "╔", "F{open}");
        if open == 7 {
            // The library list is narrower; the header rows show on both sides.
            assert_eq!(text(&frame, 13, 3, 10), "║ File cla");
        }
        key(&mut app, KeyCode::Esc);
        assert_eq!(
            text(&screen_cells(&mut app, 80, 25), 15, 3, 10),
            "File class"
        );
        assert_unchanged(&mut app, &original);
    }
}
