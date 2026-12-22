use super::pe_edit::{
    PeFieldKind, SectionTableError, dos_header_fields, dos_size_words, format_header_fields,
    header_fields,
};
use crate::{Command, Document, Editor, Error, FileOffset, MemorySource};

#[path = "../../../../tests/fixtures/pe_header_edits.rs"]
pub(super) mod fixture;

fn editor(bytes: Vec<u8>, read_only: bool) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), read_only);
    editor.refresh_analysis();
    editor
}

fn bytes(editor: &mut Editor<MemorySource>) -> Vec<u8> {
    let mut out = vec![0; editor.document().len() as usize];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut out)
        .unwrap();
    out
}

/// Every changed byte run as `(offset, before, after)`.
fn diff(before: &[u8], after: &[u8]) -> Vec<(usize, Vec<u8>, Vec<u8>)> {
    let mut runs = Vec::new();
    let mut index = 0;
    while index < before.len() {
        if before[index] == after[index] {
            index += 1;
            continue;
        }
        let start = index;
        while index < before.len() && before[index] != after[index] {
            index += 1;
        }
        runs.push((
            start,
            before[start..index].to_vec(),
            after[start..index].to_vec(),
        ));
    }
    runs
}

fn run(offset: usize, before: &[u8], after: &[u8]) -> (usize, Vec<u8>, Vec<u8>) {
    (offset, before.to_vec(), after.to_vec())
}

#[test]
fn header_rows_follow_the_hiew_order_for_pe32_and_pe32_plus() {
    // HIEW 8.63 F8 F3 rows on the generated sections-32 and sections-64 images.
    for (bits, tail) in [
        (
            32,
            &[
                (0xb0, 4, "Base of data"),
                (0xb4, 4, "Image base"),
                (0xe0, 4, "Stack allocation"),
                (0xec, 4, "Heap commit"),
                (0xf0, 4, "Loader flag"),
                (0xf4, 4, "Number of dirs"),
            ][..],
        ),
        (
            64,
            &[
                (0xb0, 8, "Image base"),
                (0xe0, 8, "Stack allocation"),
                (0xf8, 8, "Heap commit"),
                (0x100, 4, "Loader flag"),
                (0x104, 4, "Number of dirs"),
            ][..],
        ),
    ] {
        let machine = if bits == 64 { 0x8664 } else { 0x14c };
        let editor = editor(fixture::image(bits, machine), false);
        let fields = header_fields(editor.executable().unwrap()).unwrap();
        assert_eq!(fields.len(), if bits == 32 { 38 } else { 37 });
        let first: Vec<_> = fields
            .iter()
            .take(11)
            .map(|field| (field.offset.get(), field.width, field.label))
            .collect();
        assert_eq!(
            first,
            [
                (0x80, 4, "Signature"),
                (0x84, 2, "Machine"),
                (0x86, 2, "Count of sections"),
                (0x88, 4, "TimeStamp"),
                (0x8c, 4, "Symbol table offset"),
                (0x90, 4, "Symbol table count"),
                (0x94, 2, "Size of optional header"),
                (0x96, 2, "Characteristics"),
                (0x98, 2, "Magic optional header"),
                (0x9a, 1, "Linker version major"),
                (0x9b, 1, "Linker version minor"),
            ]
        );
        for &(offset, width, label) in tail {
            let field = fields.iter().find(|field| field.label == label).unwrap();
            assert_eq!(
                (field.offset.get(), field.width),
                (offset, width),
                "{label}"
            );
        }
        let flags: Vec<_> = fields
            .iter()
            .filter(|field| field.kind == PeFieldKind::Flags)
            .map(|field| field.label)
            .collect();
        assert_eq!(flags, ["Characteristics", "DLL flag", "Loader flag"]);
        assert_eq!(fields.last().unwrap().label, "Number of dirs");
    }
}

/// Apply one table action, stage it and compare the bytes HIEW 8.63 wrote
/// for the same action on sections-32.exe.
fn table_case(
    action: impl FnOnce(&mut super::pe_edit::SectionTable),
    expected: &[(usize, Vec<u8>, Vec<u8>)],
) {
    let original = fixture::image(32, 0x14c);
    let mut editor = editor(original.clone(), false);
    let mut table = editor.pe_section_table().unwrap();
    action(&mut table);
    let review = table.review().unwrap();
    assert!(editor.stage_pe_review(&review).unwrap());
    assert!(editor.is_editing());
    assert!(editor.document().is_dirty());
    let staged = bytes(&mut editor);
    assert_eq!(diff(&original, &staged), expected);
    // The whole review is one undo step.
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut editor), original);
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(bytes(&mut editor), staged);
}

#[test]
fn section_table_actions_write_the_bytes_hiew_writes() {
    table_case(
        |table| assert_eq!(table.add(), Ok(3)),
        &[
            run(0x86, &[3], &[4]),
            run(0x1f0, &[0, 0], b"#4"),
            run(0x1fd, &[0], &[0x40]),
        ],
    );
    table_case(
        |table| table.shift_rva(1, 0x1000).unwrap(),
        &[run(0x1ad, &[0x20], &[0x30]), run(0x1d5, &[0x30], &[0x40])],
    );
    table_case(
        |table| table.shift_offset(1, -0x200).unwrap(),
        &[run(0x1b5, &[6], &[4]), run(0x1dd, &[8], &[6])],
    );
    table_case(
        |table| table.clear(1).unwrap(),
        &[
            run(0x1a0, b".data", &[0; 5]),
            run(0x1a8, &[0x84], &[0]),
            run(0x1ad, &[0x20], &[0]),
            run(0x1b1, &[2], &[0]),
            run(0x1b5, &[6], &[0]),
            run(0x1c4, &[0x40], &[0]),
            run(0x1c7, &[0xc0], &[0]),
        ],
    );
    // Delete keeps the old last header bytes after the new count.
    table_case(
        |table| table.delete(1).unwrap(),
        &[
            run(0x86, &[3], &[2]),
            run(0x1a1, b"data", b"rsrc"),
            run(0x1a8, &[0x84], &[0x40]),
            run(0x1ad, &[0x20], &[0x30]),
            run(0x1b5, &[6], &[8]),
            run(0x1c7, &[0xc0], &[0x40]),
        ],
    );
    table_case(
        |table| assert_eq!(table.move_down(1), Ok(2)),
        &[
            run(0x1a1, b"data", b"rsrc"),
            run(0x1a8, &[0x84], &[0x40]),
            run(0x1ad, &[0x20], &[0x30]),
            run(0x1b5, &[6], &[8]),
            run(0x1c7, &[0xc0], &[0x40]),
            run(0x1c9, b"rsrc", b"data"),
            run(0x1d0, &[0x40], &[0x84]),
            run(0x1d5, &[0x30], &[0x20]),
            run(0x1dd, &[8], &[6]),
            run(0x1ef, &[0x40], &[0xc0]),
        ],
    );
    table_case(
        |table| {
            let (fields, mut values) = table.record(1).unwrap();
            values.set_value(fields[1], 1).unwrap();
            table.store_record(1, &values).unwrap();
        },
        &[run(0x1a8, &[0x84], &[1])],
    );
    table_case(
        |table| {
            let (fields, mut values) = table.record(0).unwrap();
            values.set_bytes(fields[0], b"ab\0\0\0\0\0\0").unwrap();
            table.store_record(0, &values).unwrap();
        },
        &[run(0x178, b".text", b"ab\0\0\0")],
    );
}

#[test]
fn added_headers_follow_the_last_section_and_stop_before_section_data() {
    // HIEW 8.63 starts a new header at the last RVA plus the aligned virtual
    // size, not at SizeOfImage, and offers to expand the header after 16 rows.
    let mut image = fixture::image(32, 0x14c);
    fixture::dword(&mut image, fixture::OPTIONAL + 56, 0x8000);
    fixture::dword(&mut image, fixture::section_table(32) + 80 + 8, 0x1800);
    let mut editor = editor(image, false);
    let mut table = editor.pe_section_table().unwrap();
    assert_eq!(table.add(), Ok(3));
    assert_eq!(table.entry(3).unwrap()[12..16], 0x5000_u32.to_le_bytes());
    assert_eq!(table.add(), Ok(4));
    assert_eq!(&table.entry(4).unwrap()[..3], b"#5\0");
    assert_eq!(table.entry(4).unwrap()[12..16], 0x5000_u32.to_le_bytes());

    let mut editor = self::editor(fixture::image(32, 0x14c), false);
    let mut table = editor.pe_section_table().unwrap();
    for row in 3..16 {
        assert_eq!(table.add(), Ok(row));
    }
    assert_eq!(table.add(), Err(SectionTableError::Full));
    assert_eq!(table.len(), 16);
    assert_eq!(table.move_up(0), Err(SectionTableError::NoRow));
    assert_eq!(table.move_down(15), Err(SectionTableError::NoRow));
    assert_eq!(table.clear(16), Err(SectionTableError::NoRow));
    assert_eq!(table.shift_rva(16, 1), Err(SectionTableError::NoRow));
}

#[test]
fn header_values_stage_only_changed_bytes_once() {
    let original = fixture::image(64, 0x8664);
    let mut editor = editor(original.clone(), false);
    let (fields, mut values) = editor.pe_header_values().unwrap();
    let timestamp = fields[3];
    let image_base = fields
        .iter()
        .find(|f| f.label == "Image base")
        .copied()
        .unwrap();
    assert_eq!(values.value(image_base), 0x1_4000_0000);
    values.set_value(timestamp, 4).unwrap();
    values.set_value(image_base, 0xfff_ffff_ffff).unwrap();
    assert!(values.is_modified(timestamp));
    values.restore(timestamp);
    assert!(!values.is_modified(timestamp));
    values.set_value(timestamp, 4).unwrap();
    let review = values.review().unwrap();
    assert!(editor.stage_pe_review(&review).unwrap());
    assert_eq!(
        diff(&original, &bytes(&mut editor)),
        [
            run(0x88, &[0x00, 0x10, 0x5e, 0x5f], &[4, 0, 0, 0]),
            run(
                0xb0,
                &[0, 0, 0, 0x40, 1, 0],
                &[0xff, 0xff, 0xff, 0xff, 0xff, 0x0f]
            ),
        ]
    );
    // A review belongs to one revision.
    assert!(matches!(
        editor.stage_pe_review(&review),
        Err(Error::Analysis(_))
    ));
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut editor), original);
}

/// Set the image base of a PE32+ `editor` to `value` as a reviewed change.
fn stage_image_base(editor: &mut Editor<MemorySource>, value: u64) -> Result<bool, Error> {
    editor.refresh_analysis();
    let (fields, mut values) = editor.pe_header_values()?;
    let field = fields
        .into_iter()
        .find(|field| field.label == "Image base")
        .unwrap();
    values.set_value(field, value)?;
    editor.stage_pe_review(&values.review()?)
}

#[test]
fn image_base_edits_keep_other_pending_edits_apart() {
    // #190: undo removes the header change and keeps the earlier edit.
    let original = fixture::image(64, 0x8664);
    let mut editor = editor(original.clone(), false);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x900), &[0x5a])
        .unwrap();
    let pending = bytes(&mut editor);
    assert!(stage_image_base(&mut editor, 0xffff_ffff_8000_0000).unwrap());
    let both = bytes(&mut editor);
    assert_eq!(
        diff(&original, &both),
        [
            run(0xb3, &[0x40, 1, 0, 0, 0], &[0x80, 0xff, 0xff, 0xff, 0xff]),
            run(0x900, &[0], &[0x5a]),
        ]
    );
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut editor), pending);
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(bytes(&mut editor), both);

    // Outside edit mode an unresolved change blocks the header edit.
    let mut editor = self::editor(original, false);
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x900), &[0x5a])
        .unwrap();
    assert!(matches!(
        stage_image_base(&mut editor, 0x1_8000_0000),
        Err(Error::Unavailable(_))
    ));
    assert_eq!(bytes(&mut editor), pending);
}

#[test]
fn reviews_refuse_read_only_and_stale_documents() {
    let original = fixture::image(32, 0x14c);
    let mut editor = editor(original.clone(), true);
    let mut table = editor.pe_section_table().unwrap();
    table.clear(0).unwrap();
    assert!(matches!(
        editor.stage_pe_review(&table.review().unwrap()),
        Err(Error::ReadOnly)
    ));
    assert_eq!(bytes(&mut editor), original);

    let mut editor = self::editor(original.clone(), false);
    let mut table = editor.pe_section_table().unwrap();
    table.clear(0).unwrap();
    let review = table.review().unwrap();
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x900), &[1])
        .unwrap();
    assert!(matches!(
        editor.stage_pe_review(&review),
        Err(Error::Analysis(_))
    ));
    assert_eq!(bytes(&mut editor)[0x178..0x1a0], original[0x178..0x1a0]);

    // An unchanged copy plans nothing.
    let mut editor = self::editor(original, false);
    let table = editor.pe_section_table().unwrap();
    assert!(!table.is_changed());
    let review = table.review().unwrap();
    assert!(review.is_empty());
    assert!(!editor.stage_pe_review(&review).unwrap());
    assert!(!editor.is_editing());
}

#[test]
fn expanding_the_header_inserts_one_file_alignment_unit_like_hiew() {
    // HIEW 8.63 on sections-32.exe: F6, F4 until 16 rows, F4, Y, F9. Y
    // inserts 0x200 zero bytes before the first section data, moves the raw
    // offsets after it, grows SizeOfHeaders and then adds header 17.
    let original = fixture::image(32, 0x14c);
    let mut editor = editor(original.clone(), false);
    let mut table = editor.pe_section_table().unwrap();
    for row in 3..16 {
        assert_eq!(table.add(), Ok(row));
    }
    assert_eq!(table.add(), Err(SectionTableError::Full));
    assert!(table.can_expand());
    table.expand().unwrap();
    assert_eq!(table.add(), Ok(16));
    let review = table.review().unwrap();
    assert!(editor.stage_pe_review(&review).unwrap());
    let staged = bytes(&mut editor);
    assert_eq!(staged.len(), original.len() + 0x200);
    // Section data moves intact; the inserted bytes hold the end of header 17.
    assert_eq!(staged[0x600..], original[0x400..]);
    let mut inserted = vec![0; 0x200];
    inserted[5] = 0x40;
    assert_eq!(staged[0x400..0x600], inserted[..]);
    let header = diff(&original[..0x400], &staged[..0x400]);
    assert_eq!(
        header[..3],
        [
            run(0x86, &[3], &[17]),
            run(0xd5, &[4], &[6]),
            run(0x18d, &[4], &[6]),
        ]
    );
    assert_eq!(
        header[3..5],
        [run(0x1b5, &[6], &[8]), run(0x1dd, &[8], &[0x0a])]
    );
    assert_eq!(header.last().unwrap(), &run(0x3f8, &[0, 0, 0], b"#17"));
    assert_eq!(header.len(), 32);
    // Expansion and table are one undo step.
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut editor), original);
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(bytes(&mut editor), staged);

    // Without file alignment the header cannot grow.
    let mut image = fixture::image(32, 0x14c);
    fixture::dword(&mut image, fixture::OPTIONAL + 36, 0);
    let mut editor = self::editor(image, false);
    let mut table = editor.pe_section_table().unwrap();
    assert!(!table.can_expand());
    assert_eq!(table.expand(), Err(SectionTableError::NoExpansion));
}

#[test]
fn dos_rows_follow_the_hiew_oldhdr_editor() {
    // HIEW 8.63 OldHdr F3 on sections-32.exe: 15 rows, the size words first
    // calculated by Edit, and the four-byte NewExe offset at 3Ch.
    let fields = dos_header_fields(FileOffset::new(0)).unwrap();
    let rows: Vec<_> = fields
        .iter()
        .map(|field| (field.offset.get(), field.width, field.label))
        .collect();
    assert_eq!(
        rows,
        [
            (0x00, 2, "Signature"),
            (0x02, 2, "Bytes on last page"),
            (0x04, 2, "Pages in file"),
            (0x06, 2, "Relocations count"),
            (0x08, 2, "Paragraphs in header"),
            (0x0a, 2, "Minimum memory"),
            (0x0c, 2, "Maximum memory"),
            (0x0e, 2, "SS"),
            (0x10, 2, "SP"),
            (0x12, 2, "Checksum"),
            (0x14, 2, "IP"),
            (0x16, 2, "CS"),
            (0x18, 2, "Relocations table address"),
            (0x1a, 2, "Overlay number"),
            (0x3c, 4, "NewExe offset"),
        ]
    );
    let sizes: Vec<_> = fields
        .iter()
        .filter(|field| field.kind == PeFieldKind::DosSize)
        .map(|field| field.label)
        .collect();
    assert_eq!(sizes, ["Bytes on last page", "Pages in file"]);
    assert_eq!(
        dos_header_fields(FileOffset::new(0x100)).unwrap()[14].offset,
        FileOffset::new(0x13c)
    );
    assert!(dos_header_fields(FileOffset::new(u64::MAX - 4)).is_err());
}

#[test]
fn dos_size_words_count_512_byte_pages() {
    // HIEW 8.63: 2560 bytes give 0000 and 5, 2600 bytes give 0028 and 6.
    assert_eq!(dos_size_words(0xa00), Some((0, 5)));
    assert_eq!(dos_size_words(0xa28), Some((0x28, 6)));
    assert_eq!(dos_size_words(1), Some((1, 1)));
    assert_eq!(dos_size_words(0), Some((0, 0)));
    assert_eq!(dos_size_words(0xffff * 512), Some((0, 0xffff)));
    assert_eq!(dos_size_words(0xffff * 512 + 1), None);
}

#[test]
fn dos_values_stage_only_changed_words() {
    let image = fixture::image(32, 0x14c);
    let mut editor = editor(image.clone(), false);
    let (fields, mut values) = editor.dos_header_values(FileOffset::new(0)).unwrap();
    assert_eq!(values.value(fields[0]), 0x5a4d);
    assert_eq!(values.value(fields[14]), 0x80);
    values.set_value(fields[1], 0x1234).unwrap();
    values.set_value(fields[14], 0x0001_0080).unwrap();
    assert!(values.is_modified(fields[1]));
    assert!(!values.is_modified(fields[2]));
    let review = values.review().unwrap();
    assert!(editor.stage_pe_review(&review).unwrap());
    assert!(editor.is_editing());
    let after = bytes(&mut editor);
    assert_eq!(
        diff(&image, &after),
        [run(2, &[0, 0], &[0x34, 0x12]), run(0x3e, &[0], &[1])]
    );
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut editor), image);
}

#[test]
fn short_dos_header_reads_zeros_and_refuses_edits_past_the_end() {
    // HIEW 8.63 shows a one-byte file as Signature 004C and the rest as zero.
    let mut short = editor(b"L".to_vec(), false);
    let (fields, mut values) = short.dos_header_values(FileOffset::new(0)).unwrap();
    assert_eq!(values.value(fields[0]), 0x4c);
    assert_eq!(values.value(fields[14]), 0);
    assert!(!values.is_stored(fields[0]));
    assert!(values.set_value(fields[0], 0x5a4d).is_err());
    assert!(values.set_value(fields[14], 1).is_err());
    assert!(!values.is_changed());

    let mut sixteen = vec![0; 16];
    sixteen[0x0e..0x10].copy_from_slice(&0x6867_u16.to_le_bytes());
    let mut editor = editor(sixteen.clone(), false);
    let (fields, mut values) = editor.dos_header_values(FileOffset::new(0)).unwrap();
    assert_eq!(values.value(fields[7]), 0x6867);
    assert_eq!(values.value(fields[8]), 0);
    values.set_value(fields[7], 0x1111).unwrap();
    assert!(values.set_value(fields[8], 1).is_err());
    let review = values.review().unwrap();
    assert!(editor.stage_pe_review(&review).unwrap());
    let after = bytes(&mut editor);
    assert_eq!(after.len(), 16);
    assert_eq!(
        diff(&sixteen, &after),
        [run(0x0e, &[0x67, 0x68], &[0x11, 0x11])]
    );
}

#[test]
fn format_lists_start_at_the_header_and_keep_the_file_byte_order() {
    let original = crate::elf_structure_fixtures::elf(32, true, 2);
    let mut editor = self::editor(original.clone(), false);
    let (fields, mut values) = editor.format_header_values().unwrap();
    let labels: Vec<_> = fields.iter().map(|f| (f.offset.get(), f.label)).collect();
    assert_eq!(labels[0], (0, "Signature"));
    assert_eq!(labels[4], (0x10, "Type"));
    assert_eq!(labels[16], (0x32, "String table index"));
    assert_eq!(fields.len(), 17);
    let entry = fields
        .iter()
        .find(|f| f.label == "Entry point")
        .copied()
        .unwrap();
    let stored = u32::from_be_bytes(original[0x18..0x1c].try_into().unwrap());
    assert_eq!(values.value(entry), u64::from(stored));
    values.set_value(entry, 0x0102_0304).unwrap();
    let review = values.review().unwrap();
    assert!(editor.stage_pe_review(&review).unwrap());
    let mut expected = original.clone();
    expected[0x18..0x1c].copy_from_slice(&[1, 2, 3, 4]);
    assert_eq!(bytes(&mut editor), expected);

    let pe = self::editor(fixture::image(32, 0x14c), false);
    let image = pe.executable().unwrap();
    assert!(matches!(
        format_header_fields(image),
        Err(Error::Analysis(_))
    ));
}
