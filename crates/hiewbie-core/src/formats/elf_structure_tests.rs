//! Generated ELF structure and relocation regression tests.

use super::*;
use crate::MemorySource;
use crate::elf_structure_fixtures as fixtures;
use fixtures::{
    BASE, RELOCATIONS, RELR, SYMBOLS, elf, put16, put32, put64, section_header, section_u32,
    section_word,
};

fn analyze(bytes: Vec<u8>) -> Executable {
    inspect(&mut Document::new(MemorySource::new(bytes)), None)
        .unwrap()
        .unwrap()
}

fn record<'a>(image: &'a Executable, name: &str) -> &'a StructureRecord {
    image
        .records
        .iter()
        .find(|record| record.name == name)
        .unwrap_or_else(|| panic!("missing {name}"))
}

fn range(at: u64, len: u64) -> FileRange {
    FileRange {
        offset: FileOffset::new(at),
        len,
    }
}

fn single(bits: u8, big: bool, file_type: u16, machine: u16, kind: u32, rela: bool) -> Vec<u8> {
    let mut bytes = elf(bits, big, file_type);
    let width = usize::from(bits / 8);
    let stride = width * if rela { 3 } else { 2 };
    put16(&mut bytes, 18, machine, big);
    section_u32(&mut bytes, bits, big, 3, 4, 4, if rela { 4 } else { 9 });
    section_word(&mut bytes, bits, big, 3, 20, 32, stride as u64);
    section_word(&mut bytes, bits, big, 3, 36, 56, stride as u64);
    if bits == 64 {
        put64(
            &mut bytes,
            RELOCATIONS + 8,
            (1_u64 << 32) | u64::from(kind),
            big,
        );
        if rela {
            put64(&mut bytes, RELOCATIONS + 16, (-7_i64) as u64, big);
        }
    } else {
        put32(&mut bytes, RELOCATIONS + 4, (1 << 8) | kind, big);
        if rela {
            put32(&mut bytes, RELOCATIONS + 8, (-7_i32) as u32, big);
        }
    }
    bytes
}

fn put_thumb32(bytes: &mut [u8], at: usize, first: u16, second: u16, big: bool) {
    put16(bytes, at, first, big);
    put16(bytes, at + 2, second, big);
}

#[test]
fn section_and_program_records_retain_names_flags_links_and_exact_fields() {
    for bits in [32, 64] {
        for big in [false, true] {
            let image = analyze(elf(bits, big, 2));
            let section = record(&image, "Section[1]");
            assert_eq!(section.status, StructureStatus::Interpreted);
            assert_eq!(
                section.record,
                range(
                    section_header(bits, 1) as u64,
                    if bits == 64 { 64 } else { 40 }
                )
            );
            assert_eq!(section.target, Some(range(0x200, 0x40)));
            for text in [".text", "PROGBITS", "ALLOC|EXEC", "link=0", "info=0"] {
                assert!(section.detail.contains(text), "{text}: {}", section.detail);
            }
            let segment = record(&image, "Program[0]");
            assert_eq!(
                segment.record,
                range(0x40, if bits == 64 { 56 } else { 32 })
            );
            assert_eq!(segment.target, Some(range(0, 0x800)));
            assert!(segment.detail.contains("LOAD"));
            let flags = image
                .fields
                .iter()
                .find(|field| field.name == "Program[0].Flags")
                .unwrap();
            assert_eq!(flags.value, 7);
            assert_eq!(flags.range, range(if bits == 64 { 0x44 } else { 0x58 }, 4));
            let tls = record(&image, "Program[1]");
            assert!(tls.detail.contains("TLS"));
            assert_eq!(tls.target, None);
        }
    }
}

#[test]
fn linked_elf_file_inventory_preserves_nonload_sections_and_the_raw_tail() {
    for (bits, big) in [(32, false), (32, true), (64, false), (64, true)] {
        let mut bytes = fixtures::file_tail_sample(bits, big);
        let image = analyze(bytes.clone());
        let layout = image.file_layout().unwrap();
        let section_end = section_header(bits, 10) as u64;
        assert!(!layout.inventory_incomplete());
        assert!(layout.ranges().contains(&ImageRange::File {
            range: range(0x500, section_end - 0x500),
            kind: FileRangeKind::DeclaredFileData,
        }));
        assert!(layout.ranges().contains(&ImageRange::File {
            range: range(section_end, 0x840 - section_end),
            kind: FileRangeKind::UnclaimedTail,
        }));
        assert_eq!(
            image.file_to_va(FileOffset::new(0x520)),
            Err(AddressError::Unmapped)
        );
        assert_eq!(
            image.file_to_va(FileOffset::new(0x820)),
            Err(AddressError::Unmapped)
        );
        assert!(
            layout
                .ranges()
                .iter()
                .any(|row| matches!(row, ImageRange::ZeroFill { .. }))
        );

        put16(&mut bytes, if bits == 64 { 60 } else { 48 }, 100, big);
        let image = analyze(bytes);
        let layout = image.file_layout().unwrap();
        assert!(layout.inventory_incomplete());
        assert!(!layout.ranges().iter().any(|row| matches!(
            row,
            ImageRange::File {
                kind: FileRangeKind::UnclaimedTail,
                ..
            }
        )));
        assert_eq!(
            image.va_to_file(image.entry.unwrap()),
            Ok(FileOffset::new(0x200))
        );
    }
}

#[test]
fn malformed_optional_section_geometry_preserves_linked_elf_programs_and_header_fields() {
    for (bits, big) in [(32, false), (32, true), (64, false), (64, true)] {
        let is_64 = bits == 64;
        let original = elf(bits, big, 2);
        let size_fields = if is_64 { 52 } else { 40 };
        let mut bad_stride = original.clone();
        put16(&mut bad_stride, size_fields + 6, 8, big);
        let mut bad_extent = original.clone();
        put16(&mut bad_extent, size_fields + 8, 100, big);
        let mut bad_zero = original.clone();
        section_u32(&mut bad_zero, bits, big, 0, 4, 4, 1);
        let mut required_zero = bad_zero.clone();
        put16(&mut required_zero, size_fields + 4, 0xffff, big);
        assert!(matches!(
            inspect(&mut Document::new(MemorySource::new(required_zero)), None),
            Err(FormatError::Invalid {
                message: "ELF section zero is not SHT_NULL",
                ..
            })
        ));
        let mut unreadable_zero = original.clone();
        if is_64 {
            let end = unreadable_zero.len() as u64;
            put64(&mut unreadable_zero, 40, end, big);
        } else {
            let end = unreadable_zero.len() as u32;
            put32(&mut unreadable_zero, 32, end, big);
        }
        for (bytes, count, reason) in [
            (bad_stride, 10, "section header entry is too small"),
            (bad_extent, 100, "header table extent or stride"),
            (bad_zero, 10, "section zero is not SHT_NULL"),
            (unreadable_zero, 10, "truncated or out-of-range structure"),
        ] {
            let image = analyze(bytes);
            assert_eq!(image.entry, Some(VirtualAddress::new(BASE + 0x200)));
            assert_eq!(
                image.va_to_file(image.entry.unwrap()),
                Ok(FileOffset::new(0x200))
            );
            assert_eq!(record(&image, "Program[0]").target, Some(range(0, 0x800)));
            assert!(
                !image
                    .records
                    .iter()
                    .any(|row| row.name.starts_with("Section["))
            );
            assert!(image.notes.iter().any(|note| {
                note.starts_with("ELF section inventory unavailable:") && note.contains(reason)
            }));
            let field = image
                .fields
                .iter()
                .find(|field| field.name == "ELF.SectionHeaderCount")
                .unwrap();
            assert_eq!(field.value, count);
            assert_eq!(field.range, range((size_fields + 8) as u64, 2));
        }

        let mut bad_names = original;
        put16(&mut bad_names, size_fields + 10, 10, big);
        let image = analyze(bad_names);
        assert_eq!(
            image.va_to_file(image.entry.unwrap()),
            Ok(FileOffset::new(0x200))
        );
        assert_eq!(
            record(&image, "Section[1]").target,
            Some(range(0x200, 0x40))
        );
        assert!(image.notes.iter().any(|note| {
            note.starts_with("ELF section names unavailable:")
                && note.contains("outside the section table")
        }));
    }
}

#[test]
fn scalar_type_matrix_has_independent_patch_widths_in_both_orders_and_table_kinds() {
    let cases: &[(u16, u8, u32, u64)] = &[
        (3, 32, 1, 4),
        (3, 32, 2, 4),
        (3, 32, 6, 4),
        (3, 32, 7, 4),
        (3, 32, 8, 4),
        (3, 32, 20, 2),
        (3, 32, 21, 2),
        (3, 32, 22, 1),
        (3, 32, 23, 1),
        (62, 64, 1, 8),
        (62, 64, 2, 4),
        (62, 64, 6, 8),
        (62, 64, 7, 8),
        (62, 64, 8, 8),
        (62, 64, 10, 4),
        (62, 64, 11, 4),
        (62, 64, 12, 2),
        (62, 64, 13, 2),
        (62, 64, 14, 1),
        (62, 64, 15, 1),
        (62, 64, 24, 8),
        (62, 32, 1, 8),
        (62, 32, 6, 4),
        (62, 32, 7, 4),
        (62, 32, 8, 4),
        (40, 32, 2, 4),
        (40, 32, 3, 4),
        (40, 32, 5, 2),
        (40, 32, 8, 1),
        (40, 32, 21, 4),
        (40, 32, 22, 4),
        (40, 32, 23, 4),
        (40, 32, 42, 4),
        (183, 64, 257, 8),
        (183, 64, 258, 4),
        (183, 64, 259, 2),
        (183, 64, 260, 8),
        (183, 64, 261, 4),
        (183, 64, 262, 2),
        (183, 64, 1025, 8),
        (183, 64, 1026, 8),
        (183, 64, 1027, 8),
    ];
    for &(machine, bits, kind, width) in cases {
        for big in [false, true] {
            for rela in [false, true] {
                let image = analyze(single(bits, big, 2, machine, kind, rela));
                let relocation = record(&image, "Relocation[3:0]");
                assert_eq!(
                    relocation.status,
                    StructureStatus::Interpreted,
                    "machine={machine} kind={kind}: {}",
                    relocation.detail
                );
                assert_eq!(relocation.target, Some(range(0x208, width)));
                assert_eq!(
                    relocation.record,
                    range(0x300, u64::from(bits / 8) * if rela { 3 } else { 2 })
                );
                assert_eq!(
                    record(&image, "Relocation[3:0].Symbol").target,
                    Some(range(
                        if bits == 64 { 0x398 } else { 0x390 },
                        if bits == 64 { 24 } else { 16 }
                    ))
                );
            }
        }
    }
}

#[test]
fn aarch64_ilp32_dynamic_relocation_records_identify_checked_word_targets() {
    for big in [false, true] {
        for (kind, name, implicit) in [(181, "GLOB_DAT", -4), (182, "JUMP_SLOT", 0)] {
            for rela in [false, true] {
                let mut bytes = single(32, big, 3, 183, kind, rela);
                put32(&mut bytes, 0x208, 0xffff_fffc, big);
                let image = analyze(bytes);
                let row = record(&image, "Relocation[3:0]");
                assert_eq!(row.status, StructureStatus::Interpreted, "{}", row.detail);
                assert_eq!(
                    row.record,
                    range(RELOCATIONS as u64, if rela { 12 } else { 8 })
                );
                assert_eq!(row.target, Some(range(0x208, 4)));
                assert!(row.detail.contains(&format!("R_AARCH64_P32_{name};")));
                assert!(
                    row.detail.contains(&if rela {
                        "; explicit addend=-7;".into()
                    } else {
                        format!("; stored raw=0xFFFFFFFC; implicit addend={implicit} (")
                    }),
                    "{}",
                    row.detail,
                );
                if rela && kind == 182 {
                    assert!(
                        row.detail
                            .contains("JUMP_SLOT explicit-addend use is platform-defined")
                    );
                }
                assert_eq!(
                    record(&image, "Relocation[3:0].Symbol").target,
                    Some(range(SYMBOLS as u64 + 16, 16))
                );
                assert!(
                    image
                        .pointer_relocations
                        .iter()
                        .all(|relocation| relocation.source != range(0x208, 4))
                );
            }
        }
    }
}

#[test]
fn aarch64_ilp32_instruction_relocations_keep_elf32_provenance() {
    // These P32 relocation numbers and instruction classes are emitted by LLVM MC.
    let cases = [
        (9, "LD_PREL_LO19", 0x58ff_ffa3, -12),
        (10, "ADR_PREL_LO21", 0x1080_0001, -1048576),
        (11, "ADR_PREL_PG_HI21", 0xb0ff_ffe2, -3),
        (12, "ADD_ABS_LO12_NC", 0x1100_a3eb, 40),
        (13, "LDST8_ABS_LO12_NC", 0x397f_fc02, -1),
        (14, "LDST16_ABS_LO12_NC", 0x793f_fc03, -2),
        (15, "LDST32_ABS_LO12_NC", 0xb9bf_fc04, -4),
        (16, "LDST64_ABS_LO12_NC", 0xfd3f_fc05, -8),
        (17, "LDST128_ABS_LO12_NC", 0x3dff_fc06, -16),
        (18, "TSTBR14", 0x368c_0000, -32768),
        (19, "CONDBR19", 0x54ff_ff91, -16),
        (20, "JUMP26", 0x1600_0000, -134217728),
        (21, "CALL26", 0x95ff_ffff, 134217724),
        (26, "ADR_GOT_PAGE", 0xf0ff_ffe7, -1),
        (27, "LD32_GOT_LO12_NC", 0xb97f_fce7, -4),
    ];
    let label = "Relocation[3:0]";
    for big in [false, true] {
        for file_type in [1, 2, 3] {
            for (kind, name, word, addend) in cases {
                for rela in [false, true] {
                    let mut bytes = single(32, big, file_type, 183, kind, rela);
                    put32(&mut bytes, 0x208, word, false);
                    let image = analyze(bytes);
                    let row = record(&image, label);
                    assert_eq!(row.status, StructureStatus::Interpreted, "{}", row.detail);
                    assert_eq!(
                        row.record,
                        range(RELOCATIONS as u64, if rela { 12 } else { 8 })
                    );
                    assert_eq!(row.target, Some(range(0x208, 4)));
                    assert!(
                        row.detail.contains(&format!("R_AARCH64_P32_{name};")),
                        "{}",
                        row.detail
                    );
                    let expected = if rela {
                        "; explicit addend=-7;".into()
                    } else {
                        format!("; stored raw=0x{word:X}; implicit addend={addend};")
                    };
                    assert!(row.detail.contains(&expected), "{}", row.detail);
                    assert_eq!(
                        record(&image, "Relocation[3:0].Symbol").target,
                        Some(range(SYMBOLS as u64 + 16, 16))
                    );
                    assert!(
                        image
                            .pointer_relocations
                            .iter()
                            .all(|relocation| relocation.source != range(0x208, 4))
                    );
                }
            }
        }
        for (kind, word, offset, expected) in [
            (27, 0xf97f_fce7, 8, "expected AArch64 instruction"), // LP64 GOT load
            (27, 0xb93f_fce7, 8, "expected AArch64 instruction"), // STR
            (27, 0xb97f_fce7, 9, "misaligned"),
            (27, 0xb97f_fce7, 64, "exceeds"),
            (0xfe, 0xb97f_fce7, 8, "type=254; symbol=1"),
        ] {
            for rela in [false, true] {
                let mut bytes = single(32, big, 1, 183, kind, rela);
                put32(&mut bytes, 0x208, word, false);
                put32(&mut bytes, RELOCATIONS, offset, big);
                let image = analyze(bytes);
                let row = record(&image, label);
                assert_eq!(row.status, StructureStatus::Unsupported);
                assert_eq!(row.target, None);
                assert!(row.detail.contains(expected), "{expected}: {}", row.detail);
                assert_eq!(row.record.offset, FileOffset::new(RELOCATIONS as u64));
                assert_eq!(
                    record(&image, "Relocation[3:0].Symbol").target,
                    Some(range(SYMBOLS as u64 + 16, 16))
                );
            }
        }
    }
}

#[test]
fn x86_64_call_and_got_relocations_keep_checked_four_byte_fields() {
    for (kind, name) in [
        (4, "R_X86_64_PLT32"),
        (9, "R_X86_64_GOTPCREL"),
        (41, "R_X86_64_GOTPCRELX"),
        (42, "R_X86_64_REX_GOTPCRELX"),
    ] {
        for rela in [false, true] {
            let mut bytes = single(64, false, 1, 62, kind, rela);
            put32(&mut bytes, 0x208, 0x8000_0004, false);
            let image = analyze(bytes);
            let row = record(&image, "Relocation[3:0]");
            assert_eq!(row.status, StructureStatus::Interpreted, "{}", row.detail);
            assert_eq!(row.target, Some(range(0x208, 4)));
            assert!(row.detail.contains(name), "{}", row.detail);
            if rela {
                assert!(row.detail.contains("explicit addend=-7"), "{}", row.detail);
            } else {
                assert!(
                    row.detail.contains("implicit addend=-2147483644"),
                    "{}",
                    row.detail
                );
            }
            assert_eq!(
                record(&image, "Relocation[3:0].Symbol").target,
                Some(range(SYMBOLS as u64 + 24, 24))
            );
        }
    }
}

#[test]
fn arm_call_and_jump_relocations_validate_a32_thumb_and_be8_instructions() {
    enum Encoding {
        Arm(u32),
        Thumb(u16, u16),
    }
    let cases = [
        (28, "R_ARM_CALL", Encoding::Arm(0xeb00_0002), 8),
        (28, "R_ARM_CALL", Encoding::Arm(0xebff_fffe), -8),
        (29, "R_ARM_JUMP24", Encoding::Arm(0xea00_0002), 8),
        (29, "R_ARM_JUMP24", Encoding::Arm(0x1bff_fffe), -8),
        (10, "R_ARM_THM_CALL", Encoding::Thumb(0xf000, 0xf802), 4),
        (10, "R_ARM_THM_CALL", Encoding::Thumb(0xf7ff, 0xfffe), -4),
        (30, "R_ARM_THM_JUMP24", Encoding::Thumb(0xf000, 0xb802), 4),
        (30, "R_ARM_THM_JUMP24", Encoding::Thumb(0xf7ff, 0xbffe), -4),
    ];
    // Big-endian ET_REL stores instructions in the ELF byte order. A linked
    // BE8 image keeps its data big-endian but stores instructions little-endian.
    for (elf_big, file_type, instruction_big) in
        [(false, 1, false), (true, 1, true), (true, 2, false)]
    {
        for (kind, name, encoding, addend) in &cases {
            for rela in [false, true] {
                let mut bytes = single(32, elf_big, file_type, 40, *kind, rela);
                if elf_big && file_type == 2 {
                    put32(&mut bytes, 36, 0x0080_0000, true);
                }
                match encoding {
                    Encoding::Arm(word) => {
                        put32(&mut bytes, 0x208, *word, instruction_big);
                    }
                    Encoding::Thumb(first, second) => {
                        put_thumb32(&mut bytes, 0x208, *first, *second, instruction_big);
                    }
                }
                let image = analyze(bytes);
                let row = record(&image, "Relocation[3:0]");
                assert_eq!(row.status, StructureStatus::Interpreted, "{}", row.detail);
                assert_eq!(row.target, Some(range(0x208, 4)));
                assert!(row.detail.contains(name), "{}", row.detail);
                let expected = if rela {
                    "explicit addend=-7".to_owned()
                } else {
                    format!("implicit addend={addend}")
                };
                assert!(row.detail.contains(&expected), "{}", row.detail);
                assert_eq!(
                    record(&image, "Relocation[3:0].Symbol").target,
                    Some(range(SYMBOLS as u64 + 16, 16))
                );
            }
        }
    }
}

#[test]
fn arm_instruction_relocations_reject_wrong_opcodes_and_use_thumb_alignment() {
    for (kind, word) in [
        (28, [0x00, 0x00, 0x00, 0xea]),
        (29, [0x00, 0x00, 0x00, 0xeb]),
        (10, [0x00, 0xf0, 0x02, 0xb8]),
        (30, [0x00, 0xf0, 0x02, 0xf8]),
    ] {
        for rela in [false, true] {
            let mut bytes = single(32, false, 1, 40, kind, rela);
            bytes[0x208..0x20c].copy_from_slice(&word);
            let image = analyze(bytes);
            let row = record(&image, "Relocation[3:0]");
            assert_eq!(row.status, StructureStatus::Unsupported);
            assert_eq!(row.target, None);
            assert!(
                row.detail.contains("expected Arm instruction"),
                "{}",
                row.detail
            );
        }
    }

    let mut thumb = single(32, false, 1, 40, 10, false);
    put32(&mut thumb, RELOCATIONS, 10, false);
    put_thumb32(&mut thumb, 0x20a, 0xf000, 0xf802, false);
    let image = analyze(thumb);
    assert_eq!(
        record(&image, "Relocation[3:0]").target,
        Some(range(0x20a, 4))
    );

    let mut arm = single(32, false, 1, 40, 28, false);
    put32(&mut arm, RELOCATIONS, 10, false);
    put32(&mut arm, 0x20a, 0xeb00_0002, false);
    let image = analyze(arm);
    let row = record(&image, "Relocation[3:0]");
    assert_eq!(row.status, StructureStatus::Unsupported);
    assert_eq!(row.target, None);
    assert!(row.detail.contains("misaligned"), "{}", row.detail);
}

#[test]
fn aarch64_instruction_relocations_check_instruction_bytes_and_addends() {
    // Words independently assembled with LLVM MC 23.1.6. ADRP uses the signed
    // immediate before scaling, so its -12288-byte displacement has addend -3.
    let cases = [
        (273, "LD_PREL_LO19", 0x58ff_ffa3, -12),
        (273, "LD_PREL_LO19", 0x9c00_0106, 32),
        (273, "LD_PREL_LO19", 0xd800_00e0, 28),
        (273, "LD_PREL_LO19", 0x98ff_ff87, -16),
        (274, "ADR_PREL_LO21", 0x1080_0001, -1048576),
        (274, "ADR_PREL_LO21", 0x707f_ffe1, 1048575),
        (275, "ADR_PREL_PG_HI21", 0xb0ff_ffe2, -3),
        (276, "ADR_PREL_PG_HI21_NC", 0xb000_0008, 1),
        (279, "TSTBR14", 0x368c_0000, -32768),
        (279, "TSTBR14", 0xb70b_ffe0, 32764),
        (280, "CONDBR19", 0x54ff_ff91, -16),
        (280, "CONDBR19", 0xb4ff_ff84, -16),
        (280, "CONDBR19", 0x3500_00a5, 20),
        (280, "CONDBR19", 0x547f_ffe0, 1048572),
        (282, "JUMP26", 0x1600_0000, -134217728),
        (283, "CALL26", 0x95ff_ffff, 134217724),
        (277, "ADD_ABS_LO12_NC", 0x913f_e0a3, -8),
        (277, "ADD_ABS_LO12_NC", 0x1100_a3eb, 40),
        (278, "LDST8_ABS_LO12_NC", 0x397f_fc02, -1),
        (284, "LDST16_ABS_LO12_NC", 0x793f_fc03, -2),
        (285, "LDST32_ABS_LO12_NC", 0xb9bf_fc04, -4),
        (286, "LDST64_ABS_LO12_NC", 0xfd3f_fc05, -8),
        (299, "LDST128_ABS_LO12_NC", 0x3dff_fc06, -16),
        (311, "ADR_GOT_PAGE", 0xf0ff_ffe7, -1),
        (312, "LD64_GOT_LO12_NC", 0xf97f_fce7, -8),
    ];
    for big in [false, true] {
        for file_type in [1, 2, 3] {
            for (kind, name, instruction, addend) in cases {
                for rela in [false, true] {
                    let mut bytes = single(64, big, file_type, 183, kind, rela);
                    put32(&mut bytes, 0x208, instruction, false);
                    let image = analyze(bytes);
                    let row = record(&image, "Relocation[3:0]");
                    assert_eq!(row.status, StructureStatus::Interpreted, "{}", row.detail);
                    assert_eq!(row.target, Some(range(0x208, 4)));
                    assert_eq!(row.record, range(0x300, if rela { 24 } else { 16 }));
                    assert!(
                        row.detail.contains(&format!("R_AARCH64_{name};")),
                        "{}",
                        row.detail
                    );
                    let expected = if rela {
                        "; explicit addend=-7;".into()
                    } else {
                        format!("; stored raw=0x{instruction:X}; implicit addend={addend};")
                    };
                    assert!(row.detail.contains(&expected), "{}", row.detail);
                    assert_eq!(
                        record(&image, "Relocation[3:0].Symbol").target,
                        Some(range(0x398, 24))
                    );
                    assert!(
                        image
                            .pointer_relocations
                            .iter()
                            .all(|relocation| relocation.source != range(0x208, 4))
                    );
                }
            }
        }
        for (kind, instruction, offset, expected) in [
            (283, 0x1400_0000, 8, "expected AArch64 instruction"),
            (282, 0x9400_0000, 8, "expected AArch64 instruction"),
            (273, 0xdc00_0000, 8, "expected AArch64 instruction"),
            (274, 0x9000_0000, 8, "expected AArch64 instruction"),
            (275, 0x1000_0000, 8, "expected AArch64 instruction"),
            (280, 0x3600_0000, 8, "expected AArch64 instruction"),
            (277, 0xd100_20a3, 8, "expected AArch64 instruction"), // SUB
            (277, 0x9140_20a3, 8, "expected AArch64 instruction"), // shifted ADD
            (278, 0x3861_6802, 8, "expected AArch64 instruction"), // register offset
            (284, 0x7840_2003, 8, "expected AArch64 instruction"), // unscaled offset
            (285, 0xf940_0404, 8, "expected AArch64 instruction"), // 64-bit LDR
            (286, 0xf9bf_fc00, 8, "expected AArch64 instruction"), // PRFM
            (299, 0x7dff_fc06, 8, "expected AArch64 instruction"), // reserved SIMD size
            (311, 0x1000_0007, 8, "expected AArch64 instruction"), // ADR
            (312, 0xf93f_fce7, 8, "expected AArch64 instruction"), // STR to GOT
            (312, 0xf97f_fce7, 9, "misaligned"),
            (312, 0xf97f_fce7, 64, "exceeds"),
            (283, 0x9400_0000, 9, "misaligned"),
            (283, 0x9400_0000, 64, "exceeds"),
        ] {
            for rela in [false, true] {
                let mut bytes = single(64, big, 1, 183, kind, rela);
                put32(&mut bytes, 0x208, instruction, false);
                put64(&mut bytes, RELOCATIONS, offset, big);
                let image = analyze(bytes);
                let row = record(&image, "Relocation[3:0]");
                assert_eq!(row.status, StructureStatus::Unsupported);
                assert_eq!(row.target, None);
                assert!(row.detail.contains(expected), "{expected}: {}", row.detail);
                assert_eq!(row.record.offset, FileOffset::new(0x300));
            }
        }
    }
}

#[test]
fn explicit_addends_preserve_signed_values_and_original_unsigned_field() {
    for (bits, big, value, expected) in [
        (32, false, 0x8000_0000, "-2147483648"),
        (64, true, 0x8000_0000_0000_0000, "-9223372036854775808"),
    ] {
        let mut bytes = single(bits, big, 1, if bits == 64 { 62 } else { 3 }, 1, true);
        if bits == 64 {
            put64(&mut bytes, 0x310, value, big);
        } else {
            put32(&mut bytes, 0x308, value as u32, big);
        }
        let image = analyze(bytes);
        assert!(record(&image, "Relocation[3:0]").detail.contains(expected));
        assert_eq!(
            image
                .fields
                .iter()
                .find(|field| field.name == "Relocation[3:0].Addend")
                .unwrap()
                .value,
            value
        );
    }
}

#[test]
fn arm_prel31_and_narrow_scalar_addends_are_extracted_from_their_fields() {
    for big in [false, true] {
        let mut bytes = single(32, big, 1, 40, 42, false);
        put32(&mut bytes, 0x208, 0x8000_0001, big);
        let image = analyze(bytes);
        assert!(
            record(&image, "Relocation[3:0]")
                .detail
                .contains("implicit addend=1;")
        );
        let mut bytes = single(32, big, 1, 40, 8, false);
        bytes[0x208] = 0xf0;
        let image = analyze(bytes);
        assert!(
            record(&image, "Relocation[3:0]")
                .detail
                .contains("implicit addend=-16 ")
        );
    }
}

#[test]
fn dynamic_addend_rules_keep_loader_resolver_words_distinct() {
    for (machine, bits, kind, phrase) in [
        (3, 32, 6, "addend is unused"),
        (62, 64, 7, "addend is unused"),
        (40, 32, 21, "implicit addend=305419896"),
        (40, 32, 22, "implicit addend=0 (stored resolver"),
        (183, 64, 1025, "implicit addend="),
        (183, 64, 1026, "implicit addend=0 (stored resolver"),
    ] {
        let image = analyze(single(bits, false, 2, machine, kind, false));
        assert!(
            record(&image, "Relocation[3:0]").detail.contains(phrase),
            "{}",
            record(&image, "Relocation[3:0]").detail
        );
    }
}

#[test]
fn none_has_no_patch_but_preserves_a_symbol_dependency() {
    for (machine, bits, kind) in [
        (3, 32, 0),
        (62, 64, 0),
        (40, 32, 0),
        (183, 64, 0),
        (183, 64, 256),
    ] {
        let mut bytes = single(bits, false, 1, machine, kind, true);
        if bits == 64 {
            put64(&mut bytes, 0x300, u64::MAX, false);
        } else {
            put32(&mut bytes, 0x300, u32::MAX, false);
        }
        let image = analyze(bytes);
        let relocation = record(&image, "Relocation[3:0]");
        assert_eq!(relocation.status, StructureStatus::Interpreted);
        assert_eq!(relocation.target, None);
        assert!(record(&image, "Relocation[3:0].Symbol").target.is_some());
    }
}

#[test]
fn unknown_type_and_machine_keep_raw_info_without_invented_destinations() {
    let image = analyze(elf(64, false, 1));
    assert_eq!(
        record(&image, "Relocation[3:1]").status,
        StructureStatus::Unsupported
    );
    assert_eq!(record(&image, "Relocation[3:1]").target, None);
    assert!(record(&image, "Relocation[3:1].Symbol").target.is_some());
    for (machine, bits) in [(8, 32), (8, 64), (40, 64)] {
        let image = analyze(single(bits, false, 2, machine, 1, true));
        let relocation = record(&image, "Relocation[3:0]");
        assert_eq!(relocation.target, None);
        assert!(relocation.detail.contains("r_info="));
        assert!(!relocation.detail.contains("symbol="));
        assert!(
            image
                .records
                .iter()
                .all(|row| row.name != "Relocation[3:0].Symbol")
        );
    }
}

#[test]
fn unsupported_copy_and_tlsdesc_never_guess_a_pointer_sized_patch() {
    for (machine, bits, kind) in [
        (3, 32, 5),
        (62, 64, 5),
        (62, 64, 36),
        (40, 32, 20),
        (183, 64, 1024),
        (183, 64, 1031),
        (62, 32, 24),
    ] {
        let image = analyze(single(bits, false, 2, machine, kind, true));
        assert_eq!(record(&image, "Relocation[3:0]").target, None);
        assert_eq!(
            record(&image, "Relocation[3:0]").status,
            StructureStatus::Unsupported
        );
    }
}

#[test]
fn source_error_while_checking_legacy_compression_remains_a_document_error() {
    struct Failing {
        bytes: Vec<u8>,
        names: usize,
    }
    impl ByteSource for Failing {
        fn len(&self) -> u64 {
            self.bytes.len() as u64
        }
        fn read_at(&mut self, at: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
            if at.get() == (fixtures::SECTION_NAMES + 1) as u64 {
                self.names += 1;
                if self.names > 1 {
                    return Err(std::io::Error::other(
                        "source failed on repeated name lookup",
                    ));
                }
            }
            let at = at.get() as usize;
            let count = out.len().min(self.bytes.len().saturating_sub(at));
            out[..count].copy_from_slice(&self.bytes[at..at + count]);
            Ok(count)
        }
    }
    let source = Failing {
        bytes: elf(64, false, 1),
        names: 0,
    };
    assert!(matches!(
        inspect(&mut Document::new(source), None),
        Err(FormatError::Document(_))
    ));
}

#[test]
fn raw_symbol_indices_include_unnamed_section_entries_and_empty_string_tables() {
    for bits in [32, 64] {
        let mut bytes = single(bits, false, 1, if bits == 64 { 62 } else { 3 }, 1, true);
        let at = SYMBOLS + if bits == 64 { 24 } else { 16 };
        put32(&mut bytes, at, 0, false);
        bytes[at + if bits == 64 { 4 } else { 12 }] = 3; // unnamed STT_SECTION
        section_word(&mut bytes, bits, false, 5, 20, 32, 0);
        let image = analyze(bytes);
        let symbol = record(&image, "Relocation[3:0].Symbol");
        assert_eq!(symbol.status, StructureStatus::Interpreted);
        assert_eq!(
            symbol.target,
            Some(range(at as u64, if bits == 64 { 24 } else { 16 }))
        );
        assert!(symbol.detail.contains("symbol #1 \"\""));
    }
}

#[test]
fn special_symbol_values_are_metadata_not_runtime_definitions() {
    for (index, phrase) in [
        (2, "TLS offset"),
        (3, "ABS constant"),
        (4, "COMMON allocation"),
    ] {
        let mut bytes = single(64, false, 1, 62, 1, true);
        put64(&mut bytes, 0x308, (index << 32) | 1, false);
        let image = analyze(bytes);
        let symbol = record(&image, "Relocation[3:0].Symbol");
        assert!(symbol.detail.contains(phrase));
        assert_eq!(symbol.target, Some(range(0x380 + index * 24, 24)));
        assert_eq!(
            record(&image, "Relocation[3:0]").target,
            Some(range(0x208, 8))
        );
    }
}

#[test]
fn bad_symbol_names_keep_the_exact_raw_symbol_record() {
    let mut bytes = single(64, false, 1, 62, 1, true);
    put32(&mut bytes, 0x398, u32::MAX, false);
    let image = analyze(bytes);
    let symbol = record(&image, "Relocation[3:0].Symbol");
    assert_eq!(symbol.status, StructureStatus::Unsupported);
    assert_eq!(symbol.target, Some(range(0x398, 24)));
    assert_eq!(
        record(&image, "Relocation[3:0]").target,
        Some(range(0x208, 8))
    );
}

#[test]
fn invalid_links_and_symbol_indices_fail_locally_without_losing_load_mapping() {
    for link in [3, 99] {
        let mut bytes = elf(64, false, 2);
        section_u32(&mut bytes, 64, false, 3, 24, 40, link);
        let image = analyze(bytes);
        assert_eq!(
            record(&image, "Relocation[3]").status,
            StructureStatus::Unsupported
        );
        assert_eq!(
            image.va_to_file(VirtualAddress::new(BASE + 0x208)),
            Ok(FileOffset::new(0x208))
        );
        assert_eq!(
            record(&image, "Section[3]").status,
            StructureStatus::Unsupported
        );
    }
    let mut bytes = elf(64, false, 2);
    put64(&mut bytes, 0x308, (99 << 32) | 1, false);
    let image = analyze(bytes);
    assert_eq!(record(&image, "Relocation[3:0].Symbol").target, None);
    assert_eq!(
        record(&image, "Relocation[3:0]").target,
        Some(range(0x208, 8))
    );
}

#[test]
fn patch_span_must_fit_the_whole_section_and_agree_with_its_load_mapping() {
    for file_type in [1, 2, 3] {
        let mut bytes = single(64, false, file_type, 62, 1, true);
        put64(
            &mut bytes,
            0x300,
            if file_type == 1 { 0x3c } else { BASE + 0x23c },
            false,
        );
        let image = analyze(bytes);
        assert_eq!(record(&image, "Relocation[3:0]").target, None);
    }
    let mut bytes = single(64, false, 2, 62, 1, true);
    section_word(&mut bytes, 64, false, 1, 16, 24, 0x210);
    assert_eq!(record(&analyze(bytes), "Relocation[3:0]").target, None);
}

#[test]
fn an_overlap_only_inside_the_patch_rejects_the_complete_target() {
    let mut bytes = single(64, false, 2, 62, 1, true);
    put16(&mut bytes, 56, 3, false);
    let at = 0x40 + 2 * 56;
    put32(&mut bytes, at, 1, false);
    put32(&mut bytes, at + 4, 4, false);
    for (relative, value) in [(8, 0x20a), (16, BASE + 0x20a), (32, 2), (40, 2), (48, 1)] {
        put64(&mut bytes, at + relative, value, false);
    }
    let image = analyze(bytes);
    assert_eq!(
        image.va_to_file(VirtualAddress::new(BASE + 0x208)),
        Ok(FileOffset::new(0x208))
    );
    assert_eq!(
        image.va_to_file(VirtualAddress::new(BASE + 0x20f)),
        Ok(FileOffset::new(0x20f))
    );
    assert_eq!(record(&image, "Relocation[3:0]").target, None);
    assert!(
        record(&image, "Relocation[3:0]")
            .detail
            .contains("overlapping")
    );
}

#[test]
fn tls_initialization_template_is_stored_but_tbss_has_no_bytes() {
    for file_type in [1, 2, 3] {
        let mut bytes = single(64, false, file_type, 62, 1, true);
        section_word(&mut bytes, 64, false, 1, 8, 8, 0x403);
        let image = analyze(bytes.clone());
        assert_eq!(
            record(&image, "Relocation[3:0]").target,
            Some(range(0x208, 8))
        );
        assert!(
            record(&image, "Relocation[3:0]")
                .detail
                .contains("TLS initialization template")
        );
        section_u32(&mut bytes, 64, false, 1, 4, 4, 8);
        assert_eq!(record(&analyze(bytes), "Relocation[3:0]").target, None);
    }
}

#[test]
fn both_compression_layouts_keep_headers_and_raw_payload_without_logical_targets() {
    for bits in [32, 64] {
        for big in [false, true] {
            for legacy in [false, true] {
                let bytes = if legacy {
                    fixtures::legacy_compressed(bits, big)
                } else {
                    fixtures::compressed(bits, big)
                };
                let image = analyze(bytes);
                assert_eq!(record(&image, "Section[1]").target, None);
                assert_eq!(record(&image, "Relocation[3:0]").target, None);
                let compressed = record(&image, "Section[1].Compressed");
                assert_eq!(compressed.status, StructureStatus::Unsupported);
                assert_eq!(
                    compressed.record,
                    range(0x200, if legacy || bits == 32 { 12 } else { 24 })
                );
                assert!(compressed.target.is_some());
                assert!(compressed.detail.contains("raw compressed payload"));
            }
        }
    }
}

#[test]
fn malformed_compression_and_huge_uncompressed_lengths_remain_bounded_metadata() {
    let mut bytes = fixtures::compressed(64, false);
    put64(&mut bytes, 0x208, u64::MAX, false);
    let image = analyze(bytes.clone());
    assert!(
        record(&image, "Section[1].Compressed")
            .detail
            .contains("FFFFFFFFFFFFFFFF")
    );
    section_word(&mut bytes, 64, false, 1, 20, 32, 8);
    let image = analyze(bytes);
    assert_eq!(record(&image, "Section[1].Compressed").target, None);
    let mut bytes = fixtures::legacy_compressed(64, true);
    bytes[0x200] = 0;
    let image = analyze(bytes);
    assert_eq!(record(&image, "Section[1].Compressed").target, None);
    assert_eq!(record(&image, "Relocation[3:0]").target, None);
}

#[test]
fn relr_direct_and_bitmap_words_keep_source_provenance_in_both_classes_and_orders() {
    for bits in [32, 64] {
        for big in [false, true] {
            let image = analyze(elf(bits, big, 3));
            let width = u64::from(bits / 8);
            assert_eq!(
                record(&image, "Relr[9:0:0]").record,
                range(RELR as u64, width)
            );
            assert_eq!(
                record(&image, "Relr[9:0:0]").target,
                Some(range(0x220, width))
            );
            assert_eq!(
                record(&image, "Relr[9:1:1]").record,
                range(RELR as u64 + width, width)
            );
            assert_eq!(
                record(&image, "Relr[9:1:1]").target,
                Some(range(0x220 + width, width))
            );
        }
    }
}

#[test]
fn a_leading_relr_bitmap_is_local_and_a_later_direct_word_recovers() {
    let mut bytes = elf(64, false, 3);
    put64(&mut bytes, RELR, 3, false);
    put64(&mut bytes, RELR + 8, BASE + 0x220, false);
    let image = analyze(bytes);
    let bad = record(&image, "Relr[9:0:0]");
    assert_eq!(bad.record, range(RELR as u64, 8));
    assert_eq!(bad.target, None);
    assert_eq!(bad.status, StructureStatus::Unsupported);
    assert_eq!(record(&image, "Relr[9:1:0]").target, Some(range(0x220, 8)));
}

#[test]
fn relr_overflow_and_illegal_object_kind_do_not_destroy_other_records() {
    let mut bytes = elf(64, false, 3);
    put64(&mut bytes, RELR, u64::MAX - 1, false);
    let image = analyze(bytes);
    assert_eq!(record(&image, "Relr[9:0:0]").target, None);
    assert_eq!(
        record(&image, "Section[1]").target,
        Some(range(0x200, 0x40))
    );
    let mut bytes = elf(64, false, 1);
    section_u32(&mut bytes, 64, false, 9, 4, 4, 19);
    section_word(&mut bytes, 64, false, 9, 16, 24, RELR as u64);
    section_word(&mut bytes, 64, false, 9, 20, 32, 8);
    section_word(&mut bytes, 64, false, 9, 36, 56, 8);
    assert_eq!(
        record(&analyze(bytes), "Relocation[9]").status,
        StructureStatus::Unsupported
    );
}

#[test]
fn extended_table_maximum_keeps_high_section_and_symbol_indices_navigable() {
    let mut bytes = fixtures::extended(64, true, 1);
    bytes.resize(section_header(64, 131_072), 0);
    section_word(&mut bytes, 64, true, 0, 20, 32, 131_072);
    let image = analyze(bytes);
    assert_eq!(
        record(&image, "Section[65280]").target,
        Some(range(0x280, 0x40))
    );
    assert!(
        record(&image, "Relocation[3:0].Symbol")
            .detail
            .contains("section=65280")
    );
    assert_eq!(
        image
            .fields
            .iter()
            .find(|field| field.name == "ELF.SectionHeaderCount")
            .unwrap()
            .value,
        131_072
    );
    assert!(image.records.len() < 32);
}

#[test]
fn every_retained_elf_section_record_keeps_all_stored_fields() {
    for (bits, big) in [(32, false), (32, true), (64, false), (64, true)] {
        let image = analyze(fixtures::many_sections(bits, big, 5000));
        assert_eq!(image.records.len(), MAX_FORMAT_RECORDS);
        let mut fields = image
            .header_fields()
            .filter(|field| field.name.starts_with("Section["));
        let width = if bits == 64 { 8 } else { 4 };
        let entry_size_at = if bits == 64 { 56 } else { 36 };
        for record in image
            .records
            .iter()
            .filter(|record| record.kind == StructureKind::Section)
        {
            let prefix = format!("{}.", record.name);
            for name in [
                "Name",
                "Type",
                "Flags",
                "Address",
                "Offset",
                "Size",
                "Link",
                "Info",
                "Alignment",
                "EntrySize",
            ] {
                let expected = format!("{prefix}{name}");
                let field = fields
                    .next()
                    .unwrap_or_else(|| panic!("missing {expected}"));
                assert_eq!(field.name, expected);
                if name == "EntrySize" {
                    assert_eq!(
                        field.range,
                        range(record.record.offset.get() + entry_size_at, width)
                    );
                    if record.record.offset.get() >= section_header(bits, 10) as u64 {
                        assert_eq!(field.value, HeaderFieldValue::Number(32));
                    }
                }
            }
        }
        assert!(fields.next().is_none());
        assert!(image.notes.iter().any(|note| note.contains("record limit")));
        assert_eq!(
            image.va_to_file(VirtualAddress::new(BASE + 0x208)),
            Ok(FileOffset::new(0x208))
        );
    }
}

#[test]
fn elf_load_fields_remain_available_after_the_structure_record_limit() {
    let program_at = 0x800;
    let load_at = program_at + MAX_FORMAT_RECORDS * 56;
    let mut bytes = elf(64, false, 2);
    let load_header = bytes[0x40..0x40 + 56].to_vec();
    bytes.resize(load_at + 56, 0);
    put64(&mut bytes, 32, program_at as u64, false);
    put16(&mut bytes, 56, (MAX_FORMAT_RECORDS + 1) as u16, false);
    for offset in (program_at..load_at).step_by(56) {
        put32(&mut bytes, offset, 4, false); // PT_NOTE with an empty payload.
    }
    bytes[load_at..].copy_from_slice(&load_header);
    let image = analyze(bytes);
    assert_eq!(image.records.len(), MAX_FORMAT_RECORDS);
    assert_eq!(image.regions[0].header, range(load_at as u64, 56));
    let prefix = format!("Program[{MAX_FORMAT_RECORDS}].");
    let load_fields: Vec<_> = image
        .header_fields()
        .filter(|field| field.name.starts_with(&prefix))
        .collect();
    assert_eq!(load_fields.len(), 8);
    let physical = load_fields
        .iter()
        .find(|field| field.name.ends_with(".PhysicalAddress"))
        .unwrap();
    assert_eq!(physical.value, HeaderFieldValue::Number(BASE));
    assert_eq!(physical.range, range((load_at + 24) as u64, 8));
    assert_eq!(
        image.va_to_file(VirtualAddress::new(BASE + 0x208)),
        Ok(FileOffset::new(0x208))
    );
}

#[test]
fn oversized_optional_padded_section_table_is_rejected_before_bulk_io() {
    use std::{cell::Cell, io, rc::Rc};
    struct Sparse {
        header: Vec<u8>,
        reads: Rc<Cell<usize>>,
    }
    impl ByteSource for Sparse {
        fn len(&self) -> u64 {
            1_u64 << 40
        }
        fn read_at(&mut self, at: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            self.reads.set(self.reads.get() + out.len());
            out.fill(0);
            if at.get() < self.header.len() as u64 {
                let at = at.get() as usize;
                let count = out.len().min(self.header.len() - at);
                out[..count].copy_from_slice(&self.header[at..at + count]);
            }
            Ok(out.len())
        }
    }
    let mut header = elf(64, false, 2);
    put16(&mut header, 58, 512, false);
    put16(&mut header, 60, 0, false);
    section_word(&mut header, 64, false, 0, 20, 32, 65536);
    let reads = Rc::new(Cell::new(0));
    let source = Sparse {
        header,
        reads: reads.clone(),
    };
    let image = inspect(&mut Document::new(source), None).unwrap().unwrap();
    assert!(reads.get() < 4096);
    assert!(
        image
            .notes
            .iter()
            .any(|note| note.contains("section inventory unavailable"))
    );
    assert_eq!(
        image.va_to_file(VirtualAddress::new(BASE + 0x208)),
        Ok(FileOffset::new(0x208))
    );
}

#[test]
fn elf_table_rows_keep_stored_values_and_point_at_their_records() {
    for bits in [32, 64] {
        for file_type in [1, 2] {
            let image = analyze(elf(bits, false, file_type));
            let sections = image.elf_sections();
            assert_eq!(sections.len(), 10, "ELF{bits} type {file_type}");
            for (row, section) in sections.iter().enumerate() {
                assert_eq!(section.index, row);
                // The object's trailing SHT_NULL entry has a row but no record.
                let Some(record) = section.record else {
                    assert_eq!((file_type, row, section.kind), (1, 9, 0));
                    continue;
                };
                let record = &image.records[record];
                assert_eq!(record.kind, StructureKind::Section);
                assert_eq!(record.name, format!("Section[{row}]"));
            }
            let symtab = &sections[4];
            assert_eq!(
                (symtab.name.as_str(), symtab.kind, symtab.link, symtab.info),
                (".symtab", 2, 5, 1)
            );
            let programs = image.elf_programs();
            if file_type == 1 {
                assert!(programs.is_empty());
                continue;
            }
            assert_eq!(programs.len(), 2);
            let tls = &programs[1];
            assert_eq!((tls.kind, tls.flags, tls.file_size), (7, 4, 0));
            for program in programs {
                assert_eq!(image.records[program.record].kind, StructureKind::Segment);
            }
        }
    }
}
