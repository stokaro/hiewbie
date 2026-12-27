//! Operands of Decode in the view with file offsets (#1253).

use super::code_columns::{decode, rows};
use super::{isa_images as images, pe_header_edits as pe, *};
use hiewbie_core::DisplayBaseRequest;
use hiewbie_core::instructions::ContributedName;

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
                "mov rax,[.1`40002300]",
                "mov rax,00000001`40002010 --↓2",
            ],
            [
                "mov rax,[000001480] --↓1",
                "mov rax,[000001610] --↓2",
                "mov rax,[.1`40002300]",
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
                "mov eax,[.00402300]",
                "push 000402010 --↓2",
            ],
            [
                "mov eax,[000001480] --↓1",
                "mov eax,[000001610] --↓2",
                "mov eax,[.00402300]",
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
                "ldr r2,[.00401300]",
                "adr r3,.00401214",
            ],
            [
                "ldr r0,[000001480] --↓1 ;=90909090",
                "ldr r1,[000001608] --↓2 ;=00000000",
                "ldr r2,[.00401300]",
                "adr r3,.00401214",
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
                "ldr x2, .140002300",
                "bl 0x420 --↓3",
            ],
            [
                "ldr x0, 0x1480 --↓1 ;=9090909090909090",
                "ldr x1, 0x1610 --↓2 ;=0000000000000000",
                "ldr x2, .140002300",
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

/// The file has 80h bytes for the 1000h bytes of the second section, as in a
/// packed program whose code unpacks there (#1424).
#[test]
fn a_branch_without_file_bytes_keeps_its_whole_address_and_a_mark() {
    // jmp and jz to RVA 2300h, and call to RVA 1040h.
    let code = |next: u32| {
        let mut code = vec![0xe9];
        code.extend((0x2300 - next - 5).to_le_bytes());
        code.extend([0x0f, 0x84]);
        code.extend((0x2300 - next - 11).to_le_bytes());
        code.push(0xe8);
        code.extend((0x1040 - next - 16).to_le_bytes());
        code
    };
    for (bits, machine, plain, marked) in [
        (32, 0x14c, "000402300", ".00402300"),
        (64, 0x8664, "00000001`40002300", ".00000001`40002300"),
    ] {
        let mut app = decode(&image(bits, machine, &code(0x1000)), CODE);
        let shown = operands(&mut app, 3);
        assert!(shown[0].contains(plain), "{shown:?}");
        alt(&mut app, KeyCode::F(1));
        for (base, call) in [(0, "000000440"), (0x1000, "000001440")] {
            app.dispatch(Command::SetDisplayBase(DisplayBaseRequest::Add(base)));
            for editing in [false, true] {
                if editing {
                    key(&mut app, KeyCode::F(3));
                }
                assert_eq!(app.editor.is_editing(), editing);
                let shown = operands(&mut app, 3);
                for (row, text) in shown.iter().zip([
                    format!("jmp {marked}"),
                    format!("jz {marked}"),
                    format!("call {call}"),
                ]) {
                    assert!(row.starts_with(&text), "{text}: {shown:?}");
                }
                if editing {
                    key(&mut app, KeyCode::Esc);
                }
            }
        }
    }
}

/// Code in the stored bytes behind VirtualSize reads the same in Edit and in
/// the view with file offsets (#1506).
#[test]
fn edit_and_the_view_agree_on_code_in_the_unused_end_of_a_section() {
    const CAVE: usize = 0x500;
    let x64 = [
        0x48, 0x8b, 0x05, 0x09, 0x0f, 0, 0, // mov rax,[.140002010]
        0x48, 0x8b, 0x05, 0xf2, 0x11, 0, 0, // mov rax,[.140002300]
        0xe9, 0xed, 0xfe, 0xff, 0xff, // jmp .140001000
    ];
    let x86 = [
        0xa1, 0x10, 0x20, 0x40, 0, // mov eax,[.402010]
        0xa1, 0x00, 0x23, 0x40, 0, // mov eax,[.402300]
        0xe9, 0xf1, 0xfe, 0xff, 0xff, // jmp .401000
    ];
    let arm = words(&[
        0xe59f_0f08, // ldr r0,[.402010]
        0xe51f_100c, // ldr r1,[.401100]
        0xeaff_ffbc, // b .401000
    ]);
    for (bits, machine, code, expected) in [
        (
            64,
            0x8664,
            &x64[..],
            [
                "mov rax,[000000610]",
                "mov rax,[.1`40002300]",
                "jmp 000000400",
            ],
        ),
        (
            32,
            0x14c,
            &x86[..],
            [
                "mov eax,[000000610]",
                "mov eax,[.00402300]",
                "jmp 000000400",
            ],
        ),
        (
            32,
            0x1c0,
            &arm[..],
            ["ldr r0,[000000610]", "ldr r1,[000000500]", "b 000000400"],
        ),
    ] {
        let mut image = image(bits, machine, &[]);
        let table = pe::section_table(bits);
        image[table + 8..][..4].copy_from_slice(&0x90_u32.to_le_bytes());
        image[CAVE..CAVE + code.len()].copy_from_slice(code);
        let mut app = decode(&image, CAVE);
        alt(&mut app, KeyCode::F(1));
        let view = operands(&mut app, 3);
        key(&mut app, KeyCode::F(3));
        assert!(app.editor.is_editing());
        for shown in [view, operands(&mut app, 3)] {
            for (row, text) in shown.iter().zip(expected) {
                assert!(row.starts_with(text), "{text}: {shown:?}");
            }
        }
    }
}

/// The rows of raw code at 400000h with file offsets (#1508). The file has 60h
/// bytes.
#[test]
fn raw_code_with_an_address_shows_the_place_of_its_operands() {
    let x64 = [
        0x48, 0x8b, 0x05, 0x58, 0, 0, 0, // mov rax,[.40005F]
        0x48, 0x8b, 0x05, 0x52, 0, 0, 0, // mov rax,[.400060]
        0x48, 0x8b, 0x05, 0xeb, 0xff, 0xff, 0xff, // mov rax,[.400000]
        0x48, 0x8b, 0x05, 0xe3, 0xff, 0xff, 0xff, // mov rax,[.3FFFFF]
        0xe8, 0x0f, 0, 0, 0, // call .400030
    ];
    let x86 = [
        0xff, 0x15, 0x30, 0, 0x40, 0, // call d,[.400030]
        0xa1, 0x5f, 0, 0x40, 0, // mov eax,[.40005F]
        0xa1, 0, 0, 0x50, 0, // mov eax,[.500000]
        0xa1, 0x30, 0, 0, 0, // mov eax,[.30]
        0xe8, 0x16, 0, 0, 0, // call .400030
    ];
    let arm = words(&[
        0xe59f_0028, // ldr r0,[.400030]
        0xe59f_1054, // ldr r1,[.400060]
        0xe51f_2018, // ldr r2,[.3FFFF8]
        0xe28f_3f1f, // adr r3,.400090
        0xea00_0006, // b .400030
    ]);
    let aarch64 = words(&[
        0x5800_0180, // ldr x0,.400030
        0x5800_02e1, // ldr x1,.400060
        0x58ff_ff82, // ldr x2,.3FFFF8
        0x1000_0420, // adr x0,.400090
        0x1400_0008, // b .400030
    ]);
    for (mode, code, base, offsets, based) in [
        (
            DecodeMode::X86_64,
            &x64[..],
            0x40_0000,
            [
                "mov rax,[00000005F]",
                "mov rax,[.00400060]",
                "mov rax,[000000000]",
                "mov rax,[.003FFFFF]",
                "call 000000030",
            ],
            [
                "mov rax,[00000015F]",
                "mov rax,[.00400060]",
                "mov rax,[000000100]",
                "mov rax,[.003FFFFF]",
                "call 000000130",
            ],
        ),
        (
            DecodeMode::X86_32,
            &x86[..],
            0x40_0000,
            [
                "call d,[000000030]",
                "mov eax,[00000005F]",
                "mov eax,[.00500000]",
                "mov eax,[.00000030]",
                "call 000000030",
            ],
            [
                "call d,[000000130]",
                "mov eax,[00000015F]",
                "mov eax,[.00500000]",
                "mov eax,[.00000030]",
                "call 000000130",
            ],
        ),
        (
            DecodeMode::Arm,
            &arm[..],
            0x40_0000,
            [
                "ldr r0,[000000030]",
                "ldr r1,[.00400060]",
                "ldr r2,[.003FFFF8]",
                "adr r3,.00400090",
                "b 000000030",
            ],
            [
                "ldr r0,[000000130]",
                "ldr r1,[.00400060]",
                "ldr r2,[.003FFFF8]",
                "adr r3,.00400090",
                "b 000000130",
            ],
        ),
        (
            DecodeMode::Aarch64,
            &aarch64[..],
            0x40_0000,
            [
                "ldr x0, 0x30",
                "ldr x1, .400060",
                "ldr x2, .3ffff8",
                "adr x0, .400090",
                "b 0x30",
            ],
            [
                "ldr x0, 0x130",
                "ldr x1, .400060",
                "ldr x2, .3ffff8",
                "adr x0, .400090",
                "b 0x130",
            ],
        ),
    ] {
        let mut bytes = code.to_vec();
        bytes.resize(0x60, 0);
        let mut app = ui(&bytes);
        app.dispatch(Command::SetMode(ViewMode::Code));
        app.dispatch(Command::SetDecodeMode(Some(mode)));
        app.dispatch(Command::SetRawBase(VirtualAddress::new(base)));
        let check = |app: &mut Ui<MemorySource>, expected: [&str; 5]| {
            let shown = operands(app, 5);
            for (row, text) in shown.iter().zip(expected) {
                assert!(row.starts_with(text), "{text}: {shown:?}");
            }
        };
        key(&mut app, KeyCode::F(3));
        assert!(app.editor.is_editing());
        check(&mut app, offsets);
        key(&mut app, KeyCode::Esc);
        app.dispatch(Command::SetDisplayBase(DisplayBaseRequest::Add(0x100)));
        check(&mut app, based);
    }
}

/// The value of a field and a name from the profile are no addresses in the
/// file (#1510).
#[test]
fn a_microcode_destination_keeps_its_text_beside_file_offsets() {
    const PROFILE: &[u8] = br#"{"schema":1,"id":"jumps","revision":"1",
        "record":{"bytes":1,"endian":"little","bits":8},
        "fields":{"to":[3,2,1,0]},
        "tables":{"names":{"10":"FADE"}},
        "rules":[
          {"mask":"0xF0","value":"0x10","ops":[{"name":"JUMP","args":[{"field":"to"}],
            "target":{"kind":"jump","low":"to"}}]},
          {"mask":"0xF0","value":"0x20","ops":[{"name":"GOTO",
            "args":[{"field":"to","table":"names"}],
            "target":{"kind":"jump","low":"to"}}]}
        ],
        "addresses":{"bits":8,"map":[{"record":0,"count":16,"address":"0x0"}]}}"#;
    let mut code = vec![0x15, 0x2a];
    code.resize(16, 0x15);
    let mut app = ui(&code);
    let plugin = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/microcode/microcode.hxe");
    super::extensions_tests::load(&mut app, &plugin);
    key(&mut app, KeyCode::Esc);
    let name = ContributedName::parse_architecture("microcode.microcode").unwrap();
    app.editor.configure_decoder(name, PROFILE).unwrap();
    app.dispatch(Command::SetDecodeMode(Some(DecodeMode::Contributed(name))));
    app.dispatch(Command::SetMode(ViewMode::Code));
    let check = |app: &mut Ui<MemorySource>| {
        let shown = operands(app, 2);
        assert!(
            shown[0].starts_with("JUMP 0x5 ; 00 --\u{2193}1"),
            "{shown:?}"
        );
        assert!(
            shown[1].starts_with("GOTO FADE ; 01 --\u{2193}2"),
            "{shown:?}"
        );
    };
    check(&mut app);
    app.dispatch(Command::SetDisplayBase(DisplayBaseRequest::Add(0x1000)));
    check(&mut app);
    app.dispatch(Command::SetRawBase(VirtualAddress::new(0x200)));
    check(&mut app);
}

/// A sum that needs more than 64 bits has no digits, as in the address column
/// and in a branch (#1510).
#[test]
fn an_operand_with_a_base_beyond_64_bits_has_no_digits() {
    for (image, data, branch) in [
        (x64(), "mov rax,[!????????`????????]", false),
        (x86(), "mov eax,[!????????`????????]", false),
        (arm(), "ldr r0,[!????????`????????]", false),
        (aarch64(), "ldr x0, !????????`????????", true),
    ] {
        let mut app = decode(&image, CODE);
        app.dispatch(Command::SetDisplayBase(DisplayBaseRequest::Add(u64::MAX)));
        let shown = operands(&mut app, 4);
        assert!(shown[0].starts_with(data), "{shown:?}");
        if branch {
            assert!(shown[3].starts_with("bl !????????`????????"), "{shown:?}");
        }
    }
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
        0xc0, 0xe5, 0, 0, 8, 0, // brasl %r14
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
        operands(&mut app, 5),
        [
            "larl %r1,0x10120",
            "lgrl %r2,0x10126 --↓1",
            "larl %r3,0x1110c",
            "lghi %r4,288",
            "brasl %r14,0x11116",
        ]
    );
    alt(&mut app, KeyCode::F(1));
    assert_eq!(
        operands(&mut app, 5),
        [
            "larl %r1,000000120",
            "lgrl %r2,000000126 --↓1",
            "larl %r3,.0001110C",
            "lghi %r4,288",
            "brasl %r14,.00011116",
        ]
    );
}

/// Every operand text assembles to the bytes of its row in the view with
/// virtual addresses, and with a dot in the other one.
#[test]
fn the_assembler_reads_the_addresses_that_code_shows() {
    for (image, sources) in [
        (
            x64(),
            ["mov rax,[00000001`40001080]", "mov rax,[.1`40001080]"],
        ),
        (x86(), ["mov eax,[000401080]", "mov eax,[.00401080]"]),
        (arm(), ["ldr r0,[000401080]", "ldr r0,[.00401080]"]),
        (aarch64(), ["ldr x0, 0x140001080", "ldr x0, .140001080"]),
    ] {
        let mut app = decode(&image, CODE);
        let [address, dotted] = sources;
        let shown = app.editor.assemble_at_cursor(address).unwrap();
        key(&mut app, KeyCode::F(3));
        let edited = app.editor.assemble_patch_candidates(dotted).unwrap();
        for bytes in [&shown[0], &edited[0]] {
            assert_eq!(bytes[..], image[CODE..CODE + bytes.len()], "{sources:?}");
        }
        // Beside file offsets the same number without the dot is an offset.
        let refused = app.editor.assemble_patch_candidates(address).unwrap_err();
        assert!(refused.to_string().contains("has no address"), "{refused}");
    }
}
