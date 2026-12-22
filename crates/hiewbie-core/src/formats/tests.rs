//! All fixtures are generated from documented integer fields; no binary samples
//! or proprietary program material are imported.

use std::{cell::Cell, io, rc::Rc};

use super::*;
use crate::MemorySource;

fn put16(bytes: &mut [u8], at: usize, value: u16, endian: Endian) {
    bytes[at..at + 2].copy_from_slice(&match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    });
}
fn put32(bytes: &mut [u8], at: usize, value: u32, endian: Endian) {
    bytes[at..at + 4].copy_from_slice(&match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    });
}
fn put64(bytes: &mut [u8], at: usize, value: u64, endian: Endian) {
    bytes[at..at + 8].copy_from_slice(&match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    });
}

fn pe_fixture(bits: u8) -> Vec<u8> {
    let endian = Endian::Little;
    let mut bytes = vec![0; 0x600];
    bytes[..2].copy_from_slice(b"MZ");
    put32(&mut bytes, 0x3c, 0x80, endian);
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    put16(
        &mut bytes,
        0x84,
        if bits == 64 { 0x8664 } else { 0x14c },
        endian,
    );
    put16(&mut bytes, 0x86, 1, endian);
    let size = if bits == 64 { 112 } else { 96 };
    put16(&mut bytes, 0x94, size, endian);
    let optional = 0x98;
    put16(
        &mut bytes,
        optional,
        if bits == 64 { 0x20b } else { 0x10b },
        endian,
    );
    put32(&mut bytes, optional + 16, 0x1000, endian);
    if bits == 64 {
        put64(&mut bytes, optional + 24, 0x1_4000_0000, endian);
    } else {
        put32(&mut bytes, optional + 28, 0x40_0000, endian);
    }
    put32(&mut bytes, optional + 32, 0x1000, endian);
    put32(&mut bytes, optional + 36, 0x200, endian);
    put32(&mut bytes, optional + 56, 0x3000, endian);
    put32(&mut bytes, optional + 60, 0x200, endian);
    let section = optional + usize::from(size);
    bytes[section..section + 5].copy_from_slice(b".text");
    put32(&mut bytes, section + 8, 0x300, endian);
    put32(&mut bytes, section + 12, 0x1000, endian);
    put32(&mut bytes, section + 16, 0x200, endian);
    put32(&mut bytes, section + 20, 0x200, endian);
    put32(&mut bytes, section + 36, 0x6000_0020, endian);
    bytes[0x200..0x203].copy_from_slice(&[0x90, 0xeb, 0xfd]);
    bytes
}

fn elf_fixture(bits: u8, endian: Endian) -> Vec<u8> {
    let mut bytes = vec![0; 0x300];
    bytes[..4].copy_from_slice(b"\x7fELF");
    bytes[4] = if bits == 64 { 2 } else { 1 };
    bytes[5] = if endian == Endian::Little { 1 } else { 2 };
    bytes[6] = 1;
    put16(&mut bytes, 16, 2, endian);
    put16(&mut bytes, 18, if bits == 64 { 183 } else { 40 }, endian);
    put32(&mut bytes, 20, 1, endian);
    let at = if bits == 64 { 64 } else { 52 };
    if bits == 64 {
        put64(&mut bytes, 24, 0x40_0100, endian);
        put64(&mut bytes, 32, at as u64, endian);
        put16(&mut bytes, 52, 64, endian);
        put16(&mut bytes, 54, 56, endian);
        put16(&mut bytes, 56, 1, endian);
        put32(&mut bytes, at, 1, endian);
        put32(&mut bytes, at + 4, 5, endian);
        put64(&mut bytes, at + 8, 0, endian);
        put64(&mut bytes, at + 16, 0x40_0000, endian);
        put64(&mut bytes, at + 32, 0x300, endian);
        put64(&mut bytes, at + 40, 0x400, endian);
        put64(&mut bytes, at + 48, 0x1000, endian);
    } else {
        put32(&mut bytes, 24, 0x40_0100, endian);
        put32(&mut bytes, 28, at as u32, endian);
        put16(&mut bytes, 40, 52, endian);
        put16(&mut bytes, 42, 32, endian);
        put16(&mut bytes, 44, 1, endian);
        put32(&mut bytes, at, 1, endian);
        put32(&mut bytes, at + 4, 0, endian);
        put32(&mut bytes, at + 8, 0x40_0000, endian);
        put32(&mut bytes, at + 16, 0x300, endian);
        put32(&mut bytes, at + 20, 0x400, endian);
        put32(&mut bytes, at + 24, 5, endian);
        put32(&mut bytes, at + 28, 0x1000, endian);
    }
    bytes
}

fn macho_fixture(bits: u8, endian: Endian, cpu: u32) -> Vec<u8> {
    let mut bytes = vec![0; 0x200];
    put32(
        &mut bytes,
        0,
        if bits == 64 { 0xfeed_facf } else { 0xfeed_face },
        endian,
    );
    put32(&mut bytes, 4, cpu, endian);
    put32(&mut bytes, 12, 2, endian);
    put32(&mut bytes, 16, 2, endian);
    let at = if bits == 64 { 32 } else { 28 };
    let segment_size = if bits == 64 { 72 } else { 56 };
    put32(&mut bytes, 20, segment_size as u32 + 24, endian);
    put32(&mut bytes, at, if bits == 64 { 0x19 } else { 1 }, endian);
    put32(&mut bytes, at + 4, segment_size as u32, endian);
    bytes[at + 8..at + 14].copy_from_slice(b"__TEXT");
    if bits == 64 {
        put64(&mut bytes, at + 24, 0x1_0000_0000, endian);
        put64(&mut bytes, at + 32, 0x1000, endian);
        put64(&mut bytes, at + 48, 0x200, endian);
        put32(&mut bytes, at + 56, 7, endian);
        put32(&mut bytes, at + 60, 5, endian);
    } else {
        put32(&mut bytes, at + 24, 0x1000, endian);
        put32(&mut bytes, at + 28, 0x1000, endian);
        put32(&mut bytes, at + 36, 0x200, endian);
        put32(&mut bytes, at + 40, 7, endian);
        put32(&mut bytes, at + 44, 5, endian);
    }
    let main = at + segment_size;
    put32(&mut bytes, main, 0x8000_0028, endian);
    put32(&mut bytes, main + 4, 24, endian);
    put64(&mut bytes, main + 8, 0x100, endian);
    bytes
}

fn fat_fixture(fat64: bool, endian: Endian) -> Vec<u8> {
    let mut bytes = vec![0; 0x600];
    put32(
        &mut bytes,
        0,
        if fat64 { 0xcafe_babf } else { 0xcafe_babe },
        endian,
    );
    put32(&mut bytes, 4, 2, endian);
    for (index, cpu) in [0x0100_0007, 0x0100_000c].into_iter().enumerate() {
        let at = 8 + index * if fat64 { 32 } else { 20 };
        let offset = 0x200 + index * 0x200;
        put32(&mut bytes, at, cpu, endian);
        if fat64 {
            put64(&mut bytes, at + 8, offset as u64, endian);
            put64(&mut bytes, at + 16, 0x200, endian);
            put32(&mut bytes, at + 24, 9, endian);
        } else {
            put32(&mut bytes, at + 8, offset as u32, endian);
            put32(&mut bytes, at + 12, 0x200, endian);
            put32(&mut bytes, at + 16, 9, endian);
        }
        bytes[offset..offset + 0x200].copy_from_slice(&macho_fixture(64, Endian::Little, cpu));
    }
    bytes
}

fn analyze(bytes: Vec<u8>) -> Result<Option<Executable>, FormatError> {
    inspect(&mut Document::new(MemorySource::new(bytes)), None)
}

#[test]
fn raw_detection_preserves_document_and_empty_input() {
    for bytes in [vec![], vec![0x90], b"ordinary data".to_vec()] {
        let mut document = Document::new(MemorySource::new(bytes.clone()));
        assert_eq!(inspect(&mut document, None).unwrap(), None);
        assert_eq!(document.source().as_slice(), bytes);
        assert_eq!(document.generation(), 0);
    }
}

#[test]
fn pe_widths_have_distinct_addresses_and_backing_fields() {
    for bits in [32, 64] {
        let image = analyze(pe_fixture(bits)).unwrap().unwrap();
        let base = if bits == 64 { 0x1_4000_0000 } else { 0x40_0000 };
        assert_eq!(image.bitness, bits);
        assert_eq!(image.entry, Some(VirtualAddress::new(base + 0x1000)));
        assert_eq!(
            image.file_to_va(FileOffset::new(0x201)),
            Ok(VirtualAddress::new(base + 0x1001))
        );
        assert_eq!(
            image.va_to_file(VirtualAddress::new(base + 0x1001)),
            Ok(FileOffset::new(0x201))
        );
        assert_eq!(
            image.file_to_va(FileOffset::new(0x10)),
            Ok(VirtualAddress::new(base + 0x10))
        );
        assert_eq!(image.rva_to_va(Rva::new(0x1000)), Ok(image.entry.unwrap()));
        assert_eq!(image.va_to_rva(image.entry.unwrap()), Ok(Rva::new(0x1000)));
        let field = image
            .fields
            .iter()
            .find(|field| field.name == "Optional.AddressOfEntryPoint")
            .unwrap();
        assert_eq!(
            field.range,
            FileRange {
                offset: FileOffset::new(0xa8),
                len: 4
            }
        );
        assert!(image.regions[1].executable);
        assert!(!image.regions[1].writable);
    }
}

#[test]
fn pe_section_fields_remain_complete_at_the_load_region_limit() {
    let count = MAX_FORMAT_ENTRIES - 1;
    for machine in [0x14c, 0x8664] {
        let (bytes, last) =
            crate::pe_directory_fixture::many_sections_sample(machine, count as u16);
        let raw_end = bytes.len() - 16;
        let image = analyze(bytes).unwrap().unwrap();
        assert_eq!(image.regions.len(), MAX_FORMAT_ENTRIES);
        assert_eq!(
            image
                .fields
                .iter()
                .filter(|field| field.name.starts_with("Section["))
                .count(),
            count * 10
        );
        for (name, value, offset, width) in [
            ("Name", u64::from_be_bytes(*b".last\0\0\0"), 0, 8),
            ("VirtualSize", 0x20, 8, 4),
            (
                "VirtualAddress",
                ((last + 40).next_multiple_of(0x1000)) as u64,
                12,
                4,
            ),
            ("SizeOfRawData", 0x200, 16, 4),
            ("PointerToRawData", (raw_end - 0x200) as u64, 20, 4),
            ("PointerToRelocations", raw_end as u64, 24, 4),
            ("PointerToLinenumbers", (raw_end + 10) as u64, 28, 4),
            ("NumberOfRelocations", 1, 32, 2),
            ("NumberOfLinenumbers", 1, 34, 2),
            ("Characteristics", 0x6000_0020, 36, 4),
        ] {
            let name = format!("Section[{}].{name}", count - 1);
            let field = image
                .fields
                .iter()
                .find(|field| field.name == name)
                .expect(&name);
            assert_eq!(field.value, value, "{name}");
            assert_eq!(
                field.range,
                FileRange {
                    offset: FileOffset::new((last + offset) as u64),
                    len: width
                }
            );
        }
        assert_eq!(
            image.va_to_file(image.entry.unwrap()),
            Ok(FileOffset::new((raw_end - 0x200) as u64))
        );
    }

    let (beyond_limit, _) =
        crate::pe_directory_fixture::many_sections_sample(0x14c, MAX_FORMAT_ENTRIES as u16);
    assert!(matches!(
        analyze(beyond_limit),
        Err(FormatError::Limit {
            resource: "load regions",
            limit: MAX_FORMAT_ENTRIES
        })
    ));
}

#[test]
fn zero_fill_and_file_overlays_have_no_invented_mapping() {
    let image = analyze(pe_fixture(32)).unwrap().unwrap();
    assert_eq!(
        image.va_to_file(VirtualAddress::new(0x40_1250)),
        Err(AddressError::ZeroFill)
    );
    assert_eq!(
        image.file_to_va(FileOffset::new(0x500)),
        Err(AddressError::Unmapped)
    );
    assert_eq!(
        image.va_to_file(VirtualAddress::new(0x40_1300)),
        Err(AddressError::Unmapped)
    );
    assert_eq!(
        image.va_to_rva(VirtualAddress::new(0)),
        Err(AddressError::Unmapped)
    );
}

#[test]
fn pe_raw_alignment_padding_is_not_virtual_data() {
    let mut bytes = pe_fixture(32);
    put32(&mut bytes, 0xf8 + 8, 0x80, Endian::Little);
    let image = analyze(bytes).unwrap().unwrap();
    assert_eq!(
        image.file_to_va(FileOffset::new(0x27f)),
        Ok(VirtualAddress::new(0x40_107f))
    );
    assert_eq!(
        image.file_to_va(FileOffset::new(0x280)),
        Err(AddressError::Unmapped)
    );
    assert_eq!(
        image.va_to_file(VirtualAddress::new(0x40_1080)),
        Err(AddressError::Unmapped)
    );
}

#[test]
fn overlapping_pe_regions_are_ambiguous_in_both_domains() {
    let mut bytes = pe_fixture(32);
    put16(&mut bytes, 0x86, 2, Endian::Little);
    bytes.copy_within(0xf8..0xf8 + 40, 0xf8 + 40);
    let image = analyze(bytes).unwrap().unwrap();
    assert_eq!(
        image.file_to_va(FileOffset::new(0x200)),
        Err(AddressError::Ambiguous)
    );
    assert_eq!(
        image.va_to_file(VirtualAddress::new(0x40_1000)),
        Err(AddressError::Ambiguous)
    );
    assert_eq!(
        image.va_to_file(VirtualAddress::new(0x40_1250)),
        Err(AddressError::Ambiguous)
    );
}

#[test]
fn malformed_pe_required_ranges_and_machine_width_are_rejected() {
    let mut mutations = Vec::new();
    let mut bytes = pe_fixture(64);
    put64(&mut bytes, 0x98 + 24, u64::MAX - 0x100, Endian::Little);
    mutations.push(bytes);
    let mut bytes = pe_fixture(32);
    put16(&mut bytes, 0x84, 0x8664, Endian::Little);
    mutations.push(bytes);
    let mut bytes = pe_fixture(32);
    put32(&mut bytes, 0x98 + 28, 0xffff_f000, Endian::Little);
    mutations.push(bytes);
    for bytes in mutations {
        assert!(matches!(analyze(bytes), Err(FormatError::Invalid { .. })));
    }
}

#[test]
fn elf_unusual_versions_keep_the_stored_values_and_checked_mappings() {
    for bits in [32, 64] {
        for endian in [Endian::Little, Endian::Big] {
            for (ident, version) in [(7, 1), (1, 0x0102_0304), (0, 0), (1, 1)] {
                let mut bytes = elf_fixture(bits, endian);
                bytes[6] = ident;
                put32(&mut bytes, 20, version, endian);
                let image = analyze(bytes).unwrap().unwrap();
                assert_eq!(image.bitness, bits);
                assert_eq!(image.endian, endian);
                assert_eq!(image.elf_programs().len(), 1);
                assert_eq!(
                    image.va_to_file(VirtualAddress::new(0x40_0100)),
                    Ok(FileOffset::new(0x100))
                );
                for (field, label, value, offset) in [
                    (
                        "ELF.IdentificationVersion",
                        "EI_VERSION",
                        u64::from(ident),
                        6,
                    ),
                    ("ELF.HeaderVersion", "e_version", u64::from(version), 20),
                ] {
                    let stored = image.fields.iter().find(|f| f.name == field).unwrap();
                    assert_eq!((stored.value, stored.range.offset.get()), (value, offset));
                    let note = image.notes.iter().find(|note| note.contains(label));
                    if value == 1 {
                        assert!(note.is_none());
                    } else {
                        let note = note.unwrap();
                        assert!(
                            note.contains(&format!("0x{value:X}")) && note.contains("expected 1"),
                            "{note}"
                        );
                    }
                }
            }
            for index in [4, 5, if bits == 64 { 54 } else { 42 }] {
                let mut bytes = elf_fixture(bits, endian);
                bytes[6] = 7;
                put32(&mut bytes, 20, 2, endian);
                if index > 5 {
                    put16(&mut bytes, index, 1, endian);
                } else {
                    bytes[index] = 0;
                }
                assert!(analyze(bytes).is_err());
            }
        }
    }
}

#[test]
fn elf_header_strides_report_both_sizes_without_inventing_empty_tables() {
    for bits in [32, 64] {
        for endian in [Endian::Little, Endian::Big] {
            let (ph, sh, at) = if bits == 64 {
                (56, 64, 54)
            } else {
                (32, 40, 42)
            };
            for (field, expected, size_at) in [("e_phentsize", ph, at), ("e_shentsize", sh, at + 4)]
            {
                for count in [0, 1] {
                    for stored in [0, 1, expected - 1, expected, expected + 1, expected * 2] {
                        let mut bytes = elf_fixture(bits, endian);
                        put16(&mut bytes, size_at, stored, endian);
                        put16(&mut bytes, size_at + 2, count, endian);
                        if field == "e_shentsize" && count > 0 {
                            if bits == 64 {
                                put64(&mut bytes, 40, 0x200, endian);
                            } else {
                                put32(&mut bytes, 32, 0x200, endian);
                            }
                        }
                        let result = analyze(bytes);
                        let bad = count > 0 && stored < expected;
                        let problem = if bad && field == "e_phentsize" {
                            result.unwrap_err().to_string()
                        } else {
                            let image = result.unwrap().unwrap();
                            if field == "e_phentsize" {
                                assert_eq!(image.elf_programs().len(), usize::from(count));
                            } else if bad {
                                assert!(image.elf_sections().is_empty());
                                assert!(image.notes.iter().any(|note| {
                                    note.contains("section inventory unavailable")
                                }));
                            } else {
                                assert_eq!(image.elf_sections().len(), usize::from(count));
                            }
                            image.notes.join("\n")
                        };
                        if stored == expected || (stored == 0 && count == 0) {
                            assert!(!problem.contains(field), "{problem}");
                        } else {
                            assert!(
                                problem.contains(&format!("{field} is {stored}"))
                                    && problem.contains(&format!("expected {expected}")),
                                "ELF{bits} {endian:?} {field}={stored} count={count}: {problem}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn elf_padded_strides_locate_the_second_record_in_each_table() {
    for bits in [32, 64] {
        for endian in [Endian::Little, Endian::Big] {
            let mut bytes = elf_fixture(bits, endian);
            let (header, size_at, ph_stride, sh_stride) = if bits == 64 {
                put64(&mut bytes, 40, 0x200, endian);
                (64, 54, 64, 80)
            } else {
                put32(&mut bytes, 32, 0x200, endian);
                (52, 42, 40, 48)
            };
            for (at, stride) in [(size_at, ph_stride), (size_at + 4, sh_stride)] {
                put16(&mut bytes, at, stride, endian);
                put16(&mut bytes, at + 2, 2, endian);
            }
            let program = header + usize::from(ph_stride);
            let section = 0x200 + usize::from(sh_stride);
            put32(&mut bytes, program, 4, endian); // PT_NOTE
            put32(&mut bytes, section + 4, 1, endian); // SHT_PROGBITS
            let image = analyze(bytes).unwrap().unwrap();
            let ph = &image.elf_programs()[1];
            let sh = &image.elf_sections()[1];
            assert_eq!((ph.kind, sh.kind), (4, 1));
            for (record, offset) in [(ph.record, program), (sh.record.unwrap(), section)] {
                assert_eq!(
                    image.records[record].record.offset,
                    FileOffset::new(offset as u64)
                );
            }
            assert_eq!(image.elf_header_notes().count(), 2);
        }
    }
}

#[test]
fn elf_widths_and_byte_orders_use_target_metadata() {
    for bits in [32, 64] {
        for endian in [Endian::Little, Endian::Big] {
            let image = analyze(elf_fixture(bits, endian)).unwrap().unwrap();
            assert_eq!(image.bitness, bits);
            assert_eq!(image.endian, endian);
            assert_eq!(
                image.machine,
                if bits == 64 {
                    Machine::Aarch64
                } else {
                    Machine::Arm
                }
            );
            assert_eq!(image.entry, Some(VirtualAddress::new(0x40_0100)));
            assert_eq!(
                image.va_to_file(image.entry.unwrap()),
                Ok(FileOffset::new(0x100))
            );
            assert_eq!(
                image.file_to_va(FileOffset::new(0x100)),
                image.entry.ok_or(AddressError::Unmapped)
            );
            assert_eq!(
                image.va_to_file(VirtualAddress::new(0x40_0300)),
                Err(AddressError::ZeroFill)
            );
            assert_eq!(image.rva_to_va(Rva::new(0)), Err(AddressError::NoImageBase));
        }
    }
}

#[test]
fn elf_header_fields_link_to_identification_flags_and_table_sizes() {
    for bits in [32, 64] {
        for endian in [Endian::Little, Endian::Big] {
            let mut bytes = elf_fixture(bits, endian);
            let (flags_at, header_size, program_stride, section_stride) = if bits == 64 {
                (48, 64, 56, 64)
            } else {
                (36, 52, 32, 40)
            };
            bytes[7..9].copy_from_slice(&[0x09, 0x03]);
            bytes[9..16].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7]);
            put16(&mut bytes, 18, if bits == 64 { 62 } else { 3 }, endian);
            put32(&mut bytes, flags_at, 0xa401_b2c3, endian);
            put16(&mut bytes, flags_at + 10, section_stride, endian);
            let image = analyze(bytes).unwrap().unwrap();
            for (name, value, offset, width) in [
                ("ELF.Magic", 0x7f45_4c46, 0, 4),
                ("ELF.IdentificationVersion", 1, 6, 1),
                ("ELF.OsAbi", 9, 7, 1),
                ("ELF.AbiVersion", 3, 8, 1),
                ("ELF.IdentificationPadding", 0x0001_0203_0405_0607, 9, 7),
                ("ELF.HeaderVersion", 1, 20, 4),
                ("ELF.Flags", 0xa401_b2c3, flags_at as u64, 4),
                ("ELF.HeaderSize", header_size, flags_at as u64 + 4, 2),
                (
                    "ELF.ProgramHeaderEntrySize",
                    program_stride,
                    flags_at as u64 + 6,
                    2,
                ),
                (
                    "ELF.SectionHeaderEntrySize",
                    u64::from(section_stride),
                    flags_at as u64 + 10,
                    2,
                ),
            ] {
                let field = image
                    .fields
                    .iter()
                    .find(|field| field.name == name)
                    .unwrap_or_else(|| panic!("missing {name} in ELF{bits} {endian:?}"));
                assert_eq!(
                    (field.value, field.range.offset.get(), field.range.len),
                    (value, offset, width)
                );
            }
        }
    }
}

#[test]
fn elf_alignment_virtual_overflow_and_table_extents_are_checked() {
    let mut mutations = Vec::new();
    let mut bytes = elf_fixture(64, Endian::Little);
    put64(&mut bytes, 64 + 48, 3, Endian::Little);
    mutations.push(bytes);
    let mut bytes = elf_fixture(64, Endian::Little);
    put64(&mut bytes, 64 + 16, u64::MAX - 0x100, Endian::Little);
    put64(&mut bytes, 64 + 48, 1, Endian::Little);
    mutations.push(bytes);
    let mut bytes = elf_fixture(32, Endian::Little);
    put32(&mut bytes, 52 + 8, 0xffff_ff00, Endian::Little);
    put32(&mut bytes, 52 + 28, 1, Endian::Little);
    mutations.push(bytes);
    let mut bytes = elf_fixture(64, Endian::Little);
    put64(&mut bytes, 64 + 32, 0x500, Endian::Little);
    mutations.push(bytes);
    for bytes in mutations {
        let image = analyze(bytes).unwrap().unwrap();
        assert!(image.regions.is_empty());
        assert_eq!(image.records[0].status, StructureStatus::Unsupported);
        assert!(image.records[0].target.is_none());
        assert!(image.file_layout().unwrap().inventory_incomplete());
        assert!(
            image
                .fields
                .iter()
                .any(|field| field.name == "Program[0].Alignment")
        );
    }
    let mut bytes = elf_fixture(64, Endian::Little);
    put64(&mut bytes, 32, u64::MAX - 8, Endian::Little);
    assert!(matches!(analyze(bytes), Err(FormatError::Invalid { .. })));
}

#[test]
fn elf_unknown_machine_and_invalid_optional_extended_count_keep_the_load_map() {
    let mut bytes = elf_fixture(64, Endian::Little);
    put16(&mut bytes, 18, 243, Endian::Little);
    let image = analyze(bytes.clone()).unwrap().unwrap();
    assert_eq!(image.machine, Machine::Other(243));
    put64(&mut bytes, 40, 0x200, Endian::Little);
    put16(&mut bytes, 58, 64, Endian::Little);
    let image = analyze(bytes).unwrap().unwrap();
    assert_eq!(image.machine, Machine::Other(243));
    assert_eq!(
        image.va_to_file(VirtualAddress::new(0x40_0100)),
        Ok(FileOffset::new(0x100))
    );
    assert!(
        image
            .notes
            .iter()
            .any(|note| note.contains("invalid extended ELF section count"))
    );
}

#[test]
fn elf_extended_program_counts_reach_the_last_load_and_keep_count_provenance() {
    let count = 0xffff;
    for bits in [32, 64] {
        for endian in [Endian::Little, Endian::Big] {
            let mut bytes = elf_fixture(bits, endian);
            let (header, program_size, section_size, count_at, info_at) = if bits == 64 {
                (64, 56, 64, 56, 44)
            } else {
                (52, 32, 40, 44, 28)
            };
            let programs = bytes.len();
            let sections = programs + count * program_size;
            bytes.resize(sections + section_size, 0);
            bytes.copy_within(header..header + program_size, sections - program_size);
            put16(&mut bytes, count_at, 0xffff, endian);
            put16(&mut bytes, count_at + 2, section_size as u16, endian);
            put16(&mut bytes, count_at + 4, 1, endian);
            put32(&mut bytes, sections + info_at, count as u32, endian);
            if bits == 64 {
                put64(&mut bytes, 32, programs as u64, endian);
                put64(&mut bytes, 40, sections as u64, endian);
            } else {
                put32(&mut bytes, 28, programs as u32, endian);
                put32(&mut bytes, 32, sections as u32, endian);
            }
            let image = analyze(bytes.clone()).unwrap().unwrap();
            let field = image
                .fields
                .iter()
                .find(|field| field.name == "ELF.ProgramHeaderCount")
                .unwrap();
            assert_eq!(field.value, count as u64);
            assert_eq!(field.range.offset.get(), (sections + info_at) as u64);
            assert_eq!(field.range.len, 4);
            let encoded = image
                .fields
                .iter()
                .find(|field| field.name == "ELF.ProgramHeaderCountEncoded")
                .unwrap();
            assert_eq!(encoded.value, 0xffff);
            assert_eq!(encoded.range.offset.get(), count_at as u64);
            assert_eq!(encoded.range.len, 2);
            assert_eq!(image.regions.len(), 1);
            assert_eq!(
                image.regions[0].header.offset.get(),
                (sections - program_size) as u64
            );
            assert_eq!(
                image.va_to_file(VirtualAddress::new(0x40_0100)),
                Ok(FileOffset::new(0x100))
            );

            put32(&mut bytes, sections + info_at, u32::MAX, endian);
            assert!(matches!(
                analyze(bytes.clone()),
                Err(FormatError::Limit {
                    resource: "ELF header table entries",
                    ..
                })
            ));
            put32(&mut bytes, sections + info_at, count as u32 + 100, endian);
            assert!(matches!(
                analyze(bytes),
                Err(FormatError::Invalid {
                    message: "invalid ELF header table extent or stride",
                    ..
                })
            ));
        }
    }
}

#[test]
fn elf_damaged_loads_cannot_consume_the_late_load_field_budget() {
    let endian = Endian::Little;
    let count = 0xffff;
    let header = 64;
    let stride = 56;
    let mut bytes = elf_fixture(64, endian);
    let programs = bytes.len();
    let sections = programs + count * stride;
    bytes.resize(sections + 64, 0);
    bytes.copy_within(header..header + stride, sections - stride);
    put64(&mut bytes, 32, programs as u64, endian);
    put64(&mut bytes, 40, sections as u64, endian);
    put16(&mut bytes, 56, count as u16, endian);
    put16(&mut bytes, 58, 64, endian);
    put16(&mut bytes, 60, 1, endian);
    put32(&mut bytes, sections + 44, count as u32, endian);
    for index in 0..10_000 {
        let at = programs + index * stride;
        put32(&mut bytes, at, 1, endian);
        put64(&mut bytes, at + 48, 3, endian);
    }

    let image = analyze(bytes).unwrap().unwrap();
    assert_eq!(image.records.len(), MAX_FORMAT_RECORDS);
    assert_eq!(image.regions.len(), 1);
    assert_eq!(
        image.va_to_file(VirtualAddress::new(0x40_0100)),
        Ok(FileOffset::new(0x100))
    );
    let name = format!("Program[{}].Alignment", count - 1);
    let field = image
        .fields
        .iter()
        .find(|field| field.name == name)
        .unwrap();
    assert_eq!(field.range.offset, FileOffset::new((sections - 8) as u64));
    assert_eq!(field.value, 0x1000);
    assert!(
        image
            .notes
            .iter()
            .any(|note| note.contains("10000 invalid load descriptors"))
    );
}

#[test]
fn elf_extended_padded_program_table_obeys_its_byte_budget() {
    let mut bytes = elf_fixture(64, Endian::Little);
    let stride = 144;
    let count = 0xffff;
    let programs = bytes.len();
    let sections = programs + count * stride;
    bytes.resize(sections + 64, 0);
    put64(&mut bytes, 32, programs as u64, Endian::Little);
    put64(&mut bytes, 40, sections as u64, Endian::Little);
    put16(&mut bytes, 54, stride as u16, Endian::Little);
    put16(&mut bytes, 56, 0xffff, Endian::Little);
    put16(&mut bytes, 58, 64, Endian::Little);
    put16(&mut bytes, 60, 1, Endian::Little);
    put32(&mut bytes, sections + 44, count as u32, Endian::Little);
    assert!(matches!(
        analyze(bytes),
        Err(FormatError::Limit {
            resource: "read bytes",
            limit: MAX_ELF_PROGRAM_READ_BYTES
        })
    ));
}

#[test]
fn elf_overlaps_preserve_inspection_and_reject_ambiguous_translation() {
    let mut bytes = elf_fixture(64, Endian::Little);
    put16(&mut bytes, 56, 2, Endian::Little);
    bytes.copy_within(64..120, 120);
    let image = analyze(bytes).unwrap().unwrap();
    assert_eq!(
        image.va_to_file(VirtualAddress::new(0x40_0100)),
        Err(AddressError::Ambiguous)
    );
}

#[test]
fn entry_navigation_rejects_physical_aliases_in_pe_and_elf() {
    let endian = Endian::Little;
    let mut pe = pe_fixture(32);
    put16(&mut pe, 0x86, 2, endian);
    pe.copy_within(0xf8..0xf8 + 40, 0xf8 + 40);
    put32(&mut pe, 0xf8 + 40 + 12, 0x800, endian);

    let mut elf = elf_fixture(64, endian);
    put16(&mut elf, 56, 2, endian);
    elf.copy_within(64..120, 120);
    put64(&mut elf, 120 + 16, 0x50_0000, endian);
    for bytes in [pe, elf] {
        let mut editor = crate::Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        let offset = image.va_to_file(image.entry.unwrap()).unwrap();
        assert_eq!(image.file_to_va(offset), Err(AddressError::Ambiguous));
        let cursor = FileOffset::new(12);
        editor.dispatch(crate::Command::Goto(cursor)).unwrap();
        let history = editor.navigation_order();
        let failure = editor.dispatch(crate::Command::GotoEntry).unwrap_err();
        assert!(
            failure.to_string().contains("overlapping mappings"),
            "{failure}"
        );
        assert_eq!(editor.cursor(), cursor);
        assert_eq!(editor.navigation_order(), history);
        assert!(editor.dispatch(crate::Command::Goto(offset)).is_ok());
    }
}

#[test]
fn macho_widths_and_endianness_resolve_entry_and_zero_fill() {
    for bits in [32, 64] {
        for endian in [Endian::Little, Endian::Big] {
            let mut bytes = macho_fixture(bits, endian, if bits == 64 { 0x0100_000c } else { 7 });
            if bits == 64 {
                put32(&mut bytes, 28, 0x1122_3344, endian);
            }
            let image = analyze(bytes).unwrap().unwrap();
            let magic = image
                .fields
                .iter()
                .find(|field| field.name == "MachO.Magic")
                .unwrap();
            assert_eq!(
                magic.value,
                if bits == 64 { 0xfeed_facf } else { 0xfeed_face }
            );
            assert_eq!((magic.range.offset.get(), magic.range.len), (0, 4));
            let reserved = image
                .fields
                .iter()
                .find(|field| field.name == "MachO.Reserved");
            if bits == 64 {
                let field = reserved.unwrap();
                assert_eq!(
                    (field.value, field.range.offset.get(), field.range.len),
                    (0x1122_3344, 28, 4)
                );
            } else {
                assert!(reserved.is_none());
            }
            let base = if bits == 64 { 0x1_0000_0000 } else { 0x1000 };
            assert_eq!(image.endian, endian);
            assert_eq!(image.entry, Some(VirtualAddress::new(base + 0x100)));
            assert_eq!(
                image.va_to_file(image.entry.unwrap()),
                Ok(FileOffset::new(0x100))
            );
            assert_eq!(
                image.va_to_file(VirtualAddress::new(base + 0x200)),
                Err(AddressError::ZeroFill)
            );
        }
    }
}

#[test]
fn macho_command_bounds_counts_and_segment_ranges_are_checked() {
    for (field, value) in [(36, 0), (20, 88)] {
        let mut bytes = macho_fixture(64, Endian::Little, 0x0100_000c);
        put32(&mut bytes, field, value, Endian::Little);
        assert!(matches!(analyze(bytes), Err(FormatError::Invalid { .. })));
    }
    for (field, name) in [(32 + 40, "FileOffset"), (32 + 24, "VirtualAddress")] {
        let mut bytes = macho_fixture(64, Endian::Little, 0x0100_000c);
        put64(&mut bytes, field, u64::MAX - 16, Endian::Little);
        let image = analyze(bytes).unwrap().unwrap();
        assert!(image.regions.is_empty());
        assert_eq!(image.entry, None);
        let record = &image.records[0];
        assert_eq!(record.status, StructureStatus::Unsupported);
        assert_eq!(record.record.offset, FileOffset::new(32));
        assert_eq!(record.record.len, 72);
        assert_eq!(record.target, None);
        let value = image
            .fields
            .iter()
            .find(|f| f.name == format!("Segment[0].{name}"))
            .unwrap();
        assert_eq!(value.range.offset.get(), field as u64);
        assert_eq!(value.value, u64::MAX - 16);
        assert!(image.file_layout().unwrap().inventory_incomplete());
    }
}

#[test]
fn missing_macho_section_payload_keeps_the_raw_count_field() {
    for (file_type, claimed_count) in [(1, 1), (2, u32::MAX)] {
        let mut bytes = macho_fixture(64, Endian::Little, 0x0100_000c);
        put32(&mut bytes, 12, file_type, Endian::Little);
        put32(&mut bytes, 32 + 64, claimed_count, Endian::Little);
        let image = analyze(bytes).unwrap().unwrap();
        let raw = image
            .records
            .iter()
            .find(|row| row.name == "Command[0].Sections")
            .unwrap();
        assert_eq!(raw.status, StructureStatus::Unsupported);
        assert_eq!(raw.target, None);
        assert_eq!(raw.record.offset, FileOffset::new(96));
        assert_eq!(raw.record.len, 4);
        if file_type == 1 {
            assert!(image.regions.is_empty());
            assert_eq!(image.entry, None);
        } else {
            assert_eq!(
                image.va_to_file(image.entry.unwrap()),
                Ok(FileOffset::new(0x100))
            );
        }
        assert!(image.file_layout().unwrap().inventory_incomplete());
    }
}

#[test]
fn macho_high_vm_suffix_maps_and_unknown_thread_state_remains_explicit() {
    let mut bytes = macho_fixture(64, Endian::Little, 0x0100_000c);
    put32(&mut bytes, 32 + 68, 1, Endian::Little);
    let image = analyze(bytes).unwrap().unwrap();
    assert_eq!(
        image.file_to_va(FileOffset::new(0)),
        Ok(VirtualAddress::new(0x1_0000_0e00))
    );
    assert_eq!(
        image.va_to_file(VirtualAddress::new(0x1_0000_0100)),
        Err(AddressError::ZeroFill)
    );
    assert_eq!(image.entry, Some(VirtualAddress::new(0x1_0000_0f00)));
    assert_eq!(
        image.va_to_file(image.entry.unwrap()),
        Ok(FileOffset::new(0x100))
    );
    let mut bytes = macho_fixture(64, Endian::Little, 0x0100_000c);
    put32(&mut bytes, 104, 5, Endian::Little);
    let image = analyze(bytes).unwrap().unwrap();
    assert_eq!(image.entry, None);
    assert!(
        image
            .records
            .iter()
            .any(|record| record.kind == StructureKind::LoadCommand
                && record.status == StructureStatus::Unsupported)
    );
}

#[test]
fn fat_selection_discards_navigation_and_branch_returns_from_other_members() {
    use crate::{Command, Editor, Effect, ViewMode};

    let mut bytes = fat_fixture(false, Endian::Big);
    bytes[0x300..0x302].copy_from_slice(&[0xeb, 0x06]);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
    editor.dispatch(Command::SelectSlice(0)).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::GotoEntry).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0x308));
    assert!(editor.dispatch(Command::SelectSlice(2)).is_err());
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0x300));
    editor.dispatch(Command::FollowBranch(1)).unwrap();

    editor.dispatch(Command::SelectSlice(1)).unwrap();
    assert_eq!(
        editor.dispatch(Command::ReturnNavigation).unwrap(),
        Effect::None
    );
    assert!(editor.dispatch(Command::ReturnBranch).is_err());
    assert_eq!(editor.cursor(), FileOffset::new(0x400));
    assert_eq!(editor.executable().unwrap().selected_slice, Some(1));
    assert_eq!(editor.document().source().as_slice(), &bytes);
    assert!(!editor.document().is_dirty());
}

#[test]
fn fat_reference_lists_belong_to_one_member_even_at_the_same_virtual_address() {
    use crate::instructions::DecodeMode;
    use crate::{Command, Editor, ReferenceKind, ReferenceListProgress, ReferenceScope, ViewMode};

    for (fat64, endian) in [(false, Endian::Big), (true, Endian::Little)] {
        let mut bytes = fat_fixture(fat64, endian);
        // Both members map the same VA. Only the selected member owns its file bytes.
        bytes[0x300..0x302].copy_from_slice(&[0xeb, 6]);
        bytes[0x500..0x504].copy_from_slice(&[2, 0, 0, 0x14]);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        for (index, base, mode, width) in [
            (0, 0x200, DecodeMode::X86_64, 2),
            (1, 0x400, DecodeMode::Aarch64, 4),
            (0, 0x200, DecodeMode::X86_64, 2),
        ] {
            editor.dispatch(Command::SelectSlice(index)).unwrap();
            assert!(editor.reference_list().is_none());
            assert!(editor.dispatch(Command::FollowReferenceHit(0)).is_err());
            assert!(editor.step_reference_list(64).is_err());
            assert_eq!(editor.cursor(), FileOffset::new(base));
            let source = FileOffset::new(base + 0x100);
            let target = FileOffset::new(base + 0x108);
            editor.dispatch(Command::Goto(target)).unwrap();
            editor
                .dispatch(Command::OpenReferenceList {
                    scope: Some(ReferenceScope::Image),
                    raw_pointers: None,
                })
                .unwrap();
            for _ in 0..1024 {
                if editor.step_reference_list(32).unwrap() != ReferenceListProgress::Scanning {
                    break;
                }
            }
            let list = editor.reference_list().unwrap();
            assert_eq!(list.progress(), ReferenceListProgress::Complete);
            assert_eq!(list.query().mode, mode);
            assert_eq!(list.query().destination, VirtualAddress::new(0x1_0000_0108));
            assert_eq!(list.query().range.offset, FileOffset::new(base));
            assert_eq!(list.query().range.len, 0x200);
            assert_eq!(list.hits().len(), 1);
            let hit = &list.hits()[0];
            assert_eq!(hit.source.offset, source);
            assert_eq!(hit.instruction_mode, Some(mode));
            assert_eq!(hit.kind, ReferenceKind::Branch);
            let start = source.get() as usize;
            assert_eq!(hit.bytes(), &bytes[start..start + width]);
            assert_eq!(editor.cursor(), target);
            editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
            assert_eq!((editor.cursor(), editor.mode()), (source, ViewMode::Code));
            editor.dispatch(Command::ReturnNavigation).unwrap();
            assert_eq!(editor.cursor(), target);
            assert_eq!(editor.executable().unwrap().selected_slice, Some(index));
            assert!(editor.reference_list().is_some());
        }
        assert_eq!(editor.document().source().as_slice(), &bytes);
        assert_eq!(editor.document().generation(), 0);
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn fat_selection_is_explicit_host_independent_and_uses_global_offsets() {
    for fat64 in [false, true] {
        for endian in [Endian::Little, Endian::Big] {
            let mut document = Document::new(MemorySource::new(fat_fixture(fat64, endian)));
            let first = inspect(&mut document, None).unwrap().unwrap();
            assert_eq!(first.selected_slice, Some(0));
            assert_eq!(first.machine, Machine::X86_64);
            let second = inspect(&mut document, Some(1)).unwrap().unwrap();
            assert_eq!(second.selected_slice, Some(1));
            assert_eq!(second.machine, Machine::Aarch64);
            assert_eq!(second.slices.len(), 2);
            // The record stores the alignment as a power of two.
            assert!(second.slices.iter().all(|slice| slice.alignment == 0x200));
            assert_eq!(second.slice.offset, FileOffset::new(0x400));
            for (name, value, offset) in [
                (
                    "Fat.Magic",
                    if fat64 { 0xcafe_babf } else { 0xcafe_babe },
                    0,
                ),
                ("MachO.Magic", 0xfeed_facf, 0x400),
                ("MachO.Reserved", 0, 0x41c),
            ] {
                let field = second
                    .fields
                    .iter()
                    .find(|field| field.name == name)
                    .unwrap();
                assert_eq!(
                    (field.value, field.range.offset.get(), field.range.len),
                    (value, offset, 4)
                );
            }
            assert_eq!(
                second.va_to_file(second.entry.unwrap()),
                Ok(FileOffset::new(0x500))
            );
            assert_eq!(
                second.slice_to_file(SliceOffset::new(0x100)),
                Ok(FileOffset::new(0x500))
            );
            assert_eq!(
                second.file_to_slice(FileOffset::new(0x500)),
                Ok(SliceOffset::new(0x100))
            );
            assert_eq!(
                second.file_to_slice(FileOffset::new(0x200)),
                Err(AddressError::Unmapped)
            );
            assert_eq!(
                second.slice_to_file(SliceOffset::new(0x200)),
                Err(AddressError::Unmapped)
            );
            let field = second
                .fields
                .iter()
                .find(|field| field.name == "Main.EntryOffset")
                .unwrap();
            assert_eq!(field.range.offset, FileOffset::new(0x400 + 112));
            let alignment = second
                .fields
                .iter()
                .find(|field| field.name == "Fat[1].Alignment")
                .unwrap();
            assert_eq!(alignment.value, 9);
            assert_eq!(
                alignment.range,
                FileRange {
                    offset: FileOffset::new(if fat64 { 64 } else { 44 }),
                    len: 4,
                }
            );
            assert_eq!(
                second
                    .fields
                    .iter()
                    .any(|field| field.name == "Fat[1].Reserved"),
                fat64,
            );
            assert!(matches!(
                inspect(&mut document, Some(2)),
                Err(FormatError::InvalidSlice {
                    requested: 2,
                    count: 2
                })
            ));
        }
    }
}

#[test]
fn universal_layout_keeps_directory_order_and_physical_order_independent() {
    let mut bytes = fat_fixture(true, Endian::Big);
    let (first_descriptor, second_descriptor) = bytes[8..72].split_at_mut(32);
    first_descriptor.swap_with_slice(second_descriptor);
    put32(&mut bytes, 36, 0x1234, Endian::Big);
    bytes.extend_from_slice(b"extra");
    let mut document = Document::new(MemorySource::new(bytes));
    let first = inspect(&mut document, None).unwrap().unwrap();
    let second = inspect(&mut document, Some(1)).unwrap().unwrap();

    assert_eq!(first.slice.offset, FileOffset::new(0x400));
    assert_eq!(second.slice.offset, FileOffset::new(0x200));
    let reserved = first
        .fields
        .iter()
        .find(|field| field.name == "Fat[0].Reserved")
        .unwrap();
    assert_eq!(reserved.value, 0x1234);
    assert_eq!(reserved.range.offset, FileOffset::new(36));
    for (image, foreign_member) in [(&first, 0x200), (&second, 0x400)] {
        let layout = image.file_layout().unwrap();
        let container_rows = &layout.ranges()[layout.ranges().len() - 3..];
        let expected = [
            (0, 72, FileRangeKind::UniversalDirectory),
            (72, 0x200 - 72, FileRangeKind::UniversalGap),
            (0x600, 5, FileRangeKind::UniversalTail),
        ];
        for (row, (offset, len, kind)) in container_rows.iter().zip(expected) {
            assert_eq!(
                *row,
                ImageRange::File {
                    range: FileRange {
                        offset: FileOffset::new(offset),
                        len
                    },
                    kind,
                }
            );
            assert_eq!(
                image.file_to_va(FileOffset::new(offset)),
                Err(AddressError::Unmapped)
            );
            assert_eq!(
                image.file_to_slice(FileOffset::new(offset)),
                Err(AddressError::Unmapped)
            );
        }
        assert_eq!(
            image.file_to_va(FileOffset::new(foreign_member)),
            Err(AddressError::Unmapped)
        );
    }
}

#[test]
fn fat_overlap_alignment_and_slice_bounds_are_checked() {
    let mut mutations = Vec::new();
    let mut bytes = fat_fixture(true, Endian::Big);
    put64(&mut bytes, 40 + 8, 0x200, Endian::Big);
    mutations.push(bytes);
    let mut bytes = fat_fixture(true, Endian::Big);
    put32(&mut bytes, 8 + 24, 64, Endian::Big);
    mutations.push(bytes);
    let mut bytes = fat_fixture(true, Endian::Big);
    put64(&mut bytes, 8 + 16, u64::MAX, Endian::Big);
    mutations.push(bytes);
    for bytes in mutations {
        assert!(matches!(analyze(bytes), Err(FormatError::Invalid { .. })));
    }
}

#[test]
fn universal_default_recovers_usable_members_without_hiding_rejected_slices() {
    use crate::{Command, Editor};

    for fat64 in [false, true] {
        for endian in [Endian::Little, Endian::Big] {
            for (offset, value, field_endian, diagnostic) in [
                (0x200, 0xcafe_babe, Endian::Big, "nested-fat"),
                (0x200 + 20, u32::MAX, Endian::Little, "truncated"),
                (8, 0x0100_000c, endian, "CPU metadata differs"),
            ] {
                let mut bytes = fat_fixture(fat64, endian);
                put32(&mut bytes, offset, value, field_endian);
                let mut document = Document::new(MemorySource::new(bytes.clone()));
                let second = inspect(&mut document, None).unwrap().unwrap();
                assert_eq!(second.selected_slice, Some(1));
                assert_eq!(second.slices.len(), 2);
                assert_eq!(second.machine, Machine::Aarch64);
                assert_eq!(
                    second.file_to_va(FileOffset::new(0x200)),
                    Err(AddressError::Unmapped)
                );
                assert_eq!(
                    second.va_to_file(second.entry.unwrap()),
                    Ok(FileOffset::new(0x500))
                );
                assert!(second.fields.iter().any(|field| {
                    field.name == "Fat[0].Offset" && field.range.offset == FileOffset::new(16)
                }));
                let note = second.notes.last().unwrap();
                assert!(note.starts_with("universal Mach-O member 0 skipped:"));
                assert!(note.contains(diagnostic), "{note}");
                let error = inspect(&mut document, Some(0)).unwrap_err();
                assert!(error.to_string().contains(diagnostic), "{error}");

                let mut editor = Editor::new(document, false);
                editor.dispatch(Command::GotoEntry).unwrap();
                assert_eq!(editor.cursor(), FileOffset::new(0x500));
                assert!(editor.dispatch(Command::SelectSlice(0)).is_err());
                assert_eq!(editor.cursor(), FileOffset::new(0x500));
                assert_eq!(editor.executable().unwrap().selected_slice, Some(1));
                editor.dispatch(Command::ReturnNavigation).unwrap();
                assert_eq!(editor.cursor(), FileOffset::new(0));
                assert_eq!(editor.document().source().as_slice(), &bytes);
                assert!(!editor.document().is_dirty());
            }
        }
    }
}

#[test]
fn nested_fat_and_non_container_slice_requests_are_explicit_errors() {
    let mut bytes = fat_fixture(false, Endian::Big);
    bytes[0x200..0x204].copy_from_slice(&[0xca, 0xfe, 0xba, 0xbe]);
    bytes[0x400..0x404].fill(0);
    assert!(matches!(analyze(bytes), Err(FormatError::Unsupported(_))));
    assert!(matches!(
        inspect(
            &mut Document::new(MemorySource::new(pe_fixture(32))),
            Some(0)
        ),
        Err(FormatError::InvalidSlice {
            requested: 0,
            count: 0
        })
    ));
}

#[test]
fn universal_default_stops_on_inspection_limit_even_with_a_usable_sibling() {
    let mut bytes = fat_fixture(false, Endian::Big);
    put32(&mut bytes, 0x210, u32::MAX, Endian::Little);
    let mut document = Document::new(MemorySource::new(bytes));
    assert!(matches!(
        inspect(&mut document, None),
        Err(FormatError::Limit {
            resource: "load commands",
            ..
        })
    ));
    assert_eq!(
        inspect(&mut document, Some(1))
            .unwrap()
            .unwrap()
            .selected_slice,
        Some(1)
    );
}

#[test]
fn entry_counts_are_limited_before_allocating_or_iterating() {
    let mut pe = pe_fixture(32);
    put16(&mut pe, 0x86, u16::MAX, Endian::Little);
    let mut elf = elf_fixture(64, Endian::Little);
    put16(&mut elf, 56, u16::MAX, Endian::Little);
    put64(&mut elf, 40, 0x200, Endian::Little);
    put16(&mut elf, 58, 64, Endian::Little);
    put16(&mut elf, 60, 1, Endian::Little);
    put32(&mut elf, 0x200 + 44, u32::MAX, Endian::Little);
    let mut macho = macho_fixture(64, Endian::Little, 0x0100_000c);
    put32(&mut macho, 16, u32::MAX, Endian::Little);
    let mut fat = fat_fixture(true, Endian::Big);
    put32(&mut fat, 4, u32::MAX, Endian::Big);
    for bytes in [pe, elf, macho, fat] {
        assert!(matches!(analyze(bytes), Err(FormatError::Limit { .. })));
    }
}

#[test]
fn pending_header_changes_have_new_generation_and_discard_restores_metadata() {
    let mut document = Document::new(MemorySource::new(pe_fixture(32)));
    let before = inspect(&mut document, None).unwrap().unwrap();
    document
        .overwrite(FileOffset::new(0xa8), &0x1010_u32.to_le_bytes())
        .unwrap();
    let edited = inspect(&mut document, None).unwrap().unwrap();
    assert_ne!(before.generation, edited.generation);
    assert_eq!(edited.entry, Some(VirtualAddress::new(0x40_1010)));
    assert!(document.is_dirty());
    document.discard();
    let restored = inspect(&mut document, None).unwrap().unwrap();
    assert_eq!(restored.entry, before.entry);
    assert_ne!(restored.generation, before.generation);
}

#[test]
fn structural_edits_preserve_executable_fields_without_relocation() {
    let source = pe_fixture(32);
    let mut document = Document::new(MemorySource::new(source.clone()));
    let before = inspect(&mut document, None).unwrap().unwrap();

    document
        .insert_fill(FileOffset::new(0x200), 2, 0xcc)
        .unwrap();
    let edited = inspect(&mut document, None).unwrap().unwrap();
    let entry = before.entry.unwrap();
    assert_ne!(edited.generation, before.generation);
    assert_eq!(edited.entry, Some(entry));
    assert_eq!(edited.va_to_file(entry), before.va_to_file(entry));
    let mut expected = source.clone();
    expected.splice(0x200..0x200, [0xcc, 0xcc]);
    let mut bytes = vec![0; expected.len()];
    assert_eq!(
        document.read_at(FileOffset::new(0), &mut bytes).unwrap(),
        expected.len()
    );
    assert_eq!(bytes, expected);

    assert!(document.undo().unwrap());
    let mut bytes = vec![0; source.len()];
    assert_eq!(
        document.read_at(FileOffset::new(0), &mut bytes).unwrap(),
        source.len()
    );
    assert_eq!(bytes, source);
}

struct SparseSource {
    extents: Vec<(u64, Vec<u8>)>,
    len: u64,
    read_bytes: Rc<Cell<usize>>,
    largest_read: Rc<Cell<usize>>,
}

impl ByteSource for SparseSource {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        let offset = offset.get();
        let count = (out.len() as u64).min(self.len.saturating_sub(offset)) as usize;
        self.read_bytes.set(self.read_bytes.get() + count);
        self.largest_read.set(self.largest_read.get().max(count));
        out[..count].fill(0);
        for (start, bytes) in &self.extents {
            let first = offset.max(*start);
            let end = (offset + count as u64).min(start + bytes.len() as u64);
            if first < end {
                out[(first - offset) as usize..(end - offset) as usize]
                    .copy_from_slice(&bytes[(first - start) as usize..(end - start) as usize]);
            }
        }
        Ok(count)
    }
}

#[test]
fn terabyte_sparse_source_reads_only_bounded_headers_and_maps_large_offsets() {
    let mut header = elf_fixture(64, Endian::Little);
    let offset = (1_u64 << 40) - 0x1000;
    put64(&mut header, 64 + 8, offset, Endian::Little);
    let read_bytes = Rc::new(Cell::new(0));
    let largest_read = Rc::new(Cell::new(0));
    let source = SparseSource {
        extents: vec![(0, header)],
        len: 1_u64 << 40,
        read_bytes: read_bytes.clone(),
        largest_read: largest_read.clone(),
    };
    let image = inspect(&mut Document::new(source), None).unwrap().unwrap();
    assert_eq!(
        image.va_to_file(image.entry.unwrap()),
        Ok(FileOffset::new(offset + 0x100))
    );
    assert!(read_bytes.get() < 1024);
    assert!(largest_read.get() <= 64);
}

#[test]
fn sparse_fat64_member_boundaries_and_records_follow_structural_edits() {
    use crate::{Command, Editor, Effect, ViewMode};

    let first = 0x1_0000_0000;
    let second = 0x2_0000_0800;
    const ALIGNMENT: u64 = 0x200;
    for endian in [Endian::Big, Endian::Little] {
        let mut container = fat_fixture(true, endian);
        let mut x86 = container[0x200..0x400].to_vec();
        x86[0x100] = 0x91;
        let mut arm = macho_fixture(64, Endian::Big, 0x0100_000c);
        arm[0x100] = 0xa2;
        container.truncate(8 + 2 * 32);
        put64(&mut container, 16, first, endian);
        put64(&mut container, 48, second, endian);
        let bytes_read = Rc::new(Cell::new(0));
        let source = SparseSource {
            extents: vec![(0, container), (first, x86), (second, arm)],
            len: second + 0x200,
            read_bytes: bytes_read.clone(),
            largest_read: Rc::new(Cell::new(0)),
        };
        let mut editor = Editor::new(Document::new(source), false);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(first + 0x100));
        assert_eq!(editor.executable().unwrap().machine, Machine::X86_64);
        let first_record = editor.executable().unwrap().structure_ref(0).unwrap();
        let first_layout = editor.executable().unwrap().file_layout().unwrap();
        editor.dispatch(Command::SelectSlice(1)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(second));
        assert_eq!(
            editor.dispatch(Command::ReturnNavigation).unwrap(),
            Effect::None
        );
        assert!(
            editor
                .dispatch(Command::GotoStructureRecord(first_record))
                .is_err()
        );
        assert!(!first_layout.is_current(editor.executable().unwrap()));
        let original = editor.executable().unwrap().structure_ref(0).unwrap();
        let original_layout = editor.executable().unwrap().file_layout().unwrap();

        for delta in [ALIGNMENT as i64, -(ALIGNMENT as i64)] {
            let shifted = second.checked_add_signed(delta).unwrap();
            if delta > 0 {
                editor
                    .dispatch(Command::Goto(FileOffset::new(second)))
                    .unwrap();
                editor
                    .dispatch(Command::InsertFill {
                        length: ALIGNMENT,
                        byte: 0,
                    })
                    .unwrap();
            } else {
                editor
                    .dispatch(Command::Goto(FileOffset::new(shifted)))
                    .unwrap();
                editor.dispatch(Command::BeginEdit).unwrap();
                editor.dispatch(Command::DeleteBytes(ALIGNMENT)).unwrap();
            }
            let cursor = editor.cursor();
            assert!(
                editor
                    .dispatch(Command::GotoStructureRecord(original))
                    .is_err()
            );
            assert_eq!(editor.cursor(), cursor);
            assert!(editor.executable().is_none());

            let offset = match endian {
                Endian::Big => shifted.to_be_bytes(),
                Endian::Little => shifted.to_le_bytes(),
            };
            editor
                .document_mut()
                .overwrite(FileOffset::new(48), &offset)
                .unwrap();
            editor.dispatch(Command::GotoEntry).unwrap();
            let image = editor.executable().unwrap();
            assert_eq!(image.machine, Machine::Aarch64);
            assert_eq!(image.endian, Endian::Big);
            assert_eq!(image.selected_slice, Some(1));
            assert_eq!(
                image.file_to_slice(FileOffset::new(shifted + 0x100)),
                Ok(SliceOffset::new(0x100))
            );
            assert_eq!(
                image.file_to_va(FileOffset::new(first + 0x100)),
                Err(AddressError::Unmapped)
            );
            assert!(!original_layout.is_current(image));
            let record = image.structure_ref(0).unwrap();
            let layout = image.file_layout().unwrap();
            assert_eq!(
                layout.file_range(0).unwrap(),
                FileRange {
                    offset: FileOffset::new(shifted),
                    len: 0x200
                }
            );
            assert_eq!(layout.file_range(1), Err(AddressError::ZeroFill));
            assert_eq!(
                layout.ranges().last(),
                Some(&ImageRange::File {
                    range: FileRange {
                        offset: FileOffset::new(first + 0x200),
                        len: shifted - (first + 0x200),
                    },
                    kind: FileRangeKind::UniversalGap,
                })
            );
            assert_eq!(editor.cursor(), FileOffset::new(shifted + 0x100));
            let entry = editor.cursor();
            let mut value = [0];
            editor.document_mut().read_at(entry, &mut value).unwrap();
            assert_eq!(value, [0xa2]);
            editor
                .dispatch(Command::GotoStructureRecord(record))
                .unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(shifted + 0x20));

            editor.dispatch(Command::Undo).unwrap();
            assert!(
                editor
                    .dispatch(Command::GotoStructureRecord(record))
                    .is_err()
            );
            editor.dispatch(Command::Undo).unwrap();
            editor.dispatch(Command::GotoEntry).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(second + 0x100));
            assert_eq!(editor.executable().unwrap().selected_slice, Some(1));
            assert!(!editor.document().is_dirty());
        }
        assert!(bytes_read.get() < 4096);
    }
}

#[test]
fn a_deleted_fat_member_falls_back_to_current_bytes_and_undo_restores_the_choice() {
    use crate::{Command, Editor, ViewMode};

    let source = MemorySource::new(fat_fixture(false, Endian::Big));
    let mut editor = Editor::new(Document::new(source), false);
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    editor.dispatch(Command::SelectSlice(1)).unwrap();
    let stale = editor.executable().unwrap().structure_ref(0).unwrap();

    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::DeleteBytes(0x200)).unwrap();
    editor.refresh_analysis();
    assert!(editor.executable().is_none());
    editor
        .document_mut()
        .overwrite(FileOffset::new(4), &1_u32.to_be_bytes())
        .unwrap();
    editor.dispatch(Command::GotoEntry).unwrap();
    let current = editor.executable().unwrap();
    assert_eq!(current.selected_slice, Some(0));
    assert_eq!(current.machine, Machine::X86_64);
    assert_eq!(editor.cursor(), FileOffset::new(0x300));
    assert!(
        editor
            .dispatch(Command::GotoStructureRecord(stale))
            .is_err()
    );
    assert_eq!(editor.cursor(), FileOffset::new(0x300));
    assert!(matches!(
        inspect(editor.document_mut(), Some(1)),
        Err(FormatError::InvalidSlice {
            requested: 1,
            count: 1
        })
    ));

    editor.dispatch(Command::Undo).unwrap();
    editor.dispatch(Command::Undo).unwrap();
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.executable().unwrap().selected_slice, Some(1));
    assert_eq!(editor.executable().unwrap().machine, Machine::Aarch64);
    assert_eq!(editor.cursor(), FileOffset::new(0x500));
}

#[test]
fn reader_enforces_total_budget_independently_of_read_size() {
    let mut document = Document::new(MemorySource::new(vec![0; 64]));
    let mut reader = Reader {
        document: &mut document,
        slice: FileRange {
            offset: FileOffset::new(0),
            len: 64,
        },
        read_bytes: MAX_FORMAT_READ_BYTES - 2,
        canceled: None,
    };
    assert!(matches!(
        reader.magic(),
        Err(FormatError::Limit {
            resource: "read bytes",
            ..
        })
    ));
}

#[test]
fn bounded_header_mutations_and_all_truncations_do_not_panic_or_mutate_bytes() {
    for fixture in [
        pe_fixture(64),
        elf_fixture(32, Endian::Big),
        macho_fixture(64, Endian::Little, 0x0100_000c),
        fat_fixture(true, Endian::Big),
    ] {
        for length in 0..fixture.len() {
            let _ = analyze(fixture[..length].to_vec());
        }
        let mut seed = 0x72a9_e113_u32;
        for _ in 0..512 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let index = seed as usize % fixture.len();
            let mut bytes = fixture.clone();
            bytes[index] ^= (seed >> 24) as u8;
            let mut document = Document::new(MemorySource::new(bytes.clone()));
            let _ = inspect(&mut document, None);
            assert_eq!(document.source().as_slice(), bytes);
            assert_eq!(document.generation(), 0);
            assert!(!document.is_dirty());
        }
    }
}

#[test]
fn source_failures_propagate_without_synthesizing_format_bytes() {
    struct Failing;
    impl ByteSource for Failing {
        fn len(&self) -> u64 {
            4096
        }
        fn read_at(&mut self, _: FileOffset, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "fixture source failure",
            ))
        }
    }
    let mut document = Document::new(Failing);
    assert!(matches!(
        inspect(&mut document, None),
        Err(FormatError::Document(Error::Io(_)))
    ));
    assert_eq!(document.generation(), 0);
    assert!(!document.is_dirty());
}

#[test]
fn pe_summary_fields_use_the_width_of_the_declared_optional_header() {
    for bits in [32, 64] {
        let mut bytes = pe_fixture(bits);
        let optional = 0x98;
        put32(&mut bytes, 0x88, 0x6320_0000, Endian::Little);
        put32(&mut bytes, optional + 64, 0xabcd, Endian::Little);
        put32(&mut bytes, optional + 72, 0x0123_4567, Endian::Little);
        if bits == 64 {
            put32(&mut bytes, optional + 76, 0x2, Endian::Little);
        } else {
            put32(&mut bytes, optional + 24, 0x2300, Endian::Little);
        }
        let mut document = Document::new(MemorySource::new(bytes));
        let image = inspect(&mut document, None).unwrap().unwrap();
        let find = |name| image.fields.iter().find(|field| field.name == name);
        for (name, value, pos, size) in [
            ("COFF.TimeDateStamp", 0x6320_0000, 0x88, 4),
            ("Optional.CheckSum", 0xabcd, optional + 64, 4),
            (
                "Optional.SizeOfStackReserve",
                if bits == 64 {
                    0x2_0123_4567
                } else {
                    0x0123_4567
                },
                optional + 72,
                u64::from(bits / 8),
            ),
        ] {
            let field = find(name).unwrap();
            assert_eq!(field.value, value);
            assert_eq!(field.range.offset, FileOffset::new(pos as u64));
            assert_eq!(field.range.len, size);
        }
        assert_eq!(
            find("Optional.BaseOfData").map(|field| field.value),
            (bits == 32).then_some(0x2300),
        );
    }
}

#[test]
fn an_extension_gets_names_with_offsets_in_its_input_and_addresses() {
    use crate::annotations::{AnnotationDomain, AnnotationText, MarkColor, TextAnnotation};
    use crate::{Command, Editor};

    let bytes = pe_fixture(32);
    let len = bytes.len() as u64;
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    let whole = |len| FileRange {
        offset: FileOffset::new(0),
        len,
    };
    assert_eq!(editor.annotation_lines(whole(len)), "");
    editor.dispatch(Command::GotoEntry).unwrap();
    let entry = editor.cursor().get();
    let address = {
        let image = editor.executable().unwrap();
        image.unique_file_to_va(editor.cursor()).unwrap().get()
    };
    for (offset, kind, domain, text) in [
        (
            entry,
            TextAnnotation::Name,
            AnnotationDomain::Virtual,
            "start",
        ),
        (
            entry,
            TextAnnotation::Comment,
            AnnotationDomain::File,
            "two words",
        ),
        (2, TextAnnotation::Name, AnnotationDomain::File, "stub"),
        // No section maps the end of the file.
        (
            len - 1,
            TextAnnotation::Name,
            AnnotationDomain::File,
            "tail",
        ),
    ] {
        editor
            .dispatch(Command::GotoFileTarget(FileOffset::new(offset)))
            .unwrap();
        editor
            .dispatch(Command::SetAnnotationText {
                kind,
                domain,
                text: AnnotationText::new(text).unwrap(),
                id: None,
            })
            .unwrap();
    }
    editor
        .dispatch(Command::SetAnnotationColor(MarkColor::Cyan.into()))
        .unwrap();
    assert_eq!(
        editor.annotation_lines(whole(len)),
        format!(
            "N 2 {} stub\nC {entry} {address} two words\nN {entry} {address} start\nN {} - tail\n",
            0x40_0002,
            len - 1
        )
    );
    // Offsets start at the input, and what lies outside it is left out.
    let block = FileRange {
        offset: FileOffset::new(entry - 1),
        len: 2,
    };
    assert_eq!(
        editor.annotation_lines(block),
        format!("C 1 {address} two words\nN 1 {address} start\n")
    );
    assert_eq!(
        editor.annotation_lines(whole(entry)),
        format!("N 2 {} stub\n", 0x40_0002)
    );

    // Nobody knows where a stale entry belongs.
    let mut stale = editor.annotations().clone();
    stale.mark_stale();
    editor.replace_annotations(stale).unwrap();
    assert_eq!(editor.annotation_lines(whole(len)), "");
}

#[test]
fn an_extension_gets_the_file_the_view_and_the_places_of_an_image() {
    use crate::{Command, Editor, ViewMode};

    let lines = |bytes: Vec<u8>, name: &str, mode| {
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), true);
        editor.set_file_name(name);
        editor.dispatch(Command::SetMode(mode)).unwrap();
        editor.image_lines(FileOffset::new(7))
    };
    // A file that is no image still has a name and a view. The name cannot
    // add a line.
    assert_eq!(
        lines(b"text".to_vec(), "a b\nsection", ViewMode::Text),
        "input 7\nname a b?section\nview text\ndecoder x86-32\n"
    );
    assert_eq!(
        lines(Vec::new(), "", ViewMode::Hex),
        "input 7\nview hex\ndecoder x86-32\n"
    );
    assert_eq!(
        lines(pe_fixture(64), "a.exe", ViewMode::Code),
        format!(
            "input 7\nname a.exe\nview code\ndecoder x86-64\nformat PE32+\nmachine x86-64\n\
             base {base}\nentry {text}\nregion 0 512 {base} 512 r-- headers\n\
             region 512 512 {text} 768 r-x .text\nsection 512 512 {text} 768 .text\n",
            base = 0x1_4000_0000_u64,
            text = 0x1_4000_1000_u64,
        )
    );
    // Without a section table there are only the mapped ranges.
    assert_eq!(
        lines(elf_fixture(64, Endian::Little), "a", ViewMode::Hex),
        format!(
            "input 7\nname a\nview hex\ndecoder aarch64\nformat ELF64\nmachine AArch64\n\
             entry {}\nregion 0 768 {} 1024 r-x LOAD[0]\n",
            0x40_0100, 0x40_0000
        )
    );
}

#[test]
fn an_extension_gets_file_offsets_for_the_sections_of_a_universal_member() {
    // The first member starts at 0x200. Its load commands give offsets from
    // there, and an extension knows only offsets in the whole file.
    let mut bytes = fat_fixture(false, Endian::Big);
    let segment = 0x200 + 32;
    put32(&mut bytes, 0x200 + 16, 1, Endian::Little);
    put32(&mut bytes, 0x200 + 20, 72 + 3 * 80, Endian::Little);
    put32(&mut bytes, segment + 4, 72 + 3 * 80, Endian::Little);
    put32(&mut bytes, segment + 64, 3, Endian::Little);
    for (index, (name, size, offset, flags)) in [
        ("__text", 0x20, 0x180, 0x8000_0400),
        ("__bss", 0x40, 0, 1),
        // It ends after the member.
        ("__long", 0x700, 0x1c0, 0),
    ]
    .into_iter()
    .enumerate()
    {
        let at = segment + 72 + 80 * index;
        bytes[at..at + 80].fill(0);
        bytes[at..at + name.len()].copy_from_slice(name.as_bytes());
        bytes[at + 16..at + 22].copy_from_slice(b"__TEXT");
        put64(&mut bytes, at + 32, 0x1_0000_0180, Endian::Little);
        put64(&mut bytes, at + 40, size, Endian::Little);
        put32(&mut bytes, at + 48, offset, Endian::Little);
        put32(&mut bytes, at + 64, flags, Endian::Little);
    }
    let mut editor = crate::Editor::new(Document::new(MemorySource::new(bytes)), true);
    let lines = editor.image_lines(FileOffset::new(0));
    let sections: Vec<_> = lines
        .lines()
        .filter(|line| line.starts_with("section "))
        .collect();
    let address = 0x1_0000_0180_u64;
    assert_eq!(
        sections,
        [
            format!("section {} 32 {address} 32 __text", 0x200 + 0x180),
            format!("section {} 0 {address} 64 __bss", 0x200),
            // The bytes after the member belong to the next one.
            format!("section {} 64 {address} 1792 __long", 0x200 + 0x1c0),
        ]
    );
}

#[test]
fn annotation_domains_distinguish_the_same_virtual_address_in_two_members() {
    use crate::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};
    use crate::{BookmarkCommand, BookmarkViewport, Command, Editor};

    let bytes = fat_fixture(false, Endian::Big);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), true);
    editor.dispatch(Command::SelectSlice(0)).unwrap();
    editor.dispatch(Command::GotoEntry).unwrap();
    for domain in [
        AnnotationDomain::File,
        AnnotationDomain::Virtual,
        AnnotationDomain::Slice,
    ] {
        editor
            .dispatch(Command::SetAnnotationText {
                kind: TextAnnotation::Name,
                domain,
                text: AnnotationText::new("entry").unwrap(),
                id: None,
            })
            .unwrap();
    }
    let entries = editor.annotations().entries();
    assert_eq!(entries[0].anchor.address, 0x300);
    assert_eq!(entries[1].anchor.slice, Some(0));
    assert_ne!(entries[1].anchor.address, entries[0].anchor.address);
    assert_eq!(entries[2].anchor.address, 0x100);
    assert_eq!(entries[2].anchor.slice, Some(0));
    editor
        .dispatch(Command::Bookmark(BookmarkCommand::Store(
            BookmarkViewport {
                top: FileOffset::new(0x2F0),
                column: 0,
            },
        )))
        .unwrap();
    // Opting in after transient slots already exist must retain the member
    // recorded when each slot was created.
    editor.set_bookmark_persistence(true);

    editor.dispatch(Command::SelectSlice(1)).unwrap();
    assert!(editor.annotation_range(1).is_some());
    assert!(editor.annotation_range(2).is_none());
    assert!(editor.annotation_range(3).is_none());
    assert!(editor.dispatch(Command::GotoAnnotation(2)).is_err());
    editor
        .dispatch(Command::Bookmark(BookmarkCommand::Recall))
        .unwrap();
    assert_eq!(editor.executable().unwrap().selected_slice, Some(0));
    assert_eq!(editor.cursor(), FileOffset::new(0x300));
    assert!(editor.annotation_range(2).is_some());
    assert!(editor.annotation_range(3).is_some());
    assert_eq!(editor.document().source().as_slice(), &bytes);
    assert!(!editor.document().is_dirty());
}

/// The tolerant reading of a PE that strict parsing refuses (HDR-05).
fn inspected_pe(bytes: Vec<u8>) -> HeaderInspection {
    let mut document = Document::new(MemorySource::new(bytes));
    let problem = inspect(&mut document, None).unwrap_err().to_string();
    let image = inspect_header(&mut document, &problem).unwrap().unwrap();
    assert!(image.fields.is_empty() && image.regions.is_empty());
    assert_eq!((image.entry, image.image_base), (None, None));
    assert_eq!(image.format, BinaryFormat::Pe32);
    assert_eq!(
        image.dos_stub.map(|stub| stub.newer_header),
        Some(FileOffset::new(0x80))
    );
    *image.inspection.unwrap()
}

fn pe_state<'a>(inspection: &'a HeaderInspection, name: &str) -> &'a FieldState {
    &inspection.field(name).unwrap().state
}

#[test]
fn a_truncated_pe_optional_header_marks_missing_bytes() {
    let mut bytes = pe_fixture(32);
    bytes.truncate(0x98 + 58);
    let inspection = inspected_pe(bytes);
    assert!(
        inspection.problem.contains("truncated"),
        "{}",
        inspection.problem
    );
    assert_eq!(inspection.valid("PE.Signature"), Some(0x4550));
    assert_eq!(inspection.valid("DOS.e_lfanew"), Some(0x80));
    assert_eq!(inspection.valid("COFF.Machine"), Some(0x14c));
    assert_eq!(
        inspection.valid("Optional.AddressOfEntryPoint"),
        Some(0x1000)
    );
    let image = inspection.field("Optional.SizeOfImage").unwrap();
    assert_eq!(image.state, FieldState::Incomplete);
    assert_eq!(image.hex(), "????3000");
    assert_eq!(
        *pe_state(&inspection, "Optional.SizeOfHeaders"),
        FieldState::Unavailable
    );
    // The section header is past the end of the file, so the entry has no
    // checked file offset.
    assert_eq!(
        *pe_state(&inspection, "Section[0].Characteristics"),
        FieldState::Unavailable
    );
    assert_eq!(inspection.entry, None);
    assert_eq!(
        inspection.entry_problem,
        Some("The entry point is in no section that the file stores")
    );
}

#[test]
fn a_pe_section_table_past_the_end_keeps_the_stored_header() {
    let mut bytes = pe_fixture(32);
    put16(&mut bytes, 0x86, 3, Endian::Little);
    bytes.truncate(0xf8 + 40 + 20);
    let inspection = inspected_pe(bytes);
    assert_eq!(inspection.valid("COFF.NumberOfSections"), Some(3));
    assert_eq!(
        inspection.field("Section[0].Name").unwrap().hex(),
        "2E74657874000000"
    );
    assert_eq!(
        *pe_state(&inspection, "Section[1].VirtualSize"),
        FieldState::Available
    );
    assert_eq!(
        *pe_state(&inspection, "Section[1].PointerToRawData"),
        FieldState::Unavailable
    );
    assert_eq!(
        *pe_state(&inspection, "Section[2].Name"),
        FieldState::Unavailable
    );
    // Section 0 is stored but its data is past the end of the file.
    assert_eq!(
        *pe_state(&inspection, "Section[0].PointerToRawData"),
        FieldState::Invalid("is past the end of the file")
    );
    assert_eq!(inspection.entry, None);
}

#[test]
fn pe_values_out_of_range_are_invalid_and_the_entry_still_maps() {
    // An image range past 4 GiB makes strict parsing refuse a PE32.
    let mut bytes = pe_fixture(32);
    put32(&mut bytes, 0x98 + 28, 0xffff_f000, Endian::Little);
    let inspection = inspected_pe(bytes);
    assert!(
        inspection.problem.contains("0xB4"),
        "{}",
        inspection.problem
    );
    assert_eq!(
        *pe_state(&inspection, "Optional.ImageBase"),
        FieldState::Invalid("the image range exceeds the address space")
    );
    assert_eq!(inspection.entry, Some(FileOffset::new(0x200)));
    assert_eq!(
        inspection.first_invalid().map(|(name, _)| name),
        Some("Optional.ImageBase")
    );

    let invalid = |change: fn(&mut Vec<u8>), name: &str, reason: &'static str| {
        let mut bytes = pe_fixture(32);
        change(&mut bytes);
        let inspection = inspected_pe(bytes);
        assert_eq!(
            *pe_state(&inspection, name),
            FieldState::Invalid(reason),
            "{name}"
        );
        inspection
    };
    let entry = invalid(
        |bytes| put32(bytes, 0x98 + 16, 0x5000, Endian::Little),
        "Optional.AddressOfEntryPoint",
        "exceeds the image",
    );
    assert_eq!(entry.entry, None);
    invalid(
        |bytes| put32(bytes, 0x98 + 60, 0x10, Endian::Little),
        "Optional.SizeOfHeaders",
        "does not contain the headers or exceeds the image size",
    );
    let short = invalid(
        |bytes| put16(bytes, 0x94, 0x40, Endian::Little),
        "COFF.SizeOfOptionalHeader",
        "is smaller than the optional header",
    );
    assert_eq!(
        *pe_state(&short, "Optional.SizeOfImage"),
        FieldState::Available
    );
    assert_eq!(
        *pe_state(&short, "Optional.CheckSum"),
        FieldState::Invalid("is outside the declared optional header")
    );
    invalid(
        |bytes| put16(bytes, 0x84, 0x8664, Endian::Little),
        "Optional.Magic",
        "disagrees with the machine",
    );
}

#[test]
fn a_pe_behind_a_valid_dos_stub_gets_a_tolerant_reading() {
    // A valid MZ header: one page, four paragraphs of header. Strict parsing
    // keeps the file a DOS program and records why it refused the PE header.
    let mut bytes = pe_fixture(32);
    bytes.truncate(0x98 + 58);
    put16(&mut bytes, 2, 0x80, Endian::Little);
    put16(&mut bytes, 4, 1, Endian::Little);
    put16(&mut bytes, 8, 4, Endian::Little);
    let mut editor = crate::Editor::new(Document::new(MemorySource::new(bytes.clone())), true);
    editor.refresh_analysis();
    let program = editor.executable().unwrap();
    assert_eq!(program.format, BinaryFormat::Mz);
    let rejected = program.rejected_header.clone().unwrap();
    assert!(rejected.contains("truncated"), "{rejected}");
    assert!(editor.header_inspection().is_none());
    editor.refresh_header_inspection();
    let image = editor.header_inspection().unwrap();
    assert_eq!(image.format, BinaryFormat::Pe32);
    let inspection = image.inspection.as_deref().unwrap();
    assert_eq!(inspection.problem, rejected);
    assert_eq!(
        inspection.field("Optional.SizeOfImage").unwrap().hex(),
        "????3000"
    );
    // The DOS program still decides addresses, Decode and edits.
    assert_eq!(editor.executable().unwrap().format, BinaryFormat::Mz);
    assert_eq!(editor.document().source().as_slice(), &bytes);
    // A checked PE has nothing to read tolerantly.
    let mut valid = crate::Editor::new(Document::new(MemorySource::new(pe_fixture(32))), true);
    valid.refresh_analysis();
    valid.refresh_header_inspection();
    assert!(valid.executable().unwrap().rejected_header.is_none());
    assert!(valid.header_inspection().is_none());
}

#[test]
fn hiews_section_count_alert_compares_the_table_with_size_of_headers() {
    // The measured facts of UX register HDR-08: the declared table against
    // SizeOfHeaders, a missing byte read as zero, and nothing else.
    // The section count alert, leaving out the ones about other tables.
    let alert = |bytes: &[u8]| {
        let alerts = crate::Editor::new(Document::new(MemorySource::new(bytes.to_vec())), true)
            .open_alerts();
        alerts
            .iter()
            .any(|alert| alert.message == "Sections count strange")
            .then_some("Sections count strange")
    };
    let strange = Some("Sections count strange");
    let with = |bits: u8, change: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = pe_fixture(bits);
        change(&mut bytes);
        bytes
    };
    let little = Endian::Little;
    // pe_fixture(32) ends its one-row table at 120h, and pe_fixture(64) at
    // 130h; both have SizeOfHeaders 200h.
    assert_eq!(alert(&pe_fixture(32)), None);
    assert_eq!(alert(&pe_fixture(64)), None);
    for (bits, size, expected) in [
        (32, 0x120, None),
        (32, 0x11f, strange),
        (32, 0, strange),
        (32, 0xffff_ffff, None),
        (64, 0x130, None),
        (64, 0x12f, strange),
    ] {
        let bytes = with(bits, &|bytes| put32(bytes, 0x98 + 60, size, little));
        assert_eq!(alert(&bytes), expected, "PE{bits} SizeOfHeaders {size:X}");
    }
    // No count limit: a table past the end of the file inside SizeOfHeaders.
    let large = with(32, &|bytes| {
        put16(bytes, 0x86, 0xffff, little);
        put32(bytes, 0x98 + 60, 0x30_0000, little);
    });
    assert_eq!(alert(&large), None);
    assert_eq!(
        alert(&with(32, &|bytes| put16(bytes, 0x86, 13, little))),
        strange
    );
    // A count of zero declares no table.
    let empty = with(32, &|bytes| {
        put16(bytes, 0x86, 0, little);
        put32(bytes, 0x98 + 60, 0, little);
    });
    assert_eq!(alert(&empty), None);
    // FileAlignment does not round SizeOfHeaders, and the sections' data
    // play no part.
    let unaligned = with(32, &|bytes| {
        put32(bytes, 0x98 + 36, 0x1000, little);
        put32(bytes, 0x98 + 60, 0x101, little);
    });
    assert_eq!(alert(&unaligned), strange);
    let overlapping = with(32, &|bytes| put32(bytes, 0xf8 + 20, 0x100, little));
    assert_eq!(alert(&overlapping), None);
    // A missing byte is zero: cut after the low byte of SizeOfHeaders (00h)
    // or inside the optional header, the alert shows; with the low word
    // (0200h) stored, it does not. Without the magic HIEW shows another
    // alert, and the DOS header plays no part.
    for (cut, expected) in [(0xd2, strange), (0xd5, strange), (0xd6, None), (0x98, None)] {
        assert_eq!(alert(&pe_fixture(32)[..cut]), expected, "cut at {cut:X}");
    }
    let broken = with(32, &|bytes| {
        put16(bytes, 4, 0, little);
        bytes.truncate(0xd2);
    });
    assert_eq!(alert(&broken), strange);
    assert_eq!(alert(&elf_fixture(32, little)), None);
}

#[test]
fn a_pe_pointer_past_the_end_of_the_file_stays_an_mz_image() {
    // Without a stored signature nothing names PE: strict parsing reads the
    // MZ header, and the tolerant reading is the DOS one.
    let mut bytes = pe_fixture(32);
    put32(&mut bytes, 0x3c, 0x10_0000, Endian::Little);
    // A valid MZ header: three pages, four paragraphs of header.
    put16(&mut bytes, 4, 3, Endian::Little);
    put16(&mut bytes, 8, 4, Endian::Little);
    let mut document = Document::new(MemorySource::new(bytes));
    let image = inspect(&mut document, None).unwrap().unwrap();
    assert_eq!(image.format, BinaryFormat::Mz);
    assert!(
        image
            .notes
            .iter()
            .any(|note| note.contains("Invalid newer-header pointer")),
        "{:?}",
        image.notes
    );
    let reading = inspect_header(&mut document, "none").unwrap().unwrap();
    assert!(reading.is_raw_dos_header());
    assert_eq!(reading.inspection.unwrap().first_invalid(), None);
}

/// The tolerant reading of an ELF that strict parsing refuses (HDR-05).
fn inspected_elf(bytes: Vec<u8>) -> (Executable, HeaderInspection) {
    let mut document = Document::new(MemorySource::new(bytes));
    let problem = inspect(&mut document, None).unwrap_err().to_string();
    let mut image = inspect_header(&mut document, &problem).unwrap().unwrap();
    assert!(image.fields.is_empty() && image.regions.is_empty());
    assert!(image.elf_programs().is_empty() && image.elf_sections().is_empty());
    assert_eq!((image.entry, image.image_base), (None, None));
    let inspection = *image.inspection.take().unwrap();
    assert_eq!(inspection.problem, problem);
    (image, inspection)
}

#[test]
fn an_elf_with_another_header_version_keeps_its_tables_and_entry() {
    let mut bytes = elf_fixture(64, Endian::Big);
    put32(&mut bytes, 20, 2, Endian::Big);
    // A bad declared header size still needs a tolerant reading.
    put16(&mut bytes, 52, 63, Endian::Big);
    let (image, inspection) = inspected_elf(bytes);
    assert_eq!(
        (image.format, image.endian, image.machine),
        (BinaryFormat::Elf64, Endian::Big, Machine::Aarch64)
    );
    assert_eq!(
        *pe_state(&inspection, "ELF.HeaderVersion"),
        FieldState::Invalid("is not 1")
    );
    assert_eq!(inspection.valid("ELF.Entry"), Some(0x40_0100));
    assert_eq!(inspection.valid("Program[0].Type"), Some(1));
    assert_eq!(inspection.valid("Program[0].FileSize"), Some(0x300));
    assert_eq!(inspection.entry, Some(FileOffset::new(0x100)));
    assert_eq!(inspection.entry_problem, None);
}

#[test]
fn a_truncated_elf_header_marks_missing_bytes() {
    let mut bytes = elf_fixture(64, Endian::Little);
    bytes.truncate(50);
    let (_, inspection) = inspected_elf(bytes);
    assert_eq!(inspection.valid("ELF.ProgramHeaderOffset"), Some(64));
    let flags = inspection.field("ELF.Flags").unwrap();
    assert_eq!(
        (flags.state.clone(), flags.hex()),
        (FieldState::Incomplete, "????0000".to_owned())
    );
    assert_eq!(
        *pe_state(&inspection, "ELF.ProgramHeaderCount"),
        FieldState::Unavailable
    );
    assert_eq!(inspection.field("Program[0].Type"), None);
    assert_eq!(inspection.entry, None);
    assert_eq!(
        inspection.entry_problem,
        Some("The program headers that map the entry are not stored or not valid")
    );
}

#[test]
fn elf_values_out_of_range_are_invalid_and_stored_rows_stay() {
    // A program table that ends past the end of the file.
    let mut bytes = elf_fixture(64, Endian::Little);
    put16(&mut bytes, 56, 100, Endian::Little);
    let (_, inspection) = inspected_elf(bytes);
    assert_eq!(
        *pe_state(&inspection, "ELF.ProgramHeaderCount"),
        FieldState::Invalid("the table ends past the end of the file")
    );
    assert_eq!(inspection.valid("Program[0].Offset"), Some(0));
    assert_eq!(
        *pe_state(&inspection, "Program[20].Type"),
        FieldState::Unavailable
    );
    assert_eq!(inspection.field("Program[100].Type"), None);
    assert_eq!(inspection.entry, Some(FileOffset::new(0x100)));

    let invalid = |change: fn(&mut Vec<u8>), name: &str, reason: &'static str| {
        let mut bytes = elf_fixture(32, Endian::Little);
        change(&mut bytes);
        let (_, inspection) = inspected_elf(bytes);
        assert_eq!(
            *pe_state(&inspection, name),
            FieldState::Invalid(reason),
            "{name}"
        );
        inspection
    };
    let class = invalid(
        |bytes| bytes[4] = 3,
        "ELF.Class",
        "is neither 32-bit nor 64-bit",
    );
    // An unknown class reads as ELF32.
    assert_eq!(class.valid("ELF.ProgramHeaderOffset"), Some(52));
    invalid(
        |bytes| bytes[5] = 0,
        "ELF.Data",
        "is neither little nor big endian",
    );
    invalid(
        |bytes| {
            bytes[6] = 2;
            put16(bytes, 40, 51, Endian::Little);
        },
        "ELF.IdentificationVersion",
        "is not 1",
    );
    invalid(
        |bytes| put16(bytes, 40, 10, Endian::Little),
        "ELF.HeaderSize",
        "is smaller than the ELF header or past the end of the file",
    );
    let stride = invalid(
        |bytes| put16(bytes, 42, 16, Endian::Little),
        "ELF.ProgramHeaderEntrySize",
        "is smaller than one header",
    );
    assert_eq!(stride.field("Program[0].Type"), None);
    assert_eq!(
        stride.entry_problem,
        Some("The program headers that map the entry are not stored or not valid")
    );
    invalid(
        |bytes| put32(bytes, 28, 0x1000, Endian::Little),
        "ELF.ProgramHeaderOffset",
        "is past the end of the file",
    );
}

#[test]
fn a_tolerant_elf_reads_section_names_from_the_stored_string_table() {
    // Two sections and the name table, with a declared header size that
    // strict parsing refuses.
    let mut bytes = elf_fixture(32, Endian::Little);
    put16(&mut bytes, 40, 51, Endian::Little);
    let table = 0x200;
    put32(&mut bytes, 32, table as u32, Endian::Little);
    put16(&mut bytes, 46, 40, Endian::Little);
    put16(&mut bytes, 48, 3, Endian::Little);
    put16(&mut bytes, 50, 2, Endian::Little);
    bytes[0x1f0..0x1fe].copy_from_slice(b"\0.text\0.names\0");
    put32(&mut bytes, table + 40, 1, Endian::Little);
    put32(&mut bytes, table + 40 + 4, 1, Endian::Little);
    put32(&mut bytes, table + 80, 7, Endian::Little);
    put32(&mut bytes, table + 80 + 4, 3, Endian::Little);
    put32(&mut bytes, table + 80 + 16, 0x1f0, Endian::Little);
    put32(&mut bytes, table + 80 + 20, 14, Endian::Little);
    let (_, inspection) = inspected_elf(bytes);
    let name = |index: usize| {
        inspection
            .field(&format!("Section[{index}].Name"))
            .map(|field| {
                field
                    .bytes
                    .iter()
                    .map(|byte| byte.unwrap())
                    .collect::<Vec<_>>()
            })
    };
    assert_eq!(name(0), None);
    assert_eq!(name(1).as_deref(), Some(&b".text"[..]));
    assert_eq!(name(2).as_deref(), Some(&b".names"[..]));
    assert_eq!(inspection.valid("Section[1].Type"), Some(1));
}

/// A DOS program of 200h bytes: one page, two header paragraphs, CS:IP 0:10.
fn mz_fixture() -> Vec<u8> {
    let mut bytes = vec![0; 0x200];
    bytes[..2].copy_from_slice(b"MZ");
    put16(&mut bytes, 4, 1, Endian::Little);
    put16(&mut bytes, 8, 2, Endian::Little);
    put16(&mut bytes, 20, 0x10, Endian::Little);
    bytes
}

/// The tolerant reading of an MZ file that strict parsing refuses (HDR-05).
fn inspected_mz(bytes: Vec<u8>) -> HeaderInspection {
    let mut document = Document::new(MemorySource::new(bytes));
    let problem = inspect(&mut document, None).unwrap_err().to_string();
    let mut image = inspect_header(&mut document, &problem).unwrap().unwrap();
    assert!(image.is_raw_dos_header() && image.dos_stub.is_some());
    assert!(image.fields.is_empty() && image.regions.is_empty() && image.entry.is_none());
    *image.inspection.take().unwrap()
}

#[test]
fn mz_words_that_fail_their_checks_are_invalid_and_the_entry_still_maps() {
    let mut document = Document::new(MemorySource::new(mz_fixture()));
    assert_eq!(
        inspect(&mut document, None).unwrap().unwrap().format,
        BinaryFormat::Mz
    );
    let invalid = |change: fn(&mut Vec<u8>), name: &str, reason: &'static str| {
        let mut bytes = mz_fixture();
        change(&mut bytes);
        let inspection = inspected_mz(bytes);
        assert_eq!(
            *pe_state(&inspection, name),
            FieldState::Invalid(reason),
            "{name}"
        );
        inspection
    };
    let pages = invalid(|bytes| bytes[4] = 0, "DOS.e_cp", "is zero");
    assert_eq!(pages.entry, Some(FileOffset::new(0x30)));
    assert_eq!(pages.entry_problem, None);
    invalid(
        |bytes| bytes[4] = 3,
        "DOS.e_cp",
        "declares more bytes than the file stores",
    );
    invalid(
        |bytes| put16(bytes, 2, 600, Endian::Little),
        "DOS.e_cblp",
        "is not below 512",
    );
    let header = invalid(
        |bytes| bytes[8] = 1,
        "DOS.e_cparhdr",
        "is outside the declared image",
    );
    assert_eq!(header.entry, None);
    assert_eq!(
        header.entry_problem,
        Some("The words that locate the entry are not stored or not valid")
    );
    invalid(
        |bytes| {
            bytes[6] = 10;
            bytes[24] = 0x1c;
        },
        "DOS.e_lfarlc",
        "the relocation table is outside the header",
    );
    let far = invalid(
        |bytes| {
            bytes[4] = 0;
            put16(bytes, 20, 0xffff, Endian::Little);
        },
        "DOS.e_cp",
        "is zero",
    );
    assert_eq!(
        far.entry_problem,
        Some("The entry point is past the end of the file")
    );
}

#[test]
fn a_truncated_mz_header_marks_missing_words() {
    let mut bytes = mz_fixture();
    bytes.truncate(11);
    let inspection = inspected_mz(bytes);
    assert!(
        inspection.problem.contains("truncated"),
        "{}",
        inspection.problem
    );
    assert_eq!(inspection.valid("DOS.e_cparhdr"), Some(2));
    let minimum = inspection.field("DOS.e_minalloc").unwrap();
    assert_eq!(
        (minimum.state.clone(), minimum.hex()),
        (FieldState::Incomplete, "??00".to_owned())
    );
    assert_eq!(*pe_state(&inspection, "DOS.e_ip"), FieldState::Unavailable);
    assert_eq!(
        inspection.entry_problem,
        Some("The words that locate the entry are not stored or not valid")
    );
}

#[test]
fn an_mz_that_names_an_le_or_lx_header_gets_its_tolerant_reading() {
    for (signature, format) in [(b"LE", BinaryFormat::Le), (b"LX", BinaryFormat::Lx)] {
        let mut bytes = mz_fixture();
        bytes[4] = 0;
        put32(&mut bytes, 0x3c, 0x100, Endian::Little);
        bytes[0x100..0x102].copy_from_slice(signature);
        let mut document = Document::new(MemorySource::new(bytes));
        let problem = inspect(&mut document, None).unwrap_err().to_string();
        let image = inspect_header(&mut document, &problem).unwrap().unwrap();
        assert_eq!(image.format, format);
        let inspection = image.inspection.unwrap();
        assert_eq!(inspection.problem, problem);
        assert_eq!(inspection.valid("DOS.e_lfanew"), Some(0x100));
    }
}

/// A 64-bit Mach-O whose `__TEXT` segment holds one `__text` section at
/// 100h and whose `LC_MAIN` entry is at 100h.
fn macho_with_section() -> Vec<u8> {
    let mut bytes = vec![0; 0x200];
    let endian = Endian::Little;
    put32(&mut bytes, 0, 0xfeed_facf, endian);
    put32(&mut bytes, 4, 0x0100_0007, endian);
    put32(&mut bytes, 12, 2, endian);
    put32(&mut bytes, 16, 2, endian);
    put32(&mut bytes, 20, 152 + 24, endian);
    put32(&mut bytes, 32, 0x19, endian);
    put32(&mut bytes, 36, 152, endian);
    bytes[40..46].copy_from_slice(b"__TEXT");
    put64(&mut bytes, 56, 0x1_0000_0000, endian);
    put64(&mut bytes, 64, 0x1000, endian);
    put64(&mut bytes, 80, 0x200, endian);
    put32(&mut bytes, 88, 5, endian);
    put32(&mut bytes, 92, 5, endian);
    put32(&mut bytes, 96, 1, endian);
    // The section header after the 72-byte segment command.
    bytes[104..111].copy_from_slice(b"__text\0");
    bytes[120..126].copy_from_slice(b"__TEXT");
    put64(&mut bytes, 136, 0x1_0000_0100, endian);
    put64(&mut bytes, 144, 0x40, endian);
    put32(&mut bytes, 152, 0x100, endian);
    put32(&mut bytes, 156, 4, endian);
    put32(&mut bytes, 168, 0x8000_0400, endian);
    put32(&mut bytes, 184, 0x8000_0028, endian);
    put32(&mut bytes, 188, 24, endian);
    put64(&mut bytes, 192, 0x100, endian);
    bytes
}

/// The tolerant reading of a Mach-O that strict parsing refuses (HDR-05).
fn inspected_macho(bytes: Vec<u8>) -> HeaderInspection {
    let mut document = Document::new(MemorySource::new(bytes));
    let problem = inspect(&mut document, None).unwrap_err().to_string();
    let mut image = inspect_header(&mut document, &problem).unwrap().unwrap();
    assert!(matches!(
        image.format,
        BinaryFormat::MachO32 | BinaryFormat::MachO64
    ));
    assert!(image.fields.is_empty() && image.regions.is_empty() && image.entry.is_none());
    assert!(image.macho_segments().is_empty() && image.macho_sections().is_empty());
    *image.inspection.take().unwrap()
}

#[test]
fn macho_load_commands_past_the_end_keep_segments_sections_and_entry() {
    let mut document = Document::new(MemorySource::new(macho_with_section()));
    let image = inspect(&mut document, None).unwrap().unwrap();
    assert_eq!(image.macho_sections().len(), 1);
    let mut bytes = macho_with_section();
    put32(&mut bytes, 20, 0x1000, Endian::Little);
    let inspection = inspected_macho(bytes);
    assert_eq!(
        *pe_state(&inspection, "MachO.CommandBytes"),
        FieldState::Invalid("the load commands end past the end of the file")
    );
    assert_eq!(inspection.valid("Command[0].Type"), Some(0x19));
    assert_eq!(
        inspection.field("Segment[0].Name").unwrap().hex(),
        "5F5F5445585400000000000000000000"
    );
    assert_eq!(inspection.valid("Segment[0].FileSize"), Some(0x200));
    assert_eq!(inspection.valid("Section[0].Offset"), Some(0x100));
    assert_eq!(inspection.valid("Section[0].Flags"), Some(0x8000_0400));
    assert_eq!(inspection.valid("Main.EntryOffset"), Some(0x100));
    assert_eq!(inspection.entry, Some(FileOffset::new(0x100)));
    assert_eq!(inspection.entry_problem, None);
}

#[test]
fn macho_values_that_fail_their_checks_are_invalid() {
    let invalid = |change: fn(&mut Vec<u8>), name: &str, reason: &'static str| {
        let mut bytes = macho_with_section();
        change(&mut bytes);
        let inspection = inspected_macho(bytes);
        assert_eq!(
            *pe_state(&inspection, name),
            FieldState::Invalid(reason),
            "{name}"
        );
        inspection
    };
    // A 64-bit header with an x86 CPU; the commands still read.
    let width = invalid(
        |bytes| put32(bytes, 4, 7, Endian::Little),
        "MachO.CpuType",
        "disagrees with the header width",
    );
    assert_eq!(width.entry, Some(FileOffset::new(0x100)));
    // A command size of zero gives no next command, so LC_MAIN is not read.
    let size = invalid(
        |bytes| put32(bytes, 36, 0, Endian::Little),
        "Command[0].Size",
        "is smaller than 8, misaligned or past the load commands",
    );
    assert!(size.field("Segment[0].Name").is_none());
    assert_eq!(
        size.entry_problem,
        Some("The load commands that locate the entry are not stored or not valid")
    );
    invalid(
        |bytes| put32(bytes, 16, 5000, Endian::Little),
        "MachO.CommandCount",
        "exceeds the load command limit",
    );
    let count = invalid(
        |bytes| {
            put32(bytes, 16, 3, Endian::Little);
            put32(bytes, 4, 7, Endian::Little);
        },
        "MachO.CommandCount",
        "declares more commands than the load command bytes hold",
    );
    assert_eq!(count.entry, Some(FileOffset::new(0x100)));
    invalid(
        |bytes| {
            put32(bytes, 4, 7, Endian::Little);
            put64(bytes, 80, 0x1000, Endian::Little);
        },
        "Segment[0].FileSize",
        "the segment ends past the end of the file",
    );
    invalid(
        |bytes| {
            put32(bytes, 4, 7, Endian::Little);
            put32(bytes, 96, 2, Endian::Little);
        },
        "Segment[0].SectionCount",
        "the sections do not fit in the command",
    );
    invalid(
        |bytes| {
            put32(bytes, 4, 7, Endian::Little);
            put64(bytes, 144, 0x1000, Endian::Little);
        },
        "Section[0].Size",
        "the section ends past the end of the file",
    );
    // An LC_MAIN of another size locates no entry.
    let main = invalid(
        |bytes| {
            put32(bytes, 4, 7, Endian::Little);
            put32(bytes, 20, 152 + 32, Endian::Little);
            put32(bytes, 188, 32, Endian::Little);
        },
        "Command[1].Size",
        "is not the 24 bytes of LC_MAIN",
    );
    assert_eq!(
        main.entry_problem,
        Some("The LC_MAIN entry is not stored or not valid")
    );
    // A __TEXT past the end of the file still places a stored entry.
    let mut bytes = macho_with_section();
    put32(&mut bytes, 4, 7, Endian::Little);
    put64(&mut bytes, 80, 0x1000, Endian::Little);
    assert_eq!(inspected_macho(bytes).entry, Some(FileOffset::new(0x100)));
    // An entry past the stored __TEXT bytes.
    let mut bytes = macho_with_section();
    put32(&mut bytes, 4, 7, Endian::Little);
    put64(&mut bytes, 192, 0x300, Endian::Little);
    assert_eq!(
        inspected_macho(bytes).entry_problem,
        Some("The entry point is in no stored __TEXT bytes")
    );
}

#[test]
fn a_truncated_macho_header_marks_missing_bytes() {
    let mut bytes = macho_with_section();
    bytes.truncate(22);
    let inspection = inspected_macho(bytes);
    assert!(
        inspection.problem.contains("truncated"),
        "{}",
        inspection.problem
    );
    assert_eq!(inspection.valid("MachO.CommandCount"), Some(2));
    let size = inspection.field("MachO.CommandBytes").unwrap();
    assert_eq!(
        (size.state.clone(), size.hex()),
        (FieldState::Incomplete, "????00B0".to_owned())
    );
    assert_eq!(
        *pe_state(&inspection, "MachO.Flags"),
        FieldState::Unavailable
    );
    assert!(inspection.field("Command[0].Type").is_none());
    assert_eq!(
        inspection.entry_problem,
        Some("The load commands that locate the entry are not stored or not valid")
    );
}

/// A big-endian universal file with two members built from
/// [`macho_with_section`]: x86-64 at 1000h and AArch64 at 2000h.
fn universal_with_sections() -> Vec<u8> {
    let endian = Endian::Big;
    let mut bytes = vec![0; 0x2200];
    put32(&mut bytes, 0, 0xcafe_babe, endian);
    put32(&mut bytes, 4, 2, endian);
    for (index, cpu) in [0x0100_0007, 0x0100_000c].into_iter().enumerate() {
        let at = 8 + index * 20;
        let offset = 0x1000 * (index + 1);
        put32(&mut bytes, at, cpu, endian);
        put32(&mut bytes, at + 4, 3, endian);
        put32(&mut bytes, at + 8, offset as u32, endian);
        put32(&mut bytes, at + 12, 0x200, endian);
        put32(&mut bytes, at + 16, 12, endian);
        let mut member = macho_with_section();
        put32(&mut member, 4, cpu, Endian::Little);
        put32(&mut member, 8, 3, Endian::Little);
        bytes[offset..offset + 0x200].copy_from_slice(&member);
    }
    bytes
}

/// The tolerant reading of member `slice` of a universal file that strict
/// parsing refuses (HDR-05), and the member it reads, if any.
fn inspected_universal(
    bytes: Vec<u8>,
    slice: Option<usize>,
) -> Option<(Option<usize>, HeaderInspection)> {
    let mut document = Document::new(MemorySource::new(bytes));
    let problem = inspect(&mut document, slice).unwrap_err().to_string();
    let mut image = inspect_header_member(&mut document, &problem, slice).unwrap()?;
    assert!(image.fields.is_empty() && image.regions.is_empty() && image.entry.is_none());
    assert!(image.slices.is_empty());
    let inspection = *image.inspection.take().unwrap();
    assert_eq!(inspection.problem, problem);
    Some((image.selected_slice, inspection))
}

#[test]
fn a_universal_file_whose_members_fail_reads_a_member_at_its_file_offsets() {
    let mut bytes = universal_with_sections();
    // Both members' load commands end past the end of the member.
    for member in [0x1000, 0x2000] {
        put32(&mut bytes, member + 20, 0x1000, Endian::Little);
    }
    let (member, inspection) = inspected_universal(bytes.clone(), None).unwrap();
    assert_eq!(member, Some(0));
    assert_eq!(inspection.valid("Fat.SliceCount"), Some(2));
    assert_eq!(inspection.valid("Fat[1].Offset"), Some(0x2000));
    let commands = inspection.field("MachO.CommandBytes").unwrap();
    assert_eq!(commands.range.offset, FileOffset::new(0x1014));
    assert_eq!(
        commands.state,
        FieldState::Invalid("the load commands end past the end of the file")
    );
    assert_eq!(
        inspection.field("Section[0].Flags").unwrap().range.offset,
        FileOffset::new(0x10a8)
    );
    assert_eq!(inspection.entry, Some(FileOffset::new(0x1100)));

    let (member, inspection) = inspected_universal(bytes.clone(), Some(1)).unwrap();
    assert_eq!(member, Some(1));
    assert_eq!(inspection.valid("MachO.CpuType"), Some(0x0100_000c));
    assert_eq!(inspection.entry, Some(FileOffset::new(0x2100)));

    // A member that the directory does not hold has no reading.
    let mut document = Document::new(MemorySource::new(bytes));
    assert!(
        inspect_header_member(&mut document, "none", Some(2))
            .unwrap()
            .is_none()
    );
}

#[test]
fn universal_directory_values_that_fail_their_checks_are_invalid() {
    let endian = Endian::Big;
    /// A change to the file, the field it makes invalid, the reason, and the
    /// member that the reading then shows.
    type Case = (fn(&mut Vec<u8>), &'static str, &'static str, usize);
    let cases: [Case; 7] = [
        (
            |bytes| put32(bytes, 16, 0x10, Endian::Big),
            "Fat[0].Offset",
            "overlaps the member table",
            1,
        ),
        (
            |bytes| put32(bytes, 16, 0x1001, Endian::Big),
            "Fat[0].Offset",
            "is not aligned",
            1,
        ),
        (
            |bytes| put32(bytes, 20, 0, Endian::Big),
            "Fat[0].Size",
            "is zero",
            1,
        ),
        (
            |bytes| put32(bytes, 20, 0x10000, Endian::Big),
            "Fat[0].Size",
            "ends past the end of the file",
            1,
        ),
        (
            |bytes| put32(bytes, 24, 64, Endian::Big),
            "Fat[0].Alignment",
            "is too large",
            1,
        ),
        (
            |bytes| put32(bytes, 36, 0x1000, Endian::Big),
            "Fat[1].Offset",
            "overlaps an earlier member",
            0,
        ),
        // The second member fails too, so that strict parsing refuses the
        // file.
        (
            |bytes| {
                put32(bytes, 8, 0x0100_000c, Endian::Big);
                put32(bytes, 0x2014, 0x1000, Endian::Little);
            },
            "MachO.CpuType",
            "differs from the universal member table",
            0,
        ),
    ];
    for (change, name, reason, member) in cases {
        let mut bytes = universal_with_sections();
        change(&mut bytes);
        let (read, inspection) = inspected_universal(bytes, None).unwrap();
        assert_eq!(read, Some(member), "{name}");
        assert_eq!(
            *pe_state(&inspection, name),
            FieldState::Invalid(reason),
            "{name}"
        );
    }

    let mut many = universal_with_sections();
    put32(&mut many, 4, 65, endian);
    let (read, inspection) = inspected_universal(many, None).unwrap();
    assert_eq!(read, Some(0));
    assert_eq!(
        *pe_state(&inspection, "Fat.SliceCount"),
        FieldState::Invalid("exceeds the member limit")
    );
    assert!(inspection.field("Fat[63].CpuType").is_some());
    assert!(inspection.field("Fat[64].CpuType").is_none());

    // Without a member to read, the reading keeps the member table alone
    // (MACHO-03).
    let mut none = universal_with_sections();
    put32(&mut none, 4, 0, endian);
    let (read, inspection) = inspected_universal(none, None).unwrap();
    assert_eq!(read, None);
    assert_eq!(
        *pe_state(&inspection, "Fat.SliceCount"),
        FieldState::Invalid("names no members")
    );
    assert!(inspection.field("Fat[0].CpuType").is_none());
    assert!(inspection.field("MachO.Magic").is_none());
}

#[test]
fn a_truncated_universal_file_marks_missing_bytes() {
    let mut bytes = universal_with_sections();
    bytes.truncate(0x2100);
    let (member, inspection) = inspected_universal(bytes, None).unwrap();
    assert_eq!(member, Some(0));
    assert_eq!(
        *pe_state(&inspection, "Fat[1].Size"),
        FieldState::Invalid("ends past the end of the file")
    );
    // A directory cut inside its second row leaves no member whose bytes
    // the file stores; the reading keeps the rows it has.
    let mut cut = universal_with_sections();
    cut.truncate(30);
    let (member, inspection) = inspected_universal(cut, None).unwrap();
    assert_eq!(member, None);
    assert_eq!(
        *pe_state(&inspection, "Fat[0].Size"),
        FieldState::Invalid("ends past the end of the file")
    );
    assert_eq!(
        *pe_state(&inspection, "Fat[1].CpuType"),
        FieldState::Incomplete
    );
    assert_eq!(
        *pe_state(&inspection, "Fat[1].Offset"),
        FieldState::Unavailable
    );
}

/// A Java class file of major version `major` and minor version `minor`
/// with a small constant pool, which shares the universal magic.
fn java_class(minor: u16, major: u16) -> Vec<u8> {
    let mut bytes = vec![0xca, 0xfe, 0xba, 0xbe];
    for word in [minor, major, 3] {
        bytes.extend_from_slice(&word.to_be_bytes());
    }
    // #1 Class #2; #2 Utf8 "A"; then the access flags, this and super.
    bytes.extend_from_slice(&[7, 0, 2, 1, 0, 1, b'A', 0, 0x21, 0, 1, 0, 0]);
    bytes.extend_from_slice(&[0; 8]);
    bytes
}

#[test]
fn java_class_files_are_not_universal_mach_o() {
    // JDK 1.1, Java 5, 8, 17 and 21, and a Java 21 preview class.
    for (minor, major) in [(3, 45), (0, 49), (0, 52), (0, 61), (0, 65), (0xffff, 65)] {
        let bytes = java_class(minor, major);
        let mut document = Document::new(MemorySource::new(bytes.clone()));
        assert!(inspect(&mut document, None).unwrap().is_none(), "{major}");
        assert!(
            inspect_header_member(&mut document, "none", None)
                .unwrap()
                .is_none(),
            "{major}"
        );
        // So the file has HIEW's raw MZ reading for F8 (FK-19).
        assert!(raw_dos_header(&mut document).is_ok());
        // A class cut after its version is still a class.
        let mut document = Document::new(MemorySource::new(bytes[..8].to_vec()));
        assert!(inspect(&mut document, None).unwrap().is_none(), "{major}");
    }
}

#[test]
fn ambiguous_cafebabe_files_read_as_universal_when_a_member_row_is_stored() {
    let endian = Endian::Big;
    // The count is a class version, but the first row holds a Mach-O CPU
    // type, whose third byte no constant pool tag can be.
    for cpu in [7, 0x0100_0007, 12, 0x0100_000c, 0x0200_000c, 18] {
        let mut bytes = universal_with_sections();
        put32(&mut bytes, 4, 52, endian);
        put32(&mut bytes, 8, cpu, endian);
        let mut document = Document::new(MemorySource::new(bytes.clone()));
        assert!(inspect(&mut document, None).is_err(), "{cpu:x}");
        let (_, inspection) = inspected_universal(bytes, None).unwrap();
        assert_eq!(
            *pe_state(&inspection, "Fat.SliceCount"),
            FieldState::Available,
            "{cpu:x}"
        );
    }
    // HIEW 8.63 reads a count of nine or more whose first member ends past
    // the end of the file as a class file; hiewbie reads the next member.
    let mut bytes = universal_with_sections();
    put32(&mut bytes, 4, 9, endian);
    put32(&mut bytes, 16, 0x10_0000, endian);
    let (member, inspection) = inspected_universal(bytes, None).unwrap();
    assert_eq!(member, Some(1));
    assert_eq!(
        *pe_state(&inspection, "Fat[0].Size"),
        FieldState::Invalid("ends past the end of the file")
    );
    // A count below the class versions is never a class file.
    let mut bytes = java_class(0, 52);
    put32(&mut bytes, 4, 44, endian);
    let mut document = Document::new(MemorySource::new(bytes));
    assert!(inspect(&mut document, None).is_err());
}

#[test]
fn checked_universal_files_still_parse() {
    let bytes = universal_with_sections();
    let mut document = Document::new(MemorySource::new(bytes));
    let image = inspect(&mut document, None).unwrap().unwrap();
    assert_eq!(image.slices.len(), 2);
    assert_eq!(image.selected_slice, Some(0));
}

/// HIEW 8.63 leaves on a file with nothing but a Mach-O signature, and 8.70
/// corrects that (#195). Such a file stays open as raw bytes.
#[test]
fn a_file_with_only_a_signature_opens_as_raw_bytes() {
    use crate::{Command, Editor, ViewMode};
    for signature in [
        &[0xce, 0xfa, 0xed, 0xfe][..],
        &[0xcf, 0xfa, 0xed, 0xfe],
        &[0xfe, 0xed, 0xfa, 0xce],
        &[0xfe, 0xed, 0xfa, 0xcf],
        &[0xca, 0xfe, 0xba, 0xbe],
        &[0xca, 0xfe, 0xba, 0xbf],
        b"\x7fELF",
        b"MZ",
        b"NE",
        b"LE",
        b"LX",
        b"PE\0\0",
        b"VZ",
    ] {
        let mut editor = Editor::new(Document::new(MemorySource::new(signature.to_vec())), true);
        for mode in [ViewMode::Hex, ViewMode::Code, ViewMode::Text] {
            editor.dispatch(Command::SetMode(mode)).unwrap();
        }
        // No image, or a header with the reason: never a made-up entry.
        if let Ok(Some(image)) = inspect(editor.document_mut(), None) {
            assert_eq!(image.entry, None, "{signature:02X?}");
        }
        let mut bytes = vec![0; signature.len()];
        let count = editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(&bytes[..count], signature);
    }
}

/// HIEW 8.69 corrects an ELF file whose entry point is zero (#195). Zero says
/// that the file has none, so there is no target to follow.
#[test]
fn a_zero_elf_entry_is_no_entry_and_keeps_the_segments() {
    for bits in [32, 64] {
        let mut bytes = elf_fixture(bits, Endian::Little);
        let width = usize::from(bits / 8);
        bytes[24..24 + width].fill(0);
        let image = inspect(&mut Document::new(MemorySource::new(bytes)), None)
            .unwrap()
            .unwrap();
        assert_eq!(image.entry, None);
        assert!(!image.regions.is_empty());
    }
}
