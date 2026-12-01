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
fn ne_loader_records_follow_exact_entries_names_and_imports() {
    let bytes = fixtures::with_loader();
    let image = inspect_bytes(bytes.clone());
    assert!(image.notes.is_empty(), "{:?}", image.notes);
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
