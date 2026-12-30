//! The numbers in the assembler field are the numbers of the rows. The x86
//! encodings come from HIEW 8.63 with the same input at file offset 200h.

use std::sync::Arc;

use crate::formats::VirtualAddress;
use crate::instructions::{
    ContributedArchitecture, ContributedInstruction, ContributedName, ContributedStatus,
    DecodeMode, DecodeRequest, Decoders, OperandRole, OperandSpan, StaticTarget, TargetKind,
};
use crate::listing::{CodeRows, InstructionLayout, RowSettings, read_names};
use crate::{Command, DisplayBaseRequest, Document, Editor, FileOffset, MemorySource, ViewMode};

#[path = "assembly_mark_tests.rs"]
mod marks;

const TEXT: usize = 0x200;

/// A PE file with `code` at file offset 200h and RVA 1000h.
fn pe(wide: bool, code: &[u8]) -> Vec<u8> {
    let mut image = vec![0; 0x1000];
    let mut put = |at: usize, bytes: &[u8]| image[at..at + bytes.len()].copy_from_slice(bytes);
    let optional = 0x98;
    let section = optional + if wide { 0xf0 } else { 0xe0 };
    put(0, b"MZ");
    put(0x3c, &0x80_u32.to_le_bytes());
    put(0x80, b"PE\0\0");
    put(0x84, &if wide { 0x8664_u16 } else { 0x14c }.to_le_bytes());
    put(0x86, &1_u16.to_le_bytes());
    put(0x94, &((section - optional) as u16).to_le_bytes());
    put(0x96, &0x0102_u16.to_le_bytes());
    put(
        optional,
        &if wide { 0x20b_u16 } else { 0x10b }.to_le_bytes(),
    );
    put(optional + 16, &0x1000_u32.to_le_bytes());
    if wide {
        put(optional + 24, &0x1_4000_0000_u64.to_le_bytes());
    } else {
        put(optional + 28, &0x40_0000_u32.to_le_bytes());
    }
    put(optional + 32, &0x1000_u32.to_le_bytes());
    put(optional + 36, &0x200_u32.to_le_bytes());
    put(optional + 56, &0x2000_u32.to_le_bytes());
    put(optional + 60, &0x200_u32.to_le_bytes());
    put(section, b".text");
    put(section + 8, &0xe00_u32.to_le_bytes());
    put(section + 12, &0x1000_u32.to_le_bytes());
    put(section + 16, &0xe00_u32.to_le_bytes());
    put(section + 20, &0x200_u32.to_le_bytes());
    put(section + 36, &0x6000_0020_u32.to_le_bytes());
    put(TEXT, code);
    image
}

fn edit(image: Vec<u8>) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(image)), false);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
        .dispatch(Command::Goto(FileOffset::new(TEXT as u64)))
        .unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
}

fn raw(bytes: &[u8], mode: DecodeMode, base: u64) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false);
    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(base)))
        .unwrap();
    editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

fn first(editor: &mut Editor<MemorySource>, source: &str) -> String {
    hex(&editor.assemble_patch_candidates(source).unwrap()[0])
}

/// The text of the row at the cursor with one space between its parts.
fn row(editor: &mut Editor<MemorySource>) -> String {
    let rows = editor.code_rows(1).unwrap();
    let names = read_names(editor, false, false, &rows);
    let settings = RowSettings {
        readable_names: false,
        symbolic: false,
        ordinals: &(),
    };
    let layout = InstructionLayout {
        wide_address: false,
        compact: false,
        text_width: 200,
    };
    let text: String = CodeRows::new(editor, settings, names)
        .instruction(&rows[0], layout)
        .iter()
        .map(|part| part.text.as_ref())
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn a_plain_destination_is_a_file_offset_like_in_hiew() {
    for wide in [false, true] {
        for (source, expected, shown) in [
            ("jmps 230", "EB2E", "jmps 000000230"),
            ("jmp 230", "E92B000000", "jmp 000000230"),
            ("jz 230", "742E", "jz 000000230"),
            ("call 230", "E82B000000", "call 000000230"),
            // HIEW counts a number outside the image from the cursor too. It
            // shows that number, and hiewbie marks the virtual address.
            (
                "jmp 401030",
                "E92B0E4000",
                if wide {
                    "jmp .00000001`40401E30"
                } else {
                    "jmp .00801E30"
                },
            ),
        ] {
            let mut editor = edit(pe(wide, &[0x74, 0x10]));
            assert_eq!(first(&mut editor, source), expected, "{source}");
            let bytes = editor.assemble_patch_candidates(source).unwrap();
            let mut editor = edit(pe(wide, &bytes[0]));
            assert_eq!(row(&mut editor), shown);
            let field = editor.assembly_site().unwrap().1.text;
            assert_eq!(
                field.split_whitespace().collect::<Vec<_>>().join(" "),
                shown
            );
            assert_eq!(first(&mut editor, &field), expected);
        }
    }
    let mut narrow = edit(pe(false, &[0x74, 0x10]));
    assert_eq!(first(&mut narrow, "jmp .401030"), "E92B000000");
    let mut wide = edit(pe(true, &[0x74, 0x10]));
    assert_eq!(first(&mut wide, "jmp .140001030"), "E92B000000");
    assert_eq!(first(&mut wide, "jmp .00000001`40001030"), "E92B000000");
    assert_eq!(first(&mut wide, "jmp $+30"), "E92B000000");
}

#[test]
fn a_plain_number_of_a_64_bit_operand_is_the_file_offset_of_its_data() {
    let mut editor = edit(pe(true, &[0x74, 0x10]));
    for (source, expected) in [
        ("mov eax,[230]", "8B052A000000"),
        ("mov ecx,[230]", "8B0D2A000000"),
        ("mov eax,[.140001040]", "8B053A000000"),
        ("mov eax,[.1`40001040]", "8B053A000000"),
        ("lea rcx,[230]", "488D0D29000000"),
        // Constants and segments with an own base stay too.
        ("mov eax,230", "B830020000"),
        ("mov eax,[rcx+230]", "8B8130020000"),
        ("mov eax,gs:[30]", "658B042530000000"),
    ] {
        assert_eq!(first(&mut editor, source), expected, "{source}");
    }
    // HIEW 8.63 has only the form with the whole address for that number.
    let forms = editor
        .assemble_patch_candidates("mov eax,[.140001040]")
        .unwrap();
    assert!(forms.iter().any(|form| hex(form) == "A14010004001000000"));
    let mut editor = edit(pe(true, &[0x8b, 0x05, 0x3a, 0, 0, 0]));
    assert_eq!(row(&mut editor), "mov eax,[000000240]");
    let field = editor.assembly_site().unwrap().1.text;
    assert_eq!(field, "mov          eax,[000000240]");
    assert_eq!(first(&mut editor, &field), "8B053A000000");
}

#[test]
fn the_field_of_a_vex_instruction_has_the_address_of_the_row() {
    let bytes = [0xc4, 0xe1, 0xe8, 0x58, 0x0d, 0xf8, 0xff, 0xff, 0xff];
    let mut editor = raw(&bytes, DecodeMode::X86_64, 0x1_4000_1000);
    assert_eq!(row(&mut editor), "vaddps xmm1,xmm2,[000000001]");
    let field = editor.assembly_site().unwrap().1.text;
    assert_eq!(field, "vaddps xmm1,xmm2,[000000001]");
    let forms = editor.assemble_patch_candidates(&field).unwrap();
    assert!(forms.iter().any(|form| form[..] == bytes), "{forms:02X?}");
}

#[test]
fn an_operand_relative_to_eip_keeps_its_register_and_its_bytes() {
    for (bytes, field) in [
        (
            &[0x67, 0x8b, 0x05, 0xf8, 0xff, 0xff, 0xff][..],
            "mov eax,[eip][-8]",
        ),
        (
            &[0x67, 0xc5, 0xf8, 0x10, 0x05, 0xf7, 0xff, 0xff, 0xff],
            "vmovups xmm0,[eip-0x9]",
        ),
    ] {
        let mut editor = edit(pe(true, bytes));
        let text = editor.assembly_site().unwrap().1.text;
        assert_eq!(text.split_whitespace().collect::<Vec<_>>().join(" "), field);
        assert_eq!(first(&mut editor, &text), hex(bytes), "{text}");
    }
}

/// The rows of a PE32 file have the file offset of the data, or the address with
/// a dot when no byte of the file belongs to it. Both forms go back to the same
/// bytes (#1320, #1630).
#[test]
fn an_offset_and_an_address_with_the_same_digits_stay_apart() {
    for (wide, offset, address) in [
        (false, "A130104000", "A130020000"),
        (true, "8B052A000000", "8B042530020000"),
    ] {
        let mut editor = edit(pe(wide, &[0x90; 8]));
        for (source, expected, shown) in [
            ("mov eax,[230]", offset, "mov eax,[000000230]"),
            ("mov eax,[.230]", address, "mov eax,[.00000230]"),
        ] {
            assert_eq!(first(&mut editor, source), expected, "{source}");
            let bytes = editor.assemble_patch_candidates(source).unwrap();
            let mut editor = edit(pe(wide, &bytes[0]));
            assert_eq!(row(&mut editor), shown);
            let field = editor.assembly_site().unwrap().1.text;
            assert_eq!(first(&mut editor, &field), expected, "{field}");
        }
    }
    // The operand relative to RIP leads to the byte at file offset 230h.
    let mut editor = edit(pe(true, &[0x8b, 0x05, 0x2a, 0, 0, 0]));
    let rows = editor.code_rows(1).unwrap();
    let operand = rows[0].instruction.address_operand.unwrap();
    assert_eq!(operand.address().get(), 0x1_4000_1030);
}

/// An offset without an address in the image is no address by accident.
#[test]
fn an_offset_without_an_address_is_refused_and_changes_nothing() {
    for (wide, number) in [
        (false, "401030"),
        (false, "1000"),
        (true, "140001040"),
        (true, "1`40001040"),
    ] {
        let mut editor = edit(pe(wide, &[0x90; 8]));
        for source in [format!("mov eax,[{number}]"), format!("lea ecx,[{number}]")] {
            let error = editor.assemble_patch_candidates(&source).unwrap_err();
            let digits = number.replace('`', "");
            assert_eq!(
                error.to_string(),
                format!("File offset {digits}h has no address. Type .{digits} for an address."),
                "{source}"
            );
        }
        assert!(!editor.document().is_dirty());
        // A number beside a register is a displacement.
        assert!(first(&mut editor, "mov eax,[ecx+401030]").ends_with("30104000"));
    }
}

/// HIEW shows and reads the stored address of a 32-bit operand. The rows of
/// hiewbie have the file offset of the data, and the field follows them.
#[test]
fn a_plain_number_of_a_32_bit_operand_is_the_file_offset_of_its_data() {
    let mut editor = edit(pe(false, &[0xa1, 0x40, 0x10, 0x40, 0]));
    assert_eq!(row(&mut editor), "mov eax,[000000240]");
    let field = editor.assembly_site().unwrap().1.text;
    assert_eq!(field, "mov          eax,[000000240]");
    for (source, expected) in [
        (field.as_str(), "A140104000"),
        ("mov eax,[230]", "A130104000"),
        ("mov eax,[.401030]", "A130104000"),
        ("mov eax,[.230]", "A130020000"),
        ("mov eax,fs:[30]", "64A130000000"),
        ("push 230", "6830020000"),
    ] {
        assert_eq!(first(&mut editor, source), expected, "{source}");
    }
}

#[test]
fn raw_code_with_an_own_address_has_file_offsets_in_edit() {
    let raw = |code: &[u8], mode, base| {
        let mut bytes = code.to_vec();
        bytes.resize(0x60, 0x90);
        raw(&bytes, mode, base)
    };
    let mut x86 = raw(&[0x74, 0x10], DecodeMode::X86_64, 0x40_0000);
    assert_eq!(row(&mut x86), "jz 000000012");
    for (source, expected) in [
        ("jz 20", "741E"),
        ("jz .400020", "741E"),
        ("mov eax,[20]", "8B051A000000"),
        ("mov eax,[.400020]", "8B051A000000"),
    ] {
        assert_eq!(first(&mut x86, source), expected, "{source}");
    }
    // An absolute operand follows the same rule.
    for (code, shown) in [
        ([0xa1, 0x40, 0, 0x40, 0], "mov eax,[000000040]"),
        ([0xa1, 0x5f, 0, 0x40, 0], "mov eax,[00000005F]"),
        ([0xa1, 0x60, 0, 0x40, 0], "mov eax,[.00400060]"),
        ([0xa1, 0x40, 0, 0, 0], "mov eax,[.00000040]"),
    ] {
        let mut x86 = raw(&code, DecodeMode::X86_32, 0x40_0000);
        assert_eq!(row(&mut x86), shown);
        let field = x86.assembly_site().unwrap().1.text;
        assert_eq!(first(&mut x86, &field), hex(&code), "{field}");
        assert_eq!(first(&mut x86, "mov eax,[44]"), "A144004000");
        assert_eq!(first(&mut x86, "mov eax,[.44]"), "A144000000");
        // The file has 60h bytes.
        assert!(x86.assemble_patch_candidates("mov eax,[60]").is_err());
    }
    // Without a base the code has only numbers.
    let mut x86 = raw(&[0xa1, 0x40, 0, 0x40, 0], DecodeMode::X86_32, 0);
    assert_eq!(row(&mut x86), "mov eax,[000400040]");
    assert_eq!(first(&mut x86, "mov eax,[44]"), "A144000000");

    let mut arm64 = raw(&[4, 0, 0, 0x14], DecodeMode::Aarch64, 0x40_0000);
    let field = arm64.assembly_site().unwrap().1.text;
    assert_eq!(field, "b 0x10");
    for (source, expected) in [
        (field.as_str(), "04000014"),
        ("b 20", "08000014"),
        ("b .400020", "08000014"),
        ("ldr x1, 20", "01010058"),
        ("adr x1, 20", "01010010"),
    ] {
        assert_eq!(first(&mut arm64, source), expected, "{source}");
    }

    let mut arm = raw(&[2, 0, 0, 0xea], DecodeMode::Arm, 0x40_0000);
    let field = arm.assembly_site().unwrap().1.text;
    assert_eq!(field, "b 0x10");
    for (source, expected) in [
        (field.as_str(), "020000EA"),
        ("b 20", "060000EA"),
        ("b .400020", "060000EA"),
        ("ldr r1, [20]", "18109FE5"),
    ] {
        assert_eq!(first(&mut arm, source), expected, "{source}");
    }
}

/// Outside Edit the rows have virtual addresses, and so has the input.
#[test]
fn a_plain_number_outside_edit_is_a_virtual_address() {
    let mut editor = edit(pe(false, &[0x74, 0x10]));
    editor.dispatch(Command::DiscardEdit).unwrap();
    assert_eq!(
        hex(&editor.assemble_at_cursor("jmps 401030").unwrap()[0]),
        "EB2E"
    );
}

/// A 64-bit ELF program at address 0 with `code` at file offset 100h and eight
/// bytes of data at 140h.
fn elf_at_zero(code: &[u8]) -> Vec<u8> {
    let mut image = vec![0; 0x148];
    let mut put = |at: usize, bytes: &[u8]| image[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, b"\x7fELF\x02\x01\x01");
    put(16, &3_u16.to_le_bytes());
    put(18, &62_u16.to_le_bytes());
    put(20, &1_u32.to_le_bytes());
    put(24, &0x100_u64.to_le_bytes());
    put(32, &0x40_u64.to_le_bytes());
    put(52, &64_u16.to_le_bytes());
    put(54, &56_u16.to_le_bytes());
    put(56, &1_u16.to_le_bytes());
    put(0x40, &1_u32.to_le_bytes());
    put(0x44, &7_u32.to_le_bytes());
    put(0x60, &0x148_u64.to_le_bytes());
    put(0x68, &0x148_u64.to_le_bytes());
    put(0x70, &0x1000_u64.to_le_bytes());
    put(0x100, code);
    image
}

/// The row of a RIP operand reads the same in every image, so its text gives
/// the same form in every image (#1509).
#[test]
fn the_rip_form_comes_first_at_every_address_of_the_image() {
    let low = elf_at_zero(&[0x48, 0x8b, 0x3d, 0x39, 0, 0, 0, 0x90]);
    for (image, at, source, relative, absolute) in [
        (
            low,
            0x100,
            "mov rdi,[000000140]",
            "488B3D39000000",
            "488B3C2540010000",
        ),
        (
            pe(true, &[0x90; 8]),
            TEXT,
            "mov rax,[000000240]",
            "488B0539000000",
            "48A14010004001000000",
        ),
    ] {
        let mut editor = Editor::new(Document::new(MemorySource::new(image)), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let goto = Command::Goto(FileOffset::new(at as u64));
        editor.dispatch(goto).unwrap();
        // Outside Edit the number is an address.
        let address = editor.code_rows(1).unwrap()[0].instruction.address.get();
        let typed = format!(
            "mov r{}i,[{:x}]",
            if at == 0x100 { "d" } else { "s" },
            address
        );
        let forms = editor.assemble_at_cursor(&typed).unwrap();
        assert_eq!(forms[0].len(), 7, "{forms:02X?}");
        editor.dispatch(Command::BeginEdit).unwrap();
        let forms = editor.assemble_patch_candidates(source).unwrap();
        assert_eq!(hex(&forms[0]), relative);
        assert!(
            forms.iter().any(|form| hex(form) == absolute),
            "{forms:02X?}"
        );
    }
}

/// The LX program of #1507. Object 2 is at 20000h, and its first 40h bytes are
/// at file offset 240h. The loader writes 20014h into the third instruction
/// and 20020h into the jump.
fn lx() -> Vec<u8> {
    let mut image = vec![0; 0x280];
    let mut put = |at: usize, bytes: &[u8]| image[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, b"MZ");
    put(0x3c, &0x40_u32.to_le_bytes());
    put(0x40, b"LX");
    put(0x48, &[2, 0, 1, 0]);
    for (at, value) in [
        (0x14, 2_u32),
        (0x18, 1),
        (0x28, 0x1000),
        (0x30, 26),
        (0x38, 64),
        (0x40, 0xc4),
        (0x44, 2),
        (0x48, 0xf4),
        (0x68, 0x104),
        (0x6c, 0x110),
        (0x70, 0x11e),
        (0x78, 0x11e),
        (0x80, 0x200),
    ] {
        put(0x40 + at, &value.to_le_bytes());
    }
    let objects = [
        0x1000_u32, 0x10000, 0x2005, 1, 1, 0, 0x3000, 0x20000, 0x2003, 2, 1, 0,
    ];
    let pages = [0_u32, 0x40, 0x40, 0x40, 0, 14, 14];
    let words = objects.into_iter().chain(pages.into_iter().take(4));
    for (index, value) in words.enumerate() {
        put(0x104 + 4 * index, &value.to_le_bytes());
    }
    for (index, value) in pages.into_iter().skip(4).enumerate() {
        put(0x144 + 4 * index, &value.to_le_bytes());
    }
    put(0x150, &[7, 0, 11, 0, 2, 0x14, 0, 7, 0, 17, 0, 2, 0x20, 0]);
    put(
        0x200,
        &[
            0xa1, 0x10, 0, 2, 0, 0xa1, 0, 0x20, 2, 0, 0xa1, 0x14, 0, 2, 0, 0xff, 0x25, 0, 0, 0, 0,
            0xc3,
        ],
    );
    put(0x260, &0x10000_u32.to_le_bytes());
    image
}

#[test]
fn operands_of_a_linear_program_show_where_the_loader_points_them() {
    for (at, shown, field) in [
        (0x200, "mov eax,[000000250]", "mov eax,[000000250]"),
        (0x205, "mov eax,[.00022000]", "mov eax,[.00022000]"),
        // The field has the number that the file stores.
        (0x20a, "mov eax,[000000254]", "mov eax,[.00020014]"),
        (0x20f, "jmp d,[000000260]", "jmp d,[.00000000]"),
    ] {
        let mut editor = Editor::new(Document::new(MemorySource::new(lx())), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(FileOffset::new(at))).unwrap();
        editor.dispatch(Command::ToggleFileOffsets).unwrap();
        assert!(row(&mut editor).starts_with(shown), "{}", row(&mut editor));
        editor.dispatch(Command::BeginEdit).unwrap();
        assert_eq!(row(&mut editor), shown);
        let site = editor.assembly_site().unwrap().1;
        let text = site.text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(text, field);
        assert_eq!(first(&mut editor, &site.text), hex(site.bytes()));
    }
}

/// A decoder of `JP 0x206`, which tells the parts of its text or not.
struct Jumps {
    architectures: Vec<ContributedArchitecture>,
    parts: bool,
}

impl Decoders for Jumps {
    fn architectures(&self) -> &[ContributedArchitecture] {
        &self.architectures
    }

    fn decode(&self, request: &DecodeRequest<'_>) -> Result<Vec<ContributedInstruction>, String> {
        let span = |start, end, role| OperandSpan { start, end, role };
        let one = |_: &u8| ContributedInstruction {
            length: 1,
            status: ContributedStatus::Decoded,
            text: "JP 0x206".into(),
            delay_slot: None,
            operands: if self.parts {
                vec![
                    span(0, 2, OperandRole::Mnemonic),
                    span(3, 8, OperandRole::Address),
                ]
            } else {
                Vec::new()
            },
            targets: vec![StaticTarget {
                kind: TargetKind::Jump,
                address: VirtualAddress::new(0x206),
                odd: false,
            }],
        };
        Ok(request.bytes.iter().take(request.count).map(one).collect())
    }
}

/// A decoder with short addresses keeps its own notation beside file offsets,
/// with and without the parts of its text (#1510).
#[test]
fn a_plugin_with_short_addresses_keeps_the_text_of_its_rows() {
    let name = ContributedName::parse_architecture("toy.jumps").unwrap();
    for (address_bits, parts, expected) in [
        (16, true, "JP 0x206 --\u{2193}1"),
        (16, false, "JP 0x206 --\u{2193}1"),
        (32, true, "JP 000001006 --\u{2193}1"),
        (32, false, "JP 0x1006 --\u{2193}1"),
    ] {
        let architectures = vec![ContributedArchitecture {
            index: 0,
            version: 2,
            name,
            title: "Jumps".into(),
            longest: 1,
            alignment: 1,
            address_bits,
            profiles: Vec::new(),
            machines: Vec::new(),
            odd: Vec::new(),
            elf_code: None,
            bundle: None,
            context: None,
            config: None,
            unit: 1,
            pointer_unit: 1,
            even: None,
        }];
        let source = MemorySource::new(vec![0; 16]);
        let mut editor = Editor::new(Document::new(source), false);
        editor.set_decoders(Some(Arc::new(Jumps {
            architectures,
            parts,
        })));
        for command in [
            Command::SetRawBase(VirtualAddress::new(0x200)),
            Command::SetDecodeMode(Some(DecodeMode::Contributed(name))),
            Command::SetMode(ViewMode::Code),
            Command::SetDisplayBase(DisplayBaseRequest::Add(0x1000)),
        ] {
            editor.dispatch(command).unwrap();
        }
        assert_eq!(row(&mut editor), expected, "{address_bits} {parts}");
    }
}
