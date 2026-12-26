//! Branches in rows without a virtual address, and those that a linker has not
//! processed. The targets are those of `ld.lld` for the same code, linked with
//! the file offsets of its sections as addresses.

use std::cell::Cell;
use std::io;
use std::ops::Range;
use std::rc::Rc;

use crate::coff_objects::{
    CODE, CoffRelocation, CoffSection, CoffSymbol, DATA, ZERO_DATA, code_section, coff_object,
    external_symbol, first_section,
};
use crate::formats::VirtualAddress;
use crate::instructions::DecodeMode;
use crate::isa_images as images;
use crate::object_images::{
    FIRST_SECTION, Object, Relocation, Section, Symbol, elf_object, linked_object,
};
use crate::{
    AssemblyPadding, AssemblySpan, ByteSource, Command, Document, Editor, FileOffset, MemorySource,
    ReferenceListProgress, ViewMode,
};

#[path = "../../../../tests/fixtures/macho_objects.rs"]
mod macho;

#[path = "object_places_tests.rs"]
mod places;

fn open(bytes: Vec<u8>, at: u64) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::Goto(FileOffset::new(at))).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
}

/// What a branch shows: its number and target, a name, or the mark `X`.
#[derive(Debug, Eq, PartialEq)]
enum Shown {
    Key(usize, u64),
    Name(&'static str),
    Mark(u64),
}

use Shown::{Key, Mark, Name};

fn branches(editor: &mut Editor<MemorySource>, rows: usize) -> Vec<Shown> {
    let rows = editor.code_rows(rows).unwrap();
    rows.iter()
        .filter_map(|row| {
            let target = row.instruction.direct_branch?.address.get();
            assert_eq!(row.branch_number.is_none(), row.branch_outside_file);
            Some(match (row.branch_number, &row.external_branch) {
                (Some(number), None) => Key(number, target),
                (None, Some(name)) => {
                    let text = row.linked_text();
                    assert!(text.ends_with(&**name), "{text}");
                    Name(name.to_string().leak())
                }
                (None, None) => Mark(target),
                (Some(_), Some(_)) => panic!("{row:?}"),
            })
        })
        .collect()
}

/// Follow each key of the first `rows` rows and return.
fn follow(editor: &mut Editor<MemorySource>, rows: usize) {
    let start = editor.cursor();
    for shown in branches(editor, rows) {
        if let Key(number, target) = shown {
            editor.dispatch(Command::FollowBranch(number)).unwrap();
            let offset = match editor.executable() {
                Some(image) if !image.regions.is_empty() => {
                    image.va_to_file(VirtualAddress::new(target)).unwrap()
                }
                _ => FileOffset::new(target),
            };
            assert_eq!((editor.cursor(), editor.mode()), (offset, ViewMode::Code));
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(editor.cursor(), start);
            let _ = editor.code_rows(rows).unwrap();
        }
    }
}

const fn object(machine: u16, wide: bool) -> Object {
    Object {
        machine,
        wide,
        big: false,
        flags: if machine == 40 { 0x0500_0000 } else { 0 },
    }
}

const fn section<'a>(name: &'a str, code: &'a [u8]) -> Section<'a> {
    Section {
        name,
        code,
        relocated: &[],
    }
}

const fn symbol(name: &[u8], kind: u8, section: u16, value: u64) -> Symbol<'_> {
    Symbol {
        name,
        kind,
        other: 0,
        section,
        value,
    }
}

const FUNCTION: u8 = 0x12;
const LOCAL_SECTION: u8 = 0x03;

fn words(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

#[test]
fn a_branch_without_a_relocation_stays_in_its_section() {
    // jmp 48, call 4C, nop, jnz 42, xor eax,eax, jz FFFFFF56, ret
    let x86 = [
        0xeb, 0x06, 0xe8, 0x05, 0, 0, 0, 0x90, 0x75, 0xf8, 0x31, 0xc0, 0x0f, 0x84, 0x04, 0xff,
        0xff, 0xff, 0xc3,
    ];
    let arm = words(&[0xea00_0001, 0xeb00_0002, 0x1aff_fffc, 0xe12f_ff1e]);
    let x86_targets = |low: u64| vec![Key(1, 0x48), Key(2, 0x4c), Key(3, 0x42), Mark(low)];
    for (machine, wide, code, mode, targets) in [
        (
            62,
            true,
            &x86[..],
            DecodeMode::X86_64,
            x86_targets(0xffff_ffff_ffff_ff56),
        ),
        (
            3,
            false,
            &x86[..],
            DecodeMode::X86_32,
            x86_targets(0xffff_ff56),
        ),
        (
            40,
            false,
            &arm[..],
            DecodeMode::Arm,
            // The second one leads behind the last instruction.
            vec![Key(1, 0x4c), Mark(0x54), Key(2, 0x40)],
        ),
    ] {
        let mut editor = open(
            elf_object(object(machine, wide), &[section(".text", code)]),
            FIRST_SECTION,
        );
        let count = targets.len() + usize::from(machine != 40) * 3;
        assert_eq!(branches(&mut editor, count), targets, "{mode}");
        assert_eq!(editor.decode_context().mode, Some(mode));
        follow(&mut editor, count);
        assert!(editor.dispatch(Command::FollowBranch(4)).is_err());
        assert_eq!(editor.cursor().get(), FIRST_SECTION);
    }
}

/// `nop`, a call of another file, two of the second section, a jump to the
/// other file, a call with an unknown relocation and `ret`. The second section
/// jumps back to the `nop`.
fn x86_object(wide: bool, explicit: bool) -> Vec<u8> {
    let field = if explicit { 0_i32 } else { -4 };
    let mut first = vec![0x90];
    let mut sites = Vec::new();
    for (opcode, added) in [(0xe8, 0), (0xe8, 0), (0xe8, 1), (0xe9, 0x10), (0xe8, 0)] {
        first.push(opcode);
        sites.push(first.len() as u64);
        first.extend((if explicit { 0 } else { field + added }).to_le_bytes());
    }
    first.push(0xc3);
    let mut second = vec![0x90, 0xc3, 0xe9];
    second.extend(field.to_le_bytes());
    let entry = |section, site, kind, symbol, addend| Relocation {
        section,
        site,
        kind,
        symbol,
        addend: explicit.then_some(addend),
    };
    linked_object(
        object(if wide { 62 } else { 3 }, wide),
        &[section(".text", &first), section(".text.other", &second)],
        &[
            // The order of the table does not matter.
            entry(0, sites[4], 0x2a, 1, -4),
            entry(0, sites[0], 4, 1, -4),
            entry(0, sites[1], 4, 2, -4),
            entry(0, sites[2], 2, 2, -3),
            entry(0, sites[3], 4, 1, 12),
            entry(1, 3, 2, 3, -4),
        ],
        &[
            symbol(b"print\x01f", 0x10, 0, 0),
            symbol(b"other", FUNCTION, 2, 0),
            symbol(b"", LOCAL_SECTION, 1, 0),
        ],
    )
}

#[test]
fn a_relocation_gives_the_target_of_a_branch() {
    let second = FIRST_SECTION + 27;
    for (wide, explicit) in [(true, true), (false, false), (true, false)] {
        let mut editor = open(x86_object(wide, explicit), FIRST_SECTION);
        let shown = branches(&mut editor, 7);
        assert_eq!(
            shown[..4],
            [
                Name("print\\x01f"),
                Key(1, second),
                Key(2, second + 1),
                Name("print\\x01f+10"),
            ]
        );
        assert!(matches!(shown[4], Mark(_)), "{shown:?}");
        follow(&mut editor, 7);
        let rows = editor.code_rows(3).unwrap();
        let digits = if wide { 16 } else { 8 };
        assert_eq!(
            rows[2].instruction.text,
            format!("call 0x{second:0digits$x}")
        );
        editor
            .dispatch(Command::Goto(FileOffset::new(second + 2)))
            .unwrap();
        assert_eq!(branches(&mut editor, 1), [Key(1, FIRST_SECTION)]);
    }
}

/// The file offsets of the instructions that F6 lists for `target`.
fn found(editor: &mut Editor<MemorySource>, target: u64) -> Vec<u64> {
    let (hits, complete) = search(editor, target);
    assert!(complete);
    hits
}

/// The same, and whether the search says that it checked everything.
fn search(editor: &mut Editor<MemorySource>, target: u64) -> (Vec<u64>, bool) {
    editor
        .dispatch(Command::Goto(FileOffset::new(target)))
        .unwrap();
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: None,
        })
        .unwrap();
    while editor.step_reference_list(16).unwrap() == ReferenceListProgress::Scanning {}
    let list = editor.reference_list().unwrap();
    let hits = list.hits().iter();
    (
        hits.map(|hit| hit.source.offset.get()).collect(),
        list.incomplete_reason().is_none(),
    )
}

#[test]
fn a_reference_search_follows_relocations() {
    let second = FIRST_SECTION + 27;
    for (wide, explicit) in [(true, true), (false, false)] {
        let image = x86_object(wide, explicit);
        for (target, expected) in [
            (second, vec![FIRST_SECTION + 6]),
            (second + 1, vec![FIRST_SECTION + 11]),
            (FIRST_SECTION, vec![second + 2]),
            // The bytes alone lead here.
            (FIRST_SECTION + 6, vec![]),
        ] {
            let mut editor = open(image.clone(), FIRST_SECTION);
            assert_eq!(found(&mut editor, target), expected, "{target:X}");
        }
    }
}

#[test]
fn arm_calls_change_the_state_that_the_symbol_has() {
    // bl thumb, bl far, bx lr. Thumb: bl arm, blx arm, nop, blx arm, bx lr
    let arm = words(&[0xebff_fffe, 0xebff_fffe, 0xe12f_ff1e]);
    let thumb: Vec<u8> = [
        0xf7ff_u16, 0xfffe, 0xf7ff, 0xeffe, 0xbf00, 0xf7ff, 0xeffe, 0x4770,
    ]
    .into_iter()
    .flat_map(u16::to_le_bytes)
    .collect();
    let entry = |section, site, kind, symbol| Relocation {
        section,
        site,
        kind,
        symbol,
        addend: None,
    };
    let image = linked_object(
        object(40, false),
        &[section(".text", &arm), section(".text.thumb", &thumb)],
        &[
            entry(0, 0, 28, 1),
            entry(0, 4, 28, 3),
            entry(1, 0, 10, 2),
            entry(1, 4, 10, 2),
            entry(1, 10, 10, 2),
        ],
        &[
            symbol(b"thumb", FUNCTION, 2, 1),
            symbol(b"arm", FUNCTION, 1, 0),
            symbol(b"far", 0x10, 0, 0),
            symbol(b"$a", 0, 1, 0),
            symbol(b"$t", 0, 2, 0),
        ],
    );
    let second = FIRST_SECTION + 12;
    let mut editor = open(image, FIRST_SECTION);
    assert_eq!(branches(&mut editor, 3), [Key(1, second), Name("far")]);
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor().get(), second);
    let rows = editor.code_rows(5).unwrap();
    let modes: Vec<_> = rows.iter().map(|row| row.mode).collect();
    assert_eq!(modes, [Some(DecodeMode::Thumb); 5]);
    let targets: Vec<_> = rows
        .iter()
        .filter_map(|row| row.instruction.direct_branch)
        .map(|target| (target.address.get(), target.mode))
        .collect();
    assert_eq!(targets, [(FIRST_SECTION, DecodeMode::Arm); 3]);
}

#[test]
fn aarch64_branches_of_every_range_follow_relocations() {
    // bl far, b.ne other, tbz x3,#4,other, b other, ret; nop, ret
    let code = words(&[
        0x9400_0000,
        0x5400_0001,
        0x3620_0003,
        0x1400_0000,
        0xd65f_03c0,
    ]);
    let entry = |site, kind, symbol, addend| Relocation {
        section: 0,
        site,
        kind,
        symbol,
        addend: Some(addend),
    };
    let other = words(&[0xd503_201f, 0xd65f_03c0]);
    let image = linked_object(
        object(183, true),
        &[section(".text", &code), section(".text.other", &other)],
        &[
            entry(0, 283, 1, 0),
            entry(4, 280, 2, 0),
            entry(8, 279, 2, 4),
            entry(12, 282, 2, 0),
        ],
        &[symbol(b"far", 0x10, 0, 0), symbol(b"other", FUNCTION, 2, 0)],
    );
    let second = FIRST_SECTION + 20;
    let mut editor = open(image, FIRST_SECTION);
    assert_eq!(
        branches(&mut editor, 5),
        [
            Name("far"),
            Key(1, second),
            Key(2, second + 4),
            Key(1, second)
        ]
    );
    follow(&mut editor, 5);
    // The bit number keeps its value.
    let rows = editor.code_rows(3).unwrap();
    assert_eq!(rows[2].instruction.text, "tbz w3, #0x4, 0x58");
}

#[test]
fn a_symbol_without_a_place_in_the_file_marks_the_branch() {
    const IFUNC: u8 = 0x1a;
    let code = [0xe8, 0, 0, 0, 0, 0xc3];
    let entry = |site, symbol, addend| Relocation {
        section: 0,
        site,
        kind: 4,
        symbol,
        addend: Some(addend),
    };
    let image = |relocations: &[Relocation], symbol| {
        linked_object(
            object(62, true),
            &[section(".text", &code)],
            relocations,
            &[symbol],
        )
    };
    let start = symbol(b"start", FUNCTION, 1, 0);
    let mut key = open(image(&[entry(1, 1, -4)], start), FIRST_SECTION);
    assert_eq!(branches(&mut key, 1), [Key(1, FIRST_SECTION)]);
    for (relocations, symbol) in [
        // An absolute value, a common block and a function that the loader selects.
        (&[entry(1, 1, -4)][..], symbol(b"a", 0x10, 0xfff1, 0)),
        (&[entry(1, 1, -4)], symbol(b"c", 0x11, 0xfff2, 8)),
        (&[entry(1, 1, -4)], symbol(b"i", IFUNC, 1, 0)),
        // No such section, no such symbol and an external one without a name.
        (&[entry(1, 1, -4)], symbol(b"n", FUNCTION, 0x7f, 0)),
        (&[entry(1, 9, -4)], start),
        (&[entry(1, 1, -4)], symbol(b"", 0x10, 0, 0)),
        // Targets before and behind the section, and two relocations.
        (&[entry(1, 1, -5)], start),
        (&[entry(1, 1, 2)], start),
        (&[entry(1, 1, i64::MIN)], start),
        (&[entry(1, 1, -4), entry(2, 1, -4)], start),
    ] {
        let mut editor = open(image(relocations, symbol), FIRST_SECTION);
        let shown = branches(&mut editor, 1);
        assert_eq!(shown, [Mark(FIRST_SECTION + 5)]);
        assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
    }
}

#[test]
fn a_damaged_table_leaves_the_bytes_readable() {
    let image = x86_object(true, true);
    let table = u64::from_le_bytes(image[40..48].try_into().unwrap()) as usize;
    let field = |section: usize, at: usize| table + section * 64 + at;
    // Sections 3 and 4 have the relocations, 5 the symbols and 6 the names.
    for (at, value) in [
        (field(3, 24), 0xffff_ffff_u64),
        (field(3, 32), u64::MAX),
        (field(3, 32), 23),
        (field(3, 32), 24 << 20),
        (field(3, 40), 0x0000_0001_0000_0002),
        (field(5, 24), u64::MAX - 7),
        (field(5, 32), 24),
        (field(6, 32), 0),
    ] {
        let mut damaged = image.clone();
        damaged[at..at + 8].copy_from_slice(&value.to_le_bytes());
        let mut editor = open(damaged, FIRST_SECTION);
        let rows = editor.code_rows(7).unwrap();
        assert_eq!(rows.len(), 7);
        for row in rows {
            let bytes = &image[row.offset.get() as usize..][..row.instruction.length];
            assert_eq!(row.instruction.bytes(), bytes);
            assert!(row.external_branch.is_none() || at == field(5, 32));
        }
    }
}

#[test]
fn a_macho_object_uses_its_relocations_and_addresses() {
    // A relative branch with four bytes and a symbol.
    let branch = |index: u32| 0x2d00_0000 | index;
    let symbols: [(&[u8], u8, u8, u64); 3] = [
        (b"_print", 0x01, 0, 0),
        (b"_other", 0x0f, 2, 24),
        (b"_common", 0x01, 0, 8),
    ];
    // nop; call _print; call _other; jmp _print+8; call _common; jmp 0; ret
    let mut x86 = vec![0x90];
    for (opcode, field) in [(0xe8, 0), (0xe8, 0), (0xe9, 8), (0xe8, 0_u32)] {
        x86.push(opcode);
        x86.extend(field.to_le_bytes());
    }
    x86.extend([0xeb, 0xe9, 0xc3]);
    let x86_links = [
        [17, branch(2)],
        [12, branch(0)],
        [7, branch(1)],
        [2, branch(0)],
    ];
    let x86_image = macho::macho_object(
        0x0100_0007,
        [&x86, &[0x90, 0xe8, 0xfa, 0xff, 0xff, 0xff]],
        [&x86_links, &[]],
        &symbols,
    );
    // bl _print; bl _other; b _print+8; bl _common; b 0; ret
    let arm = words(&[
        0x9400_0000,
        0x9400_0000,
        0x1400_0000,
        0x9400_0000,
        0x17ff_fffc,
        0xd65f_03c0,
    ]);
    let arm_links = [
        [12, branch(2)],
        [8, 0xa400_0008],
        [8, branch(0)],
        [4, branch(1)],
        [0, branch(0)],
    ];
    let arm_image = macho::macho_object(
        0x0100_000c,
        [&arm, &words(&[0xd503_201f, 0x97ff_ffff])],
        [&arm_links, &[]],
        &symbols,
    );
    let start = 32 + 72 + 2 * 80 + 24;
    for (image, rows) in [(x86_image, 7), (arm_image, 6)] {
        let plus = 24;
        let mut editor = open(image, start);
        let shown = branches(&mut editor, rows);
        assert_eq!(
            shown[..3],
            [Name("_print"), Key(1, plus), Name("_print+8")],
            "{plus}"
        );
        assert!(matches!(shown[3], Mark(_)), "{shown:?}");
        assert_eq!(shown[4], Key(2, 0));
        follow(&mut editor, rows);
        // The bytes of the second section hold the address.
        editor
            .dispatch(Command::Goto(FileOffset::new(start + plus)))
            .unwrap();
        let _ = editor.code_rows(2).unwrap();
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor().get(), start + plus);
    }
}

#[test]
fn a_branch_after_the_last_section_shows_the_address_of_a_section_byte() {
    let mut image = images::pe(0x8664, true, &[0xc3; 0x200]);
    let overlay = image.len() as u64;
    // jmp to itself, then jmp to the first byte of the section.
    let back = (images::PE_OFFSET as i64 - overlay as i64 - 7) as i32;
    image.extend([0xeb, 0xfe, 0xe9]);
    image.extend(back.to_le_bytes());
    let mut editor = open(image, overlay);
    assert_eq!(
        branches(&mut editor, 2),
        [Mark(overlay), Mark(images::PE_OFFSET)]
    );
    let rows = editor.code_rows(2).unwrap();
    let addresses = [&rows[0], &rows[1]].map(|row| row.branch_virtual_address);
    assert_eq!(
        addresses,
        [None, Some(VirtualAddress::new(images::PE_CODE))]
    );
    assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
    assert_eq!(editor.cursor().get(), overlay);
}

/// Two code sections: the first one of `code`, and the second one with a
/// branch to `Start`. The symbols are `Start`, `Other` in the second section
/// and `External` in another file.
fn coff_links(
    machine: u16,
    big: bool,
    code: &[u8],
    relocations: &[CoffRelocation],
    second: (&[u8], u16),
) -> (Vec<u8>, u64) {
    let sites = [(second.0.len() as u32 - 4, 0, second.1)];
    let image = coff_object(
        machine,
        big,
        &[
            code_section(b".text", code, relocations),
            code_section(b".text$other", second.0, &sites),
        ],
        &[
            external_symbol(b"Start", 1, 0),
            external_symbol(b"Other", 2, 0),
            external_symbol(b"External\x01name", 0, 0),
        ],
    );
    (image, first_section(big, 2))
}

#[test]
fn a_coff_branch_follows_its_relocation() {
    // call +2B, call External, jnz Start, jmp Other+1, ret, padding, ret
    let mut x86 = vec![
        0xe8, 0x2b, 0, 0, 0, 0xe8, 0, 0, 0, 0, 0x0f, 0x85, 0, 0, 0, 0,
    ];
    x86.extend([0xe9, 1, 0, 0, 0, 0xc3]);
    x86.resize(0x30, 0x90);
    x86.push(0xc3);
    // bl +1C, bl External, cbz x0 to the start, b Other, ret, nop, nop, ret
    let a64 = words(&[
        0x9400_0007,
        0x9400_0000,
        0xb4ff_ffc0,
        0x1400_0000,
        0xd65f_03c0,
        0xd503_201f,
        0xd503_201f,
        0xd65f_03c0,
    ]);
    // bl +1A, bl External, beq.w Other, b.w Other, bx lr, and a function
    let thumb = [
        0x00, 0xf0, 0x0b, 0xf8, 0x00, 0xf0, 0x00, 0xf8, 0x00, 0xf0, 0x00, 0x80, 0x00, 0xf0, 0x00,
        0xb8, 0x70, 0x47, 0, 0xbf, 0, 0xbf, 0, 0xbf, 0, 0xbf, 0x70, 0x47,
    ];
    // bl +10, bl External, b Other, bx lr, nop, nop, bx lr
    let arm = words(&[
        0xeb00_0004,
        0xeb00_0000,
        0xea00_0000,
        0xe12f_ff1e,
        0xe1a0_0000,
        0xe1a0_0000,
        0xe12f_ff1e,
    ]);
    let x86_kind = |kind| [(6, 2, kind), (12, 0, kind), (17, 1, kind)];
    let thumb_kinds = [(4, 2, 0x14), (8, 1, 0x12), (12, 1, 0x14)];
    let jump = [0xe9, 0, 0, 0, 0];
    let name = "External\\x01name";
    for big in [false, true] {
        for (machine, code, relocations, second, mode, expected) in [
            (
                0x8664,
                &x86[..],
                &x86_kind(4)[..],
                (&jump[..], 4),
                DecodeMode::X86_64,
                [Some(0x30), None, Some(0), Some(0x32)],
            ),
            (
                0x14c,
                &x86,
                &x86_kind(0x14),
                (&jump, 0x14),
                DecodeMode::X86_32,
                [Some(0x30), None, Some(0), Some(0x32)],
            ),
            (
                0xaa64,
                &a64,
                &[(4, 2, 3), (12, 1, 3)],
                (&0x1400_0000_u32.to_le_bytes(), 3),
                DecodeMode::Aarch64,
                [Some(0x1c), None, Some(0), Some(0x20)],
            ),
            (
                0x1c4,
                &thumb,
                &thumb_kinds,
                (&[0x00, 0xf0, 0x00, 0xb8], 0x14),
                DecodeMode::Thumb,
                [Some(0x1a), None, Some(0x1c), Some(0x1c)],
            ),
            (
                0x1c0,
                &arm,
                // The program counter is 8 bytes ahead.
                &[(4, 2, 3), (8, 1, 3)],
                (&0xea00_0000_u32.to_le_bytes(), 3),
                DecodeMode::Arm,
                [Some(0x18), None, Some(0x1c), None],
            ),
        ] {
            let (image, start) = coff_links(machine, big, code, relocations, second);
            let mut editor = open(image, start);
            let shown = branches(&mut editor, 4 + usize::from(mode == DecodeMode::Arm));
            assert_eq!(editor.decode_context().mode, Some(mode));
            let mut targets = Vec::new();
            let shown_targets: Vec<_> = shown
                .iter()
                .map(|shown| match shown {
                    Key(number, target) => {
                        if !targets.contains(target) {
                            targets.push(*target);
                        }
                        assert_eq!(targets[number - 1], *target, "{machine:X} {shown:?}");
                        Some(target - start)
                    }
                    Name(found) => {
                        assert_eq!(*found, name);
                        None
                    }
                    Mark(_) => panic!("{machine:X} {shown:?}"),
                })
                .collect();
            let count = shown_targets.len();
            assert_eq!(shown_targets, expected[..count], "{machine:X} {big}");
            assert_eq!(count, if mode == DecodeMode::Arm { 3 } else { 4 });
            follow(&mut editor, 4);
            // The second section leads back over the section border.
            let at = start + code.len() as u64;
            editor.dispatch(Command::Goto(FileOffset::new(at))).unwrap();
            assert_eq!(branches(&mut editor, 1), [Key(1, start)], "{machine:X}");
        }
    }
}

#[test]
fn a_coff_branch_without_a_target_is_marked() {
    let code = [
        0xe8, 0, 0, 0, 0, 0xe8, 0, 0, 0, 0, 0xe8, 0, 0, 0, 0, 0xe8, 0, 0, 0, 0, 0xe8, 0, 0, 0, 0,
        0xe8, 0, 0, 0, 0, 0xc3,
    ];
    let sites = [
        (1, 0, 4),
        (6, 1, 4),
        (11, 2, 4),
        (16, 9, 4),
        (21, 3, 2),
        (26, 3, 0),
    ];
    let symbol = |name, section, value, class| CoffSymbol {
        name,
        value,
        section,
        kind: 0,
        class,
    };
    let sections = [
        code_section(b".text", &code, &sites),
        CoffSection {
            name: b".bss",
            data: &[],
            size: 16,
            flags: ZERO_DATA,
            relocations: &[],
        },
    ];
    let symbols = [
        // A place in `.bss`, a common block, an absolute value and a function.
        symbol(&b"zero"[..], 2, 4, 3),
        symbol(b"common", 0, 8, 2),
        symbol(b"value", -1, 0x40, 3),
        external_symbol(b"Start", 1, 0),
    ];
    let start = first_section(false, 2);
    let mut editor = open(coff_object(0x8664, false, &sections, &symbols), start);
    let shown = branches(&mut editor, 7);
    let (last, marked) = shown.split_last().unwrap();
    assert!(marked.iter().all(|shown| matches!(shown, Mark(_))));
    assert_eq!(marked.len(), 5);
    // The linker ignores a relocation of type 0.
    assert_eq!(*last, Key(1, start + 30));
}

#[test]
fn a_reference_search_follows_coff_relocations() {
    let code = [0xe8, 0, 0, 0, 0, 0xc3];
    for (big, machine, kind) in [(false, 0x8664, 4), (true, 0x14c, 0x14)] {
        let (image, start) = coff_links(machine, big, &code, &[(1, 1, kind)], (&code[..5], kind));
        for (target, source) in [(start, start + 6), (start + 6, start)] {
            let mut editor = open(image.clone(), target);
            assert_eq!(found(&mut editor, target), [source], "{machine:X}");
        }
    }
}

#[test]
fn a_damaged_coff_table_marks_the_branches() {
    let code = [0xe8, 0, 0, 0, 0, 0xc3];
    let (mut image, start) = coff_links(0x8664, true, &code, &[(1, 1, 4)], (&code[..5], 4));
    // The relocations of the first section lead past the file.
    image[56 + 24..56 + 28].copy_from_slice(&0x7fff_fff0_u32.to_le_bytes());
    let mut editor = open(image, start);
    assert!(matches!(branches(&mut editor, 2)[..], [Mark(_)]));
    editor
        .dispatch(Command::Goto(FileOffset::new(start + 6)))
        .unwrap();
    assert_eq!(branches(&mut editor, 1), [Key(1, start)]);
}

#[test]
fn a_reference_search_starts_where_the_section_starts() {
    // A branch over one word to a return, as AArch64 and as Thumb code.
    let aarch64 = words(&[0x9400_0002, 0xd65f_03c0, 0xd65f_03c0]);
    let thumb = [
        0x00, 0xf0, 0x02, 0xf8, 0x70, 0x47, 0x70, 0x47, 0x70, 0x47, 0x70, 0x47,
    ];
    for (machine, code, filled) in [
        (0xaa64, &aarch64[..], 2),
        (0xaa64, &aarch64[..], 1),
        (0x1c4, &thumb[..], 1),
        (0x1c4, &thumb[..], 3),
        (0x1c4, &thumb[..], 0),
    ] {
        let data = CoffSection {
            flags: DATA,
            ..code_section(b".data", &[0; 3][..filled], &[])
        };
        let image = coff_object(
            machine,
            false,
            &[data, code_section(b".text", code, &[])],
            &[external_symbol(b"Start", 2, 0)],
        );
        let start = first_section(false, 2) + filled as u64;
        let mut editor = open(image, start);
        assert_eq!(branches(&mut editor, 1), [Key(1, start + 8)]);
        assert_eq!(
            found(&mut editor, start + 8),
            [start],
            "{machine:X} {start:X}"
        );
    }
}

/// The bytes read from the relocation table of the file.
struct TableReads {
    bytes: MemorySource,
    table: Range<u64>,
    read: Rc<Cell<u64>>,
}

impl ByteSource for TableReads {
    fn len(&self) -> u64 {
        self.bytes.len()
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        let start = offset.get().max(self.table.start);
        let end = (offset.get() + out.len() as u64).min(self.table.end);
        self.read.set(self.read.get() + end.saturating_sub(start));
        self.bytes.read_at(offset, out)
    }
}

/// An x86-64 object with two sections of code, `jmp` over one byte at the start
/// of each. `headers` section headers for each of them name one table with
/// `entries` relocations of type 0.
fn shared_table(entries: usize, headers: usize) -> (Vec<u8>, Range<u64>) {
    const CODE: u64 = 0x40;
    let table = CODE + 32..CODE + 32 + 24 * entries as u64;
    let mut file = vec![0; table.end as usize];
    file[..20].copy_from_slice(b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0\x01\0\x3e\0");
    file[0x14] = 1;
    file[0x28..0x30].copy_from_slice(&table.end.to_le_bytes());
    let count = 3 + 2 * headers as u16;
    file[0x34..0x3e].copy_from_slice(&[64, 0, 0, 0, 0, 0, 64, 0, 0, 0]);
    file[0x3c..0x3e].copy_from_slice(&count.to_le_bytes());
    for code in [CODE, CODE + 16] {
        file[code as usize..][..4].copy_from_slice(&[0xeb, 1, 0x90, 0xc3]);
    }
    let mut header = |kind: u32, flags: u64, place: (u64, u64), info: u32, entry: u64| {
        file.extend([0; 4]);
        file.extend(kind.to_le_bytes());
        for value in [flags, 0, place.0, place.1] {
            file.extend(value.to_le_bytes());
        }
        file.extend(0_u32.to_le_bytes());
        file.extend(info.to_le_bytes());
        file.extend(1_u64.to_le_bytes());
        file.extend(entry.to_le_bytes());
    };
    header(0, 0, (0, 0), 0, 0);
    header(1, 6, (CODE, 16), 0, 0);
    header(1, 6, (CODE + 16, 16), 0, 0);
    for section in [1, 2] {
        for _ in 0..headers {
            header(4, 0, (table.start, table.end - table.start), section, 24);
        }
    }
    (file, table)
}

/// #1449: many headers can name one table, and a page can show many sections.
#[test]
fn the_relocations_of_a_section_have_one_limit_and_are_read_once() {
    const LIMIT: usize = 1 << 18;
    // Decode reads ahead into the bytes behind the code, the start of the table.
    const AHEAD: u64 = 1024;
    for (entries, headers, linked) in [
        (1000, 1, true),
        (1000, 50, true),
        (LIMIT / 2, 2, true),
        (LIMIT, 1, true),
        (LIMIT + 1, 1, false),
        (LIMIT / 2 + 1, 2, false),
        (LIMIT / 4, 100, false),
    ] {
        let (file, table) = shared_table(entries, headers);
        let read = Rc::new(Cell::new(0));
        let source = TableReads {
            bytes: MemorySource::new(file),
            table,
            read: Rc::clone(&read),
        };
        let mut editor = Editor::new(Document::new(source), true);
        editor
            .dispatch(Command::Goto(FileOffset::new(0x40)))
            .unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.refresh_analysis();
        read.set(0);
        let mut page = |start| {
            let rows = editor.code_viewport(FileOffset::new(start), 20).unwrap();
            let marks = rows
                .iter()
                .filter(|row| row.instruction.direct_branch.is_some())
                .map(|row| row.branch_outside_file)
                .collect::<Vec<_>>();
            (marks, read.replace(0))
        };
        let (marks, bytes) = page(0x40);
        assert_eq!(marks, [!linked; 2], "{entries} {headers}");
        assert!(
            bytes <= 2 * 24 * LIMIT as u64 + AHEAD,
            "{entries} {headers}: {bytes}"
        );
        // The next page has the same sections.
        let (marks, bytes) = page(0x40);
        assert_eq!(marks, [!linked; 2], "{entries} {headers}");
        assert!(bytes < AHEAD, "{entries} {headers}: {bytes}");
    }
}

#[test]
fn a_search_is_complete_when_the_relocations_of_the_code_were_read() {
    // The structure list of the file cannot hold so many relocations.
    let sites: Vec<u64> = (0..3000).map(|index| 8 * index).collect();
    let data = vec![0x90; 8 * sites.len()];
    // call 40h, ret
    let code = [0xc3, 0xe8, 0xfa, 0xff, 0xff, 0xff, 0xc3];
    let sections = [
        section(".text", &code),
        Section {
            relocated: &sites,
            ..section(".data", &data)
        },
    ];
    let mut editor = open(elf_object(object(62, true), &sections), FIRST_SECTION);
    assert_eq!(
        search(&mut editor, FIRST_SECTION),
        (vec![FIRST_SECTION + 1], true)
    );
}

#[test]
fn a_search_is_incomplete_when_the_relocations_of_the_code_are_unreadable() {
    let image = x86_object(true, true);
    let table = u64::from_le_bytes(image[40..48].try_into().unwrap()) as usize;
    let field = |section: usize, at: usize| table + section * 64 + at;
    let second = FIRST_SECTION + 27;
    // A table past the file, and one that is packed.
    for (at, value) in [
        (field(3, 24), vec![0xff, 0xff, 0xff, 0x7f]),
        (field(3, 4), vec![0x14, 0, 0, 0x40]),
    ] {
        let mut damaged = image.clone();
        damaged[at..at + 4].copy_from_slice(&value);
        let mut editor = open(damaged, FIRST_SECTION);
        assert_eq!(search(&mut editor, second), (vec![], false));
        let mut editor = open(image.clone(), FIRST_SECTION);
        assert_eq!(search(&mut editor, second), (vec![FIRST_SECTION + 6], true));
    }

    // The relocations of the first section of a COFF object lead past the
    // file. They matter when it has code.
    let code = [0xe8, 0, 0, 0, 0, 0xc3];
    let (coff, start) = coff_links(0x8664, true, &code, &[(1, 1, 4)], (&code[..5], 4));
    for (flags, complete) in [(CODE, false), (DATA, true)] {
        let mut damaged = coff.clone();
        damaged[56 + 24..56 + 28].copy_from_slice(&0x7fff_fff0_u32.to_le_bytes());
        damaged[56 + 36..56 + 40].copy_from_slice(&flags.to_le_bytes());
        let mut editor = open(damaged, start + 6);
        assert_eq!(search(&mut editor, start), (vec![start + 6], complete));
    }

    // So does a Mach-O object with more relocations than the file can hold.
    let code = [0xe8, 0, 0, 0, 0, 0xc3];
    let image = macho::macho_object(
        0x0100_0007,
        [&code, &[0xc3]],
        [&[[1, 0x2d00_0001]], &[]],
        &[(b"_start", 0x0f, 1, 0), (b"_other", 0x0f, 2, 6)],
    );
    let start = 32 + 72 + 2 * 80 + 24;
    let mut editor = open(image.clone(), start);
    assert_eq!(search(&mut editor, start + 6), (vec![start], true));
    // The header of the first section starts behind the segment command.
    let count = 32 + 72 + 60;
    let mut damaged = image;
    assert_eq!(damaged[count..count + 4], [1, 0, 0, 0]);
    damaged[count..count + 4].copy_from_slice(&0x0010_0000_u32.to_le_bytes());
    let mut editor = open(damaged, start);
    assert_eq!(search(&mut editor, start + 6), (vec![], false));
}

/// Type `source` at `at` and return the first encoding or the reason of the
/// refusal. The bytes that are written lead where the text says.
fn typed(editor: &mut Editor<MemorySource>, at: u64, source: &str) -> Result<Vec<u8>, String> {
    editor.dispatch(Command::Goto(FileOffset::new(at))).unwrap();
    let encodings = editor
        .assemble_patch_candidates(source)
        .map_err(|error| error.to_string())?;
    let patch = editor
        .preview_assembly_patch(
            source,
            0,
            AssemblySpan::CurrentInstruction,
            AssemblyPadding::Nop,
        )
        .map_err(|error| error.to_string())?;
    assert_eq!(&patch.replacement()[..encodings[0].len()], encodings[0]);
    Ok(encodings[0].clone())
}

/// The text that the assembler field shows at `at`.
fn field(editor: &mut Editor<MemorySource>, at: u64) -> String {
    editor.dispatch(Command::Goto(FileOffset::new(at))).unwrap();
    editor.assembly_site().unwrap().1.text
}

#[test]
fn an_object_file_takes_typed_instructions() {
    let x86 = [0x90, 0x31, 0xc0, 0xc3];
    let a64 = words(&[0xd503_201f, 0xd65f_03c0]);
    let arm = words(&[0xe1a0_0000, 0xe12f_ff1e]);
    let ret = 0xd65f_03c0_u32.to_le_bytes();
    let nop = 0xd503_201f_u32.to_le_bytes();
    let arm_nop = 0xe320_f000_u32.to_le_bytes();
    // The code starts at an odd file offset. A linker aligns the section.
    let coff = |machine, code: &[u8]| {
        let data = CoffSection {
            flags: crate::coff_objects::DATA,
            ..code_section(b".data", b"x", &[])
        };
        let image = coff_object(
            machine,
            false,
            &[data, code_section(b".text", code, &[])],
            &[],
        );
        (image, first_section(false, 2) + 1)
    };
    let elf = |machine, wide, code: &[u8]| {
        let image = elf_object(object(machine, wide), &[section(".text", code)]);
        (image, FIRST_SECTION)
    };
    for ((image, start), source, expected) in [
        (coff(0x8664, &x86), "nop", &[0x90][..]),
        (coff(0x14c, &x86), "xor ecx,ecx", &[0x31, 0xc9]),
        (coff(0xaa64, &a64), "ret", &ret),
        (coff(0x1c0, &arm), "nop", &arm_nop),
        (elf(62, true, &x86), "nop", &[0x90]),
        (elf(3, false, &x86), "nop", &[0x90]),
        (elf(183, true, &a64), "nop", &nop),
        (elf(40, false, &arm), "nop", &arm_nop),
    ] {
        let mut editor = open(image, start);
        editor.dispatch(Command::BeginEdit).unwrap();
        let at = start + if source.contains("ecx") { 1 } else { 0 };
        let text = field(&mut editor, at);
        assert!(!text.is_empty());
        assert_eq!(typed(&mut editor, at, source).unwrap(), expected);
        let patch = editor
            .preview_assembly_patch(
                source,
                0,
                AssemblySpan::CurrentInstruction,
                AssemblyPadding::Preserve,
            )
            .unwrap();
        editor.apply_assembly_patch(&patch).unwrap();
        assert_eq!(editor.cursor().get(), at + expected.len() as u64);
        editor.dispatch(Command::Undo).unwrap();
        assert!(!editor.document().is_dirty());
    }
    // An instruction of four bytes does not start between two others.
    let (image, start) = coff(0xaa64, &a64);
    let mut editor = open(image, start);
    editor.dispatch(Command::BeginEdit).unwrap();
    assert_eq!(
        typed(&mut editor, start + 2, "nop"),
        Err("AArch64 instruction addresses must be four-byte aligned".to_owned())
    );
}

#[test]
fn a_typed_branch_leads_to_the_typed_address_after_linking() {
    let second = FIRST_SECTION + 27;
    // Without addends in the table the bytes of the branch hold them.
    for wide in [true, false] {
        let mut editor = open(x86_object(wide, false), FIRST_SECTION);
        editor.dispatch(Command::BeginEdit).unwrap();
        let at = FIRST_SECTION + 6;
        // The stored branch leads to the start of the second section, and one
        // byte further with one more in the field.
        assert_eq!(
            typed(&mut editor, at, &format!("call {:X}", second + 1)),
            Ok(vec![0xe8, 0xfd, 0xff, 0xff, 0xff])
        );
        assert_eq!(
            typed(&mut editor, at, &format!("jmp {second:X}")),
            Ok(vec![0xe9, 0xfc, 0xff, 0xff, 0xff])
        );
        // The unchanged text keeps the bytes.
        let text = field(&mut editor, FIRST_SECTION + 1);
        assert_eq!(
            typed(&mut editor, FIRST_SECTION + 1, &text),
            Ok(vec![0xe8, 0xfc, 0xff, 0xff, 0xff])
        );
        // A branch to another file can become a jump there, but no other.
        let jump = text.replace("call", "jmp");
        assert_eq!(
            typed(&mut editor, FIRST_SECTION + 1, &jump),
            Ok(vec![0xe9, 0xfc, 0xff, 0xff, 0xff])
        );
        assert_eq!(
            typed(&mut editor, FIRST_SECTION + 1, &format!("call {second:X}")),
            Err("The linker sets the target of this branch: print\\x01f".to_owned())
        );
        // The relocation changes four bytes and would damage these.
        assert_eq!(
            typed(&mut editor, FIRST_SECTION + 1, &format!("jnz {second:X}")),
            Err("A relocation of the object file changes this branch".to_owned())
        );
        // Nothing changes the short form. The long one covers the next field.
        assert_eq!(
            typed(
                &mut editor,
                FIRST_SECTION,
                &format!("jmps {FIRST_SECTION:X}")
            ),
            Ok(vec![0xeb, 0xfe])
        );
    }
    // The table holds the whole distance, so the bytes cannot change it.
    let mut editor = open(x86_object(true, true), FIRST_SECTION);
    editor.dispatch(Command::BeginEdit).unwrap();
    assert_eq!(
        typed(
            &mut editor,
            FIRST_SECTION + 6,
            &format!("call {:X}", second + 1)
        ),
        Err("A relocation of the object file changes this branch".to_owned())
    );
    assert_eq!(
        typed(&mut editor, FIRST_SECTION + 6, &format!("jmp {second:X}")),
        Ok(vec![0xe9, 0, 0, 0, 0])
    );
}

#[test]
fn a_typed_branch_in_a_coff_or_macho_object_keeps_its_relocation() {
    // call External, call Start, ret
    let x86 = [
        0xe8, 0, 0, 0, 0, 0xe8, 5, 0, 0, 0, 0xc3, 0x90, 0x90, 0x90, 0x90, 0xc3,
    ];
    let a64 = words(&[
        0x9400_0000,
        0x9400_0003,
        0xd65f_03c0,
        0xd503_201f,
        0xd65f_03c0,
    ]);
    let jump = [0xe9, 0, 0, 0, 0];
    let a64_jump = 0x1400_0000_u32.to_le_bytes();
    let word = |word: u32| word.to_le_bytes().to_vec();
    for (machine, code, sites, second, call, near, far) in [
        (
            0x8664,
            &x86[..],
            [(1, 2, 4), (6, 0, 4)],
            (&jump[..], 4),
            5,
            vec![0xe8, 0x0a, 0, 0, 0],
            vec![0xe9, 0, 0, 0, 0],
        ),
        (
            0x14c,
            &x86,
            [(1, 2, 0x14), (6, 0, 0x14)],
            (&jump, 0x14),
            5,
            vec![0xe8, 0x0a, 0, 0, 0],
            vec![0xe9, 0, 0, 0, 0],
        ),
        (
            0xaa64,
            &a64,
            [(0, 2, 3), (4, 0, 3)],
            (&a64_jump, 3),
            4,
            word(0x9400_0002),
            word(0x1400_0000),
        ),
    ] {
        let (image, start) = coff_links(machine, false, code, &sites, second);
        let mut editor = open(image, start);
        editor.dispatch(Command::BeginEdit).unwrap();
        let at = start + call;
        let target = start + if machine == 0xaa64 { 8 } else { 10 };
        let (call, jump) = if machine == 0xaa64 {
            ("bl", "b")
        } else {
            ("call", "jmp")
        };
        assert_eq!(
            typed(&mut editor, at, &format!("{call} {target:X}")),
            Ok(near),
            "{machine:X}"
        );
        assert_eq!(
            typed(&mut editor, at, &format!("{jump} {start:X}")),
            Ok(far),
            "{machine:X}"
        );
        let refused = typed(&mut editor, start, &format!("{jump} {target:X}"));
        assert_eq!(
            refused,
            Err("The linker sets the target of this branch: External\\x01name".to_owned()),
            "{machine:X}"
        );
    }
}

#[test]
fn a_typed_branch_in_a_macho_object_uses_its_addresses() {
    let branch = |index: u32| 0x2d00_0000 | index;
    let symbols: [(&[u8], u8, u8, u64); 2] = [(b"_print", 0x01, 0, 0), (b"_other", 0x0f, 2, 12)];
    let start = 32 + 72 + 2 * 80 + 24;
    // nop; call _print; call _other; ret
    let x86 = [0x90, 0xe8, 0, 0, 0, 0, 0xe8, 0, 0, 0, 0, 0xc3];
    let image = macho::macho_object(
        0x0100_0007,
        [&x86, &[0xc3]],
        [&[[7, branch(1)], [2, branch(0)]], &[]],
        &symbols,
    );
    let mut editor = open(image, start);
    editor.dispatch(Command::BeginEdit).unwrap();
    // The linker adds the address of the symbol to the bytes: C - B.
    assert_eq!(
        typed(&mut editor, start + 6, "call .0"),
        Ok(vec![0xe8, 0xf4, 0xff, 0xff, 0xff])
    );
    assert_eq!(
        typed(&mut editor, start + 6, "jmp .C"),
        Ok(vec![0xe9, 0, 0, 0, 0])
    );
    assert_eq!(
        typed(&mut editor, start + 1, "call .C"),
        Err("The linker sets the target of this branch: _print".to_owned())
    );
    // bl _print; bl _other; ret. The bytes of these have no part in the target.
    let arm = words(&[0x9400_0000, 0x9400_0000, 0xd65f_03c0]);
    let image = macho::macho_object(
        0x0100_000c,
        [&arm, &words(&[0xd65f_03c0])],
        [&[[4, branch(1)], [0, branch(0)]], &[]],
        &symbols,
    );
    let mut editor = open(image, start);
    editor.dispatch(Command::BeginEdit).unwrap();
    assert_eq!(
        typed(&mut editor, start + 4, "b .C"),
        Ok(0x1400_0000_u32.to_le_bytes().to_vec())
    );
    assert_eq!(
        typed(&mut editor, start + 4, "bl .8"),
        Err("A relocation of the object file changes this branch".to_owned())
    );
}
