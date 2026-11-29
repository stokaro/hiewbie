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
