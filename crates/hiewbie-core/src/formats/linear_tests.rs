use super::*;
use crate::{Command, Editor, MemorySource, ViewMode};

#[path = "../../../../tests/fixtures/linear_images.rs"]
mod fixture;

fn inspect_fixture(bytes: Vec<u8>) -> Executable {
    inspect(&mut Document::new(MemorySource::new(bytes)), None)
        .unwrap()
        .unwrap()
}

fn offset(value: usize) -> FileOffset {
    FileOffset::new(value as u64)
}

fn va(value: u64) -> VirtualAddress {
    VirtualAddress::new(value)
}

#[test]
fn mz_chains_to_le_and_lx_and_loads_only_the_checked_pages() {
    for (lx, format, stride) in [(false, BinaryFormat::Le, 4), (true, BinaryFormat::Lx, 8)] {
        let bytes = fixture::sample(lx);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        assert_eq!(image.format, format);
        assert!(image.dos.is_none());
        assert_eq!(image.entry, Some(va(0x10010)));
        assert_eq!(image.va_to_file(va(0x10010)), Ok(offset(fixture::ENTRY)));
        assert_eq!(image.va_to_file(va(0x12000)), Ok(offset(fixture::DATA)));
        assert_eq!(image.file_to_va(offset(fixture::DATA)), Ok(va(0x12000)));
        assert_eq!(image.va_to_file(va(0x10060)), Err(AddressError::ZeroFill));
        assert_eq!(image.va_to_file(va(0x11000)), Err(AddressError::ZeroFill));
        assert_eq!(image.va_to_file(va(0x30000)), Err(AddressError::Unmapped));
        assert_eq!(image.va_to_file(va(0x31000)), Err(AddressError::Unmapped));
        let page = image
            .records
            .iter()
            .find(|row| row.name == format!("{format}.Page[1]"))
            .unwrap();
        assert_eq!(page.record.offset, offset(fixture::PAGES));
        assert_eq!(page.record.len, stride);
        assert_eq!(
            page.target,
            Some(FileRange {
                offset: offset(fixture::SECOND_PAGE),
                len: 0x60
            })
        );
        assert!(
            image
                .fields
                .iter()
                .any(|field| field.name == "DOS.e_lfanew" && field.range.offset == offset(0x3c))
        );

        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(editor.cursor(), offset(fixture::ENTRY));
        let rows = editor.code_rows(1).unwrap();
        assert!(rows[0].instruction.text.starts_with("ret"));
        assert_eq!(rows[0].instruction.address, va(0x10010));
    }
}

#[test]
fn linear_chains_reject_invalid_geometry_with_dos_fallback() {
    for lx in [false, true] {
        for (field, value, reason) in [
            (0x28, 0, "page size"),
            (0x2c, u32::MAX, "page extent"),
            (0x44, u32::MAX, "object table"),
            (0x48, 0x14, "page table"),
            (0x80, 0, "page"),
        ] {
            let mut bytes = fixture::sample(lx);
            fixture::dword(&mut bytes, fixture::HEADER + field, value);
            let image = inspect_fixture(bytes);
            assert_eq!(image.format, BinaryFormat::Mz);
            assert_eq!(
                image.dos.unwrap().newer_header,
                Some(offset(fixture::HEADER))
            );
            assert!(
                image.notes.iter().any(|note| note.contains(reason)),
                "{:?}",
                image.notes
            );
        }
        let mut truncated = fixture::sample(lx);
        truncated.truncate(fixture::HEADER + 0x12);
        assert_eq!(inspect_fixture(truncated).format, BinaryFormat::Mz);
    }
}

#[test]
fn lx_keeps_encoded_page_bytes_out_of_the_linear_address_map() {
    for kind in [1, 5] {
        let mut bytes = fixture::sample(true);
        fixture::word(&mut bytes, fixture::PAGES + 6, kind);
        let image = inspect_fixture(bytes);
        assert_eq!(image.format, BinaryFormat::Lx);
        assert!(image.entry.is_none());
        assert_eq!(image.va_to_file(va(0x10010)), Err(AddressError::Unmapped));
        let page = &image.records[0];
        assert_eq!(page.status, StructureStatus::Unsupported);
        assert_eq!(page.target.unwrap().offset, offset(fixture::SECOND_PAGE));
    }
}

#[test]
fn optional_tables_retain_exact_records_and_only_checked_local_targets() {
    for lx in [false, true] {
        let image = inspect_fixture(fixture::with_tables(lx));
        let format = image.format;
        let row = |label| {
            image
                .records
                .iter()
                .find(|r| r.name == format!("{format}.{label}"))
                .unwrap()
        };
        let entry = row("Entry[1]");
        assert_eq!(
            entry.record,
            FileRange {
                offset: offset(fixture::ENTRY_TABLE + 4),
                len: 5
            }
        );
        assert_eq!(entry.target.unwrap().offset, offset(fixture::ENTRY));
        let external = row("Entry[3]");
        assert_eq!(external.record.offset, offset(fixture::ENTRY_TABLE + 15));
        assert!(external.target.is_none() && external.detail.contains("module 1"));
        assert_eq!(
            row("ResidentName Mod").record.offset,
            offset(fixture::RESIDENT)
        );
        assert_eq!(row("ResidentName Run").target, entry.target);
        assert_eq!(row("NonresidentName Extra").target, entry.target);
        let resource = row("Resource[0] type 9 ID 1");
        assert_eq!(resource.record.offset, offset(fixture::RESOURCE));
        assert_eq!(
            resource.target,
            Some(FileRange {
                offset: offset(fixture::SECOND_PAGE + 0x50),
                len: 0x10
            })
        );
        assert_eq!(
            row("ImportModule[1] DOS1").record.offset,
            offset(fixture::MODULES)
        );
        assert_eq!(
            row("ImportProcedure[1] Fun").record.offset,
            offset(fixture::MODULES + 6)
        );
    }
}

#[test]
fn malformed_optional_linear_tables_leave_the_page_map_and_entry_intact() {
    let mut bytes = fixture::with_tables(true);
    fixture::dword(
        &mut bytes,
        fixture::HEADER + 0x50,
        (fixture::PAGES - fixture::HEADER) as u32,
    );
    bytes[fixture::RESIDENT] = 255;
    bytes[fixture::MODULES] = 255;
    let image = inspect_fixture(bytes);
    assert_eq!(image.format, BinaryFormat::Lx);
    assert_eq!(image.entry, Some(va(0x10010)));
    assert_eq!(image.va_to_file(va(0x10010)), Ok(offset(fixture::ENTRY)));
    for expected in ["resource table:", "resident names:", "import names:"] {
        assert!(image.notes.iter().any(|note| note.contains(expected)));
    }
    assert!(image.records.iter().any(|row| row.name == "LX.Entry[1]"));
}
