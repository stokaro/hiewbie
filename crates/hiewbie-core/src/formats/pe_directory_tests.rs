use super::*;
use crate::{Command, Editor, MemorySource};

use crate::pe_directory_fixture as fixture;

fn parse(bytes: Vec<u8>) -> Executable {
    inspect(&mut Document::new(MemorySource::new(bytes)), None)
        .unwrap()
        .unwrap()
}

#[test]
fn pe_resource_store_rows_keep_typed_keys_and_independent_file_ranges() {
    for machine in [0x14c, 0x8664] {
        let image = parse(fixture::resource_store_sample(machine));
        assert_eq!(image.pe_resources().len(), 4);
        for (resource, (kind, name, language, len, data, payload)) in
            image.pe_resources().iter().zip([
                (3, 7, 1033, 5, 0x500, 0x668),
                (10, 11, 1041, 3, 0x510, 0x620),
                (16, 8, 1031, 7, 0x520, 0x648),
                (24, 9, 1036, 9, 0x530, 0x638),
            ])
        {
            assert_eq!(resource.kind, PeResourceId::Number(kind));
            assert_eq!(resource.name, Some(PeResourceId::Number(name)));
            assert_eq!(resource.language, Some(PeResourceId::Number(language)));
            assert_eq!(resource.size, len);
            let record = &image.records[resource.record_index];
            assert_eq!(record.kind, StructureKind::ResourceData);
            assert_eq!(record.record, range(data, 16));
            assert_eq!(record.target, Some(range(payload, u64::from(len))));
        }
    }
}

fn record<'a>(image: &'a Executable, prefix: &str) -> &'a StructureRecord {
    image
        .records
        .iter()
        .find(|row| row.name.starts_with(prefix))
        .unwrap()
}

fn range(offset: u64, len: u64) -> FileRange {
    FileRange {
        offset: FileOffset::new(offset),
        len,
    }
}

#[test]
fn malformed_pe_section_span_keeps_other_mappings_and_exact_header_bytes() {
    for machine in [0x14c, 0x8664] {
        let (bytes, damaged) = fixture::damaged_section_sample(machine);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        let row = record(image, "PE.Section[1]");
        assert_eq!(row.record, range(damaged as u64, 40));
        assert_eq!(row.status, StructureStatus::Unsupported);
        assert_eq!(row.target, None);
        assert!(row.detail.contains("outside the file"));
        assert_eq!(image.pe_sections().len(), 3);
        assert_eq!(image.pe_section_region_index(0), Some(1));
        assert_eq!(image.pe_section_region_index(1), None);
        assert_eq!(image.pe_section_region_index(2), Some(2));
        assert_eq!(
            image.va_to_file(VirtualAddress::new(0x403000)),
            Err(AddressError::Unmapped)
        );
        assert_eq!(
            image.va_to_file(VirtualAddress::new(0x402000)),
            Ok(FileOffset::new(0x420))
        );
        assert_eq!(
            image.va_to_file(image.entry.unwrap()),
            Ok(FileOffset::new(0x200))
        );
        assert!(image.file_layout().unwrap().inventory_incomplete());
        assert!(
            image
                .file_layout()
                .unwrap()
                .ranges()
                .contains(&ImageRange::File {
                    range: range(0x440, 0x40),
                    kind: FileRangeKind::OutsideLoadMap,
                })
        );
        let section = image
            .records
            .iter()
            .position(|row| row.record == range(damaged as u64, 40))
            .unwrap();
        let reference = image.structure_ref(section).unwrap();
        let origin = FileOffset::new(0x20);
        editor.dispatch(Command::Goto(origin)).unwrap();
        let history = editor.navigation_order();
        assert!(editor.dispatch(Command::GotoStructure(reference)).is_err());
        assert_eq!(editor.cursor(), origin);
        assert_eq!(editor.navigation_order(), history);
        editor
            .dispatch(Command::GotoStructureRecord(reference))
            .unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(damaged as u64));
    }
}

#[test]
fn malformed_pe_section_claims_suppress_mappings_in_either_address_domain() {
    for machine in [0x14c, 0x8664] {
        for (field, value) in [(12, 0x2008), (20, 0x430)] {
            let (mut bytes, damaged) = fixture::damaged_section_sample(machine);
            fixture::dword(&mut bytes, damaged + field, value);
            let image = parse(bytes);
            assert_eq!(image.pe_section_region_index(0), None);
            assert_eq!(image.pe_section_region_index(1), None);
            assert_eq!(image.pe_section_region_index(2), Some(1));
            let sibling = record(&image, "PE.Section[0]");
            assert_eq!(sibling.record, range(damaged as u64 - 40, 40));
            assert!(sibling.detail.contains("overlaps an unavailable section"));
            assert_eq!(sibling.target, None);
            assert_eq!(
                image.file_view_va(FileOffset::new(0x420)),
                Err(AddressError::Unmapped)
            );
            assert_eq!(
                image.va_to_file(VirtualAddress::new(0x402000)),
                Err(AddressError::Unmapped)
            );
            assert_eq!(
                image.va_to_file(image.entry.unwrap()),
                Ok(FileOffset::new(0x200))
            );
            assert!(
                image
                    .file_layout()
                    .unwrap()
                    .ranges()
                    .contains(&ImageRange::File {
                        range: range(0x420, 0x20),
                        kind: FileRangeKind::DeclaredFileData,
                    })
            );
        }
        let (mut bytes, damaged) = fixture::damaged_section_sample(machine);
        fixture::dword(&mut bytes, damaged + 20, 0x430);
        fixture::dword(&mut bytes, damaged + 40 + 12, 0x2018);
        let image = parse(bytes);
        assert_eq!(image.pe_section_region_index(2), None);
        assert_eq!(
            image.file_view_va(FileOffset::new(0x200)),
            Err(AddressError::Unmapped)
        );
        assert_eq!(
            image.file_view_va(FileOffset::new(0x20)),
            Ok(VirtualAddress::new(0x400020))
        );

        let (mut bytes, damaged) = fixture::damaged_section_sample(machine);
        fixture::dword(&mut bytes, damaged + 12, 0x5000);
        fixture::dword(&mut bytes, damaged + 16, 0x20);
        let image = parse(bytes);
        let row = record(&image, "PE.Section[1]");
        assert!(row.detail.contains("exceeds the declared image size"));
        assert_eq!(row.target, None);
        assert_eq!(
            image.file_to_va(FileOffset::new(0x460)),
            Err(AddressError::Unmapped)
        );
        assert!(
            image
                .file_layout()
                .unwrap()
                .ranges()
                .contains(&ImageRange::File {
                    range: range(0x460, 0x20),
                    kind: FileRangeKind::DeclaredFileData,
                })
        );
    }
}

#[test]
fn malformed_pe_section_diagnostics_do_not_use_up_independent_coff_records() {
    let count = MAX_FORMAT_ENTRIES - 1;
    let (mut bytes, last) = fixture::many_sections_sample(0x8664, count as u16);
    let first = last - (count - 1) * 40;
    let past_eof = bytes.len() as u32 + 4;
    for section in (first..last).step_by(40) {
        fixture::dword(&mut bytes, section + 12, u32::MAX);
        fixture::dword(&mut bytes, section + 16, 0x20);
        fixture::dword(&mut bytes, section + 20, past_eof);
    }
    let coff_payload = bytes.len() as u32 - 16;
    fixture::dword(&mut bytes, first + 24, coff_payload);
    fixture::word(&mut bytes, first + 32, 1);
    let image = parse(bytes);
    assert_eq!(image.pe_sections().len(), count);
    assert_eq!(image.pe_section_region_index(count - 1), Some(1));
    assert_eq!(image.records.len(), MAX_FORMAT_RECORDS);
    let prefix = format!("PE.Section[{}].COFF.LineNumbers", count - 1);
    assert_eq!(
        record(&image, &prefix).target,
        Some(range(u64::from(coff_payload) + 10, 6))
    );
    assert!(
        image
            .notes
            .iter()
            .any(|note| note.contains("1 structure records omitted"))
    );
}

#[test]
fn overstated_pe_directory_count_keeps_checked_descriptors_and_mappings() {
    for (machine, minimum) in [(0x14c, 96), (0x8664, 112)] {
        let mut bytes = fixture::file_tail_sample(machine);
        let directories = 0x98 + minimum;
        let old_section = directories + 17 * 8;
        let section = old_section + 4;
        bytes.copy_within(old_section..old_section + 40, section);
        bytes[old_section..section].copy_from_slice(b"PART");
        fixture::word(&mut bytes, 0x94, (minimum + 17 * 8 + 4) as u16);
        fixture::dword(&mut bytes, directories - 4, u32::MAX);
        bytes[0x408..0x418].fill(0);
        fixture::word(&mut bytes, 0x408, 0x3310);

        let image = parse(bytes);
        let count = record(&image, "PE.DirectoryTable.Count");
        assert_eq!(count.record, range(directories as u64 - 4, 4));
        assert_eq!(count.target, None);
        assert_eq!(count.status, StructureStatus::Unsupported);
        assert!(count.detail.contains("4294967295 declared; 17 complete"));
        let partial = record(&image, "PE.Directory[17] Partial");
        assert_eq!(partial.record, range(old_section as u64, 4));
        assert_eq!(partial.target, None);
        assert_eq!(image.regions[1].header, range(section as u64, 40));
        assert_eq!(
            image.va_to_file(image.entry.unwrap()),
            Ok(FileOffset::new(0x200))
        );
        assert_eq!(
            record(&image, "PE.Certificate[1]").target,
            Some(range(0x798, 1))
        );
        assert_eq!(
            record(&image, "PE.COFF.StringTable").target,
            Some(range(0x7c2, 12))
        );
        assert!(image.base_relocations_available());
        assert_eq!(
            record(&image, "PE.Relocation[0:0]").target,
            Some(range(0x510, 4))
        );
        let layout = image.file_layout().unwrap();
        assert!(layout.inventory_incomplete());
        assert!(layout.ranges().contains(&ImageRange::File {
            range: range(0x7ce, 0x32),
            kind: FileRangeKind::OutsideLoadMap,
        }));
    }
}

#[test]
fn missing_pe_import_and_relocation_descriptors_do_not_prove_absence() {
    let mut bytes = fixture::sample(0x14c);
    let directories = 0x98 + 96;
    let old_section = directories + 17 * 8;
    let section = directories + 5 * 8;
    bytes.copy_within(old_section..old_section + 40, section);
    fixture::word(&mut bytes, 0x94, 96 + 5 * 8);

    let mut document = Document::new(MemorySource::new(bytes));
    let image = inspect(&mut document, None).unwrap().unwrap();
    assert_eq!(image.regions[1].header, range(section as u64, 40));
    assert_eq!(
        record(&image, "PE.Certificate[0]").target,
        Some(range(0x788, 4))
    );
    assert!(!image.base_relocations_available());
    assert!(image.pointer_relocations_incomplete);
    assert!(image.pe_imports.incomplete);
    let error = crate::symbols::inspect_pe_import_spans(&mut document, &image).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("incomplete PE import directory metadata")
    );
}

#[test]
fn pe_directory_diagnostic_is_browsable_and_invalidates_on_undo() {
    let mut editor = Editor::new(
        Document::new(MemorySource::new(fixture::file_tail_sample(0x14c))),
        false,
    );
    editor
        .dispatch(Command::Goto(FileOffset::new(0x200)))
        .unwrap();
    editor.refresh_analysis();
    let image = editor.executable().unwrap();
    let security = image
        .records
        .iter()
        .position(|row| row.name == "PE.Directory[4] Security")
        .unwrap();
    let reference = image.structure_ref(security).unwrap();
    let count = FileOffset::new(0x98 + 92);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(count, &18_u32.to_le_bytes())
        .unwrap();
    let cursor = editor.cursor();
    assert!(
        editor
            .dispatch(Command::GotoStructure(reference))
            .unwrap_err()
            .to_string()
            .contains("stale")
    );
    let image = editor.executable().unwrap();
    let diagnostic = image
        .records
        .iter()
        .position(|row| row.name == "PE.DirectoryTable.Count")
        .unwrap();
    let reference = image.structure_ref(diagnostic).unwrap();
    assert!(editor.dispatch(Command::GotoStructure(reference)).is_err());
    assert_eq!(editor.cursor(), cursor);
    editor
        .dispatch(Command::GotoStructureRecord(reference))
        .unwrap();
    assert_eq!(editor.cursor(), count);
    editor.dispatch(Command::Undo).unwrap();
    assert!(
        editor
            .dispatch(Command::GotoStructureRecord(reference))
            .unwrap_err()
            .to_string()
            .contains("stale")
    );
    assert_eq!(editor.cursor(), count);
    assert!(
        !editor
            .executable()
            .unwrap()
            .file_layout()
            .unwrap()
            .inventory_incomplete()
    );
    assert!(!editor.document().is_dirty());
}

#[test]
fn pe_directory_limit_keeps_known_payloads_and_exact_raw_suffix() {
    for (machine, minimum) in [(0x14c, 96), (0x8664, 112)] {
        let count = MAX_FORMAT_RECORDS + 10;
        let section = 0x98 + minimum + count * 8;
        let code = (section + 40).next_multiple_of(0x200);
        let bytes = fixture::many_directory_entries_sample(machine, count);

        let image = parse(bytes);
        assert_eq!(
            image.va_to_file(image.entry.unwrap()),
            Ok(FileOffset::new(code as u64))
        );
        assert_eq!(
            record(&image, "PE.Certificate[1]").target,
            Some(range(code as u64 + 0x598, 1))
        );
        assert_eq!(image.records.len(), MAX_FORMAT_RECORDS);
        let raw = image.records.last().unwrap();
        assert_eq!(raw.name, "PE.DirectoryTable.RawSuffix");
        assert_eq!(raw.status, StructureStatus::Unsupported);
        assert_eq!(raw.target, None);
        assert_eq!(
            image.records[image.records.len() - 2].record.end().unwrap(),
            raw.record.offset
        );
        assert_eq!(raw.record.end().unwrap(), FileOffset::new(section as u64));
        assert!(image.file_layout().unwrap().inventory_incomplete());
    }
}

#[test]
fn pe_common_header_fields_keep_stored_values_and_exact_widths() {
    for (machine, minimum) in [(0x14c, 96), (0x8664, 112)] {
        let mut bytes = fixture::file_tail_sample(machine);
        let section = 0x98 + minimum + 17 * 8;
        let expected = [
            ("PE.Signature", 0x80, 4, 0x4550),
            ("COFF.Characteristics", 0x96, 2, 0x2022),
            ("Optional.Win32VersionValue", 0x98 + 52, 4, 0x1234),
            ("Optional.DllCharacteristics", 0x98 + 70, 2, 0x8160),
            ("Optional.LoaderFlags", 0x98 + minimum - 8, 4, 0x5678),
            (
                "Section[0].PointerToRelocations",
                section + 24,
                4,
                0xdead_beef,
            ),
            (
                "Section[0].PointerToLinenumbers",
                section + 28,
                4,
                0xabad_cafe,
            ),
            ("Section[0].NumberOfRelocations", section + 32, 2, 3),
            ("Section[0].NumberOfLinenumbers", section + 34, 2, 4),
        ];
        for (_, at, len, value) in expected {
            if len == 4 {
                fixture::dword(&mut bytes, at, value);
            } else {
                fixture::word(&mut bytes, at, value as u16);
            }
        }
        let image = parse(bytes);
        for (name, at, len, value) in expected {
            let field = image
                .fields
                .iter()
                .find(|field| field.name == name)
                .unwrap();
            assert_eq!(field.value, u64::from(value));
            assert_eq!(field.range, range(at as u64, len));
        }
        assert_eq!(
            image.va_to_file(image.entry.unwrap()),
            Ok(FileOffset::new(0x200))
        );
    }
}

#[test]
fn pe_file_tail_separates_overlay_padding_and_checked_metadata() {
    for machine in [0x14c, 0x8664] {
        let image = parse(fixture::file_tail_sample(machine));
        let layout = image.file_layout().unwrap();
        assert!(!layout.inventory_incomplete());
        let rows: Vec<_> = layout.ranges().iter().map(ToString::to_string).collect();
        assert_eq!(
            rows,
            [
                "FO 0000000000000000+200  Load-backed bytes",
                "FO 0000000000000200+480  Load-backed bytes",
                "FO 0000000000000680+80  Stored padding",
                "FO 0000000000000700+60  PE overlay (unclaimed)",
                "FO 0000000000000760+4  PE file metadata",
                "FO 0000000000000764+1C  PE overlay (unclaimed)",
                "FO 0000000000000780+20  PE file metadata",
                "FO 00000000000007A0+10  PE overlay (unclaimed)",
                "FO 00000000000007B0+12  PE file metadata",
                "FO 00000000000007C2+C  PE file metadata",
                "FO 00000000000007CE+32  PE overlay (unclaimed)",
            ]
        );
        for offset in [0x680, 0x700, 0x760, 0x770, 0x780, 0x7b0, 0x7c2, 0x7f0] {
            assert_eq!(
                image.file_to_va(FileOffset::new(offset)),
                Err(AddressError::Unmapped)
            );
        }
        let strings = record(&image, "PE.COFF.StringTable");
        assert_eq!(strings.record, range(0x7c2, 4));
        assert_eq!(strings.target, Some(range(0x7c2, 12)));
    }
}

#[test]
fn pe_section_coff_tables_partition_the_overlay_and_keep_exact_raw_ranges() {
    for (machine, minimum) in [(0x14c, 96), (0x8664, 112)] {
        let bytes = fixture::section_coff_sample(machine);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), true);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        let layout = image.file_layout().unwrap();
        assert!(!layout.inventory_incomplete());
        for (start, len, kind) in [
            (0x730, 20, FileRangeKind::PeMetadata),
            (0x744, 4, FileRangeKind::PeOverlay),
            (0x748, 12, FileRangeKind::PeMetadata),
            (0x754, 12, FileRangeKind::PeOverlay),
        ] {
            assert!(layout.ranges().contains(&ImageRange::File {
                range: range(start, len),
                kind,
            }));
        }
        let section = 0x98 + minimum + 17 * 8;
        for (name, field, target, expected) in [
            (
                "PE.Section[0].COFF.Relocations",
                24,
                range(0x730, 20),
                &b"COFF-RELOC-RAW-BYTES"[..],
            ),
            (
                "PE.Section[0].COFF.LineNumbers",
                28,
                range(0x748, 12),
                &b"COFF-LINES!!"[..],
            ),
        ] {
            let image = editor.executable().unwrap();
            let index = image
                .records
                .iter()
                .position(|row| row.name == name)
                .unwrap();
            let row = &image.records[index];
            assert_eq!(row.record, range(section + field, 4));
            assert_eq!(row.target, Some(target));
            assert_eq!(row.status, StructureStatus::Unsupported);
            assert_eq!(image.file_to_va(target.offset), Err(AddressError::Unmapped));
            let selection = image.structure_ref(index).unwrap();
            editor
                .dispatch(Command::GotoStructureRecord(selection))
                .unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(section + field));
            editor.dispatch(Command::GotoStructure(selection)).unwrap();
            assert_eq!(editor.cursor(), target.offset);
            let mut raw = vec![0; expected.len()];
            let read = editor
                .document_mut()
                .read_at(target.offset, &mut raw)
                .unwrap();
            assert_eq!(read, expected.len());
            assert_eq!(raw, expected);
        }
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn damaged_optional_pe_section_coff_descriptors_leave_other_claims_available() {
    let section = 0x98 + 112 + 17 * 8;
    for (pointer, entries, flag) in [
        (u32::MAX, 2, false),
        (0x730, 0, false),
        (0, 2, false),
        (0x730, 0xffff, true),
    ] {
        let mut bytes = fixture::section_coff_sample(0x8664);
        fixture::dword(&mut bytes, section + 24, pointer);
        fixture::word(&mut bytes, section + 32, entries);
        if flag {
            fixture::dword(&mut bytes, section + 36, 0x6100_0020);
        }
        let image = parse(bytes);
        let layout = image.file_layout().unwrap();
        assert!(layout.inventory_incomplete());
        assert_eq!(
            record(&image, "PE.Section[0].COFF.Relocations").target,
            None
        );
        assert_eq!(
            record(&image, "PE.Section[0].COFF.LineNumbers").target,
            Some(range(0x748, 12))
        );
        assert!(layout.ranges().contains(&ImageRange::File {
            range: range(0x748, 12),
            kind: FileRangeKind::PeMetadata,
        }));
        assert!(!layout.ranges().iter().any(|row| matches!(
            row,
            ImageRange::File {
                kind: FileRangeKind::PeOverlay,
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
fn malformed_pe_file_metadata_keeps_other_claims_and_checks_overlap() {
    let mut bytes = fixture::file_tail_sample(0x14c);
    fixture::dword(&mut bytes, 0x98 + 96 + 32, 0x690);
    fixture::dword(&mut bytes, 0x468, 0x900);
    fixture::dword(&mut bytes, 0x7c2, u32::MAX);
    let image = parse(bytes);
    let layout = image.file_layout().unwrap();
    assert!(layout.inventory_incomplete());
    for (offset, length, kind) in [
        (0x680, 0x10, FileRangeKind::Padding),
        (0x690, 0x20, FileRangeKind::Overlap),
        (0x6b0, 0x50, FileRangeKind::Padding),
        (0x700, 0xb0, FileRangeKind::OutsideLoadMap),
        (0x7b0, 18, FileRangeKind::PeMetadata),
        (0x7c2, 4, FileRangeKind::PeMetadata),
        (0x7c6, 0x3a, FileRangeKind::OutsideLoadMap),
    ] {
        assert!(layout.ranges().contains(&ImageRange::File {
            range: range(offset, length),
            kind
        }));
    }
    let strings = record(&image, "PE.COFF.StringTable");
    assert_eq!(strings.record, range(0x7c2, 4));
    assert_eq!(strings.target, None);
    assert_eq!(strings.status, StructureStatus::Unsupported);
    assert_eq!(
        record(&image, "PE.COFF.SymbolTable").target,
        Some(range(0x7b0, 18))
    );
    assert_eq!(record(&image, "PE.Debug[0]").target, None);
    assert_eq!(record(&image, "PE.Debug[1]").target, Some(range(0x500, 4)));
    assert_eq!(
        image.va_to_file(image.entry.unwrap()),
        Ok(FileOffset::new(0x200))
    );
}

#[test]
fn each_bad_pe_file_metadata_extent_leaves_unclassified_bytes_raw() {
    for machine in [0x14c, 0x8664] {
        let directory = 0x98 + if machine == 0x14c { 96 } else { 112 };
        for (at, value, descriptor) in [
            (directory + 32, 0x7f0, "PE.Directory[4] Security"),
            (directory + 48, 0x6000, "PE.Directory[6] Debug"),
            (directory + 52, 55, "PE.Directory[6] Debug"),
            (0x468, 0x800, "PE.Debug[0]"),
            (0x8c, 0x7ff, "PE.COFF.SymbolTable"),
            (0x8c, 0x7ed, "PE.COFF.StringTable"),
            (0x7c2, u32::MAX, "PE.COFF.StringTable"),
        ] {
            let mut bytes = fixture::file_tail_sample(machine);
            fixture::dword(&mut bytes, at, value);
            let image = parse(bytes);
            let layout = image.file_layout().unwrap();
            assert!(
                layout.inventory_incomplete(),
                "{machine:X}: {descriptor} at {at:X}"
            );
            assert!(!layout.ranges().iter().any(|row| matches!(
                row,
                ImageRange::File {
                    kind: FileRangeKind::PeOverlay,
                    ..
                }
            )));
            assert!(layout.ranges().contains(&ImageRange::File {
                range: range(0x680, 0x80),
                kind: FileRangeKind::Padding,
            }));
            assert_eq!(
                image.va_to_file(image.entry.unwrap()),
                Ok(FileOffset::new(0x200))
            );
        }
    }
}

#[test]
fn pe_directories_preserve_named_ordinal_duplicate_and_language_paths() {
    let image = parse(fixture::sample(0x14c));
    assert_eq!(image.format, BinaryFormat::Pe32);
    let leaves: Vec<_> = image
        .records
        .iter()
        .filter(|row| row.name.starts_with("PE.ResourceData"))
        .collect();
    assert_eq!(leaves.len(), 4);
    assert_eq!(
        leaves[0].name,
        "PE.ResourceData type #10 / name \"Café\" / language #1033"
    );
    assert_eq!(leaves[0].name, leaves[1].name);
    assert_eq!(leaves[0].record, range(0x360, 16));
    assert_eq!(leaves[1].record, range(0x370, 16));
    assert_eq!(leaves[0].target, Some(range(0x500, 4)));
    assert_eq!(leaves[1].target, Some(range(0x504, 2)));
    assert!(leaves[0].detail.contains("code page 1200"));
    assert!(leaves[2].name.contains("name #7 / language #1033"));
    assert_eq!(leaves[2].target, leaves[0].target);

    for (name, offset, length) in [
        ("PE.Directory[3] Exception", 0x4b8, 12),
        ("PE.Directory[9] TLS", 0x490, 24),
        ("PE.Directory[10] LoadConfiguration", 0x4d0, 16),
        ("PE.Directory[16] Unknown", 0x4e0, 4),
    ] {
        let row = record(&image, name);
        assert_eq!(row.status, StructureStatus::Unsupported);
        assert_eq!(row.target, Some(range(offset, length)));
    }
    assert_eq!(record(&image, "PE.Directory[0]").target, None);
}

#[test]
fn pe_global_pointer_requires_a_unique_file_position_and_zero_size() {
    for (machine, directory) in [(0x14c, 0xf8), (0x8664, 0x108)] {
        let field = directory + 8 * 8;
        for (rva, size, point, diagnostic) in [
            (
                0x1000,
                0,
                Some(0x200),
                "global pointer RVA has no declared payload",
            ),
            (0x1550, 0, None, "zero-fill"),
            (0x3000, 0, None, "no file-backed mapping"),
            (0x1000, 4, None, "global pointer size must be zero"),
            (0, 0, None, "absent"),
        ] {
            let mut bytes = fixture::sample(machine);
            fixture::dword(&mut bytes, field, rva);
            fixture::dword(&mut bytes, field + 4, size);
            let image = parse(bytes);
            let row = record(&image, "PE.Directory[8]");
            assert_eq!(row.record, range(field as u64, 8));
            assert_eq!(row.target, None);
            assert_eq!(row.target_point(), point.map(FileOffset::new));
            assert!(row.detail.contains(diagnostic), "{}", row.detail);
            assert_eq!(
                record(&image, "PE.Directory[4]").target,
                Some(range(0x780, 32))
            );
        }

        for (address, raw, diagnostic) in [
            (0x1000, 0x710, "ambiguous or crosses mappings"),
            (0x2000, 0x200, "ambiguous physical backing"),
        ] {
            let mut bytes = fixture::sample(machine);
            fixture::word(&mut bytes, 0x86, 2);
            let section = directory + 17 * 8 + 40;
            for (field, value) in [(8, 1), (12, address), (16, 1), (20, raw)] {
                fixture::dword(&mut bytes, section + field, value);
            }
            let image = parse(bytes);
            let row = record(&image, "PE.Directory[8]");
            assert_eq!(row.target, None);
            assert_eq!(row.target_point(), None);
            assert!(row.detail.contains(diagnostic), "{}", row.detail);
        }
    }
}

#[test]
fn pe_directories_distinguish_relocation_widths_file_only_certificates_and_debug() {
    for machine in [0x14c, 0x8664, 0x1c0, 0x1c4, 0xaa64] {
        let image = parse(fixture::sample(machine));
        assert_eq!(
            record(&image, "PE.Relocation[0:0]").target,
            Some(range(0x510, 4))
        );
        let paired = record(&image, "PE.Relocation[0:1]");
        assert_eq!(paired.record, range(0x40a, 4));
        assert_eq!(paired.target, Some(range(0x514, 2)));
        assert!(paired.detail.contains("0xFEDC"));
        assert_eq!(
            record(&image, "PE.Relocation[0:3]").target,
            matches!(machine, 0x1c0 | 0x1c4).then_some(range(0x518, 8))
        );
        assert_eq!(
            record(&image, "PE.Relocation[0:4]").target,
            (machine == 0x1c4).then_some(range(0x520, 8))
        );
        assert_eq!(
            record(&image, "PE.Relocation[0:5]").target,
            Some(range(0x528, 8))
        );
        let zero_fill = record(&image, "PE.Relocation[0:6]");
        assert_eq!(zero_fill.target, None);
        assert!(zero_fill.detail.contains("zero-fill"));
        assert_eq!(record(&image, "PE.Relocation[0:7]").target, None);

        let security = record(&image, "PE.Directory[4]");
        assert_eq!(security.target, Some(range(0x780, 32)));
        assert!(security.detail.contains("file offset"));
        assert_eq!(
            image.file_to_va(FileOffset::new(0x780)),
            Err(AddressError::Unmapped)
        );
        assert_eq!(
            record(&image, "PE.Certificate[0]").target,
            Some(range(0x788, 4))
        );
        assert_eq!(record(&image, "PE.Certificate[1]").record, range(0x790, 8));
        let debug = record(&image, "PE.Debug[0]");
        assert_eq!(debug.target, Some(range(0x760, 4)));
        assert_eq!(debug.record, range(0x450, 28));
        assert!(record(&image, "PE.Debug[1]").detail.contains("disagree"));
        assert_eq!(record(&image, "PE.Debug[1]").target, None);
    }
}

#[test]
fn pe_relocation_lookup_excludes_headers_padding_and_unbacked_writes() {
    let image = parse(fixture::sample(0x8664));
    let lookup = |offset, len| {
        image
            .relocation_writes_overlapping(range(offset, len))
            .map(|(_, _, record)| record.record)
            .collect::<Vec<_>>()
    };
    assert_eq!(lookup(0x513, 2), [range(0x408, 2), range(0x40a, 4)]);
    assert_eq!(lookup(0x52f, 1).len(), 1);
    assert!(lookup(0x530, 1).is_empty());
    assert!(lookup(0x400, 0x20).is_empty());
}

#[test]
fn pe_late_highadj_keeps_the_pair_and_rejects_a_truncated_suffix() {
    let (mut bytes, code, at) = fixture::many_base_relocations(0x14c);
    fixture::word(&mut bytes, at, 0x40a1);
    fixture::word(&mut bytes, at + 2, 0x30a8);
    let image = parse(bytes.clone());
    assert!(image.base_relocations_available());
    let instruction = range(code as u64, 16);
    let mut hits = image.relocation_writes_overlapping(instruction);
    let (index, kind, row) = hits.next().unwrap();
    assert_eq!(hits.next(), None);
    assert_eq!(kind, "HIGHADJ");
    assert_eq!(index + 1, image.structure_count());
    assert_eq!(row.record, range(at as u64, 4));
    assert_eq!(row.target, Some(range(code as u64 + 1, 2)));
    assert!(row.detail.contains("low adjustment 0x30A8"));
    let block = image.structure_record(index - 1).unwrap();
    assert_eq!(block.name, "PE.RelocationBlock[9]");
    assert_eq!(block.target, Some(row.record));
    assert!(image.structure_record(index + 1).is_none());
    assert!(image.structure_ref(index + 1).is_none());

    fixture::word(&mut bytes, at, 0x30a1);
    fixture::word(&mut bytes, at + 2, 0x40a8);
    let damaged = parse(bytes);
    assert!(!damaged.base_relocations_available());
    assert!(damaged.pointer_relocations.is_empty());
    assert!(
        record(&damaged, "PE.Directory[5]")
            .detail
            .contains("HIGHADJ")
    );
    let mut prefix = damaged.relocation_writes_overlapping(instruction);
    let (_, kind, row) = prefix.next().unwrap();
    assert_eq!(kind, "HIGHLOW");
    assert_eq!(row.record, range(at as u64, 2));
    assert_eq!(prefix.next(), None);
}

#[test]
fn pe_large_relocation_block_uses_chunked_reads_and_the_shared_byte_budget() {
    for len in [crate::MAX_READ_BYTES + 12, MAX_FORMAT_READ_BYTES] {
        let (mut bytes, code, _) = fixture::many_base_relocations(0x14c);
        let dirs = 0x98 + 96;
        let section = dirs + 17 * 8;
        let start = 0xa200;
        let end = start + len;
        bytes.resize(end.next_multiple_of(512), 0);
        bytes[start..].fill(0);
        let raw_len = (bytes.len() - 0x200) as u32;
        fixture::dword(
            &mut bytes,
            0x98 + 56,
            (raw_len + 4096).next_multiple_of(4096),
        );
        fixture::dword(&mut bytes, section + 8, raw_len);
        fixture::dword(&mut bytes, section + 16, raw_len);
        fixture::dword(&mut bytes, dirs + 5 * 8 + 4, len as u32);
        fixture::dword(&mut bytes, start, 0xa000);
        fixture::dword(&mut bytes, start + 4, len as u32);
        fixture::word(&mut bytes, end - 2, 0x30a1);
        let image = parse(bytes);
        let mut hits = image.relocation_writes_overlapping(range(code as u64, 5));
        if len == MAX_FORMAT_READ_BYTES {
            assert!(!image.base_relocations_available());
            assert!(
                record(&image, "PE.Directory[5]")
                    .detail
                    .contains("read bytes")
            );
            assert!(hits.next().is_none());
            continue;
        }
        assert!(image.base_relocations_available());
        assert_eq!(hits.next().unwrap().2.record, range((end - 2) as u64, 2));
        assert!(hits.next().is_none());
    }
}

#[test]
fn pe_base_relocations_stay_available_after_the_exception_list_fills_up() {
    let (mut bytes, code, at) = fixture::many_base_relocations(0x8664);
    // Each function has an exception row and a reference to missing unwind data.
    let directory = 0x98 + 112 + 3 * 8;
    fixture::dword(&mut bytes, directory, 0x1000);
    fixture::dword(&mut bytes, directory + 4, 2048 * 12);
    for i in 0..2048 {
        let start = 0x8000 + i as u32 * 2;
        fixture::dword(&mut bytes, 0x200 + i * 12, start);
        fixture::dword(&mut bytes, 0x204 + i * 12, start + 2);
        fixture::dword(&mut bytes, 0x208 + i * 12, 0xffff_fffc);
    }
    let image = parse(bytes);
    assert_eq!(image.records.len(), MAX_FORMAT_RECORDS);
    assert!(
        image
            .records
            .iter()
            .all(|row| row.kind != StructureKind::Relocation)
    );
    assert!(image.base_relocations_available());
    let (index, kind, row) = image
        .relocation_writes_overlapping(range(code as u64 + 9, 1))
        .next()
        .unwrap();
    assert!(index > MAX_FORMAT_RECORDS);
    assert_eq!(kind, "DIR64");
    assert_eq!(row.record, range(at as u64, 2));
    assert_eq!(row.target, Some(range(code as u64 + 2, 8)));
}

#[test]
fn pe_directory_damage_preserves_raw_records_and_other_directories() {
    for (at, value, text) in [
        (0x314, 0x8000_0000, "cycle"),
        (0x354, 0x8000_0080, "three levels"),
        (0x354, 0x100, "resource metadata exceeds"),
        (0x30c, 0xffff_0000, "table entries"),
        (0x390, 65, "resource UTF-16 name units"),
        (0x404, 0, "invalid PE relocation block size"),
        (0x780, 7, "certificate length"),
    ] {
        let mut bytes = fixture::sample(0x14c);
        fixture::dword(&mut bytes, at, value);
        let image = parse(bytes);
        let index = match at {
            0x404 => 5,
            0x780 => 4,
            _ => 2,
        };
        let row = record(&image, &format!("PE.Directory[{index}]"));
        assert_eq!(row.status, StructureStatus::Unsupported);
        assert!(row.target.is_some());
        assert!(row.detail.contains(text), "{}", row.detail);
        assert_eq!(image.entry, Some(VirtualAddress::new(0x401000)));
        assert_eq!(record(&image, "PE.Debug[0]").target, Some(range(0x760, 4)));
    }
    let mut end = fixture::sample(0x14c);
    fixture::dword(&mut end, 0x98 + 96 + 4 * 8, 0x7f8);
    let image = parse(end);
    assert!(
        record(&image, "PE.Directory[4]")
            .detail
            .contains("exceeds the file")
    );
    assert_eq!(record(&image, "PE.Directory[4]").target, None);
}

#[test]
fn overlapping_middle_and_stale_generation_cannot_invent_pe_targets() {
    let mut bytes = fixture::sample(0x14c);
    fixture::word(&mut bytes, 0x86, 2);
    let second = 0x98 + 96 + 17 * 8 + 40;
    for (offset, value) in [(8, 1), (12, 0x1301), (16, 1), (20, 0x740)] {
        fixture::dword(&mut bytes, second + offset, value);
    }
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.refresh_analysis();
    let image = editor.executable().unwrap();
    let (index, row) = image
        .records
        .iter()
        .enumerate()
        .find(|(_, row)| row.name.starts_with("PE.ResourceData"))
        .unwrap();
    assert!(row.detail.contains("ambiguous"));
    assert_eq!(row.target, None);
    let selected = image.structure_ref(index).unwrap();
    assert!(editor.dispatch(Command::GotoStructure(selected)).is_err());
    assert_eq!(editor.cursor(), FileOffset::new(0));
    editor
        .dispatch(Command::GotoStructureRecord(selected))
        .unwrap();
    assert_eq!(editor.cursor().get(), 0x360);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(4)).unwrap();
    assert!(
        editor
            .dispatch(Command::GotoStructureRecord(selected))
            .is_err()
    );
}

fn tls_fixture(machine: u16, terminated: bool) -> Vec<u8> {
    let mut bytes = fixture::sample(machine);
    let width = if machine == 0x8664 { 8 } else { 4 };
    let pointer = |bytes: &mut [u8], at, value: u64| {
        bytes[at..at + width].copy_from_slice(&value.to_le_bytes()[..width]);
    };
    let slot = if terminated { 0x560 } else { 0x700 - width };
    for (index, address) in [0x401340, 0x401341, 0x401510, (0x400e00 + slot) as u64]
        .into_iter()
        .enumerate()
    {
        pointer(&mut bytes, 0x490 + index * width, address);
    }
    fixture::dword(&mut bytes, 0x490 + 4 * width, 8);
    fixture::dword(&mut bytes, 0x494 + 4 * width, 0x0010_0000);
    pointer(&mut bytes, slot, 0x401000);
    if terminated {
        pointer(&mut bytes, slot + width, 0x499000);
    }
    bytes
}

#[test]
fn tls_preferred_vas_keep_template_index_and_callback_sources_distinct() {
    for machine in [0x14c, 0x8664] {
        let bytes = tls_fixture(machine, true);
        let image = parse(bytes);
        let width = u64::from(image.bitness / 8);
        let template = record(&image, "PE.TLS.Template");
        assert_eq!(template.record, range(0x490, 2 * width));
        assert_eq!(template.target, Some(range(0x540, 1)));
        let index = record(&image, "PE.TLS.Index");
        assert_eq!(index.record, range(0x490 + 2 * width, width));
        assert_eq!(index.target, None);
        assert!(index.detail.contains("zero-fill"));
        let callback = record(&image, "PE.TLS.Callback[0]");
        assert_eq!(callback.record, range(0x560, width));
        assert_eq!(callback.target, Some(range(0x200, 1)));
        let external = record(&image, "PE.TLS.Callback[1]");
        assert_eq!(external.record, range(0x560 + width, width));
        assert_eq!(external.target, None);
        let flags = record(&image, "PE.TLS.Storage");
        assert_eq!(flags.record, range(0x490 + 4 * width, 8));
        assert!(flags.detail.contains("8 zero-fill bytes"));
    }
}

#[test]
fn unterminated_tls_callback_array_stops_at_its_backed_region() {
    let image = parse(tls_fixture(0x8664, false));
    let directory = record(&image, "PE.Directory[9] TLS");
    assert_eq!(directory.target, Some(range(0x490, 40)));
    assert_eq!(directory.status, StructureStatus::Unsupported);
    assert!(directory.detail.contains("zero-fill"));
    assert_eq!(
        record(&image, "PE.TLS.Callback[0]").target,
        Some(range(0x200, 1))
    );
    assert!(
        !image
            .records
            .iter()
            .any(|entry| entry.name == "PE.TLS.Callback[1]")
    );
}

fn exception_fixture(version_and_flags: u8) -> Vec<u8> {
    let mut bytes = fixture::sample(0x8664);
    for (at, value) in [(0x4b8, 0x1000), (0x4bc, 0x1001), (0x4c0, 0x1370)] {
        fixture::dword(&mut bytes, at, value);
    }
    bytes[0x570..0x574].copy_from_slice(&[version_and_flags, 4, 3, 0xa5]);
    bytes
}

#[test]
fn amd64_unwind_record_checks_padding_handlers_and_exact_source_spans() {
    let mut bytes = exception_fixture(0x09);
    fixture::dword(&mut bytes, 0x570 + 12, 0x1000);
    let image = parse(bytes);
    let function = record(&image, "PE.Exception.Function[0]");
    assert_eq!(function.record, range(0x4b8, 12));
    assert_eq!(function.target, Some(range(0x200, 1)));
    let unwind = record(&image, "PE.Exception.Unwind[0]");
    assert_eq!(unwind.record, range(0x570, 16));
    assert_eq!(unwind.target, Some(range(0x200, 1)));
    assert!(unwind.detail.contains("3 unwind slots"));
    assert!(unwind.detail.contains("scaled frame offset 160"));
    assert!(unwind.detail.contains("handler RVA 0x1000"));
}

#[test]
fn unsupported_or_self_chained_unwind_stays_browsable_without_a_target() {
    let image = parse(exception_fixture(3));
    let unknown = record(&image, "PE.Exception.Unwind[0]");
    assert_eq!(unknown.record, range(0x570, 4));
    assert_eq!(unknown.status, StructureStatus::Unsupported);
    assert_eq!(unknown.target, None);
    let mut bytes = exception_fixture(0x21);
    for (at, value) in [(0x57c, 0x1000), (0x580, 0x1001), (0x584, 0x1370)] {
        fixture::dword(&mut bytes, at, value);
    }
    let image = parse(bytes);
    let chained = record(&image, "PE.Exception.Unwind[0]");
    assert_eq!(chained.record, range(0x570, 24));
    assert_eq!(chained.status, StructureStatus::Unsupported);
    assert_eq!(chained.target, None);
    assert!(
        chained
            .detail
            .contains("invalid chained runtime-function fields")
    );
}

#[test]
fn invalid_unwind_span_preserves_the_independent_runtime_function() {
    let mut bytes = exception_fixture(1);
    fixture::dword(&mut bytes, 0x4c0, 0x14fc);
    bytes[0x6fc..0x700].copy_from_slice(&[1, 0, 1, 0]);
    let image = parse(bytes);
    assert_eq!(
        record(&image, "PE.Exception.Function[0]").target,
        Some(range(0x200, 1))
    );
    let metadata = record(&image, "PE.Exception.UnwindReference[0]");
    assert_eq!(metadata.record, range(0x4c0, 4));
    assert!(metadata.detail.contains("zero-fill"));
    assert_eq!(metadata.target, None);
}

/// The stored RVAs of the exception rows as begin, end, unwind and handler.
fn exception_rows(image: &Executable) -> Vec<(PeExceptionKind, [Option<u64>; 4])> {
    image
        .pe_exceptions()
        .iter()
        .map(|row| {
            (
                row.kind,
                [row.begin, row.end, row.unwind, row.handler].map(|rva| rva.map(Rva::get)),
            )
        })
        .collect()
}

#[test]
fn exception_rows_link_the_function_unwind_and_handler() {
    let mut bytes = exception_fixture(0x09);
    fixture::dword(&mut bytes, 0x570 + 12, 0x1000);
    let image = parse(bytes);
    assert_eq!(
        exception_rows(&image),
        [(
            PeExceptionKind::Function,
            [Some(0x1000), Some(0x1001), Some(0x1370), Some(0x1000)]
        )]
    );
    let row = image.pe_exceptions()[0];
    assert_eq!(
        image.records[row.record_index].name,
        "PE.Exception.Function[0]"
    );
    assert_eq!(
        image.records[row.unwind_index.unwrap()].name,
        "PE.Exception.Unwind[0]"
    );

    // An unsupported layout or a span outside the file has no handler, and
    // the stored entry stays.
    for (flags, unwind, readable) in [(3, 0x1370, true), (1, 0x14fe, false)] {
        let mut bytes = exception_fixture(flags);
        fixture::dword(&mut bytes, 0x4c0, unwind);
        let image = parse(bytes);
        assert_eq!(
            exception_rows(&image),
            [(
                PeExceptionKind::Function,
                [Some(0x1000), Some(0x1001), Some(u64::from(unwind)), None]
            )]
        );
        assert_eq!(image.pe_exceptions()[0].unwind_index.is_some(), readable);
    }
}

fn load_config_fixture(machine: u16, size: u32, directory_size: u32) -> Vec<u8> {
    let mut bytes = fixture::sample(machine);
    let wide = machine == 0x8664;
    let directory = 0x98 + if wide { 112 } else { 96 } + 10 * 8;
    fixture::dword(&mut bytes, directory + 4, directory_size);
    bytes[0x4d0..0x4d0 + directory_size as usize].fill(0);
    fixture::dword(&mut bytes, 0x4d0, size);
    bytes
}

#[test]
fn load_configuration_keeps_preferred_va_cells_and_rva_records_distinct() {
    for machine in [0x14c, 0x8664] {
        let wide = machine == 0x8664;
        let width = if wide { 8 } else { 4 };
        let len = if wide { 192 } else { 120 };
        let mut bytes = load_config_fixture(machine, len + 3, len + 5);
        for (pe32, pe64, value) in [
            (48, 64, 0x1234),
            (60, 88, 0x401410),
            (64, 96, if wide { 0 } else { 0x401440 }),
            (68, 104, u64::from(!wide)),
            (72, 112, 0x401500),
            (80, 128, 0x401420),
            (84, 136, 2),
            (104, 160, 0x401430),
            (108, 168, 1),
        ] {
            let at = 0x4d0 + if wide { pe64 } else { pe32 };
            bytes[at..at + width].copy_from_slice(&value.to_le_bytes()[..width]);
        }
        fixture::dword(&mut bytes, 0x4d0 + if wide { 72 } else { 44 }, 0xa5);
        fixture::dword(&mut bytes, 0x4d0 + if wide { 144 } else { 88 }, 0x1000_0500);
        fixture::dword(&mut bytes, 0x620, 0x1000);
        bytes[0x624] = 0x02;
        fixture::dword(&mut bytes, 0x625, 0x1500);
        fixture::dword(&mut bytes, 0x630, 0x1410);
        fixture::dword(&mut bytes, 0x640, 0x1000);
        let image = parse(bytes);
        let metadata = |field| record(&image, &format!("PE.LoadConfig.{field}"));
        let directory = record(&image, "PE.Directory[10]");
        assert_eq!(directory.status, StructureStatus::Interpreted);
        assert_eq!(directory.target, Some(range(0x4d0, u64::from(len + 5))));
        assert_eq!(metadata("ProcessAffinityMask").detail, "0x1234");
        assert_eq!(metadata("ProcessHeapFlags").detail, "0xA5");
        assert_eq!(
            metadata("SecurityCookie").target,
            Some(range(0x610, width as u64))
        );
        let unmapped = metadata("GuardCFCheckFunctionPointer");
        assert!(unmapped.detail.contains("zero-fill"));
        assert_eq!(unmapped.target, None);
        assert_eq!(
            metadata("GuardCFFunctionTable").target,
            Some(range(0x620, 10))
        );
        assert_eq!(metadata("GuardFunction[0]").record, range(0x620, 5));
        assert_eq!(metadata("GuardFunction[0]").target, Some(range(0x200, 1)));
        assert_eq!(metadata("GuardFunction[1]").record, range(0x625, 5));
        assert_eq!(metadata("GuardFunction[1]").target, None);
        assert_eq!(
            metadata("AddressTakenIat[0]").target,
            Some(range(0x610, width as u64))
        );
        if !wide {
            assert_eq!(metadata("SafeSEH[0]").target, Some(range(0x200, 1)));
            assert!(
                exception_rows(&image)
                    .iter()
                    .all(|(kind, rvas)| *kind == PeExceptionKind::SafeSeh && rvas[3].is_some())
            );
            assert!(!image.pe_exceptions().is_empty());
        }
        assert_eq!(
            metadata("RawLayoutTail").record,
            range(0x4d0 + u64::from(len), 3)
        );
        assert_eq!(
            metadata("RawDirectoryTail").record,
            range(0x4d3 + u64::from(len), 2)
        );
        assert_eq!(
            record(&image, "PE.Certificate[0]").target,
            Some(range(0x788, 4))
        );
    }
}

#[test]
fn modern_pe_load_configuration_keeps_widths_and_bounded_table_targets() {
    for machine in [0x14c, 0x8664] {
        let wide = machine == 0x8664;
        let width = if wide { 8 } else { 4 };
        let size = if wide { 328 } else { 196 };
        let bytes = fixture::modern_load_config_sample(machine);
        let image = parse(bytes.clone());
        let field = |name| record(&image, &format!("PE.LoadConfig.{name}"));
        for (name, narrow, wide_at, len) in [
            ("ProcessHeapFlags", 44, 72, 4),
            ("ProcessAffinityMask", 48, 64, width),
            ("DynamicValueRelocTable", 120, 192, width),
            ("CHPEMetadataPointer", 124, 200, width),
            ("GuardRFFailureRoutine", 128, 208, width),
            ("GuardRFFailureRoutineFunctionPointer", 132, 216, width),
            ("DynamicValueRelocTableOffset", 136, 224, 4),
            ("DynamicValueRelocTableSection", 140, 228, 2),
            ("Reserved2", 142, 230, 2),
            ("GuardRFVerifyStackPointerFunctionPointer", 144, 232, width),
            ("HotPatchTableOffset", 148, 240, 4),
            ("Reserved3", 152, 244, 4),
            ("EnclaveConfigurationPointer", 156, 248, width),
            ("VolatileMetadataPointer", 160, 256, width),
            ("GuardEHContinuationTable", 164, 264, width),
            ("GuardEHContinuationCount", 168, 272, width),
            ("GuardXFGCheckFunctionPointer", 172, 280, width),
            ("GuardXFGDispatchFunctionPointer", 176, 288, width),
            ("GuardXFGTableDispatchFunctionPointer", 180, 296, width),
            ("CastGuardOsDeterminedFailureMode", 184, 304, width),
            ("GuardMemcpyFunctionPointer", 188, 312, width),
            ("UmaFunctionPointers", 192, 320, width),
        ] {
            assert_eq!(
                field(name).record,
                range(0x4d0 + if wide { wide_at } else { narrow }, len),
                "{name}"
            );
        }
        assert_eq!(field("ProcessHeapFlags").detail, "0xA5");
        assert_eq!(field("ProcessAffinityMask").detail, "0x1234");
        assert_eq!(field("DynamicValueRelocTableSection").detail, "0x2");
        assert_eq!(field("GuardRFFailureRoutine").target, Some(range(0x200, 1)));
        assert_eq!(
            field("GuardRFFailureRoutineFunctionPointer").target,
            Some(range(0x670, width))
        );
        assert_eq!(
            field("GuardXFGTableDispatchFunctionPointer").target,
            Some(range(0x6f8, width))
        );
        assert_eq!(field("GuardMemcpyFunctionPointer").target, None);
        assert!(
            field("GuardMemcpyFunctionPointer")
                .detail
                .contains("zero-fill")
        );
        assert!(
            field("UmaFunctionPointers")
                .detail
                .contains("payload layout")
        );
        assert!(
            field("DynamicValueRelocTable")
                .detail
                .contains("preferred VA")
        );
        assert_eq!(field("DynamicValueRelocTable").target, None);

        assert_eq!(
            field("GuardLongJumpTargetTable").target,
            Some(range(0x640, 15))
        );
        assert_eq!(field("GuardLongJumpTarget[0]").record, range(0x640, 5));
        assert_eq!(
            field("GuardLongJumpTarget[0]").target,
            Some(range(0x200, 1))
        );
        assert_eq!(field("GuardLongJumpTarget[1]").record, range(0x645, 5));
        assert_eq!(field("GuardLongJumpTarget[1]").target, None);
        assert!(
            field("GuardLongJumpTarget[1]")
                .detail
                .contains("reserved metadata")
        );
        assert!(field("GuardLongJumpTarget[2]").detail.contains("zero-fill"));
        assert_eq!(
            field("GuardEHContinuationTable").target,
            Some(range(0x650, 8))
        );
        assert_eq!(field("GuardEHContinuation[0]").record, range(0x650, 4));
        assert_eq!(
            field("GuardEHContinuation[0]").target,
            Some(range(0x210, 1))
        );
        assert_eq!(field("GuardEHContinuation[1]").target, None);
        assert_eq!(field("RawLayoutTail").record, range(0x4d0 + size, 3));
        assert_eq!(field("RawDirectoryTail").record, range(0x4d3 + size, 2));

        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        let selector = |name| {
            let at = image
                .records
                .iter()
                .position(|row| row.name == name)
                .unwrap();
            image.structure_ref(at).unwrap()
        };
        let good = selector("PE.LoadConfig.GuardEHContinuation[0]");
        let bad = selector("PE.LoadConfig.GuardEHContinuation[1]");
        let origin = FileOffset::new(0x20);
        editor.dispatch(Command::Goto(origin)).unwrap();
        let history = editor.navigation_order();
        assert!(editor.dispatch(Command::GotoStructure(bad)).is_err());
        assert_eq!(editor.cursor(), origin);
        assert_eq!(editor.navigation_order(), history);
        editor.dispatch(Command::GotoStructureRecord(bad)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x654));
        editor.dispatch(Command::GotoStructure(good)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x210));
    }
}

#[test]
fn modern_pe_load_configuration_distinguishes_empty_and_partial_tables() {
    for machine in [0x14c, 0x8664] {
        let wide = machine == 0x8664;
        let width = if wide { 8 } else { 4 };
        let pointer = if wide { 264 } else { 164 };
        let mut bytes = fixture::modern_load_config_sample(machine);
        // Keep the entire pointer and only the first byte of the count.
        fixture::dword(&mut bytes, 0x4d0, (pointer + width + 1) as u32);
        let image = parse(bytes.clone());
        let table = record(&image, "PE.LoadConfig.GuardEHContinuationTable");
        assert_eq!(table.target, None);
        assert!(table.detail.contains("table count is outside"));
        assert_eq!(
            record(&image, "PE.LoadConfig.RawLayoutTail").record,
            range(0x4d0 + (pointer + width) as u64, 1)
        );
        assert_eq!(
            record(&image, "PE.LoadConfig.GuardLongJumpTargetTable").target,
            Some(range(0x640, 15))
        );

        fixture::dword(&mut bytes, 0x4d0, (pointer + 2 * width) as u32);
        bytes[0x4d0 + pointer..0x4d0 + pointer + 2 * width].fill(0);
        let image = parse(bytes.clone());
        assert!(
            record(&image, "PE.LoadConfig.GuardEHContinuationTable")
                .detail
                .contains("declared empty")
        );
        fixture::dword(&mut bytes, 0x4d0 + if wide { 144 } else { 88 }, 0x1001_0000);
        let image = parse(bytes);
        assert!(
            record(&image, "PE.LoadConfig.GuardEHContinuationTable")
                .detail
                .contains("not declared")
        );
    }
}

#[test]
fn modern_pe_load_configuration_keeps_aliased_table_bytes_out_of_navigation() {
    for machine in [0x14c, 0x8664] {
        let wide = machine == 0x8664;
        let mut bytes = fixture::modern_load_config_sample(machine);
        fixture::word(&mut bytes, 0x86, 2);
        let section = 0x98 + if wide { 112 } else { 96 } + 17 * 8 + 40;
        bytes[section..section + 6].copy_from_slice(b".alias");
        for (offset, value) in [
            (8, 4),
            (12, 0x2000),
            (16, 4),
            (20, 0x654),
            (36, 0x4000_0040),
        ] {
            fixture::dword(&mut bytes, section + offset, value);
        }
        let image = parse(bytes);
        let table = record(&image, "PE.LoadConfig.GuardEHContinuationTable");
        assert_eq!(table.target, None);
        assert!(
            table.detail.contains("ambiguous physical backing"),
            "{}",
            table.detail
        );
        assert!(
            !image
                .records
                .iter()
                .any(|row| row.name.starts_with("PE.LoadConfig.GuardEHContinuation["))
        );
        assert_eq!(
            record(&image, "PE.LoadConfig.GuardLongJumpTargetTable").target,
            Some(range(0x640, 15))
        );
    }
}

#[test]
fn load_configuration_rejects_bad_sizes_and_preserves_partial_and_bounded_tables() {
    let image = parse(load_config_fixture(0x14c, 32, 16));
    let directory = record(&image, "PE.Directory[10]");
    assert_eq!(directory.status, StructureStatus::Unsupported);
    assert_eq!(directory.target, Some(range(0x4d0, 16)));
    assert!(directory.detail.contains("0x4D0"), "{}", directory.detail);

    let image = parse(load_config_fixture(0x8664, 29, 29));
    assert_eq!(
        record(&image, "PE.LoadConfig.RawLayoutTail").record,
        range(0x4e8, 5)
    );
    assert!(
        !image
            .records
            .iter()
            .any(|row| row.name.contains("DeCommit"))
    );

    let mut bytes = load_config_fixture(0x8664, 192, 192);
    bytes[0x558..0x560].copy_from_slice(&u64::MAX.to_le_bytes());
    fixture::dword(&mut bytes, 0x550, 0x401420);
    let image = parse(bytes);
    let table = record(&image, "PE.LoadConfig.GuardCFFunctionTable");
    assert_eq!(table.target, None);
    assert!(table.detail.contains("byte count overflows"));

    let mut bytes = load_config_fixture(0x8664, 192, 192);
    bytes.resize(0x1600, 0);
    let section = 0x98 + 112 + 17 * 8;
    fixture::dword(&mut bytes, section + 8, 0x1400);
    fixture::dword(&mut bytes, section + 16, 0x1400);
    fixture::dword(&mut bytes, 0x550, 0x401420);
    fixture::dword(&mut bytes, 0x558, 257);
    let image = parse(bytes);
    let table = record(&image, "PE.LoadConfig.GuardCFFunctionTable");
    assert_eq!(table.status, StructureStatus::Unsupported);
    assert_eq!(table.target, Some(range(0x620, 257 * 4)));
    assert!(table.detail.contains("256-entry interpretation limit"));
    assert!(
        !image
            .records
            .iter()
            .any(|row| row.name.contains("GuardFunction["))
    );
}

#[test]
fn aarch64_exception_records_distinguish_packed_xdata_and_parent_sources() {
    let mut bytes = fixture::sample(0xaa64);
    fixture::dword(&mut bytes, 0x98 + 112 + 3 * 8 + 4, 24);
    for (at, value) in [
        (0x4b8, 0x1000),
        (0x4bc, (3 << 23) | (2 << 13) | (4 << 2) | 1),
        (0x4c0, 0x1010),
        (0x4c4, 0x1370),
        (0x4c8, 0x1040),
        (0x4cc, 0x12b8 | 3),
        (0x570, 5 | (1 << 20) | (1 << 22) | (2 << 27)),
        (0x580, 0x1100),
    ] {
        fixture::dword(&mut bytes, at, value);
    }
    let image = parse(bytes);
    let directory = record(&image, "PE.Directory[3]");
    assert_eq!(directory.status, StructureStatus::Interpreted);
    let packed = record(&image, "PE.Exception.Function[0]");
    assert_eq!(packed.record, range(0x4b8, 8));
    assert_eq!(packed.target, Some(range(0x200, 16)));
    assert!(packed.detail.contains("3 FP registers"));
    assert!(packed.detail.contains("stack frame 48 bytes"));
    let full = record(&image, "PE.Exception.Function[1]");
    assert_eq!(full.target, Some(range(0x210, 20)));
    let unwind = record(&image, "PE.Exception.Unwind[1]");
    assert_eq!(unwind.record, range(0x570, 20));
    assert_eq!(unwind.target, Some(range(0x300, 4)));
    let link = record(&image, "PE.Exception.Link[2]");
    assert_eq!(link.record, range(0x4c8, 8));
    assert_eq!(link.target, Some(range(0x4b8, 8)));
    assert_eq!(
        exception_rows(&image),
        [
            (
                PeExceptionKind::Function,
                [Some(0x1000), Some(0x1010), None, None]
            ),
            (
                PeExceptionKind::Function,
                [Some(0x1010), Some(0x1024), Some(0x1370), Some(0x1100)]
            ),
            (PeExceptionKind::Link, [Some(0x1040), None, None, None]),
        ]
    );
}

#[test]
fn aarch64_exception_data_rejects_cross_region_extents_and_self_links() {
    let mut bytes = fixture::sample(0xaa64);
    fixture::dword(&mut bytes, 0x98 + 112 + 3 * 8 + 4, 16);
    for (at, value) in [
        (0x4b8, 0x1000),
        (0x4bc, 0x14fc),
        (0x4c0, 0x1020),
        (0x4c4, 0x12c0 | 3),
        (0x6fc, 4),
    ] {
        fixture::dword(&mut bytes, at, value);
    }
    let image = parse(bytes);
    let function = record(&image, "PE.Exception.Function[0]");
    let unwind = record(&image, "PE.Exception.Unwind[0]");
    assert_eq!(unwind.record, range(0x6fc, 4));
    assert!(unwind.detail.contains("zero-fill"));
    assert_eq!(unwind.target, None);
    assert_eq!(function.target, Some(range(0x200, 16)));
    let link = record(&image, "PE.Exception.Link[1]");
    assert_eq!(link.target, None);
    assert!(link.detail.contains("different record"));
}

#[test]
fn pe_runtime_directory_reads_are_bounded_on_a_large_document() {
    use std::{cell::Cell, io, rc::Rc};
    struct Sparse {
        header: Vec<u8>,
        read_bytes: Rc<Cell<usize>>,
    }

    impl ByteSource for Sparse {
        fn len(&self) -> u64 {
            1 << 40
        }

        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            self.read_bytes.set(self.read_bytes.get() + out.len());
            out.fill(0);
            if offset.get() < self.header.len() as u64 {
                let start = offset.get() as usize;
                let length = out.len().min(self.header.len() - start);
                out[..length].copy_from_slice(&self.header[start..start + length]);
            }
            Ok(out.len())
        }
    }

    for machine in [0x14c, 0x8664] {
        let read_bytes = Rc::new(Cell::new(0));
        let source = Sparse {
            header: fixture::runtime_sample(machine),
            read_bytes: read_bytes.clone(),
        };
        let image = inspect(&mut Document::new(source), None).unwrap().unwrap();
        assert_eq!(
            record(&image, "PE.TLS.Callback[0]").target,
            Some(range(0x230, 1))
        );
        assert!(
            record(&image, "PE.LoadConfig.SecurityCookie")
                .target
                .is_some()
        );
        assert!(read_bytes.get() <= 4096, "{} bytes read", read_bytes.get());
    }
}

#[test]
fn pe_resource_strings_preserve_language_ordinal_and_exact_utf16_spans() {
    for machine in [0x14c, 0x8664] {
        let bytes = fixture::string_table_sample(machine);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        assert_eq!(
            image
                .records
                .iter()
                .filter(|row| matches!(row.kind, StructureKind::ResourceString { .. }))
                .count(),
            48
        );
        for (prefix, value, offset, units) in [
            ("ID 0 / language #1033", "Alpha", 0x500, 5),
            ("ID 0 / language #1041", "Beta", 0x540, 4),
            ("ID 1 / language #1041", "日本語", 0x54a, 3),
            ("ID 16 / language #1033", "Gamma", 0x580, 5),
            ("ID 17 / language #1033", "rocket 🚀", 0x58c, 9),
        ] {
            let row = record(image, &format!("PE.ResourceString {prefix}"));
            assert_eq!(row.detail, value);
            assert_eq!(row.record, range(offset, units * 2 + 2));
            assert_eq!(row.target, Some(range(offset + 2, units * 2)));
        }
        let empty = record(image, "PE.ResourceString ID 2 / language #1033");
        assert_eq!(empty.record, range(0x516, 2));
        assert_eq!(empty.target, None);
        assert!(empty.detail.is_empty());

        let index = image
            .records
            .iter()
            .position(|row| row.name == "PE.ResourceString ID 17 / language #1033")
            .unwrap();
        let selection = image.structure_ref(index).unwrap();
        editor.dispatch(Command::GotoStructure(selection)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x58e));
        editor.dispatch(Command::BeginEdit).unwrap();
        editor.dispatch(Command::WriteByte(b'R')).unwrap();
        let cursor = editor.cursor();
        let generation = editor.document().generation();
        assert!(editor.dispatch(Command::GotoStructure(selection)).is_err());
        assert_eq!(editor.cursor(), cursor);
        assert_eq!(editor.document().generation(), generation);
    }
}

#[test]
fn malformed_or_oversized_rt_string_preserves_raw_payload_and_later_languages() {
    const RAW_ENGLISH: &str = "PE.ResourceData type #6 / name #1 / language #1033";
    let mut invalid = fixture::string_table_sample(0x14c);
    fixture::word(&mut invalid, 0x502, 0xd800);
    let image = parse(invalid);
    let row = record(&image, "PE.ResourceString ID 0 / language #1033");
    assert_eq!(row.status, StructureStatus::Unsupported);
    assert_eq!(row.record, range(0x500, 12));
    assert_eq!(row.target, None);
    assert_eq!(row.detail, "Invalid UTF-16");
    assert_eq!(record(&image, RAW_ENGLISH).target, Some(range(0x500, 50)));
    assert_eq!(
        record(&image, "PE.ResourceString ID 1 / language #1033").detail,
        "Café"
    );

    let mut truncated = fixture::string_table_sample(0x14c);
    fixture::dword(&mut truncated, 0x374, 11);
    let image = parse(truncated);
    let raw = record(&image, RAW_ENGLISH);
    assert_eq!(raw.target, Some(range(0x500, 11)));
    assert!(raw.detail.contains("truncated RT_STRING value"));
    assert_eq!(
        record(&image, "PE.ResourceString ID 0 / language #1041").detail,
        "Beta"
    );
    assert_eq!(
        record(&image, "PE.ResourceString ID 16 / language #1033").detail,
        "Gamma"
    );

    let mut oversized = fixture::string_table_sample(0x14c);
    oversized.resize(0x12000, 0);
    fixture::dword(&mut oversized, 0x98 + 56, 0x12000);
    let section = 0x98 + 96 + 17 * 8;
    fixture::dword(&mut oversized, section + 8, 0x11000);
    fixture::dword(&mut oversized, section + 16, 0x11000);
    fixture::dword(&mut oversized, 0x370, 0x1600);
    fixture::dword(&mut oversized, 0x374, 0x10001);
    let image = parse(oversized);
    let raw = record(&image, RAW_ENGLISH);
    assert_eq!(raw.target, Some(range(0x800, 0x10001)));
    assert!(raw.detail.contains("PE string resource payload bytes"));
    assert_eq!(
        record(&image, "PE.ResourceString ID 0 / language #1041").detail,
        "Beta"
    );
}
