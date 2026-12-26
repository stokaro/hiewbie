//! Where the operands and branches of an object file lead in special cases:
//! sections that start at any file offset, incomplete files and old formats.

use super::*;
use crate::ReferenceDomain;
use crate::coff_objects::{CoffRelocation, CoffSection};
use crate::formats::Endian;
use crate::instructions::DecodeStatus;
use crate::search::{InstructionSearchStep, SearchProgress};

const COFF_CLASS_STATIC: u8 = 3;

/// A COFF object whose code follows `filled` bytes of data, and where it starts.
fn behind_data(
    machine: u16,
    filled: usize,
    code: &[u8],
    relocations: &[CoffRelocation],
) -> (Vec<u8>, u64) {
    let data = CoffSection {
        flags: DATA,
        ..code_section(b".data", &[0; 3][..filled], &[])
    };
    let image = coff_object(
        machine,
        false,
        &[data, code_section(b".text", code, relocations)],
        &[
            external_symbol(b"Start", 2, 0),
            external_symbol(b"Far", 0, 0),
        ],
    );
    (image, first_section(false, 2) + filled as u64)
}

fn halves(halves: &[u16]) -> Vec<u8> {
    halves.iter().flat_map(|half| half.to_le_bytes()).collect()
}

/// #1353: the linker aligns the section, so a constant is a whole number of
/// words behind the start of the section.
#[test]
fn a_literal_counts_from_the_start_of_the_section() {
    // adr r0,10; ldr r1,[10]; vldr d0,[10]; bx lr; and the constant at 10.
    let thumb = [
        halves(&[
            0xa003, 0x4903, 0xed9f, 0x0b02, 0x4770, 0xbf00, 0xbf00, 0xbf00,
        ]),
        vec![0; 8],
    ]
    .concat();
    let arm = words(&[
        0xe28f_0008,
        0xe59f_1004,
        0xed9f_0b00,
        0xe12f_ff1e,
        0x1111_1111,
        0x2222_2222,
    ]);
    for (machine, code, sites) in [(0x1c4, &thumb, [0, 2, 4]), (0x1c0, &arm, [0, 4, 8])] {
        for filled in [0, 1, 2, 3] {
            let (image, start) = behind_data(machine, filled, code, &[]);
            assert_eq!(start % 4, filled as u64);
            let mut editor = open(image.clone(), start);
            let constant = start + 0x10;
            let rows = editor.code_rows(3).unwrap();
            for (row, site) in rows.iter().zip(sites) {
                assert_eq!(row.offset.get(), start + site);
                assert_eq!(row.instruction.status, DecodeStatus::Decoded);
                let shown = row.instruction.address_operand.unwrap().address();
                let text = &row.instruction.text;
                assert_eq!(shown.get(), constant, "{start:X} {text}");
            }
            // The assembler counts in the same way.
            for (site, source) in [
                (sites[0], format!("adr r0, 0x{constant:x}")),
                (sites[1], format!("ldr r1, [0x{constant:x}]")),
                (sites[2], format!("vldr d0, [0x{constant:x}]")),
            ] {
                let mut editor = open(image.clone(), start);
                editor.dispatch(Command::BeginEdit).unwrap();
                let bytes = typed(&mut editor, start + site, &source).unwrap();
                let at = site as usize;
                assert_eq!(bytes, code[at..at + bytes.len()], "{start:X} {source}");
            }
        }
    }
}

/// #1353, #1354: a Thumb `blx` counts from a word of the section, and an ARM
/// one from its program counter although it leads to Thumb code.
#[test]
fn a_blx_of_a_coff_object_follows_its_relocation() {
    // nop; blx Start; blx Far; nop
    let thumb = halves(&[0xbf00, 0xf000, 0xe800, 0xf000, 0xe800, 0xbf00]);
    // blx Far; blx Start; bl Start+4
    let arm = words(&[0xfa00_0000, 0xfa00_0000, 0xeb00_0001]);
    for filled in [0, 1, 2, 3] {
        let relocations = [(2, 0, 0x15), (6, 1, 0x15)];
        let (image, start) = behind_data(0x1c4, filled, &thumb, &relocations);
        let mut editor = open(image, start);
        assert_eq!(
            branches(&mut editor, 3),
            [Key(1, start), Name("Far")],
            "{start:X}"
        );
        assert_eq!(found(&mut editor, start), [start + 2]);
        let relocations = [(0, 1, 8), (4, 0, 8), (8, 0, 3)];
        let (image, start) = behind_data(0x1c0, filled, &arm, &relocations);
        let mut editor = open(image, start);
        assert_eq!(
            branches(&mut editor, 3),
            [Name("Far"), Key(1, start), Key(2, start + 4)],
            "{start:X}"
        );
        let rows = editor.code_rows(2).unwrap();
        let target = rows[1].instruction.direct_branch.unwrap();
        assert_eq!(target.mode, DecodeMode::Thumb);
    }
}

/// #1376: the code of `nasm -f coff`. A field counts from the address of the
/// next instruction in its section and includes the value of the symbol.
#[test]
fn a_djgpp_branch_holds_the_place_of_its_target() {
    const DJGPP_CODE: u32 = 0x20;
    let first = [
        0xe8, 0xfb, 0xff, 0xff, 0xff, 0xe9, 0xf6, 0xff, 0xff, 0xff, 0x90, 0x90, 0x90, 0x90, 0x90,
        0x90, 0xc3,
    ];
    // An object can give the second section an address, which the fields and
    // the relocations then include.
    for address in [0_u32, 0x200] {
        let mut second = vec![0x90];
        for (target, own) in [(0, false), (0x10, false), (1, true), (0, false), (8, false)] {
            second.push(0xe8);
            let place = second.len() as i32 + 4;
            let from = if own { 0 } else { address as i32 };
            second.extend((target - place - from).to_le_bytes());
        }
        let calls = [(address + 2, 0, 0x14), (address + 7, 2, 0x14)];
        let far = [(address + 0x11, 1, 0x14), (address + 0x16, 1, 0x14)];
        let code = |name, data, relocations| CoffSection {
            flags: DJGPP_CODE,
            ..code_section(name, data, relocations)
        };
        let mut image = coff_object(
            0x14c,
            false,
            &[
                code(b".text", &first, &[(1, 1, 0x14), (6, 1, 0x14)]),
                code(b".text2", &second, &[calls, far].concat()),
            ],
            &[
                CoffSymbol {
                    name: b".text",
                    value: 0,
                    section: 1,
                    kind: 0,
                    class: COFF_CLASS_STATIC,
                },
                external_symbol(b"puts", 0, 0),
                external_symbol(b"done", 1, 0x10),
            ],
        );
        // The address in the header of the second section.
        let field = 20 + 40 + 12;
        image[field..field + 4].copy_from_slice(&address.to_le_bytes());
        let start = first_section(false, 2);
        let other = start + first.len() as u64;
        let mut editor = open(image, start);
        assert_eq!(branches(&mut editor, 2), [Name("puts"), Name("puts")]);
        editor
            .dispatch(Command::Goto(FileOffset::new(other)))
            .unwrap();
        assert_eq!(
            branches(&mut editor, 6),
            [
                Key(1, start),
                Key(2, start + 0x10),
                Key(3, other + 1),
                Name("puts"),
                Name("puts+8"),
            ],
            "{address:X}"
        );
        follow(&mut editor, 6);
        assert_eq!(found(&mut editor, start + 0x10), [other + 6]);
        assert_eq!(found(&mut editor, start), [other + 1]);
    }
}

/// #1431: `bits 16` code of `nasm -f elf32` behind a large section.
#[test]
fn a_branch_of_16_bit_code_is_a_distance_at_every_file_offset() {
    // call ext; call near; jmps near; nop; near: ret
    let code = [0xe8, 0xfe, 0xff, 0xe8, 0x03, 0, 0xeb, 0x01, 0x90, 0xc3];
    let relocation = Relocation {
        section: 1,
        site: 1,
        kind: 21,
        symbol: 1,
        addend: None,
    };
    for size in [0x10, 0xffb8, 0x1_0000, 0x2_1234] {
        let data = vec![0; size];
        let image = linked_object(
            object(3, false),
            &[section(".data", &data), section(".text", &code)],
            &[relocation],
            &[symbol(b"ext", 0x10, 0, 0)],
        );
        let start = FIRST_SECTION + size as u64;
        let mut editor = open(image, start);
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_16)))
            .unwrap();
        let near = start + 9;
        assert_eq!(
            branches(&mut editor, 5),
            [Name("ext"), Key(1, near), Key(1, near)],
            "{size:X}"
        );
        follow(&mut editor, 5);
        let rows = editor.code_rows(3).unwrap();
        assert!(rows[1].instruction.text.ends_with(&format!("{near:x}")));
        assert_eq!(found(&mut editor, near), [start + 3, start + 6]);
    }
}

/// The object with its section headers in front of the second section, as NASM
/// writes them.
fn headers_first(image: &[u8]) -> (Vec<u8>, u64) {
    let table = u64::from_le_bytes(image[40..48].try_into().unwrap()) as usize;
    let field = table + 2 * 64 + 24;
    let place = |at: usize| u64::from_le_bytes(image[at..at + 8].try_into().unwrap());
    let (offset, size) = (place(field) as usize, place(field + 8) as usize);
    let mut moved = image.to_vec();
    let start = moved.len() as u64;
    moved.extend(&image[offset..offset + size]);
    moved[field..field + 8].copy_from_slice(&start.to_le_bytes());
    (moved, start)
}

/// #1431: the target is behind the end of an incomplete file.
#[test]
fn a_branch_behind_the_end_of_the_file_has_no_key() {
    let (whole, second) = headers_first(&x86_object(true, true));
    let mut editor = open(whole.clone(), FIRST_SECTION);
    assert_eq!(
        branches(&mut editor, 4)[1..],
        [Key(1, second), Key(2, second + 1)]
    );
    let mut cut = whole;
    cut.truncate(second as usize + 1);
    let mut editor = open(cut, FIRST_SECTION);
    let shown = branches(&mut editor, 4);
    // The mark stands behind the address from the bytes.
    assert!(matches!(shown[1..], [Key(1, place), Mark(_)] if place == second));
    assert!(editor.dispatch(Command::FollowBranch(2)).is_err());
}

/// #1431: a compressed section takes two of the records that the program
/// keeps, so the list of sections ends before its usual limit.
#[test]
fn a_cut_list_of_sections_marks_the_branches() {
    const SHF_COMPRESSED: u64 = 0x800;
    let image = x86_object(true, true);
    let table = u64::from_le_bytes(image[40..48].try_into().unwrap()) as usize;
    let count = usize::from(u16::from_le_bytes([image[60], image[61]]));
    let old: Vec<&[u8]> = image[table..table + 64 * count].chunks(64).collect();
    let header = |flags: u64, place: (u64, u64)| {
        let mut header = [0; 64];
        header[4] = 1;
        for (at, value) in [(8, flags), (24, place.0), (32, place.1)] {
            header[at..at + 8].copy_from_slice(&value.to_le_bytes());
        }
        header
    };
    for (compressed, fillers, known) in
        [(true, 10, true), (true, 4090, false), (false, 4100, false)]
    {
        let mut bytes = image.clone();
        // ELFCOMPRESS_ZLIB, an uncompressed size of 0 and no data.
        let packed = bytes.len() as u64;
        bytes.extend([1_u64, 0, 1].iter().flat_map(|value| value.to_le_bytes()));
        bytes.extend([0x78, 0x9c, 3, 0, 0, 0, 0, 1]);
        let mut headers: Vec<Vec<u8>> = old.iter().map(|header| header.to_vec()).collect();
        // The relocations of the first section go to the end of the list.
        let relocations = std::mem::replace(&mut headers[3], header(0, (0x40, 0)).to_vec());
        if compressed {
            headers.push(header(SHF_COMPRESSED, (packed, 32)).to_vec());
        }
        headers.extend(std::iter::repeat_n(header(0, (0x40, 0)).to_vec(), fillers));
        headers.push(relocations);
        let start = bytes.len() as u64;
        bytes[40..48].copy_from_slice(&start.to_le_bytes());
        bytes[60..62].copy_from_slice(&(headers.len() as u16).to_le_bytes());
        bytes.extend(headers.concat());
        let mut editor = open(bytes, FIRST_SECTION);
        let shown = branches(&mut editor, 7);
        let marks = shown
            .iter()
            .filter(|shown| matches!(shown, Mark(_)))
            .count();
        assert_eq!(marks, if known { 1 } else { 5 }, "{fillers} {shown:?}");
        let second = FIRST_SECTION + 27;
        assert_eq!(search(&mut editor, second).1, known, "{fillers}");
    }
}

/// #1362: the bytes of a Mach-O branch can hold an address without a section.
#[test]
fn a_macho_branch_without_a_byte_in_the_file_is_marked() {
    // bl 1000, bl 8, ret
    let code = words(&[0x9400_0400, 0x9400_0001, 0xd65f_03c0]);
    let image = macho::macho_object(0x0100_000c, [&code, &[]], [&[], &[]], &[]);
    let start = 32 + 72 + 2 * 80 + 24;
    let mut editor = open(image, start);
    assert_eq!(branches(&mut editor, 3), [Mark(0x1000), Key(1, 8)]);
    assert!(editor.dispatch(Command::FollowBranch(2)).is_err());
}

/// A 32-bit Mach-O object with one section at address 0. A symbol has a name,
/// a type, a section and a value.
fn macho32(
    machine: u32,
    code: &[u8],
    relocations: &[[u32; 2]],
    symbols: &[(&[u8], u8, u8, u32)],
) -> (Vec<u8>, u64) {
    const COMMANDS: u32 = 56 + 68 + 24;
    let start = 28 + COMMANDS;
    let size = code.len() as u32;
    let table = start + size;
    let symbol_table = table + 8 * relocations.len() as u32;
    let strings = symbol_table + 12 * symbols.len() as u32;
    let mut text = vec![0];
    let mut entries = Vec::new();
    for &(name, kind, section, value) in symbols {
        entries.extend((text.len() as u32).to_le_bytes());
        entries.extend([kind, section, 0, 0]);
        entries.extend(value.to_le_bytes());
        text.extend(name);
        text.push(0);
    }
    let mut image = words(&[0xfeed_face, machine, 0, 1, 2, COMMANDS, 0]);
    image.extend(words(&[1, 56 + 68]));
    image.extend([0; 16]);
    image.extend(words(&[0, size, start, size, 7, 7, 1, 0]));
    image.extend(b"__text\0\0\0\0\0\0\0\0\0\0__TEXT\0\0\0\0\0\0\0\0\0\0");
    let count = relocations.len() as u32;
    image.extend(words(&[0, size, start, 0, table, count, 0x8000_0400, 0, 0]));
    let length = text.len() as u32;
    let count = symbols.len() as u32;
    image.extend(words(&[2, 24, symbol_table, count, strings, length]));
    image.extend(code);
    image.extend(words(&relocations.concat()));
    image.extend(entries);
    image.extend(text);
    (image, start.into())
}

/// #1452: the second half of a pair holds a part of the value in place of an
/// address, which can be the offset of a call.
#[test]
fn the_second_half_of_a_macho_relocation_changes_no_branch() {
    // A relative branch of a type with four bytes and a symbol.
    let branch = |kind: u32, symbol: u32| kind << 28 | 0x0d00_0000 | symbol;
    let symbols: [(&[u8], u8, u8, u32); 2] = [(b"_far", 1, 0, 0), (b"_near", 0x0f, 1, 12)];
    // movw r0,#8; movt r0,#0; bl _far; bl _near. A branch field counts from
    // the instruction to address zero.
    let arm = words(&[0xe300_0008, 0xe340_0000, 0xebff_fffc, 0xebff_fffb]);
    let arm_links = [
        [12, branch(5, 1)],
        [8, branch(5, 0)],
        // ARM_RELOC_HALF of `movt`, and the low half of its value.
        [4, 0x8600_0001],
        [8, 0x16ff_ffff],
    ];
    let (image, start) = macho32(12, &arm, &arm_links, &symbols);
    let mut editor = open(image, start);
    assert_eq!(branches(&mut editor, 4), [Name("_far"), Key(1, 12)]);
    assert_eq!(found(&mut editor, start + 12), [start + 12]);
    // call _far; call _near; mov eax,_near-_far
    let mut x86 = vec![0xe8];
    x86.extend((-5_i32).to_le_bytes());
    x86.push(0xe8);
    x86.extend((-10_i32).to_le_bytes());
    x86.extend([0xb8, 12, 0, 0, 0, 0xc3]);
    let x86_links = [
        // A scattered GENERIC_RELOC_SECTDIFF, and its pair with the address 0.
        [0xa200_000b, 12],
        [0xa100_0000, 0],
        [6, branch(0, 1)],
        [1, branch(0, 0)],
    ];
    let (image, start) = macho32(7, &x86, &x86_links, &symbols);
    let mut editor = open(image, start);
    assert_eq!(branches(&mut editor, 3), [Name("_far"), Key(1, 12)]);
}

/// #1374: only FFFFh and FFFEh are negative section numbers.
#[test]
fn a_symbol_can_be_in_a_section_with_a_high_number() {
    let code = [0xe8, 0, 0, 0, 0, 0xc3];
    let mut sections = vec![code_section(b".text", &code, &[(1, 0, 4)])];
    sections.resize(32_768, code_section(b".text", &code[5..], &[]));
    let symbols = [
        external_symbol(b"last", 32_768_u16 as i16, 0),
        external_symbol(b"value", -1, 0x40),
        external_symbol(b"debug", -2, 0),
    ];
    let image = coff_object(0x8664, false, &sections, &symbols);
    let start = first_section(false, sections.len());
    let mut editor = open(image, start);
    // The number is valid, but the list of sections ends before it.
    assert!(matches!(branches(&mut editor, 1)[..], [Mark(_)]));
    editor.refresh_symbols();
    let table = editor.symbols().unwrap();
    let detail = |index: usize| table.entries[index].detail.as_str();
    let last = "; section 32768 + 0x0; the section is not listed";
    assert!(detail(0).ends_with(last), "{}", detail(0));
    let value = "; absolute value 0x40; no image target";
    assert!(detail(1).ends_with(value), "{}", detail(1));
    assert!(detail(2).ends_with("; debug-only symbol"), "{}", detail(2));
}

/// #1375: the header of `.bss` holds only a size.
#[test]
fn the_lines_of_a_coff_object_give_the_size_of_zero_data() {
    let sections = [
        code_section(b".text", &[0xc3], &[]),
        CoffSection {
            size: 4096,
            flags: ZERO_DATA,
            ..code_section(b".bss", &[], &[])
        },
    ];
    let image = coff_object(0x8664, false, &sections, &[external_symbol(b"a", 1, 0)]);
    let start = first_section(false, 2);
    let mut editor = open(image, start);
    let lines = editor.image_lines(FileOffset::new(0));
    let sections: Vec<_> = lines
        .lines()
        .filter(|line| line.starts_with("section "))
        .collect();
    assert_eq!(
        sections,
        [
            format!("section {start} 1 - 1 .text"),
            "section 0 0 - 4096 .bss".to_owned(),
        ]
    );
}

/// The file offsets of the rows that a mask finds.
fn masked(editor: &mut Editor<MemorySource>, query: &str) -> Vec<u64> {
    let mode = editor.code_rows(1).unwrap()[0].mode.unwrap();
    let request = editor
        .instruction_pattern_request(query, mode, InstructionSearchStep::Command)
        .unwrap();
    let document = editor.document();
    let mut stream = crate::SearchStream::new(request, document.len(), document.generation());
    let mut hits = Vec::new();
    loop {
        match stream.step(editor.document_mut(), 4096).unwrap() {
            SearchProgress::Found(start) => hits.push(start.get()),
            SearchProgress::NotFound => return hits,
            _ => {}
        }
    }
}

/// #1429: a mask sees the target, the key and the name of the row.
#[test]
fn a_mask_finds_a_branch_by_the_target_in_its_row() {
    let branch = |index: u32| 0x2d00_0000 | index;
    let symbols: [(&[u8], u8, u8, u64); 2] = [(b"_ext", 1, 0, 0), (b"_g", 0x0f, 2, 0x10)];
    // call _g; call _ext; ret, and _g: ret
    let mut x86 = vec![0xe8, 0, 0, 0, 0, 0xe8, 0, 0, 0, 0, 0xc3];
    x86.resize(16, 0x90);
    let links = [[6, branch(0)], [1, branch(1)]];
    let image = macho::macho_object(0x0100_0007, [&x86, &[0xc3]], [&links, &[]], &symbols);
    let start = 32 + 72 + 2 * 80 + 24;
    let mut editor = open(image, start);
    for (query, expected) in [
        ("call*.*10*", vec![start]),
        ("call*--?1", vec![start]),
        ("call _ex*", vec![start + 5]),
        ("call*05*", vec![]),
        ("call*0A*", vec![]),
    ] {
        assert_eq!(masked(&mut editor, query), expected, "{query}");
    }

    let a64 = words(&[0x9400_0000, 0x9400_0000, 0xd65f_03c0, 0xd503_201f]);
    let links = [[4, branch(0)], [0, branch(1)]];
    let other = words(&[0xd65f_03c0]);
    let image = macho::macho_object(0x0100_000c, [&a64, &other], [&links, &[]], &symbols);
    let mut editor = open(image, start);
    for (query, expected) in [
        ("bl 0x10*", vec![start]),
        ("bl _ex*", vec![start + 4]),
        ("bl 0x4*", vec![]),
        ("bl 0x0*", vec![]),
    ] {
        assert_eq!(masked(&mut editor, query), expected, "{query}");
    }

    // The rows of an ELF object have file offsets without a dot.
    let mut editor = open(x86_object(true, true), FIRST_SECTION);
    let second = FIRST_SECTION + 27;
    let key = format!("call 0{second:08X} --?1");
    for (query, expected) in [
        (key.as_str(), vec![FIRST_SECTION + 6]),
        ("call print*", vec![FIRST_SECTION + 1]),
        ("jmp print*+10", vec![FIRST_SECTION + 16]),
        ("call* --X", vec![FIRST_SECTION + 21]),
    ] {
        assert_eq!(masked(&mut editor, query), expected, "{query}");
    }
}

/// #1430: only branches lead to a file offset.
#[test]
fn a_reference_list_of_an_object_file_names_file_offsets_and_branches() {
    let thumb = halves(&[0x4800, 0x4770, 0, 0]);
    let (coff, coff_start) = behind_data(0x1c4, 2, &thumb, &[]);
    let arm = words(&[0xe59f_0000, 0xe12f_ff1e, 0]);
    for (image, target) in [
        (x86_object(true, true), FIRST_SECTION + 27),
        (
            elf_object(object(40, false), &[section(".text", &arm)]),
            FIRST_SECTION + 8,
        ),
        (coff, coff_start + 4),
    ] {
        let mut editor = open(image, FIRST_SECTION);
        let _ = found(&mut editor, target);
        let query = editor.reference_list().unwrap().query();
        assert_eq!(query.domain, ReferenceDomain::Object);
        assert_eq!(query.destination_label(), format!("file offset {target:X}"));
        assert_eq!(query.classes(), "Branch");
        assert_ne!(query.instruction_starts(), "");
        assert_eq!(query.endian, Endian::Little);
    }
    // A Mach-O object has addresses of its own.
    let image = macho::macho_object(0x0100_0007, [&[0xc3], &[0xc3]], [&[], &[]], &[]);
    let start = 32 + 72 + 2 * 80 + 24;
    let mut editor = open(image, start);
    let _ = found(&mut editor, start);
    let query = editor.reference_list().unwrap().query();
    assert_eq!(query.domain, ReferenceDomain::Preferred);
}
