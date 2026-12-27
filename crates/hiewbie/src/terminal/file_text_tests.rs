//! Names with bytes that a terminal must not get. Every format, list and
//! prompt has the same text for them (#1255).

use super::code_names::named_dll;
use super::pe_checksum_fixture as pe_directories;
use super::structures::corpus::{self, macho};
use super::structures::{ne, netware};
use super::symbols::fixtures;
use super::*;
use crate::terminal::linear_fixture as linear;
use hiewbie_core::annotations::TextAnnotation;

/// A control byte, a byte that is not UTF-8, Escape and a backslash.
const BYTES: &[u8; 5] = b"\x01\x80\x1b\\c";
const TEXT: &str = r"\x01\x80\x1B\\c";

/// The image with `BYTES` in place of the first bytes of a name, and the text
/// of the whole name.
fn renamed(mut image: Vec<u8>, name: &str) -> (Vec<u8>, String) {
    // A name of four bytes gets all but the last letter.
    let used = name.len().min(BYTES.len());
    let cut = BYTES.len() - used;
    assert!(cut <= 1, "{name}");
    let places: Vec<usize> = image
        .windows(name.len())
        .enumerate()
        .filter(|(_, bytes)| *bytes == name.as_bytes())
        .map(|(at, _)| at)
        .collect();
    assert!(!places.is_empty(), "{name}");
    for at in places {
        image[at..at + used].copy_from_slice(&BYTES[..used]);
    }
    let text = &TEXT[..TEXT.len() - cut];
    (image, format!("{text}{}", &name[used..]))
}

fn goto(app: &mut Ui<MemorySource>, input: &str) -> u64 {
    app.dispatch(Command::Goto(FileOffset::new(0)));
    key(app, KeyCode::F(5));
    app.paste(input);
    key(app, KeyCode::Enter);
    assert!(app.dialog.is_none(), "{}", screen(app, 100, 25));
    app.editor.cursor().get()
}

#[test]
fn every_format_shows_the_bytes_of_a_name_and_goto_finds_it() {
    let names = ["First", "Alpha", "Zeta", "Last", "gCounter", "NoFileBytes"];
    for (label, image, name, target) in [
        ("PE", named_dll(false, &[0xc3], names), "gCounter", 0x400),
        ("ELF", fixtures::sectionless_elf64(), "entry_symbol", 0x310),
        (
            "Mach-O",
            macho::object(0x0100_0007, false, &[]),
            "_target",
            macho::DATA as u64,
        ),
        (
            "NE",
            ne::with_named_exports(),
            "Aardvrk",
            ne::CODE as u64 + 0x10,
        ),
        (
            "LE",
            linear::with_tables(false),
            "Extra",
            linear::ENTRY as u64,
        ),
        (
            "LX",
            linear::with_tables(true),
            "Extra",
            linear::ENTRY as u64,
        ),
    ] {
        assert_eq!(goto(&mut ui(&image), name), target, "{label}");
        let (image, text) = renamed(image, name);
        let mut app = ui(&image);
        assert_eq!(goto(&mut app, &text), target, "{label}");
        assert_unchanged(&mut app, &image);
    }
}

fn stored(name: &str) -> Vec<u8> {
    let mut images = corpus::corpus().into_iter();
    images.find(|(file, _)| *file == name).unwrap().1
}

/// The text as the test screen has it: a character of two cells and a space.
fn in_cells(text: &str) -> String {
    let cells = |character: char| match character {
        '\u{3000}'..='\u{9fff}' => format!("{character} "),
        _ => character.to_string(),
    };
    text.chars().map(cells).collect()
}

/// The screen after the keys.
fn name_list(image: &[u8], keys: &[KeyCode]) -> String {
    let mut app = ui(image);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    for code in keys {
        key(&mut app, *code);
    }
    let list = screen(&mut app, 100, 35);
    assert_unchanged(&mut app, image);
    list
}

#[test]
fn every_list_of_names_shows_the_same_text() {
    const F: fn(u8) -> KeyCode = KeyCode::F;
    let names = ["First", "Alpha", "Zeta", "Last", "gCounter", "NoFileBytes"];
    for (label, image, name, keys) in [
        (
            "PE export",
            named_dll(true, &[0xc3], names),
            "gCounter",
            &[F(8), F(9)][..],
        ),
        ("PE import", fixtures::pe64(), "external", &[F(8), F(7)]),
        (
            "ELF symbol",
            stored("elf32-linked"),
            "target",
            &[F(8), F(8)],
        ),
        (
            "ELF section",
            stored("elf32-linked"),
            ".text",
            &[F(8), F(6)],
        ),
        (
            "Mach-O symbol",
            stored("macho64-relocatable"),
            "_target",
            &[F(8), F(7)],
        ),
        (
            "NE export",
            ne::with_named_exports(),
            "Aardvrk",
            &[F(8), F(9)],
        ),
        (
            "LE export",
            linear::with_export_variants(false),
            "Able",
            &[F(8), F(9)],
        ),
        (
            "LX export",
            linear::with_export_variants(true),
            "Able",
            &[F(8), F(9)],
        ),
    ] {
        let list = name_list(&image, keys);
        assert!(list.contains(name), "{label}\n{list}");
        let (image, text) = renamed(image, name);
        let list = name_list(&image, keys);
        // The column of an ELF section has 12 cells and no mark, as in HIEW.
        let cells = if label == "ELF section" {
            12
        } else {
            text.len()
        };
        assert!(list.contains(&text[..cells]), "{label}\n{list}");
    }
}

#[test]
fn wide_and_long_names_keep_the_columns_of_the_tables() {
    let names = ["First", "Alpha", "Zeta", "Last", "gCounter", "NoFileBytes"];
    let original = named_dll(false, &[0xc3], names);
    let row = |image: &[u8]| {
        let mut app = ui(image);
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(6));
        let list = screen(&mut app, 80, 25);
        list.lines()
            .find(|line| line.contains(" 60000020 "))
            .unwrap_or_else(|| panic!("{list}"))
            .to_owned()
    };
    let at = original
        .windows(5)
        .position(|bytes| bytes == b".text")
        .unwrap();
    let plain = row(&original);
    for (name, shown) in [
        ("名前".as_bytes(), "名前    "),
        ("名前x".as_bytes(), "名前x   "),
        (b"\x01\x02\x03", r"\x01\x0►"),
        ("aa名\u{200b}".as_bytes(), r"aa名\xE►"),
    ] {
        let mut image = original.clone();
        image[at..at + 8].fill(0);
        image[at..at + name.len()].copy_from_slice(name);
        let expected = plain.replace(".text   ", &in_cells(shown));
        assert_eq!(row(&image), expected, "{shown}");
    }

    // A Mach-O name has 16 bytes in the file and 16 cells in the table.
    let mut image = stored("macho64-relocatable");
    let at = image
        .windows(6)
        .position(|bytes| bytes == b"__text")
        .unwrap();
    let plain = name_list(&image, &[KeyCode::F(8), KeyCode::F(6)]);
    assert!(plain.contains(" __text           00000000`"), "{plain}");
    for (name, shown) in [
        (&b"__text\x01\x02\x03\x04"[..], r"__text\x01\x02\►"),
        ("__名前の関".as_bytes(), "__名前の関      "),
    ] {
        image[at..at + 16].fill(0);
        let name = &name[..name.len().min(16)];
        image[at..at + name.len()].copy_from_slice(name);
        let list = name_list(&image, &[KeyCode::F(8), KeyCode::F(6)]);
        let shown = in_cells(shown);
        assert!(list.contains(&format!(" {shown} 00000000`")), "{list}");
    }
}

/// The row above the function bar has the full name of the selected section when
/// its column cuts it (HDR-34).
#[test]
fn a_cut_section_name_is_complete_above_the_function_bar() {
    let mut cut = 0;
    for (file, image) in corpus::corpus() {
        if !file.starts_with("elf") && !file.starts_with("macho64") {
            continue;
        }
        let mut app = ui(&image);
        app.dispatch(Command::SetMode(ViewMode::Hex));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(6));
        let executable = app.editor.executable().expect(file);
        let names: Vec<(String, usize)> = if executable.elf_sections().is_empty() {
            let sections = executable.macho_sections().iter();
            sections.map(|section| (section.name.clone(), 16)).collect()
        } else {
            let cells = if file.starts_with("elf64") { 17 } else { 12 };
            let sections = executable.elf_sections().iter();
            sections
                .map(|section| (section.name.clone(), cells))
                .collect()
        };
        key(&mut app, KeyCode::Home);
        for (name, cells) in names {
            let text = screen(&mut app, 100, 35);
            let status = text.lines().nth(33).unwrap();
            let long = name.len() > cells;
            // The first cell is the bar of the file position.
            let shown = status.chars().skip(1).collect::<String>().trim() == name;
            assert_eq!(shown && !name.is_empty(), long, "{name}\n{text}");
            cut += usize::from(long);
            key(&mut app, KeyCode::Down);
        }
    }
    assert!(cut > 0, "no file has a long name");

    // A message of a key comes first.
    let names = ["First", "Alpha", "Zeta", "Last", "gCounter", "NoFileBytes"];
    let mut image = named_dll(false, &[0xc3], names);
    let at = image
        .windows(5)
        .position(|bytes| bytes == b".text")
        .unwrap();
    image[at..at + 8].copy_from_slice(b"\x01\x02\x03\0\0\0\0\0");
    let mut app = ui(&image);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(6));
    key(&mut app, KeyCode::Home);
    let text = screen(&mut app, 80, 25);
    assert!(
        text.lines().nth(23).unwrap().contains(r"\x01\x02\x03"),
        "{text}"
    );
    app.show_hex_message = true;
    app.message = "a key is gray".into();
    let text = screen(&mut app, 80, 25);
    assert!(
        !text.lines().nth(23).unwrap().contains(r"\x01\x02\x03"),
        "{text}"
    );
}

#[test]
fn the_mask_of_a_list_takes_letters_outside_ascii() {
    let names = ["Größe", "Grid", "Zeta", "Last", "名前", "NoFileBytes"];
    let image = named_dll(false, &[0xc3], names);
    for (mask, found, hidden) in [
        ("Größe", "Größe", "Grid"),
        ("*Öße", "Zeta", "Größe"),
        ("gr??E", "Größe", "Grid"),
        ("名*", "名前", "Grid"),
    ] {
        for pasted in [false, true] {
            let mut app = ui(&image);
            for slot in [8, 9, 9] {
                key(&mut app, KeyCode::F(slot));
            }
            if pasted {
                app.paste(mask);
            } else {
                type_text(&mut app, mask);
            }
            key(&mut app, KeyCode::Enter);
            let list = screen(&mut app, 80, 25);
            // The footer shows the mask.
            let rows: Vec<&str> = list.lines().filter(|line| line.contains('║')).collect();
            let rows = rows.join("\n");
            // The case of a letter outside ASCII counts.
            let found = (mask != "*Öße").then_some(found);
            assert_eq!(
                rows.contains("Größe"),
                found == Some("Größe"),
                "{mask}\n{list}"
            );
            assert!(
                found.is_none_or(|found| rows.contains(&in_cells(found))),
                "{mask}\n{list}"
            );
            assert!(!rows.contains(hidden), "{mask}\n{list}");
        }
    }
}

#[test]
fn resource_names_and_strings_show_the_bytes_of_their_units() {
    const ROOT: usize = 0x400;
    const NAMES: usize = ROOT + 0x70;
    const NAME: usize = 0x140;
    for (name, shown, file) in [
        ("a\u{1}b", r"a\x01\x00b", "RCData_a_b"),
        (r"a\x01b", r"a\\x01b", "RCData_a_x01b"),
        ("RTL\u{202e}XYZ", r"RTL\x2E\x20XYZ", "RCData_RTL_XYZ"),
    ] {
        let mut image = pe_directories::resource_store_sample(0x14c);
        pe_directories::word(&mut image, NAMES + 12, 1);
        pe_directories::word(&mut image, NAMES + 14, 0);
        pe_directories::dword(&mut image, NAMES + 16, 0x8000_0000 | NAME as u32);
        pe_directories::word(&mut image, ROOT + NAME, name.encode_utf16().count() as u16);
        for (index, unit) in name.encode_utf16().enumerate() {
            pe_directories::word(&mut image, ROOT + NAME + 2 + 2 * index, unit);
        }
        let mut app = ui(&image);
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(12));
        let list = screen(&mut app, 100, 35);
        assert!(list.contains(&format!("1041  {shown} ")), "{list}");
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::F(9));
        let prompt = screen(&mut app, 100, 35);
        assert!(prompt.contains(file), "{file}\n{prompt}");
        let image = app.editor.executable().unwrap();
        assert!(
            image
                .records
                .iter()
                .any(|row| row.name.contains(&format!("name \"{shown}\""))),
            "{shown}"
        );
    }

    let mut image = pe_directories::string_table_sample(0x14c);
    pe_directories::word(&mut image, 0x502, 1);
    pe_directories::word(&mut image, 0x504, 0x5c);
    let mut app = ui(&image);
    key(&mut app, KeyCode::F(8));
    alt(&mut app, KeyCode::F(6));
    let list = screen(&mut app, 80, 25);
    assert!(list.contains(r"0 0409 \x01\x00\\pha"), "{list}");
}

#[test]
fn a_refused_netware_module_shows_the_same_texts() {
    let mut image = netware::netware(0);
    let description = b"Sz\x85kaj D:\\lib \x02 z";
    image[131..148].fill(b' ');
    image[131..131 + description.len()].copy_from_slice(description);
    let shown = r"Sz\x85kaj D:\\lib \x02 z";
    for version in [4, 0x84] {
        netware::put32(&mut image, 24, version);
        let mut app = ui(&image);
        key(&mut app, KeyCode::F(8));
        let window = screen(&mut app, 100, 35);
        assert!(window.contains(shown), "{version:X}\n{window}");
    }
}

#[test]
fn the_export_list_its_mask_and_info_use_the_text_of_the_name() {
    let names = ["First", "Alpha", "Zeta", "Last", "gCounter", "NoFileBytes"];
    let (image, text) = renamed(named_dll(true, &[0xc3], names), "gCounter");
    let mut app = ui(&image);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(9));
    let list = screen(&mut app, 80, 25);
    assert!(list.contains(&text) && list.contains("Alpha"), "{list}");
    assert!(!list.contains('\x1b') && !list.contains('\u{fffd}'));
    for mask in [r"\x01*", r"*\\c*", &text] {
        key(&mut app, KeyCode::F(9));
        app.paste(mask);
        key(&mut app, KeyCode::Enter);
        let list = screen(&mut app, 80, 25);
        assert!(list.contains(&text) && !list.contains("Alpha"), "{list}");
    }
    let info = row_info(&mut app);
    assert!(info.contains(&format!("Name     {text}")), "{info}");
    assert_unchanged(&mut app, &image);
}

#[test]
fn goto_finds_every_name_of_an_address_and_names_of_the_user_first() {
    // Alpha and Zeta are two names of one function. Add is also a number.
    let names = ["Add", "Alpha", "Zeta", "Last", "gCounter", "NoFileBytes"];
    let mut app = ui(&named_dll(false, &[0xc3], names));
    assert_eq!(goto(&mut app, "Alpha"), 0x290);
    assert_eq!(goto(&mut app, "Zeta"), 0x290);
    assert_eq!(goto(&mut app, " Zeta "), 0x290);
    assert_eq!(goto(&mut app, "\"Add\""), 0x280);
    app.dispatch(Command::Goto(FileOffset::new(0x410)));
    app.dispatch(Command::OpenAnnotations(AnnotationDialog::Text(
        TextAnnotation::Name,
    )));
    type_text(&mut app, "Zeta");
    key(&mut app, KeyCode::Enter);
    assert_eq!(goto(&mut app, "Zeta"), 0x410);
    assert_eq!(goto(&mut app, "Alpha"), 0x290);

    // A number stays a number.
    assert_eq!(goto(&mut app, "2A0"), 0x2a0);
    for (input, error) in [
        ("alpha!", "The file has no such name"),
        ("\"Nothing\"", "The file has no such name"),
        ("\"\"", "The file has no such name"),
        // The address has no bytes in the file.
        ("\"NoFileBytes\"", "The file has no such name"),
    ] {
        key(&mut app, KeyCode::F(5));
        app.paste(input);
        key(&mut app, KeyCode::Enter);
        let shown = screen(&mut app, 120, 25);
        assert!(shown.contains(error), "{input}\n{shown}");
        assert_eq!(app.editor.cursor().get(), 0x2a0);
        key(&mut app, KeyCode::Esc);
    }
}

#[test]
fn goto_by_name_starts_decode_at_the_named_instruction() {
    // The zero byte before the name is the opcode of a longer instruction.
    let mut code = vec![0; 0x200];
    code[0x101..0x106].copy_from_slice(&[0xb8, 0x2a, 0, 0, 0]);
    for mode in [ViewMode::Code, ViewMode::Hex] {
        let mut app = ui(&code);
        app.editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
            .unwrap();
        app.dispatch(Command::SetMode(mode));
        app.dispatch(Command::Goto(FileOffset::new(0x101)));
        app.dispatch(Command::OpenAnnotations(AnnotationDialog::Text(
            TextAnnotation::Name,
        )));
        type_text(&mut app, "Start");
        key(&mut app, KeyCode::Enter);
        app.dispatch(Command::Goto(FileOffset::new(0)));
        screen(&mut app, 80, 25);
        assert_eq!(goto(&mut app, "\"Start\""), 0x101);
        let shown = screen(&mut app, 80, 25);
        let top = shown.lines().nth(1).unwrap();
        if mode == ViewMode::Code {
            assert!(top.contains("Start:") && top.contains("mov"), "{shown}");
            // An address stays in the middle, as in HIEW.
            assert_eq!(goto(&mut app, "101"), 0x101);
            assert!(!screen(&mut app, 80, 25).contains("Start:"));
        } else {
            assert!(!top.contains("Start"), "{shown}");
        }
    }
}

/// The other decoders kept the page when the byte was already on the screen.
#[test]
fn goto_by_name_starts_every_decoder_at_the_named_instruction() {
    // The instruction at 0Fh covers the named byte: `JP 2A3Eh`, and in the
    // file `LD A,2Ah` and `RET`.
    let mut z80 = vec![0; 0x110];
    z80[0x0f..0x13].copy_from_slice(&[0xc3, 0x3e, 0x2a, 0xc9]);
    // nop, and `ret` at the name.
    let mut arm = [0x1f, 0x20, 0x03, 0xd5].repeat(0x44);
    arm[0x10..0x14].copy_from_slice(&[0xc0, 0x03, 0x5f, 0xd6]);
    for (image, module, instruction) in [
        (z80, Some("plugins/z80/z80.hxe"), "LD          A,2Ah"),
        (arm, None, "ret"),
    ] {
        for strings in [false, true] {
            let mut app = match module {
                Some(module) => {
                    let mut app = super::extensions_tests::with_decoder(&image, module, 0);
                    control(&mut app, KeyCode::Char('a'));
                    key(&mut app, KeyCode::Char('7'));
                    key(&mut app, KeyCode::Enter);
                    app
                }
                None => {
                    let mut app = ui(&image);
                    app.dispatch(Command::SetDecodeMode(Some(DecodeMode::Aarch64)));
                    app.dispatch(Command::SetMode(ViewMode::Code));
                    app
                }
            };
            app.dispatch(Command::Goto(FileOffset::new(0x10)));
            app.dispatch(Command::OpenAnnotations(AnnotationDialog::Text(
                TextAnnotation::Name,
            )));
            type_text(&mut app, "Start");
            key(&mut app, KeyCode::Enter);
            app.dispatch(Command::Goto(FileOffset::new(0)));
            app.top = 0;
            screen(&mut app, 80, 25);
            if strings {
                super::strings_tests::open_all(&mut app);
                key(&mut app, KeyCode::F(5));
                app.paste("\"Start\"");
                key(&mut app, KeyCode::Enter);
                assert!(app.dialog.is_none(), "{}", screen(&mut app, 80, 25));
            } else {
                assert_eq!(goto(&mut app, "\"Start\""), 0x10);
            }
            let shown = screen(&mut app, 80, 25);
            let top = shown.lines().nth(1).unwrap();
            assert!(
                top.contains("Start:") && top.contains(instruction),
                "{shown}"
            );
        }
    }
}

#[test]
fn goto_takes_a_whole_name_typed_and_pasted() {
    let long = format!("_ZNK10__cxxabiv117__class_type_info{}", "x".repeat(71));
    let names = [
        "_OBJC_CLASS_$_Foo",
        "??$make@H@@YAHH@Z",
        "$LN3",
        "Zażółć",
        &long,
        "NoFileBytes",
    ];
    let image = named_dll(false, &[0xc3; 16], names);
    let mut app = ui(&image);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    let _ = screen(&mut app, 100, 25);
    for name in &names[..5] {
        for input in [(*name).to_owned(), format!("\"{name}\"")] {
            let pasted = goto(&mut app, &input);
            app.dispatch(Command::Goto(FileOffset::new(0)));
            key(&mut app, KeyCode::F(5));
            type_text(&mut app, &input);
            let Some(Dialog::Input(prompt)) = &app.dialog else {
                panic!("Goto prompt expected")
            };
            // A `$` before any other character is the last result.
            if input == "$LN3" {
                assert_eq!(prompt.input.text(), "0000000000000000hLN3");
                key(&mut app, KeyCode::Esc);
                continue;
            }
            assert_eq!(prompt.input.text(), input);
            key(&mut app, KeyCode::Enter);
            assert!(app.dialog.is_none(), "{}", screen(&mut app, 100, 25));
            assert_eq!(app.editor.cursor().get(), pasted, "{input}");
            assert_ne!(pasted, 0, "{input}");
        }
    }
    // Control characters stay out of the field, and its limit is that of a name.
    for (input, message) in [
        ("La\u{1b}st".to_owned(), "Paste contains control characters"),
        ("x".repeat(GOTO_LIMIT + 1), "Paste exceeds the field limit"),
    ] {
        key(&mut app, KeyCode::F(5));
        app.paste(&input);
        assert!(screen(&mut app, 100, 25).contains(message), "{message}");
        key(&mut app, KeyCode::Esc);
    }
}
