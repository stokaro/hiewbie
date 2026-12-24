//! The Mach-O window over the tolerant reading of a Mach-O header that
//! strict parsing refused (UX register HDR-05, #1037).
//!
//! The window and its lists keep HIEW 8.63's frames and keys. Missing bytes
//! show as `??`, a stored value that fails its check is red, and the
//! parser's message is on the status row.

use ratatui::buffer::Buffer;

use super::analysis::AnalysisPage;
use super::structures::corpus::macho as images;
use super::*;

const UNCHECKED: &str = "The header failed its checks; the status row says why";
const X86_64: u32 = 0x0100_0007;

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

/// The header window at 80×25 and 100×35, where the Mach-O header tests
/// measured HIEW's frame.
const SIZES: [(u16, u16, u16, u16); 2] = [(80, 25, 17, 6), (100, 35, 27, 11)];

/// One row of the header window.
fn row(frame: &Buffer, (left, top): (u16, u16), index: u16) -> String {
    text(frame, left, top + 2 + index, 46)
}

#[test]
fn macho_load_commands_past_the_end_keep_the_lists_and_entry() {
    for (cpu, big, size, segment) in [
        (
            X86_64,
            false,
            "  ║ Load commands size:  00001000/4096     ║  ",
            "║ __TEXT           00000000`00001000 00000000`00001000     0 rwx rwx ║",
        ),
        (
            7,
            true,
            "  ║ Load commands size:  00001000/4096     ║  ",
            "║ __TEXT           00001000 00001000 00000000 00000800     0 rwx rwx ║",
        ),
    ] {
        let mut bytes = images::main_entry(cpu, big);
        images::put32(&mut bytes, 20, 0x1000, big);
        let mut app = header(&bytes);
        assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
        for (width, height, left, top) in SIZES {
            let frame = screen_cells(&mut app, width, height);
            assert_eq!(row(&frame, (left, top), 5), size, "{cpu:X}");
            assert_eq!(frame[(left + 25, top + 7)].fg, Color::Red);
            assert_eq!(frame[(left + 25, top + 7)].bg, Color::Gray);
            assert_eq!(frame[(left + 25, top + 6)].fg, Color::Black);
            assert_eq!(frame[(left + 4, top + 7)].fg, Color::Black);
            assert!(
                status(&frame, height, width).starts_with("truncated or out-of-range structure"),
                "{}",
                status(&frame, height, width)
            );
            assert_eq!(frame[(1, height - 2)].fg, Color::Yellow);
            for label in ["Entry", "LdCmd"] {
                assert!(active(&frame, height, width, label), "{label}");
            }
            for label in ["Edit", "SecTbl", "SymTbl", "Export"] {
                assert!(!active(&frame, height, width, label), "{label}");
            }
        }
        gray_keys(
            &mut app,
            &[
                (KeyCode::F(3), UNCHECKED),
                (KeyCode::F(6), "This image declares no sections"),
                (KeyCode::F(7), UNCHECKED),
                (KeyCode::F(9), UNCHECKED),
            ],
        );
        // LdCmd lists the stored commands and follows one to its bytes.
        key(&mut app, KeyCode::F(10));
        assert_eq!(page(&app), Some((AnalysisPage::LoadCommands, 0)));
        let first = if cpu == 7 { "SEGMENT" } else { "SEGMENT_64" };
        for (width, height) in [(80, 25), (100, 35)] {
            let body = screen(&mut app, width, height);
            assert!(body.contains(&format!("║ {first:<16} ║")), "{body}");
            assert!(body.contains("║ MAIN             ║"), "{body}");
        }
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Enter);
        assert!(app.dialog.is_none());
        let main = images::header_size(cpu) + images::segment_size(cpu);
        assert_eq!(app.editor.cursor(), FileOffset::new(main as u64));
        // SegTbl lists the stored segment over the header.
        app.dispatch(Command::Goto(FileOffset::new(0)));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(11));
        assert_eq!(page(&app), Some((AnalysisPage::MachOSegments, 0)));
        for (width, height) in [(80, 25), (100, 35)] {
            assert!(
                screen(&mut app, width, height).contains(segment),
                "{width}x{height}"
            );
        }
        gray_keys(
            &mut app,
            &[
                (KeyCode::F(2), "The selected segment sets no flags"),
                (KeyCode::F(6), "This image declares no sections"),
            ],
        );
        key(&mut app, KeyCode::Esc);
        assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
        // The entry counts from the start of __TEXT, in the current mode.
        key(&mut app, KeyCode::F(5));
        assert!(app.dialog.is_none());
        assert_eq!(app.editor.cursor(), FileOffset::new(images::ENTRY as u64));
        assert_eq!(app.editor.mode(), ViewMode::Hex);
        assert_unchanged(&mut app, &bytes);
    }
}

#[test]
fn a_truncated_macho_header_marks_missing_bytes() {
    let mut truncated = images::main_entry(X86_64, false);
    truncated.truncate(22);
    let mut app = header(&truncated);
    for (width, height, left, top) in SIZES {
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(
            row(&frame, (left, top), 4),
            "  ║ Load commands count: 2                 ║  "
        );
        assert_eq!(
            row(&frame, (left, top), 5),
            "  ║ Load commands size:  ????0060          ║  "
        );
        assert_eq!(
            row(&frame, (left, top), 6),
            "  ║ Flags:               ????????          ║  "
        );
        assert_eq!(
            row(&frame, (left, top), 7),
            "  ║ Reserved:            ????????          ║  "
        );
        assert_eq!(frame[(left + 25, top + 7)].fg, Color::Black);
        assert_eq!(
            status(&frame, height, width),
            "truncated or out-of-range structure at file offset 0x0"
        );
        for label in ["Flags", "Entry", "SecTbl", "LdCmd"] {
            assert!(!active(&frame, height, width, label), "{label}");
        }
        assert!(active(&frame, height, width, "GoHdr"));
    }
    gray_keys(
        &mut app,
        &[
            (KeyCode::F(2), "The header flags are not stored"),
            (
                KeyCode::F(5),
                "The load commands that locate the entry are not stored or not valid",
            ),
            (
                KeyCode::F(6),
                "The commands that hold the sections are not stored or not valid",
            ),
            (
                KeyCode::F(10),
                "The load commands are not stored or not valid",
            ),
            (
                KeyCode::F(11),
                "The load commands are not stored or not valid",
            ),
        ],
    );
    key(&mut app, KeyCode::F(4));
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0));
    assert_unchanged(&mut app, &truncated);
}

#[test]
fn a_macho_cpu_of_the_other_width_is_red_and_its_sections_list() {
    // A 64-bit header naming the 32-bit x86 CPU, with __data past the end.
    let mut object = images::object(X86_64, false, &[]);
    images::put32(&mut object, 4, 7, false);
    images::put64(
        &mut object,
        images::section_at(X86_64, 1) + 40,
        0x1000,
        false,
    );
    let mut app = header(&object);
    for (width, height, left, top) in SIZES {
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(
            row(&frame, (left, top), 1),
            "  ║ CPU:                 X86               ║  "
        );
        assert_eq!(frame[(left + 25, top + 3)].fg, Color::Red);
        assert_eq!(
            status(&frame, height, width),
            "Mach-O CPU and header width disagree at file offset 0x4"
        );
        for label in ["SecTbl", "LdCmd"] {
            assert!(active(&frame, height, width, label), "{label}");
        }
        assert!(!active(&frame, height, width, "Entry"));
    }
    gray_keys(
        &mut app,
        &[(KeyCode::F(5), "The image declares no LC_MAIN entry")],
    );
    key(&mut app, KeyCode::F(6));
    assert_eq!(page(&app), Some((AnalysisPage::MachOSections, 0)));
    let text_row = "║ __text           00000000`00001000 00000080 00000400    4 80000400 ║";
    let data_row = "║ __data           00000000`00001100 00001000 00000500    4 00000000 ║";
    for (width, height) in [(80, 25), (100, 35)] {
        let frame = screen_cells(&mut app, width, height);
        let lines: Vec<String> = (0..height).map(|y| text(&frame, 0, y, width)).collect();
        assert!(
            lines.iter().any(|line| line.contains(text_row)),
            "{lines:#?}"
        );
        // The size past the end of the file is red; its neighbors are not.
        let y = lines
            .iter()
            .position(|line| line.contains(data_row))
            .unwrap();
        let left = lines[y].chars().position(|c| c == '║').unwrap() as u16;
        assert_eq!(frame[(left + 37, y as u16)].fg, Color::Red);
        assert_eq!(frame[(left + 44, y as u16)].fg, Color::Red);
        assert_ne!(frame[(left + 35, y as u16)].fg, Color::Red);
        assert_ne!(frame[(left + 46, y as u16)].fg, Color::Red);
    }
    // F2 explains the selected section's stored flags.
    key(&mut app, KeyCode::F(2));
    assert_eq!(page(&app), Some((AnalysisPage::MachOSectionFlags, 0)));
    let body = screen(&mut app, 80, 25);
    assert!(
        body.contains("║ 80000000:PURE_INSTRUCTIONS      │ 00000400:SOME_INSTRUCTIONS      ║"),
        "{body}"
    );
    key(&mut app, KeyCode::Esc);
    assert_eq!(page(&app), Some((AnalysisPage::MachOSections, 0)));
    // Enter maps no section of a tolerant reading.
    key(&mut app, KeyCode::Enter);
    assert_eq!(page(&app), Some((AnalysisPage::MachOSections, 0)));
    key(&mut app, KeyCode::F(11));
    assert_eq!(page(&app), Some((AnalysisPage::MachOSegments, 0)));
    assert!(
        screen(&mut app, 80, 25)
            .contains("║                  00000000`00001000 00000000`00000300     2 rwx rwx ║")
    );
    key(&mut app, KeyCode::Esc);
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    assert_unchanged(&mut app, &object);
}

#[test]
fn a_macho_section_table_at_the_limit_draws_in_bounded_time() {
    // One segment command declares 4096 sections, and the file stores the
    // first one: every frame of SecTbl reads about 25,000 fields by name.
    let mut table = images::object(X86_64, false, &[]);
    let size = images::segment_size(X86_64) + 4096 * images::section_size(X86_64);
    images::put32(&mut table, 16, 1, false);
    images::put32(&mut table, 20, size as u32, false);
    images::put32(
        &mut table,
        images::header_size(X86_64) + 4,
        size as u32,
        false,
    );
    images::put32(&mut table, images::header_size(X86_64) + 64, 4096, false);
    table.truncate(images::section_at(X86_64, 1));
    let mut app = header(&table);
    let started = std::time::Instant::now();
    key(&mut app, KeyCode::F(6));
    key(&mut app, KeyCode::End);
    assert_eq!(page(&app), Some((AnalysisPage::MachOSections, 4095)));
    let frame = screen(&mut app, 80, 25);
    assert!(
        frame.contains("║ ???????????????? ????????`???????? ???????? ????????    ? ???????? ║"),
        "{frame}"
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert_unchanged(&mut app, &table);
}

/// Where `needle` starts on the screen.
fn find(frame: &Buffer, needle: &str) -> (u16, u16) {
    let area = frame.area;
    for y in 0..area.height {
        let row = text(frame, 0, y, area.width);
        if let Some(at) = row.find(needle) {
            return (row[..at].chars().count() as u16, y);
        }
    }
    panic!("{needle} is not on the screen");
}

/// A big-endian universal file whose x86-64 and AArch64 members both have
/// load commands that end past the end of the member.
fn universal_with_failing_members() -> Vec<u8> {
    let mut bytes = images::fat_objects(false, true);
    for member in [0x1000, 0x2000] {
        images::put32(&mut bytes, member + 20, 0x1000, false);
    }
    bytes
}

const MEMBERS: [&str; 2] = [
    "║ 00001000 00000800  4096   X86_64       00000000 ║",
    "║ 00002000 00000800  4096    ARM64       00000000 ║",
];

#[test]
fn a_universal_file_whose_members_fail_keeps_the_macho_window_and_member_table() {
    let bytes = universal_with_failing_members();
    let mut app = header(&bytes);
    assert!(app.editor.executable().is_none());
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    for (width, height, left, top) in SIZES {
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(
            row(&frame, (left, top), 1),
            "  ║ CPU:                 X86_64            ║  "
        );
        assert_eq!(
            row(&frame, (left, top), 5),
            "  ║ Load commands size:  00001000/4096     ║  "
        );
        assert_eq!(frame[(left + 25, top + 7)].fg, Color::Red);
        assert_eq!(
            status(&frame, height, width),
            "truncated or out-of-range structure at file offset 0x1020"
        );
        assert!(active(&frame, height, width, "LdCmd"));
    }
    // LdCmd follows a command of the member to its bytes in the file.
    key(&mut app, KeyCode::F(10));
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0x1020));
    key(&mut app, KeyCode::F(8));
    // S lists the stored directory over the header, on the member in view.
    key(&mut app, KeyCode::Char('s'));
    assert_eq!(page(&app), Some((AnalysisPage::Slices, 0)));
    for (width, height) in [(80, 25), (100, 35)] {
        let frame = screen_cells(&mut app, width, height);
        let (left, top) = find(&frame, MEMBERS[0]);
        assert_eq!(text(&frame, left, top + 1, 51), MEMBERS[1]);
        assert_ne!(frame[(left + 2, top)].fg, Color::Red);
    }
    // Enter reads the chosen member and moves to its first byte.
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    assert_eq!(app.editor.cursor(), FileOffset::new(0x2000));
    for (width, height, left, top) in SIZES {
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(
            row(&frame, (left, top), 1),
            "  ║ CPU:                 ARM64             ║  "
        );
        assert_eq!(
            status(&frame, height, width),
            "truncated or out-of-range structure at file offset 0x2020"
        );
    }
    key(&mut app, KeyCode::Char('s'));
    assert_eq!(page(&app), Some((AnalysisPage::Slices, 1)));
    key(&mut app, KeyCode::Esc);
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    assert_unchanged(&mut app, &bytes);
}

#[test]
fn a_universal_directory_that_fails_its_checks_marks_its_rows() {
    let mut bytes = images::fat_objects(false, true);
    // The second member starts where the first one does.
    images::put32(&mut bytes, 36, 0x1000, true);
    let mut app = header(&bytes);
    key(&mut app, KeyCode::Char('s'));
    assert_eq!(page(&app), Some((AnalysisPage::Slices, 0)));
    for (width, height) in [(80, 25), (100, 35)] {
        let frame = screen_cells(&mut app, width, height);
        let (left, top) = find(&frame, MEMBERS[0]);
        let second = "║ 00001000 00000800  4096    ARM64       00000000 ║";
        assert_eq!(text(&frame, left, top + 1, 51), second);
        // The offset of the second row is red; its size is not.
        assert_eq!(frame[(left + 2, top + 1)].fg, Color::Red);
        assert_ne!(frame[(left + 11, top + 1)].fg, Color::Red);
        assert_eq!(
            status(&frame, height, width),
            "fat Mach-O slices overlap at file offset 0x1C"
        );
    }
    // A member whose row fails its checks is not read.
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert_eq!(page(&app), Some((AnalysisPage::Slices, 1)));
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(
        status(&frame, 25, 80),
        "universal member 1 has no thin Mach-O header to read"
    );
    assert_eq!(app.editor.cursor(), FileOffset::new(0));
    assert_unchanged(&mut app, &bytes);

    // A thin Mach-O has no members, as in its checked window.
    let mut thin = images::main_entry(X86_64, false);
    images::put32(&mut thin, 20, 0x1000, false);
    let mut app = header(&thin);
    key(&mut app, KeyCode::Char('s'));
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(
        status(&frame, 25, 80),
        "This file is not a universal Mach-O"
    );
}

/// A universal file whose members both end past the end of the file. F8
/// opens the member table alone, with the sizes in red (MACHO-03).
#[test]
fn a_universal_file_with_no_member_to_read_opens_its_member_table() {
    let mut bytes = images::fat_objects(false, true);
    for size in [20, 40] {
        images::put32(&mut bytes, size, 0x10_0000, true);
    }
    let mut app = header(&bytes);
    assert!(app.editor.executable().is_none());
    assert_eq!(page(&app), Some((AnalysisPage::Slices, 0)));
    for (width, height) in [(80, 25), (100, 35)] {
        let frame = screen_cells(&mut app, width, height);
        let (left, top) = find(&frame, "║ 00001000 00100000");
        assert_eq!(
            text(&frame, left, top, 51),
            "║ 00001000 00100000  4096   X86_64       00000000 ║"
        );
        assert_eq!(
            text(&frame, left, top + 1, 51),
            "║ 00002000 00100000  4096    ARM64       00000000 ║"
        );
        for row in [top, top + 1] {
            assert_eq!(frame[(left + 11, row)].fg, Color::Red);
            assert_ne!(frame[(left + 2, row)].fg, Color::Red);
        }
        // No member header lies under the table.
        assert!((0..height).all(|y| !text(&frame, 0, y, width).contains("CPU:")));
        assert_eq!(
            status(&frame, height, width),
            "truncated or out-of-range structure at file offset 0x1000"
        );
    }
    // Enter reads no member, and Esc closes the table to the view.
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert_eq!(page(&app), Some((AnalysisPage::Slices, 1)));
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(
        status(&frame, 25, 80),
        "universal member 1 has no thin Mach-O header to read"
    );
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    assert_unchanged(&mut app, &bytes);

    // A member count of zero keeps the empty table and the parser's message.
    let mut none = images::fat_objects(false, true);
    images::put32(&mut none, 4, 0, true);
    let mut app = header(&none);
    assert_eq!(page(&app), Some((AnalysisPage::Slices, 0)));
    for (width, height) in [(80, 25), (100, 35)] {
        let frame = screen_cells(&mut app, width, height);
        find(
            &frame,
            "╔═ Offset    Size   Align  Cputype   CpuSubtype  ═╗",
        );
        assert_eq!(
            status(&frame, height, width),
            "universal Mach-O contains no slices at file offset 0x4"
        );
    }
}

/// A Java class file shares the universal magic. It has no executable
/// header, so F8 opens HIEW's raw MZ window (FK-19, MACHO-03).
#[test]
fn a_java_class_file_opens_the_raw_mz_window() {
    let mut java = vec![
        0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 52, 0, 3, 7, 0, 2, 1, 0, 1, b'A',
    ];
    java.extend_from_slice(&[0; 16]);
    let mut app = header(&java);
    assert!(app.editor.raw_dos_header().is_some());
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    for (width, height) in [(80, 25), (100, 35)] {
        let frame = screen_cells(&mut app, width, height);
        let (left, top) = find(&frame, "║ Signature                           FECA ║");
        assert_eq!(
            text(&frame, left, top - 1, 44),
            "╔══════════════ at 00000000 ═══════════════╗"
        );
        assert_eq!(status(&frame, height, width), "");
    }
    assert_unchanged(&mut app, &java);
}
