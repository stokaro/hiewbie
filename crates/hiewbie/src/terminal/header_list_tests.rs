//! HIEW 8.63 cells of the F3 header lists of the ELF, Mach-O, NE, LE, LX,
//! NetWare and DOS windows (#957), at 80x25 and 100x35.
use super::*;

/// The console attribute byte of a cell: background in the high nibble.
fn attribute(cell: &ratatui::buffer::Cell) -> u8 {
    let nibble = |color: Color| match color {
        Color::Black => 0,
        Color::Blue => 1,
        Color::Green => 2,
        Color::Cyan => 3,
        Color::Red => 4,
        Color::Magenta => 5,
        Color::Yellow => 6,
        Color::Gray => 7,
        Color::DarkGray => 8,
        Color::LightBlue => 9,
        Color::LightGreen => 10,
        Color::LightCyan => 11,
        Color::LightRed => 12,
        Color::LightMagenta => 13,
        Color::LightYellow => 14,
        Color::White => 15,
        _ => 0xff,
    };
    nibble(cell.bg) << 4 | nibble(cell.fg)
}

fn text(cells: &ratatui::buffer::Buffer, x: u16, y: u16, width: u16) -> String {
    (x..x + width).map(|x| cells[(x, y)].symbol()).collect()
}

fn attributes(cells: &ratatui::buffer::Buffer, x: u16, y: u16, width: u16) -> Vec<u8> {
    (x..x + width).map(|x| attribute(&cells[(x, y)])).collect()
}

fn top(width: u16) -> String {
    format!("╔{}╗", "═".repeat(usize::from(width) - 2))
}

fn bottom(width: u16) -> String {
    format!("╚{}╝", "═".repeat(usize::from(width) - 2))
}

/// A list row as HIEW 8.63 draws it inside the 72-cell frame.
fn row(body: &str) -> String {
    format!("║ {body:<68} ║")
}

/// Assert the frame of a list at `x`, `y` with `rows` body rows, the first
/// body row and the selected-row colors.
fn assert_list(
    cells: &ratatui::buffer::Buffer,
    (x, y): (u16, u16),
    rows: u16,
    first: &str,
    last: &str,
) {
    assert_eq!(text(cells, x, y, 72), top(72));
    assert_eq!(text(cells, x, y + 1, 72), row(first));
    assert_eq!(text(cells, x, y + rows, 72), row(last));
    assert_eq!(text(cells, x, y + rows + 1, 72), bottom(72));
    assert_eq!(attributes(cells, x, y + 1, 2), [0x50, 0x50]);
    assert_eq!(attributes(cells, x + 2, y + 1, 68), [0x0f; 68]);
    if rows > 1 {
        assert_eq!(attributes(cells, x + 2, y + 2, 68), [0x5f; 68]);
    }
}

/// Whether a header list is open: its function bar has Update.
fn list_open(app: &mut Ui<MemorySource>) -> bool {
    matches!(app.dialog, Some(Dialog::Analysis(_)))
        && screen(app, 80, 25)
            .lines()
            .last()
            .is_some_and(|footer| footer.contains("9Update"))
}

fn open_list(original: &[u8]) -> Ui<MemorySource> {
    let mut app = ui(original);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(3));
    assert!(list_open(&mut app), "{}", screen(&mut app, 100, 35));
    app
}

/// The function bar of the lists: 1Help 3Edit 4Undo 5Gl/Loc 9Update.
fn assert_list_keys(app: &mut Ui<MemorySource>) {
    let footer = screen(app, 80, 25).lines().last().unwrap().to_owned();
    for caption in ["1Help", "3Edit", "4Undo", "5Gl/Loc", "9Update"] {
        assert!(footer.contains(caption), "{footer}");
    }
    assert!(!footer.contains("PrgTbl"), "{footer}");
}

#[test]
fn elf64_f3_list_matches_hiew_cells_at_80x25_and_100x35() {
    let original = elf::elf(64, false, 2);
    let mut app = open_list(&original);
    let first = "00000000: Signature                            464C457F/1179403647";
    let last = "0000003E: String table index                   0006/6";
    let cells = screen_cells(&mut app, 80, 25);
    assert_list(&cells, (4, 3), 17, first, &text(&cells, 6, 20, 68));
    assert!(text(&cells, 6, 20, 68).starts_with("0000003E: String table index"));
    let all = screen(&mut app, 80, 25);
    for line in [
        "00000004: File class                           02/64-bit",
        "00000005: Data encoding                        01/Little endian",
        "00000010: Type                                 0002/Executable",
        "00000018: Entry point                          00000000`",
        "00000030: Module flags                         00000000/0",
        "00000034: Size of header                       0040/64",
    ] {
        assert!(all.contains(line), "{all}");
    }
    assert!(cells_text_row(&cells, 0).contains("FWO"));
    assert_list_keys(&mut app);
    let cells = screen_cells(&mut app, 100, 35);
    assert_eq!(text(&cells, 14, 8, 72), top(72));
    assert_eq!(text(&cells, 14, 9, 72), row(first));
    assert!(text(&cells, 16, 25, 68).starts_with(&last[..30]));
    assert_eq!(text(&cells, 14, 26, 72), bottom(72));
    key(&mut app, KeyCode::Esc);
    assert!(!list_open(&mut app));
    assert!(matches!(app.dialog, Some(Dialog::Analysis(_))));
    assert_unchanged(&mut app, &original);
}

fn cells_text_row(cells: &ratatui::buffer::Buffer, y: u16) -> String {
    text(cells, 0, y, cells.area.width)
}

#[test]
fn elf32_f3_list_uses_the_32_bit_offsets() {
    let original = elf::elf(32, false, 2);
    let mut app = open_list(&original);
    let all = screen(&mut app, 80, 25);
    for line in [
        "00000004: File class                           01/32-bit",
        "00000018: Entry point                          ",
        "0000001C: Program header table                 ",
        "00000024: Module flags                         00000000/0",
        "00000028: Size of header                       0034/52",
        "00000032: String table index                   ",
    ] {
        assert!(all.contains(line), "{line}\n{all}");
    }
    assert_unchanged(&mut app, &original);
}

#[test]
fn elf_name_rows_open_hiews_lists_and_update_stages_the_header() {
    let original = elf::elf(64, false, 2);
    let mut app = open_list(&original);
    for _ in 0..4 {
        key(&mut app, KeyCode::Down);
    }
    key(&mut app, KeyCode::F(3));
    let cells = screen_cells(&mut app, 80, 25);
    assert_eq!(text(&cells, 30, 3, 20), top(20));
    assert_eq!(text(&cells, 30, 4, 20), "║ None             ║");
    assert_eq!(text(&cells, 30, 8, 20), "║ Core             ║");
    assert_eq!(text(&cells, 30, 21, 20), bottom(20));
    assert_eq!(attributes(&cells, 32, 4, 16), [0x0f; 16]);
    assert_eq!(attributes(&cells, 32, 5, 16), [0x31; 16]);
    let wide = screen_cells(&mut app, 100, 35);
    assert_eq!(text(&wide, 40, 3, 20), top(20));
    assert_eq!(text(&wide, 40, 31, 20), bottom(20));
    // The list starts at its first name, as in HIEW 8.63.
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert!(
        screen(&mut app, 80, 25)
            .contains("00000010: Type                                 0001/Relocatable")
    );
    // Machine: None, Intel 386, ARM, x86-64.
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::F(3));
    let names = screen(&mut app, 80, 25);
    for name in ["║ Intel 386", "║ ARM ", "║ x86-64"] {
        assert!(names.contains(name), "{names}");
    }
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert!(
        screen(&mut app, 80, 25)
            .contains("00000012: Machine                              0028/ARM")
    );
    assert_eq!(bytes(&mut app), original);
    key(&mut app, KeyCode::F(9));
    let mut changed = original.clone();
    changed[0x10] = 1;
    changed[0x12] = 40;
    assert_eq!(bytes(&mut app), changed);
    assert!(app.editor.is_editing());
    assert!(
        app.message
            .contains("ELF header staged | F9 saves | Esc discards")
    );
    assert!(app.dialog.is_none());
    control(&mut app, KeyCode::Char('z'));
    assert_eq!(bytes(&mut app), original);
}

#[test]
fn elf_entry_size_warnings_still_allow_a_repair_and_exact_undo() {
    for big in [false, true] {
        for (row, offset, input, size) in [(12, 0x36, "38", 56), (14, 0x3a, "40", 64)] {
            let corrected = elf::elf(64, big, 2);
            let mut original = corrected.clone();
            elf::put16(&mut original, offset, size + 1, big);
            let mut app = open_list(&original);
            for _ in 0..row {
                key(&mut app, KeyCode::Down);
            }
            type_text(&mut app, input);
            key(&mut app, KeyCode::Enter);
            assert_eq!(bytes(&mut app), original);
            key(&mut app, KeyCode::F(9));
            assert!(app.editor.is_editing());
            assert_eq!(bytes(&mut app), corrected);
            control(&mut app, KeyCode::Char('z'));
            assert_eq!(bytes(&mut app), original);
        }
    }
}

#[test]
fn elf_unknown_names_show_the_decimal_code() {
    let mut original = elf::elf(64, false, 2);
    original[0x12] = 0xb7;
    let mut app = open_list(&original);
    assert!(
        screen(&mut app, 80, 25)
            .contains("00000012: Machine                              00B7/(183)")
    );
}

#[test]
fn big_endian_elf_list_reads_and_stores_in_the_file_order() {
    let original = elf::elf(32, true, 2);
    let mut app = open_list(&original);
    let all = screen(&mut app, 80, 25);
    assert!(
        all.contains("00000010: Type                                 0002/Executable"),
        "{all}"
    );
    assert!(all.contains("00000005: Data encoding                        02/Big endian"));
    for _ in 0..13 {
        key(&mut app, KeyCode::Down);
    }
    // Program header table entry count, two bytes.
    type_text(&mut app, "103");
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::F(9));
    let mut changed = original.clone();
    changed[0x2c..0x2e].copy_from_slice(&[0x01, 0x03]);
    assert_eq!(bytes(&mut app), changed);
}

#[test]
fn macho_f3_lists_start_after_the_magic() {
    for (cpu, rows, small, wide) in [(0x0100_0007, 7, (4, 8), (14, 13)), (7, 6, (4, 9), (14, 14))] {
        let original = macho_images::main_entry(cpu, false);
        let mut app = open_list(&original);
        let cells = screen_cells(&mut app, 80, 25);
        let first = format!("00000004: CPU type                             {cpu:08X}/{cpu}");
        let last = text(&cells, small.0 + 2, small.1 + rows, 68);
        assert_list(&cells, small, rows, &first, &last);
        let expected_last = if rows == 7 {
            "0000001C: (reserved)                           00000000/0"
        } else {
            "00000018: Module flags                         "
        };
        assert!(last.starts_with(expected_last), "{last}");
        let all = screen(&mut app, 80, 25);
        assert!(all.contains("0000000C: Type                                 00000002/2"));
        assert!(!all.contains("Magic"), "{all}");
        let cells = screen_cells(&mut app, 100, 35);
        assert_eq!(text(&cells, wide.0, wide.1, 72), top(72));
        assert_eq!(text(&cells, wide.0, wide.1 + rows + 1, 72), bottom(72));
        // Every row is a number, CPU type included.
        key(&mut app, KeyCode::F(3));
        assert!(screen(&mut app, 80, 25).contains("CPU type"));
        assert!(!screen(&mut app, 80, 25).contains("║ x86-64"));
        key(&mut app, KeyCode::Esc);
        key(&mut app, KeyCode::Esc);
        assert_unchanged(&mut app, &original);
    }
}

#[test]
fn ne_f3_list_matches_hiew_rows_and_os_names() {
    let original = ne::ne();
    let mut app = open_list(&original);
    let cells = screen_cells(&mut app, 80, 25);
    let last = text(&cells, 6, 20, 68);
    assert_list(
        &cells,
        (4, 3),
        17,
        "00000080: Signature                            454E/17742",
        &last,
    );
    assert!(
        last.starts_with("0000009E: Entries in Module Reference          0000/0"),
        "{last}"
    );
    let cells = screen_cells(&mut app, 100, 35);
    assert_eq!(text(&cells, 14, 3, 72), top(72));
    assert_eq!(text(&cells, 14, 31, 72), bottom(72));
    // Scrolling follows the size of the last drawn screen.
    let _ = screen(&mut app, 80, 25);
    key(&mut app, KeyCode::End);
    let all = screen(&mut app, 80, 25);
    for line in [
        "000000B6: OS type                              02/Windows",
        "000000B7: Other flags                          00/0",
        "000000BF: Expected Windows version major       00/0",
    ] {
        assert!(all.contains(line), "{all}");
    }
    for _ in 0..6 {
        key(&mut app, KeyCode::Up);
    }
    // HIEW 8.63 keeps the list where End left it.
    let cells = screen_cells(&mut app, 80, 25);
    assert!(text(&cells, 6, 4, 68).starts_with("000000A0: Size of non-res.name"));
    key(&mut app, KeyCode::F(3));
    let names = screen(&mut app, 80, 25);
    for name in ["║ OS/2", "║ Windows ", "║ MS-DOS 4.x", "║ Windows386"] {
        assert!(names.contains(name), "{names}");
    }
    key(&mut app, KeyCode::End);
    key(&mut app, KeyCode::Enter);
    assert!(
        screen(&mut app, 80, 25)
            .contains("000000B6: OS type                              04/Windows386")
    );
    key(&mut app, KeyCode::F(9));
    let mut changed = original.clone();
    changed[0xb6] = 4;
    assert_eq!(bytes(&mut app), changed);
    assert!(app.message.contains("NE header staged"));
}

#[test]
fn ne_flags_rows_open_the_one_byte_bit_editor() {
    let original = ne::ne();
    let mut app = open_list(&original);
    for _ in 0..6 {
        key(&mut app, KeyCode::Down);
    }
    key(&mut app, KeyCode::F(3));
    let frame = screen(&mut app, 80, 25);
    assert!(frame.contains("Program flags"), "{frame}");
    assert!(frame.contains("00000000 ▌ 00"), "{frame}");
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, &original);
}

#[test]
fn linear_f3_lists_match_hiew_cpu_and_os_names() {
    for lx in [false, true] {
        let original = linear::sample(lx);
        let mut app = open_list(&original);
        let signature = if lx { "584C/22604" } else { "454C/17740" };
        let cells = screen_cells(&mut app, 80, 25);
        let last = text(&cells, 6, 20, 68);
        assert_list(
            &cells,
            (4, 3),
            17,
            &format!("00000140: Signature                            {signature}"),
            &last,
        );
        let all = screen(&mut app, 80, 25);
        assert!(all.contains("00000148: CPU type                             0002/80386"));
        let os = if lx { "0001/OS/2" } else { "0004/Windows386" };
        assert!(
            all.contains(&format!(
                "0000014A: OS type                              {os}"
            )),
            "{all}"
        );
        assert!(all.contains("0000016C: Page offset shift/Bytes on last page"));
        key(&mut app, KeyCode::End);
        assert!(
            screen(&mut app, 100, 35)
                .contains("000001EC: Stack allocation                     00000000/0")
        );
        key(&mut app, KeyCode::Home);
        for _ in 0..4 {
            key(&mut app, KeyCode::Down);
        }
        key(&mut app, KeyCode::F(3));
        let names = screen(&mut app, 80, 25);
        for name in ["║ 80286", "║ Pentium", "║ i860xp", "║ MIPS-III"] {
            assert!(names.contains(name), "{names}");
        }
        for _ in 0..4 {
            key(&mut app, KeyCode::Down);
        }
        key(&mut app, KeyCode::Enter);
        assert!(screen(&mut app, 80, 25).contains("0020/i860"));
        key(&mut app, KeyCode::F(9));
        let mut changed = original.clone();
        changed[0x148] = 0x20;
        assert_eq!(bytes(&mut app), changed);
        let what = if lx {
            "LX header staged"
        } else {
            "LE header staged"
        };
        assert!(app.message.contains(what), "{}", app.message);
    }
}

#[test]
fn netware_f3_list_matches_hiew_cells_and_type_names() {
    let original = netware::netware(0);
    let mut app = open_list(&original);
    let cells = screen_cells(&mut app, 80, 25);
    let last = text(&cells, 6, 20, 68);
    assert_list(
        &cells,
        (4, 3),
        17,
        "00000018: Module version                       00000004/4",
        &last,
    );
    let cells = screen_cells(&mut app, 100, 35);
    assert_eq!(text(&cells, 14, 5, 72), top(72));
    assert_eq!(text(&cells, 14, 29, 72), bottom(72));
    assert!(
        text(&cells, 16, 28, 68)
            .starts_with("0000007E: Module flags                         00000000/0")
    );
    key(&mut app, KeyCode::End);
    key(&mut app, KeyCode::Up);
    assert!(
        screen(&mut app, 80, 25)
            .contains("0000007A: Type                                 0000/Generic NLM")
    );
    key(&mut app, KeyCode::F(3));
    let cells = screen_cells(&mut app, 80, 25);
    assert_eq!(text(&cells, 28, 3, 24), top(24));
    assert_eq!(text(&cells, 28, 9, 24), "║ Mirrored server link ║");
    let wide = screen_cells(&mut app, 100, 35);
    assert_eq!(text(&wide, 38, 3, 24), top(24));
    key(&mut app, KeyCode::End);
    key(&mut app, KeyCode::Enter);
    assert!(screen(&mut app, 80, 25).contains("000A/OS reserved"));
    // HIEW 8.63 keeps the last cell of a row blank.
    key(&mut app, KeyCode::F(3));
    for _ in 0..3 {
        key(&mut app, KeyCode::Down);
    }
    key(&mut app, KeyCode::Enter);
    let cells = screen_cells(&mut app, 80, 25);
    let y = (3..22)
        .find(|&y| text(&cells, 6, y, 14) == "0000007A: Type")
        .unwrap();
    assert_eq!(
        text(&cells, 6, y, 68),
        "0000007A: Type                                 0003/Name space supp "
    );
    assert_eq!(attributes(&cells, 6, y, 68), [0x0e; 68]);
    key(&mut app, KeyCode::F(9));
    let mut changed = original.clone();
    changed[0x7a] = 3;
    assert_eq!(bytes(&mut app), changed);
    assert!(app.message.contains("NetWare header staged"));
}

#[test]
fn dos_program_and_nested_stub_windows_open_the_dos_list() {
    // The MZ window of a DOS program, and OldHdr of NE, LE and LX images.
    let cases = [
        (dos::mz(), false, "00000018: Relocations table address"),
        (
            ne::ne(),
            true,
            "0000003C: NewExe offset                        00000080/128",
        ),
        (
            linear::sample(false),
            true,
            "0000003C: NewExe offset                        00000140/320",
        ),
        (
            linear::sample(true),
            true,
            "0000003C: NewExe offset                        00000140/320",
        ),
    ];
    for (original, stub, line) in cases {
        let mut app = ui(&original);
        key(&mut app, KeyCode::F(8));
        if stub {
            key(&mut app, KeyCode::F(8));
        }
        key(&mut app, KeyCode::F(3));
        let cells = screen_cells(&mut app, 80, 25);
        assert_eq!(text(&cells, 4, 4, 72), top(72));
        assert!(
            text(&cells, 6, 5, 68)
                .starts_with("00000000: Signature                            5A4D/23117"),
            "{}",
            screen(&mut app, 80, 25)
        );
        assert!(
            screen(&mut app, 80, 25).contains(line),
            "{}",
            screen(&mut app, 80, 25)
        );
        let cells = screen_cells(&mut app, 100, 35);
        assert_eq!(text(&cells, 14, 9, 72), top(72));
        assert_list_keys(&mut app);
        key(&mut app, KeyCode::Esc);
        assert_unchanged(&mut app, &original);
    }
}

#[test]
fn header_lists_are_unavailable_read_only() {
    for original in [
        elf::elf(64, false, 2),
        macho_images::main_entry(7, false),
        ne::ne(),
        linear::sample(true),
        netware::netware(0),
        dos::mz(),
    ] {
        let editor = Editor::new(Document::new(MemorySource::new(original.clone())), true);
        let mut app = Ui::new(editor, "read-only.bin".into());
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(3));
        assert!(!list_open(&mut app), "{}", screen(&mut app, 80, 25));
        assert!(matches!(app.dialog, Some(Dialog::Analysis(_))));
        assert_unchanged(&mut app, &original);
    }
}

/// Find the frame whose top-left corner is the first `╔` of a row with the
/// given width.
fn frame_at(cells: &ratatui::buffer::Buffer, width: u16, height: u16) -> Option<(u16, u16)> {
    let area = cells.area;
    for y in 0..area.height {
        for x in 0..area.width.saturating_sub(width - 1) {
            if text(cells, x, y, width) == top(width)
                && y + height - 1 < area.height
                && text(cells, x, y + height - 1, width) == bottom(width)
            {
                return Some((x, y));
            }
        }
    }
    None
}

#[test]
fn list_editors_sit_where_hiew_draws_them() {
    // ELF64: Entry point opens the 22-digit value editor, Module flags the
    // four-group bit editor.
    for (size, entry, bits) in [
        ((80, 25), (4, 13), (15, 9)),
        ((100, 35), (14, 18), (25, 14)),
    ] {
        let mut app = open_list(&elf::elf(64, false, 2));
        let _ = screen(&mut app, size.0, size.1);
        for _ in 0..7 {
            key(&mut app, KeyCode::Down);
        }
        key(&mut app, KeyCode::F(3));
        let cells = screen_cells(&mut app, size.0, size.1);
        assert_eq!(frame_at(&cells, 72, 3), Some(entry), "{size:?}");
        let (x, y) = entry;
        assert!(text(&cells, x, y + 1, 72).contains("Entry point"));
        key(&mut app, KeyCode::Esc);
        for _ in 0..3 {
            key(&mut app, KeyCode::Down);
        }
        key(&mut app, KeyCode::F(3));
        let cells = screen_cells(&mut app, size.0, size.1);
        assert_eq!(frame_at(&cells, 50, 3), Some(bits), "{size:?}");
        assert_eq!(
            text(&cells, bits.0, bits.1 + 1, 50),
            "║ 00000000 00000000 00000000 00000000 ▌ 00000000 ║"
        );
    }
    // NetWare Module flags, the last row.
    for (size, bits) in [((80, 25), (15, 11)), ((100, 35), (25, 16))] {
        let mut app = open_list(&netware::netware(0));
        let _ = screen(&mut app, size.0, size.1);
        key(&mut app, KeyCode::End);
        key(&mut app, KeyCode::F(3));
        let cells = screen_cells(&mut app, size.0, size.1);
        assert_eq!(frame_at(&cells, 50, 3), Some(bits), "{size:?}");
    }
    // NE Other flags, one byte.
    let mut app = open_list(&ne::ne());
    let _ = screen(&mut app, 80, 25);
    key(&mut app, KeyCode::End);
    for _ in 0..5 {
        key(&mut app, KeyCode::Up);
    }
    key(&mut app, KeyCode::F(3));
    let cells = screen_cells(&mut app, 80, 25);
    assert_eq!(frame_at(&cells, 50, 3), Some((15, 10)));
    assert_eq!(
        text(&cells, 15, 11, 50),
        "║                            00000000 ▌ 00       ║"
    );
}
