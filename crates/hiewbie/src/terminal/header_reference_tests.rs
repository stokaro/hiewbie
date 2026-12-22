//! Regressions for the paired H21 PE, TE, ELF, and Mach-O header replays.
//!
//! The expected titles are the cells that licensed HIEW 8.63 drew for the same
//! generated files at 80×25; `docs/evidence/hiew-8.63-windows-header-workflows.json`
//! records the replay.

use super::analysis::AnalysisPage;
use super::structures::corpus;
use super::*;

fn fixture(name: &str) -> Vec<u8> {
    corpus::corpus()
        .into_iter()
        .find_map(|(file, bytes)| (file == name).then_some(bytes))
        .unwrap_or_else(|| panic!("missing fixture {name}"))
}

/// The 26 title cells before the product name hold the format and address.
fn title_position(app: &mut Ui<MemorySource>) -> String {
    let text = screen(app, 80, 25);
    let title: Vec<char> = text.lines().next().unwrap_or_default().chars().collect();
    let end = title
        .iter()
        .position(|&cell| cell == '│')
        .expect("title separator");
    title[end.saturating_sub(26)..end]
        .iter()
        .collect::<String>()
        .trim()
        .to_owned()
}

#[test]
fn executable_titles_label_the_format_and_show_mapped_addresses() {
    for (name, expected) in [
        ("elf32-linked", "ELF.00400000"),
        ("elf32-object", "ELF 00000000"),
        ("elf64-linked", "E64.00000000`00400000"),
        ("elf64-object", "E64 00000000`00000000"),
        ("macho32-main", "MCH.00001000"),
        ("macho32-thread", "MCH.00001000"),
        ("macho64-main", "M64.00000000`00001000"),
        ("macho64-thread", "M64.00000000`00001000"),
        ("macho64-high-vm", "M64 00000000`00000000"),
        ("macho64-relocatable", "M64 00000000`00000000"),
    ] {
        let original = fixture(name);
        let mut app = ui(&original);
        app.dispatch(Command::SetMode(ViewMode::Text));
        assert_eq!(title_position(&mut app), expected, "{name} Text title");
        app.dispatch(Command::SetMode(ViewMode::Hex));
        assert_eq!(title_position(&mut app), expected, "{name} Hex title");
        assert_unchanged(&mut app, &original);
    }
}

#[test]
fn te_titles_apply_the_stripped_header_bias() {
    let mut app = ui(&fixture("te-x86"));
    app.dispatch(Command::SetMode(ViewMode::Hex));
    // The TE header loads 0F8h bytes into the image, where the stripped PE
    // headers ended. HIEW 8.63 shows the image base (.00400000) here.
    assert_eq!(title_position(&mut app), "TE .004000F8");
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(5));
    // Entry RVA 1010h minus the 0F8h stripped-header bias.
    assert_eq!(app.editor.cursor(), FileOffset::new(0xf18));
    assert_eq!(title_position(&mut app), "TE .00401010");
}

#[test]
fn escape_returns_from_a_portable_table_to_the_header() {
    use crate::terminal::analysis::AnalysisPage;

    for (name, open, table) in [
        ("te-x86", 6, AnalysisPage::Regions),
        ("elf64-linked", 4, AnalysisPage::ElfPrograms),
        ("elf64-linked", 6, AnalysisPage::ElfSections),
        ("elf64-linked", 7, AnalysisPage::ElfLibraries),
        ("macho64-main", 10, AnalysisPage::LoadCommands),
        ("macho64-main", 11, AnalysisPage::MachOSegments),
        ("macho64-relocatable", 6, AnalysisPage::MachOSections),
    ] {
        let mut app = ui(&fixture(name));
        app.dispatch(Command::SetMode(ViewMode::Hex));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(open));
        let page = |app: &Ui<MemorySource>| match &app.dialog {
            Some(Dialog::Analysis(dialog)) => Some(dialog.page),
            _ => None,
        };
        assert_eq!(page(&app), Some(table), "{name} F{open}");
        key(&mut app, KeyCode::Esc);
        assert_eq!(page(&app), Some(AnalysisPage::Overview), "{name} first Esc");
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none(), "{name} second Esc closes the header");
        assert_eq!(app.editor.cursor(), FileOffset::new(0), "{name} cursor");
    }
}

#[test]
fn a_section_table_opens_on_the_cursor_section() {
    use crate::terminal::analysis::AnalysisPage;

    let selection = |app: &Ui<MemorySource>| match &app.dialog {
        Some(Dialog::Analysis(dialog)) if dialog.page == AnalysisPage::Regions => {
            Some(dialog.selected)
        }
        _ => None,
    };
    let mut app = ui(&fixture("te-x86"));
    app.dispatch(Command::SetMode(ViewMode::Hex));
    // ObjTbl lists the section headers; .data is the second.
    let data = 1;

    // HIEW 8.63 selects .data in ObjTbl after F5 1F08 moves into it.
    app.dispatch(Command::GotoFileTarget(FileOffset::new(0x1f08)));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(6));
    assert_eq!(selection(&app), Some(data));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);

    // It does not remember a row that was only highlighted.
    app.dispatch(Command::GotoFileTarget(FileOffset::new(0)));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(6));
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(6));
    assert_eq!(selection(&app), Some(0));
}

#[test]
fn mach_o_entry_opens_decode_while_elf_and_te_stay_in_hex() {
    for (name, mode, cursor, title) in [
        ("macho32-main", ViewMode::Code, 0x500, "a32 MCH.00001500"),
        (
            "macho64-thread",
            ViewMode::Code,
            0x500,
            "a64 M64.00000000`00001500",
        ),
        (
            "elf64-linked",
            ViewMode::Hex,
            0x200,
            "E64.00000000`00400200",
        ),
        ("te-x86", ViewMode::Hex, 0xf18, "TE .00401010"),
    ] {
        let original = fixture(name);
        let mut app = ui(&original);
        app.dispatch(Command::SetMode(ViewMode::Hex));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(5));
        assert!(app.dialog.is_none(), "{name} F5 closes the header");
        assert_eq!(app.editor.cursor(), FileOffset::new(cursor), "{name} entry");
        assert_eq!(app.editor.mode(), mode, "{name} mode");
        assert_eq!(title_position(&mut app), title, "{name} title");
        assert_unchanged(&mut app, &original);
    }
}

/// The frame of the table drawn at `(x, y)`: the top border and the rows that
/// follow it, `width` cells each.
fn table_frame(app: &mut Ui<MemorySource>, x: usize, y: usize, width: usize) -> Vec<String> {
    sized_table_frame(app, (80, 25), x, y, width)
}

fn sized_table_frame(
    app: &mut Ui<MemorySource>,
    (columns, rows): (u16, u16),
    x: usize,
    y: usize,
    width: usize,
) -> Vec<String> {
    screen(app, columns, rows)
        .lines()
        .skip(y)
        .map(|line| line.chars().skip(x).take(width).collect::<String>())
        .take_while(|line| !line.starts_with(' '))
        .scan(false, |closed, line| {
            if *closed {
                return None;
            }
            *closed = line.starts_with('╚');
            Some(line)
        })
        .collect()
}

fn analysis_page(app: &Ui<MemorySource>) -> Option<(AnalysisPage, usize)> {
    match &app.dialog {
        Some(Dialog::Analysis(dialog)) => Some((dialog.page, dialog.selected)),
        _ => None,
    }
}

#[test]
fn elf_program_and_section_tables_use_the_hiew_layout() {
    // Frames drawn by HIEW 8.63 at 80x25 for the same generated files (#388).
    let elf32_programs = [
        "╔═ Num Type      Offset  VirtAddr PhysAddr FileSize MemSize  Flg  Algn═╗",
        "║    0 LOAD     00000000 00400000 00400000 00000800 00001000 RWX  4096 ║",
        "║    1 TLS      00000000 00400900 00400900 00000000 00000040 R..     8 ║",
    ];
    let elf64_programs = [
        "╔═ Num Type Flg      Offset            VirtAddr          PhysAddr ═════╗",
        "║    0 LOAD RWX 00000000`00000000 00000000`00400000 00000000`00400000  ║",
        "║    1 TLS  R.. 00000000`00000000 00000000`00400900 00000000`00400900  ║",
    ];
    let elf32_sections = [
        "╔═ Num     Name     Type Flg VirtAddr  Offset    Size   Link Info Algn═╗",
        "║    0              NULL ... 00000000 00000000 00000000    0    0    0 ║",
        "║    1 .text        PROG XA. 00400200 00000200 00000040    0    0   16 ║",
        "║    2 .data        PROG .AW 00400280 00000280 00000040    0    0    8 ║",
        "║    3 .rel.text    REL  ... 00000000 00000300 00000010    4    1    4 ║",
        "║    4 .symtab      SYM  ... 00000000 00000380 00000050    5    1    4 ║",
        "║    5 .strtab      STR  ... 00000000 00000400 0000001C    0    0    1 ║",
        "║    6 .shstrtab    STR  ... 00000000 00000430 0000004B    0    0    1 ║",
        "║    7 .symtab_shnd (18) ... 00000000 000004B0 00000014    4    0    4 ║",
        "║    8 .tbss        BSS  .AW 00400900 00000000 00000040    0    0    8 ║",
        "║    9 .relr        (19) ... 00000000 000004D0 00000008    0    0    4 ║",
    ];
    let elf64_sections = [
        "╔═ Num Name              Type Flg      VirtAddr          Offset ═══════╗",
        "║    0                   NULL ... 00000000`00000000 00000000`00000000  ║",
        "║    1 .text             PROG XA. 00000000`00400200 00000000`00000200  ║",
        "║    2 .data             PROG .AW 00000000`00400280 00000000`00000280  ║",
        "║    3 .rela.text        RELA ... 00000000`00000000 00000000`00000300  ║",
        "║    4 .symtab           SYM  ... 00000000`00000000 00000000`00000380  ║",
        "║    5 .strtab           STR  ... 00000000`00000000 00000000`00000400  ║",
        "║    6 .shstrtab         STR  ... 00000000`00000000 00000000`00000430  ║",
        "║    7 .symtab_shndx     (18) ... 00000000`00000000 00000000`000004B0  ║",
        "║    8 .tbss             BSS  .AW 00000000`00400900 00000000`00000000  ║",
        "║    9 .relr             (19) ... 00000000`00000000 00000000`000004D0  ║",
    ];
    for (name, open, expected) in [
        ("elf32-linked", 4, &elf32_programs[..]),
        ("elf64-linked", 4, &elf64_programs[..]),
        ("elf32-linked", 6, &elf32_sections[..]),
        ("elf64-linked", 6, &elf64_sections[..]),
    ] {
        let mut app = ui(&fixture(name));
        app.dispatch(Command::SetMode(ViewMode::Hex));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(open));
        let frame = table_frame(&mut app, 4, 5, 72);
        assert_eq!(frame.len(), 16, "{name} F{open}: the frame is 72x16");
        assert_eq!(&frame[..expected.len()], expected, "{name} F{open}");
        // The cursor at offset 0 is outside every section, as in HIEW.
        let bottom = frame.last().unwrap();
        assert_eq!(bottom.contains("Offset out"), open == 6, "{name}: {bottom}");
        // At 100x35 HIEW draws the same frame at column 14, row 10.
        let wide = sized_table_frame(&mut app, (100, 35), 14, 10, 72);
        assert_eq!(
            &wide[..expected.len()],
            expected,
            "{name} F{open} at 100x35"
        );
    }
}

#[test]
fn elf_section_table_follows_links_and_stored_offsets() {
    let mut app = ui(&fixture("elf64-linked"));
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(6));
    for _ in 0..3 {
        key(&mut app, KeyCode::Down);
    }
    // HIEW 8.63: .rela.text GoLink selects .symtab (sh_link 4), whose GoInfo
    // selects .text (sh_info 1); Enter opens .text at 200h.
    key(&mut app, KeyCode::F(6));
    assert_eq!(analysis_page(&app), Some((AnalysisPage::ElfSections, 4)));
    key(&mut app, KeyCode::F(7));
    assert_eq!(analysis_page(&app), Some((AnalysisPage::ElfSections, 1)));
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0x200));

    // Reopening selects the section under the cursor.
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(6));
    assert_eq!(analysis_page(&app), Some((AnalysisPage::ElfSections, 1)));

    // A program header goes to its stored offset even without file bytes.
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(4));
    assert_eq!(analysis_page(&app), Some((AnalysisPage::ElfPrograms, 0)));
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0));
}

#[test]
fn elf_object_section_table_lists_inactive_entries() {
    // HIEW 8.63 lists the object's trailing SHT_NULL entry as row 9.
    let mut app = ui(&fixture("elf32-object"));
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(6));
    let frame = table_frame(&mut app, 4, 5, 72);
    assert_eq!(
        frame[9..11],
        [
            "║    8 .tbss        BSS  .AW 00000200 00000000 00000040    0    0    8 ║",
            "║    9              NULL ... 00000000 00000000 00000000    0    0    0 ║",
        ]
    );
}

#[test]
fn elf_objects_disable_the_program_table() {
    let mut app = ui(&fixture("elf64-object"));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(4));
    assert_eq!(analysis_page(&app), Some((AnalysisPage::Overview, 0)));
    assert!(
        app.message.contains("no program headers"),
        "{}",
        app.message
    );
    // Hiewbie's own field list moved to Alt+F4.
    alt(&mut app, KeyCode::F(4));
    assert_eq!(
        analysis_page(&app).map(|(page, _)| page),
        Some(AnalysisPage::Fields)
    );
}

#[test]
fn macho_segment_section_and_flag_tables_use_the_hiew_layout() {
    let segments32 = [
        "╔═  Segment name    MemAddr  MemSize FileOffs FileSize NSect Max Ini═╗",
        "║ __TEXT           00001000 00001000 00000000 00000800     0 rwx rwx ║",
        "╚════════════════════════════════════════════════════════════════════╝",
    ];
    let segments64 = [
        "╔═  Segment name     Memory address    Memory Size     NSect Max Ini═╗",
        "║ __TEXT           00000000`00001000 00000000`00001000     0 rwx rwx ║",
        "╚════════════════════════════════════════════════════════════════════╝",
    ];
    for (name, expected) in [("macho32-main", segments32), ("macho64-main", segments64)] {
        let mut app = ui(&fixture(name));
        app.dispatch(Command::SetMode(ViewMode::Hex));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(11));
        assert_eq!(table_frame(&mut app, 5, 11, 70), expected, "{name}");
    }

    let mut app = ui(&fixture("macho64-relocatable"));
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(6));
    // At 100x35 HIEW draws the section table at column 15, row 16.
    assert_eq!(
        sized_table_frame(&mut app, (100, 35), 15, 16, 70)[1],
        "║ __text           00000000`00001000 00000080 00000400    4 80000400 ║"
    );
    assert_eq!(
        table_frame(&mut app, 5, 11, 70),
        [
            "╔═  Section name     Memory address    Size    Offset  Algn   Attr  ═╗",
            "║ __text           00000000`00001000 00000080 00000400    4 80000400 ║",
            "║ __data           00000000`00001100 00000080 00000500    4 00000000 ║",
            "╚═ Offset out ═══════════════════════════════════════════════════════╝",
        ]
    );
    key(&mut app, KeyCode::F(2));
    assert_eq!(
        table_frame(&mut app, 5, 11, 69),
        [
            "╔═══════════════════════════════════════════════════════════════════╗",
            "║ 80000000:PURE_INSTRUCTIONS      │ 00000400:SOME_INSTRUCTIONS      ║",
            "║                                 │ 00000000:REGULAR                ║",
            "╚═══════════════════════════════════════════════════════════════════╝",
        ]
    );
    // Escape returns from the flags to the section table, then SegTbl's Escape
    // returns to the header.
    key(&mut app, KeyCode::Esc);
    assert_eq!(analysis_page(&app), Some((AnalysisPage::MachOSections, 0)));
    key(&mut app, KeyCode::F(11));
    assert_eq!(
        table_frame(&mut app, 5, 11, 70),
        [
            "╔═  Segment name     Memory address    Memory Size     NSect Max Ini═╗",
            "║                  00000000`00001000 00000000`00000300     2 rwx rwx ║",
            "╚═ Offset out ═══════════════════════════════════════════════════════╝",
        ]
    );
    key(&mut app, KeyCode::Esc);
    assert_eq!(analysis_page(&app), Some((AnalysisPage::Overview, 0)));
}

#[test]
fn macho_header_keys_reach_the_header_load_commands_and_segments() {
    let mut app = ui(&fixture("macho64-main"));
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app.dispatch(Command::Goto(FileOffset::new(0x500)));
    key(&mut app, KeyCode::F(8));
    // The corpus sets no header flags, and HIEW ignores F2 there.
    key(&mut app, KeyCode::F(2));
    assert_eq!(analysis_page(&app), Some((AnalysisPage::Overview, 0)));
    assert!(app.message.contains("sets no flags"), "{}", app.message);
    // F4 GoHdr closes the header on the Mach-O header bytes.
    key(&mut app, KeyCode::F(4));
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0));

    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.editor.cursor(), FileOffset::new(0x500));

    // F10 LdCmd follows the second command (LC_MAIN at 68h), as in HIEW.
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(10));
    assert_eq!(analysis_page(&app), Some((AnalysisPage::LoadCommands, 0)));
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0x68));

    // F11 SegTbl follows __TEXT to its stored offset.
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(11));
    assert_eq!(analysis_page(&app), Some((AnalysisPage::MachOSegments, 0)));
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0));
}

#[test]
fn symbol_tables_use_the_hiew_layout() {
    // Frames drawn by HIEW 8.63 for the same generated files (#391).
    let elf32 = [
        "╔═Sec   Num Name                     Value    Size     Bind Type Index═╗",
        "║   4     0                          00000000 00000000 LOC  NONE     0 ║",
        "║   4     1 target                   00000008 00000004 GLOB OBJ      2 ║",
        "║   4     2 tls                      00000000 00000004 GLOB ?6       8 ║",
        "║   4     3 absolute                 00001234 00000004 GLOB OBJ    -15 ║",
        "║   4     4 common                   00000004 00000004 GLOB OBJ    -14 ║",
    ];
    let elf64 = [
        "╔═ Sec  Num Name                                   Bind Type Index ╗",
        "║   4     0                                        LOC  NONE     0 ║",
        "║   4     1 target                                 GLOB OBJ      2 ║",
        "║   4     2 tls                                    GLOB ?6       8 ║",
        "║   4     3 absolute                               GLOB OBJ    -15 ║",
        "║   4     4 common                                 GLOB OBJ    -14 ║",
    ];
    let elf64_wide = [
        "╔═ Sec  Num Name                                                       Bind Type Index ╗",
        "║   4     0                                                            LOC  NONE     0 ║",
        "║   4     1 target                                                     GLOB OBJ      2 ║",
    ];
    for (name, size, (x, y, width), expected, height) in [
        ("elf32-object", (80, 25), (4, 3, 72), &elf32[..], 19),
        ("elf32-object", (100, 35), (14, 3, 72), &elf32[..], 29),
        ("elf64-object", (80, 25), (6, 3, 68), &elf64[..], 19),
        ("elf64-object", (100, 35), (6, 3, 88), &elf64_wide[..], 29),
    ] {
        let mut app = ui(&fixture(name));
        app.dispatch(Command::SetMode(ViewMode::Hex));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(8));
        assert_eq!(analysis_page(&app), Some((AnalysisPage::SymbolTable, 0)));
        let frame = sized_table_frame(&mut app, size, x, y, width);
        assert_eq!(frame.len(), height, "{name} {size:?}");
        assert_eq!(&frame[..expected.len()], expected, "{name} {size:?}");
    }

    let mut app = ui(&fixture("macho64-relocatable"));
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(7));
    assert_eq!(
        table_frame(&mut app, 6, 11, 68),
        [
            "╔═ #### Tp Sec Desc    Value ══════════════════════════════════════╗",
            "║     0 0F   1 0000 00000000`00001004 _entry                       ║",
            "║     1 0F   2 0000 00000000`00001100 _target                      ║",
            "╚══════════════════════════════════════════════════════════════════╝",
        ]
    );
    assert_eq!(
        sized_table_frame(&mut app, (100, 35), 6, 16, 88)[1],
        "║     0 0F   1 0000 00000000`00001004 _entry                                           ║"
    );
}

/// A Mach-O image with one section and the given symbol names. `None` stores
/// a string index outside the string table.
fn macho_with_symbols(wide: bool, names: &[Option<&[u8]>]) -> Vec<u8> {
    let mut strings = vec![0];
    let mut symbols = Vec::new();
    let mut image = Vec::new();
    let word = |out: &mut Vec<u8>, value: u32| {
        out.extend_from_slice(&value.to_le_bytes());
    };
    let pointer = |out: &mut Vec<u8>, value: u32| {
        out.extend_from_slice(&value.to_le_bytes());
        if wide {
            out.extend_from_slice(&[0; 4]);
        }
    };
    for (index, name) in names.iter().enumerate() {
        let at = name.map_or(0xf0_0000, |_| strings.len() as u32);
        if let Some(name) = name {
            strings.extend_from_slice(name);
            strings.push(0);
        }
        word(&mut symbols, at);
        symbols.extend_from_slice(&[0x0f, 1, 0, 0]);
        pointer(&mut symbols, 0x1800 + index as u32);
    }
    let segment = if wide { 152 } else { 124 };
    let (magic, machine) = if wide {
        (0xfeed_facf, 0x100_0007)
    } else {
        (0xfeed_face, 7)
    };
    for value in [magic, machine, 3, 2, 2, segment + 24, 1] {
        word(&mut image, value);
    }
    if wide {
        word(&mut image, 0);
    }
    word(&mut image, if wide { 0x19 } else { 1 });
    word(&mut image, segment);
    image.extend_from_slice(b"__TEXT\0\0\0\0\0\0\0\0\0\0");
    for value in [0x1000, 0x1000, 0, 0x1000] {
        pointer(&mut image, value);
    }
    for value in [7, 5, 1, 0] {
        word(&mut image, value);
    }
    image.extend_from_slice(b"__text\0\0\0\0\0\0\0\0\0\0__TEXT\0\0\0\0\0\0\0\0\0\0");
    pointer(&mut image, 0x1800);
    pointer(&mut image, 0x100);
    for value in [0x800, 0, 0, 0, 0x8000_0400, 0, 0] {
        word(&mut image, value);
    }
    if wide {
        word(&mut image, 0);
    }
    let count = names.len() as u32;
    let table = 0x1000 + symbols.len() as u32;
    for value in [2, 24, 0x1000, count, table, strings.len() as u32] {
        word(&mut image, value);
    }
    image.resize(0x1000, 0);
    image.extend(symbols);
    image.extend(strings);
    image
}

/// #195: HIEW 8.63 ends a long Mach-O name with `>` one column before the
/// border, names a bad string index `nstrx_` and keeps the other rows.
#[test]
fn macho_symbol_rows_keep_long_and_unreadable_names_like_hiew() {
    let long = [&b"__ZN"[..], &[b'L'; 1500]].concat();
    for (wide, name) in [
        (false, "00001801 __ZNLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL> "),
        (true, "00000000`00001801 __ZNLLLLLLLLLLLLLLLLLLLLLLL> "),
    ] {
        let zeros = if wide { "00000000`" } else { "" };
        for (second, row) in [
            (Some(long.as_slice()), name.to_owned()),
            (None, format!("{zeros}00001801 nstrx_0F00000")),
        ] {
            let image = macho_with_symbols(wide, &[Some(b"_alpha"), second, Some(b"_gamma")]);
            let mut app = ui(&image);
            app.dispatch(Command::SetMode(ViewMode::Hex));
            key(&mut app, KeyCode::F(8));
            key(&mut app, KeyCode::F(7));
            let line = |text: &str| format!("║{text:<66}║");
            assert_eq!(
                table_frame(&mut app, 6, 10, 68),
                [
                    format!("╔═ #### Tp Sec Desc    Value {}╗", "═".repeat(38)),
                    line(&format!("     0 0F   1 0000 {zeros}00001800 _alpha")),
                    line(&format!("     1 0F   1 0000 {row}")),
                    line(&format!("     2 0F   1 0000 {zeros}00001802 _gamma")),
                    format!("╚{}╝", "═".repeat(66)),
                ]
            );
        }
    }
}

#[test]
fn symbol_table_enter_follows_symbols_and_skips_other_entries() {
    let mut app = ui(&fixture("elf32-linked"));
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(8));
    // The reserved null entry is not a symbol.
    key(&mut app, KeyCode::Enter);
    assert_eq!(analysis_page(&app), Some((AnalysisPage::SymbolTable, 0)));
    assert!(
        app.message.contains("not in the symbol view"),
        "{}",
        app.message
    );
    // HIEW 8.63 follows `target` to .00400288, file offset 288h.
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0x288));
    // Escape from the table returns to the header.
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::Esc);
    assert_eq!(analysis_page(&app), Some((AnalysisPage::Overview, 0)));
    // Hiewbie's parsed symbol list stays on N.
    key(&mut app, KeyCode::Char('n'));
    assert_eq!(
        analysis_page(&app).map(|(page, _)| page),
        Some(AnalysisPage::Symbols)
    );
}

#[test]
fn hdr_27_symbol_table_mask_keeps_the_selected_entry_and_follows_it() {
    let mut app = ui(&fixture("elf32-linked"));
    app.dispatch(Command::SetMode(ViewMode::Hex));
    let cursor = app.editor.cursor();
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(8));
    let complete = screen(&mut app, 80, 25);
    assert!(complete.contains("9Filter"), "{complete}");
    key(&mut app, KeyCode::Down);

    // The selected entry stays selected when the mask keeps it.
    key(&mut app, KeyCode::F(9));
    assert!(app.has_input_caret());
    app.paste("TAR?ET");
    key(&mut app, KeyCode::Enter);
    let filtered = screen(&mut app, 80, 25);
    assert_eq!(analysis_page(&app), Some((AnalysisPage::SymbolTable, 0)));
    assert!(filtered.contains("TAR?ET"), "{filtered}");
    assert!(filtered.contains("  1 target"), "{filtered}");
    assert!(!filtered.contains("LOC  NONE"), "{filtered}");

    // Escape in the field keeps the applied mask.
    key(&mut app, KeyCode::F(9));
    app.paste("zzz");
    key(&mut app, KeyCode::Esc);
    assert_eq!(screen(&mut app, 80, 25), filtered);

    // A mask without a match leaves an empty table and no place to go.
    key(&mut app, KeyCode::F(9));
    app.paste("no-such-name");
    key(&mut app, KeyCode::Enter);
    assert!(!screen(&mut app, 80, 25).contains("target"));
    key(&mut app, KeyCode::Enter);
    assert_eq!(analysis_page(&app), Some((AnalysisPage::SymbolTable, 0)));
    assert_eq!(app.editor.cursor(), cursor);

    // An empty field shows every entry again.
    key(&mut app, KeyCode::F(9));
    key(&mut app, KeyCode::PageUp);
    key(&mut app, KeyCode::Enter);
    assert!(screen(&mut app, 80, 25).contains("LOC  NONE"));

    // Enter follows the entry behind the filtered row.
    key(&mut app, KeyCode::F(9));
    app.paste("target");
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0x288));
}

#[test]
fn symbol_table_and_library_windows_say_why_the_symbols_cannot_be_read() {
    // The section header gives the symbol table a wrong entry size.
    let mut image = fixture("elf32-linked");
    let sections = u32::from_le_bytes(image[0x20..0x24].try_into().unwrap()) as usize;
    let header = (sections..image.len())
        .step_by(40)
        .find(|&at| image[at + 4..at + 8] == [2, 0, 0, 0])
        .unwrap();
    assert_eq!(image[header + 36], 16);
    image[header + 36] = 15;
    let problem = &format!("invalid ELF symbol table entry size at file offset 0x{header:X}");
    let mut app = ui(&image);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    let header = screen(&mut app, 80, 25);
    for slot in [8, 7] {
        key(&mut app, KeyCode::F(slot));
        let shown = screen(&mut app, 80, 25);
        assert!(shown.contains(problem.as_str()), "{shown}");
        assert!(!shown.contains("[No interpreter]"), "{shown}");
        if slot == 8 {
            // The mask has nothing to filter.
            key(&mut app, KeyCode::F(9));
            assert!(!app.has_input_caret());
        }
        key(&mut app, KeyCode::Esc);
        assert_eq!(screen(&mut app, 80, 25), header);
    }
}

#[test]
fn hdr_27_macho_symbol_table_mask_selects_by_stored_name() {
    let mut app = ui(&fixture("macho64-relocatable"));
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(7));
    key(&mut app, KeyCode::F(9));
    app.paste("_t*");
    key(&mut app, KeyCode::Enter);
    let frame = table_frame(&mut app, 6, 11, 68);
    assert_eq!(
        frame[1],
        "║     1 0F   2 0000 00000000`00001100 _target                      ║"
    );
    assert_eq!(frame.len(), 3, "{frame:?}");
    // The mask does not outlive the table.
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(7));
    assert!(screen(&mut app, 80, 25).contains("_entry"));
}

#[test]
fn hdr_27_symbol_table_mask_rejects_stale_rows() {
    let original = fixture("elf32-linked");
    let name = original
        .windows(7)
        .position(|bytes| bytes == b"target\0")
        .expect("stored symbol name") as u64;
    let mut app = ui(&original);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(9));
    app.paste("t*");
    app.editor
        .document_mut()
        .overwrite(FileOffset::new(name), b"X")
        .unwrap();
    key(&mut app, KeyCode::Enter);
    assert!(app.message.contains("stale"), "{}", app.message);
    key(&mut app, KeyCode::Esc);
    assert!(!app.has_input_caret());
    // The table opened again lists the edited name.
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(8));
    assert!(screen(&mut app, 80, 25).contains("Xarget"));
}

#[test]
fn macho_symbol_table_needs_lc_symtab() {
    // The linked corpus files have no LC_SYMTAB, and HIEW ignores F7 there.
    let mut app = ui(&fixture("macho64-main"));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(7));
    assert_eq!(analysis_page(&app), Some((AnalysisPage::Overview, 0)));
    assert!(app.message.contains("LC_SYMTAB"), "{}", app.message);
}

use super::{pe_checksum_fixture as directories, pe_loader_fixture as loader};
#[path = "../../../../tests/fixtures/pe_workflow_image.rs"]
mod pe_workflow_image;

#[test]
fn h21_pe_go_hdr_returns_to_the_previous_byte() {
    for (bits, machine) in [(32, 0x14c), (64, 0x8664)] {
        let original = pe_workflow_image::fixture(bits, machine);
        let mut app = ui(&original);
        app.dispatch(Command::Goto(FileOffset::new(2)));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(4));
        assert_eq!(app.editor.cursor(), FileOffset::new(0x80));
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor(), FileOffset::new(2));
        assert_unchanged(&mut app, &original);
    }
}

#[test]
fn pe_object_table_uses_the_measured_header_and_selection_cells() {
    use ratatui::style::Color;

    for (bits, machine) in [(32, 0x14c), (64, 0x8664)] {
        let original = pe_workflow_image::fixture(bits, machine);
        for (columns, rows, x, y) in [(80, 25, 8, 6), (100, 35, 18, 11)] {
            let mut app = ui(&original);
            app.dispatch(Command::Goto(FileOffset::new(2)));
            let document = screen(&mut app, columns, rows);
            key(&mut app, KeyCode::F(8));
            let summary = screen(&mut app, columns, rows);
            key(&mut app, KeyCode::F(6));
            let table = sized_table_frame(&mut app, (columns, rows), x, y, 63);
            assert_eq!(table.len(), 14, "PE{bits} {columns}x{rows}");
            assert_eq!(
                table[0],
                "╔═Number  Name   VirtSize   RVA    PhysSize  Offset    Flag═══╗"
            );
            assert_eq!(
                table[1],
                "║     1 .text    00001000 00001000 00001000 00000200 E0000020 ║"
            );
            assert!(table[13].starts_with("╚═ Offset out "));
            let mut terminal = Terminal::new(TestBackend::new(columns, rows)).unwrap();
            terminal.draw(|frame| app.render(frame)).unwrap();
            let buffer = terminal.backend().buffer();
            let left = x as u16;
            let row = y as u16 + 1;
            for index in 0..63 {
                let cell = &buffer[(left + index, row)];
                let colors = if (2..61).contains(&index) {
                    (Color::White, Color::Black)
                } else {
                    (Color::Black, Color::Cyan)
                };
                assert_eq!((cell.fg, cell.bg), colors, "cell {index}");
            }
            for (width, height) in [(23, 5), (2, 2)] {
                assert!(!screen(&mut app, width, height).contains('\x1b'));
            }
            assert_eq!(
                sized_table_frame(&mut app, (columns, rows), x, y, 63),
                table
            );
            key(&mut app, KeyCode::Esc);
            assert_eq!(screen(&mut app, columns, rows), summary);
            key(&mut app, KeyCode::Esc);
            assert_eq!(screen(&mut app, columns, rows), document);
            assert_eq!(app.editor.cursor().get(), 2);
            assert_unchanged(&mut app, &original);
        }
    }
}

#[test]
fn pe_object_table_opens_on_the_backed_row_after_a_damaged_section() {
    for machine in [0x14c, 0x8664] {
        let (original, _) = directories::damaged_section_sample(machine);
        let mut app = ui(&original);
        app.dispatch(Command::Goto(FileOffset::new(0x202)));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(6));
        assert_eq!(analysis_page(&app), Some((AnalysisPage::Regions, 2)));
        assert!(!screen(&mut app, 80, 25).contains("Offset out"));
        key(&mut app, KeyCode::Home);
        key(&mut app, KeyCode::Esc);
        key(&mut app, KeyCode::F(6));
        assert_eq!(analysis_page(&app), Some((AnalysisPage::Regions, 2)));
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.editor.cursor().get(), 0x200);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), 0x202);
        assert_unchanged(&mut app, &original);
    }
}

/// Go from the ordinary document to the checked entry or an unavailable F5,
/// then restore the same view at a nonzero offset in the original image.
fn check_entry_round_trip(original: &[u8], entry: Option<u64>, macho: bool) {
    for mode in [ViewMode::Hex, ViewMode::Code] {
        let mut app = ui(original);
        app.dispatch(Command::SetMode(mode));
        app.dispatch(Command::Goto(FileOffset::new(0x10)));
        screen(&mut app, 80, 25);
        let top = app.top;
        let history = app.editor.navigation_order();
        let profile = app.editor.decode_context();
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(5));
        if let Some(target) = entry {
            assert!(app.dialog.is_none());
            assert_eq!(app.editor.cursor().get(), target);
            assert_eq!(app.editor.mode(), if macho { ViewMode::Code } else { mode });
            key(&mut app, KeyCode::Backspace);
        } else {
            assert_eq!(analysis_page(&app), Some((AnalysisPage::Overview, 0)));
            assert_eq!(app.editor.navigation_order(), history);
            key(&mut app, KeyCode::Esc);
        }
        assert_eq!(app.editor.cursor().get(), 0x10);
        assert_eq!(app.editor.mode(), mode);
        assert_eq!(app.editor.decode_context(), profile);
        assert_eq!(app.top, top);
        assert_unchanged(&mut app, original);
    }
}

#[test]
fn h21_entry_and_return_keep_both_widths_and_file_orders_distinct() {
    use corpus::{elf, macho};
    for (bits, cpu) in [(32, 7), (64, 0x0100_0007)] {
        for big in [false, true] {
            check_entry_round_trip(&elf::elf(bits, big, 2), Some(0x200), false);
            check_entry_round_trip(&elf::elf(bits, big, 1), None, false);
            check_entry_round_trip(&macho::main_entry(cpu, big), Some(0x500), true);
            check_entry_round_trip(&macho::unix_thread(cpu, big, false), Some(0x500), true);
            check_entry_round_trip(&macho::object(cpu, big, &[[4, 0x0400_0002]]), None, true);
        }
    }
    check_entry_round_trip(&fixture("macho64-high-vm"), Some(0x408), true);
}

#[test]
fn h21_pe_workflows_restore_the_decode_origin_after_record_and_target_jumps() {
    use AnalysisPage::{Exports, Imports, PeDirectories, PeResources};
    use KeyCode::{Char, Enter};
    for (bits, machine, dir) in [(32, 0x14c, 0xf8), (64, 0x8664, 0x108)] {
        let original = pe_workflow_image::fixture(bits, machine);
        for (columns, rows) in [(80, 25), (100, 35)] {
            for (slot, page, down, action, target) in [
                (10, PeDirectories, 0, Enter, Some(0xb00)),
                (10, PeDirectories, 3, Enter, None),
                (10, PeDirectories, 3, Char('r'), Some(dir + 24)),
                (10, PeDirectories, 11, KeyCode::F(5), Some(0x550)),
                (7, Imports, 1, Char('r'), Some(0x420)),
                (7, Imports, 1, Char('j'), Some(0x450)),
                (7, Imports, 1, Enter, Some(0x240)),
                (9, Exports, 1, Char('r'), Some(0xb44)),
                (9, Exports, 1, Enter, Some(0xb90)),
                (12, PeResources, 1, Char('r'), Some(0xc70)),
                (12, PeResources, 1, Enter, Some(0xd04)),
            ] {
                let mut app = ui(&original);
                app.dispatch(Command::SetMode(ViewMode::Code));
                app.dispatch(Command::Goto(FileOffset::new(2)));
                screen(&mut app, columns, rows);
                let top = app.top;
                let history = app.editor.navigation_order();
                key(&mut app, KeyCode::F(8));
                assert!(screen(&mut app, columns, rows).contains("00001200[00000120/288/"));
                key(&mut app, KeyCode::F(slot));
                assert_eq!(analysis_page(&app), Some((page, 0)));
                for _ in 0..down {
                    key(&mut app, KeyCode::Down);
                }
                assert_eq!(analysis_page(&app), Some((page, down)));
                key(&mut app, action);
                for _ in 0..16 {
                    if !app.editor.is_searching_references() {
                        break;
                    }
                    app.advance_search();
                }
                if let Some(at) = target {
                    assert_eq!(
                        app.editor.cursor().get(),
                        at,
                        "PE{bits} F{slot} row {down} {action:?}"
                    );
                    assert!(app.dialog.is_none());
                    if page == Imports && action == Enter {
                        // Enter starts a reference search. HIEW 8.63 cycles the
                        // one Decode hit at VA 401040 on both Backspaces.
                        for _ in 0..2 {
                            key(&mut app, KeyCode::Backspace);
                            assert_eq!(app.editor.cursor().get(), 0x240);
                            assert_eq!(app.editor.mode(), ViewMode::Code);
                        }
                        assert_unchanged(&mut app, &original);
                        continue;
                    }
                    key(&mut app, KeyCode::Backspace);
                } else {
                    assert_eq!(analysis_page(&app), Some((page, down)));
                    assert_eq!(app.editor.navigation_order(), history);
                    key(&mut app, KeyCode::Esc);
                    assert_eq!(analysis_page(&app), Some((AnalysisPage::Overview, 0)));
                    key(&mut app, KeyCode::Esc);
                }
                assert_eq!(
                    app.editor.cursor().get(),
                    2,
                    "PE{bits} F{slot} row {down} {action:?}"
                );
                assert_eq!(app.editor.mode(), ViewMode::Code);
                assert_eq!(app.top, top);
                assert_unchanged(&mut app, &original);
            }
        }
    }
}
