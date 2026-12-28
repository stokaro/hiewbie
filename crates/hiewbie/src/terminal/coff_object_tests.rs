//! COFF object files, which HIEW 8.63 opens as raw bytes (HDR-33, #1269).

use super::*;
use coff_objects::{
    CoffSection, ZERO_DATA, code_section, coff_object, external_symbol, first_section,
};

/// Code with a call of `Other`, one of another file and a jump to itself, and
/// a second section that calls back.
fn object(big: bool) -> (Vec<u8>, u64) {
    let code = [
        0xe8, 0, 0, 0, 0, 0xe8, 0, 0, 0, 0, 0xff, 0x15, 0, 0, 0, 0, 0xeb, 0xee, 0xc3,
    ];
    let sections = [
        code_section(b".text", &code, &[(1, 1, 4), (6, 2, 4), (12, 3, 4)]),
        code_section(b".text$other_function", &[0xe9, 0, 0, 0, 0], &[(1, 0, 4)]),
        CoffSection {
            name: b".bss",
            data: &[],
            size: 0x20,
            flags: ZERO_DATA,
            relocations: &[],
        },
    ];
    let symbols = [
        external_symbol(b"Start", 1, 0),
        external_symbol(b"Other", 2, 0),
        external_symbol(b"ExitProcess", 0, 0),
        external_symbol(b"__imp_Beep", 0, 0),
    ];
    let image = coff_object(0x8664, big, &sections, &symbols);
    (image, first_section(big, 3))
}

fn header(image: &[u8]) -> Ui<MemorySource> {
    let mut app = ui(image);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    app
}

/// The rows of the screen without the bytes around the windows.
fn window(app: &mut Ui<MemorySource>, size: (u16, u16)) -> Vec<String> {
    screen(app, size.0, size.1)
        .lines()
        .filter_map(|line| {
            let start = line.find(['╔', '║', '╟', '╚'])?;
            let end = line.rfind(['╗', '║', '╢', '╝'])?;
            line.get(start..end).map(|line| {
                let words: Vec<_> = line.split_whitespace().collect();
                words.join(" ")
            })
        })
        .collect()
}

#[test]
fn the_header_window_has_the_rows_of_an_object() {
    for big in [false, true] {
        let (image, _) = object(big);
        for size in [(80, 25), (100, 35)] {
            let mut app = header(&image);
            app.key(KeyEvent::new(KeyCode::F(9), KeyModifiers::ALT));
            let mut rows = window(&mut app, size);
            // The bytes behind the window can have a frame character too.
            let top = rows.iter().position(|row| row.contains("Count of"));
            rows.drain(..top.unwrap());
            // The string table has three names and its size.
            let table = image.len() - (4 + 21 + 12 + 11) - 4 * if big { 20 } else { 18 };
            assert_eq!(
                rows[..3],
                [
                    "║ Count of sections 3 │ Machine AMD64".to_owned(),
                    format!("║ Symbol table {table:08X}[00000004] │ UTC Thu Jan 01 00:00:00 1970"),
                    if big {
                        "║ Object version 0002 │ Flags 00000000".into()
                    } else {
                        "║ Size of optional header 0000 │ Flags 0000".into()
                    },
                ]
            );
            assert_eq!(rows[4], "║ Decoder x86-64 (built-in)");
            let text = screen(&mut app, size.0, size.1);
            assert!(
                text.lines()
                    .next()
                    .unwrap()
                    .contains("COFF 00000000`00000000")
            );
            let keys = text.lines().last().unwrap().to_owned();
            for name in ["5Entry", "6ObjTbl", "7Import", "8SymTbl"] {
                assert!(keys.contains(name), "{keys}");
            }
            key(&mut app, KeyCode::F(5));
            let text = screen(&mut app, size.0, size.1);
            assert!(text.contains("An object file has no entry point"), "{text}");
            key(&mut app, KeyCode::Esc);
            assert!(app.dialog.is_none());
            assert_unchanged(&mut app, &image);
        }
    }
}

#[test]
fn the_section_table_follows_sections_with_bytes() {
    for big in [false, true] {
        let (image, start) = object(big);
        for size in [(80, 25), (100, 35)] {
            let mut app = header(&image);
            key(&mut app, KeyCode::F(6));
            let text = screen(&mut app, size.0, size.1);
            for row in [
                format!("1 .text    00000000 00000000 00000013 {start:08X} 60500020"),
                format!(
                    "2 .text$o► 00000000 00000000 00000005 {:08X} 60500020",
                    start + 19
                ),
                "3 .bss     00000000 00000000 00000020 00000000 C0300080".into(),
            ] {
                assert!(text.contains(&row), "{row}\n{text}");
            }
            assert!(text.contains("Offset out"), "{text}");
            // The row above the function bar has a name that the column cuts.
            for (code, name) in [(KeyCode::Down, ".text$other_function"), (KeyCode::Up, "")] {
                key(&mut app, code);
                let text = screen(&mut app, size.0, size.1);
                let status = text.lines().nth(usize::from(size.1) - 2).unwrap();
                assert_eq!(
                    status.contains(".text$other_function"),
                    !name.is_empty(),
                    "{text}"
                );
            }
            key(&mut app, KeyCode::F(2));
            assert!(screen(&mut app, size.0, size.1).contains("Executable"));
            key(&mut app, KeyCode::Esc);
            // `.bss` has no place in the file.
            key(&mut app, KeyCode::End);
            key(&mut app, KeyCode::Enter);
            assert_eq!(app.editor.cursor().get(), 0);
            assert!(app.dialog.is_some());
            key(&mut app, KeyCode::Up);
            key(&mut app, KeyCode::Enter);
            assert_eq!(app.editor.cursor().get(), start + 19);
            assert!(app.dialog.is_none());
            // The table opens on the section of the cursor.
            key(&mut app, KeyCode::F(8));
            key(&mut app, KeyCode::F(6));
            match &app.dialog {
                Some(Dialog::Analysis(dialog)) => assert_eq!(dialog.selected, 1),
                _ => panic!("no section table"),
            }
        }
    }
}

#[test]
fn the_symbol_lists_name_other_files() {
    for (keys, names, missing) in [
        (
            KeyCode::F(8),
            &["Start", "Other", "ExitProcess"][..],
            "none",
        ),
        (KeyCode::F(7), &["ExitProcess", "__imp_Beep"], "Start"),
    ] {
        let mut app = header(&object(true).0);
        key(&mut app, keys);
        let text = screen(&mut app, 80, 25);
        for name in names {
            assert!(text.contains(name), "{name}\n{text}");
        }
        assert!(!text.contains(missing), "{text}");
    }
    // Without a symbol table both keys say why.
    let sections = [code_section(b".text", &[0xc3], &[])];
    let mut app = header(&coff_object(0x14c, false, &sections, &[]));
    for code in [KeyCode::F(7), KeyCode::F(8)] {
        key(&mut app, code);
        let text = screen(&mut app, 80, 25);
        assert!(text.contains("This file has no symbol table"), "{text}");
    }
}

#[test]
fn branches_of_an_object_have_keys_and_return() {
    for big in [false, true] {
        let (image, start) = object(big);
        for size in [(80, 25), (100, 35)] {
            let mut app = ui(&image);
            app.profile_layout.wide = false;
            app.dispatch(Command::Goto(FileOffset::new(start)));
            app.dispatch(Command::SetMode(ViewMode::Code));
            app.top = start;
            hiew_opcode_column(&mut app);
            let rows: Vec<_> = screen(&mut app, size.0, size.1)
                .lines()
                .skip(1)
                .take(6)
                .map(|line| {
                    let words: Vec<_> = line.split_whitespace().skip(3).collect();
                    words.join(" ")
                })
                .collect();
            assert_eq!(
                rows[..4],
                [
                    // The number in front belongs to the jump back.
                    format!("2call {:09X} --↓1", start + 19),
                    "call ExitProcess".into(),
                    format!("call q,[{:09X}]", start + 16),
                    format!("jmps {start:09X} --↑2"),
                ]
            );
            key(&mut app, KeyCode::Char('1'));
            assert_eq!(app.editor.cursor().get(), start + 19);
            let _ = screen(&mut app, size.0, size.1);
            key(&mut app, KeyCode::Char('1'));
            assert_eq!(app.editor.cursor().get(), start);
            key(&mut app, KeyCode::Backspace);
            key(&mut app, KeyCode::Backspace);
            assert_eq!(app.editor.cursor().get(), start);
            assert_unchanged(&mut app, &image);
        }
    }
}

#[test]
fn the_assembler_and_the_search_work_in_an_object_file() {
    for big in [false, true] {
        let (image, start) = object(big);
        let mut app = ui(&image);
        app.dispatch(Command::Goto(FileOffset::new(start)));
        app.dispatch(Command::SetMode(ViewMode::Code));
        app.top = start;
        // Enter on the unchanged text moves on.
        key(&mut app, KeyCode::F(3));
        key(&mut app, KeyCode::F(2));
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.editor.cursor().get(), start + 5);
        assert!(!app.editor.document().is_dirty());
        // `Other` starts behind the first section, 19 bytes from `Start`.
        for character in format!("jmp {:X}", start + 19).chars() {
            if character == 'j' {
                control(&mut app, KeyCode::Char('u'));
            }
            key(&mut app, KeyCode::Char(character));
        }
        key(&mut app, KeyCode::Enter);
        let frame = screen(&mut app, 80, 25);
        assert!(
            frame.contains("The linker sets the target of this branch: ExitProcess"),
            "{frame}"
        );
        key(&mut app, KeyCode::Esc);
        key(&mut app, KeyCode::Esc);
        // Alt+F2 writes NOP over the whole instruction.
        let _ = app.key(KeyEvent::new(KeyCode::F(2), KeyModifiers::ALT));
        let changed = bytes(&mut app);
        let at = start as usize + 5;
        assert_eq!(changed[at..at + 5], [0x90; 5]);
        control(&mut app, KeyCode::Char('z'));
        assert_eq!(bytes(&mut app), image);
    }
}
