use super::*;
use crate::{Command, Editor, MemorySource, instructions::DecodeMode};

#[path = "../../../../tests/fixtures/ne_images.rs"]
mod fixtures;
use fixtures::{CODE, DATA, ENTRY, HEADER, SEGMENTS, ne, put16};

fn offset(value: usize) -> FileOffset {
    FileOffset::new(value as u64)
}

fn range(start: usize, len: u64) -> FileRange {
    FileRange {
        offset: offset(start),
        len,
    }
}

fn address(segment: u16, offset: u16) -> VirtualAddress {
    NeAddress { segment, offset }.packed()
}

fn inspect_bytes(bytes: Vec<u8>) -> Executable {
    inspect(&mut Document::new(MemorySource::new(bytes)), None)
        .unwrap()
        .unwrap()
}

#[test]
fn linker4_ne_bounds_the_fixed_header_and_keeps_loader_tables() {
    for table in [0x34, 0x36, 0x40] {
        for resources in [false, true] {
            let image = inspect_bytes(fixtures::with_link4(table, resources));
            let header = image.ne.unwrap();
            let compact = table < 0x40;
            assert_eq!(
                header.header,
                range(HEADER, if compact { 0x34 } else { 0x40 })
            );
            assert_eq!(header.segment_table, Some(range(HEADER + table, 32)));
            assert_eq!(header.target_os, if compact { None } else { Some(0) });
            for name in [
                "NE.TargetOS",
                "NE.AdditionalFlags",
                "NE.ResourceCount",
                "NE.ExpectedVersion",
            ] {
                assert_eq!(
                    image.fields.iter().any(|field| field.name == name),
                    !compact
                );
            }
            assert_eq!(image.va_to_file(address(1, 4)), Ok(offset(ENTRY)));
            assert_eq!(image.ne_modules(), ["KERNEL"]);
            assert!(
                image
                    .ne_exports()
                    .iter()
                    .any(|export| export.name == "First")
            );
            let entry = image
                .records
                .iter()
                .find(|row| row.name == "Entry #1")
                .unwrap();
            assert_eq!(entry.target, Some(range(ENTRY, 1)));
            if resources {
                assert!(image.records.iter().any(|row| {
                    row.name == "Resource type #10 / id #3" && row.target == Some(range(0x380, 4))
                }));
            }
        }
    }
}

#[test]
fn compact_ne_keeps_later_module_ordinals_and_qualified_resources() {
    let image = inspect_bytes(fixtures::with_damaged_module_reference());
    assert_eq!(image.ne_modules(), ["KERNEL"]);
    assert!(image.file_layout().unwrap().inventory_incomplete());
    let record = |name| image.records.iter().find(|row| row.name == name).unwrap();
    let invalid = record("ModuleRef #1");
    assert_eq!(invalid.record, range(0x134, 2));
    assert_eq!(invalid.target, None);
    assert_eq!(invalid.status, StructureStatus::Unsupported);
    let kernel = record("ModuleRef #2 KERNEL");
    assert_eq!(kernel.record, range(0x136, 2));
    assert_eq!(kernel.target, Some(range(0x139, 7)));
    assert_eq!(
        record("Resource type #10 / id #3").target,
        Some(range(0x380, 4))
    );
    assert_eq!(record("NE.Fixup[1:1]").status, StructureStatus::Unsupported);
    let other = record("NE.Fixup[1:2]");
    assert!(other.detail.contains("external KERNEL.#7"));
    assert_eq!(other.target, None);
}

#[test]
fn linker3_ne_uses_only_recorded_header_fields_to_map_segments() {
    for (table, header_len) in [(0x30, 0x30), (0x32, 0x30), (0x34, 0x34), (0x40, 0x40)] {
        let image = inspect_bytes(fixtures::with_link3(table));
        let header = image.ne.unwrap();
        assert_eq!(header.header, range(HEADER, header_len));
        assert_eq!(header.segment_table, Some(range(HEADER + table, 32)));
        assert_eq!(image.entry, Some(address(1, 4)));
        assert_eq!(image.va_to_file(address(1, 4)), Ok(offset(ENTRY)));
        assert_eq!(image.ne_modules(), ["KERNEL"]);
        assert!(
            image
                .ne_exports()
                .iter()
                .any(|export| export.name == "Movable")
        );
        for name in ["NE.MovableEntryCount", "NE.SectorShift"] {
            assert_eq!(
                image.fields.iter().any(|field| field.name == name),
                header_len >= 0x34
            );
        }
        let (data, fourth) = if header_len == 0x30 {
            (0x400, 0x600)
        } else {
            (DATA, fixtures::ITERATED)
        };
        assert_eq!(image.va_to_file(address(2, 2)), Ok(offset(data + 2)));
        assert_eq!(image.ne_segments[2].stored(), None);
        assert_eq!(image.ne_segments[3].stored(), Some(range(fourth, 0x10)));
        assert!(image.records.iter().any(|record| {
            record.name == "Entry #4" && record.target == Some(range(data + 2, 1))
        }));
    }
}

#[test]
fn early_ne_replay_keeps_flag_cells_and_loader_records_independent() {
    for (major, table, header_len) in [
        (1, 0x30, 0x30),
        (2, 0x32, 0x30),
        (3, 0x30, 0x30),
        (3, 0x32, 0x30),
        (3, 0x34, 0x34),
        (4, 0x34, 0x34),
        (4, 0x36, 0x34),
        (4, 0x40, 0x40),
    ] {
        let image = inspect_bytes(fixtures::with_early_linker(major, table));
        let header = image.ne.unwrap();
        assert_eq!(header.header, range(HEADER, header_len));
        assert_eq!(header.segment_table, Some(range(HEADER + table, 32)));

        let flags = image
            .fields
            .iter()
            .find(|field| field.name == "NE.Flags")
            .unwrap();
        assert_eq!(flags.value, 0x0321);
        assert_eq!(flags.range, range(HEADER + 0x0c, 2));
        for absent in [
            "NE.TargetOS",
            "NE.AdditionalFlags",
            "NE.ResourceCount",
            "NE.ExpectedVersion",
        ] {
            assert_eq!(
                image.fields.iter().any(|field| field.name == absent),
                header_len == 0x40,
                "linker {major}, table {table:02X}: {absent}"
            );
        }

        let record = |name| image.records.iter().find(|row| row.name == name).unwrap();
        let module = record("ModuleRef #1 KERNEL");
        assert_eq!(module.record, range(0xf4, 2));
        assert_eq!(module.target, Some(range(0xf9, 7)));
        let entry = record("Entry #4");
        assert_eq!(entry.record, range(0x109, 6));
        let data = if header_len == 0x30 { 0x400 } else { DATA };
        assert_eq!(entry.target, Some(range(data + 2, 1)));
        assert_eq!(image.va_to_file(address(1, 4)), Ok(offset(ENTRY)));
        assert_eq!(image.va_to_file(address(2, 0)), Ok(offset(data)));
    }
}

#[test]
fn short_ne_header_keeps_dos_fallback_when_segment_storage_is_invalid() {
    let mut bytes = fixtures::with_link3(0x30);
    put16(&mut bytes, HEADER + 0x30 + 8, 1);
    let image = inspect_bytes(bytes);
    assert_eq!(image.format, BinaryFormat::Mz);
    assert!(image.ne.is_none());
    assert!(
        image
            .notes
            .iter()
            .any(|note| note.contains("segments overlap"))
    );

    let mut bytes = fixtures::with_link3(0x32);
    bytes.truncate(HEADER + 0x32 + 31);
    assert_eq!(inspect_bytes(bytes).format, BinaryFormat::Mz);
}

#[test]
fn malformed_or_unidentified_linker4_ne_keeps_raw_data_and_checked_mappings() {
    for (major, table) in [(4, 0x32), (5, 0x34)] {
        let mut bytes = fixtures::with_link4(0x34, false);
        bytes[HEADER + 2] = major;
        put16(&mut bytes, HEADER + 0x22, table);
        let image = inspect_bytes(bytes);
        assert_eq!(image.format, BinaryFormat::Mz);
        assert!(image.ne.is_none());
    }
    let mut bytes = fixtures::with_link4(0x34, false);
    bytes.truncate(HEADER + 0x34 + 31);
    assert_eq!(inspect_bytes(bytes).format, BinaryFormat::Mz);

    let mut bytes = fixtures::with_link4(0x36, true);
    bytes[0x13a..0x140].copy_from_slice(b"DOSAPP");
    let image = inspect_bytes(bytes);
    assert_eq!(image.va_to_file(address(1, 4)), Ok(offset(ENTRY)));
    assert_eq!(image.ne_modules(), ["DOSAPP"]);
    assert!(
        !image
            .records
            .iter()
            .any(|row| row.kind == StructureKind::ResourceData)
    );
    assert!(
        image
            .notes
            .iter()
            .any(|note| note.contains("resource layout is undetermined"))
    );
}

#[test]
fn win16_os_fixups_resolve_source_sites_without_file_targets() {
    let bytes = fixtures::with_os_fixups();
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
    editor.refresh_analysis();
    let image = editor.executable().unwrap();
    for (index, symbols) in [
        "FIARQQ / FJARQQ",
        "FISRQQ / FJSRQQ",
        "FICRQQ / FJCRQQ",
        "FIERQQ",
        "FIDRQQ",
        "FIWRQQ",
    ]
    .into_iter()
    .enumerate()
    {
        let prefix = format!("NE.Fixup[1:{}]", index + 1);
        let row = image.records.iter().find(|row| row.name == prefix).unwrap();
        assert_eq!(row.record, range(CODE + 0x22 + index * 8, 8));
        assert_eq!(row.target, None);
        assert_eq!(row.status, StructureStatus::Interpreted);
        assert!(row.detail.contains(symbols), "{}", row.detail);
        let source = image
            .records
            .iter()
            .find(|row| row.name == format!("{prefix}.Source[1]"))
            .unwrap();
        assert_eq!(source.record, range(CODE + index * 2, 2));
        assert_eq!(source.target, None);
    }
    let (index, row) = image
        .records
        .iter()
        .enumerate()
        .find(|(_, row)| row.name == "NE.Fixup[1:1].Source[2]")
        .unwrap();
    assert_eq!(row.record, range(CODE + 0x10, 2));
    let selection = image.structure_ref(index).unwrap();
    editor
        .dispatch(Command::GotoStructureRecord(selection))
        .unwrap();
    assert_eq!(editor.cursor(), offset(CODE + 0x10));
    assert!(editor.dispatch(Command::GotoStructure(selection)).is_err());
    assert_eq!(editor.cursor(), offset(CODE + 0x10));
    assert!(!editor.document().is_dirty());

    for (at, value, reason) in [
        (
            CODE + 0x26,
            7,
            "unsupported operating-system-specific fixup",
        ),
        (
            CODE + 0x28,
            1,
            "unsupported operating-system-specific fixup",
        ),
        (CODE + 0x10, 0, "cycle in NE fixup source chain"),
    ] {
        let mut malformed = bytes.clone();
        put16(&mut malformed, at, value);
        let image = inspect_bytes(malformed);
        let row = image
            .records
            .iter()
            .find(|row| row.name == "NE.Fixup[1:1]")
            .unwrap();
        assert_eq!(row.status, StructureStatus::Unsupported);
        assert!(row.detail.contains(reason), "{}", row.detail);
        assert!(
            image
                .records
                .iter()
                .all(|row| !row.name.starts_with("NE.Fixup[1:1].Source"))
        );
        assert!(
            image
                .records
                .iter()
                .any(|row| row.name == "NE.Fixup[1:2].Source[1]")
        );
    }
    let mut os2 = bytes;
    os2[HEADER + 0x36] = 1;
    let image = inspect_bytes(os2);
    assert!(
        image
            .records
            .iter()
            .any(|row| row.name == "NE.Fixup[1:1]" && row.status == StructureStatus::Unsupported)
    );
}

#[test]
fn win16_self_loader_pointers_use_checked_local_fixups_and_raw_sources() {
    let bytes = fixtures::with_self_loader();
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
    for (name, source, target) in [
        ("BootApp", 4, Some(0x30)),
        ("LoadAppSeg", 8, Some(0x34)),
        ("MyAlloc", 0x10, None),
        ("EntryAddrProc", 0x14, None),
        ("ExitProc", 0x18, Some(0x38)),
        ("SetOwner", 0x24, None),
    ] {
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        let name = format!("NE.SelfLoader.{name}");
        let index = image
            .records
            .iter()
            .position(|row| row.name == name)
            .unwrap();
        let row = &image.records[index];
        assert_eq!(row.record, range(CODE + source, 4));
        assert_eq!(row.target, target.map(|at| range(CODE + at, 1)));
        assert_eq!(row.status, StructureStatus::Interpreted);
        assert_eq!(
            row.kind,
            if target.is_some() {
                StructureKind::EntryPoint
            } else {
                StructureKind::Import
            }
        );
        let field = image
            .fields
            .iter()
            .find(|field| field.name == name)
            .unwrap();
        assert_eq!(field.range, row.record);
        let selection = image.structure_ref(index).unwrap();
        editor
            .dispatch(Command::GotoStructureRecord(selection))
            .unwrap();
        assert_eq!(editor.cursor(), offset(CODE + source));
        let jump = editor.dispatch(Command::GotoStructure(selection));
        if let Some(target) = target {
            jump.unwrap();
            assert_eq!(editor.cursor(), offset(CODE + target));
        } else {
            assert!(jump.is_err());
            assert_eq!(editor.cursor(), offset(CODE + source));
        }
    }
    assert!(!editor.document().is_dirty());
    let mut actual = vec![0; bytes.len()];
    editor
        .document_mut()
        .read_at(offset(0), &mut actual)
        .unwrap();
    assert_eq!(actual, bytes);
    let loader = editor
        .executable()
        .unwrap()
        .ne
        .unwrap()
        .self_loader
        .unwrap();
    assert_eq!(loader.words[0], 0x3041);
    assert_eq!(loader.startup, Some(offset(CODE + 0x30)));
    assert_eq!(loader.reload, None);
    assert_eq!(loader.exit, None);
    let all_chained = inspect_bytes(fixtures::with_chained_self_loader())
        .ne
        .unwrap()
        .self_loader
        .unwrap();
    assert_eq!(all_chained.reload, Some(offset(CODE + 0x34)));
    assert_eq!(all_chained.exit, Some(offset(CODE + 0x38)));
}

#[test]
fn win16_self_loader_recognizes_exact_version_and_never_uses_unchecked_pointers() {
    let original = fixtures::with_self_loader();
    let table = |image: &Executable| {
        image
            .records
            .iter()
            .position(|row| row.name == "NE.SelfLoader")
            .unwrap()
    };
    let target = |image: &Executable, name: &str| {
        image
            .records
            .iter()
            .find(|row| row.name.strip_prefix("NE.SelfLoader.") == Some(name))
            .and_then(|row| row.target)
    };
    let mut unknown = original.clone();
    put16(&mut unknown, CODE, 0x00a0);
    let image = inspect_bytes(unknown);
    assert_eq!(image.records[table(&image)].record, range(CODE, 0x28));
    assert_eq!(
        image.records[table(&image)].status,
        StructureStatus::Unsupported
    );
    assert_eq!(target(&image, "BootApp"), None);

    let mut truncated = original.clone();
    put16(&mut truncated, SEGMENTS + 2, 0x26);
    let image = inspect_bytes(truncated);
    let row = &image.records[table(&image)];
    assert_eq!(row.record, range(CODE, 0x26));
    assert_eq!(row.status, StructureStatus::Unsupported);
    assert!(row.detail.contains("Truncated"));

    let mut stored_selector = original.clone();
    put16(&mut stored_selector, CODE + 8, 0x34);
    put16(&mut stored_selector, CODE + 10, 1);
    let image = inspect_bytes(stored_selector);
    assert_eq!(target(&image, "LoadAppSeg"), None);
    assert_eq!(target(&image, "BootApp"), Some(range(CODE + 0x30, 1)));

    let mut out_of_segment = original.clone();
    put16(&mut out_of_segment, CODE + 0x40 + 2 + 4, 2);
    put16(&mut out_of_segment, CODE + 0x40 + 2 + 6, 0);
    let image = inspect_bytes(out_of_segment);
    assert_eq!(target(&image, "BootApp"), None);
    assert_eq!(target(&image, "ExitProc"), Some(range(CODE + 0x38, 1)));

    let mut duplicate = original.clone();
    put16(&mut duplicate, CODE + 0x40, 4);
    duplicate.copy_within(CODE + 0x42..CODE + 0x4a, CODE + 0x5a);
    let image = inspect_bytes(duplicate);
    assert_eq!(target(&image, "BootApp"), None);
    assert_eq!(target(&image, "LoadAppSeg"), Some(range(CODE + 0x34, 1)));

    let mut os2 = original;
    os2[HEADER + 0x36] = 1;
    let image = inspect_bytes(os2);
    assert!(
        !image
            .records
            .iter()
            .any(|row| row.name.starts_with("NE.SelfLoader"))
    );
    assert!(image.records.iter().any(|row| row.name == "NE.Fixup[1:1]"));
}

#[test]
fn iterated_segments_keep_real_packed_bounds_and_read_only_logical_bytes() {
    for os2 in [false, true] {
        let packed = fixtures::ITERATED;
        let bytes = fixtures::with_iterated(os2);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        assert_eq!(image.entry, Some(address(4, 6)));
        assert_eq!(
            image.file_to_va(offset(packed)),
            Err(AddressError::Unmapped)
        );
        assert_eq!(image.va_to_file(address(4, 6)), Err(AddressError::Unmapped));
        assert_eq!(image.records[3].target, Some(range(packed, 11)));
        let source = image.compressed_sections()[0];
        assert_eq!(source.section_header, range(SEGMENTS + 3 * 8, 8));
        assert_eq!(source.payload, range(packed, 11));
        assert_eq!(source.decoded_len, 10);
        let mut job = editor
            .start_compressed_section(image.compressed_section_ref(4).unwrap())
            .unwrap();
        let decoded = loop {
            if let Some(decoded) = editor.step_compressed_section(&mut job).unwrap() {
                break decoded;
            }
        };
        assert_eq!(
            decoded.read(compressed::LogicalOffset::new(0), 10),
            Some(&[0x90, 0xc3, 0x90, 0xc3, 0x90, 0xc3, 0x90, 0xc3, 0xf4, 0xf4][..])
        );
        assert!(
            decoded
                .read(compressed::LogicalOffset::new(10), 1)
                .is_none()
        );
        assert!(!editor.document().is_dirty());
        editor
            .document_mut()
            .overwrite(offset(packed + 4), &[0xc3])
            .unwrap();
        assert!(editor.step_compressed_section(&mut job).is_err());
    }
}

#[test]
fn malformed_iteration_leaves_other_segments_and_raw_access_intact() {
    for (field, value) in [(0, 0), (0, u16::MAX), (2, 0), (2, 12)] {
        let packed = fixtures::ITERATED;
        let mut bytes = fixtures::with_iterated(false);
        put16(&mut bytes, packed + field, value);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        assert_eq!(image.format, BinaryFormat::Ne);
        assert_eq!(image.records[0].target, Some(range(CODE, 0x20)));
        assert_eq!(image.records[3].status, StructureStatus::Unsupported);
        assert!(image.compressed_sections().is_empty());
        editor.dispatch(Command::Goto(offset(packed))).unwrap();
        assert_eq!(editor.cursor(), offset(packed));
    }
}

#[test]
fn iterated_fixups_read_links_from_the_decoded_domain() {
    use compressed::{LogicalLocation, LogicalOffset};

    let image = inspect_bytes(fixtures::with_iterated_fixups());
    let logical = |offset, len| {
        Some(LogicalLocation {
            section: 4,
            offset: LogicalOffset::new(offset),
            len,
        })
    };
    let index = |name| {
        image
            .records
            .iter()
            .position(|row| row.name == name)
            .unwrap()
    };
    let first = index("NE.Fixup[4:1]");
    let second = index("NE.Fixup[4:2]");
    assert_eq!(
        image.records[first].record,
        range(fixtures::ITERATED + 16, 8)
    );
    assert_eq!(
        image.records[second].record,
        range(fixtures::ITERATED + 24, 8)
    );
    for row in [
        first,
        second,
        index("Entry #1"),
        index("ResidentName First"),
    ] {
        assert_eq!(image.records[row].target, None);
        assert_eq!(image.logical_target(row), logical(6, 1));
    }
    let source_sites: Vec<_> = image
        .records
        .iter()
        .enumerate()
        .filter(|(_, row)| row.name.starts_with("NE.Fixup[4:") && row.name.contains(".Source"))
        .map(|(index, row)| (row.record, image.logical_record(index)))
        .collect();
    let packed = range(fixtures::ITERATED, 14);
    assert_eq!(
        source_sites,
        [
            (packed, logical(0, 2)),
            (packed, logical(4, 2)),
            (packed, logical(6, 2))
        ]
    );
}

#[test]
fn header_and_segment_records_link_exact_backing_bytes() {
    let bytes = ne();
    let image = inspect_bytes(bytes.clone());
    assert_eq!(
        (image.format, image.machine, image.bitness),
        (BinaryFormat::Ne, Machine::X86, 16)
    );
    assert_eq!(image.entry, Some(address(1, 4)));
    assert!(image.image_base.is_none());
    let header = image.ne.unwrap();
    assert!(image.dos.is_none());
    let stub = image.dos_stub.unwrap();
    assert_eq!((stub.load_offset(), stub.image_size()), (0x40, 0x80));
    assert_eq!(stub.entry_offset(), 0x40);
    assert_eq!(stub.newer_header, offset(HEADER));
    assert_eq!(
        image
            .fields
            .iter()
            .find(|field| field.name == "DOS.e_ip")
            .unwrap()
            .range,
        range(20, 2),
    );
    assert_eq!(header.header, range(HEADER, 64));
    assert_eq!(header.segment_table, Some(range(SEGMENTS, 32)));
    assert_eq!(header.stack.unwrap().to_string(), "0003:0028");
    for field in &image.fields {
        let mut word = [0; 8];
        let pos = field.range.offset.get() as usize;
        let len = field.range.len as usize;
        word[..len].copy_from_slice(&bytes[pos..pos + len]);
        assert_eq!(field.value, u64::from_le_bytes(word), "{}", field.name);
    }
    assert_eq!(image.records.len(), 4);
    assert_eq!(image.ne_segments().len(), 4);
    for (index, segment) in image.ne_segments().iter().enumerate() {
        let source = SEGMENTS + index * 8;
        let fields = [
            segment.sector,
            segment.image_len,
            segment.flags,
            segment.minimum_allocation,
        ];
        for (field, value) in fields.into_iter().enumerate() {
            assert_eq!(
                value.to_le_bytes(),
                bytes[source + field * 2..source + field * 2 + 2]
            );
        }
        assert_eq!(image.regions[index].header, range(source, 8));
    }
    for (index, record) in image.records.iter().enumerate() {
        assert_eq!(record.kind, StructureKind::Segment);
        assert_eq!(record.record, range(SEGMENTS + index * 8, 8));
    }
    assert_eq!(image.records[0].target, Some(range(CODE, 0x20)));
    assert_eq!(image.records[1].target, Some(range(DATA, 0x10)));
    assert_eq!(image.records[2].target, None);
    assert_eq!(image.records[3].target, None);
    assert_eq!(image.records[3].status, StructureStatus::Unsupported);
}

#[test]
fn navigation_preserves_ordinals_and_rejects_unbacked_addresses() {
    let image = inspect_bytes(ne());
    assert_eq!(image.file_to_va(offset(DATA)), Ok(address(2, 0)));
    assert_eq!(image.va_to_file(address(1, 4)), Ok(offset(ENTRY)));
    assert_eq!(
        image.va_to_file(address(2, 0x10)),
        Err(AddressError::ZeroFill)
    );
    assert_eq!(
        image.va_to_file(address(3, 0x28)),
        Err(AddressError::ZeroFill)
    );
    assert_eq!(image.va_to_file(address(4, 0)), Err(AddressError::Unmapped));
    assert_eq!(image.file_to_va(offset(0x320)), Err(AddressError::Unmapped));

    let mut editor = Editor::new(Document::new(MemorySource::new(ne())), false);
    assert!(editor.goto_expression(".A").is_err());
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.cursor(), offset(ENTRY));
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_16));
    let rows = editor.code_rows(1).unwrap();
    let instruction = &rows[0].instruction;
    assert_eq!(instruction.address, address(1, 4));
    assert_eq!(instruction.direct_branch.unwrap().address, address(1, 0xa));
    assert_eq!(instruction.length, 2);
    for (expression, target) in [
        (".A", CODE + 0xa),
        (".20002", DATA + 2),
        ("0001:0004", ENTRY),
    ] {
        editor.goto_expression(expression).unwrap();
        assert_eq!(editor.cursor(), offset(target));
    }
    for expression in [
        ".20010",
        ".30000",
        ".40000",
        ".50000",
        ".100000000",
        "0000:0004",
    ] {
        assert!(editor.goto_expression(expression).is_err(), "{expression}");
        assert_eq!(editor.cursor(), offset(ENTRY));
    }
    assert!(editor.assemble_at_cursor("nop").is_err());
    assert!(!editor.document().is_dirty());
}

#[test]
fn zero_encoded_alignment_and_lengths_preserve_full_segment_and_ip_wrap() {
    let mut bytes = ne();
    bytes.resize(CODE + 0x10000, 0);
    put16(&mut bytes, HEADER + 0x1c, 1);
    put16(&mut bytes, HEADER + 0x32, 0);
    put16(&mut bytes, SEGMENTS, 1);
    put16(&mut bytes, SEGMENTS + 2, 0);
    put16(&mut bytes, SEGMENTS + 6, 0);
    bytes[CODE + 0xfffe..][..2].copy_from_slice(&[0xeb, 4]);

    let image = inspect_bytes(bytes.clone());
    assert_eq!(image.records[0].target, Some(range(CODE, 0x10000)));
    assert_eq!(
        image.va_to_file(address(1, 0xffff)),
        Ok(offset(CODE + 0xffff))
    );
    assert_eq!(image.va_to_file(address(2, 0)), Err(AddressError::Unmapped));
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor
        .dispatch(Command::Goto(offset(CODE + 0xfffe)))
        .unwrap();
    let rows = editor.code_rows(1).unwrap();
    assert_eq!(
        rows[0].instruction.direct_branch.unwrap().address,
        address(1, 4)
    );
}

#[test]
fn malformed_ne_keeps_the_valid_dos_stub_and_raw_bytes() {
    for (at, value, reason) in [
        (HEADER + 0x22, 1, "inside the header"),
        (HEADER + 0x1c, u16::MAX, "table entries"),
        (HEADER + 0x32, u16::MAX, "alignment shift"),
        (SEGMENTS, 8, "inside the header"),
        (SEGMENTS + 2, 0xffff, "out-of-range"),
        (SEGMENTS + 8, 0x21, "segments overlap"),
    ] {
        let mut bytes = ne();
        put16(&mut bytes, at, value);
        let image = inspect_bytes(bytes);
        assert_eq!(image.format, BinaryFormat::Mz, "{reason}");
        assert_eq!(image.dos.unwrap().newer_header, Some(offset(HEADER)));
        assert!(image.notes[0].contains(reason), "{:?}", image.notes);
    }
    let mut bytes = ne();
    bytes.truncate(HEADER + 3);
    assert_eq!(inspect_bytes(bytes).format, BinaryFormat::Mz);
}

#[test]
fn ne_export_inventory_keeps_ordinals_names_residency_and_targets() {
    let image = inspect_bytes(fixtures::with_named_exports());
    let exports: Vec<_> = image
        .ne_exports()
        .iter()
        .map(|export| {
            (
                export.ordinal,
                export.name.as_str(),
                export.resident,
                image.records[export.record_index].target,
            )
        })
        .collect();
    assert_eq!(
        exports,
        [
            (1, "Zebra", true, Some(range(DATA + 2, 1))),
            (2, "G", true, Some(range(ENTRY, 1))),
            (4, "Aardvrk", false, Some(range(CODE + 0x10, 1))),
        ]
    );
}

#[test]
fn ne_loader_records_follow_exact_entries_names_and_imports() {
    let bytes = fixtures::with_loader();
    let image = inspect_bytes(bytes.clone());
    assert!(image.notes.is_empty(), "{:?}", image.notes);
    assert_eq!(image.ne_modules(), ["GDI", "IO"]);
    assert!(
        !image
            .records
            .iter()
            .any(|row| matches!(row.name.as_str(), "Entry #2" | "Entry #3"))
    );
    for (name, source, target, detail, status) in [
        (
            "Entry #1",
            range(0x102, 3),
            Some(range(ENTRY, 1)),
            "fixed 0001:0004",
            StructureStatus::Interpreted,
        ),
        (
            "Entry #4",
            range(0x109, 6),
            Some(range(DATA + 2, 1)),
            "movable 0002:0002",
            StructureStatus::Interpreted,
        ),
        (
            "Entry #5",
            range(0x10f, 6),
            None,
            "allocation only",
            StructureStatus::Interpreted,
        ),
        (
            "Entry #6",
            range(0x117, 3),
            None,
            "constant 1234",
            StructureStatus::Interpreted,
        ),
        (
            "Entry #7",
            range(0x11c, 3),
            None,
            "invalid segment address",
            StructureStatus::Unsupported,
        ),
        (
            "ResidentName DEMO",
            range(0xe0, 7),
            None,
            "module identity",
            StructureStatus::Interpreted,
        ),
        (
            "ResidentName First",
            range(0xe7, 8),
            Some(range(ENTRY, 1)),
            "entry #1",
            StructureStatus::Interpreted,
        ),
        (
            "ResidentName G",
            range(0xef, 4),
            None,
            "unresolved entry #2",
            StructureStatus::Unsupported,
        ),
        (
            "NonresidentName Movable",
            range(0x357, 10),
            Some(range(DATA + 2, 1)),
            "entry #4",
            StructureStatus::Interpreted,
        ),
        (
            "ModuleRef #1 GDI",
            range(0xf4, 2),
            Some(range(0xf9, 4)),
            "offset 0001",
            StructureStatus::Interpreted,
        ),
        (
            "ModuleRef #2 IO",
            range(0xf6, 2),
            Some(range(0xfd, 3)),
            "offset 0005",
            StructureStatus::Interpreted,
        ),
    ] {
        let row = image
            .records
            .iter()
            .find(|row| row.name == name)
            .unwrap_or_else(|| panic!("{name}"));
        assert_eq!(
            (row.record, row.target, row.status),
            (source, target, status),
            "{name}"
        );
        assert!(row.detail.contains(detail), "{name}: {}", row.detail);
    }

    let index = image
        .records
        .iter()
        .position(|row| row.name == "NonresidentName Movable")
        .unwrap();
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.refresh_analysis();
    let selection = editor.executable().unwrap().structure_ref(index).unwrap();
    editor
        .dispatch(Command::GotoStructureRecord(selection))
        .unwrap();
    assert_eq!(editor.cursor(), offset(0x357));
    editor.dispatch(Command::GotoStructure(selection)).unwrap();
    assert_eq!(editor.cursor(), offset(DATA + 2));
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(0x7f)).unwrap();
    assert!(editor.dispatch(Command::GotoStructure(selection)).is_err());
}

#[test]
fn malformed_ne_loader_tables_preserve_checked_segments_and_other_tables() {
    use fixtures::with_loader;
    for (at, value, note, missing) in [
        (HEADER + 0x06, 0xffff, "entry table", "Entry #1"),
        (0xe0, 0x00ff, "resident names", "ResidentName"),
        (
            HEADER + 0x2c,
            CODE as u16,
            "nonresident names",
            "NonresidentName",
        ),
        (HEADER + 0x1e, u16::MAX, "module references", "ModuleRef"),
    ] {
        let mut bytes = with_loader();
        put16(&mut bytes, at, value);
        let image = inspect_bytes(bytes);
        assert_eq!(image.format, BinaryFormat::Ne);
        assert_eq!(image.va_to_file(address(1, 4)), Ok(offset(ENTRY)));
        assert!(
            image.notes.iter().any(|text| text.contains(note)),
            "{:?}",
            image.notes
        );
        assert!(
            !image
                .records
                .iter()
                .any(|row| row.name.starts_with(missing))
        );
    }
    let mut bytes = with_loader();
    bytes[0x10a] = 0;
    let image = inspect_bytes(bytes);
    let row = image
        .records
        .iter()
        .find(|row| row.name == "Entry #4")
        .unwrap();
    assert_eq!(row.record, range(0x109, 6));
    assert_eq!(row.target, None);
    assert_eq!(row.status, StructureStatus::Unsupported);
    assert!(row.detail.contains("invalid movable entry marker"));
}

#[test]
fn ne_windows_and_os2_resources_preserve_distinct_payload_domains() {
    for (os2, expected) in [
        (
            false,
            vec![
                (
                    "Resource type #10 / id #3",
                    range(0xea, 12),
                    Some(range(0x380, 4)),
                    StructureStatus::Interpreted,
                ),
                (
                    "Resource type \"DATA\" / id \"Named\"",
                    range(0xfe, 12),
                    Some(range(0x390, 8)),
                    StructureStatus::Interpreted,
                ),
            ],
        ),
        (
            true,
            vec![
                (
                    "Resource type #5 / id #1",
                    range(0xe0, 4),
                    Some(range(DATA, 0x10)),
                    StructureStatus::Interpreted,
                ),
                (
                    "Resource type #5 / id #2",
                    range(0xe4, 4),
                    None,
                    StructureStatus::Interpreted,
                ),
                (
                    "Resource type #5 / id #3",
                    range(0xe8, 4),
                    None,
                    StructureStatus::Unsupported,
                ),
            ],
        ),
    ] {
        let bytes = fixtures::with_resources(os2);
        let image = inspect_bytes(bytes.clone());
        assert!(image.notes.is_empty(), "{:?}", image.notes);
        let rows: Vec<_> = image
            .records
            .iter()
            .enumerate()
            .filter(|(_, row)| row.kind == StructureKind::ResourceData)
            .collect();
        assert_eq!(rows.len(), expected.len());
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.refresh_analysis();
        for ((index, row), (name, record, target, status)) in rows.into_iter().zip(expected) {
            assert_eq!(
                (row.name.as_str(), row.record, row.target, row.status),
                (name, record, target, status)
            );
            let selection = editor.executable().unwrap().structure_ref(index).unwrap();
            editor
                .dispatch(Command::GotoStructureRecord(selection))
                .unwrap();
            assert_eq!(editor.cursor(), record.offset);
            let result = editor.dispatch(Command::GotoStructure(selection));
            if let Some(target) = target {
                result.unwrap();
                assert_eq!(editor.cursor(), target.offset);
            } else {
                assert!(result.is_err());
                assert_eq!(editor.cursor(), record.offset);
            }
        }
    }
}

#[test]
fn ne_resource_errors_keep_raw_records_and_other_directories() {
    for (at, value, reason) in [
        (0xea, 0x30, "payload overlaps loader tables"),
        (0xea, 0xffff, "payload exceeds file"),
        (0xf0, 0x2d, "invalid resource identifier"),
    ] {
        let mut bytes = fixtures::with_resources(false);
        put16(&mut bytes, at, value);
        let image = inspect_bytes(bytes);
        let row = image
            .records
            .iter()
            .find(|row| row.record == range(0xea, 12))
            .unwrap();
        assert_eq!(
            (row.target, row.status),
            (None, StructureStatus::Unsupported)
        );
        assert!(row.detail.contains(reason));
        assert!(
            image
                .records
                .iter()
                .any(|row| row.target == Some(range(0x390, 8)))
        );
        assert_eq!(image.entry, Some(address(1, 4)));
    }
    for (os2, at, value, reason) in [
        (false, 0xe0, u16::MAX, "alignment shift"),
        (false, 0xe4, u16::MAX, "NE resources"),
        (
            true,
            HEADER + 0x34,
            5,
            "resource count exceeds the segment count",
        ),
    ] {
        let mut bytes = fixtures::with_resources(os2);
        put16(&mut bytes, at, value);
        let image = inspect_bytes(bytes);
        assert!(
            image.notes.iter().any(|note| note.contains(reason)),
            "{:?}",
            image.notes
        );
        assert!(
            image
                .records
                .iter()
                .all(|row| row.kind != StructureKind::ResourceData)
        );
        assert!(image.records.iter().any(|row| row.name == "Entry #4"));
    }
    let mut bytes = fixtures::with_resources(false);
    bytes[HEADER + 0x36] = 4;
    let image = inspect_bytes(bytes);
    assert_eq!(image.format, BinaryFormat::Ne);
    assert!(image.notes[0].contains("target OS 4 are unsupported"));
    assert_eq!(image.records.len(), 4);
}

#[test]
fn ne_decode_follows_internal_far_fixups_and_revalidates_edited_records() {
    let bytes = fixtures::with_internal_far_fixups();
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
    editor
        .dispatch(Command::SetMode(crate::ViewMode::Code))
        .unwrap();
    for (start, target, ip, length) in [(ENTRY, DATA + 4, 4, 5), (CODE + 0x10, DATA + 2, 2, 8)] {
        editor.dispatch(Command::Goto(offset(start))).unwrap();
        let viewport = crate::BookmarkViewport {
            top: offset(CODE),
            column: 0,
        };
        editor.set_navigation_viewport(viewport);
        let row = &editor.code_rows(1).unwrap()[0];
        assert_eq!(row.instruction.bytes(), &bytes[start..start + length]);
        let branch = row.branch_target().expect("checked NE far fixup");
        assert_eq!(branch.address, address(2, ip));
        assert_eq!(branch.mode, DecodeMode::X86_16);
        let follow = editor
            .dispatch(Command::FollowBranch(row.branch_number.unwrap()))
            .unwrap();
        assert!(matches!(follow, crate::Effect::PositionViewport(at) if at == offset(target)));
        assert_eq!(editor.cursor(), offset(target));
        let restore = editor.dispatch(Command::ReturnNavigation).unwrap();
        assert!(matches!(restore, crate::Effect::RestoreNavigation(saved) if saved == viewport));
        assert_eq!(editor.cursor(), offset(start));
    }

    editor.dispatch(Command::Goto(offset(ENTRY))).unwrap();
    let fixup = CODE + 0x22;
    for (at, replacement) in [
        (fixup + 1, vec![4]),                   // Additive far pointer.
        (fixup + 1, vec![1, 5, 0, 1, 0, 4, 0]), // External procedure by ordinal.
        (fixup + 4, vec![3]),                   // Allocation-only target.
        (fixup + 8 + 2, vec![5, 0]),            // A second fixup overlaps this operand.
        (fixup + 8, vec![0x7f]),                // An unreadable source extent in the same segment.
        (SEGMENTS + 8 + 4, vec![1, 0]),         // Destination is a data segment.
        (SEGMENTS + 8 + 4, vec![0, 0x20]),      // Destination needs 32-bit segment mode.
        (SEGMENTS + 4, vec![0, 0]),             // No fixup stream for this segment.
    ] {
        editor
            .document_mut()
            .overwrite(offset(at), &replacement)
            .unwrap();
        let row = &editor.code_rows(1).unwrap()[0];
        assert!(row.branch_target().is_none(), "edited file offset {at:X}");
        let navigation = editor.navigation_order();
        assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
        assert_eq!(editor.cursor(), offset(ENTRY));
        assert_eq!(editor.navigation_order(), navigation);
        assert!(editor.document_mut().undo().unwrap());
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor(), offset(DATA + 4));
        editor.dispatch(Command::ReturnNavigation).unwrap();
    }
    assert_eq!(editor.document().source().as_slice(), &bytes);
    assert!(!editor.document().is_dirty());
}

#[test]
fn ne_decode_names_only_complete_and_unambiguous_external_far_operands() {
    let bytes = fixtures::with_ordinal_imports();
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
    editor
        .dispatch(Command::SetMode(crate::ViewMode::Code))
        .unwrap();
    let lookup = |editor: &mut Editor<MemorySource>| {
        let row = editor.code_rows(1).unwrap().remove(0);
        assert!(row.branch_target().is_none());
        assert!(row.branch_number.is_none());
        assert!(row.operand.is_none());
        row.ne_ordinal_import(editor.executable().unwrap())
            .map(|(module, ordinal)| (module.to_owned(), ordinal))
    };
    for (start, name, ordinal) in [(ENTRY, "GDI", 7), (CODE + 0x10, "IO", 9)] {
        editor.dispatch(Command::Goto(offset(start))).unwrap();
        assert_eq!(lookup(&mut editor), Some((name.into(), ordinal)));
        assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
    }

    editor.dispatch(Command::Goto(offset(ENTRY))).unwrap();
    for (at, replacement) in [
        (CODE + 0x23, [5, 5]), // The target has a stored addend.
        (CODE + 0x24, [4, 0]), // The source is not aligned with the operand.
        (CODE + 0x26, [0, 0]), // Invalid one-based module ordinal.
        (CODE + 0x28, [0, 0]), // Invalid procedure ordinal.
        (CODE + 0x2c, [5, 0]), // A second record touches the first operand.
    ] {
        editor
            .document_mut()
            .overwrite(offset(at), &replacement)
            .unwrap();
        assert_eq!(lookup(&mut editor), None, "edited file offset {at:X}");
        assert!(editor.document_mut().undo().unwrap());
        assert_eq!(lookup(&mut editor), Some(("GDI".into(), 7)));
    }
    assert_eq!(editor.document().source().as_slice(), &bytes);
    assert!(!editor.document().is_dirty());
}

#[test]
fn ne_references_distinguish_segment_ordinals_and_relocation_sources() {
    use crate::{ReferenceDomain, ReferenceKind, ReferenceListProgress, SearchProgress, ViewMode};

    let mut bytes = fixtures::with_internal_far_fixups();
    // Both near jumps land at IP 0004, but only the second is in segment 2.
    bytes[CODE + 9..CODE + 11].copy_from_slice(&[0xeb, 0xf9]);
    bytes[DATA + 5..DATA + 10].copy_from_slice(&[0x90, 0x90, 0x90, 0xeb, 0xfa]);
    let target = offset(DATA + 4);
    let record = range(CODE + 0x22, 8);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::Goto(target)).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    for (index, (start, width, kind, mode)) in [
        (ENTRY, 5, ReferenceKind::Branch, ViewMode::Code),
        (
            ENTRY + 1,
            4,
            ReferenceKind::Relocation { record },
            ViewMode::Hex,
        ),
        (DATA + 8, 2, ReferenceKind::Branch, ViewMode::Code),
    ]
    .into_iter()
    .enumerate()
    {
        if index != 0 {
            editor.dispatch(Command::NextReference).unwrap();
        }
        for _ in 0..bytes.len() {
            match editor.step_search(1).unwrap() {
                Some(SearchProgress::Pending { .. }) => continue,
                progress => assert_eq!(progress, Some(SearchProgress::Found(offset(start)))),
            }
            break;
        }
        let hit = editor.reference_hit().unwrap();
        assert_eq!(hit.source, range(start, width));
        assert_eq!(hit.kind, kind);
        assert_eq!(hit.destination, address(2, 4));
        assert_eq!(hit.bytes(), &bytes[start..start + width as usize]);
        assert_eq!(editor.mode(), mode);
    }

    let open = Command::OpenReferenceList {
        scope: None,
        raw_pointers: None,
    };
    editor.dispatch(Command::Goto(target)).unwrap();
    editor.dispatch(open).unwrap();
    let query = editor.reference_list().unwrap().query();
    assert_eq!(query.domain, ReferenceDomain::Ne);
    assert_eq!(query.destination_label(), "NE 0002:0004");
    for _ in 0..bytes.len() {
        if editor.step_reference_list(3).unwrap() != ReferenceListProgress::Scanning {
            break;
        }
    }
    let list = editor.reference_list().unwrap();
    assert_eq!(list.progress(), ReferenceListProgress::Complete);
    assert_eq!(list.hits().len(), 3);
    editor.dispatch(Command::FollowReferenceHit(1)).unwrap();
    assert_eq!(editor.cursor(), offset(ENTRY + 1));
    assert_eq!(editor.mode(), ViewMode::Hex);
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), target);
    assert_eq!(editor.mode(), ViewMode::Code);

    // One invalid source descriptor suppresses the unverified fixup stream.
    editor.dispatch(open).unwrap();
    editor
        .document_mut()
        .overwrite(offset(CODE + 0x2a), &[0x7f])
        .unwrap();
    assert!(editor.reference_list().is_none());
    editor.dispatch(open).unwrap();
    for _ in 0..bytes.len() {
        if editor.step_reference_list(3).unwrap() != ReferenceListProgress::Scanning {
            break;
        }
    }
    let list = editor.reference_list().unwrap();
    assert_eq!(list.progress(), ReferenceListProgress::Incomplete);
    assert_eq!(list.hits().len(), 1);
    assert_eq!(list.hits()[0].source.offset, offset(DATA + 8));
    assert_eq!(editor.cursor(), target);
    assert_eq!(editor.document().source().as_slice(), &bytes);
}

#[test]
fn ne_fixups_expose_raw_records_separate_sites_and_checked_targets() {
    let bytes = fixtures::with_fixups();
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
    editor.refresh_analysis();
    let image = editor.executable().unwrap();
    assert!(image.notes.is_empty(), "{:?}", image.notes);
    assert_eq!(
        image
            .records
            .iter()
            .filter(|row| row.name == "ImportedName Foreign")
            .count(),
        1
    );
    let cases = [
        (
            "Segment 1 fixups",
            range(0x220, 2),
            Some(range(0x222, 72)),
            "9 relocation record(s)",
            true,
        ),
        (
            "NE.Fixup[1:1]",
            range(0x222, 8),
            Some(range(DATA + 4, 1)),
            "chain, 2 source site(s)",
            true,
        ),
        (
            "NE.Fixup[1:1].Source[1]",
            range(CODE + 8, 2),
            Some(range(DATA + 4, 1)),
            "stored chain link",
            true,
        ),
        (
            "NE.Fixup[1:1].Source[2]",
            range(CODE + 0x10, 2),
            Some(range(DATA + 4, 1)),
            "stored chain link",
            true,
        ),
        (
            "NE.Fixup[1:2]",
            range(0x22a, 8),
            Some(range(DATA + 2, 1)),
            "entry #4, movable 0002:0002",
            true,
        ),
        (
            "NE.Fixup[1:2].Source[1]",
            range(CODE + 0x14, 4),
            Some(range(DATA + 2, 1)),
            "stored addend",
            true,
        ),
        (
            "NE.Fixup[1:3]",
            range(0x232, 8),
            None,
            "external IO.#7, unresolved",
            true,
        ),
        (
            "NE.Fixup[1:3].Source[1]",
            range(CODE + 0x1e, 2),
            None,
            "selector",
            true,
        ),
        (
            "NE.Fixup[1:4].Source[1]",
            range(CODE + 0x18, 4),
            None,
            "external GDI.Foreign, unresolved",
            true,
        ),
        (
            "ImportedName Foreign",
            range(0x100, 8),
            None,
            "external destination unresolved",
            true,
        ),
        (
            "NE.Fixup[1:5].Source[1]",
            range(CODE, 4),
            None,
            "allocation only",
            true,
        ),
        (
            "NE.Fixup[1:6].Source[1]",
            range(CODE + 0x0a, 6),
            Some(range(CODE + 0x0a, 1)),
            "far pointer 16:32",
            true,
        ),
        (
            "NE.Fixup[1:7].Source[1]",
            range(CODE + 0x1c, 1),
            None,
            "low byte",
            true,
        ),
        (
            "NE.Fixup[1:8]",
            range(0x25a, 8),
            None,
            "operating-system-specific fixup",
            false,
        ),
        (
            "NE.Fixup[1:9]",
            range(0x262, 8),
            None,
            "unsupported source type 7F",
            false,
        ),
    ];
    for (name, record, target, detail, interpreted) in cases {
        let image = editor.executable().unwrap();
        let (index, row) = image
            .records
            .iter()
            .enumerate()
            .find(|(_, row)| row.name == name)
            .unwrap_or_else(|| panic!("{name}"));
        assert_eq!((row.record, row.target), (record, target), "{name}");
        assert_eq!(
            row.status == StructureStatus::Interpreted,
            interpreted,
            "{name}"
        );
        assert!(row.detail.contains(detail), "{name}: {}", row.detail);
        let selection = image.structure_ref(index).unwrap();
        editor
            .dispatch(Command::GotoStructureRecord(selection))
            .unwrap();
        assert_eq!(editor.cursor(), record.offset);
        let result = editor.dispatch(Command::GotoStructure(selection));
        if let Some(target) = target {
            result.unwrap();
            assert_eq!(editor.cursor(), target.offset);
        } else {
            assert!(result.is_err());
            assert_eq!(editor.cursor(), record.offset);
        }
    }
    assert!(!editor.document().is_dirty());
    let image = editor.executable().unwrap();
    let index = image
        .records
        .iter()
        .position(|row| row.name == "NE.Fixup[1:1]")
        .unwrap();
    let selection = image.structure_ref(index).unwrap();
    editor.dispatch(Command::Goto(offset(CODE + 8))).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(8)).unwrap();
    assert!(
        editor
            .dispatch(Command::GotoStructureRecord(selection))
            .is_err()
    );
    let mut edited = vec![0; bytes.len()];
    editor
        .document_mut()
        .read_at(offset(0), &mut edited)
        .unwrap();
    let mut expected = bytes;
    expected[CODE + 8] = 8;
    assert_eq!(edited, expected);
}

#[test]
fn ne_malformed_fixup_chains_keep_exact_raw_records_and_other_targets() {
    for (at, value, reason) in [
        (CODE + 0x10, 8, "cycle in NE fixup source chain"),
        (CODE + 8, 9, "overlapping NE fixup source sites"),
        (CODE + 8, 0x1f, "NE record exceeds its table"),
        (0x224, 0xffff, "NE fixup chain has no source site"),
        (0x226, 0x1002, "nonzero reserved byte"),
    ] {
        let mut bytes = fixtures::with_fixups();
        put16(&mut bytes, at, value);
        let image = inspect_bytes(bytes);
        let row = image
            .records
            .iter()
            .find(|row| row.name == "NE.Fixup[1:1]")
            .unwrap();
        assert_eq!(
            (row.record, row.target, row.status),
            (range(0x222, 8), None, StructureStatus::Unsupported)
        );
        assert!(row.detail.contains(reason), "{}", row.detail);
        assert!(
            !image
                .records
                .iter()
                .any(|row| row.name.starts_with("NE.Fixup[1:1].Source"))
        );
        assert!(
            image
                .records
                .iter()
                .any(|row| row.name == "NE.Fixup[1:2]" && row.target.is_some())
        );
        assert_eq!(image.va_to_file(address(1, 4)), Ok(offset(ENTRY)));
    }
    let mut bytes = fixtures::with_fixups();
    put16(&mut bytes, 0x220, 0x1c);
    let image = inspect_bytes(bytes);
    assert!(image.notes.iter().any(|note| note.contains("NE fixups")));
    let count = image
        .records
        .iter()
        .find(|row| row.name == "Segment 1 fixups")
        .unwrap();
    assert_eq!(
        (count.record, count.target, count.status),
        (range(0x220, 2), None, StructureStatus::Unsupported)
    );
    assert!(
        !image
            .records
            .iter()
            .any(|row| row.name.starts_with("NE.Fixup"))
    );
    assert!(
        image
            .records
            .iter()
            .any(|row| row.name == "ModuleRef #1 GDI")
    );
}

#[test]
fn ne_chain_work_budget_applies_before_retaining_any_partial_sources() {
    let mut bytes = fixtures::with_fixups();
    const STORED: usize = 0x2400;
    let table = CODE + STORED;
    bytes.resize(table + 10, 0);
    put16(&mut bytes, HEADER + 0x1c, 1);
    put16(&mut bytes, HEADER + 0x20, 0);
    put16(&mut bytes, SEGMENTS + 2, STORED as u16);
    for index in 0..=MAX_FORMAT_ENTRIES {
        let next = if index == MAX_FORMAT_ENTRIES {
            0xffff
        } else {
            (index as u16 + 1) * 2
        };
        put16(&mut bytes, CODE + index * 2, next);
    }
    for (index, value) in [1, 5, 0, 1, 4].into_iter().enumerate() {
        put16(&mut bytes, table + index * 2, value);
    }
    let image = inspect_bytes(bytes);
    assert!(
        image
            .notes
            .iter()
            .any(|note| note.contains("NE fixup chain steps"))
    );
    let row = image
        .records
        .iter()
        .find(|row| row.name == "NE.Fixup[1:1]")
        .unwrap();
    assert_eq!(
        (row.record, row.target, row.status),
        (range(table + 2, 8), None, StructureStatus::Unsupported)
    );
    assert!(
        !image
            .records
            .iter()
            .any(|row| row.name.contains(".Source["))
    );
    assert!(image.va_to_file(address(1, 0)).is_ok());
}

/// The tolerant reading of an NE that strict parsing refuses (HDR-05). The
/// fixture's DOS stub is valid, so strict parsing keeps the file a DOS
/// program and records why it refused the NE header; with a DOS header that
/// fails too, strict parsing fails with the same message. Both readings must
/// agree.
fn inspected(bytes: Vec<u8>) -> HeaderInspection {
    let read = |bytes: Vec<u8>, program: bool| {
        let mut document = Document::new(MemorySource::new(bytes));
        let problem = match inspect(&mut document, None) {
            Ok(Some(image)) if program => {
                assert_eq!(image.format, BinaryFormat::Mz);
                image.rejected_header.unwrap()
            }
            Err(error) if !program => error.to_string(),
            other => panic!("{:?}", other.map(|image| image.map(|image| image.format))),
        };
        let mut image = inspect_header(&mut document, &problem).unwrap().unwrap();
        assert_eq!(image.format, BinaryFormat::Ne);
        assert!(image.fields.is_empty() && image.regions.is_empty() && image.entry.is_none());
        assert!(image.ne.is_none() && image.dos_stub.is_some());
        let inspection = *image.inspection.take().unwrap();
        assert_eq!(inspection.problem, problem);
        inspection
    };
    let mut broken = bytes.clone();
    put16(&mut broken, 4, 0);
    let program = read(bytes, true);
    let failed = read(broken, false);
    assert_eq!(program.fields().len(), failed.fields().len());
    for (left, right) in program.fields().iter().zip(failed.fields()) {
        if left.name != "DOS.e_cp" {
            assert_eq!(
                (&left.name, &left.bytes, &left.state),
                (&right.name, &right.bytes, &right.state)
            );
        }
    }
    assert_eq!(
        (program.entry, program.entry_problem),
        (failed.entry, failed.entry_problem)
    );
    program
}

fn state<'a>(inspection: &'a HeaderInspection, name: &str) -> &'a FieldState {
    &inspection.field(name).unwrap().state
}

#[test]
fn an_ne_segment_past_the_end_keeps_the_header_table_and_entry() {
    let mut bytes = ne();
    // The data segment's 10h bytes at 300h now run 10h past the file.
    put16(&mut bytes, SEGMENTS + 8 + 2, 0x110);
    let inspection = inspected(bytes);
    assert!(
        inspection.problem.contains("truncated or out-of-range"),
        "{}",
        inspection.problem
    );
    assert_eq!(
        *state(&inspection, "Segment[1].Length"),
        FieldState::Invalid("the segment ends past the end of the file")
    );
    assert_eq!(inspection.valid("DOS.e_lfanew"), Some(HEADER as u64));
    assert_eq!(inspection.valid("NE.SegmentCount"), Some(4));
    assert_eq!(inspection.valid("NE.TargetOS"), Some(2));
    assert_eq!(inspection.valid("NE.SectorShift"), Some(4));
    assert_eq!(inspection.valid("Segment[0].Sector"), Some(0x20));
    assert_eq!(inspection.valid("Segment[3].Flags"), Some(9));
    assert_eq!(
        inspection.field("Segment[0].Sector").unwrap().range.offset,
        offset(SEGMENTS)
    );
    assert_eq!(inspection.entry, Some(offset(ENTRY)));
    assert_eq!(inspection.entry_problem, None);
}

#[test]
fn ne_values_that_fail_their_checks_are_invalid() {
    let invalid = |change: &dyn Fn(&mut Vec<u8>), name: &str, reason: &'static str| {
        let mut bytes = ne();
        change(&mut bytes);
        let inspection = inspected(bytes);
        assert_eq!(
            *state(&inspection, name),
            FieldState::Invalid(reason),
            "{name}"
        );
        inspection
    };
    let shift = invalid(
        &|bytes| put16(bytes, HEADER + 0x32, 49),
        "NE.SectorShift",
        "overflows a file offset",
    );
    assert_eq!(
        shift.entry_problem,
        Some("The segment that holds the entry is not stored or not valid")
    );
    let table = invalid(
        &|bytes| put16(bytes, HEADER + 0x22, 0x20),
        "NE.SegmentTableOffset",
        "starts inside the header",
    );
    assert!(table.field("Segment[0].Sector").is_none());
    let count = invalid(
        &|bytes| put16(bytes, HEADER + 0x1c, 0x70),
        "NE.SegmentCount",
        "the segment table ends past the end of the file",
    );
    // Descriptor 112 starts at 43Ch, past the end of the file.
    assert_eq!(
        *state(&count, "Segment[111].Sector"),
        FieldState::Unavailable
    );
    // The declared table now covers the code segment's data.
    assert_eq!(
        *state(&count, "Segment[0].Sector"),
        FieldState::Invalid("the segment starts inside the header or segment table")
    );
    assert_eq!(count.entry, None);
    let inside = invalid(
        &|bytes| put16(bytes, SEGMENTS, 0x0c),
        "Segment[0].Sector",
        "the segment starts inside the header or segment table",
    );
    assert_eq!(
        inside.entry_problem,
        Some("The segment that holds the entry is not stored or not valid")
    );
    let overlap = invalid(
        &|bytes| put16(bytes, SEGMENTS + 8, 0x21),
        "Segment[1].Sector",
        "the segment overlaps the one before it in the file",
    );
    assert_eq!(overlap.entry, Some(offset(ENTRY)));
    // The code segment now runs to the end of the file and holds both
    // later segments, the last one past the end of its neighbor.
    let nested = invalid(
        &|bytes| put16(bytes, SEGMENTS + 2, 0x200),
        "Segment[3].Sector",
        "the segment overlaps the one before it in the file",
    );
    assert_eq!(
        *state(&nested, "Segment[1].Sector"),
        FieldState::Invalid("the segment overlaps the one before it in the file")
    );
    assert_eq!(nested.entry, Some(offset(ENTRY)));
    // An iterated stream past the end is unsupported data, not a failure.
    let iterated = invalid(
        &|bytes| {
            put16(bytes, SEGMENTS + 24 + 2, 0x200);
            put16(bytes, SEGMENTS + 8 + 2, 0x110);
        },
        "Segment[1].Length",
        "the segment ends past the end of the file",
    );
    assert_eq!(iterated.valid("Segment[3].Length"), Some(0x200));
}

#[test]
fn an_ne_entry_without_stored_code_names_its_problem() {
    // The overlap keeps strict parsing refusing the image.
    for (cs, ip, problem) in [
        (1, 0x20, "The entry is past the stored bytes of its segment"),
        (9, 0, "CS names no segment that the table stores"),
        (3, 0, "The segment that holds the entry has no file data"),
        (
            4,
            0,
            "An entry in an iterated segment needs the checked image",
        ),
        (0, 0, "The image declares no entry point"),
    ] {
        let mut bytes = ne();
        put16(&mut bytes, SEGMENTS + 8, 0x21);
        put16(&mut bytes, HEADER + 0x16, cs);
        put16(&mut bytes, HEADER + 0x14, ip);
        let inspection = inspected(bytes);
        assert_eq!(inspection.entry_problem, Some(problem), "{cs}:{ip}");
        assert_eq!(inspection.entry, None);
    }
}

#[test]
fn a_truncated_ne_header_marks_missing_bytes() {
    let mut bytes = ne();
    bytes.truncate(HEADER + 0x1d);
    let inspection = inspected(bytes);
    let count = inspection.field("NE.SegmentCount").unwrap();
    assert_eq!(
        (count.state.clone(), count.hex()),
        (FieldState::Incomplete, "??04".to_owned())
    );
    assert_eq!(
        *state(&inspection, "NE.SegmentTableOffset"),
        FieldState::Unavailable
    );
    assert_eq!(
        *state(&inspection, "NE.ExpectedVersion"),
        FieldState::Unavailable
    );
    assert_eq!(inspection.valid("NE.InitialCS"), Some(1));
    assert!(inspection.field("Segment[0].Sector").is_none());
    assert_eq!(
        inspection.entry_problem,
        Some("CS names no segment that the table stores")
    );
}
