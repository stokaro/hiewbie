//! Operands of Decode in the view with file offsets (#1253).

use super::code_columns::{decode, rows};
use super::{isa_images as images, pe_header_edits as pe, *};
use hiewbie_core::DisplayBaseRequest;

const CODE: usize = 0x400;
const SIZE: (u16, u16) = (80, 25);

/// Code at RVA 1000h. The sections of the image go on in memory after their
/// 200h stored bytes.
fn image(bits: u8, machine: u16, code: &[u8]) -> Vec<u8> {
    let mut image = pe::image(bits, machine);
    let table = pe::section_table(bits);
    for section in 0..2 {
        image[table + 40 * section + 8..][..4].copy_from_slice(&0x1000_u32.to_le_bytes());
    }
    image[CODE..CODE + code.len()].copy_from_slice(code);
    image
}

/// Loads of data in the same section, in another one and only in memory, and
/// an immediate with the value of the second address.
fn x64() -> Vec<u8> {
    let mut code = Vec::new();
    for rva in [0x1080, 0x2010, 0x2300] {
        code.extend([0x48, 0x8b, 0x05]);
        let next = 0x1000 + code.len() as u32 + 4;
        code.extend((rva - next).to_le_bytes());
    }
    code.extend([0x48, 0xb8]);
    code.extend(0x1_4000_2010_u64.to_le_bytes());
    image(64, 0x8664, &code)
}

fn x86() -> Vec<u8> {
    let mut code = Vec::new();
    for address in [0x40_1080_u32, 0x40_2010, 0x40_2300] {
        code.push(0xa1);
        code.extend(address.to_le_bytes());
    }
    code.push(0x68);
    code.extend(0x40_2010_u32.to_le_bytes());
    image(32, 0x14c, &code)
}

fn words(code: &[u32]) -> Vec<u8> {
    code.iter().flat_map(|word| word.to_le_bytes()).collect()
}

fn arm() -> Vec<u8> {
    let code = [
        0xe59f_0078, // ldr r0,401080
        0xe59f_1ffc, // ldr r1,402008
        0xe59f_22f0, // ldr r2,401300
        0xe28f_3f80, // adr r3,401214
    ];
    image(32, 0x1c0, &words(&code))
}

fn aarch64() -> Vec<u8> {
    let code = [
        0x5800_0400, // ldr x0,140001080
        0x5800_8061, // ldr x1,140002010
        0x5800_97c2, // ldr x2,140002300
        0x9400_0005, // bl 140001020
    ];
    image(64, 0xaa64, &words(&code))
}

/// The text after the opcode column. A key and the value behind it stay.
fn operands(app: &mut Ui<MemorySource>, count: usize) -> Vec<String> {
    rows(app, SIZE, count)
        .iter()
        .map(|row| {
            let text = row.split_once(": ").unwrap().1;
            let text = text.split_once(' ').unwrap().1.trim_start();
            text.split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .collect()
}

#[test]
fn operands_show_the_file_offset_of_their_data_beside_file_offsets() {
    for (image, addresses, offsets, based) in [
        (
            x64(),
            [
                "mov rax,[00000001`40001080] --↓1",
                "mov rax,[00000001`40002010] --↓2",
                "mov rax,[00000001`40002300]",
                "mov rax,00000001`40002010 --↓2",
            ],
            [
                "mov rax,[000000480] --↓1",
                "mov rax,[000000610] --↓2",
                "mov rax,[VA 1`40002300]",
                "mov rax,00000001`40002010 --↓2",
            ],
            [
                "mov rax,[000001480] --↓1",
                "mov rax,[000001610] --↓2",
                "mov rax,[VA 1`40002300]",
                "mov rax,00000001`40002010 --↓2",
            ],
        ),
        (
            x86(),
            [
                "mov eax,[000401080] --↓1",
                "mov eax,[000402010] --↓2",
                "mov eax,[000402300]",
                "push 000402010 --↓2",
            ],
            [
                "mov eax,[000000480] --↓1",
                "mov eax,[000000610] --↓2",
                "mov eax,[VA 000402300]",
                "push 000402010 --↓2",
            ],
            [
                "mov eax,[000001480] --↓1",
                "mov eax,[000001610] --↓2",
                "mov eax,[VA 000402300]",
                "push 000402010 --↓2",
            ],
        ),
        (
            arm(),
            [
                "ldr r0,[000401080] --↓1 ;=90909090",
                "ldr r1,[000402008] --↓2 ;=00000000",
                "ldr r2,[000401300]",
                "adr r3,000401214",
            ],
            [
                "ldr r0,[000000480] --↓1 ;=90909090",
                "ldr r1,[000000608] --↓2 ;=00000000",
                "ldr r2,[VA 000401300]",
                "adr r3,VA 000401214",
            ],
            [
                "ldr r0,[000001480] --↓1 ;=90909090",
                "ldr r1,[000001608] --↓2 ;=00000000",
                "ldr r2,[VA 000401300]",
                "adr r3,VA 000401214",
            ],
        ),
        (
            aarch64(),
            [
                "ldr x0, 0x140001080 --↓1 ;=9090909090909090",
                "ldr x1, 0x140002010 --↓2 ;=0000000000000000",
                "ldr x2, 0x140002300",
                "bl 0x140001020 --↓3",
            ],
            [
                "ldr x0, 0x480 --↓1 ;=9090909090909090",
                "ldr x1, 0x610 --↓2 ;=0000000000000000",
                "ldr x2, VA 0x140002300",
                "bl 0x420 --↓3",
            ],
            [
                "ldr x0, 0x1480 --↓1 ;=9090909090909090",
                "ldr x1, 0x1610 --↓2 ;=0000000000000000",
                "ldr x2, VA 0x140002300",
                "bl 0x1420 --↓3",
            ],
        ),
    ] {
        let mut app = decode(&image, CODE);
        assert_eq!(operands(&mut app, 4), addresses);
        alt(&mut app, KeyCode::F(1));
        assert_eq!(operands(&mut app, 4), offsets);
        app.dispatch(Command::SetDisplayBase(DisplayBaseRequest::Add(0x1000)));
        assert_eq!(operands(&mut app, 4), based);
        app.dispatch(Command::SetDisplayBase(DisplayBaseRequest::Add(0)));
        alt(&mut app, KeyCode::F(1));
        assert_eq!(operands(&mut app, 4), addresses);
        // Edit always has file offsets, and no keys.
        key(&mut app, KeyCode::F(3));
        assert!(app.editor.is_editing());
        for (row, expected) in operands(&mut app, 3).iter().zip(offsets) {
            let expected = expected.split(" --").next().unwrap();
            assert!(row.starts_with(expected), "{row}");
        }
    }
}

#[test]
fn raw_code_with_a_base_shows_the_place_of_relative_operands() {
    let mut code = vec![0x48, 0x8b, 0x05, 0x19, 0, 0, 0]; // mov rax,[rip+19h]
    code.extend([0x48, 0x8b, 0x04, 0x25, 0x10, 0, 0x40, 0]); // mov rax,[400010h]
    code.resize(0x40, 0x90);
    let mut app = ui(&code);
    app.dispatch(Command::SetMode(ViewMode::Code));
    app.dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)));
    app.dispatch(Command::SetRawBase(VirtualAddress::new(0x40_0000)));
    assert_eq!(operands(&mut app, 1), ["mov rax,[000400020]"]);
    app.dispatch(Command::SetDisplayBase(DisplayBaseRequest::Add(0x100)));
    let shown = operands(&mut app, 2);
    assert!(shown[0].starts_with("mov rax,[000000120]"), "{shown:?}");
    assert!(shown[1].starts_with("mov rax,[000400010]"), "{shown:?}");
}

#[test]
fn a_plugin_operand_shows_the_file_offset_of_its_data() {
    let header = images::Header {
        machine: images::EM_S390,
        wide: true,
        big: true,
        flags: 0,
    };
    let code = [
        0xc0, 0x10, 0, 0, 0, 0x10, // larl %r1
        0xc4, 0x28, 0, 0, 0, 0x10, // lgrl %r2
        0xc0, 0x30, 0, 0, 8, 0, // larl %r3
        0xa7, 0x49, 0x01, 0x20, // lghi %r4,288
    ];
    let mut image = images::elf(header, &[code.as_slice(), &[0; 0x40]].concat());
    // The segment has 2000h bytes in memory.
    image[0x40 + 40..][..8].copy_from_slice(&0x2000_u64.to_be_bytes());
    let mut app = ui(&image);
    let plugin =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/s390/s390.hxe");
    super::extensions_tests::load(&mut app, &plugin);
    key(&mut app, KeyCode::Esc);
    app.dispatch(Command::SetMode(ViewMode::Code));
    app.dispatch(Command::Goto(FileOffset::new(images::ELF_OFFSET)));
    assert_eq!(
        operands(&mut app, 4),
        [
            "larl %r1,0x10120",
            "lgrl %r2,0x10126 --↓1",
            "larl %r3,0x1110c",
            "lghi %r4,288",
        ]
    );
    alt(&mut app, KeyCode::F(1));
    assert_eq!(
        operands(&mut app, 4),
        [
            "larl %r1,000000120",
            "lgrl %r2,000000126 --↓1",
            "larl %r3,VA 00001110C",
            "lghi %r4,288",
        ]
    );
}

/// Every operand text assembles to the bytes of its row in the view with
/// virtual addresses, and with the mark `VA` in the other one.
#[test]
fn the_assembler_reads_the_addresses_that_code_shows() {
    for (image, sources) in [
        (
            x64(),
            ["mov rax,[00000001`40001080]", "mov rax,[VA 1`40001080]"],
        ),
        (x86(), ["mov eax,[000401080]", "mov eax,[VA 000401080]"]),
        (arm(), ["ldr r0,[000401080]", "ldr r0,[VA 000401080]"]),
        (aarch64(), ["ldr x0, 0x140001080", "ldr x0, VA 0x140001080"]),
    ] {
        let mut app = decode(&image, CODE);
        key(&mut app, KeyCode::F(3));
        for source in sources {
            let candidates = app.editor.assemble_patch_candidates(source).unwrap();
            let bytes = &candidates[0];
            assert_eq!(bytes[..], image[CODE..CODE + bytes.len()], "{source}");
        }
    }
}
