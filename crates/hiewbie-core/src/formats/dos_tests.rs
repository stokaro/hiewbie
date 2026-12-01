use super::*;
use crate::{Command, Editor, MemorySource, ViewMode, instructions::DecodeMode, parse_dos_address};

#[path = "../../../../tests/fixtures/dos_images.rs"]
mod fixtures;
use fixtures::{BRANCH, ENTRY, LOAD, OVERLAY, WORD, mz, put16, put32};

fn offset(n: usize) -> FileOffset {
    FileOffset::new(n as u64)
}

fn inspect_bytes(bytes: Vec<u8>) -> Result<Executable, FormatError> {
    Ok(inspect(&mut Document::new(MemorySource::new(bytes)), None)?.unwrap())
}

#[test]
fn header_and_relocations_retain_separate_exact_spans() {
    let bytes = mz();
    let image = inspect_bytes(bytes.clone()).unwrap();
    assert_eq!((image.format, image.bitness), (BinaryFormat::Mz, 16));
    let dos = image.dos.unwrap();
    assert_eq!(dos.entry.to_string(), "0003:0004");
    assert_eq!(dos.stack.to_string(), "0040:1234");
    assert_eq!(
        dos.load,
        FileRange {
            offset: offset(LOAD),
            len: 0x100
        }
    );
    assert_eq!(
        dos.overlay,
        Some(FileRange {
            offset: offset(OVERLAY),
            len: 16
        })
    );
    assert_eq!(image.va_to_file(dos.entry.linear()), Ok(offset(ENTRY)));
    assert_eq!(
        image.file_to_va(offset(OVERLAY)),
        Err(AddressError::Unmapped)
    );
    assert_eq!(
        image.file_to_va(offset(LOAD - 1)),
        Err(AddressError::Unmapped)
    );
    assert!(image.image_base.is_none());
    for field in &image.fields {
        let index = field.range.offset.get() as usize;
        assert_eq!(
            field.value,
            u64::from(u16::from_le_bytes(
                bytes[index..index + 2].try_into().unwrap()
            ))
        );
        assert_eq!(field.range.len, 2);
    }
    assert_eq!(image.records.len(), 2);
    assert_eq!(
        image.records[0].record,
        FileRange {
            offset: offset(0x1c),
            len: 4
        }
    );
    assert_eq!(
        image.records[0].target,
        Some(FileRange {
            offset: offset(WORD),
            len: 2
        })
    );
    assert_eq!(image.records[1].record.offset, offset(0x20));
    assert_eq!(image.records[1].status, StructureStatus::Unsupported);
    assert!(image.records[1].target.is_none());
}

#[test]
fn full_final_page_and_short_zm_header_are_recognized() {
    let mut bytes = mz();
    bytes.resize(514, 0);
    bytes[..2].copy_from_slice(b"ZM");
    put16(&mut bytes, 2, 0);
    put16(&mut bytes, 8, 3);
    put32(&mut bytes, 0x3c, 0x1f0);
    bytes[0x1f0..0x1f4].copy_from_slice(b"PE\0\0");
    let image = inspect_bytes(bytes).unwrap();
    let dos = image.dos.unwrap();
    assert_eq!(
        dos.load,
        FileRange {
            offset: offset(48),
            len: 464
        }
    );
    assert_eq!(
        dos.overlay,
        Some(FileRange {
            offset: offset(512),
            len: 2
        })
    );
    assert!(
        !image
            .fields
            .iter()
            .any(|field| field.name == "DOS.e_lfanew")
    );
}

#[test]
fn invalid_newer_chains_and_unsupported_signatures_preserve_the_dos_mapping() {
    for (pointer, magic, message, has_target) in [
        (0xfffffffe, *b"    ", "Invalid newer-header pointer", false),
        (0x20, *b"    ", "Invalid newer-header pointer", false),
        (OVERLAY as u32, *b"NE\0\0", "NE signature", true),
        (OVERLAY as u32, *b"LX\0\0", "LX signature", true),
        (OVERLAY as u32, *b"LE\0\0", "LE signature", true),
        (OVERLAY as u32, *b"PE\0\0", "PE header rejected", true),
    ] {
        let mut bytes = mz();
        put32(&mut bytes, 0x3c, pointer);
        bytes[OVERLAY..OVERLAY + 4].copy_from_slice(&magic);
        let image = inspect_bytes(bytes).unwrap();
        assert_eq!(image.format, BinaryFormat::Mz);
        assert_eq!(image.va_to_file(image.entry.unwrap()), Ok(offset(ENTRY)));
        assert!(
            image.notes.iter().any(|note| note.contains(message)),
            "{message}"
        );
        assert_eq!(
            image.dos.unwrap().newer_header,
            has_target.then_some(offset(OVERLAY))
        );
    }
}

#[test]
fn malformed_dos_headers_and_table_spans_are_rejected_before_mapping() {
    for (at, field, message) in [
        (2, 512, "last-page"),
        (4, 0, "page count"),
        (4, 2, "out-of-range structure"),
        (8, 1, "paragraph header"),
        (8, 0x100, "paragraph header"),
        (6, u16::MAX, "relocation table"),
        (24, 24, "relocation table"),
        (24, 62, "relocation table"),
    ] {
        let mut bytes = mz();
        put16(&mut bytes, at, field);
        assert!(
            inspect_bytes(bytes)
                .unwrap_err()
                .to_string()
                .contains(message),
            "{message}"
        );
    }
    let original = mz();
    for end in 2..OVERLAY {
        assert!(
            inspect_bytes(original[..end].to_vec()).is_err(),
            "truncated at {end:X}"
        );
    }
}

#[test]
fn capped_relocations_report_the_full_declared_count() {
    let count = MAX_FORMAT_RECORDS + 1;
    let header = (28 + 4 * count).next_multiple_of(16);
    let declared = header + 2;
    let mut bytes = vec![0; declared];
    bytes[..2].copy_from_slice(b"MZ");
    put16(&mut bytes, 2, (declared % 512) as u16);
    put16(&mut bytes, 4, declared.div_ceil(512) as u16);
    put16(&mut bytes, 6, count as u16);
    put16(&mut bytes, 8, (header / 16) as u16);
    put16(&mut bytes, 24, 28);
    let image = inspect_bytes(bytes).unwrap();
    assert_eq!(image.records.len(), MAX_FORMAT_RECORDS);
    assert!(image.notes.iter().any(|note| note.contains("4096 of 4097")));
    assert_eq!(image.dos.unwrap().load.offset, offset(header));
}

#[test]
fn edit_and_navigation_preserve_header_overlay_and_load_address_domains() {
    let original = mz();
    let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), false);
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.cursor(), offset(ENTRY));
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_16));
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.goto_expression("0003:0004").unwrap();
    let rows = editor.code_rows(2).unwrap();
    assert_eq!(rows[0].instruction.address.get(), 0x34);
    assert!(rows[0].instruction.text.contains("0x000a"));
    assert_eq!(
        rows[0].instruction.direct_branch.unwrap().address.get(),
        0x3a
    );
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), offset(BRANCH));
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), offset(ENTRY));
    for invalid in ["0000:0100", "FFFF:FFFF", "10000:0000", "0:10000", "1:2:3"] {
        assert!(editor.goto_expression(invalid).is_err(), "{invalid}");
        assert_eq!(editor.cursor(), offset(ENTRY));
    }
    assert_eq!(
        parse_dos_address("FFFF:FFFF").unwrap().linear().get(),
        0x10ffef
    );
    assert!(editor.dispatch(Command::FindReferences).is_err());
    assert!(editor.assemble_at_cursor("nop").is_err());
    let record = editor.executable().unwrap().structure_ref(0).unwrap();
    editor.dispatch(Command::GotoStructure(record)).unwrap();
    assert_eq!(editor.cursor(), offset(WORD));
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(0xef)).unwrap();
    let mut logical = original.clone();
    editor
        .document_mut()
        .read_at(offset(0), &mut logical)
        .unwrap();
    let mut expected = original;
    expected[WORD] = 0xef;
    assert_eq!(logical, expected);
    assert!(editor.dispatch(Command::GotoStructure(record)).is_err());
    editor.complete_save(MemorySource::new(logical));
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.cursor(), offset(ENTRY));
    editor.dispatch(Command::SetRaw(true)).unwrap();
    assert!(editor.goto_expression("0003:0004").is_err());
    editor.goto_expression("74").unwrap();
    assert_eq!(editor.cursor(), offset(ENTRY));
}

#[test]
fn near_branch_wraps_within_initial_cs_and_unbacked_entry_does_not_move() {
    let cs = 0x1234_u16;
    let base = usize::from(cs) * 16;
    let start = LOAD + base + 0xfffe;
    let mut bytes = mz();
    bytes.resize(start + 2, 0);
    let len = bytes.len();
    put16(&mut bytes, 2, (len % 512) as u16);
    put16(&mut bytes, 4, len.div_ceil(512) as u16);
    put16(&mut bytes, 20, 0xfffe);
    put16(&mut bytes, 22, cs);
    bytes[start..start + 2].copy_from_slice(&[0xeb, 4]);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), true);
    editor.dispatch(Command::GotoEntry).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let row = &editor.code_rows(1).unwrap()[0];
    assert_eq!(row.offset, offset(start));
    assert_eq!(
        row.instruction.direct_branch.unwrap().address.get(),
        base as u64 + 4
    );
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), offset(LOAD + base + 4));

    let mut bytes = mz();
    put16(&mut bytes, 22, u16::MAX);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), true);
    assert!(editor.dispatch(Command::GotoEntry).is_err());
    assert_eq!(editor.cursor(), offset(0));
    assert_eq!(
        editor.executable().unwrap().dos.unwrap().entry.segment,
        u16::MAX
    );
}

#[test]
fn navigation_return_uses_the_origin_of_a_dos_segment_jump() {
    let mut editor = Editor::new(Document::new(MemorySource::new(mz())), false);
    editor.dispatch(Command::Goto(offset(WORD))).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let origin = crate::BookmarkViewport {
        top: offset(ENTRY),
        column: 0,
    };
    editor.set_navigation_viewport(origin);
    editor.goto_expression("3:4").unwrap();
    assert_eq!(editor.cursor(), offset(ENTRY));
    assert!(editor.goto_expression("FFFF:FFFF").is_err());
    assert_eq!(
        editor.dispatch(Command::ReturnNavigation).unwrap(),
        crate::Effect::RestoreNavigation(origin)
    );
    assert_eq!(editor.cursor(), offset(WORD));
    assert_eq!(
        editor.dispatch(Command::ReturnNavigation).unwrap(),
        crate::Effect::RestoreNavigation(origin)
    );
    assert_eq!(editor.mode(), ViewMode::Code);
    assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_16));
    assert_eq!(editor.document().generation(), 0);
    assert!(!editor.document().is_dirty());
}
