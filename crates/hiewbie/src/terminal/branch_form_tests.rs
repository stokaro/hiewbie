//! Branch rows as licensed HIEW 8.63 writes them on the same bytes: object
//! files, PE overlays, size prefixes and far addresses.
use super::coff_objects as coff;
use super::isa_images as images;
use super::*;

#[path = "../../../../tests/fixtures/macho_objects.rs"]
mod macho;

/// The rows from `at` on without the scrollbar, and the way through them.
fn rows(image: &[u8], at: u64, mode: Option<DecodeMode>, count: usize) -> Vec<String> {
    let mut app = decode(image, at, mode);
    let rows = shown(&mut app, count);
    // A marked branch has no key.
    if rows[0].ends_with(" --X") {
        key(&mut app, KeyCode::Char('1'));
        assert_eq!(app.editor.cursor(), FileOffset::new(at));
    }
    assert_unchanged(&mut app, image);
    rows
}

fn decode(image: &[u8], at: u64, mode: Option<DecodeMode>) -> Ui<MemorySource> {
    let mut app = ui(image);
    if mode.is_some() {
        app.editor.dispatch(Command::SetDecodeMode(mode)).unwrap();
    }
    app.dispatch(Command::Goto(FileOffset::new(at)));
    app.dispatch(Command::SetMode(ViewMode::Code));
    app.top = at;
    hiew_opcode_column(&mut app);
    app
}

fn shown(app: &mut Ui<MemorySource>, count: usize) -> Vec<String> {
    screen(app, 80, 25)
        .lines()
        .skip(1)
        .take(count)
        .map(|line| line.chars().skip(1).collect::<String>().trim_end().into())
        .collect()
}

/// An object file with `code` at 80h.
fn object(machine: u16, code: &[u8]) -> Vec<u8> {
    let object = objects::Object {
        machine,
        wide: machine == 62,
        big: false,
        flags: if machine == 40 { 0x0500_0000 } else { 0 },
    };
    let section = |name, code| objects::Section {
        name,
        code,
        relocated: &[],
    };
    objects::elf_object(
        object,
        &[section(".first", &[0; 0x40]), section(".text", code)],
    )
}

#[test]
fn branches_of_object_files_have_keys_inside_their_section() {
    let code = [
        0xeb, 0x06, 0xe8, 5, 0, 0, 0, 0x90, 0x75, 0xf8, 0x0f, 0x84, 0, 0xff, 0xff, 0xff, 0xe2,
        0xde, 0xc3,
    ];
    let expected = |far: &str| {
        [
            (" 00000080: EB06", "jmps         000000088 --↓1"),
            (" 00000082: E805000000", "3call         00000008C --↓2"),
            (" 00000087: 90", "nop"),
            (" 00000088: 75F8", "1jnz          000000082 --↑3"),
            (" 0000008A: 0F8400FFFFFF", far),
            // The section before this one ends at 80h.
            (" 00000090: E2DE", "loop         000000070 --X"),
        ]
        .map(|(bytes, text)| {
            let start = 42 - usize::from(text.starts_with(|key: char| key.is_ascii_digit()));
            format!("{bytes:<start$}{text}")
        })
    };
    for (machine, far) in [
        (62, "jz           FFFFFFFF`FFFFFF90 --X"),
        (3, "jz           0FFFFFF90 --X"),
    ] {
        assert_eq!(rows(&object(machine, &code), 0x80, None, 6), expected(far));
    }
    let arm: Vec<u8> = [0xea00_0001_u32, 0xeb00_0002, 0x1aff_fffc, 0xebff_ff00]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    assert_eq!(
        rows(&object(40, &arm), 0x80, None, 4),
        [
            " 00000080: 010000EA                      2b           00000008C --↓1",
            " 00000084: 020000EB                       bl          000000094 --X",
            " 00000088: FCFFFF1A                       bne         000000080 --↑2",
            " 0000008C: 00FFFFEB                      1bl          0FFFFFC94 --X",
        ]
    );
}

#[test]
fn a_call_of_another_file_shows_its_name_without_a_key() {
    let code = [
        0xe8, 0, 0, 0, 0, 0xe8, 0, 0, 0, 0, 0xe9, 0, 0, 0, 0, 0xe8, 0, 0, 0, 0, 0xc3,
    ];
    let entry = |site, kind, symbol, addend| objects::Relocation {
        section: 0,
        site,
        kind,
        symbol,
        addend: Some(addend),
    };
    let symbol = |name, section, value| objects::Symbol {
        name,
        kind: 0x12,
        other: 0,
        section,
        value,
    };
    let object = objects::Object {
        machine: 62,
        wide: true,
        big: false,
        flags: 0,
    };
    let section = |name, code| objects::Section {
        name,
        code,
        relocated: &[],
    };
    let image = objects::linked_object(
        object,
        &[
            section(".text", &code),
            section(".text.other", &[0x90, 0xc3]),
        ],
        &[
            entry(1, 4, 1, -4),
            entry(6, 4, 2, -4),
            entry(11, 4, 1, 4),
            entry(16, 0x2a, 2, -4),
        ],
        &[symbol(b"print\x01f", 0, 0), symbol(b"other", 2, 0)],
    );
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = decode(&image, 0x40, None);
        let lines = |app: &mut Ui<MemorySource>| -> Vec<String> {
            screen(app, width, height)
                .lines()
                .skip(1)
                .take(4)
                .map(|line| {
                    line.split_whitespace()
                        .skip(3)
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect()
        };
        let named = lines(&mut app);
        assert_eq!(
            named,
            [
                "call print\\x01f",
                "call 000000055 --↓1",
                "jmp print\\x01f+8",
                "call 000000054 --X"
            ]
        );
        key(&mut app, KeyCode::Char('2'));
        assert_eq!(app.editor.cursor().get(), 0x40);
        let _ = app.key(KeyEvent::new(KeyCode::F(11), KeyModifiers::ALT));
        assert_eq!(
            lines(&mut app),
            [
                "call 000000045 --X",
                "call 000000055 --↓1",
                "jmp 00000004F --X",
                "call 000000054 --X"
            ]
        );
        key(&mut app, KeyCode::Char('1'));
        assert_eq!(app.editor.cursor().get(), 0x55);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), 0x40);
    }
}

/// Object files for AArch64 with `bl` of another file, `bl` of the second
/// section and `cbz` of the other file, and where their code starts.
fn aarch64_objects() -> [(&'static str, Vec<u8>, u64); 3] {
    let code: Vec<u8> = [0x9400_0000_u32, 0x9400_0000, 0xb400_0000, 0xd65f_03c0]
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .collect();
    let ret = 0xd65f_03c0_u32.to_le_bytes();
    let entry = |site, kind, symbol| objects::Relocation {
        section: 0,
        site,
        kind,
        symbol,
        addend: Some(0),
    };
    let symbol = |name, section| objects::Symbol {
        name,
        kind: 0x12,
        other: 0,
        section,
        value: 0,
    };
    let section = |name, code| objects::Section {
        name,
        code,
        relocated: &[],
    };
    let elf = objects::linked_object(
        objects::Object {
            machine: 183,
            wide: true,
            big: false,
            flags: 0,
        },
        &[section(".text", &code[..]), section(".text.other", &ret)],
        &[entry(0, 283, 1), entry(4, 283, 2), entry(8, 280, 1)],
        &[symbol(b"print", 0), symbol(b"other", 2)],
    );
    let coff = coff::coff_object(
        0xaa64,
        false,
        &[
            coff::code_section(b".text", &code, &[(0, 0, 3), (4, 1, 3), (8, 0, 15)]),
            coff::code_section(b".text$o", &ret, &[]),
        ],
        &[
            coff::external_symbol(b"print", 0, 0),
            coff::external_symbol(b"other", 2, 0),
        ],
    );
    let macho = macho::macho_object(
        0x0100_000c,
        [&code, &ret],
        [&[[4, 0x2d00_0001], [0, 0x2d00_0000]], &[]],
        &[(b"print", 0x01, 0, 0), (b"other", 0x0f, 2, 16)],
    );
    [
        ("elf", elf, 0x40),
        ("coff", coff, coff::first_section(false, 2)),
        ("macho", macho, 32 + 72 + 2 * 80 + 24),
    ]
}

#[test]
fn an_aarch64_call_of_another_file_shows_its_name() {
    for (format, image, start) in aarch64_objects() {
        let mut app = decode(&image, start, None);
        let operands = |app: &mut Ui<MemorySource>, count| -> Vec<String> {
            shown(app, count)
                .iter()
                .map(|row| row.split_whitespace().skip(2).collect::<Vec<_>>().join(" "))
                .collect()
        };
        let rows = operands(&mut app, 2);
        assert_eq!(rows[0], "bl print", "{format}");
        assert!(rows[1].ends_with(" --↓1"), "{format} {rows:?}");
        if format != "macho" {
            assert_eq!(operands(&mut app, 3)[2], "cbz x0, print", "{format}");
        }
        // A name from Shift+F12 stands in the branch too.
        let cursor = app.editor.cursor();
        key(&mut app, KeyCode::Char('1'));
        let _ = app.key(KeyEvent::new(KeyCode::F(12), KeyModifiers::SHIFT));
        for letter in "mine".chars() {
            key(&mut app, KeyCode::Char(letter));
        }
        key(&mut app, KeyCode::Enter);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor(), cursor);
        assert_eq!(operands(&mut app, 2)[1], "bl mine --↓1", "{format}");
        // Alt+F11 shows the number, and then the row has its mark.
        let _ = app.key(KeyEvent::new(KeyCode::F(11), KeyModifiers::ALT));
        let rows = operands(&mut app, 1);
        assert!(rows[0].starts_with("bl 0x"), "{format} {rows:?}");
        assert!(rows[0].ends_with(" --X"), "{format} {rows:?}");
    }
}

#[test]
fn edit_shows_the_address_of_an_object_file_branch_without_its_key() {
    let mut app = decode(&object(62, &[0xeb, 6, 0xc3]), 0x80, None);
    key(&mut app, KeyCode::F(3));
    assert_eq!(
        shown(&mut app, 1),
        [" 00000080: EB06                           jmps         000000088"]
    );
}

#[test]
fn a_branch_in_a_pe_overlay_shows_the_address_of_its_target() {
    let mut image = images::pe(0x14c, false, &[0xc3; 0x200]);
    let overlay = image.len() as u64;
    let back = (images::PE_OFFSET as i64 - overlay as i64 - 7) as i32;
    image.extend([0xeb, 0xfe, 0xe9]);
    image.extend(back.to_le_bytes());
    let bytes: String = back
        .to_le_bytes()
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect();
    assert_eq!(
        rows(&image, overlay, None, 2),
        [
            format!(
                " {overlay:08X}: EBFE                           jmps         0{overlay:08X} --X"
            ),
            format!(
                " {:08X}: E9{bytes}                     jmp         .000401000 --X",
                overlay + 2
            ),
        ]
    );
}

#[test]
fn size_prefixes_keep_the_name_of_a_branch() {
    let mut raw = vec![0x90; 0x21];
    raw.extend([
        0x66, 0xeb, 0xf0, 0x66, 0xe8, 0xf0, 0xff, 0xff, 0xff, 0x67, 0xe2, 0xf0, 0x67, 0xe3, 0xf0,
        0x9a, 0x34, 0x12, 0x78, 0x56, 0x66, 0xea, 0x78, 0x56, 0x34, 0x12, 0xcd, 0xab, 0xc3,
    ]);
    assert_eq!(
        rows(&raw, 0x21, Some(DecodeMode::X86_16), 6),
        [
            " 00000021: 66EBF0                         jmps         000000014 --↑1",
            " 00000024: 66E8F0FFFFFF                   call         00000001A --↑2",
            " 0000002A: 67E2F0                         loop         00000001D --↑3",
            " 0000002D: 67E3F0                         jecxz        000000020 --↑4",
            " 00000030: 9A34127856                     callf        05678:01234 --X",
            " 00000035: 66EA78563412CDAB               jmpf         0ABCD:012345678 --X",
        ]
    );
    let code = [
        0x66, 0xeb, 0xf0, 0x66, 0xe8, 0xf0, 0xff, 0x66, 0x0f, 0x84, 0x10, 0, 0x67, 0xe2, 0xf0,
        0x9a, 0x80, 0, 0, 0, 0x23, 0, 0x66, 0x9a, 0x34, 0x12, 0x78, 0x56, 0xc3,
    ];
    let header = |machine, wide| images::Header {
        machine,
        wide,
        big: false,
        flags: 0,
    };
    let start = images::ELF_OFFSET;
    // A 16-bit target in 32-bit code has eight digits, no mark and no key.
    assert_eq!(
        rows(&images::elf(header(3, false), &code), start, None, 6),
        [
            ".00010100: 66EBF0                         jmps         000000F3",
            ".00010103: 66E8F0FF                       call         000000F7",
            ".00010107: 660F841000                     jz           0000011C",
            ".0001010C: 67E2F0                         loop        .0000100FF --↑1",
            ".0001010F: 9A800000002300                 callf        00023:00080",
            ".00010116: 669A34127856                   callf        05678:01234",
        ]
    );
    let code = [0x66, 0xeb, 0xf0, 0x48, 0xeb, 0xf0, 0x67, 0xe3, 0xf0, 0xc3];
    assert_eq!(
        rows(&images::elf(header(62, true), &code), start, None, 3),
        [
            ".00010100: 66EBF0                         jmps        .0000100F3 --↑1",
            ".00010103: 48EBF0                         jmps        .0000100F6 --↑2",
            ".00010106: 67E3F0                         jecxz       .0000100F9 --↑3",
        ]
    );
}
