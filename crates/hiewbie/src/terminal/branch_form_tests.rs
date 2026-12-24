//! Branch rows as licensed HIEW 8.63 writes them on the same bytes: object
//! files, PE overlays, size prefixes and far addresses.
use super::isa_images as images;
use super::*;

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
fn branches_of_object_files_have_the_mark_of_hiew() {
    let code = [
        0xeb, 0x06, 0xe8, 5, 0, 0, 0, 0x90, 0x75, 0xf8, 0x0f, 0x84, 0, 0xff, 0xff, 0xff, 0xe2,
        0xde, 0xc3,
    ];
    let row = |bytes: &str, text: &str| format!("{bytes:<31}{text}");
    let expected = |far: &str| {
        [
            row(" 00000080: EB06", ""),
            row(" 00000082: E805000000", ""),
            row(" 00000087: 90", ""),
            row(" 00000088: 75F8", ""),
            row(" 0000008A: 0F8400FFFFFF", ""),
            row(" 00000090: E2DE", ""),
        ]
        .into_iter()
        .zip([
            "jmps         000000088 --X",
            "call         00000008C --X",
            "nop",
            "jnz          000000082 --X",
            far,
            "loop         000000070 --X",
        ])
        .map(|(bytes, text)| format!("{bytes:<42}{text}"))
        .collect::<Vec<_>>()
    };
    assert_eq!(
        rows(&object(62, &code), 0x80, None, 6),
        expected("jz           FFFFFFFF`FFFFFF90 --X")
    );
    assert_eq!(
        rows(&object(3, &code), 0x80, None, 6),
        expected("jz           0FFFFFF90 --X")
    );
    let arm: Vec<u8> = [0xea00_0001_u32, 0xeb00_0002, 0x1aff_fffc, 0xebff_ff00]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    assert_eq!(
        rows(&object(40, &arm), 0x80, None, 4),
        [
            " 00000080: 010000EA                       b           00000008C --X",
            " 00000084: 020000EB                       bl          000000094 --X",
            " 00000088: FCFFFF1A                       bne         000000080 --X",
            " 0000008C: 00FFFFEB                       bl          0FFFFFC94 --X",
        ]
    );
}

#[test]
fn edit_shows_the_address_of_an_object_file_branch_without_the_mark() {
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
