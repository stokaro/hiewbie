use super::pe_checksum_fixture as pe;
use super::*;
use crate::terminal::linear_fixture as linear;
use hiewbie_core::formats::{self, StructureKind, StructureStatus};

#[path = "com_window_tests.rs"]
mod com_window;
#[path = "header_list_tests.rs"]
mod header_lists;
#[path = "legacy_dialog_inventory.rs"]
mod legacy_dialog_inventory;
#[path = "legacy_workflow_tests.rs"]
mod legacy_workflow_tests;
pub(super) use legacy_dialog_inventory::LEGACY_WALKS;

#[path = "../../../../tests/fixtures/dos_images.rs"]
pub(super) mod dos;
// The H21 corpus also owns the ELF, Mach-O, and TE image builders.
#[path = "../../../../tests/fixtures/non_pe_headers.rs"]
pub(super) mod corpus;
use corpus::{elf, macho as macho_images, te};
#[path = "../../../../tests/fixtures/macho_records.rs"]
#[allow(dead_code)]
mod macho;
#[path = "../../../../tests/fixtures/ne_images.rs"]
pub(super) mod ne;
#[path = "../../../../tests/fixtures/netware_images.rs"]
pub(super) mod netware;

/// The window of F2 over the list of structure records.
fn record_info(app: &mut Ui<MemorySource>, width: u16, height: u16) -> String {
    key(app, KeyCode::F(2));
    let info = screen(app, width, height);
    key(app, KeyCode::Esc);
    info
}

#[test]
fn dos_mz_large_table_reaches_the_last_row_and_checked_word() {
    let (image, load) = dos::many_mz_relocations(12_997);
    let mut app = ui(&image);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::Char('t'));
    key(&mut app, KeyCode::End);
    let page = screen(&mut app, 120, 32);
    assert!(page.contains("12997 records"), "{page}");
    assert!(page.contains("DOS relocation 12996"));
    let info = record_info(&mut app, 120, 32);
    assert!(info.contains(&format!("Record   FO {:X}+4", 0x1c + 12996 * 4)));
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.cursor().get(), (load + 4) as u64);
    assert!(!app.editor.document().is_dirty());
}

#[test]
fn dos_mz_decode_assembles_from_the_edit_prompt() {
    let mut image = dos::mz();
    dos::put16(&mut image, 6, 0);
    let mut app = ui(&image);
    app.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    app.editor
        .dispatch(Command::Goto(FileOffset::new(dos::ENTRY as u64)))
        .unwrap();
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Tab);
    assert!(matches!(app.dialog, Some(Dialog::Assembly(_))));
    control(&mut app, KeyCode::Char('u'));
    for character in "nop".chars() {
        key(&mut app, KeyCode::Char(character));
    }
    key(&mut app, KeyCode::Enter);
    image[dos::ENTRY] = 0x90;
    assert_eq!(bytes(&mut app), image);
    assert!(app.editor.document().is_dirty());
    assert!(app.editor.is_editing());
}

#[test]
fn dos_mz_decode_assembles_over_the_call_relocated_by_the_last_table_entry() {
    let (mut image, load) = dos::many_mz_relocations(12_997);
    let mut app = ui(&image);
    app.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    app.editor
        .dispatch(Command::Goto(FileOffset::new((load + 1) as u64)))
        .unwrap();
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Tab);
    type_text(&mut app, "nop");
    key(&mut app, KeyCode::Enter);
    assert!(app.editor.document().is_dirty());
    assert!(app.editor.is_editing());
    image[load + 1] = 0x90;
    assert_eq!(bytes(&mut app), image);
}

#[test]
fn portable_image_headers_open_contextual_help() {
    for (name, image, title) in [
        (
            "ELF",
            elf::file_tail_sample(64, false),
            "String table index",
        ),
        (
            "Mach-O",
            macho_images::fat_objects(true, true),
            "Load commands count:",
        ),
        ("TE", te::te64(), "Count of sections"),
    ] {
        let mut app = ui(&image);
        key(&mut app, KeyCode::F(8));
        let header = screen(&mut app, 100, 30);
        assert!(header.contains(title), "{name}: {header}");
        key(&mut app, KeyCode::F(1));
        assert!(app.active_help().is_some(), "{name} F1 must open Help");
        key(&mut app, KeyCode::Esc);
        assert_eq!(screen(&mut app, 100, 30), header);
        control(&mut app, KeyCode::Char('g'));
        assert!(app.active_help().is_some(), "{name} Ctrl+G must open Help");
        key(&mut app, KeyCode::Esc);
        assert_eq!(screen(&mut app, 100, 30), header);
    }
}

#[test]
fn portable_metadata_help_uses_the_same_commands_as_physical_keys() {
    use crate::terminal::analysis::AnalysisPage;
    use crate::terminal::tests::dialog_inventory::{help_binding_index, select_help_binding};

    use AnalysisPage::{
        ElfLibraries, ElfPrograms, ElfSections, Exports, Fields, Imports, LoadCommands,
        MachOSections, MachOSegments, Overview, Regions, SymbolTable,
    };
    // ELF and Mach-O use the HIEW 8.63 header keys (#388); TE keeps the generic set.
    let elf_keys = vec![
        (4, Some(ElfPrograms), "PrgTbl"),
        (5, None, "Entry"),
        (6, Some(ElfSections), "SecTbl"),
        (7, Some(ElfLibraries), "Librar"),
        (8, Some(SymbolTable), "SymTbl"),
        (9, Some(Exports), "Export"),
    ];
    let macho_keys = vec![
        (5, None, "Entry"),
        (6, Some(MachOSections), "SecTbl"),
        (7, Some(SymbolTable), "SymTbl"),
        (8, Some(Overview), "Header"),
        (9, Some(Exports), "Export"),
        (10, Some(LoadCommands), "LdCmd"),
        (11, Some(MachOSegments), "SegTbl"),
    ];
    let te_keys = vec![
        (4, Some(Fields), "Fields"),
        (5, None, "Entry"),
        (6, Some(Regions), "Region"),
        (7, Some(Imports), "Import"),
        (8, Some(Overview), "Header"),
        (9, Some(Exports), "Export"),
    ];
    for (image, entry, keys) in [
        (elf::file_tail_sample(64, false), Some(0x200), elf_keys),
        (macho_images::fat_objects(true, true), None, macho_keys),
        (te::te64(), Some(te::ENTRY as u64), te_keys),
    ] {
        let origin = FileOffset::new(0x10);
        for (slot, page, label) in keys {
            let event = KeyEvent::new(KeyCode::F(slot), KeyModifiers::NONE);
            let mut direct = ui(&image);
            let mut fallback = ui(&image);
            for app in [&mut direct, &mut fallback] {
                app.editor.dispatch(Command::Goto(origin)).unwrap();
                key(app, KeyCode::F(8));
                key(app, KeyCode::Char('t'));
                key(app, KeyCode::Down);
            }
            let records = screen(&mut fallback, 100, 30);
            assert!(records.contains("Num Status | Record | Name"));
            assert!(records.lines().last().unwrap().contains(label));
            control(&mut fallback, KeyCode::Char('g'));
            let help = fallback.active_help().unwrap();
            let row = help_binding_index(help, event);
            let (_, binding) = help
                .binding_rows()
                .find(|(index, _)| *index == row)
                .unwrap();
            assert_eq!(binding.label, label);
            assert_eq!(binding.available, slot != 5 || entry.is_some());
            select_help_binding(row, |code| {
                key(&mut fallback, code);
            });
            direct.key(event);
            if let Some(page) = page {
                assert!(
                    matches!(&direct.dialog, Some(Dialog::Analysis(dialog)) if dialog.page == page)
                );
                assert_eq!(screen(&mut direct, 100, 30), screen(&mut fallback, 100, 30));
                assert_eq!(fallback.editor.cursor(), origin);
            } else if let Some(entry) = entry {
                assert_eq!(direct.editor.cursor().get(), entry);
                assert_eq!(fallback.editor.cursor(), direct.editor.cursor());
                assert!(fallback.dialog.is_none());
            } else {
                assert!(fallback.active_help().is_some());
                key(&mut fallback, KeyCode::Esc);
                assert_eq!(screen(&mut fallback, 100, 30), records);
                assert!(direct.message.contains("no supported entry point"));
                assert_eq!(direct.editor.cursor(), origin);
                assert_eq!(fallback.editor.cursor(), origin);
            }
            assert_eq!(
                direct.editor.navigation_order(),
                fallback.editor.navigation_order()
            );
            assert_eq!(bytes(&mut direct), image);
            assert_eq!(bytes(&mut fallback), image);
            assert!(!fallback.editor.document().is_dirty());
        }
    }
}

#[test]
fn portable_metadata_help_rejects_an_unmapped_entry() {
    use crate::terminal::analysis::AnalysisPage;
    use crate::terminal::tests::dialog_inventory::{help_binding_index, select_help_binding};

    let mut image = te::te64();
    te::put32(&mut image, 8, 0x5000);
    let mut app = ui(&image);
    let origin = FileOffset::new(0x20);
    app.editor.dispatch(Command::Goto(origin)).unwrap();
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(5));
    let direct = app.message.clone();
    assert!(direct.contains("no file-backed mapping"), "{direct}");
    assert_eq!(app.editor.cursor(), origin);
    let navigation = app.editor.navigation_order();

    control(&mut app, KeyCode::Char('g'));
    let help = app.active_help().unwrap();
    let entry = KeyEvent::new(KeyCode::F(5), KeyModifiers::NONE);
    let row = help_binding_index(help, entry);
    select_help_binding(row, |code| {
        key(&mut app, code);
    });
    assert!(app.active_help().is_none());
    assert!(
        matches!(&app.dialog, Some(Dialog::Analysis(dialog)) if dialog.page == AnalysisPage::Overview)
    );
    assert_eq!(app.message, direct);
    assert_eq!(app.editor.cursor(), origin);
    assert_eq!(app.editor.navigation_order(), navigation);
    assert_eq!(bytes(&mut app), image);
    assert!(!app.editor.document().is_dirty());
}

pub(super) fn record_portable_metadata_inventory(output: &mut String) {
    use crate::terminal::tests::dialog_inventory::{observe, record_editor_help};

    let mut elf = ui(&elf::file_tail_sample(64, false));
    key(&mut elf, KeyCode::F(8));
    let frame = observe(output, &mut elf, "ELF executable overview", "H21", 1);
    assert!(frame.contains("String table index"), "{frame}");
    control(&mut elf, KeyCode::Char('g'));
    record_editor_help(output, "ELF header Help shortcuts", "H21", &mut elf);
    key(&mut elf, KeyCode::Esc);
    for (open, modifiers, name, title) in [
        (
            KeyCode::F(3),
            KeyModifiers::NONE,
            "ELF header list",
            "00000000: Signature",
        ),
        (
            KeyCode::F(4),
            KeyModifiers::NONE,
            "ELF program headers",
            "Num Type",
        ),
        (
            KeyCode::F(6),
            KeyModifiers::NONE,
            "ELF section headers",
            "Num Name",
        ),
        (
            KeyCode::F(7),
            KeyModifiers::NONE,
            "ELF Need library",
            "Need library",
        ),
        (
            KeyCode::F(8),
            KeyModifiers::NONE,
            "ELF symbol table",
            "Sec  Num Name",
        ),
        (
            KeyCode::F(9),
            KeyModifiers::NONE,
            "ELF exports",
            " symbols ═ ",
        ),
        (
            KeyCode::F(4),
            KeyModifiers::ALT,
            "ELF header fields",
            "00000004: ELF.Class",
        ),
        (
            KeyCode::F(6),
            KeyModifiers::ALT,
            "ELF regions",
            "Region name    Memory address",
        ),
        (
            KeyCode::F(7),
            KeyModifiers::ALT,
            "ELF imports",
            " symbols ═ ",
        ),
        (
            KeyCode::Char('n'),
            KeyModifiers::NONE,
            "ELF all symbols",
            "Num Kind       Target ",
        ),
        (
            KeyCode::Char('g'),
            KeyModifiers::NONE,
            "ELF file ranges",
            "Start             Size     Range",
        ),
        (
            KeyCode::Char('t'),
            KeyModifiers::NONE,
            "ELF structure records",
            "Num Status | Record | Name",
        ),
    ] {
        elf.key(KeyEvent::new(open, modifiers));
        let frame = observe(output, &mut elf, name, "H21", 1);
        assert!(frame.contains(title), "{name}: {frame}");
        key(&mut elf, KeyCode::Esc);
    }

    let mut macho = ui(&macho_images::fat_objects(true, true));
    key(&mut macho, KeyCode::F(8));
    assert!(
        observe(output, &mut macho, "Mach-O object overview", "H21", 1)
            .contains("Filetype:            OBJECT")
    );
    control(&mut macho, KeyCode::Char('g'));
    record_editor_help(output, "Mach-O header Help shortcuts", "H21", &mut macho);
    key(&mut macho, KeyCode::Esc);
    for (open, name, title) in [
        // The selected member's header starts inside the container.
        (KeyCode::F(3), "Mach-O header list", "00001004: CPU type"),
        (KeyCode::F(6), "Mach-O sections", "Section name"),
        (KeyCode::F(11), "Mach-O segments", "Segment name"),
        (KeyCode::F(7), "Mach-O symbol table", "#### Tp Sec Desc"),
        (KeyCode::F(10), "Mach-O load commands", "Load Commands"),
    ] {
        key(&mut macho, open);
        let frame = observe(output, &mut macho, name, "H21", 1);
        assert!(frame.contains(title), "{name}: {frame}");
        if open == KeyCode::F(6) {
            key(&mut macho, KeyCode::F(2));
            let frame = observe(output, &mut macho, "Mach-O section flags", "H21", 1);
            assert!(frame.contains("REGULAR"), "{frame}");
            key(&mut macho, KeyCode::Esc);
        }
        key(&mut macho, KeyCode::Esc);
    }
    key(&mut macho, KeyCode::Char('s'));
    assert!(
        observe(output, &mut macho, "Universal Mach-O members", "H21", 1)
            .contains("Offset    Size   Align  Cputype")
    );

    let mut te = ui(&te::te64());
    key(&mut te, KeyCode::F(8));
    assert!(
        observe(output, &mut te, "TE64 executable overview", "H21", 1)
            .contains("Machine                                AMD64")
    );
    key(&mut te, KeyCode::Char('t'));
    assert!(
        observe(output, &mut te, "TE64 structure records", "H21", 1)
            .contains("Num Status | Record | Name")
    );

    // A TE whose header fails its checks keeps its window over the stored
    // bytes (HDR-05).
    let mut truncated = te::te32();
    truncated.truncate(39);
    let mut te = ui(&truncated);
    key(&mut te, KeyCode::F(8));
    assert!(
        observe(output, &mut te, "TE header that fails its checks", "H21", 1)
            .contains("00002040[??000038]")
    );
    let mut extent = te::te32();
    te::put32(&mut extent, 56, u32::MAX);
    let mut te = ui(&extent);
    key(&mut te, KeyCode::F(8));
    key(&mut te, KeyCode::F(6));
    assert!(
        observe(
            output,
            &mut te,
            "TE ObjTbl of a header that fails its checks",
            "H21",
            1
        )
        .contains("FFFFFFFF")
    );

    // So does an MZ, in HIEW's MZ window (HDR-05, #1037).
    let mut pages = vec![0; 0x200];
    pages[..2].copy_from_slice(b"MZ");
    pages[8] = 2;
    let mut mz = ui(&pages);
    key(&mut mz, KeyCode::F(8));
    assert!(
        observe(output, &mut mz, "MZ header that fails its checks", "H21", 1)
            .contains("Pages in file                       0000")
    );

    // So does a PE (HDR-05, #1037).
    let mut truncated = super::pe_navigation::pe32();
    truncated.truncate(super::pe_navigation::OPTIONAL + 58);
    let mut pe = ui(&truncated);
    key(&mut pe, KeyCode::F(8));
    assert!(
        observe(output, &mut pe, "PE header that fails its checks", "H21", 1)
            .contains("Size of image           ????3000")
    );
    let mut table = super::pe_navigation::pe32();
    table[0x86] = 3;
    table.truncate(super::pe_navigation::TEXT_HEADER + 60);
    let mut pe = ui(&table);
    key(&mut pe, KeyCode::F(8));
    key(&mut pe, KeyCode::F(6));
    assert!(
        observe(
            output,
            &mut pe,
            "PE ObjTbl of a header that fails its checks",
            "H21",
            1
        )
        .contains("2 .data    00000100 00002000 00000200 ????????")
    );
    // Behind a valid DOS stub, strict parsing keeps the file a DOS program;
    // F8 still opens the PE window.
    let mut stub = truncated.clone();
    for (at, value) in [(2, 0x80_u16), (4, 1), (8, 4)] {
        stub[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }
    let mut pe = ui(&stub);
    key(&mut pe, KeyCode::F(8));
    assert!(
        observe(
            output,
            &mut pe,
            "PE header behind a valid DOS stub that fails its checks",
            "H21",
            1
        )
        .contains("Size of image           ????3000")
    );
    key(&mut pe, KeyCode::F(8));
    assert!(
        observe(
            output,
            &mut pe,
            "DOS stub behind a PE header that fails its checks",
            "H21",
            1
        )
        .contains("NewExe offset")
    );

    // And an NE.
    let mut segment = ne::ne();
    ne::put16(&mut segment, ne::SEGMENTS + 8 + 2, 0x110);
    let mut image = ui(&segment);
    key(&mut image, KeyCode::F(8));
    assert!(
        observe(
            output,
            &mut image,
            "NE header that fails its checks",
            "H21",
            1
        )
        .contains("Segment table      0040/000000C0")
    );
    key(&mut image, KeyCode::F(6));
    assert!(
        observe(
            output,
            &mut image,
            "NE SegTbl of a header that fails its checks",
            "H21",
            1
        )
        .contains("2/0002 DATA 00000300-00000410")
    );
    key(&mut image, KeyCode::Esc);
    key(&mut image, KeyCode::F(2));
    assert!(
        observe(
            output,
            &mut image,
            "NE flags of a header that fails its checks",
            "H21",
            1
        )
        .contains("Program flags: 00")
    );

    // And an LE, behind a DOS header that fails its checks too.
    let mut objects = linear::sample(false);
    linear::dword(&mut objects, linear::OBJECTS + 24 + 16, 3);
    linear::word(&mut objects, 4, 0);
    let mut image = ui(&objects);
    key(&mut image, KeyCode::F(8));
    assert!(
        observe(
            output,
            &mut image,
            "LE header that fails its checks",
            "H21",
            1
        )
        .contains("Object table   000000C4/00000204")
    );
    key(&mut image, KeyCode::F(6));
    assert!(
        observe(
            output,
            &mut image,
            "LE ObjTbl of a header that fails its checks",
            "H21",
            1
        )
        .contains("2         4         3 00001100 00030000")
    );
    key(&mut image, KeyCode::Esc);
    key(&mut image, KeyCode::F(2));
    assert!(
        observe(
            output,
            &mut image,
            "LE flags of a header that fails its checks",
            "H21",
            1
        )
        .contains("CPU type(0002)")
    );

    // And a NetWare module whose data overlaps its code.
    let mut module = netware::netware(0);
    netware::put32(&mut module, 50, netware::CODE as u32 + 0x10);
    let mut image = ui(&module);
    key(&mut image, KeyCode::F(8));
    assert!(
        observe(
            output,
            &mut image,
            "NetWare header that fails its checks",
            "H21",
            1
        )
        .contains("Data         00000110[       16]")
    );
    key(&mut image, KeyCode::F(2));
    assert!(
        observe(
            output,
            &mut image,
            "NetWare flags of a header that fails its checks",
            "H21",
            1
        )
        .contains("Module flags: 00000000")
    );

    // And an ELF.
    let mut version = elf::elf(64, false, 2);
    elf::put32(&mut version, 20, 2, false);
    elf::put16(&mut version, 52, 63, false);
    let mut image = ui(&version);
    key(&mut image, KeyCode::F(8));
    assert!(
        observe(
            output,
            &mut image,
            "ELF header that fails its checks",
            "H21",
            1
        )
        .contains("Module version                      00000002")
    );
    key(&mut image, KeyCode::F(4));
    assert!(
        observe(
            output,
            &mut image,
            "ELF PrgTbl of a header that fails its checks",
            "H21",
            1
        )
        .contains("0 LOAD RWX")
    );
    key(&mut image, KeyCode::Esc);
    key(&mut image, KeyCode::F(6));
    assert!(
        observe(
            output,
            &mut image,
            "ELF SecTbl of a header that fails its checks",
            "H21",
            1
        )
        .contains("1 .text")
    );

    // And a Mach-O whose header names the CPU of the other width.
    let mut object = macho_images::object(0x0100_0007, false, &[]);
    macho_images::put32(&mut object, 4, 7, false);
    let mut image = ui(&object);
    key(&mut image, KeyCode::F(8));
    assert!(
        observe(
            output,
            &mut image,
            "Mach-O header that fails its checks",
            "H21",
            1
        )
        .contains("CPU:                 X86")
    );
    for (code, context, row) in [
        (
            10,
            "Mach-O LdCmd of a header that fails its checks",
            "SYMTAB",
        ),
        (
            6,
            "Mach-O SecTbl of a header that fails its checks",
            "__text",
        ),
        (
            11,
            "Mach-O SegTbl of a header that fails its checks",
            "rwx rwx",
        ),
    ] {
        key(&mut image, KeyCode::Esc);
        key(&mut image, KeyCode::F(8));
        key(&mut image, KeyCode::F(code));
        assert!(observe(output, &mut image, context, "H21", 1).contains(row));
    }

    // And a universal file whose members both fail their checks.
    let mut universal = macho_images::fat_objects(false, true);
    for member in [0x1000, 0x2000] {
        macho_images::put32(&mut universal, member + 20, 0x1000, false);
    }
    let mut image = ui(&universal);
    key(&mut image, KeyCode::F(8));
    key(&mut image, KeyCode::Char('s'));
    assert!(
        observe(
            output,
            &mut image,
            "Mach-O members of a universal file that fails its checks",
            "H21",
            1
        )
        .contains("00002000 00000800")
    );

    // And a universal file with no member to read: the table alone.
    let mut directory = macho_images::fat_objects(false, true);
    for size in [20, 40] {
        macho_images::put32(&mut directory, size, 0x10_0000, true);
    }
    let mut image = ui(&directory);
    key(&mut image, KeyCode::F(8));
    assert!(
        observe(
            output,
            &mut image,
            "Mach-O members of a universal file with no member to read",
            "H21",
            1
        )
        .contains("00002000 00100000")
    );
}

#[test]
fn legacy_symbol_mask_prompts_restore_drafts_and_share_the_help_fallback() {
    for image in [
        ne::with_named_exports(),
        linear::with_tables(false),
        linear::with_tables(true),
    ] {
        assert_symbol_mask_prompt(&image, 9, 9, 3);
    }
}

/// Select a header field in the field list (HDR-01) and open its checked
/// edit prompt with F3.
fn open_field_prompt(ui: &mut Ui<MemorySource>, name: &str) {
    key(ui, KeyCode::F(8));
    key(ui, KeyCode::Char('h'));
    select_field(ui, name);
    let fields = screen(ui, 100, 50);
    assert!(fields.contains(name), "{fields}");
    key(ui, KeyCode::F(3));
}

fn stage_header_field(ui: &mut Ui<MemorySource>, name: &str, value: &str) {
    open_field_prompt(ui, name);
    type_text(ui, value);
    key(ui, KeyCode::Enter);
    key(ui, KeyCode::Enter);
}

/// The field list row of `name`.
fn field_row(ui: &mut Ui<MemorySource>, name: &str) -> String {
    let fields = screen(ui, 100, 50);
    fields
        .lines()
        .find(|line| line.contains(&format!(": {name} ")))
        .unwrap_or_else(|| panic!("{fields}"))
        .to_owned()
}

#[test]
fn selecting_a_macho_member_reanchors_decode_at_its_first_byte() {
    let original = macho_images::fat_objects(true, true);
    let mut ui = ui(&original);
    let boundary = FileOffset::new(0x2000);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::Goto(FileOffset::new(0x1ffc)));
    ui.dispatch(Command::ResyncCode);
    let before = screen(&mut ui, 100, 35);
    assert!(before.lines().next().unwrap().contains("a64"), "{before}");
    assert!(
        before.lines().nth(1).unwrap().contains("00001FFC"),
        "{before}"
    );

    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('s'));
    assert!(screen(&mut ui, 100, 35).contains("Offset    Size   Align  Cputype"));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Esc);
    for (width, height) in [(80, 25), (100, 35), (23, 5)] {
        let output = screen(&mut ui, width, height);
        assert!(output.lines().next().unwrap().contains("A64"), "{output}");
        assert!(
            output.lines().nth(1).unwrap().contains("00002000"),
            "{output}"
        );
        assert_eq!(ui.editor.cursor(), boundary);
        assert_eq!(ui.top, boundary.get());
    }
    assert_eq!(ui.editor.executable().unwrap().selected_slice, Some(1));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn macho_field_list_follows_the_complete_name_in_the_selected_member() {
    let cpu = 0x0100_000c;
    let name = FileOffset::new((0x2000 + macho_images::section_at(cpu, 1) + 16) as u64);
    let mut original = macho_images::fat_objects(true, true);
    let offset = name.get() as usize;
    original[offset..offset + 16].copy_from_slice(b"SECONDSEG\x00\x1b\x80\xff\x00\x00\x01");
    let mut ui = ui(&original);
    ui.editor.dispatch(Command::SelectSlice(1)).unwrap();
    let origin = ui.editor.cursor();
    key(&mut ui, KeyCode::F(8));
    alt(&mut ui, KeyCode::F(4));
    select_field(&mut ui, "Section[2].SegmentName");
    let output = screen(&mut ui, 100, 25);
    assert!(
        output.contains(&format!(
            "{:<37}{}",
            "Section[2].SegmentName", "5345434F4E4453454700►"
        )),
        "{output}"
    );
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), name);
    assert_eq!(ui.editor.executable().unwrap().selected_slice, Some(1));
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor(), origin);

    key(&mut ui, KeyCode::F(8));
    alt(&mut ui, KeyCode::F(4));
    select_field(&mut ui, "Section[2].SegmentName");
    let generation = ui.editor.document().generation();
    ui.editor.dispatch(Command::SelectSlice(0)).unwrap();
    assert_eq!(ui.editor.document().generation(), generation);
    let cursor = ui.editor.cursor();
    let history = ui.editor.navigation_order();
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), cursor);
    assert_eq!(ui.editor.navigation_order(), history);
    assert!(ui.message.contains("stale"));
    // The field list keeps HIEW's keys; Escape returns to the header,
    // where Alt+F4 opens the current member's list.
    key(&mut ui, KeyCode::Esc);
    alt(&mut ui, KeyCode::F(4));
    select_field(&mut ui, "Section[2].SegmentName");
    key(&mut ui, KeyCode::Enter);
    let first = 0x1000 + macho_images::section_at(0x0100_0007, 1) + 16;
    assert_eq!(ui.editor.cursor(), FileOffset::new(first as u64));
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn macho_field_list_follows_note_owner_after_the_payload_is_rejected() {
    let cpu = 0x0100_000c;
    let note = macho_images::header_size(cpu)
        + macho_images::segment_size(cpu)
        + 2 * macho_images::section_size(cpu)
        + 24;
    let mut member = macho_images::file_tail_sample(cpu, true);
    member[note + 8..note + 24].copy_from_slice(b"owner\0\xffpadding!!");
    macho_images::put64(&mut member, note + 24, u64::MAX, true);
    let mut original = macho_images::fat_objects(true, true);
    original[0x2000..0x2800].copy_from_slice(&member);
    let mut ui = ui(&original);
    ui.editor.dispatch(Command::SelectSlice(1)).unwrap();
    let origin = ui.editor.cursor();
    key(&mut ui, KeyCode::F(8));
    alt(&mut ui, KeyCode::F(4));
    select_field(&mut ui, "Command[2].DataOwner");
    let output = screen(&mut ui, 100, 25);
    assert!(
        output.contains(&format!(
            "{:<37}{}",
            "Command[2].DataOwner", "6F776E657200FF706164►"
        )),
        "{output}"
    );
    key(&mut ui, KeyCode::Enter);
    assert_eq!(
        ui.editor.cursor(),
        FileOffset::new((0x2000 + note + 8) as u64)
    );
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor(), origin);
    assert_eq!(ui.editor.executable().unwrap().selected_slice, Some(1));
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn pe_header_field_list_reaches_the_last_section_name_bytes_and_returns() {
    let count = hiewbie_core::formats::MAX_FORMAT_ENTRIES - 1;
    let (original, last) = pe::many_sections_sample(0x14c, count as u16);
    let mut ui = ui(&original);
    let origin = FileOffset::new(0x20);
    ui.editor.dispatch(Command::Goto(origin)).unwrap();
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('h'));
    let name = format!("Section[{}].Name", count - 1);
    select_field(&mut ui, &name);
    let output = screen(&mut ui, 100, 25);
    assert!(output.contains(&name), "{output}");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(last as u64));
    assert!(ui.dialog.is_none());
    let cursor = ui.editor.cursor();
    let mut name = [0; 8];
    assert_eq!(
        ui.editor.document_mut().read_at(cursor, &mut name).unwrap(),
        8
    );
    assert_eq!(&name, b".last\0\0\0");
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor(), origin);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn elf_header_field_list_follows_the_stored_abi_byte_and_returns() {
    let mut original = elf::elf(64, true, 1);
    original[7] = 9;
    let mut ui = ui(&original);
    let origin = FileOffset::new(0x200);
    ui.editor.dispatch(Command::Goto(origin)).unwrap();
    key(&mut ui, KeyCode::F(8));
    alt(&mut ui, KeyCode::F(4));
    select_field(&mut ui, "ELF.OsAbi");
    assert!(
        screen(&mut ui, 100, 25).contains("00000007: ELF.OsAbi                            09/9")
    );
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(7));
    assert!(ui.dialog.is_none());
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor(), origin);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

/// Select a field of the list by name; the list is in file order.
fn select_field(ui: &mut Ui<MemorySource>, name: &str) {
    let image = ui.editor.executable().expect("executable");
    let Some(Dialog::Analysis(dialog)) = &ui.dialog else {
        panic!("no field list");
    };
    let row = (0..dialog.field_count(image))
        .position(|row| {
            dialog
                .field_index(row)
                .and_then(|index| image.header_field(index))
                .is_some_and(|field| field.name == name)
        })
        .unwrap_or_else(|| panic!("missing {name}"));
    if let Some(Dialog::Analysis(dialog)) = &mut ui.dialog {
        dialog.selected = row;
    }
}

#[path = "../../../../tests/fixtures/image_range_cases.rs"]
mod range_cases;

#[test]
fn range_browser_navigates_only_the_stored_intervals() {
    for case in range_cases::cases() {
        for row in case.rows {
            let mut app = ui(&case.bytes);
            if let Some(index) = case.member {
                app.editor.dispatch(Command::SelectSlice(index)).unwrap();
            }
            let origin = app.editor.cursor();
            let history = app.editor.navigation_order();
            key(&mut app, KeyCode::F(8));
            key(&mut app, KeyCode::Char('g'));
            let image = app.editor.executable().unwrap();
            row.check_edges(image);
            let layout = image.file_layout().unwrap();
            let index = layout
                .ranges()
                .iter()
                .position(|range| range.to_string() == row.label)
                .unwrap_or_else(|| panic!("{} missing {} in {layout:?}", case.name, row.label));
            for _ in 0..index {
                key(&mut app, KeyCode::Down);
            }
            let text = super::portable_header::file_range_row(&layout.ranges()[index]);
            let frame = screen(&mut app, 100, 25);
            assert!(frame.contains(text.trim_end()), "{}: {frame}", case.name);
            assert_eq!(frame.contains("═ Incomplete "), case.incomplete, "{frame}");
            key(&mut app, KeyCode::Enter);
            if let Some(span) = row.stored {
                assert!(app.dialog.is_none(), "{}", case.name);
                assert_eq!(app.editor.cursor().get(), span.start as u64);
            } else {
                assert!(app.dialog.is_some());
                key(&mut app, KeyCode::Char('b'));
                assert!(app.editor.block_selection().is_none());
                assert_eq!(app.editor.cursor(), origin);
                assert_eq!(app.editor.navigation_order(), history);
            }
            assert_eq!(app.editor.executable().unwrap().selected_slice, case.member);
            assert_eq!(bytes(&mut app), case.bytes);
            assert!(!app.editor.document().is_dirty());
        }
    }
}

#[test]
fn range_browser_refreshes_a_paged_member_after_insert_undo_and_switch() {
    let source = range_cases::paged_fat();
    let mut app = ui(&source);
    app.editor.dispatch(Command::SelectSlice(1)).unwrap();
    key(&mut app, KeyCode::F(8));
    let select_segment = |app: &mut Ui<MemorySource>| {
        key(app, KeyCode::Char('g'));
        for _ in 0..5 {
            key(app, KeyCode::PageDown);
        }
        for _ in 0..4 {
            key(app, KeyCode::Down);
        }
        assert!(screen(app, 100, 25).contains("FO 00000000`000014F8 00000004 Load-backed bytes"));
    };
    select_segment(&mut app);
    let at = FileOffset::new(source.len() as u64);
    app.editor.document_mut().insert(at, b"suffix").unwrap();
    assert!(screen(&mut app, 100, 25).contains("Stale: press G"));
    key(&mut app, KeyCode::Char('g'));
    key(&mut app, KeyCode::End);
    assert!(
        screen(&mut app, 100, 25)
            .contains("FO 00000000`00001800 00000006 Unclaimed universal Mach-O tail")
    );
    assert!(app.editor.document_mut().undo().unwrap());
    assert!(screen(&mut app, 100, 25).contains("Stale: press G"));
    key(&mut app, KeyCode::Char('g'));
    key(&mut app, KeyCode::End);
    assert!(!screen(&mut app, 100, 25).contains("Unclaimed universal Mach-O tail"));
    select_segment(&mut app);
    app.editor.dispatch(Command::SelectSlice(0)).unwrap();
    let cursor = app.editor.cursor();
    let history = app.editor.navigation_order();
    key(&mut app, KeyCode::Enter);
    assert!(app.message.contains("stale"), "{}", app.message);
    assert_eq!(app.editor.cursor(), cursor);
    assert_eq!(app.editor.navigation_order(), history);
    app.editor.dispatch(Command::SelectSlice(1)).unwrap();
    select_segment(&mut app);
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.cursor(), FileOffset::new(0x14f8));
    assert_eq!(bytes(&mut app), source);
    assert!(!app.editor.document().is_dirty());
}

#[test]
fn virtual_range_boundaries_refuse_navigation_without_consuming_history() {
    use formats::{AddressError, VirtualAddress};
    // The positions immediately outside each span may have real backing.
    for (data, span, before, after) in [
        (
            elf::file_tail_sample(64, false),
            0x400300..0x401000,
            Some(0x2ff),
            None,
        ),
        (range_cases::high_vm(), 0x1000..0x1200, None, Some(0x400)),
        (te::te64(), 0x1_4000_2200..0x1_4000_2240, Some(0x2107), None),
    ] {
        let mut app = ui(&data);
        app.editor.refresh_analysis();
        let image = app.editor.executable().unwrap();
        for (va, expected) in [(span.start - 1, before), (span.end, after)] {
            assert_eq!(
                image.va_to_file(VirtualAddress::new(va)),
                expected.map(FileOffset::new).ok_or(AddressError::Unmapped)
            );
        }
        let cursor = app.editor.cursor();
        let history = app.editor.navigation_order();
        for va in [span.start, span.end - 1] {
            let at = VirtualAddress::new(va);
            assert_eq!(
                app.editor.executable().unwrap().va_to_file(at),
                Err(AddressError::ZeroFill)
            );
            assert!(app.editor.dispatch(Command::GotoVirtual(at)).is_err());
            assert_eq!(app.editor.cursor(), cursor);
            assert_eq!(app.editor.navigation_order(), history);
        }
        assert_eq!(bytes(&mut app), data);
    }
}

#[test]
fn file_layout_marks_the_exact_dos_overlay_for_block_export() {
    let original = dos::mz();
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('g'));
    key(&mut ui, KeyCode::End);
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("DOS minimum allocation"), "{output}");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert!(ui.message.contains("declared allocation has no file bytes"));
    key(&mut ui, KeyCode::Up);
    let output = screen(&mut ui, 80, 25);
    assert!(output.contains("Start             Size     Range"));
    assert!(output.contains("FO 00000000`00000140 00000010 DOS overlay"));
    assert!(output.lines().last().unwrap_or_default().contains("2Block"));
    assert!(!screen(&mut ui, 2, 2).contains('\x1b'));
    key(&mut ui, KeyCode::Char('b'));
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), dos::OVERLAY as u64);
    let range = hiewbie_core::formats::FileRange {
        offset: FileOffset::new(dos::OVERLAY as u64),
        len: 16,
    };
    assert_eq!(ui.editor.block_selection().unwrap().range, range);
    assert_eq!(
        ui.editor.dispatch(Command::ExportBlock).unwrap(),
        Effect::ExportBlock(range),
    );
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn pe_range_browser_marks_overlay_and_padding_in_the_file_domain() {
    let original = pe::file_tail_sample(0x8664);
    for (down, label, offset, len) in [
        (
            2,
            "FO 00000000`00000680 00000080 Stored padding",
            0x680,
            0x80,
        ),
        (
            5,
            "FO 00000000`00000764 0000001C PE overlay (unclaimed)",
            0x764,
            0x1c,
        ),
        (
            6,
            "FO 00000000`00000780 00000020 PE file metadata",
            0x780,
            0x20,
        ),
    ] {
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('g'));
        for _ in 0..down {
            key(&mut ui, KeyCode::Down);
        }
        let output = screen(&mut ui, 80, 25);
        assert!(output.contains(label), "{output}");
        key(&mut ui, KeyCode::Char('b'));
        let range = hiewbie_core::formats::FileRange {
            offset: FileOffset::new(offset),
            len,
        };
        assert_eq!(ui.editor.cursor(), range.offset);
        assert_eq!(ui.editor.block_selection().unwrap().range, range);
        assert_eq!(
            ui.editor.dispatch(Command::ExportBlock).unwrap(),
            Effect::ExportBlock(range)
        );
        assert_eq!(bytes(&mut ui), original);
    }
}

#[test]
fn pe_object_table_preserves_damaged_section_ordinals_and_checked_navigation() {
    let (original, _) = pe::damaged_section_sample(0x8664);
    let mut ui = ui(&original);
    let origin = FileOffset::new(0x20);
    ui.editor.dispatch(Command::Goto(origin)).unwrap();
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::Down);
    let output = screen(&mut ui, 100, 25);
    assert!(output.contains("!.broken"), "{output}");
    assert!(
        output.lines().any(|line| line.contains("3 .last")),
        "{output}"
    );
    let history = ui.editor.navigation_order();
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), origin);
    assert_eq!(ui.editor.navigation_order(), history);
    assert!(ui.message.contains("outside the file"));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x200));
    assert!(ui.dialog.is_none());
    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor(), origin);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn pe_range_browser_marks_coff_section_payload_for_export() {
    let original = pe::section_coff_sample(0x14c);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('g'));
    for _ in 0..6 {
        key(&mut ui, KeyCode::Down);
    }
    let output = screen(&mut ui, 80, 25);
    assert!(
        output.contains("FO 00000000`00000748 0000000C PE file metadata"),
        "{output}"
    );
    key(&mut ui, KeyCode::Char('b'));
    let range = hiewbie_core::formats::FileRange {
        offset: FileOffset::new(0x748),
        len: 12,
    };
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), range.offset);
    assert_eq!(ui.editor.block_selection().unwrap().range, range);
    assert_eq!(
        ui.editor.dispatch(Command::ExportBlock).unwrap(),
        Effect::ExportBlock(range)
    );
    let mut payload = [0; 12];
    assert_eq!(
        ui.editor
            .document_mut()
            .read_at(range.offset, &mut payload)
            .unwrap(),
        12
    );
    assert_eq!(&payload, b"COFF-LINES!!");
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn universal_range_browser_marks_container_bytes_from_a_selected_member() {
    let original = macho::fat_container_ranges_sample();
    for (up, label, offset, len) in [
        (0, "Unclaimed universal Mach-O tail", 0x400, 11),
        (1, "Universal Mach-O member gap", 0x200, 0x100),
        (3, "Universal Mach-O directory", 0, 0x30),
    ] {
        let mut ui = ui(&original);
        ui.editor.dispatch(Command::SelectSlice(1)).unwrap();
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('g'));
        key(&mut ui, KeyCode::End);
        for _ in 0..up {
            key(&mut ui, KeyCode::Up);
        }
        assert!(screen(&mut ui, 100, 25).contains(label));
        let layout = ui.editor.executable().unwrap().file_layout().unwrap();
        let selection = layout.ranges().len() - 1 - up;
        let range = hiewbie_core::formats::FileRange {
            offset: FileOffset::new(offset),
            len,
        };
        assert_eq!(layout.file_range(selection), Ok(range));
        key(&mut ui, KeyCode::Char('b'));
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor(), range.offset);
        assert_eq!(ui.editor.block_selection().unwrap().range, range);
        assert_eq!(
            ui.editor.dispatch(Command::ExportBlock).unwrap(),
            Effect::ExportBlock(range)
        );
        assert_eq!(ui.editor.executable().unwrap().selected_slice, Some(1));
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn pe_incomplete_range_browser_still_marks_the_unclassified_tail_for_export() {
    let mut original = pe::file_tail_sample(0x8664);
    pe::dword(&mut original, 0x7c2, u32::MAX);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('g'));
    key(&mut ui, KeyCode::End);
    let output = screen(&mut ui, 100, 25);
    assert!(output.contains("═ Incomplete "));
    assert!(output.contains("FO 00000000`000007C6 0000003A Outside load map"));
    assert!(!output.contains("PE overlay (unclaimed)"));
    key(&mut ui, KeyCode::Char('b'));
    let range = hiewbie_core::formats::FileRange {
        offset: FileOffset::new(0x7c6),
        len: 0x3a,
    };
    assert_eq!(ui.editor.cursor(), range.offset);
    assert_eq!(
        ui.editor.dispatch(Command::ExportBlock).unwrap(),
        Effect::ExportBlock(range)
    );
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn file_layout_rejects_virtual_only_rows_and_stale_file_selections() {
    let mut ui = ui(&te::te64());
    let origin = FileOffset::new(te::ENTRY as u64);
    ui.editor.dispatch(Command::Goto(origin)).unwrap();
    let history = ui.editor.navigation_order();
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('g'));
    key(&mut ui, KeyCode::End);
    assert!(screen(&mut ui, 80, 25).contains("Zero-fill in region"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), origin);
    assert_eq!(ui.editor.navigation_order(), history);
    assert!(ui.dialog.is_some());
    assert!(ui.message.contains("zero-fill"));
    key(&mut ui, KeyCode::Home);
    ui.editor.document_mut().overwrite(origin, &[0xcc]).unwrap();
    key(&mut ui, KeyCode::Char('b'));
    assert_eq!(ui.editor.cursor(), origin);
    assert_eq!(ui.editor.navigation_order(), history);
    assert!(ui.editor.block_selection().is_none());
    assert!(ui.dialog.is_some());
    assert!(ui.message.contains("stale"));
    assert!(ui.editor.document_mut().undo().unwrap());
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), origin);
    assert!(ui.message.contains("stale"));
    key(&mut ui, KeyCode::Char('g'));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0);
    assert!(ui.dialog.is_none());
}

#[test]
fn elf_metadata_lists_reject_old_rows_after_save_and_follow_the_reopened_image() {
    let original = elf::file_tail_sample(64, false);
    let mut saved = original.clone();
    elf::put64(&mut saved, 0x48, 0x20, false);
    elf::put64(&mut saved, 0x50, elf::BASE + 0x20, false);
    elf::put64(&mut saved, 0x58, elf::BASE + 0x20, false);
    let origin = FileOffset::new(0x7d0);
    for (open, follow, target) in [
        (KeyCode::F(6), KeyCode::Enter, 0x20),
        // The field list starts with the magic at offset 0.
        (KeyCode::F(4), KeyCode::Enter, 0),
        (KeyCode::Char('t'), KeyCode::Char('r'), 0x40),
        (KeyCode::Char('n'), KeyCode::Char('r'), 0x398),
    ] {
        // Region and Fields moved to Alt+F6 and Alt+F4 with the HIEW ELF keys.
        let modifiers = if matches!(open, KeyCode::F(_)) {
            KeyModifiers::ALT
        } else {
            KeyModifiers::NONE
        };
        let mut ui = ui(&original);
        ui.editor.dispatch(Command::Goto(origin)).unwrap();
        key(&mut ui, KeyCode::F(8));
        ui.key(KeyEvent::new(open, modifiers));
        ui.editor.complete_save(MemorySource::new(saved.clone()));
        key(&mut ui, follow);
        assert_eq!(ui.editor.cursor(), origin, "{open:?}");
        assert!(ui.message.contains("stale"), "{open:?}: {}", ui.message);
        assert!(ui.dialog.is_some());
        assert!(screen(&mut ui, 80, 25).contains("Metadata selection is stale."));
        assert_eq!(
            ui.editor.dispatch(Command::ReturnNavigation).unwrap(),
            Effect::None
        );
        assert_eq!(ui.editor.cursor(), origin);

        // Escape returns to the header, where the list is opened again.
        key(&mut ui, KeyCode::Esc);
        ui.key(KeyEvent::new(open, modifiers));
        key(&mut ui, follow);
        assert_eq!(ui.editor.cursor(), FileOffset::new(target), "{open:?}");
        assert!(ui.dialog.is_none());
        ui.editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(ui.editor.cursor(), origin);
        assert_eq!(bytes(&mut ui), saved);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn linked_elf_range_browser_marks_the_raw_tail_and_reports_incomplete_metadata() {
    let data = elf::file_tail_sample(64, false);
    let mut viewer = ui(&data);
    key(&mut viewer, KeyCode::F(8));
    key(&mut viewer, KeyCode::Char('g'));
    key(&mut viewer, KeyCode::End);
    key(&mut viewer, KeyCode::Up);
    assert!(
        screen(&mut viewer, 80, 25).contains("FO 00000000`00000780 000000C0 Unclaimed image tail")
    );
    key(&mut viewer, KeyCode::Char('b'));
    let span = hiewbie_core::formats::FileRange {
        offset: FileOffset::new(0x780),
        len: 0xc0,
    };
    assert_eq!(
        viewer.editor.dispatch(Command::ExportBlock).unwrap(),
        Effect::ExportBlock(span)
    );
    assert_eq!(bytes(&mut viewer), data);

    let mut damaged = data;
    elf::put16(&mut damaged, 60, 100, false);
    let mut viewer = ui(&damaged);
    key(&mut viewer, KeyCode::F(8));
    key(&mut viewer, KeyCode::Char('g'));
    let output = screen(&mut viewer, 80, 25);
    assert!(output.contains("═ Incomplete "));
    assert!(!output.contains("Unclaimed image tail"));
}

#[test]
fn elf_unavailable_section_table_retains_header_navigation_and_raw_descriptor() {
    let mut original = elf::elf(64, true, 2);
    elf::put16(&mut original, 60, 100, true);
    let mut ui = ui(&original);
    let origin = FileOffset::new(0x210);
    ui.editor.dispatch(Command::Goto(origin)).unwrap();
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    key(&mut ui, KeyCode::End);
    let output = screen(&mut ui, 110, 30);
    assert!(output.contains("ELF.SectionTable"), "{output}");
    let info = record_info(&mut ui, 110, 30);
    assert!(info.contains("ELF section inventory unavailable"), "{info}");
    assert!(info.contains("Record   FO 28+8"), "{info}");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), origin);
    assert!(ui.dialog.is_some());
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x28));
    assert!(ui.dialog.is_none());
    ui.editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(ui.editor.cursor(), origin);
    ui.editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x200));
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn malformed_macho_object_section_follows_raw_record_and_independent_sibling() {
    let cpu = 0x0100_0007;
    let mut original = macho_images::object(cpu, false, &[]);
    let descriptor = macho_images::section_at(cpu, 0);
    macho_images::put32(&mut original, descriptor + 48, u32::MAX, false);
    let mut ui = ui(&original);
    let origin = FileOffset::new(0x700);
    ui.editor.dispatch(Command::Goto(origin)).unwrap();
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    let output = screen(&mut ui, 100, 25);
    assert!(output.contains("Section[1] __TEXT,__text"), "{output}");
    key(&mut ui, KeyCode::Enter);
    assert!(
        ui.message.contains("no file-backed target"),
        "{}",
        ui.message
    );
    assert!(ui.dialog.is_some());
    assert_eq!(ui.editor.cursor(), origin);
    assert_eq!(
        ui.editor.dispatch(Command::ReturnNavigation).unwrap(),
        Effect::None
    );
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor(), FileOffset::new(descriptor as u64));
    ui.editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(ui.editor.cursor(), origin);

    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(
        ui.editor.cursor(),
        FileOffset::new(macho_images::DATA as u64)
    );
    ui.editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(ui.editor.cursor(), origin);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn structure_cli_hint_survives_switching_universal_macho_members() {
    let mut ui = ui(&macho::fat_records());
    for (index, record) in [(0, "Record   FO 11C+8"), (1, "Record   FO 21C+8")] {
        ui.editor.dispatch(Command::SelectSlice(index)).unwrap();
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('t'));
        let output = record_info(&mut ui, 100, 25);
        assert!(output.contains(record), "{output}");
        assert!(
            output.contains(&format!("--structures --structure-page 0 --slice {index}")),
            "{output}"
        );
        key(&mut ui, KeyCode::Esc);
    }
}

#[test]
fn te_structure_keys_follow_target_or_record_and_unknown_types_remain_visible() {
    let original = te::te64();
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    assert!(screen(&mut ui, 100, 28).contains("Machine                                AMD64"));
    key(&mut ui, KeyCode::Char('t'));
    let output = screen(&mut ui, 100, 28);
    assert!(output.contains("Num Status | Record | Name"));
    let info = record_info(&mut ui, 100, 28);
    assert!(info.contains("Record   FO 28+28"), "{info}");
    assert!(info.contains("Target   FO F08+100"), "{info}");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0xf08);
    assert!(ui.dialog.is_none());
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), 40);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    let unknown = ui
        .editor
        .executable()
        .unwrap()
        .records
        .iter()
        .position(|record| {
            record.kind == StructureKind::Relocation
                && record.status == StructureStatus::Unsupported
        })
        .unwrap();
    for _ in 0..unknown {
        key(&mut ui, KeyCode::Down);
    }
    assert!(screen(&mut ui, 100, 28).contains("unsupported"));
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_some());
    assert_eq!(ui.editor.cursor().get(), 40);
    assert!(ui.message.contains("no file-backed target"));
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), 0x1f12);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn structure_list_reaches_last_command_and_handles_tiny_screens() {
    let original = macho::unknown_commands(100);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    key(&mut ui, KeyCode::End);
    let output = screen(&mut ui, 100, 28);
    assert!(output.contains("100 records"));
    assert!(output.contains("99 unsupported"));
    assert!(record_info(&mut ui, 100, 28).contains("Record   FO 334+8"));
    for (width, height) in [(80, 9), (30, 10), (1, 1), (120, 40)] {
        assert!(!screen(&mut ui, width, height).contains('\x1b'));
    }
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_some());
    assert_eq!(ui.editor.cursor().get(), 0);
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), 0x334);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn malformed_te_explains_raw_fallback_and_saved_fields_refresh_in_dialog() {
    let mut original = te::te32();
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    key(&mut ui, KeyCode::Esc);
    original[40] = 0x1b;
    ui.editor.complete_save(MemorySource::new(original.clone()));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    let output = screen(&mut ui, 100, 28);
    assert!(output.contains(r"\x1Btext"));
    assert!(!output.contains('\x1b'));
    key(&mut ui, KeyCode::Esc);
    te::put16(&mut original, 6, 39);
    ui.editor.complete_save(MemorySource::new(original.clone()));
    // The TE window stays over the stored header (UX register HDR-05): the
    // stripped size fails its check, and the parser says why on the
    // status row. Structures need the checked image, so T does nothing.
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    let output = screen(&mut ui, 100, 28);
    assert!(
        output.contains("Stripped size                       00000027"),
        "{output}"
    );
    assert!(
        output.contains("TE stripped size is smaller than its header at file offset 0x6"),
        "{output}"
    );
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn dos_mz_summary_matches_the_observed_window_and_checked_fields() {
    let image = dos::mz();
    let mut ui = ui(&image);
    key(&mut ui, KeyCode::F(8));
    for (width, height) in [(80, 25), (100, 35)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let cells = terminal.backend().buffer();
        let x = (width - 48) / 2;
        let y = (height - 20u16).div_ceil(2);
        assert_eq!(cells[(x + 45, y)].symbol(), "[");
        assert_eq!(cells[(x + 45, y)].fg, Color::DarkGray);
        assert_eq!(cells[(x + 2, y + 1)].symbol(), "╔");
        assert_eq!(cells[(x + 45, y + 18)].symbol(), "╝");
        assert_eq!(cells[(x + 4, y + 2)].symbol(), "S");
        assert_eq!(cells[(x + 4, y + 2)].fg, Color::Black);
        assert_eq!(cells[(x + 4, y + 2)].bg, Color::Gray);
        let row = |r| {
            (x..x + 48)
                .map(|c| cells[(c, r)].symbol())
                .collect::<String>()
        };
        assert!(row(y + 1).contains(" at 00000000 "));
        assert!(row(y + 2).contains("Signature                           5A4D"));
        assert!(row(y + 12).contains("Relocations table address           001C"));
        assert!(row(y + 15).contains("Entry point                     00000074"));
        assert!(row(y + 16).contains("╟────"));
        assert!(row(y + 17).contains("Decoder                x86-16 (built-in) ║"));
    }
    key(&mut ui, KeyCode::F(6));
    assert!(ui.dialog.is_some());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    for (function, target, top) in [
        (2, dos::OVERLAY, dos::OVERLAY),
        (4, dos::LOAD, dos::LOAD),
        (5, dos::ENTRY, dos::ENTRY / 16 * 16),
        (10, 0, 0),
    ] {
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(function));
        let output = screen(&mut ui, 80, 25);
        assert!(
            output
                .lines()
                .nth(1)
                .unwrap()
                .contains(&format!("{top:08X}:"))
        );
        assert_eq!(ui.editor.cursor(), FileOffset::new(target as u64));
        assert_eq!(ui.top, top as u64);
        assert!(!ui.show_hex_message);
        assert!(ui.dialog.is_none());
    }
    assert_eq!(bytes(&mut ui), image);
}

#[test]
fn dos_overlay_keys_select_headers_without_moving_hex_and_rebase_each_jump() {
    let image = dos::nested_overlays(false);
    let mut ui = ui(&image);
    let generation = ui.editor.document().generation();
    key(&mut ui, KeyCode::F(8));
    let mut terminal = Terminal::new(TestBackend::new(100, 35)).unwrap();
    for (function, address, number, prev, next) in [
        (11, 0, 0, false, true),
        (12, 0x140, 1, true, true),
        (12, 0x1d0, 2, true, false),
        (12, 0x1d0, 2, true, false),
        (11, 0x140, 1, true, true),
        (11, 0, 0, false, true),
    ] {
        key(&mut ui, KeyCode::F(function));
        let frame = screen(&mut ui, 100, 35);
        assert!(frame.contains(&format!(" at {address:08X} ")), "{frame}");
        assert!(frame.contains(&format!("Overlay number                      {number:04X}")));
        assert!(frame.contains("Entry point                     00000040"));
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        assert_eq!(ui.top, 0);
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let cells = terminal.backend().buffer();
        let bar = frame.lines().last().unwrap();
        for (caption, enabled) in [("Prev", prev), ("Next", next)] {
            let column = bar.find(caption).unwrap() as u16;
            assert_eq!(
                cells[(column, 34)].fg,
                if enabled { Color::Black } else { Color::Gray }
            );
        }
    }

    #[cfg(target_os = "macos")]
    {
        key(&mut ui, KeyCode::F(12));
        assert!(screen(&mut ui, 100, 35).contains("C-n Prev"));
        let _ = ui.key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL));
        assert!(screen(&mut ui, 100, 35).contains(" at 00000000 "));
    }
    key(&mut ui, KeyCode::F(2));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x140));
    for (function, offset) in [(4, 0x180), (5, 0x180), (10, 0x140), (2, 0x1d0)] {
        key(&mut ui, KeyCode::F(8));
        assert!(screen(&mut ui, 80, 25).contains(" at 00000140 "));
        key(&mut ui, KeyCode::F(function));
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.cursor(), FileOffset::new(offset));
    }
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(2));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x250));
    key(&mut ui, KeyCode::F(8));
    assert!(screen(&mut ui, 80, 25).contains(" at 000001D0 "));
    assert_eq!(bytes(&mut ui), image);
    assert_eq!(ui.editor.document().generation(), generation);
}

#[test]
fn dos_header_field_edit_previews_cancels_and_commits_one_reversible_word() {
    let original = dos::mz();
    let mut ui = ui(&original);
    let cursor = ui.editor.cursor();
    let history = ui.editor.navigation_order();

    open_field_prompt(&mut ui, "DOS.e_ip");
    type_text(&mut ui, "0008");
    key(&mut ui, KeyCode::Enter);
    let preview = screen(&mut ui, 100, 35);
    assert!(preview.contains("4 -> 8"), "{preview}");
    assert!(
        preview.contains(" 'Enter' = change the field "),
        "{preview}"
    );
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.is_editing());
    assert_eq!(ui.editor.cursor(), cursor);
    assert_eq!(ui.editor.navigation_order(), history);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(bytes(&mut ui), original);
    assert!(field_row(&mut ui, "DOS.e_ip").contains("0004/4"));

    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "0008");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Enter);
    let mut changed = original.clone();
    dos::put16(&mut changed, 20, 8);
    assert_eq!(bytes(&mut ui), changed);
    assert!(ui.editor.is_editing());
    assert_eq!(ui.editor.cursor(), cursor);
    assert_eq!(ui.editor.navigation_order(), history);
    assert!(field_row(&mut ui, "DOS.e_ip").contains("0008/8"));

    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(5));
    assert_eq!(ui.editor.cursor().get(), 0x78);
    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), original);
    control(&mut ui, KeyCode::Char('y'));
    assert_eq!(bytes(&mut ui), changed);

    ui.editor.complete_save(MemorySource::new(changed.clone()));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(5));
    assert_eq!(ui.editor.cursor().get(), 0x78);
    assert_eq!(bytes(&mut ui), changed);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn header_field_help_and_rejected_paste_keep_the_preview_unapplied() {
    let original = dos::mz();
    let mut ui = ui(&original);
    open_field_prompt(&mut ui, "DOS.e_ip");
    type_text(&mut ui, "0008");
    key(&mut ui, KeyCode::Enter);
    ui.paste(&"A".repeat(64));
    assert!(matches!(ui.dialog, Some(Dialog::Input(ref input))
        if input.input.text() == "0008"
            && input.header_field.as_ref().unwrap().preview == Some(8)
            && input.error.as_deref() == Some("Input limit reached")));
    control(&mut ui, KeyCode::Char('g'));
    let help = screen(&mut ui, 100, 35);
    assert!(help.contains("[Header field]"));
    assert!(help.contains("Preview the new value"));
    assert!(!help.contains("Update"));
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(9));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.is_editing());
    key(&mut ui, KeyCode::Enter);
    let mut expected = original;
    dos::put16(&mut expected, 20, 8);
    assert_eq!(bytes(&mut ui), expected);
    assert!(ui.editor.is_editing());
}

#[test]
fn dos_and_netware_header_edit_controls_render_at_reference_sizes() {
    for (original, name, value) in [
        (dos::mz(), "DOS.e_magic", "5A4D/23117"),
        (netware::netware(0), "NetWare.Version", "00000004/4"),
    ] {
        for (width, height) in [(80, 25), (100, 35)] {
            let mut ui = ui(&original);
            key(&mut ui, KeyCode::F(8));
            key(&mut ui, KeyCode::Char('h'));
            select_field(&mut ui, name);

            let fields = screen(&mut ui, width, height);
            let row = fields
                .lines()
                .find(|line| line.contains(name))
                .unwrap_or_else(|| panic!("{width}x{height}\n{fields}"));
            assert!(row.contains(value), "{width}x{height}\n{fields}");
            let footer = fields.lines().last().unwrap();
            let edit = footer.find("Edit").unwrap() as u16;
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let cells = terminal.backend().buffer();
            assert_eq!(cells[(edit, height - 1)].fg, Color::Black);
            assert_eq!(cells[(edit, height - 1)].bg, Color::Cyan);

            key(&mut ui, KeyCode::F(3));
            let prompt = screen(&mut ui, width, height);
            assert!(
                prompt.contains("Header field edit"),
                "{width}x{height}\n{prompt}"
            );
            assert!(prompt.contains(" 'Enter' = preview "), "{prompt}");
            assert_eq!(bytes(&mut ui), original);
            key(&mut ui, KeyCode::Esc);
            assert_eq!(bytes(&mut ui), original);
        }
    }
}

#[test]
fn dos_overlay_field_edit_keeps_the_selected_overlay_and_other_headers_exact() {
    let original = dos::nested_overlays(false);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(12));
    assert!(screen(&mut ui, 100, 35).contains(" at 00000140 "));
    // F3 lists the overlay's own DOS header, as in HIEW 8.63.
    key(&mut ui, KeyCode::F(3));
    for _ in 0..10 {
        key(&mut ui, KeyCode::Down);
    }
    let fields = screen(&mut ui, 100, 35);
    assert!(fields.contains("00000140: Signature"), "{fields}");
    assert!(
        fields.contains("00000154: IP                                   0000/0"),
        "{fields}"
    );
    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "4");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(9));

    let mut changed = original.clone();
    dos::put16(&mut changed, 0x140 + 20, 4);
    assert_eq!(bytes(&mut ui), changed);
    assert_eq!(&changed[..0x140], &original[..0x140]);
    assert_eq!(&changed[0x1d0..], &original[0x1d0..]);
    assert!(ui.editor.is_editing());
    assert!(
        ui.message
            .contains("DOS header staged | F9 saves | Esc discards")
    );
    ui.editor.complete_save(MemorySource::new(changed.clone()));
    ui.dispatch(Command::Goto(FileOffset::new(0x140)));
    key(&mut ui, KeyCode::F(8));
    assert!(screen(&mut ui, 100, 35).contains(" at 00000140 "));
    key(&mut ui, KeyCode::F(5));
    assert_eq!(ui.editor.cursor().get(), 0x184);
}

#[test]
fn dos_header_field_edits_recompute_image_entry_and_overlay_targets() {
    for (name, value, at, stored, function, target) in [
        ("DOS.e_cparhdr", "0005", 8, 5, 4, 0x50),
        ("DOS.e_cparhdr", "0005", 8, 5, 5, 0x84),
        ("DOS.e_cblp", "0130", 2, 0x130, 2, 0x130),
    ] {
        let original = dos::mz();
        let mut ui = ui(&original);
        stage_header_field(&mut ui, name, value);

        let mut changed = original.clone();
        dos::put16(&mut changed, at, stored);
        assert_eq!(bytes(&mut ui), changed);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(function));
        assert_eq!(ui.editor.cursor().get(), target);
        assert_eq!(bytes(&mut ui), changed);
    }
}

#[test]
fn dos_field_prompt_rejects_invalid_and_stale_reviews_without_moving_state() {
    let original = dos::mz();
    let mut ui = ui(&original);
    let cursor = ui.editor.cursor();
    let history = ui.editor.navigation_order();

    open_field_prompt(&mut ui, "DOS.e_ip");
    type_text(&mut ui, "10000");
    key(&mut ui, KeyCode::Enter);
    let invalid = screen(&mut ui, 100, 35);
    assert!(
        invalid.contains("does not fit the selected width"),
        "{invalid}"
    );
    assert_eq!(bytes(&mut ui), original);
    assert_eq!(ui.editor.cursor(), cursor);
    assert_eq!(ui.editor.navigation_order(), history);
    key(&mut ui, KeyCode::Esc);

    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "0008");
    key(&mut ui, KeyCode::Enter);
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(dos::LOAD as u64), &[0xcc])
        .unwrap();
    let snapshot = bytes(&mut ui);
    key(&mut ui, KeyCode::Enter);
    let stale = screen(&mut ui, 100, 35);
    assert!(stale.contains("selection is stale"), "{stale}");
    assert_eq!(bytes(&mut ui), snapshot);
    assert_eq!(ui.editor.cursor(), cursor);
    assert_eq!(ui.editor.navigation_order(), history);
}

#[test]
fn read_only_dos_fields_disable_editing_without_changing_state() {
    let original = dos::mz();
    let editor = Editor::new(Document::new(MemorySource::new(original.clone())), true);
    let mut ui = Ui::new(editor, "read-only-mz.exe".into());
    let cursor = ui.editor.cursor();
    let history = ui.editor.navigation_order();

    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('h'));
    assert!(screen(&mut ui, 100, 35).contains("DOS.e_magic"));
    key(&mut ui, KeyCode::F(3));

    assert!(ui.message.contains("read-only"));
    assert!(matches!(ui.dialog, Some(Dialog::Analysis(_))));
    assert_eq!(bytes(&mut ui), original);
    assert_eq!(ui.editor.cursor(), cursor);
    assert_eq!(ui.editor.navigation_order(), history);
    assert!(!ui.editor.is_editing());
}

#[test]
fn truncated_dos_overlay_stays_raw_and_has_no_selectable_header_fields() {
    let mut original = dos::mz();
    original.truncate(dos::OVERLAY);
    let chain = dos::nested_overlays(false);
    original.extend_from_slice(&chain[dos::OVERLAY..dos::OVERLAY + 27]);
    let mut ui = ui(&original);

    key(&mut ui, KeyCode::F(8));
    let root = screen(&mut ui, 100, 35);
    assert!(root.contains(" at 00000000 "), "{root}");
    key(&mut ui, KeyCode::F(12));
    assert_eq!(screen(&mut ui, 100, 35), root);
    key(&mut ui, KeyCode::F(2));
    assert_eq!(ui.editor.cursor(), FileOffset::new(dos::OVERLAY as u64));
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn editing_dos_signature_falls_back_to_raw_and_undo_restores_the_header() {
    let original = dos::mz();
    let mut ui = ui(&original);
    let cursor = ui.editor.cursor();
    stage_header_field(&mut ui, "DOS.e_magic", "0000");

    let mut changed = original.clone();
    dos::put16(&mut changed, 0, 0);
    assert_eq!(bytes(&mut ui), changed);
    assert!(ui.editor.executable().is_none());
    assert!(ui.message.contains("now raw"));
    assert_eq!(ui.editor.cursor(), cursor);

    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), original);
    key(&mut ui, KeyCode::Esc);
    assert!(!ui.editor.is_editing());
    key(&mut ui, KeyCode::F(8));
    let restored = screen(&mut ui, 100, 35);
    assert!(restored.contains("Signature                           5A4D"));
    assert!(ui.editor.executable().is_some());
}

#[test]
fn dos_padded_overlay_still_exposes_raw_bytes_and_keeps_the_root_header() {
    let image = dos::nested_overlays(true);
    let mut ui = ui(&image);
    key(&mut ui, KeyCode::F(8));
    let root = screen(&mut ui, 100, 35);
    key(&mut ui, KeyCode::F(12));
    assert_eq!(screen(&mut ui, 100, 35), root);
    key(&mut ui, KeyCode::F(2));
    assert!(screen(&mut ui, 100, 35).contains("padding-16-bytes"));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x140));
    key(&mut ui, KeyCode::F(8));
    assert!(screen(&mut ui, 100, 35).contains(" at 00000000 "));
    assert_eq!(bytes(&mut ui), image);
}

#[test]
fn dos_header_keys_use_exact_load_overlay_entry_and_relocation_positions() {
    // A DOS program whose `e_lfanew` names a cut NE header opens the NE
    // window over its stored bytes (HDR-05), and OldHdr there opens the DOS
    // stub panel, as HIEW does, with the NE parser's message (HDR-06). With
    // no newer header, F8 opens the program's own MZ window. Both reach the
    // same places.
    for signature in [b"XY", b"NE"] {
        let mut original = dos::mz();
        dos::put32(&mut original, 0x3c, dos::OVERLAY as u32);
        original[dos::OVERLAY..dos::OVERLAY + 2].copy_from_slice(signature);
        let ne = signature == b"NE";
        let open = |ui: &mut Ui<MemorySource>| {
            key(ui, KeyCode::F(8));
            if ne {
                assert!(screen(ui, 100, 28).contains("Count of file segments      ????"));
                key(ui, KeyCode::F(8));
            }
        };
        let mut ui = ui(&original);
        open(&mut ui);
        let output = screen(&mut ui, 100, 28);
        let mut expected = vec![
            "at 00000000",
            "SS:SP setting                  0040:1234",
            "CS:IP setting                  0003:0004",
            "Overlay length                  00000010",
            "2GoOvr",
            "4Image",
            "6NewExe",
            "10GoHdr",
        ];
        if ne {
            expected.extend(["8NewHdr", "truncated or out-of-range"]);
        }
        for expected in expected {
            assert!(output.contains(expected), "{expected}\n{output}");
        }
        assert!(!screen(&mut ui, 2, 2).contains('\x1b'));
        for (function, expected) in [
            (2, dos::OVERLAY),
            (4, dos::LOAD),
            (5, dos::ENTRY),
            (6, dos::OVERLAY),
            (10, 0),
        ] {
            if ui.dialog.is_none() {
                open(&mut ui);
            }
            key(&mut ui, KeyCode::F(function));
            if !ne && function == 6 {
                // NewExe needs a recognized newer header.
                assert!(
                    screen(&mut ui, 100, 28).contains("No file-backed newer executable header")
                );
                key(&mut ui, KeyCode::Esc);
                continue;
            }
            assert!(ui.dialog.is_none(), "F{function}");
            assert_eq!(ui.editor.cursor().get(), expected as u64);
        }
        if !ne {
            continue;
        }
        for expected in [dos::OVERLAY, dos::ENTRY, dos::LOAD, 0, dos::OVERLAY] {
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor().get(), expected as u64);
        }
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('h'));
        let fields = screen(&mut ui, 100, 28);
        let magic = fields
            .lines()
            .find(|line| line.contains("00000000: DOS.e_magic"))
            .unwrap_or_else(|| panic!("{fields}"));
        assert!(magic.contains("5A4D/23117"), "{magic}");
        key(&mut ui, KeyCode::Char('t'));
        let info = record_info(&mut ui, 100, 28);
        assert!(info.contains("Record   FO 1C+4"), "{info}");
        assert!(info.contains("Target   FO 7C+2"), "{info}");
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor().get(), dos::WORD as u64);
        key(&mut ui, KeyCode::F(5));
        type_text(&mut ui, "0003:0004");
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor().get(), dos::ENTRY as u64);
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn netware_shared_exit_keeps_its_descriptor_and_file_target_separate() {
    let (original, base) = netware::with_shared(0, true);
    let mut ui = ui(&original);
    for (action, expected) in [
        (KeyCode::Char('r'), netware::SHARED_DESCRIPTOR + 52),
        (KeyCode::Enter, base + netware::EXIT),
    ] {
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('t'));
        key(&mut ui, KeyCode::End);
        let output = screen(&mut ui, 100, 28);
        assert!(output.contains("Shared exit"), "{output}");
        let info = record_info(&mut ui, 100, 28);
        assert!(info.contains("Record   FO 13E+4"), "{info}");
        assert!(info.contains("Target   FO 420+1"), "{info}");
        key(&mut ui, action);
        assert_eq!(ui.editor.cursor().get(), expected as u64);
    }
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(5));
    assert_eq!(ui.editor.cursor().get(), (netware::ENTRY + 0x100) as u64);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn netware_header_keys_follow_procedures_and_separate_payloads() {
    let original = netware::netware(1);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    let output = screen(&mut ui, 100, 28);
    for expected in [
        "FIXTURE.LAN",
        "LAN driver",
        "00000004(00000104)",
        "00000010(00000110)",
        "4Unload",
        "5Entry",
        "6Exit",
        "7Librar",
    ] {
        assert!(output.contains(expected), "{expected}\n{output}");
    }
    key(&mut ui, KeyCode::F(5));
    assert_eq!(ui.editor.cursor().get(), netware::ENTRY as u64);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(6));
    assert_eq!(ui.editor.cursor().get(), netware::EXIT as u64);
    for (number, offset) in [
        (2, netware::CUSTOM),
        (9, netware::CODE),
        (10, netware::DATA),
    ] {
        key(&mut ui, KeyCode::F(8));
        control(&mut ui, KeyCode::F(number));
        assert_eq!(ui.editor.cursor().get(), offset as u64);
        assert!(ui.dialog.is_none());
    }
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    assert!(screen(&mut ui, 100, 28).contains("Code bytes"));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), netware::DATA as u64);
    assert!(ui.message.contains("no file-backed target"));
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), 58);
    assert_eq!(bytes(&mut ui), original);

    let mut no_data = original;
    netware::put32(&mut no_data, 54, 0);
    netware::put32(&mut no_data, 114, u32::MAX);
    let mut no_data = super::ui(&no_data);
    let history = no_data.editor.navigation_order();
    key(&mut no_data, KeyCode::F(8));
    control(&mut no_data, KeyCode::F(10));
    assert!(
        no_data
            .message
            .contains("No file-backed NetWare initialized data")
    );
    key(&mut no_data, KeyCode::F(1));
    for _ in 0..8 {
        key(&mut no_data, KeyCode::Down);
    }
    key(&mut no_data, KeyCode::Char(' '));
    let help = screen(&mut no_data, 100, 28);
    assert!(help.contains("[NetWare header]"));
    assert!(help.contains("No file-backed NetWare initialized data"));
    assert_eq!(no_data.editor.cursor().get(), 0);
    assert_eq!(no_data.editor.navigation_order(), history);
    key(&mut no_data, KeyCode::Esc);
    key(&mut no_data, KeyCode::F(6));
    assert!(
        no_data
            .message
            .contains("No file-backed NetWare exit procedure")
    );
    assert_eq!(no_data.editor.cursor().get(), 0);
    assert_eq!(no_data.editor.navigation_order(), history);
    assert!(no_data.dialog.is_some());
}

#[test]
fn netware_header_field_edit_refreshes_entry_navigation_and_is_one_dword() {
    let original = netware::netware(0);
    let mut ui = ui(&original);
    open_field_prompt(&mut ui, "NetWare.EntryCodeOffset");
    type_text(&mut ui, "00000008");
    key(&mut ui, KeyCode::Enter);
    assert_eq!(bytes(&mut ui), original);
    key(&mut ui, KeyCode::Enter);

    let mut changed = original.clone();
    netware::put32(&mut changed, 110, 8);
    assert_eq!(bytes(&mut ui), changed);
    assert_eq!(&changed[..110], &original[..110]);
    assert_eq!(&changed[114..], &original[114..]);
    assert!(field_row(&mut ui, "NetWare.EntryCodeOffset").contains("00000008/8"));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(5));
    assert_eq!(ui.editor.cursor().get(), netware::CODE as u64 + 8);
}

#[test]
fn netware_optional_version_field_edit_refreshes_the_summary() {
    let original = netware::with_product_version(0, [3, 5, 0, 2025, 7, 14], false);
    let mut ui = ui(&original);
    open_field_prompt(&mut ui, "NetWare.ProductVersion.Day");
    type_text(&mut ui, "00000017");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Enter);

    let mut changed = original.clone();
    netware::put32(&mut changed, netware::AUXILIARY_START + 28, 23);
    assert_eq!(bytes(&mut ui), changed);
    key(&mut ui, KeyCode::F(8));
    assert!(screen(&mut ui, 100, 35).contains("Version:     3.05.0 ( 0/07/2025)"));
}

#[test]
fn lan_and_dsk_header_edits_use_the_same_checked_dword_workflow() {
    for module_type in [1, 2] {
        let original = netware::netware(module_type);
        let mut ui = ui(&original);
        stage_header_field(&mut ui, "NetWare.EntryCodeOffset", "00000008");

        let mut changed = original.clone();
        netware::put32(&mut changed, 110, 8);
        assert_eq!(bytes(&mut ui), changed);
        assert_eq!(&changed[..110], &original[..110]);
        assert_eq!(&changed[114..], &original[114..]);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(5));
        assert_eq!(ui.editor.cursor().get(), (netware::CODE + 8) as u64);
    }
}

#[test]
fn absent_and_clipped_netware_optional_fields_are_not_editable() {
    let mut fixtures = vec![netware::netware(0)];
    let mut clipped = netware::with_product_version(0, [3, 5, 0, 2025, 7, 14], false);
    for at in [
        42, 46, 50, 54, 62, 66, 70, 74, 78, 82, 86, 90, 94, 98, 102, 106,
    ] {
        netware::put32(&mut clipped, at, 0);
    }
    clipped.truncate(netware::AUXILIARY_START + 24);
    fixtures.push(clipped);

    for original in fixtures {
        let mut ui = ui(&original);
        assert!(ui.editor.executable().is_some());
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('h'));
        assert!(field_row(&mut ui, "NetWare.Flags").contains("00000000/0"));
        assert!(
            !ui.editor
                .executable()
                .unwrap()
                .header_fields()
                .any(|field| field.name.starts_with("NetWare.ProductVersion"))
        );
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

/// A recognized NetWare header that strict parsing refuses keeps the
/// NetWare window over the stored bytes (UX register HDR-05). F5 Entry of
/// a packed module or another version moves nowhere, nor do F4 Unload and
/// F6 Exit, while Ctrl+F9 Code still reaches its stored range (H21-07).
#[test]
fn truncated_and_unsupported_netware_headers_keep_the_netware_window() {
    let mut truncated = netware::netware(0);
    truncated.truncate(129);
    let mut unsupported_version = netware::netware(0);
    netware::put32(&mut unsupported_version, 24, 5);
    let mut packed = netware::netware(0);
    netware::put32(&mut packed, 24, 0x84);
    let unsupported_type = netware::netware(3);

    for (original, entry) in [
        (truncated, None),
        (
            unsupported_version,
            Some([
                "Only a version 4 header has a checked start procedure",
                "Only a version 4 header has a checked check-unload procedure",
                "Only a version 4 header has a checked exit procedure",
            ]),
        ),
        (
            packed,
            Some([
                "The start procedure of a packed module is not stored",
                "The check-unload procedure of a packed module is not stored",
                "The exit procedure of a packed module is not stored",
            ]),
        ),
        (unsupported_type, None),
    ] {
        let mut ui = ui(&original);
        assert!(ui.editor.executable().is_none());
        key(&mut ui, KeyCode::F(8));
        let window = screen(&mut ui, 100, 35);
        assert!(window.contains("║ Description: "), "{window}");
        assert!(window.contains("│ Module version"), "{window}");
        assert!(
            !window.contains("executable metadata is unavailable"),
            "{window}"
        );
        if let Some(reasons) = entry {
            let cursor = ui.editor.cursor();
            for (code, reason) in [KeyCode::F(5), KeyCode::F(4), KeyCode::F(6)]
                .into_iter()
                .zip(reasons)
            {
                key(&mut ui, code);
                assert_eq!(ui.editor.cursor(), cursor);
                assert!(ui.message.contains(reason), "{}", ui.message);
                assert!(matches!(ui.dialog, Some(Dialog::Analysis(_))));
            }
            // The code image is a stored file range, so Ctrl+F9 reaches it.
            control(&mut ui, KeyCode::F(9));
            assert_eq!(ui.editor.cursor(), FileOffset::new(netware::CODE as u64));
            key(&mut ui, KeyCode::F(8));
        }
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn editing_netware_version_falls_back_to_raw_and_undo_restores_v4() {
    let original = netware::netware(0);
    let mut ui = ui(&original);
    let cursor = ui.editor.cursor();
    stage_header_field(&mut ui, "NetWare.Version", "00000005");

    let mut changed = original.clone();
    netware::put32(&mut changed, 24, 5);
    assert_eq!(bytes(&mut ui), changed);
    assert!(ui.editor.executable().is_none());
    assert!(ui.message.contains("now raw"));
    assert_eq!(ui.editor.cursor(), cursor);

    control(&mut ui, KeyCode::Char('z'));
    assert_eq!(bytes(&mut ui), original);
    key(&mut ui, KeyCode::Esc);
    assert!(!ui.editor.is_editing());
    key(&mut ui, KeyCode::F(8));
    assert!(screen(&mut ui, 100, 35).contains("Generic NLM"));
    assert!(ui.editor.executable().is_some());
}

#[test]
fn netware_product_version_matches_measured_rows_and_keeps_header_jumps() {
    for (fields, caption, notice) in [
        (
            [3, 5, 0, 2025, 7, 14],
            "Version:     3.05.0 ( 0/07/2025)",
            false,
        ),
        (
            [3, 5, 1, 2025, 5, 23],
            "Version:     3.05.c ( 0/05/2025)",
            false,
        ),
        (
            [3, 5, 2, 2025, 1, 31],
            "Version:     3.05.d ( 0/01/2025)",
            false,
        ),
        (
            [12, 34, 56, 2026, 12, 2],
            "Version:    12.34.Ü ( 0/12/2026)",
            true,
        ),
    ] {
        let bytes = netware::with_product_version(0, fields, notice);
        let mut ui = ui(&bytes);
        let generation = ui.editor.document().generation();
        key(&mut ui, KeyCode::F(8));
        for (width, height, left, top) in [(80, 25, 5, 5), (100, 35, 15, 10)] {
            let frame = screen(&mut ui, width, height);
            let rows: Vec<_> = frame.lines().collect();
            assert!(rows[top + 4].contains(caption), "{frame}");
            assert!(rows[top + 5].contains("Module version          00000004"));
            assert_eq!(rows[top + 15].chars().position(|ch| ch == '╚'), Some(left));
            assert!(!frame.contains("generated notice"));
        }
        let summary = screen(&mut ui, 100, 35);
        key(&mut ui, KeyCode::F(2));
        assert!(screen(&mut ui, 100, 35).contains("Module flags: 00000000"));
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 100, 35), summary);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        key(&mut ui, KeyCode::F(5));
        assert_eq!(ui.editor.cursor().get(), netware::ENTRY as u64);
        assert_eq!(ui.editor.document().generation(), generation);
        assert_eq!(super::bytes(&mut ui), bytes);
    }
}

#[test]
fn netware_summary_limits_version_display_to_the_measured_prefix() {
    let source = netware::AUXILIARY_START;
    let original = netware::with_product_version(0, [3, 5, 0, 2025, 7, 23], false);
    for (relative, expected) in [
        (0xa9, Some("Version:     3.05.0 ( 0/07/2025)")),
        (0xaa, Some("Version:     3.05.0 ( 0/00/2025)")),
        (0xad, Some("Version:     3.05.0 ( 0/00/ 233)")),
        (0xba, Some("Version:     0.00.0 ( 0/00/   0)")),
        (0xbb, None),
        (0xc1, None),
    ] {
        let mut fixture = original.clone();
        let description_end = relative - 18;
        fixture[0x82] = (description_end - 0x83) as u8;
        fixture[0x83..description_end].fill(b'D');
        fixture[description_end] = 0;
        fixture[description_end + 1..relative].copy_from_slice(&original[source - 17..source]);
        fixture[relative..relative + 32].copy_from_slice(&original[source..source + 32]);

        let mut ui = ui(&fixture);
        key(&mut ui, KeyCode::F(8));
        let summary = screen(&mut ui, 100, 35);
        assert!(summary.contains("Generic NLM"), "{summary}");
        if let Some(expected) = expected {
            assert!(summary.contains(expected), "{summary}");
        } else {
            assert!(!summary.contains("Version:"), "{summary}");
        }
        assert_eq!(bytes(&mut ui), fixture);
    }
}

#[test]
fn netware_flags_libraries_and_unload_use_the_native_header_workflow() {
    let original = netware::with_loader(0);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    for (width, height, left, top) in [(80, 25, 5, 5), (100, 35, 15, 10)] {
        let rendered = screen(&mut ui, width, height);
        let rows: Vec<_> = rendered.lines().collect();
        assert_eq!(rows[top].chars().position(|ch| ch == '╔'), Some(left));
        assert_eq!(rows[top].chars().position(|ch| ch == '╗'), Some(left + 69));
        assert_eq!(rows[top + 14].chars().position(|ch| ch == '╚'), Some(left));
        assert!(rows[top + 1].contains("Description: Generated example"));
        assert!(rows[top + 9].contains("00000160[        2]"));
        assert!(rows[top + 10].contains("000001E0[        2]"));
        assert!(rows[top + 11].contains("000001C0[        2]"));
    }
    key(&mut ui, KeyCode::F(2));
    let flags = screen(&mut ui, 100, 35);
    assert!(flags.contains("Module flags: 00000000"));
    assert!(flags.contains("2: Syncronize"));
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 100, 35).contains("4Unload"));
    key(&mut ui, KeyCode::F(7));
    let list = screen(&mut ui, 100, 35);
    for expected in ["Autoload library", "TESTLIB", "DEMO"] {
        assert!(list.contains(expected), "{expected}\n{list}");
    }
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(screen(&mut ui, 100, 35).contains("7Librar"));
    assert_eq!(ui.editor.cursor().get(), 0);
    key(&mut ui, KeyCode::F(4));
    assert_eq!(ui.editor.cursor().get(), netware::CODE as u64 + 0x18);
    assert!(ui.dialog.is_none());
    key(&mut ui, KeyCode::F(8));
    control(&mut ui, KeyCode::F(10));
    assert_eq!(ui.editor.cursor().get(), netware::DATA as u64);
    let data = screen(&mut ui, 100, 35);
    assert!(data.lines().next().unwrap().contains("NLM"));
    assert!(
        data.lines()
            .skip(1)
            .any(|line| line.contains(".00000000:  42")),
        "{data}"
    );
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

use super::pe_checksum_fixture as pe_directories;

#[test]
fn pe_directory_keys_keep_payload_and_descriptor_navigation_separate() {
    let original = pe_directories::sample(0x8664);
    let mut ui = ui(&original);
    for (name, command, expected) in [
        ("PE.Directory[4]", KeyCode::Char('r'), 0x128),
        ("PE.Directory[4]", KeyCode::Enter, 0x780),
        ("PE.ResourceData", KeyCode::Enter, 0x500),
        ("PE.ResourceData", KeyCode::Char('r'), 0x360),
    ] {
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('t'));
        let selected = ui
            .editor
            .executable()
            .unwrap()
            .records
            .iter()
            .position(|record| record.name.starts_with(name))
            .unwrap();
        for _ in 0..selected {
            key(&mut ui, KeyCode::Down);
        }
        let dialog = screen(&mut ui, 120, 32);
        assert!(dialog.contains("Num Status | Record | Name"));
        assert!(dialog.contains(name));
        key(&mut ui, command);
        assert_eq!(ui.editor.cursor().get(), expected);
        assert!(ui.dialog.is_none());
    }
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
}

#[test]
fn pe_f10_and_f12_filter_lists_but_keep_full_record_identity() {
    let original = pe_directories::sample(0x14c);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    let header = screen(&mut ui, 110, 30);
    let bar = header.lines().last().unwrap();
    assert!(bar.contains("Dir") && bar.contains("Resour"), "{bar}");
    key(&mut ui, KeyCode::F(10));
    assert!(screen(&mut ui, 100, 30).contains("Name       RVA      Size"));
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), 0x178);

    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(12));
    let dialog = screen(&mut ui, 110, 30);
    assert!(
        dialog.contains("═    Type    |    Size|   ID|Name ═"),
        "{dialog}"
    );
    assert!(
        dialog
            .lines()
            .any(|line| line.contains("RCData") && line.contains("1033 Café")),
        "{dialog}"
    );
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x504);
    assert_unchanged(&mut ui, &original);
}

#[test]
fn pe_summary_matches_hiew_rows_and_aligned_overlay_start() {
    // HIEW 8.63 cells at 80x25 on the generated resource-store images.
    let summary = |image: &[u8]| {
        let mut ui = ui(image);
        key(&mut ui, KeyCode::F(8));
        let frame = screen(&mut ui, 80, 25);
        assert_unchanged(&mut ui, image);
        frame
            .lines()
            .map(|line| line.chars().skip(5).take(70).collect::<String>())
            .collect::<Vec<_>>()
    };
    let rows = summary(&pe_directories::resource_store_sample(0x14c));
    assert!(rows[4].starts_with("╔═"), "{rows:#?}");
    assert_eq!(
        rows[5],
        "║ Count of sections              1 │ Machine                Intel386 ║"
    );
    assert_eq!(
        rows[16],
        "║ Stack          00000000/00000000 │ Heap          00000000/00000000 ║"
    );
    assert!(rows[17].starts_with("║ Checksum"));
    assert!(rows[20].starts_with("╚═"), "{rows:#?}");

    let mut stack = pe_directories::resource_store_sample(0x14c);
    for (field, value) in [
        (72, 0x0010_0000_u32),
        (76, 0x1000),
        (80, 0x0020_0000),
        (84, 0x2000),
    ] {
        stack[0x98 + field..0x98 + field + 4].copy_from_slice(&value.to_le_bytes());
    }
    assert_eq!(
        summary(&stack)[16],
        "║ Stack          00100000/00001000 │ Heap          00200000/00002000 ║"
    );

    // The stored section ends at 700h, but HIEW rounds its 500h bytes up to
    // the 200h file alignment and reports no overlay in this 800h-byte file.
    let wide = summary(&pe_directories::resource_store_sample(0x8664));
    assert!(wide[4].starts_with("╔═"), "{wide:#?}");
    assert_eq!(
        wide[16],
        "║ Stack          00000000`00000000 │ Heap          00000000`00000000 ║"
    );
    assert_eq!(
        wide[17],
        "║ Stack commit   00000000`00000000 │ Heap commit   00000000`00000000 ║"
    );
    assert!(wide[21].starts_with("╚═"), "{wide:#?}");
    let mut aligned = pe_directories::resource_store_sample(0x14c);
    let section = 0x98 + 0xe8;
    aligned[section + 16..section + 20].copy_from_slice(&0x410_u32.to_le_bytes());
    aligned[0x98 + 36..0x98 + 40].copy_from_slice(&0x100_u32.to_le_bytes());
    let rows = summary(&aligned);
    assert!(rows[4].starts_with("╔═"), "{rows:#?}");
    assert_eq!(
        rows[18],
        "║ Overlay        00000700[00000100/256/0,250 Kb]                     ║"
    );
    assert!(rows.iter().all(|row| !row.contains("Stack commit")));
}

#[test]
fn pe_summary_defers_directory_reads_until_f8_and_waits_for_publication() {
    let original = pe_directories::summary_tables(64)
        .into_iter()
        .find(|(name, _)| *name == "regular")
        .unwrap()
        .1;
    let mut ui = ui(&original);
    ui.cooperative_analysis = true;
    ui.editor.refresh_analysis();
    assert!(ui.editor.pe_summary_rows().is_none());
    key(&mut ui, KeyCode::F(8));
    assert_eq!(
        ui.analysis_preparation.take(),
        Some(AnalysisPreparation::PeSummary)
    );
    assert!(ui.dialog.is_none());
    let canceled = std::sync::atomic::AtomicBool::new(false);
    let prepared = ui.editor.prepare_pe_summary(&canceled).unwrap();
    assert!(ui.editor.pe_summary_rows().is_none());
    ui.editor.apply_analysis(prepared).unwrap();
    ui.complete_analysis_preparation(AnalysisPage::Overview);
    assert!(ui.analysis_preparation.is_none());
    assert!(matches!(&ui.dialog, Some(Dialog::Analysis(d)) if d.page == AnalysisPage::Overview));
    assert!(ui.editor.symbols().is_none());
    key(&mut ui, KeyCode::F(7));
    assert_eq!(
        ui.analysis_preparation,
        Some(AnalysisPreparation::Page(AnalysisPage::Imports))
    );
    assert_unchanged(&mut ui, &original);
}

#[test]
fn pe_summary_rechecks_slots_on_return_from_a_stale_list() {
    let original = pe_directories::summary_tables(64)
        .into_iter()
        .find(|(name, _)| *name == "regular")
        .unwrap()
        .1;
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(7));
    assert!(matches!(&ui.dialog, Some(Dialog::Analysis(d)) if d.page == AnalysisPage::Imports));
    let cursor = ui.editor.cursor();
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(0x360), &[0; 8])
        .unwrap();
    ui.editor.refresh_analysis();
    ui.cooperative_analysis = true;
    let canceled = std::sync::atomic::AtomicBool::new(false);
    // Drop a finished result as the native input drain does on cancellation.
    // The stale list stays visible until a successful retry.
    for publish in [false, true] {
        key(&mut ui, KeyCode::Esc);
        assert_eq!(
            ui.analysis_preparation.take(),
            Some(AnalysisPreparation::PeSummary)
        );
        let prepared = ui.editor.prepare_pe_summary(&canceled).unwrap();
        assert!(matches!(&ui.dialog, Some(Dialog::Analysis(d)) if d.page == AnalysisPage::Imports));
        assert!(ui.editor.pe_summary_rows().is_none());
        if publish {
            ui.editor.apply_analysis(prepared).unwrap();
            ui.complete_analysis_preparation(AnalysisPage::Overview);
        }
    }
    key(&mut ui, KeyCode::F(7));
    assert!(matches!(&ui.dialog, Some(Dialog::Analysis(d)) if d.page == AnalysisPage::Overview));
    assert!(ui.analysis_preparation.is_none());
    assert_eq!(ui.editor.cursor(), cursor);
    assert!(ui.editor.document().is_dirty());
    let mut actual = vec![0; original.len()];
    ui.editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut actual)
        .unwrap();
    let mut expected = original;
    expected[0x360..0x368].fill(0);
    assert_eq!(actual, expected);
}

#[test]
fn pe_summary_grays_import_and_export_without_their_directories() {
    for bits in [32, 64] {
        for (case, image) in pe_directories::summary_tables(bits) {
            let active = match case {
                "regular" | "regularZeroSize" | "shortdesc" | "iatNoLookup" | "emptyIAT"
                | "emptyfirst" | "delayalone" | "delayname" => Some(AnalysisPage::Imports),
                "withExport" | "ordinalExport" | "zeroSizeExport" => Some(AnalysisPage::Exports),
                "absent" | "basic" | "rvaonly" | "justsize" | "emptybound" | "onlyiat"
                | "iatonly" | "boundname" | "regularZeroSlot" | "emptydelay" | "emptyexport"
                | "emptyExportSlot" => None,
                _ => panic!("missing reference observation for {case}"),
            };
            for (width, height) in [(80, 25), (100, 35)] {
                let mut ui = ui(&image);
                let revision = ui.editor.document().revision().unwrap();
                let start = ui.editor.cursor();
                key(&mut ui, KeyCode::F(8));
                assert!(ui.editor.symbols().is_none(), "{case}");
                let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                terminal.draw(|frame| ui.render(frame)).unwrap();
                let cells = terminal.backend().buffer();
                for (slot, caption, page) in [
                    (7, "Import", AnalysisPage::Imports),
                    (9, "Export", AnalysisPage::Exports),
                ] {
                    // BAR-01 distributes the four extra cells to the first slots.
                    let x = (slot - 1) * 8 + if width == 80 { 2 } else { 6 };
                    let text: String = (x..x + 6)
                        .map(|x| cells[(x, height - 1)].symbol())
                        .collect();
                    let enabled = active == Some(page);
                    assert_eq!(text, caption, "{case} PE{bits} {width}");
                    let expected = if enabled { Color::Black } else { Color::Gray };
                    assert_eq!(
                        cells[(x, height - 1)].fg,
                        expected,
                        "{case} PE{bits} {width} {caption}"
                    );
                    key(&mut ui, KeyCode::F(slot as u8));
                    if enabled {
                        assert!(
                            matches!(&ui.dialog, Some(Dialog::Analysis(d)) if d.page == page),
                            "{case}"
                        );
                        let list = screen(&mut ui, width, height);
                        let marker = match case {
                            "ordinalExport" => "    1  .",
                            "withExport" | "zeroSizeExport" => "Hello",
                            _ => "Example",
                        };
                        assert!(list.contains(marker), "{case} PE{bits} {list}");
                        key(&mut ui, KeyCode::Esc);
                    }
                    assert!(
                        matches!(&ui.dialog, Some(Dialog::Analysis(d)) if d.page == AnalysisPage::Overview),
                        "{case}"
                    );
                    assert_eq!(ui.editor.cursor(), start);
                    assert_eq!(ui.editor.document().revision().unwrap(), revision);
                    assert_unchanged(&mut ui, &image);
                }
            }
        }
    }
}

#[test]
fn pe_resource_store_uses_sorted_checked_selection_and_returns_to_the_list() {
    for machine in [0x14c, 0x8664] {
        let original = pe_directories::resource_store_sample(machine);
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(12));
        let history = ui.editor.navigation_order();
        let cursor = ui.editor.cursor();
        key(&mut ui, KeyCode::Down);

        for (function, names, selection) in [
            (3, ["RCData", "Manifest", "Version", "Icon"], 0),
            (4, ["Manifest", "Version", "Icon", "RCData"], 3),
            (2, ["Icon", "RCData", "Version", "Manifest"], 1),
        ] {
            key(&mut ui, KeyCode::F(function));
            key(&mut ui, KeyCode::F(function));
            let dialog = screen(&mut ui, 100, 25);
            let positions = names.map(|name| dialog.find(name).unwrap());
            assert!(
                positions.windows(2).all(|pair| pair[0] < pair[1]),
                "{dialog}"
            );
            assert!(
                matches!(&ui.dialog, Some(Dialog::Analysis(dialog)) if dialog.selected == selection)
            );
        }

        let sorted = screen(&mut ui, 100, 25);
        key(&mut ui, KeyCode::F(9));
        let prompt = screen(&mut ui, 100, 25);
        assert!(prompt.contains("Store resource") && prompt.contains("RCData_11"));
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 100, 25), sorted);

        key(&mut ui, KeyCode::F(9));
        let UiAction::ExportBlock(request) = key(&mut ui, KeyCode::Enter) else {
            panic!("expected a raw resource range copy");
        };
        assert!(request.resource && !request.replace_existing);
        assert_eq!(request.path, std::path::PathBuf::from("RCData_11"));
        assert_eq!(request.range.offset.get(), 0x620);
        assert_eq!(request.range.len, 3);
        ui.confirm_block_output();
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 100, 25), prompt);
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 100, 25), sorted);
        key(&mut ui, KeyCode::F(9));
        ui.confirm_block_output();
        assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
        assert!(
            matches!(key(&mut ui, KeyCode::Char('y')), UiAction::ExportBlock(request)
            if request.resource && request.replace_existing)
        );
        ui.report_export_success(3);
        assert!(matches!(&ui.dialog, Some(Dialog::Analysis(dialog)) if dialog.selected == 1));
        assert_eq!(ui.editor.cursor(), cursor);
        assert_eq!(ui.editor.navigation_order(), history);
        assert_unchanged(&mut ui, &original);

        key(&mut ui, KeyCode::F(4));
        key(&mut ui, KeyCode::Char('r'));
        assert_eq!(ui.editor.cursor().get(), 0x510);
    }
}

#[test]
fn a_pe_resource_becomes_the_block_that_store_writes() {
    let original = pe_directories::resource_store_sample(0x14c);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(12));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Char('*'));
    assert_eq!(ui.message, "Marked 3 bytes at 620");
    assert!(matches!(&ui.dialog, Some(Dialog::Analysis(dialog)) if dialog.selected == 1));
    let block = ui.editor.block_selection().unwrap();
    let UiAction::Continue = key(&mut ui, KeyCode::F(9)) else {
        panic!("expected the file name prompt");
    };
    let UiAction::ExportBlock(request) = key(&mut ui, KeyCode::Enter) else {
        panic!("expected a raw resource range copy");
    };
    assert_eq!(block.range, request.range);
    ui.confirm_block_output();
    assert_unchanged(&mut ui, &original);

    // An entry without bytes in the file keeps the block of before.
    let mut missing = original.clone();
    pe_directories::dword(&mut missing, 0x500, 0x2fff);
    let mut ui = self::ui(&missing);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(12));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Char('*'));
    let block = ui.editor.block_selection();
    assert!(block.is_some());
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Char('*'));
    assert_eq!(ui.message, "No checked resource payload is available");
    assert_eq!(ui.editor.block_selection(), block);
}

#[test]
fn tab_shows_and_hides_the_addresses_of_pe_resources() {
    let mut ui = ui(&pe_directories::resource_store_sample(0x8664));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(12));
    let plain = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::Tab);
    let shown = screen(&mut ui, 80, 25);
    assert!(
        shown.contains("═  Type  |   RVA  |    Size|   ID|Name ═"),
        "{shown}"
    );
    assert!(
        shown.contains("║ RCData   00001420        3  1041 11 "),
        "{shown}"
    );
    // The order and the selection are those of before.
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::F(3));
    assert!(matches!(&ui.dialog, Some(Dialog::Analysis(dialog)) if dialog.selected == 0));
    key(&mut ui, KeyCode::F(2));
    key(&mut ui, KeyCode::Up);
    key(&mut ui, KeyCode::Tab);
    assert_eq!(screen(&mut ui, 80, 25), plain);
}

/// The list of strings with `steps` rows below the first one selected, and
/// then Ctrl+Enter, which most terminals report as Ctrl+J.
fn find_string_id(ui: &mut Ui<MemorySource>, steps: usize) {
    open_pe_resource_strings(ui);
    for _ in 0..steps {
        key(ui, KeyCode::Down);
    }
    ui.key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL));
    finish_reference_scan(ui);
}

fn finish_reference_scan(ui: &mut Ui<MemorySource>) {
    for _ in 0..1000 {
        if !ui.editor.is_searching() {
            return;
        }
        ui.advance_search();
    }
    panic!("the scan does not end");
}

#[test]
fn code_that_passes_the_id_of_a_resource_string_is_found() {
    // ID 17 in both, and the same bytes in the data of the resources.
    for (machine, code, hits) in [
        // mov ecx, 11h; push 11h; push 11h as four bytes; push 1011h; ret
        (
            0x14c,
            &[
                0xb9, 0x11, 0, 0, 0, 0x6a, 0x11, 0x68, 0x11, 0, 0, 0, 0x68, 0x11, 0x10, 0, 0, 0xc3,
            ][..],
            &[0x205, 0x207][..],
        ),
        // mov eax, 11h; mov edx, 11h; mov r8d, 11h; mov edx, 12h; ret
        (
            0x8664,
            &[
                0xb8, 0x11, 0, 0, 0, 0xba, 0x11, 0, 0, 0, 0x41, 0xb8, 0x11, 0, 0, 0, 0xba, 0x12, 0,
                0, 0, 0xc3,
            ][..],
            &[0x205, 0x20a][..],
        ),
    ] {
        let mut image = pe_directories::string_table_sample(machine);
        image[0x200..0x300].fill(0x90);
        image[0x200..0x200 + code.len()].copy_from_slice(code);
        let mut ui = ui(&image);
        find_string_id(&mut ui, 5);
        assert!(ui.dialog.is_none(), "{}", ui.message);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        assert_eq!(ui.editor.cursor().get(), hits[0], "{}", ui.message);
        assert_eq!(
            ui.message,
            format!(
                "{:016X} passes this number, perhaps not as an ID; Ctrl+F6 finds the next",
                hits[0]
            )
        );
        ui.key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL));
        finish_reference_scan(&mut ui);
        assert_eq!(ui.editor.cursor().get(), hits[1]);
        ui.key(KeyEvent::new(KeyCode::F(6), KeyModifiers::CONTROL));
        finish_reference_scan(&mut ui);
        assert!(matches!(ui.dialog, Some(Dialog::ReferenceMiss)));
        assert_eq!(ui.editor.cursor().get(), hits[1]);
        assert_unchanged(&mut ui, &image);
    }
}

#[test]
fn the_search_for_a_string_id_reads_only_executable_sections() {
    let mut image = pe_directories::string_table_sample(0x14c);
    image[0x200..0x300].fill(0x90);
    image[0x200..0x202].copy_from_slice(&[0x6a, 0x11]);
    // The characteristics of the only section: initialized data, read.
    pe_directories::dword(&mut image, 0x98 + 96 + 17 * 8 + 36, 0x4000_0040);
    let mut ui = ui(&image);
    find_string_id(&mut ui, 5);
    assert!(matches!(ui.dialog, Some(Dialog::ReferenceMiss)));
    assert_eq!(ui.editor.cursor().get(), 0);
}

#[test]
fn pe_resource_store_rejects_missing_or_stale_payloads() {
    let mut original = pe_directories::resource_store_sample(0x14c);
    pe_directories::dword(&mut original, 0x500, 0x2fff);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(12));
    key(&mut ui, KeyCode::F(9));
    assert!(ui.message.contains("No checked resource payload"));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::F(9));
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(0x510), &[0])
        .unwrap();
    assert_eq!(key(&mut ui, KeyCode::Enter), UiAction::Continue);
    assert!(screen(&mut ui, 100, 25).contains("Resource selection is stale"));
    assert_eq!(ui.editor.cursor().get(), 0);
}

#[test]
fn pe_directory_rva_and_enter_open_checked_bytes_in_hex() {
    for (bits, machine, directory) in [(32, 0x14c, 0xf8), (64, 0x8664, 0x108)] {
        let mut original = pe_directories::sample(machine);
        // A stored export range and a real COFF descriptor that must stay in T.
        pe_directories::dword(&mut original, directory, 0x1000);
        pe_directories::dword(&mut original, directory + 4, 0x10);
        original[directory + 3 * 8..directory + 4 * 8].fill(0);
        pe_directories::dword(&mut original, 0x8c, 0x7a0);
        pe_directories::dword(&mut original, 0x90, 1);
        pe_directories::dword(&mut original, 0x7b2, 4);
        let mut ui = ui(&original);
        ui.editor
            .dispatch(Command::SetMode(ViewMode::Code))
            .unwrap();
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(10));
        let panel = screen(&mut ui, 100, 25);
        assert!(
            panel.contains("Export       00001000 00000010"),
            "PE{bits}\n{panel}"
        );
        assert!(!panel.contains("COFF.SymbolTable"), "PE{bits}\n{panel}");
        assert!(panel.lines().last().unwrap().contains("RVA"));

        key(&mut ui, KeyCode::F(5));
        assert_eq!(ui.editor.cursor().get(), 0x200);
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        assert!(ui.dialog.is_none());
        ui.editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(ui.editor.cursor().get(), 0);
        assert_eq!(ui.editor.mode(), ViewMode::Code);

        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(10));
        for _ in 0..3 {
            key(&mut ui, KeyCode::Down);
        }
        let history = ui.editor.navigation_order();
        key(&mut ui, KeyCode::F(5));
        key(&mut ui, KeyCode::Enter);
        assert!(ui.message.contains("no file-backed target"));
        assert_eq!(ui.editor.cursor().get(), 0);
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        assert_eq!(ui.editor.navigation_order(), history);
        assert!(ui.dialog.is_some());

        key(&mut ui, KeyCode::Down);
        assert!(screen(&mut ui, 100, 25).contains("Security     00000780 00000020"));
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor().get(), 0x780);
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        assert!(ui.dialog.is_none());
        let hex = screen(&mut ui, 100, 25);
        assert!(hex.lines().nth(1).unwrap().contains("CERT"), "{hex}");
        assert_unchanged(&mut ui, &original);
    }
}

#[test]
fn pe_f10_global_pointer_navigates_to_a_stored_address_without_a_payload() {
    for (machine, field) in [(0x14c, 0x138), (0x8664, 0x148)] {
        for (rva, size, blocked) in [
            (0x1040, 0, None),
            (0x1550, 0, Some("zero-fill")),
            (0x1040, 4, Some("global pointer size must be zero")),
        ] {
            let mut original = pe_directories::sample(machine);
            pe_directories::dword(&mut original, field, rva);
            pe_directories::dword(&mut original, field + 4, size);
            original[0x240..0x248].copy_from_slice(b"GP-POINT");
            let mut ui = ui(&original);
            ui.editor
                .dispatch(Command::SetMode(ViewMode::Code))
                .unwrap();
            key(&mut ui, KeyCode::F(8));
            key(&mut ui, KeyCode::F(10));
            for _ in 0..8 {
                key(&mut ui, KeyCode::Down);
            }
            let panel = screen(&mut ui, 80, 25);
            assert!(
                panel.contains(&format!("MIPS GP      {rva:08X} {size:08X}")),
                "{panel}"
            );
            if let Some(reason) = blocked {
                let history = ui.editor.navigation_order();
                key(&mut ui, KeyCode::F(5));
                key(&mut ui, KeyCode::Enter);
                assert!(ui.message.contains(reason), "{}", ui.message);
                assert_eq!(ui.editor.cursor().get(), 0);
                assert_eq!(ui.editor.mode(), ViewMode::Code);
                assert_eq!(ui.editor.navigation_order(), history);
                assert!(
                    matches!(&ui.dialog, Some(Dialog::Analysis(dialog)) if dialog.selected == 8)
                );
                key(&mut ui, KeyCode::Char('r'));
                assert_eq!(ui.editor.cursor().get(), field as u64);
            } else {
                key(&mut ui, KeyCode::F(2));
                let info = screen(&mut ui, 80, 25);
                assert!(info.contains("Target   FO 240"), "{info}");
                key(&mut ui, KeyCode::Esc);
                key(&mut ui, KeyCode::Enter);
                assert_eq!(ui.editor.cursor().get(), 0x240);
                assert_eq!(ui.editor.mode(), ViewMode::Hex);
                assert!(ui.dialog.is_none());
                let hex = screen(&mut ui, 100, 35);
                assert!(hex.lines().nth(1).unwrap().contains("GP-POINT"), "{hex}");
                ui.editor.dispatch(Command::ReturnNavigation).unwrap();
                assert_eq!(ui.editor.cursor().get(), 0);
                assert_eq!(ui.editor.mode(), ViewMode::Code);
            }
            assert_eq!(bytes(&mut ui), original);
        }
    }
}

#[test]
fn pe_directory_list_keeps_raw_unknown_payloads_and_budget_suffixes_reachable() {
    for (machine, descriptor) in [(0x14c, 0x178), (0x8664, 0x188)] {
        let original = pe_directories::sample(machine);
        let mut ui = super::ui(&original);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(10));
        key(&mut ui, KeyCode::End);
        assert!(screen(&mut ui, 100, 25).contains("#16          000012E0 00000004"));
        key(&mut ui, KeyCode::F(5));
        assert_eq!(ui.editor.cursor().get(), 0x4e0);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(10));
        key(&mut ui, KeyCode::End);
        key(&mut ui, KeyCode::Char('r'));
        assert_eq!(ui.editor.cursor().get(), descriptor);
        assert_eq!(bytes(&mut ui), original);

        let original = pe_directories::many_directory_entries_sample(
            machine,
            formats::MAX_FORMAT_RECORDS + 10,
        );
        let mut ui = super::ui(&original);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('t'));
        key(&mut ui, KeyCode::End);
        let panel = screen(&mut ui, 100, 25);
        assert!(panel.contains("PE.DirectoryTable.RawSuffix"), "{panel}");
        let raw = ui
            .editor
            .executable()
            .unwrap()
            .records
            .last()
            .unwrap()
            .record;
        key(&mut ui, KeyCode::Char('r'));
        assert_eq!(ui.editor.cursor(), raw.offset);
        assert!(ui.dialog.is_none());
    }
}

#[test]
fn ne_header_keys_browse_exact_segments_and_skip_unbacked_targets() {
    let original = ne::ne();
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    let output = screen(&mut ui, 100, 28);
    for expected in [
        "Count of file segments",
        "0001:0004",
        "0003:0028",
        "4GoHdr",
        "5Entry",
        "6SegTbl",
    ] {
        assert!(output.contains(expected), "{expected}\n{output}");
    }
    key(&mut ui, KeyCode::F(4));
    assert_eq!(ui.editor.cursor().get(), ne::HEADER as u64);
    key(&mut ui, KeyCode::F(8));
    control(&mut ui, KeyCode::F(2));
    assert_eq!(ui.editor.cursor().get(), ne::SEGMENTS as u64);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 100, 28).contains("Go to the raw segment table bytes"));
    for _ in 0..9 {
        key(&mut ui, KeyCode::Down);
    }
    key(&mut ui, KeyCode::Char(' '));
    assert_eq!(ui.editor.cursor().get(), ne::SEGMENTS as u64);
    assert!(ui.dialog.is_none());
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(6));
    assert!(screen(&mut ui, 100, 28).contains("1/0001 CODE"));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), ne::DATA as u64);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.message.contains("no file-backed target"));
    assert_eq!(ui.editor.cursor().get(), ne::DATA as u64);
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), ne::SEGMENTS as u64 + 16);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(5));
    assert_eq!(ui.editor.cursor().get(), ne::ENTRY as u64);
    assert!(ui.dialog.is_none());
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn ne_self_loader_panel_checks_callbacks_and_keeps_raw_slots_navigable() {
    use super::dialog_inventory::{help_binding_index, select_help_binding};

    let original = ne::with_self_loader();
    for (width, height) in [(80, 25), (100, 35)] {
        let mut ui = ui(&original);
        ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        key(&mut ui, KeyCode::F(8));
        let summary = screen(&mut ui, width, height);
        assert!(summary.contains("10SelfLd"));
        key(&mut ui, KeyCode::F(10));
        let panel = screen(&mut ui, width, height);
        assert!(panel.contains("Version               3041"), "{panel}");
        assert!(panel.contains("Startup          0001:0030"), "{panel}");
        assert!(panel.contains("Reload           0000:0000"), "{panel}");
        assert!(panel.lines().last().unwrap().contains("1Help"));
        key(&mut ui, KeyCode::F(2));
        assert_eq!(screen(&mut ui, width, height), panel);
        control(&mut ui, KeyCode::Char('g'));
        let fallback = screen(&mut ui, width, height);
        assert!(fallback.contains("[NE self-loader]"), "{fallback}");
        assert!(
            fallback.contains("No checked reload procedure"),
            "{fallback}"
        );
        let reload = KeyEvent::new(KeyCode::F(2), KeyModifiers::NONE);
        let index = help_binding_index(ui.active_help().unwrap(), reload);
        select_help_binding(index, |code| {
            key(&mut ui, code);
        });
        assert!(ui.active_help().is_some());
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, width, height), panel);
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, width, height), summary);
        key(&mut ui, KeyCode::Char('t'));
        key(&mut ui, KeyCode::End);
        assert!(screen(&mut ui, width, height).contains("NE.SelfLoader.SetOwner"));
        key(&mut ui, KeyCode::Char('r'));
        assert_eq!(ui.editor.cursor().get(), (ne::CODE + 0x24) as u64);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(5));
        assert_eq!(ui.editor.cursor().get(), (ne::CODE + 0x30) as u64);
        let mapped = screen(&mut ui, width, height);
        assert!(mapped.lines().next().unwrap().contains("NE.00010030│"));
        assert!(mapped.lines().nth(1).unwrap().contains(".00010030:"));
        ui.editor.dispatch(Command::ToggleFileOffsets).unwrap();
        let physical = screen(&mut ui, width, height);
        assert!(physical.lines().next().unwrap().contains("NE 00000230│"));
        assert!(physical.lines().nth(1).unwrap().contains(" 00000230:"));
        assert_eq!(ui.editor.cursor().get(), (ne::CODE + 0x30) as u64);
        assert_eq!(bytes(&mut ui), original);
    }
}

#[test]
fn ne_self_loader_callbacks_follow_only_checked_chains() {
    use super::dialog_inventory::{help_binding_index, select_help_binding};

    let original = ne::with_chained_self_loader();
    let mut chained = ui(&original);
    let mut fallback = ui(&original);
    for app in [&mut chained, &mut fallback] {
        app.editor
            .dispatch(Command::SetMode(ViewMode::Hex))
            .unwrap();
    }
    for (button, address) in [(5, 0x30), (2, 0x34), (6, 0x38)] {
        for app in [&mut chained, &mut fallback] {
            key(app, KeyCode::F(8));
            key(app, KeyCode::F(10));
        }
        key(&mut chained, KeyCode::F(button));
        key(&mut fallback, KeyCode::F(1));
        let shortcut = KeyEvent::new(KeyCode::F(button), KeyModifiers::NONE);
        let index = help_binding_index(fallback.active_help().unwrap(), shortcut);
        select_help_binding(index, |code| {
            key(&mut fallback, code);
        });

        assert!(chained.dialog.is_none());
        assert_eq!(chained.editor.cursor().get(), (ne::CODE + address) as u64);
        assert!(fallback.dialog.is_none());
        assert_eq!(fallback.editor.cursor(), chained.editor.cursor());
        assert_eq!(fallback.top, chained.top);
        assert_eq!(bytes(&mut fallback), original);
    }
    assert_eq!(bytes(&mut chained), original);

    let mut numeric = original;
    ne::put16(&mut numeric, ne::CODE, 0x00a0);
    let mut conventional = ui(&numeric);
    key(&mut conventional, KeyCode::F(8));
    let summary = screen(&mut conventional, 80, 25);
    key(&mut conventional, KeyCode::F(10));
    assert_eq!(screen(&mut conventional, 80, 25), summary);
}

#[test]
fn legacy_flags_and_module_lists_keep_context_behind_help() {
    for (original, raw_record) in [
        (ne::with_loader(), false),
        (linear::with_tables(false), true),
        (linear::with_tables(true), true),
        (netware::with_loader(0), false),
    ] {
        for (slot, topic) in [(2, "[Header flags]"), (7, "[Module list]")] {
            let mut app = ui(&original);
            let cursor = app.editor.cursor();
            key(&mut app, KeyCode::F(8));
            let summary = screen(&mut app, 100, 35);
            key(&mut app, KeyCode::F(slot));
            if slot == 7 {
                key(&mut app, KeyCode::Down);
            }
            let panel = screen(&mut app, 100, 35);
            let Some(Dialog::Analysis(dialog)) = &app.dialog else {
                panic!("expected a nested header panel");
            };
            let selected = dialog.selected;
            assert!(panel.lines().last().unwrap().contains("1Help"));
            key(&mut app, KeyCode::F(1));
            let help = screen(&mut app, 100, 35);
            assert!(help.contains(topic), "{help}");
            assert_eq!(
                help.contains("Go to the exact module record"),
                slot == 7 && raw_record
            );
            key(&mut app, KeyCode::End);
            key(&mut app, KeyCode::Esc);
            assert_eq!(screen(&mut app, 100, 35), panel);
            control(&mut app, KeyCode::Char('g'));
            assert_eq!(screen(&mut app, 100, 35), help);
            key(&mut app, KeyCode::Esc);
            assert_eq!(screen(&mut app, 100, 35), panel);
            assert!(
                matches!(&app.dialog, Some(Dialog::Analysis(dialog)) if dialog.selected == selected)
            );
            key(&mut app, KeyCode::Esc);
            assert_eq!(screen(&mut app, 100, 35), summary);
            assert_eq!(app.editor.cursor(), cursor);
            assert_eq!(bytes(&mut app), original);
            assert!(!app.editor.document().is_dirty());
        }
    }
}

#[test]
fn ne_iterated_segment_keeps_hiew_hex_jumps_separate_from_logical_navigation() {
    for (width, height) in [(80, 25), (100, 35)] {
        for os2 in [false, true] {
            let original = ne::with_iterated(os2);
            let mut ui = ui(&original);
            ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
            screen(&mut ui, width, height);
            key(&mut ui, KeyCode::F(8));
            key(&mut ui, KeyCode::F(6));
            key(&mut ui, KeyCode::End);
            let selected = screen(&mut ui, width, height);
            assert!(selected.contains("4/0004 CODE 00000320-0000032B 0032 000B 0020"));
            key(&mut ui, KeyCode::Char('d'));
            for _ in 0..4 {
                if ui.logical_section_decoding().is_none() {
                    break;
                }
                ui.advance_logical_section();
            }
            let view = screen(&mut ui, width, height);
            assert!(view.contains("NE logical segment (read-only)"), "{view}");
            assert!(view.contains("FO 320+B"), "{view}");
            assert!(
                view.contains("L +00000000  90 C3 90 C3 90 C3 90 C3 F4 F4"),
                "{view}"
            );
            key(&mut ui, KeyCode::Esc);
            assert_eq!(screen(&mut ui, width, height), selected);
            key(&mut ui, KeyCode::Enter);
            assert_eq!(ui.editor.cursor(), FileOffset::new(ne::ITERATED as u64));
            assert!(screen(&mut ui, width, height).contains(".00040000"));
            key(&mut ui, KeyCode::F(8));
            key(&mut ui, KeyCode::F(5));
            assert!(ui.dialog.is_none());
            assert_eq!(ui.editor.cursor(), FileOffset::new(ne::ITERATED as u64 + 6));
            assert!(screen(&mut ui, width, height).contains(".00040006"));
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor(), FileOffset::new(ne::ITERATED as u64));
            assert_eq!(bytes(&mut ui), original);
            assert!(!ui.editor.document().is_dirty());
        }
    }
}

#[test]
fn ne_flags_and_module_panels_return_to_the_summary() {
    let mut original = ne::with_loader();
    ne::put16(&mut original, ne::HEADER + 0x0c, 0xeb9d);
    original[ne::HEADER + 0x37] = 0x0f;
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(2));
    for (width, height) in [(80, 25), (100, 35)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let cells = terminal.backend().buffer();
        let x = width / 2 - 29;
        let y = (height - 21) / 2 + 1;
        assert_eq!(cells[(x, y)].symbol(), "╔");
        assert_eq!(cells[(x, y)].bg, Color::Gray);
        assert_eq!(cells[(x + 56, y + 18)].symbol(), "╝");
    }
    let flags = screen(&mut ui, 80, 25);
    for text in [
        "Program flags: 9D",
        "Applications flags: EB",
        "Uses P.M. API",
        "DLL or driver",
        "Gangload area         : Yes",
    ] {
        assert!(flags.contains(text), "{text}\n{flags}");
    }
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("Count of file segments"));
    key(&mut ui, KeyCode::F(7));
    for (width, height) in [(80, 25), (100, 35)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let cells = terminal.backend().buffer();
        let x = width / 2 - 10;
        assert_eq!(cells[(x, 3)].symbol(), "╔");
        assert_eq!(cells[(x, 3)].bg, Color::Cyan);
        assert_eq!(cells[(x + 19, height - 4)].symbol(), "╝");
        assert_eq!(cells[(x + 2, 4)].symbol(), "G");
        assert_eq!(cells[(x + 2, 4)].bg, Color::Black);
        assert_eq!(cells[(x + 2, 5)].symbol(), "I");
    }
    key(&mut ui, KeyCode::Down);
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    assert_eq!(terminal.backend().buffer()[(32, 5)].bg, Color::Black);
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert!(screen(&mut ui, 80, 25).contains("Count of file segments"));
    key(&mut ui, KeyCode::Char('t'));
    assert!(screen(&mut ui, 80, 25).contains("Num Status | Record | Name"));
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn ne_header_keeps_entry_and_raw_module_record_when_one_name_is_damaged() {
    let original = ne::with_damaged_module_reference();
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(7));
    assert!(screen(&mut ui, 80, 25).contains("║ KERNEL"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    key(&mut ui, KeyCode::F(5));
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor().get(), ne::ENTRY as u64);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    let image = ui.editor.executable().unwrap();
    let damaged = image
        .records
        .iter()
        .position(|row| row.name == "ModuleRef #1")
        .unwrap();
    assert!(image.records[damaged].target.is_none());
    for _ in 0..damaged {
        key(&mut ui, KeyCode::Down);
    }
    let history = ui.editor.navigation_order();
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_some());
    assert_eq!(ui.editor.cursor().get(), ne::ENTRY as u64);
    assert_eq!(ui.editor.navigation_order(), history);
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), 0x134);
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document_mut().undo().unwrap());
}

#[test]
fn compact_ne_summary_marks_missing_fields_and_navigates_recorded_tables() {
    for (width, height) in [(80, 25), (100, 35)] {
        for (major, table) in [
            (1, 0x30),
            (2, 0x32),
            (3, 0x30),
            (3, 0x32),
            (3, 0x34),
            (4, 0x34),
            (4, 0x36),
            (4, 0x40),
        ] {
            let original = ne::with_early_linker(major, table);
            let mut ui = ui(&original);
            ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
            key(&mut ui, KeyCode::F(8));
            let summary = screen(&mut ui, width, height);
            let compact = table < 0x40;
            let target_os = if compact {
                "Not recorded"
            } else {
                "(0000)        (0)"
            };
            assert!(summary.contains(target_os), "{summary}");
            assert_eq!(summary.contains("9 def."), table < 0x34);
            assert!(summary.contains("Segment alignment shift"), "{summary}");
            assert!(summary.contains(&format!("{major}.00")), "{summary}");
            assert!(summary.contains("21 03"), "{summary}");
            assert!(summary.contains(&format!("{table:04X}/{:08X}", ne::HEADER + table)));
            key(&mut ui, KeyCode::F(2));
            let flags = screen(&mut ui, width, height);
            let other_flags = if compact {
                "Other flags: --"
            } else {
                "Other flags: 00"
            };
            assert!(flags.contains(other_flags), "{flags}");
            assert!(flags.contains("Program flags: 21"), "{flags}");
            assert!(flags.contains("Applications flags: 03"), "{flags}");
            assert!(flags.contains("Instructions       (2): 80286"), "{flags}");
            assert!(
                flags.contains("Application type   (3): Uses P.M. API"),
                "{flags}"
            );
            assert_eq!(flags.contains("Gangload area"), !compact);
            key(&mut ui, KeyCode::Esc);
            assert_eq!(screen(&mut ui, width, height), summary);
            key(&mut ui, KeyCode::F(7));
            assert!(screen(&mut ui, width, height).contains("KERNEL"));
            key(&mut ui, KeyCode::Esc);
            key(&mut ui, KeyCode::F(5));
            assert_eq!(ui.editor.cursor(), FileOffset::new(ne::ENTRY as u64));
            assert!(screen(&mut ui, width, height).contains("NE.00010004"));
            key(&mut ui, KeyCode::F(8));
            key(&mut ui, KeyCode::F(6));
            key(&mut ui, KeyCode::Enter);
            assert_eq!(ui.editor.cursor(), FileOffset::new(ne::CODE as u64));
            let history = ui.editor.navigation_order();
            key(&mut ui, KeyCode::F(8));
            key(&mut ui, KeyCode::F(6));
            key(&mut ui, KeyCode::Home);
            key(&mut ui, KeyCode::Down);
            key(&mut ui, KeyCode::Down);
            key(&mut ui, KeyCode::Enter);
            assert_eq!(ui.editor.cursor(), FileOffset::new(ne::CODE as u64));
            assert_eq!(ui.editor.navigation_order(), history);
            assert!(screen(&mut ui, width, height).contains("no file-backed target"));
            assert_eq!(bytes(&mut ui), original);
            assert!(!ui.editor.document().is_dirty());
        }
    }
}

#[test]
fn ne_old_header_has_its_own_checked_dos_entry_and_return_keys() {
    let original = ne::ne();
    let mut app = ui(&original);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(7));
    assert!(!screen(&mut app, 80, 25).contains("╔ Module reference"));
    key(&mut app, KeyCode::F(8));
    let output = screen(&mut app, 80, 25);
    for text in [
        "at 00000000",
        "NewExe offset                   00000080",
        "Entry point                     00000040",
        "8NewHdr",
    ] {
        assert!(output.contains(text), "{text}\n{output}");
    }
    key(&mut app, KeyCode::F(8));
    assert!(screen(&mut app, 80, 25).contains("Count of file segments"));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    for (slot, expected) in [(2, 0x80), (4, 0x40), (5, 0x40), (6, 0x80), (10, 0)] {
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(slot));
        assert_eq!(app.editor.cursor().get(), expected);
        assert!(app.dialog.is_none());
    }
    assert_eq!(
        app.editor.executable().unwrap().format,
        hiewbie_core::formats::BinaryFormat::Ne
    );
    assert_eq!(bytes(&mut app), original);

    // HIEW 8.63 adds CS:IP to the load module without checking that the
    // module holds the entry, and the panel follows any entry within the file.
    let mut far = original.clone();
    ne::put16(&mut far, 20, 0x100);
    let mut app = ui(&far);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(8));
    assert!(screen(&mut app, 80, 25).contains("Entry point                     00000140"));
    key(&mut app, KeyCode::F(5));
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor().get(), 0x140);
    // An entry past the end of the file leaves F5 unavailable.
    ne::put16(&mut far, 22, 0xf000);
    let mut app = ui(&far);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(5));
    assert!(app.dialog.is_some());
    assert_eq!(app.editor.cursor().get(), 0);
    assert_eq!(bytes(&mut app), far);
}

#[test]
fn ne_exports_sort_filter_and_follow_the_same_checked_record() {
    let original = ne::with_named_exports();
    let mut app = ui(&original);
    assert_eq!(app.editor.mode(), ViewMode::Hex);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(9));
    for (width, height) in [(80, 25), (100, 35)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        let cells = terminal.backend().buffer();
        assert_eq!(cells[(6, 3)].symbol(), "╔");
        assert_eq!(cells[(width - 7, height - 4)].symbol(), "╝");
        assert_eq!(cells[(8, 4)].bg, Color::Black);
        assert_eq!(cells[(12, 4)].symbol(), "1");
        assert_eq!(cells[(12, 5)].fg, Color::Blue);
        assert_eq!(cells[(width - 8, 4)].fg, Color::Black);
        assert_eq!(cells[(width - 8, 5)].fg, Color::Blue);
    }
    key(&mut app, KeyCode::Down);
    for (slot, expected, selected_row) in [
        (
            3,
            [
                "2r .00000204 G",
                "4n .00000210 Aardvrk",
                "1r .00000302 Zebra",
            ],
            4,
        ),
        (
            4,
            [
                "4n .00000210 Aardvrk",
                "2r .00000204 G",
                "1r .00000302 Zebra",
            ],
            5,
        ),
        (
            2,
            [
                "1r .00000302 Zebra",
                "2r .00000204 G",
                "4n .00000210 Aardvrk",
            ],
            5,
        ),
    ] {
        key(&mut app, KeyCode::F(slot));
        let output = screen(&mut app, 80, 25);
        for (row, value) in expected.into_iter().enumerate() {
            assert!(
                output.lines().nth(row + 4).unwrap().contains(value),
                "{output}"
            );
        }
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        assert_eq!(
            terminal.backend().buffer()[(8, selected_row)].bg,
            Color::Black
        );
    }
    key(&mut app, KeyCode::F(9));
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    terminal.backend_mut().assert_cursor_position((21, 12));
    type_text(&mut app, "z*");
    key(&mut app, KeyCode::Enter);
    let output = screen(&mut app, 80, 25);
    assert!(output.contains("1r .00000302 Zebra"));
    assert!(!output.contains("Aardvrk"));
    key(&mut app, KeyCode::F(9));
    app.paste("G");
    key(&mut app, KeyCode::Esc);
    assert!(screen(&mut app, 80, 25).contains("1r .00000302 Zebra"));
    key(&mut app, KeyCode::F(9));
    type_text(&mut app, "*");
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.cursor().get(), ne::ENTRY as u64);
    assert_eq!(app.editor.mode(), ViewMode::Code);
    assert!(app.dialog.is_none());
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(9));
    assert!(screen(&mut app, 80, 25).contains("2r .00010004 G"));
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.cursor().get(), ne::ENTRY as u64);
    assert_eq!(bytes(&mut app), original);
}

#[test]
fn ne_export_targets_reject_stale_and_unbacked_records_before_switching_mode() {
    let mut original = ne::with_named_exports();
    original[0x101] = 3; // Ordinal 1 points to the allocation-only segment.
    let mut app = ui(&original);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(9));
    key(&mut app, KeyCode::Enter);
    assert!(app.message.contains("no file-backed target"));
    assert_eq!(app.editor.cursor().get(), 0);
    assert_eq!(app.editor.mode(), ViewMode::Hex);
    key(&mut app, KeyCode::Down);
    app.editor
        .document_mut()
        .overwrite(FileOffset::new(0x204), &[0xc3])
        .unwrap();
    key(&mut app, KeyCode::Enter);
    assert!(app.message.contains("stale"));
    assert_eq!(app.editor.cursor().get(), 0);
    assert_eq!(app.editor.mode(), ViewMode::Hex);
}

#[test]
fn pe_f11_uses_only_the_first_stored_tls_callback() {
    for (first, expected) in [(0x401030, Some(0x230)), (0x499000, None), (0, None)] {
        let mut original = pe_directories::runtime_sample(0x8664);
        pe_directories::dword(&mut original, 0x560, first);
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::F(8));
        let header = screen(&mut ui, 110, 30);
        assert!(header.lines().last().unwrap().contains("Tls"), "{header}");
        key(&mut ui, KeyCode::F(11));
        assert_eq!(ui.editor.cursor().get(), expected.unwrap_or(0));
        assert_eq!(ui.dialog.is_none(), expected.is_some());
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

fn open_pe_resource_strings(ui: &mut Ui<MemorySource>) {
    key(ui, KeyCode::F(8));
    ui.key(KeyEvent::new(KeyCode::F(6), KeyModifiers::ALT));
}

#[test]
fn pe_resource_strings_match_list_geometry_and_keep_enter_and_escape_contextual() {
    let image = pe::string_table_sample(0x14c);
    let mut ui = ui(&image);
    open_pe_resource_strings(&mut ui);

    for (width, height) in [(80, 25), (100, 35)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let cells = terminal.backend().buffer();
        assert_eq!(cells[(6, 3)].symbol(), "╔");
        assert_eq!(cells[(width - 7, height - 4)].symbol(), "╝");
        assert_eq!(cells[(width - 7, 2)].symbol(), "[");
        assert_eq!(cells[(19, 4)].symbol(), "A");
        assert_eq!(cells[(19, 4)].fg, Color::White);
        assert_eq!(cells[(19, 4)].bg, Color::Black);
        assert_eq!(cells[(19, 5)].symbol(), "C");
        assert_eq!(cells[(19, 5)].fg, Color::Blue);
        assert_eq!(cells[(19, 5)].bg, Color::Cyan);
        let row_text = |y| {
            (0..width)
                .map(|x| cells[(x, y)].symbol())
                .collect::<String>()
        };
        assert!(!row_text(10).contains("0409"));
        assert!(row_text(7).contains("0411 ???"));
        assert!(row_text(9).contains("rocket ??"));
        assert!(!row_text(height - 1).contains("9Filter"));
    }

    key(&mut ui, KeyCode::Down);
    assert!(
        screen(&mut ui, 80, 25)
            .lines()
            .last()
            .unwrap()
            .contains("9Filter")
    );
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert!(screen(&mut ui, 80, 25).contains("ID Lang"));
    key(&mut ui, KeyCode::Esc);
    assert!(screen(&mut ui, 80, 25).contains("Count of sections"));
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    open_pe_resource_strings(&mut ui);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Char('j'));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x50e));
    assert!(ui.dialog.is_none());
    assert_eq!(bytes(&mut ui), image);
}

#[test]
fn pe_resource_filter_matches_observed_utf16_masks_and_leaves_the_document_unchanged() {
    let image = pe::string_table_sample(0x14c);
    let values = ["Alpha", "Café", "Beta", "???", "Gamma", "rocket ??"];
    for (mask, expected) in [
        ("", &[0, 1, 2, 3, 4, 5][..]),
        ("B", &[][..]),
        ("b*", &[2]),
        ("?eta", &[2]),
        ("*et*", &[2, 5]),
        ("rocket ?", &[]),
        ("rocket ??", &[5]),
        ("{AB}*", &[0, 2]),
        ("{A-C}*", &[0, 1, 2]),
        ("{!B}*", &[0, 1, 3, 4, 5]),
        ("!B*", &[0, 1, 3, 4, 5]),
        ("{B", &[]),
    ] {
        let mut ui = ui(&image);
        open_pe_resource_strings(&mut ui);
        key(&mut ui, KeyCode::F(9));
        type_text(&mut ui, mask);
        key(&mut ui, KeyCode::Enter);
        let frame = screen(&mut ui, 100, 35);
        let actual: Vec<_> = frame
            .lines()
            .skip(4)
            .take(6)
            .filter_map(|line| {
                values
                    .iter()
                    .position(|value| line.chars().skip(19).collect::<String>().starts_with(value))
            })
            .collect();
        assert_eq!(actual, expected, "{mask}\n{frame}");
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        assert_eq!(bytes(&mut ui), image);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn pe_resource_filter_keeps_selection_colors_and_restores_input_after_help() {
    let image = pe::string_table_sample(0x14c);
    let mut ui = ui(&image);
    open_pe_resource_strings(&mut ui);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::F(9));
    assert!(ui.has_input_caret());
    let generation = ui.editor.document().generation();
    for (width, height) in [(80, 25), (100, 35)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| ui.render(frame)).unwrap();
        let cells = terminal.backend().buffer();
        let x = width / 2 - 22;
        let y = height / 2 - 1;
        assert_eq!(cells[(x, y)].symbol(), "╔");
        assert_eq!(cells[(x + 43, y + 2)].symbol(), "╝");
        assert_eq!(cells[(x + 2, y + 1)].symbol(), "░");
        assert_eq!(cells[(x + 2, y + 1)].fg, Color::White);
        assert_eq!(cells[(x + 2, y + 1)].bg, Color::Cyan);
        assert_eq!(cells[(19, 5)].fg, Color::White);
        assert_eq!(cells[(19, 5)].bg, Color::Black);
        assert_eq!(cells[(2, height - 1)].symbol(), "H");
        assert_eq!(
            terminal.get_cursor_position().unwrap(),
            (x + 2, y + 1).into()
        );
    }
    #[cfg(windows)]
    {
        ui.update_held_modifiers(KeyModifiers::SHIFT, true);
        key(&mut ui, KeyCode::Char('*'));
        assert!(
            !screen(&mut ui, 80, 25)
                .lines()
                .last()
                .unwrap()
                .contains("1Help")
        );
        ui.update_held_modifiers(KeyModifiers::empty(), false);
        assert!(
            screen(&mut ui, 80, 25)
                .lines()
                .last()
                .unwrap()
                .contains("1Help")
        );
        key(&mut ui, KeyCode::PageUp);
    }
    ui.paste("b*");
    let before_help = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(1));
    assert!(!ui.has_input_caret());
    assert!(screen(&mut ui, 80, 25).contains("[Resource filter]"));
    ui.paste("bad");
    key(&mut ui, KeyCode::Esc);
    assert!(ui.has_input_caret());
    assert_eq!(screen(&mut ui, 80, 25), before_help);
    key(&mut ui, KeyCode::Enter);
    assert!(!ui.has_input_caret());
    assert!(screen(&mut ui, 80, 25).contains("0411 Beta"));
    key(&mut ui, KeyCode::F(9));
    key(&mut ui, KeyCode::PageUp);
    assert!(!screen(&mut ui, 80, 25).contains("b*░"));
    assert!(ui.has_input_caret());
    let before_history = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::PageDown);
    assert!(!ui.has_input_caret());
    let history = screen(&mut ui, 80, 25);
    assert!(!history.lines().last().unwrap().contains("1Help"));
    ui.paste("rejected\n");
    key(&mut ui, KeyCode::F(1));
    assert_eq!(screen(&mut ui, 80, 25), history);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), before_history);
    key(&mut ui, KeyCode::PageDown);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.has_input_caret());
    assert!(screen(&mut ui, 80, 25).contains("b*░"));
    key(&mut ui, KeyCode::PageUp);
    key(&mut ui, KeyCode::Esc);
    assert!(!ui.has_input_caret());
    let list = screen(&mut ui, 80, 25);
    assert!(list.lines().nth(21).unwrap().contains("═b*═"));
    assert!(list.contains("0411 Beta"));
    assert!(!list.contains("0409 Alpha"));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(ui.editor.document().generation(), generation);
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(bytes(&mut ui), image);
}

#[test]
fn pe_resource_string_list_help_uses_the_physical_filter_binding() {
    use super::dialog_inventory::{help_binding_index, select_help_binding};

    let image = pe::string_table_sample(0x14c);
    for help_key in [
        KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE),
        KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL),
    ] {
        let mut direct = ui(&image);
        let mut fallback = ui(&image);
        for app in [&mut direct, &mut fallback] {
            open_pe_resource_strings(app);
            let initial = screen(app, 80, 25);
            let footer = initial.lines().last().unwrap();
            assert!(footer.contains("1Help"));
            assert!(!footer.contains("9Filter"));
            key(app, KeyCode::F(9));
            type_text(app, "{AB}*");
            key(app, KeyCode::Enter);
            key(app, KeyCode::Down);
        }
        let list = screen(&mut fallback, 80, 25);
        assert!(list.lines().last().unwrap().contains("9Filter"));
        fallback.key(help_key);
        assert!(screen(&mut fallback, 80, 25).contains("[PE resource strings]"));
        key(&mut fallback, KeyCode::Esc);
        assert_eq!(screen(&mut fallback, 80, 25), list);
        fallback.key(help_key);
        let index = help_binding_index(
            fallback.active_help().unwrap(),
            KeyEvent::new(KeyCode::F(9), KeyModifiers::NONE),
        );
        select_help_binding(index, |code| {
            key(&mut fallback, code);
        });
        key(&mut direct, KeyCode::F(9));
        assert!(fallback.has_input_caret());
        assert_eq!(screen(&mut fallback, 80, 25), screen(&mut direct, 80, 25));
        fallback.paste("\n");
        let Some(Dialog::Analysis(dialog)) = &fallback.dialog else {
            panic!("the filter remains in the resource list");
        };
        let input = dialog.resource_filter_input.as_ref().unwrap();
        assert_eq!(input.text(), "{AB}*");
        assert_eq!(input.active_caret(), Some(5));
        key(&mut fallback, KeyCode::Esc);
        assert_eq!(screen(&mut fallback, 80, 25), list);
        assert_eq!(bytes(&mut fallback), image);
        assert!(!fallback.editor.document().is_dirty());
    }
}

#[test]
fn pe_resource_filter_and_stale_or_invalid_rows_preserve_editor_state() {
    let mut image = pe::string_table_sample(0x14c);
    pe::word(&mut image, 0x502, 0xd800);
    let mut ui = ui(&image);
    open_pe_resource_strings(&mut ui);
    key(&mut ui, KeyCode::Char('j'));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert!(ui.message.contains("no file-backed target"));

    key(&mut ui, KeyCode::F(9));
    type_text(&mut ui, "Beta");
    key(&mut ui, KeyCode::Enter);
    let frame = screen(&mut ui, 100, 35);
    assert!(frame.contains("0 0411 Beta"));
    assert!(!frame.contains("Café"));

    let edit = FileOffset::new(0x500);
    ui.editor.document_mut().overwrite(edit, &[0]).unwrap();
    let generation = ui.editor.document().generation();
    key(&mut ui, KeyCode::Char('j'));
    assert!(ui.message.contains("stale"));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(ui.editor.document().generation(), generation);
    assert!(ui.dialog.is_some());

    key(&mut ui, KeyCode::Esc);
    ui.key(KeyEvent::new(KeyCode::F(6), KeyModifiers::ALT));
    key(&mut ui, KeyCode::F(9));
    type_text(&mut ui, "Beta");
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x540));
}

#[test]
fn linear_structure_browser_follows_separate_map_and_page_bytes() {
    for lx in [false, true] {
        let original = linear::with_tables(lx);
        let mut ui = ui(&original);
        let format = if lx { "LX" } else { "LE" };
        key(&mut ui, KeyCode::F(8));
        assert!(screen(&mut ui, 100, 28).contains("Object table count"));
        key(&mut ui, KeyCode::Char('t'));
        let frame = screen(&mut ui, 100, 28);
        assert!(frame.contains(&format!("{format}.Page[1]")));
        let info = record_info(&mut ui, 100, 28);
        assert!(info.contains("Target   FO 1400+60"), "{info}");
        key(&mut ui, KeyCode::Char('r'));
        assert_eq!(ui.editor.cursor(), FileOffset::new(linear::PAGES as u64));

        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('t'));
        key(&mut ui, KeyCode::Enter);
        assert_eq!(
            ui.editor.cursor(),
            FileOffset::new(linear::SECOND_PAGE as u64)
        );
        assert_eq!(bytes(&mut ui), original);

        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(7));
        let imports = screen(&mut ui, 100, 28);
        assert!(imports.contains("Import module"));
        assert!(imports.contains("DOS1"));
        assert!(!imports.contains(&format!("{format}.Entry[1]")));
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::F(9));
        let exports = screen(&mut ui, 100, 28);
        assert!(exports.contains("1r .00001410 Run"));
        assert!(exports.contains("3  .00220001"));
        assert!(!exports.contains(&format!("{format}.ImportModule[1]")));
    }
}

#[test]
fn damaged_linear_page_opens_the_raw_record_without_a_target_jump() {
    for lx in [false, true] {
        let original = linear::with_bad_first_page(lx, false);
        let mut ui = ui(&original);
        let format = if lx { "LX" } else { "LE" };
        key(&mut ui, KeyCode::F(8));
        assert!(screen(&mut ui, 100, 35).contains("Object table count"));
        key(&mut ui, KeyCode::Char('t'));
        let panel = screen(&mut ui, 100, 35);
        assert!(panel.contains(&format!("{format}.Page[1]")));
        assert!(panel.contains("unsupported"));
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        assert!(screen(&mut ui, 100, 35).contains(&format!("{format}.Page[1]")));
        key(&mut ui, KeyCode::Char('r'));
        assert_eq!(ui.editor.cursor(), FileOffset::new(linear::PAGES as u64));
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn linear_exports_sort_filter_and_follow_only_checked_entries() {
    for lx in [false, true] {
        let original = linear::with_tables(lx);
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::F(8));
        let summary = screen(&mut ui, 80, 25);
        key(&mut ui, KeyCode::F(9));
        let first = screen(&mut ui, 80, 25);
        assert!(first.lines().nth(4).unwrap().contains("1r .00001410 Run"));
        assert!(first.lines().nth(5).unwrap().contains("3  .00220001"));
        assert!(first.contains("9Filter"));
        assert!(!first.contains("Extra"));

        key(&mut ui, KeyCode::F(4));
        for (width, height) in [(80, 25), (100, 35)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let cells = terminal.backend().buffer();
            assert_eq!(cells[(6, 3)].symbol(), "╔");
            assert_eq!(cells[(width - 7, height - 4)].symbol(), "╝");
            assert_eq!(cells[(8, 5)].bg, Color::Black);
            assert_eq!(cells[(12, 4)].symbol(), "3");
        }
        key(&mut ui, KeyCode::F(3));
        assert!(
            screen(&mut ui, 80, 25)
                .lines()
                .nth(4)
                .unwrap()
                .contains("Run")
        );

        key(&mut ui, KeyCode::F(9));
        assert!(screen(&mut ui, 80, 25).contains("Enter filter"));
        type_text(&mut ui, "r*");
        key(&mut ui, KeyCode::Enter);
        let filtered = screen(&mut ui, 80, 25);
        assert!(filtered.contains("Run"));
        assert!(!filtered.contains(".00220001"));
        key(&mut ui, KeyCode::F(9));
        ui.paste("other");
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 80, 25), filtered);

        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 80, 25), summary);
        key(&mut ui, KeyCode::F(9));
        key(&mut ui, KeyCode::Down);
        key(&mut ui, KeyCode::Enter);
        assert!(ui.message.contains("no file-backed target"));
        assert!(ui.dialog.is_some());
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        key(&mut ui, KeyCode::Char('r'));
        assert!(ui.dialog.is_none());
        assert_eq!(
            ui.editor.cursor(),
            FileOffset::new((linear::ENTRY_TABLE + 15) as u64)
        );

        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(9));
        key(&mut ui, KeyCode::Enter);
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.mode(), ViewMode::Code);
        assert_eq!(ui.editor.cursor(), FileOffset::new(linear::ENTRY as u64));
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(9));
        assert!(screen(&mut ui, 80, 25).contains("1r .00001410 Run"));
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn linear_export_filter_clear_keeps_the_selected_nonresident_entry() {
    for (width, height) in [(80, 25), (100, 35)] {
        for lx in [false, true] {
            let original = linear::with_export_variants(lx);
            let mut ui = ui(&original);
            key(&mut ui, KeyCode::F(8));
            key(&mut ui, KeyCode::F(9));
            key(&mut ui, KeyCode::F(3));
            let offset_order = screen(&mut ui, width, height);
            let mut rows = offset_order.lines().skip(4);
            assert!(rows.next().unwrap().contains("4n .00000410 Able"));
            assert!(rows.next().unwrap().contains("1r .00001410 Run"));
            assert!(rows.next().unwrap().contains("2  .00001420"));
            assert!(rows.next().unwrap().contains("3   --------"));
            assert!(rows.next().unwrap().contains("5  .00220001"));
            assert!(!offset_order.contains("Extra"));

            key(&mut ui, KeyCode::F(9));
            type_text(&mut ui, "a*");
            key(&mut ui, KeyCode::Enter);
            let filtered = screen(&mut ui, width, height);
            assert!(filtered.contains("4n .00000410 Able"));
            assert!(!filtered.contains("1r .00001410 Run"));
            key(&mut ui, KeyCode::F(9));
            type_text(&mut ui, "r*");
            key(&mut ui, KeyCode::Esc);
            assert_eq!(screen(&mut ui, width, height), filtered);
            key(&mut ui, KeyCode::F(9));
            key(&mut ui, KeyCode::Backspace);
            key(&mut ui, KeyCode::Backspace);
            key(&mut ui, KeyCode::Enter);
            assert!(screen(&mut ui, width, height).contains("1r .00001410 Run"));
            key(&mut ui, KeyCode::Enter);
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            assert_eq!(ui.editor.cursor().get(), (linear::DATA + 0x10) as u64);
            let named = screen(&mut ui, width, height);
            assert!(named.lines().nth(1).unwrap().contains("Able:"), "{named}");
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor(), FileOffset::new(0));
            assert_eq!(ui.editor.mode(), ViewMode::Hex);

            key(&mut ui, KeyCode::F(8));
            key(&mut ui, KeyCode::F(9));
            key(&mut ui, KeyCode::Down);
            key(&mut ui, KeyCode::Enter);
            assert_eq!(ui.editor.mode(), ViewMode::Code);
            assert_eq!(
                ui.editor.cursor().get(),
                (linear::SECOND_PAGE + 0x20) as u64
            );
            let unnamed = screen(&mut ui, width, height);
            assert!(
                unnamed.lines().nth(1).unwrap().contains(".00010020: CC"),
                "{unnamed}"
            );
            assert_eq!(bytes(&mut ui), original);
            assert!(!ui.editor.document().is_dirty());
        }
    }
}

#[test]
fn linear_export_refusal_keeps_history_and_leaves_the_raw_record_accessible() {
    for (lx, family) in [(false, "LE"), (true, "LX")] {
        let original = linear::with_export_variants(lx);
        for (ordinal, record_offset) in [(3, 14), (5, 28), (6, 35)] {
            let mut ui = ui(&original);
            let cursor = FileOffset::new(0x40);
            ui.editor.dispatch(Command::Goto(cursor)).unwrap();
            key(&mut ui, KeyCode::F(8));
            if ordinal < 6 {
                key(&mut ui, KeyCode::F(9));
                for _ in 1..ordinal {
                    key(&mut ui, KeyCode::Down);
                }
            } else {
                // The by-name forwarder remains in the full structures list.
                key(&mut ui, KeyCode::Char('t'));
                let image = ui.editor.executable().unwrap();
                let index = image
                    .records
                    .iter()
                    .position(|row| row.name == format!("{family}.Entry[{ordinal}]"))
                    .unwrap();
                assert!(image.records[index].detail.contains("name offset 1"));
                for _ in 0..index {
                    key(&mut ui, KeyCode::Down);
                }
            }
            let history = ui.editor.navigation_order();
            key(&mut ui, KeyCode::Enter);
            assert!(
                ui.message.contains("no file-backed target"),
                "{}",
                ui.message
            );
            assert!(ui.dialog.is_some());
            assert_eq!(ui.editor.cursor(), cursor);
            assert_eq!(ui.editor.mode(), ViewMode::Hex);
            assert_eq!(ui.editor.navigation_order(), history);
            key(&mut ui, KeyCode::Char('r'));
            assert!(ui.dialog.is_none());
            assert_eq!(
                ui.editor.cursor().get(),
                (linear::ENTRY_TABLE + record_offset) as u64
            );
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor(), cursor);
            assert_eq!(bytes(&mut ui), original);
            assert!(!ui.editor.document().is_dirty());
        }
    }
}

#[test]
fn malformed_linear_resident_names_leave_other_exports_navigable_after_reopen() {
    for lx in [false, true] {
        let original = linear::with_export_variants(lx);
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(9));
        assert!(screen(&mut ui, 80, 25).contains("1r .00001410 Run"));
        ui.editor
            .document_mut()
            .overwrite(FileOffset::new(linear::RESIDENT as u64), &[0xff])
            .unwrap();
        let history = ui.editor.navigation_order();
        key(&mut ui, KeyCode::Enter);
        assert!(ui.message.contains("stale"));
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        assert_eq!(ui.editor.navigation_order(), history);
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::F(9));
        let exports = screen(&mut ui, 80, 25);
        assert!(exports.contains("1n .00001410 Extra"));
        assert!(exports.contains("4n .00000410 Able"));
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor().get(), linear::ENTRY as u64);
        assert!(
            screen(&mut ui, 80, 25)
                .lines()
                .nth(1)
                .unwrap()
                .contains("Extra:")
        );
        assert!(ui.editor.document_mut().undo().unwrap());
        let restored = screen(&mut ui, 80, 25);
        assert!(restored.lines().nth(1).unwrap().contains("Run:"));
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());

        let mut without_entries = original;
        without_entries[linear::ENTRY_TABLE] = 0;
        let mut empty = super::ui(&without_entries);
        key(&mut empty, KeyCode::F(8));
        let summary = screen(&mut empty, 80, 25);
        key(&mut empty, KeyCode::F(9));
        assert_eq!(screen(&mut empty, 80, 25), summary);
    }
}

#[test]
fn linear_export_name_labels_its_checked_decode_row() {
    for lx in [false, true] {
        let original = linear::with_tables(lx);
        let mut ui = ui(&original);
        let format = if lx { "LX" } else { "LE" };
        let origin = screen(&mut ui, 80, 25);
        assert!(
            origin
                .lines()
                .next()
                .unwrap()
                .contains(&format!("{format} 00000000")),
            "{origin}"
        );
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(9));
        key(&mut ui, KeyCode::Enter);
        assert_eq!(ui.editor.cursor(), FileOffset::new(linear::ENTRY as u64));
        for (width, height) in [(80, 25), (100, 30)] {
            let output = screen(&mut ui, width, height);
            let mut rows = output.lines();
            assert!(
                rows.next().unwrap().contains(&format!("{format}.00010010")),
                "{output}"
            );
            let entry = rows.next().unwrap();
            assert!(entry.contains("Run:"), "{entry}");
            assert_eq!(entry.chars().skip(12).take(2).collect::<String>(), "C3");
            assert!(rows.all(|row| !row.contains("Run:")));
        }

        ui.editor.dispatch(Command::ToggleFileOffsets).unwrap();
        let raw = screen(&mut ui, 80, 25);
        assert!(raw.lines().nth(1).unwrap().contains("00001410:"), "{raw}");
        assert!(
            raw.lines()
                .next()
                .unwrap()
                .contains(&format!("{format} 00001410")),
            "{raw}"
        );
        assert!(!raw.contains("Run:"));
        ui.editor.dispatch(Command::ToggleFileOffsets).unwrap();

        let name = FileOffset::new((linear::RESIDENT + 7) as u64);
        ui.editor.document_mut().overwrite(name, b"S").unwrap();
        let renamed = screen(&mut ui, 80, 25);
        assert!(
            renamed.lines().nth(1).unwrap().contains("Sun:"),
            "{renamed}"
        );
        assert!(!renamed.contains("Run:"));
        assert!(ui.editor.document_mut().undo().unwrap());
        let restored = screen(&mut ui, 80, 25);
        assert!(
            restored.lines().nth(1).unwrap().contains("Run:"),
            "{restored}"
        );
        assert_eq!(bytes(&mut ui), original);
    }
}

#[test]
fn linear_exports_open_packed_entries_read_only_and_restore_selection() {
    let original = linear::lx_packed(true);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(9));
    let exports = screen(&mut ui, 80, 25);
    for enter_or_decode in [KeyCode::Enter, KeyCode::Char('d')] {
        key(&mut ui, enter_or_decode);
        for _ in 0..4 {
            if ui.logical_section_decoding().is_none() {
                break;
            }
            ui.advance_logical_section();
        }
        let view = screen(&mut ui, 80, 25);
        assert!(view.contains("LX logical page (read-only)"));
        assert!(view.contains("L +00000010  C3 90 90 90"));
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 80, 25), exports);
    }
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn linear_fixup_browser_follows_record_source_and_target_independently() {
    let original = linear::with_fixups(true);
    let mut ui = ui(&original);
    for (name, action, target) in [
        (
            "LX.FixupPage[1].Record[0]",
            KeyCode::Char('r'),
            linear::FIXUP_RECORDS,
        ),
        (
            "LX.FixupPage[1].Record[0].Source[0]",
            KeyCode::Enter,
            linear::SECOND_PAGE + 4,
        ),
        ("LX.FixupPage[1].Record[0]", KeyCode::Enter, linear::ENTRY),
    ] {
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('t'));
        let index = ui
            .editor
            .executable()
            .unwrap()
            .records
            .iter()
            .position(|row| row.name == name)
            .unwrap();
        for _ in 0..index {
            key(&mut ui, KeyCode::Down);
        }
        key(&mut ui, action);
        assert_eq!(ui.editor.cursor(), FileOffset::new(target as u64));
    }
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn linear_logical_page_keeps_packed_provenance_and_esc_returns_to_the_selected_entry() {
    for (original, format, map_size, payload) in [
        (linear::le_iterated(false), "LE", 4, "146C+A"),
        (linear::lx_packed(true), "LX", 8, "1400+A"),
    ] {
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('t'));
        let start = ui
            .editor
            .executable()
            .unwrap()
            .records
            .iter()
            .position(|row| row.name == format!("{format}.Start"))
            .unwrap();
        for _ in 0..start {
            key(&mut ui, KeyCode::Down);
        }
        let selected = screen(&mut ui, 100, 28);
        let info = record_info(&mut ui, 100, 28);
        assert!(info.contains("Target   L +10+1"), "{info}");
        key(&mut ui, KeyCode::Char('d'));
        for _ in 0..4 {
            if ui.logical_section_decoding().is_none() {
                break;
            }
            ui.advance_logical_section();
        }
        let view = screen(&mut ui, 100, 28);
        assert!(view.contains(&format!("{format} logical page (read-only)")));
        assert!(view.contains(&format!("page map record FO 234+{map_size}")));
        assert!(view.contains(&format!("Stored payload FO {payload}")));
        assert!(view.contains("L +00000010  C3 90 90 90"));
        key(&mut ui, KeyCode::F(1));
        assert!(screen(&mut ui, 100, 28).contains(&format!("[{format} logical page]")));
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 100, 28), selected);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        assert_eq!(bytes(&mut ui), original);
    }
}

#[test]
fn read_only_linear_range_pages_through_stored_packed_and_zero_filled_bytes() {
    for lx in [false, true] {
        let original = linear::cross_page_ranges(lx);
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('t'));
        let index = ui
            .editor
            .executable()
            .unwrap()
            .records
            .iter()
            .position(|row| row.name.ends_with(".Resource[0] type 9 ID 1"))
            .unwrap();
        for _ in 0..index {
            key(&mut ui, KeyCode::Down);
        }
        let selected = screen(&mut ui, 100, 28);
        let info = record_info(&mut ui, 100, 28);
        assert!(info.contains("Target   P1 +FFC+100C"), "{info}");
        key(&mut ui, KeyCode::Char('d'));
        for _ in 0..12 {
            if ui.logical_section_decoding().is_none() {
                break;
            }
            ui.advance_logical_section();
        }
        let first = screen(&mut ui, 100, 28);
        assert!(first.contains("LE/LX logical range (read-only)"), "{first}");
        if lx {
            assert!(first.contains("EXEPACK:1 FO 1400+5") && first.contains("EXEPACK:2 FO 1500+5"));
            assert!(first.contains("R +00000000  A1 A1 A1 A1 A2 A2 A2 A2"));
        } else {
            assert!(first.contains("P1 +FFC+4  map FO 234+4  zero-fill"));
            assert!(first.contains("R +00000000  00 00 00 00 00 00 00 00"));
        }
        key(&mut ui, KeyCode::End);
        let last = screen(&mut ui, 100, 28);
        assert!(last.contains("stored FO 400+8"));
        assert!(last.contains("R +00001000  00 00 00 00 B0 B1 B2 B3 B4 B5 B6 B7"));
        key(&mut ui, KeyCode::F(1));
        assert!(screen(&mut ui, 100, 28).contains("[LE/LX logical range]"));
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 100, 28), selected);
        key(&mut ui, KeyCode::Char('r'));
        assert_eq!(ui.editor.cursor(), FileOffset::new(linear::RESOURCE as u64));
        assert_eq!(bytes(&mut ui), original);
    }
}

#[test]
fn lx_packed_fixup_keys_follow_logical_source_target_and_packed_provenance() {
    let original = linear::lx_with_packed_chain(true, false);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    let index = ui
        .editor
        .executable()
        .unwrap()
        .records
        .iter()
        .position(|row| row.name == "LX.FixupPage[1].Record[4].Link[1]")
        .unwrap();
    for _ in 0..index {
        key(&mut ui, KeyCode::Down);
    }
    let selected = screen(&mut ui, 100, 28);
    for (key_code, modifiers, expected) in [
        (KeyCode::Char('d'), KeyModifiers::NONE, "L +00000010  C3 90"),
        (
            KeyCode::Char('D'),
            KeyModifiers::SHIFT,
            "L +00000020  30 00 80 02",
        ),
    ] {
        ui.key(KeyEvent::new(key_code, modifiers));
        for _ in 0..4 {
            if ui.logical_section_decoding().is_none() {
                break;
            }
            ui.advance_logical_section();
        }
        let output = screen(&mut ui, 100, 28);
        assert!(output.contains("Stored payload FO 1400+2F"), "{output}");
        assert!(output.contains(expected), "{expected}\n{output}");
        key(&mut ui, KeyCode::Esc);
        assert_eq!(screen(&mut ui, 100, 28), selected);
    }
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(
        ui.editor.cursor(),
        FileOffset::new(linear::SECOND_PAGE as u64)
    );
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn linear_header_and_object_cells_match_registered_layout_at_both_widths() {
    for (width, height) in [(80, 25), (100, 35)] {
        for lx in [false, true] {
            let mut original = linear::sample(lx);
            if lx {
                linear::word(&mut original, linear::PAGES + 22, 3);
                linear::word(&mut original, linear::PAGES + 28, 0x1000);
                linear::word(&mut original, linear::PAGES + 30, 0);
            } else {
                original[linear::PAGES + 8..linear::PAGES + 16]
                    .copy_from_slice(&[0, 0, 0, 3, 0, 0, 1, 0]);
            }
            let mut ui = ui(&original);
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let x = (width - 76) / 2;
            // At 80×25 the window stays above the status row.
            let y = if height == 25 { 1 } else { 7 };
            key(&mut ui, KeyCode::F(8));
            let summary = screen(&mut ui, width, height);
            assert!(
                summary.contains(
                    "Object table count             2 │ Page count                      2"
                ),
                "{summary}"
            );
            assert!(summary.contains(if lx {
                "Page offset shift"
            } else {
                "Bytes on last page"
            }));
            assert!(summary.contains("6ObjTbl"));
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let cells = terminal.backend().buffer();
            assert_eq!(cells[(x + 2, y + 1)].symbol(), "╔");
            assert_eq!(cells[(x + 73, y + 20)].symbol(), "╝");
            assert_eq!(cells[(x + 37, y + 18)].symbol(), "┴");
            assert_eq!(cells[(x + 2, y + 1)].bg, Color::Gray);

            key(&mut ui, KeyCode::F(6));
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let cells = terminal.backend().buffer();
            let object_x = x + if lx { 2 } else { 0 };
            assert_eq!(cells[(object_x + 2, y + 5)].symbol(), "╔");
            assert_eq!(cells[(object_x + 2, y + 5)].bg, Color::Cyan);
            assert_eq!(cells[(object_x + 4, y + 6)].fg, Color::White);
            assert_eq!(cells[(object_x + 4, y + 6)].bg, Color::Black);
            let object = screen(&mut ui, width, height);
            assert!(object.contains("vfBaGT.ZipsdOewr"));
            assert!(object.contains("1         1         3 00003000 00010000"));
            assert!(object.contains("2         4         1 00001100 00030000"));
            key(&mut ui, KeyCode::F(8));
            assert_eq!(screen(&mut ui, width, height), object);
            key(&mut ui, KeyCode::Esc);
            assert_eq!(screen(&mut ui, width, height), summary);

            key(&mut ui, KeyCode::F(6));
            key(&mut ui, KeyCode::Down);
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let cells = terminal.backend().buffer();
            assert_eq!(cells[(object_x + 4, y + 6)].bg, Color::Cyan);
            assert_eq!(cells[(object_x + 4, y + 7)].bg, Color::Black);
            key(&mut ui, KeyCode::Enter);
            assert!(ui.dialog.is_none());
            assert_eq!(ui.editor.cursor(), FileOffset::new(linear::DATA as u64));
            assert_eq!(bytes(&mut ui), original);
            assert!(!ui.editor.document().is_dirty());

            key(&mut ui, KeyCode::F(8));
            key(&mut ui, KeyCode::F(6));
            terminal.draw(|frame| ui.render(frame)).unwrap();
            assert_eq!(
                terminal.backend().buffer()[(object_x + 4, y + 7)].bg,
                Color::Black
            );
            assert!(!screen(&mut ui, width, height).contains("Offset out"));
            key(&mut ui, KeyCode::Esc);
            key(&mut ui, KeyCode::F(4));
            assert_eq!(ui.editor.cursor(), FileOffset::new(linear::HEADER as u64));
            key(&mut ui, KeyCode::F(8));
            key(&mut ui, KeyCode::F(5));
            assert_eq!(ui.editor.cursor(), FileOffset::new(linear::ENTRY as u64));
        }
    }
}

#[test]
fn linear_hex_title_and_rows_follow_checked_entry_addresses() {
    for (lx, family) in [(false, "LE"), (true, "LX")] {
        let original = linear::with_tables(lx);
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(5));
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        assert_eq!(ui.editor.cursor().get(), linear::ENTRY as u64);
        for (width, height) in [(80, 25), (100, 35)] {
            let mapped = screen(&mut ui, width, height);
            let mut rows = mapped.lines();
            assert!(
                rows.next().unwrap().contains(&format!("{family}.00010010")),
                "{mapped}"
            );
            assert!(rows.next().unwrap().contains(".00010010:  C3"), "{mapped}");
        }

        ui.editor.dispatch(Command::ToggleFileOffsets).unwrap();
        let raw = screen(&mut ui, 80, 25);
        let mut rows = raw.lines();
        assert!(
            rows.next().unwrap().contains(&format!("{family} 00001410")),
            "{raw}"
        );
        assert!(rows.next().unwrap().contains("00001410:  C3"), "{raw}");
        ui.editor.dispatch(Command::ToggleFileOffsets).unwrap();
        key(&mut ui, KeyCode::F(3));
        let editing = screen(&mut ui, 80, 25);
        assert!(
            editing
                .lines()
                .next()
                .unwrap()
                .contains(&format!("{family} 00001410")),
            "{editing}"
        );
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn linear_entry_refusal_keeps_mapped_origin_and_navigation_history_in_hex_and_code() {
    for lx in [false, true] {
        let mut original = linear::sample(lx);
        linear::dword(&mut original, linear::HEADER + 0x1c, 0x1000);
        for mode in [ViewMode::Hex, ViewMode::Code] {
            let mut ui = ui(&original);
            ui.editor.dispatch(Command::SetMode(mode)).unwrap();
            ui.editor.dispatch(Command::GotoDotted(0x10010)).unwrap();
            let history = ui.editor.navigation_order();
            key(&mut ui, KeyCode::F(8));
            key(&mut ui, KeyCode::F(5));
            assert!(screen(&mut ui, 80, 25).contains("Object table count"));
            assert!(ui.message.contains("entry point"), "{}", ui.message);
            assert_eq!(ui.editor.cursor().get(), linear::ENTRY as u64);
            assert_eq!(ui.editor.mode(), mode);
            assert_eq!(ui.editor.navigation_order(), history);
            key(&mut ui, KeyCode::Esc);
            key(&mut ui, KeyCode::Backspace);
            assert_eq!(ui.editor.cursor(), FileOffset::new(0));
            assert_eq!(bytes(&mut ui), original);
            assert!(!ui.editor.document_mut().undo().unwrap());
        }
    }
}

#[test]
fn linear_object_jump_starts_decode_at_the_selected_object() {
    let mut original = linear::sample(true);
    let second = linear::SECOND_PAGE + 0x20;
    linear::word(&mut original, linear::PAGES + 4, 0x20);
    linear::dword(
        &mut original,
        linear::PAGES + 24,
        ((second - linear::DATA) >> 4) as u32,
    );
    linear::word(&mut original, linear::PAGES + 28, 0x20);
    linear::word(&mut original, linear::PAGES + 30, 0);
    original[second] = 0xcc;

    let mut ui = ui(&original);
    ui.editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .unwrap();
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(5));
    let entry = screen(&mut ui, 80, 25);
    assert!(
        entry.lines().nth(1).unwrap().contains(".00010010: C3"),
        "{entry}"
    );
    assert!(entry.contains(".00030000: CC"), "{entry}");

    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.mode(), ViewMode::Code);
    assert_eq!(ui.editor.cursor().get(), second as u64);
    let selected = screen(&mut ui, 80, 25);
    assert!(
        selected.lines().nth(1).unwrap().contains(".00030000: CC"),
        "{selected}"
    );

    key(&mut ui, KeyCode::Backspace);
    assert_eq!(ui.editor.cursor().get(), linear::ENTRY as u64);
    let returned = screen(&mut ui, 80, 25);
    assert!(
        returned.lines().take(8).eq(entry.lines().take(8)),
        "{returned}"
    );
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn linear_header_jumps_track_the_automatic_decode_width() {
    for (lx, family) in [(false, "LE"), (true, "LX")] {
        let original = linear::sample(lx);
        let mut ui = ui(&original);
        ui.editor
            .dispatch(Command::SetMode(ViewMode::Code))
            .unwrap();
        let title = |ui: &mut Ui<MemorySource>, width, height, address: &str, profile: &str| {
            let output = screen(ui, width, height);
            let row = output.lines().next().unwrap();
            assert!(row.contains(address) && row.contains(profile), "{row}");
        };
        title(&mut ui, 80, 25, &format!("{family} 00000000"), "a16");
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(4));
        assert_eq!(ui.editor.cursor().get(), linear::HEADER as u64);
        title(&mut ui, 100, 35, &format!("{family} 00000140"), "a32");

        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(4));
        assert_eq!(ui.editor.cursor().get(), 0x40);
        title(&mut ui, 100, 35, &format!("{family} 00000040"), "a16");

        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(5));
        assert_eq!(ui.editor.cursor().get(), linear::ENTRY as u64);
        title(&mut ui, 100, 35, &format!("{family}.00010010"), "a32");
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(ui.editor.cursor().get(), 0x40);
        title(&mut ui, 80, 25, &format!("{family} 00000040"), "a16");
        assert_eq!(bytes(&mut ui), original);
        assert!(!ui.editor.document().is_dirty());
    }
}

#[test]
fn linear_flags_and_dos_stub_match_the_observed_panel_workflow() {
    for (width, height) in [(80, 25), (100, 35)] {
        for lx in [false, true] {
            let original = linear::sample(lx);
            let mut ui = ui(&original);
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let y = (height - 18u16).div_ceil(2) + 1;
            let format = ui.editor.executable().unwrap().format;
            key(&mut ui, KeyCode::F(8));
            let summary = screen(&mut ui, width, height);
            let summary_status = ui.message.clone();
            key(&mut ui, KeyCode::F(10));
            assert_eq!(screen(&mut ui, width, height), summary);
            assert_eq!(ui.message, summary_status);

            key(&mut ui, KeyCode::F(2));
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let x = (width - 68) / 2 + 2;
            let cells = terminal.backend().buffer();
            assert_eq!(cells[(x, y)].symbol(), "╔");
            assert_eq!(cells[(x, y)].bg, Color::Gray);
            assert_eq!(cells[(x + 63, y + 15)].symbol(), "╝");
            let flags = screen(&mut ui, width, height);
            assert!(flags.contains("CPU type(0002)           80386 │"));
            assert!(flags.contains(if lx {
                "OS type(0001)          OS/2"
            } else {
                "OS type(0004)    Windows386"
            }));
            assert!(flags.contains("Internal fixups         : Yes"));
            assert!(flags.contains("External fixups         : Yes"));
            assert!(!flags.lines().last().unwrap().contains("Flags"));

            key(&mut ui, KeyCode::Enter);
            assert_eq!(screen(&mut ui, width, height), summary);
            key(&mut ui, KeyCode::F(2));
            key(&mut ui, KeyCode::Esc);
            assert_eq!(screen(&mut ui, width, height), summary);

            key(&mut ui, KeyCode::F(8));
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let x = (width - 48) / 2 + 2;
            let cells = terminal.backend().buffer();
            assert_eq!(cells[(x, y)].symbol(), "╔");
            assert_eq!(cells[(x + 43, y + 15)].symbol(), "╝");
            let dos = screen(&mut ui, width, height);
            assert!(dos.contains("Entry point                     00000040"));
            assert!(!dos.contains("NewExe offset"));
            assert!(!dos.contains("Object table count"));
            assert!(dos.contains("8NewHdr"));
            key(&mut ui, KeyCode::F(8));
            assert_eq!(screen(&mut ui, width, height), summary);

            key(&mut ui, KeyCode::F(8));
            key(&mut ui, KeyCode::Esc);
            assert!(ui.dialog.is_none());
            assert_eq!(ui.editor.cursor(), FileOffset::new(0));
            for (slot, target) in [(4, 0x40), (5, 0x40), (6, linear::HEADER as u64)] {
                key(&mut ui, KeyCode::F(8));
                key(&mut ui, KeyCode::F(8));
                key(&mut ui, KeyCode::F(slot));
                assert!(ui.dialog.is_none());
                assert_eq!(ui.editor.cursor(), FileOffset::new(target));
                assert_eq!(ui.editor.executable().unwrap().format, format);
            }
            assert_eq!(bytes(&mut ui), original);
            assert!(!ui.editor.document().is_dirty());
        }
    }
}

#[test]
fn linear_flags_display_checked_numeric_fields_and_active_bits() {
    let mut original = linear::sample(false);
    for (at, value) in [
        (0x0c, 0x17000329),
        (0x10, 0x4000a33c),
        (0x34, 0x1234),
        (0x3c, 0x4321),
        (0x7c, 0xc0),
        (0x90, 0x2639),
    ] {
        linear::dword(&mut original, linear::HEADER + at, value);
    }
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(2));
    let flags = screen(&mut ui, 80, 25);
    for row in [
        "Module version     17000329",
        "PerPageSum   000000C0/00000200",
        "NonRes checksum    00002639",
        "Fixup checksum        00001234 │ Loader checksum    00004321",
        "2: Per-process library init: Yes",
        "3: System DLL              : Yes",
        "4: Internal fixups         : No",
        "5: External fixups         : No",
        "8-9: Application type     (3): Uses P.M. API",
        "13: Error in module         : Yes",
        "15-17: Module type          (1): DLL",
        "30: Per-process library term: Yes",
    ] {
        assert!(flags.contains(row), "{row}\n{flags}");
    }
}

#[test]
fn linear_device_flags_do_not_imply_a_descriptor_jump() {
    for (flags, kind) in [
        (0x28000, "(5): Virt.dev.driver"),
        (0x38000, "(7): Pr.virt.dev.driver"),
    ] {
        let mut original = linear::with_tables(false);
        linear::dword(&mut original, linear::HEADER + 0x10, flags);
        let mut ui = ui(&original);
        key(&mut ui, KeyCode::F(8));
        let header = screen(&mut ui, 80, 25);
        let status = ui.message.clone();
        key(&mut ui, KeyCode::F(10));
        assert_eq!(screen(&mut ui, 80, 25), header);
        assert_eq!(ui.message, status);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
        key(&mut ui, KeyCode::F(2));
        assert!(screen(&mut ui, 80, 25).contains(kind));
    }
}

#[test]
fn linear_imports_use_the_module_overlay_and_keep_exact_record_navigation() {
    for lx in [false, true] {
        let mut original = linear::with_tables(lx);
        let second = linear::MODULES + 5;
        original[second..second + 9].copy_from_slice(b"\x03KBD\x00\x03Fun");
        linear::dword(&mut original, linear::HEADER + 0x74, 2);
        linear::dword(
            &mut original,
            linear::HEADER + 0x78,
            (second + 4 - linear::HEADER) as u32,
        );
        let fixup = u32::from_le_bytes(
            original[linear::HEADER + 0x68..linear::HEADER + 0x6c]
                .try_into()
                .unwrap(),
        );
        linear::dword(
            &mut original,
            linear::HEADER + 0x30,
            (second + 9 - linear::HEADER) as u32 - fixup,
        );

        for (width, height) in [(80, 25), (100, 35)] {
            let mut ui = ui(&original);
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            key(&mut ui, KeyCode::F(8));
            let summary = screen(&mut ui, width, height);
            key(&mut ui, KeyCode::F(7));
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let x = (width - 24) / 2 + 2;
            let cells = terminal.backend().buffer();
            assert_eq!(cells[(x, 3)].symbol(), "╔");
            assert_eq!(cells[(x, height - 4)].symbol(), "╚");
            assert_eq!(cells[(x + 2, 4)].bg, Color::Black);
            assert_eq!(cells[(x + 2, 5)].fg, Color::Blue);
            let imports = screen(&mut ui, width, height);
            assert!(imports.contains("╔═ Import module ══╗"));
            assert!(imports.contains("║ DOS1             ║"));
            assert!(imports.contains("║ KBD              ║"));
            assert!(!imports.contains("Fun"));
            assert!(!imports.lines().last().unwrap().contains("Import"));
            key(&mut ui, KeyCode::Down);
            terminal.draw(|frame| ui.render(frame)).unwrap();
            assert_eq!(terminal.backend().buffer()[(x + 2, 5)].bg, Color::Black);
            key(&mut ui, KeyCode::Enter);
            assert_eq!(screen(&mut ui, width, height), summary);
            assert_eq!(ui.editor.cursor(), FileOffset::new(0));
            key(&mut ui, KeyCode::F(7));
            key(&mut ui, KeyCode::Esc);
            assert_eq!(screen(&mut ui, width, height), summary);
            key(&mut ui, KeyCode::F(7));
            key(&mut ui, KeyCode::Down);
            ui.editor.complete_save(MemorySource::new(original.clone()));
            key(&mut ui, KeyCode::Char('r'));
            assert!(ui.dialog.is_some());
            assert!(ui.message.contains("stale"));
            assert_eq!(ui.editor.cursor(), FileOffset::new(0));

            key(&mut ui, KeyCode::Esc);
            key(&mut ui, KeyCode::F(7));
            key(&mut ui, KeyCode::Down);
            key(&mut ui, KeyCode::Char('r'));
            assert!(ui.dialog.is_none());
            assert_eq!(ui.editor.cursor(), FileOffset::new(second as u64));
            assert_eq!(bytes(&mut ui), original);
            assert!(!ui.editor.document().is_dirty());
        }
    }
}

#[test]
fn linear_object_jump_retains_selection_when_target_is_unbacked_or_stale() {
    let original = linear::sample(true);
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(6));
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(
        matches!(ui.dialog, Some(Dialog::Analysis(ref dialog)) if dialog.page == AnalysisPage::LinearObjects && dialog.selected == 1)
    );
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert!(ui.message.contains("no file-backed target"));
    assert!(!screen(&mut ui, 5, 6).contains('\x1b'));
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(linear::DATA as u64), &[0xc3])
        .unwrap();
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert!(ui.message.contains("stale"));
}

#[test]
fn ne_segment_shortcut_and_all_loader_records_keep_distinct_selection() {
    let original = ne::with_loader();
    let mut ui = ui(&original);
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(6));
    let segments = screen(&mut ui, 110, 30);
    assert!(segments.contains("4/0004 DATA"));
    assert!(!segments.contains("Entry #4"));
    key(&mut ui, KeyCode::End);
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor().get(), (ne::SEGMENTS + 24) as u64);

    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    for _ in 0..5 {
        key(&mut ui, KeyCode::Down);
    }
    assert!(screen(&mut ui, 110, 30).contains("Entry #4"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), (ne::DATA + 2) as u64);

    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::Char('t'));
    key(&mut ui, KeyCode::End);
    assert!(screen(&mut ui, 110, 30).contains("ModuleRef #2 IO"));
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0xfd);
    assert_eq!(bytes(&mut ui), original);
    let resources = ne::with_resources(false);
    let mut resource_ui = self::ui(&resources);
    key(&mut resource_ui, KeyCode::F(8));
    key(&mut resource_ui, KeyCode::Char('t'));
    key(&mut resource_ui, KeyCode::End);
    assert!(screen(&mut resource_ui, 110, 30).contains("Resource type"));
    key(&mut resource_ui, KeyCode::Enter);
    assert_eq!(resource_ui.editor.cursor().get(), 0x390);
    assert_eq!(bytes(&mut resource_ui), resources);
}

#[test]
fn ne_fixup_navigation_separates_local_targets_from_external_source_sites() {
    let original = ne::with_fixups();
    let mut ui = ui(&original);
    for (name, action, expected) in [
        ("NE.Fixup[1:1]", KeyCode::Enter, ne::DATA + 4),
        (
            "NE.Fixup[1:4].Source[1]",
            KeyCode::Char('r'),
            ne::CODE + 0x18,
        ),
        ("ImportedName Foreign", KeyCode::Char('r'), 0x100),
    ] {
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::Char('t'));
        let selected = ui
            .editor
            .executable()
            .unwrap()
            .records
            .iter()
            .position(|row| row.name == name)
            .unwrap();
        for _ in 0..selected {
            key(&mut ui, KeyCode::Down);
        }
        assert!(screen(&mut ui, 110, 30).contains(name));
        if name.starts_with("NE.Fixup[1:4]") {
            key(&mut ui, KeyCode::Enter);
            assert!(ui.message.contains("no file-backed target"));
            assert_eq!(ui.editor.cursor().get(), (ne::DATA + 4) as u64);
        }
        key(&mut ui, action);
        assert_eq!(ui.editor.cursor().get(), expected as u64);
    }
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn ne_summary_and_nested_segment_cells_follow_the_reference_layout() {
    for (width, height) in [(80, 25), (100, 35)] {
        for os in [1, 2] {
            let mut original = ne::ne();
            original[ne::HEADER + 0x36] = os;
            let mut ui = ui(&original);
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let x = (width - 72) / 2;
            let y = (height - 17) / 2;
            key(&mut ui, KeyCode::F(8));
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let cells = terminal.backend().buffer();
            assert_eq!(cells[(x, y)].symbol(), "╔");
            assert_eq!(cells[(x + 71, y + 16)].symbol(), "╝");
            assert_eq!(cells[(x, y)].bg, Color::Gray);
            assert_eq!(cells[(x + 35, y + 1)].symbol(), "│");
            let summary = screen(&mut ui, width, height);
            for field in [
                "1Help",
                "4GoHdr",
                "6SegTbl",
                "7ModRef",
                "9Export",
                "0040/000000C0",
            ] {
                assert!(summary.contains(field), "{field}\n{summary}");
            }
            assert!(summary.contains(if os == 1 {
                "(0001)       OS/2"
            } else {
                "(0002)    Windows"
            }));

            key(&mut ui, KeyCode::F(6));
            terminal.draw(|frame| ui.render(frame)).unwrap();
            let cells = terminal.backend().buffer();
            assert_eq!(cells[(x + 2, y + 3)].symbol(), "╔");
            assert_eq!(cells[(x + 69, y + 15)].symbol(), "╝");
            assert_eq!(cells[(x + 2, y + 3)].bg, Color::Cyan);
            assert_eq!(cells[(x + 4, y + 4)].bg, Color::Black);
            assert_eq!(cells[(x + 4, y + 4)].fg, Color::White);
            let segments = screen(&mut ui, width, height);
            assert!(segments.contains("1/0001 CODE 00000200-00000220 0020 0020 0020"));
            assert!(segments.contains("3/0003 DATA 00000000-00000000 0000 0000 0040"));
            assert!(segments.contains("4/0004 DATA 00000320-00000330 0032 0010 0020"));
            assert!(segments.contains("Offset out"));
            key(&mut ui, KeyCode::Esc);
            assert_eq!(screen(&mut ui, width, height), summary);

            key(&mut ui, KeyCode::F(6));
            key(&mut ui, KeyCode::Down);
            key(&mut ui, KeyCode::Enter);
            assert!(ui.dialog.is_none());
            assert_eq!(ui.editor.cursor().get(), ne::DATA as u64);
            key(&mut ui, KeyCode::F(8));
            key(&mut ui, KeyCode::F(6));
            terminal.draw(|frame| ui.render(frame)).unwrap();
            assert_eq!(terminal.backend().buffer()[(x + 4, y + 5)].bg, Color::Black);
            assert!(!screen(&mut ui, width, height).contains("Offset out"));
            assert_eq!(bytes(&mut ui), original);
            assert!(!ui.editor.document().is_dirty());
        }
    }
}

pub(super) fn record_pe_resource_inventory(output: &mut String) {
    use super::dialog_inventory::{help_binding_index, observe, select_help_binding};
    use crate::terminal::analysis::AnalysisPage;

    let image = pe_directories::runtime_sample(0x8664);
    let mut viewer = ui(&image);
    key(&mut viewer, KeyCode::F(8));
    observe(output, &mut viewer, "PE header with TLS callback", "H21", 1);

    let image = pe_directories::resource_store_sample(0x14c);
    let mut viewer = ui(&image);
    key(&mut viewer, KeyCode::F(8));
    key(&mut viewer, KeyCode::F(12));
    assert!(
        matches!(&viewer.dialog, Some(Dialog::Analysis(dialog)) if dialog.page == AnalysisPage::PeResources)
    );
    observe(output, &mut viewer, "PE resource records", "H21", 1);

    let image = pe::string_table_sample(0x14c);
    let mut viewer = ui(&image);
    key(&mut viewer, KeyCode::F(8));
    control(&mut viewer, KeyCode::Char('g'));
    let index = help_binding_index(
        viewer.active_help().unwrap(),
        KeyEvent::new(KeyCode::F(6), KeyModifiers::ALT),
    );
    select_help_binding(index, |code| {
        key(&mut viewer, code);
    });
    let mut direct = ui(&image);
    open_pe_resource_strings(&mut direct);
    assert_eq!(screen(&mut viewer, 100, 30), screen(&mut direct, 100, 30));
    assert!(
        matches!(&viewer.dialog, Some(Dialog::Analysis(dialog)) if dialog.page == AnalysisPage::PeResourceStrings)
    );
    observe(
        output,
        &mut viewer,
        "PE resource strings on entry",
        "H21",
        1,
    );
    key(&mut viewer, KeyCode::F(9));
    assert!(viewer.has_input_caret());
    observe(
        output,
        &mut viewer,
        "PE resource string mask",
        "H10, H21",
        1,
    );
    viewer.paste("B*");
    key(&mut viewer, KeyCode::Enter);
    let frame = observe(
        output,
        &mut viewer,
        "PE resource strings with a mask",
        "H21",
        1,
    );
    assert!(frame.contains("Beta"));
    assert!(!frame.contains("Alpha"));
    key(&mut viewer, KeyCode::F(9));
    key(&mut viewer, KeyCode::PageDown);
    assert!(!viewer.has_input_caret());
    observe(
        output,
        &mut viewer,
        "PE resource string mask history",
        "H10, H21",
        1,
    );
}

/// The 1504-byte text file of the HIEW 8.63 function-key sweep.
fn sweep_text() -> Vec<u8> {
    (0..32)
        .flat_map(|line| {
            format!("Line {line:02} abcdefghijklmnopqrstuvwxyz 0123456789\r\n").into_bytes()
        })
        .collect()
}

/// A file without the MZ signature whose overlay, load module, entry and 3Ch
/// pointer lie in the file: 0300h, 0040h, 0060h and 0100h.
fn raw_inside() -> Vec<u8> {
    let mut bytes: Vec<u8> = b"\x90ABC".iter().copied().cycle().take(0x400).collect();
    bytes[..2].copy_from_slice(b"XY");
    for (index, word) in [0x100_u16, 2, 0, 4, 0, 0xffff, 0, 0xb8, 0, 0x20, 0, 0x40, 0]
        .into_iter()
        .enumerate()
    {
        let at = 2 + index * 2;
        bytes[at..at + 2].copy_from_slice(&word.to_le_bytes());
    }
    bytes[0x3c..0x40].copy_from_slice(&0x100_u32.to_le_bytes());
    bytes
}

fn raw_header(bytes: &[u8]) -> Ui<MemorySource> {
    let mut ui = ui(bytes);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut ui, KeyCode::F(8));
    ui
}

fn raw_page(ui: &Ui<MemorySource>) -> Option<analysis::AnalysisPage> {
    match &ui.dialog {
        Some(Dialog::Analysis(dialog)) => Some(dialog.page),
        _ => None,
    }
}

/// Each footer caption at 80 columns and whether it is drawn active.
fn raw_footer(ui: &mut Ui<MemorySource>) -> Vec<(String, bool)> {
    let cells = screen_cells(ui, 80, 25);
    (0..10)
        .map(|slot| {
            let x = slot * 8 + 2;
            let caption: String = (x..slot * 8 + 8)
                .map(|x| cells[(x, 24)].symbol())
                .collect::<String>()
                .trim_end()
                .to_owned();
            (caption, cells[(x, 24)].fg == Color::Black)
        })
        .collect()
}

#[test]
fn fk_19_raw_mz_window_matches_hiew_at_80x25_and_100x35() {
    // HIEW 8.63 at 5,18 (80x25) and 10,28 (100x35), 44x16, on the sweep's
    // text file: the first 40h bytes read as an MZ header. The decoder row
    // (DEC-02) makes the window two rows higher.
    let text = sweep_text();
    assert_eq!(text.len(), 0x5e0);
    let mut ui = raw_header(&text);
    assert_eq!(raw_page(&ui), Some(analysis::AnalysisPage::Overview));
    for (width, height, left, top) in [(80, 25, 18, 4), (100, 35, 28, 9)] {
        // HIEW hides the console caret in the window.
        assert!(!caret_visible(&mut ui, width, height), "{width}x{height}");
        let cells = screen_cells(&mut ui, width, height);
        let row = |y: u16| {
            (left..left + 44)
                .map(|x| cells[(x, y)].symbol())
                .collect::<String>()
        };
        assert_eq!(row(top), "╔══════════════ at 00000000 ═══════════════╗");
        for (line, text) in [
            (1, "║ Signature                           694C ║"),
            (2, "║ Bytes on last page                  656E ║"),
            (8, "║ SS:SP setting                  6867:6A69 ║"),
            (10, "║ CS:IP setting                  706F:6E6D ║"),
            (12, "║ Overlay number                      7473 ║"),
            (13, "║ Overlay length                  FF9F6272 ║"),
            (14, "║ Entry point                     000D9B6D ║"),
            (15, "╟──────────────────────────────────────────╢"),
            (17, "╚══════════════════════════════════════════╝"),
        ] {
            assert_eq!(row(top + line), text, "{width}x{height}");
        }
        assert_eq!(cells[(left + 43, top - 1)].symbol(), "[");
        assert_eq!(cells[(left + 2, top + 1)].fg, Color::Black);
        assert_eq!(cells[(left + 2, top + 1)].bg, Color::Gray);
        let output = screen(&mut ui, width, height);
        assert!(!output.contains("NewExe offset"), "{output}");
        assert!(!output.contains("Executable headers"), "{output}");
    }
    // HIEW grays NewExe and NewHdr; hiewbie also grays a jump past the end
    // of the file (FK-19 with H21-18), where HIEW moves to the end.
    let caption = |name: &str, active: bool| (name.to_owned(), active);
    assert_eq!(
        raw_footer(&mut ui),
        [
            caption("Help", true),
            caption("GoOvr", false),
            caption("Edit", true),
            caption("Image", false),
            caption("Entry", false),
            caption("NewExe", false),
            caption("", false),
            caption("NewHdr", false),
            caption("", false),
            caption("GoHdr", true),
        ]
    );
    let mut inside = raw_header(&raw_inside());
    let bar = raw_footer(&mut inside);
    for slot in [1, 3, 4] {
        assert!(bar[slot].1, "{bar:?}");
    }
    assert!(!bar[5].1 && !bar[7].1, "{bar:?}");
}

#[test]
fn fk_19_raw_mz_keys_jump_inside_the_file_and_keep_the_window_past_it() {
    let text = sweep_text();
    let mut ui = ui(&text);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.dispatch(Command::Goto(FileOffset::new(0x20)));
    key(&mut ui, KeyCode::F(8));
    let generation = ui.editor.document().generation();
    for (function, notice) in [
        (2, "No file-backed DOS overlay"),
        (4, "No file-backed DOS load module"),
        (5, "No file-backed DOS entry"),
        (6, "No newer executable header is recognized"),
        (8, "No newer executable header is recognized"),
    ] {
        key(&mut ui, KeyCode::F(function));
        assert_eq!(raw_page(&ui), Some(analysis::AnalysisPage::Overview));
        assert_eq!(ui.editor.cursor(), FileOffset::new(0x20));
        let output = screen(&mut ui, 80, 25);
        assert!(output.contains(notice), "F{function}\n{output}");
        assert_eq!(ui.editor.document().generation(), generation);
        assert!(!ui.editor.document().is_dirty());
        assert_eq!(bytes(&mut ui), text);
    }
    // Keys that the window does not bind change nothing, as in HIEW.
    key(&mut ui, KeyCode::Char('s'));
    key(&mut ui, KeyCode::Char('g'));
    ui.key(KeyEvent::new(KeyCode::F(4), KeyModifiers::ALT));
    assert_eq!(raw_page(&ui), Some(analysis::AnalysisPage::Overview));
    key(&mut ui, KeyCode::F(10));
    assert!(ui.dialog.is_none());
    assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    assert_eq!(bytes(&mut ui), text);

    let original = raw_inside();
    for (function, target) in [(2, 0x300), (4, 0x40), (5, 0x60), (10, 0)] {
        let mut ui = raw_header(&original);
        let generation = ui.editor.document().generation();
        key(&mut ui, KeyCode::F(function));
        assert!(ui.dialog.is_none(), "F{function}");
        assert_eq!(ui.editor.cursor(), FileOffset::new(target));
        assert_eq!(ui.top, target);
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        let output = screen(&mut ui, 80, 25);
        assert!(
            output
                .lines()
                .nth(1)
                .unwrap()
                .contains(&format!("{target:08X}:")),
            "{output}"
        );
        // Hex and addressing stay raw.
        assert!(ui.editor.executable().is_none());
        assert_eq!(ui.editor.document().generation(), generation);
        assert_eq!(bytes(&mut ui), original);
    }
}

#[test]
fn fk_19_raw_mz_reads_short_files_as_hiew_and_explains_help() {
    // HIEW 8.63 reads missing bytes as zero: a one-byte file shows 004C.
    let mut ui = raw_header(b"L");
    let output = screen(&mut ui, 80, 25);
    assert!(
        output.contains("Signature                           004C"),
        "{output}"
    );
    assert!(
        output.contains("Overlay length                  00000001"),
        "{output}"
    );
    let mut short = raw_header(&sweep_text()[..16]);
    let output = screen(&mut short, 80, 25);
    assert!(
        output.contains("SS:SP setting                  6867:0000"),
        "{output}"
    );

    let mut help = raw_header(&sweep_text());
    key(&mut help, KeyCode::F(1));
    let output = screen(&mut help, 100, 50);
    assert!(output.contains("Raw MZ reading"), "{output}");
    assert!(output.contains("first 40h bytes"), "{output}");
    assert!(output.contains("GoOvr"), "{output}");
    // The window ignores hiewbie's letter keys, so Help does not offer them.
    assert!(!output.contains("Browse structure records"), "{output}");

    let mut read_only = Ui::new(
        Editor::new(Document::new(MemorySource::new(sweep_text())), true),
        "fixture.bin".into(),
    );
    read_only.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut read_only, KeyCode::F(8));
    assert_eq!(raw_page(&read_only), Some(analysis::AnalysisPage::Overview));
    assert_eq!(raw_footer(&mut read_only)[2], ("Edit".to_owned(), false));
    assert_eq!(raw_footer(&mut read_only)[9], ("GoHdr".to_owned(), true));
}

#[test]
fn dos_ne_le_and_lx_titles_and_entry_match_hiew() {
    // Registered HIEW 8.63 at 80×25: Enter, F8, F5 Entry, then Hex.
    for (name, bytes, decode, hex) in [
        (
            "NE",
            ne::with_indirect_near_slots(),
            "--------          a16  NE.00010004│",
            "--------               NE.00010004│",
        ),
        (
            "LX",
            linear::sample(true),
            "--------          a32  LX.00010010│",
            "--------               LX.00010010│",
        ),
        (
            "LE",
            linear::sample(false),
            "--------          a32  LE.00010010│",
            "--------               LE.00010010│",
        ),
        // HIEW writes `a16     00000074`. The owner kept the Decode tag and
        // load-module address; the Hex tag stays for consistency (DOS-02).
        (
            "MZ",
            dos::near_slot_mz(false, true),
            "-------- a16  MZ         .00000034│",
            "--------      MZ          00000074│",
        ),
    ] {
        let mut ui = ui(&bytes);
        key(&mut ui, KeyCode::Enter);
        key(&mut ui, KeyCode::F(8));
        key(&mut ui, KeyCode::F(5));
        let output = screen(&mut ui, 80, 25);
        let rows: Vec<&str> = output.lines().collect();
        assert!(rows[0].contains(decode), "{name}: {}", rows[0]);
        // HIEW writes nothing on the bottom row after F5 Entry.
        assert!(!rows[23].contains("Moved"), "{name}: {}", rows[23]);
        if name == "NE" {
            // HIEW writes `First☺:` with the ordinal byte after the name; the
            // owner kept the name without that byte (NE-02).
            let entry: String = rows[1].chars().skip(1).collect();
            assert!(entry.starts_with("First:     2EFF161600"), "{entry}");
        }
        ui.dispatch(Command::SetMode(ViewMode::Hex));
        let output = screen(&mut ui, 80, 25);
        let title = output.lines().next().unwrap();
        assert!(title.contains(hex), "{name}: {title}");
        assert_unchanged(&mut ui, &bytes);
    }
}
