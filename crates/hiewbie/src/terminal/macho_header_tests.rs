//! HIEW 8.63 cells of the Mach-O header, Flags, and LdCmd windows (#957).
//!
//! The expected cells are the ones the licensed Windows console build drew for
//! the same generated files at 80×25 and 100×35;
//! `docs/evidence/hiew-8.63-windows-macho-header.json` records the probes.

use ratatui::buffer::Buffer;

use super::analysis::AnalysisPage;
use super::structures::corpus::macho as images;
use super::*;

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

fn text(frame: &Buffer, x: u16, y: u16, width: u16) -> String {
    (x..x + width).map(|x| frame[(x, y)].symbol()).collect()
}

fn attributes(frame: &Buffer, x: u16, y: u16, width: u16) -> Vec<u8> {
    (x..x + width).map(|x| attribute(frame, x, y)).collect()
}

/// The page and selected row of the open header window.
fn page(app: &Ui<MemorySource>) -> Option<(AnalysisPage, usize)> {
    match &app.dialog {
        Some(Dialog::Analysis(dialog)) => Some((dialog.page, dialog.selected)),
        _ => None,
    }
}

fn header(bytes: &[u8]) -> Ui<MemorySource> {
    let mut app = ui(bytes);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    app
}

/// The 64-bit `main_entry` image with one 32-bit header word replaced.
fn patched(offset: usize, value: u32) -> Vec<u8> {
    let mut bytes = images::main_entry(0x0100_0007, false);
    images::put32(&mut bytes, offset, value, false);
    bytes
}

/// The value cells of one header row at 80×25: frame column 23 onward.
fn value(app: &mut Ui<MemorySource>, row: u16) -> String {
    let frame = screen_cells(app, 80, 25);
    text(&frame, 42, 8 + row, 18).trim_end().to_owned()
}

#[test]
fn macho_header_uses_the_hiew_frame_labels_and_values() {
    let header64 = [
        "                                           [x]",
        "  ╔════════════════════════════════════════╗  ",
        "  ║ Magic:               FEEDFACF          ║  ",
        "  ║ CPU:                 X86_64            ║  ",
        "  ║ Machine:             00000000          ║  ",
        "  ║ Filetype:            EXECUTE           ║  ",
        "  ║ Load commands count: 2                 ║  ",
        "  ║ Load commands size:  00000060/96       ║  ",
        "  ║ Flags:               00000000          ║  ",
        "  ║ Reserved:            00000000          ║  ",
        "  ╟────────────────────────────────────────╢  ",
        "  ║ Decoder:             x86-64 (built-in) ║  ",
        "  ╚════════════════════════════════════════╝  ",
        "                                              ",
    ];
    let header32 = [
        "                                           [x]",
        "  ╔════════════════════════════════════════╗  ",
        "  ║ Magic:               FEEDFACE          ║  ",
        "  ║ CPU:                 X86               ║  ",
        "  ║ Machine:             00000000          ║  ",
        "  ║ Filetype:            EXECUTE           ║  ",
        "  ║ Load commands count: 2                 ║  ",
        "  ║ Load commands size:  00000050/80       ║  ",
        "  ║ Flags:               00000000          ║  ",
        "  ╟────────────────────────────────────────╢  ",
        "  ║ Decoder:             x86-32 (built-in) ║  ",
        "  ╚════════════════════════════════════════╝  ",
        "                                              ",
    ];
    for (cpu, expected) in [(0x0100_0007, &header64[..]), (7, &header32[..])] {
        let original = images::main_entry(cpu, false);
        let mut app = header(&original);
        // HIEW centers the 46-column panel; at 100×35 it moves to (27,11).
        for (width, height, left, top) in [(80, 25, 17, 6), (100, 35, 27, 11)] {
            let frame = screen_cells(&mut app, width, height);
            for (row, line) in expected.iter().enumerate() {
                let y = top + row as u16;
                assert_eq!(text(&frame, left, y, 46), *line, "{cpu:X} {width}x{height}");
                let mut panel = vec![0x70; 46];
                if row == 0 {
                    panel[43..].fill(0x78);
                }
                assert_eq!(attributes(&frame, left, y, 46), panel, "{cpu:X} row {row}");
                // The shadow two columns right keeps the glyphs and dims them.
                assert_eq!(frame[(left + 47, y + 1)].bg, Color::Black);
            }
            assert_eq!(
                frame[(left + 2, top + expected.len() as u16)].bg,
                Color::Black
            );
        }
        // The body carries no key hints or notes.
        let body = screen(&mut app, 80, 25);
        for prose in ["Esc", "Byte edits", "Coverage", "Format ", "F5 entry"] {
            assert!(!body.contains(prose), "{prose}: {body}");
        }
        assert_unchanged(&mut app, &original);
    }
}

#[test]
fn macho_header_names_cpu_subtype_and_file_type_as_hiew() {
    // Filetype names and the hex of an unnamed type.
    for (kind, expected) in [
        (1, "OBJECT"),
        (2, "EXECUTE"),
        (3, "FVMLIB"),
        (4, "CORE"),
        (5, "PRELOAD"),
        (6, "DYLIB"),
        (7, "DYLINKER"),
        (8, "BUNDLE"),
        (9, "DYLIB_STUB"),
        (0xa, "DSYM"),
        (0xb, "KEXT_BUNDLE"),
        (0xc, "0000000C"),
        (0x55, "00000055"),
    ] {
        let mut app = header(&patched(12, kind));
        assert_eq!(value(&mut app, 3), expected, "file type {kind:X}");
    }
    // HIEW names only the x86 ALL subtype, with or without LIB64.
    for (subtype, expected) in [
        (0, "00000000"),
        (3, "I386_ALL"),
        (0x8000_0003, "LIB64|I386_ALL"),
        (0x4000_0003, "40000003"),
        (0xff00_0003, "FF000003"),
        (0x8000_0004, "80000004"),
        (0x0000_000c, "0000000C"),
    ] {
        let mut app = header(&patched(8, subtype));
        assert_eq!(value(&mut app, 2), expected, "subtype {subtype:X}");
    }
}

#[test]
fn macho_header_names_cpus_that_hiew_does_not_open() {
    // HIEW 8.63 refuses these files; hiewbie names the CPU (MACHO-01).
    let mut arm = header(&images::main_entry(0x0100_000c, false));
    assert_eq!(value(&mut arm, 1), "ARM64");
    assert_eq!(value(&mut arm, 2), "00000000");
    // The x86 subtype names do not apply to other CPUs.
    let mut arm = images::main_entry(0x0100_000c, false);
    images::put32(&mut arm, 8, 0x8000_0003, false);
    assert_eq!(value(&mut header(&arm), 2), "80000003");
    let mut other = header(&patched(4, 0x0100_0042));
    assert_eq!(value(&mut other, 1), "01000042");
}

#[test]
fn macho_flags_list_the_upper_and_lower_half_from_the_highest_bit() {
    let mut app = header(&patched(24, u32::MAX));
    key(&mut app, KeyCode::F(2));
    assert_eq!(page(&app), Some((AnalysisPage::MachOFlags, 0)));
    let frame = screen_cells(&mut app, 80, 25);
    let rows = [
        "║ 80000000:                       │ 00008000:WEAK_DEFINES           ║",
        "║ 40000000:                       │ 00004000:CANONICAL              ║",
        "║ 20000000:                       │ 00002000:SUBSECTIONS_VIA_SYMBOL ║",
        "║ 10000000:                       │ 00001000:ALLMODSBOUND           ║",
        "║ 08000000:                       │ 00000800:PREBINDABLE            ║",
        "║ 04000000:                       │ 00000400:NOFIXPREBINDING        ║",
        "║ 02000000:                       │ 00000200:NOMULTIDEFS            ║",
        "║ 01000000:NO_HEAP_EXECUTION      │ 00000100:FORCE_FLAT             ║",
        "║ 00800000:HAS_TLV_DESCRIPTORS    │ 00000080:TWOLEVEL               ║",
        "║ 00400000:DEAD_STRIPPABLE_DYLIB  │ 00000040:LAZY_INIT              ║",
        "║ 00200000:PIE                    │ 00000020:SPLIT_SEGS             ║",
        "║ 00100000:MH_NO_REEXPORTED_DYLIB │ 00000010:PREBOUND               ║",
        "║ 00080000:SETUID_SAFE            │ 00000008:BINDATLOAD             ║",
        "║ 00040000:ROOT_SAFE              │ 00000004:DYLDLINK               ║",
        "║ 00020000:ALLOW_STACK_EXECUTION  │ 00000002:INCRLINK               ║",
        "║ 00010000:BINDS_TO_WEAK          │ 00000001:NOUNDEFS               ║",
    ];
    assert_eq!(text(&frame, 5, 4, 69), format!("╔{}╗", "═".repeat(67)));
    for (row, expected) in rows.iter().enumerate() {
        assert_eq!(text(&frame, 5, 5 + row as u16, 69), *expected, "row {row}");
    }
    assert_eq!(text(&frame, 5, 21, 69), format!("╚{}╝", "═".repeat(67)));

    // Two lower flags and one upper flag: HIEW centers the shorter frame over
    // the header, which stays visible around it.
    let mut app = header(&patched(24, 0x0001_0003));
    key(&mut app, KeyCode::F(2));
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(
        text(&frame, 5, 12, 69),
        "║ 00010000:BINDS_TO_WEAK          │ 00000002:INCRLINK               ║"
    );
    assert_eq!(
        text(&frame, 5, 13, 69),
        "║                                 │ 00000001:NOUNDEFS               ║"
    );
    assert_eq!(text(&frame, 5, 14, 1), "╚");
    assert_eq!(text(&frame, 19, 7, 2), "╔═");
    assert_eq!(text(&frame, 21, 8, 6), "Magic:");
    key(&mut app, KeyCode::Esc);
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
}

/// A 64-bit image whose commands after `__TEXT` have the given types. String
/// commands name `a` so that the parser accepts them.
fn load_commands(kinds: &[u32]) -> Vec<u8> {
    let strings = [
        0x6,
        0x7,
        0x9,
        0xc,
        0xd,
        0xe,
        0xf,
        0x10,
        0x12,
        0x13,
        0x14,
        0x15,
        0x8000_0018,
        0x8000_001c,
        0x8000_001f,
        0x20,
        0x8000_0023,
        0x27,
    ];
    let mut bytes = images::main_entry(0x0100_0007, false);
    let mut at = images::header_size(0x0100_0007) + images::segment_size(0x0100_0007);
    for &kind in kinds {
        let size = match kind {
            0x2 => 24,
            0x4 => 16,
            0xb => 80,
            _ => 32,
        };
        bytes[at..at + size].fill(0);
        images::put32(&mut bytes, at, kind, false);
        images::put32(&mut bytes, at + 4, size as u32, false);
        if strings.contains(&kind) {
            images::put32(&mut bytes, at + 8, 24, false);
            bytes[at + 24] = b'a';
        }
        at += size;
    }
    images::put32(&mut bytes, 16, kinds.len() as u32 + 1, false);
    images::put32(&mut bytes, 20, (at - 32) as u32, false);
    bytes
}

#[test]
fn ldcmd_lists_hiew_command_names_over_the_header() {
    let original = load_commands(&[0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb]);
    let mut app = header(&original);
    key(&mut app, KeyCode::F(10));
    assert_eq!(page(&app), Some((AnalysisPage::LoadCommands, 0)));
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(text(&frame, 28, 2, 24), "                     [x]");
    assert_eq!(text(&frame, 30, 3, 20), "╔═ Load Commands ══╗");
    let names = [
        "SEGMENT_64",
        "SYMTAB",
        "SYMSEG",
        "LOADFVMLIB",
        "IDFVMLIB",
        "IDENT",
        "FVMFILE",
        "PREPAGE",
        "DYSYMTAB",
    ];
    for (row, name) in names.iter().enumerate() {
        assert_eq!(
            text(&frame, 30, 4 + row as u16, 20),
            format!("║ {name:<16} ║"),
            "row {row}"
        );
    }
    // The frame is 19 rows tall however few commands there are.
    assert_eq!(text(&frame, 30, 21, 20), format!("╚{}╝", "═".repeat(18)));
    assert_eq!(attributes(&frame, 28, 3, 24), [0x30; 24]);
    assert_eq!(attributes(&frame, 32, 4, 16), [0x0f; 16]);
    assert_eq!(attributes(&frame, 32, 5, 16), [0x31; 16]);
    // The header stays visible on both sides of the list.
    assert_eq!(text(&frame, 21, 8, 6), "Magic:");

    key(&mut app, KeyCode::Down);
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(attributes(&frame, 32, 4, 16), [0x31; 16]);
    assert_eq!(attributes(&frame, 32, 5, 16), [0x0f; 16]);

    // End and Enter follow the last command to its own bytes.
    key(&mut app, KeyCode::End);
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0x140));
    assert_unchanged(&mut app, &original);
}

#[test]
fn ldcmd_widens_for_long_names_and_shows_other_types_in_hex() {
    let mut app = header(&load_commands(&[
        0x24,
        0x25,
        0x26,
        0x27,
        0x8000_0028,
        0x29,
        0x2a,
        0x2b,
    ]));
    key(&mut app, KeyCode::F(10));
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(text(&frame, 28, 3, 24), "╔═══ Load Commands ════╗");
    assert_eq!(text(&frame, 28, 6, 24), "║ VERSION_MIN_IPHONEOS ║");
    assert_eq!(text(&frame, 28, 8, 24), "║ DYLD_ENVIRONMENT     ║");
    assert_eq!(text(&frame, 28, 9, 24), "║ MAIN                 ║");

    // HIEW ignores LC_REQ_DYLD and prints the rest of an unknown type.
    let mut app = header(&load_commands(&[
        0x8000_0034,
        0x2d,
        0x7f,
        0x1234_5678,
        0x8000_0001,
        0x4,
    ]));
    key(&mut app, KeyCode::F(10));
    let frame = screen_cells(&mut app, 100, 35);
    assert_eq!(text(&frame, 40, 3, 20), "╔═ Load Commands ══╗");
    let names = [
        "SEGMENT_64",
        "00000034",
        "0000002D",
        "0000007F",
        "12345678",
        "SEGMENT",
        "THREAD",
    ];
    for (row, name) in names.iter().enumerate() {
        assert_eq!(
            text(&frame, 40, 4 + row as u16, 20),
            format!("║ {name:<16} ║"),
            "row {row}"
        );
    }
    assert_eq!(text(&frame, 40, 31, 20), format!("╚{}╝", "═".repeat(18)));
}

#[test]
fn section_and_segment_tables_open_over_the_header() {
    let original = super::structures::corpus::corpus()
        .into_iter()
        .find_map(|(name, bytes)| (name == "macho64-relocatable").then_some(bytes))
        .expect("corpus image");
    let mut app = header(&original);
    key(&mut app, KeyCode::F(6));
    assert_eq!(page(&app), Some((AnalysisPage::MachOSections, 0)));
    let frame = screen_cells(&mut app, 80, 25);
    // As in HIEW, the header rows above and below the table stay in place.
    assert_eq!(text(&frame, 19, 7, 3), "╔══");
    assert_eq!(text(&frame, 19, 8, 13), "║ Magic:     ");
    assert_eq!(text(&frame, 5, 11, 4), "╔═  ");
    assert_eq!(text(&frame, 5, 14, 13), "╚═ Offset out");
    assert_eq!(text(&frame, 19, 17, 12), "║ Decoder:  ");
    assert_eq!(text(&frame, 19, 18, 3), "╚══");

    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(11));
    assert_eq!(
        page(&app).map(|(page, _)| page),
        Some(AnalysisPage::MachOSegments)
    );
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(text(&frame, 19, 8, 13), "║ Magic:     ");
    assert_eq!(text(&frame, 5, 13, 2), "╚═");
    assert_eq!(text(&frame, 19, 15, 12), "║ Reserved: ");
    assert_unchanged(&mut app, &original);
}
