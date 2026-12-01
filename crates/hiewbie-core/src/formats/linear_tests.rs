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
        assert_eq!(page.target.unwrap().offset, offset(fixture::SECOND_PAGE));
        let reference = image.compressed_section_ref(1).unwrap();
        let mut job = compressed::DecodeSection::start(&image, reference).unwrap();
        let mut input = fixture::sample(true);
        fixture::word(&mut input, fixture::PAGES + 6, kind);
        let mut document = Document::new(MemorySource::new(input));
        assert!(job.step(&mut document).unwrap().is_none());
        assert!(job.step(&mut document).is_err());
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

fn linear_row<'a>(image: &'a Executable, name: &str) -> &'a StructureRecord {
    let name = format!("{}.{name}", image.format);
    image
        .records
        .iter()
        .find(|row| row.name == name)
        .unwrap_or_else(|| panic!("missing {name}: {:?}", image.notes))
}

#[test]
fn linear_fixups_separate_exact_encoding_store_slots_and_local_targets() {
    for lx in [false, true] {
        let image = inspect_fixture(fixture::with_fixups(lx));
        let row = |name| linear_row(&image, name);
        assert_eq!(
            row("FixupPage[1]").record.offset,
            offset(fixture::FIXUP_PAGES)
        );
        assert_eq!(
            row("FixupPage[1]").target.unwrap().offset,
            offset(fixture::FIXUP_RECORDS)
        );
        let local = row("FixupPage[1].Record[0]");
        assert_eq!(
            local.record,
            FileRange {
                offset: offset(fixture::FIXUP_RECORDS),
                len: 7
            }
        );
        assert_eq!(local.target.unwrap().offset, offset(fixture::ENTRY));
        let source = row("FixupPage[1].Record[0].Source[0]");
        assert_eq!(source.record.offset, offset(fixture::FIXUP_RECORDS + 2));
        assert_eq!(
            source.target,
            Some(FileRange {
                offset: offset(fixture::SECOND_PAGE + 4),
                len: 4
            })
        );
        let ordinal = row("FixupPage[1].Record[1]");
        assert_eq!(ordinal.record.len, 9);
        assert!(ordinal.target.is_none() && ordinal.detail.contains("module 1 ordinal 66"));
        let listed = row("FixupPage[1].Record[1].Source[1]");
        assert_eq!(listed.record.offset, offset(fixture::FIXUP_RECORDS + 14));
        assert_eq!(
            listed.target.unwrap().offset,
            offset(fixture::SECOND_PAGE + 12)
        );
        let external = row("FixupPage[1].Record[2]");
        assert_eq!(external.record.len, 10);
        assert!(
            external.target.is_none()
                && external
                    .detail
                    .contains("procedure-name offset 1; addend 4")
        );
        assert_eq!(
            row("FixupPage[1].Record[3]").target.unwrap().offset,
            offset(fixture::ENTRY + 2)
        );
        let link = row("FixupPage[1].Record[4].Link[1]");
        assert_eq!(link.record.offset, offset(fixture::SECOND_PAGE + 0x28));
        assert_eq!(link.target.unwrap().offset, offset(fixture::ENTRY + 4));
        assert_eq!(row("FixupPage[1].Record[5]").record.len, 5);
        assert!(row("FixupPage[1].Record[5]").target.is_none());
        assert!(row("FixupPage[2]").target.is_none());
        assert_eq!(
            row("FixupPage[3].Record[0].Source[0]")
                .target
                .unwrap()
                .offset,
            offset(fixture::DATA + 0x34)
        );
        assert_eq!(
            row("FixupPageEnd").record.offset,
            offset(fixture::FIXUP_PAGES + 16)
        );
    }
}

#[test]
fn malformed_fixups_preserve_other_pages_and_dos_chained_mapping() {
    let mut bytes = fixture::with_fixups(true);
    bytes[fixture::FIXUP_RECORDS] = 0x0f;
    let image = inspect_fixture(bytes);
    let rejected = linear_row(&image, "FixupPage[1].Record[0]");
    assert_eq!(rejected.status, StructureStatus::Unsupported);
    assert_eq!(rejected.record.len, 45);
    assert!(rejected.detail.contains("unknown linear fixup source"));
    assert!(
        linear_row(&image, "FixupPage[3].Record[0]")
            .target
            .is_some()
    );

    let mut bytes = fixture::with_fixups(false);
    fixture::dword(&mut bytes, fixture::FIXUP_PAGES + 8, u32::MAX);
    let image = inspect_fixture(bytes);
    assert_eq!(image.entry, Some(va(0x10010)));
    assert!(
        image
            .notes
            .iter()
            .any(|note| note.contains("invalid linear executable fixup page offset"))
    );
    assert!(
        !image
            .records
            .iter()
            .any(|row| row.name.contains("FixupPage"))
    );
}

#[test]
fn editing_chain_words_invalidates_old_navigation_and_undo_restores_it() {
    let mut editor = Editor::new(
        Document::new(MemorySource::new(fixture::with_fixups(true))),
        false,
    );
    editor.refresh_analysis();
    let start = editor.executable().unwrap().generation;
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .dispatch(Command::Goto(offset(fixture::SECOND_PAGE + 0x22)))
        .unwrap();
    editor.dispatch(Command::WriteByte(0)).unwrap();
    editor.refresh_analysis();
    let image = editor.executable().unwrap();
    assert_ne!(image.generation, start);
    assert_eq!(image.entry, Some(va(0x10010)));
    let rejected = linear_row(image, "FixupPage[1].Record[4]");
    assert_eq!(rejected.status, StructureStatus::Unsupported);
    assert!(rejected.detail.contains("cycle in linear fixup chain"));
    assert!(
        !image
            .records
            .iter()
            .any(|row| row.name.ends_with(".Link[0]"))
    );
    editor.dispatch(Command::Undo).unwrap();
    editor.refresh_analysis();
    assert!(
        linear_row(
            editor.executable().unwrap(),
            "FixupPage[1].Record[4].Link[1]"
        )
        .target
        .is_some()
    );
}

#[test]
fn signed_fixup_source_offsets_follow_contiguous_cross_page_slots() {
    let mut bytes = fixture::sample(true);
    // Map the first two logical pages to the two consecutive stored pages.
    fixture::dword(&mut bytes, fixture::PAGES, 0);
    fixture::word(&mut bytes, fixture::PAGES + 4, 0x1000);
    fixture::dword(&mut bytes, fixture::PAGES + 8, 0x100);
    fixture::word(&mut bytes, fixture::PAGES + 12, 0x60);
    fixture::word(&mut bytes, fixture::PAGES + 14, 0);
    fixture::word(&mut bytes, fixture::PAGES + 20, 0);
    fixture::word(&mut bytes, fixture::PAGES + 22, 3);
    let records = [
        0x07, 0, 0xfe, 0x0f, 1, 0x10, 0, 0x07, 0, 0xfe, 0xff, 1, 0x10, 0,
    ];
    for (field, value) in [
        (0x30, 20 + records.len()),
        (0x68, fixture::FIXUP_PAGES - fixture::HEADER),
        (0x6c, fixture::FIXUP_RECORDS - fixture::HEADER),
    ] {
        fixture::dword(&mut bytes, fixture::HEADER + field, value as u32);
    }
    for (index, relative) in [0, 7, 14, 14, 14].into_iter().enumerate() {
        fixture::dword(&mut bytes, fixture::FIXUP_PAGES + index * 4, relative);
    }
    bytes[fixture::FIXUP_RECORDS..fixture::FIXUP_RECORDS + records.len()].copy_from_slice(&records);
    let image = inspect_fixture(bytes.clone());
    for page in [1, 2] {
        let source = linear_row(&image, &format!("FixupPage[{page}].Record[0].Source[0]"));
        assert_eq!(
            source.target,
            Some(FileRange {
                offset: offset(fixture::SECOND_PAGE - 2),
                len: 4
            })
        );
    }
    fixture::word(&mut bytes, fixture::PAGES + 14, 3);
    let image = inspect_fixture(bytes);
    for page in [1, 2] {
        assert!(
            linear_row(&image, &format!("FixupPage[{page}].Record[0].Source[0]"))
                .target
                .is_none()
        );
    }
}

#[test]
fn fixup_records_obey_the_shared_budget_without_discarding_the_image() {
    let mut bytes = fixture::sample(false);
    let slot = [0x07, 0, 4, 0, 1, 0x10, 0];
    let records = slot.repeat(MAX_FORMAT_RECORDS);
    let data = fixture::FIXUP_RECORDS + records.len();
    bytes.resize(data + 0x1060, 0x90);
    for (field, value) in [
        (0x30, 20 + records.len()),
        (0x68, fixture::FIXUP_PAGES - fixture::HEADER),
        (0x6c, fixture::FIXUP_RECORDS - fixture::HEADER),
        (0x80, data),
    ] {
        fixture::dword(&mut bytes, fixture::HEADER + field, value as u32);
    }
    for index in 1..=4 {
        fixture::dword(
            &mut bytes,
            fixture::FIXUP_PAGES + index * 4,
            records.len() as u32,
        );
    }
    bytes[fixture::FIXUP_RECORDS..data].copy_from_slice(&records);
    let image = inspect_fixture(bytes);
    assert_eq!(image.entry, Some(va(0x10010)));
    assert_eq!(image.records.len(), MAX_FORMAT_RECORDS);
    assert!(
        image
            .notes
            .iter()
            .any(|note| note.contains("structure records exceeds limit"))
    );
}

#[test]
fn lx_expands_packed_pages_without_giving_logical_targets_file_offsets() {
    for exepack2 in [false, true] {
        let original = fixture::lx_packed(exepack2);
        let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), false);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        assert_eq!(image.format, BinaryFormat::Lx);
        assert!(image.entry.is_none());
        assert_eq!(image.va_to_file(va(0x10010)), Err(AddressError::Unmapped));
        for (name, logical_offset) in [
            ("LX.Start", 0x10),
            ("LX.Entry[1]", 0x10),
            ("LX.ResidentName Run", 0x10),
            ("LX.Resource[0] type 9 ID 1", 0x50),
            ("LX.FixupPage[1].Record[0]", 0x10),
            ("LX.FixupPage[1].Record[0].Source[0]", 4),
        ] {
            let index = image
                .records
                .iter()
                .position(|row| row.name == name)
                .unwrap();
            assert!(image.records[index].target.is_none());
            let location = image.logical_target(index).unwrap();
            assert_eq!(location.section, 1);
            assert_eq!(location.offset.get(), logical_offset);
            assert_eq!(
                image.compressed_at_record(index, false).unwrap().1,
                location.offset
            );
        }
        let page = &image.compressed_sections()[0];
        assert_eq!(page.section_header.offset, offset(fixture::OBJECTS));
        assert_eq!(page.compression_header.offset, offset(fixture::PAGES));
        assert_eq!(
            page.payload,
            FileRange {
                offset: offset(fixture::SECOND_PAGE),
                len: 10
            }
        );
        let reference = image.compressed_section_ref(1).unwrap();
        let mut job = editor.start_compressed_section(reference).unwrap();
        assert!(editor.step_compressed_section(&mut job).unwrap().is_none());
        let view = editor.step_compressed_section(&mut job).unwrap().unwrap();
        assert_eq!(view.len(), 4096);
        use compressed::LogicalOffset;
        assert_eq!(
            view.read(LogicalOffset::new(0), 40).unwrap(),
            [0xc3, 0x90, 0x90, 0x90]
                .repeat(9)
                .into_iter()
                .chain([0; 4])
                .collect::<Vec<_>>()
        );
        assert_eq!(view.read(LogicalOffset::new(4095), 1), Some(&[0][..]));
        assert!(view.read(LogicalOffset::new(4096), 1).is_none());
        assert!(!editor.document().is_dirty());
        let mut raw = vec![0; original.len()];
        editor.document_mut().read_at(offset(0), &mut raw).unwrap();
        assert_eq!(raw, original);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor.dispatch(Command::BeginEdit).unwrap();
        editor
            .dispatch(Command::Goto(offset(fixture::SECOND_PAGE)))
            .unwrap();
        editor.dispatch(Command::WriteByte(0xff)).unwrap();
        editor.refresh_analysis();
        assert!(!view.is_current(editor.document().generation(), editor.executable().unwrap()));
        assert!(editor.start_compressed_section(reference).is_err());
    }
}

#[test]
fn lx_page_decoder_checks_all_token_shapes_and_resource_limits() {
    use super::linear::packed::{exepack2, iterated};
    // One literal, a short copy with one literal, a mid copy, a long copy with
    // one literal, a run, and the terminator. All references overlap output.
    let stream = [
        4, b'A', 0x85, 0, b'B', 0x16, 0, 0x07, 0x11, 0, b'C', 0, 2, b'D', 0, 0,
    ];
    assert_eq!(exepack2(&stream, 18).unwrap(), b"ABBBBBBBBCCCCCDD\0\0");
    assert!(exepack2(&stream, 15).is_err());
    for stream in [
        &[0x12, 0][..],
        &[0x02, 0],
        &[0, 0, 1],
        &[0x05, 0],
        &[1],
        &[0],
        &[0, 1],
    ] {
        assert!(exepack2(stream, 4096).is_err());
    }
    let stream = [3, 0, 2, 0, 7, 9, 0, 0];
    assert_eq!(iterated(&stream, 8).unwrap(), [7, 9, 7, 9, 7, 9, 0, 0]);
    for stream in [
        &[0xff, 0xff, 1, 0, 1][..],
        &[1, 0, 0, 0],
        &[1, 0, 1, 0],
        &[0, 0, 1],
        &[1],
    ] {
        assert!(iterated(stream, 4096).is_err());
    }
}
