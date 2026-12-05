use std::fs;
use std::path::Path;

use hiewbie::file::{
    BlockExport, ExportFormat, ExportOffset, ExportProgress, FileSource, Publication, SaveError,
};
use hiewbie_core::formats::{Endian, FileRange};
use hiewbie_core::strings::StringEncoding;
use hiewbie_core::{Document, FileOffset, MAX_READ_BYTES};

fn range(first: u64, len: u64) -> FileRange {
    FileRange {
        offset: FileOffset::new(first),
        len,
    }
}

fn absolute(offset: u64) -> ExportOffset {
    ExportOffset::Absolute(FileOffset::new(offset))
}

fn export(
    document: &mut Document<FileSource>,
    block: FileRange,
    path: &Path,
    offset: ExportOffset,
    replace_existing: bool,
) {
    let mut operation = BlockExport::begin(document, block, path, offset, replace_existing)
        .unwrap()
        .unwrap();
    for _ in 0..10 {
        if operation.step(document).unwrap()
            == (ExportProgress::Complete {
                block_bytes: block.len,
            })
        {
            return;
        }
    }
    panic!("fixture export failed to complete");
}

#[test]
fn resource_range_copy_publishes_exact_payload_and_can_replace_a_longer_output() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let output = directory.path().join("payload.bin");
    let original = b"beforeRAWafter";
    let existing = b"prior content and suffix";
    fs::write(&source, original).unwrap();
    fs::write(&output, existing).unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    assert!(
        BlockExport::begin_range_copy(&document, range(6, 3), &output, false)
            .unwrap()
            .is_none()
    );
    assert!(BlockExport::begin_range_copy(&document, range(6, 3), &source, true).is_err());
    let mut canceled = BlockExport::begin_range_copy(&document, range(6, 3), &output, true)
        .unwrap()
        .unwrap();
    canceled.step(&mut document).unwrap();
    drop(canceled);
    assert_eq!(fs::read(&output).unwrap(), existing);

    let mut ready = BlockExport::begin_range_copy(&document, range(6, 3), &output, true)
        .unwrap()
        .unwrap();
    while !ready.is_staged() {
        ready.step(&mut document).unwrap();
    }
    assert_eq!(fs::read(&output).unwrap(), existing);
    assert_eq!(ready.publish(&document).unwrap(), 3);
    assert_eq!(fs::read(&output).unwrap(), b"RAW");
    assert_eq!(fs::read(&source).unwrap(), original);
    assert!(!document.is_dirty());
}

#[test]
fn utf8_text_export_crosses_input_chunks_and_preserves_the_output_suffix() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let output = directory.path().join("export.txt");
    let mut text = "a".repeat(MAX_READ_BYTES / 2 - 1);
    text.push_str("🙂Ж\r\n\0");
    let mut original = vec![0x99];
    original.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
    fs::write(&source, &original).unwrap();
    let mtime = fs::metadata(&source).unwrap().modified().unwrap();
    let previous = vec![b'!'; text.len() + 8];
    fs::write(&output, &previous).unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    let encoding = StringEncoding::AlignedUtf16 {
        endian: Endian::Big,
        odd: true,
        output_page: None,
    };
    let mut operation = BlockExport::begin_with_format(
        &document,
        range(1, original.len() as u64 - 1),
        &output,
        absolute(2),
        true,
        ExportFormat::Utf8Text(encoding),
    )
    .unwrap()
    .unwrap();

    while !operation.is_staged() {
        assert!(matches!(
            operation.step(&mut document).unwrap(),
            ExportProgress::Staging { .. }
        ));
        assert_eq!(fs::read(&output).unwrap(), previous);
    }
    assert_eq!(operation.publish(&document).unwrap(), text.len() as u64);
    let mut expected = previous;
    expected[2..2 + text.len()].copy_from_slice(text.as_bytes());
    assert_eq!(fs::read(&output).unwrap(), expected);
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(fs::metadata(&source).unwrap().modified().unwrap(), mtime);
    assert!(!document.is_dirty());
}

#[test]
fn invalid_text_export_leaves_existing_output_and_allows_exact_raw_export() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let output = directory.path().join("export.txt");
    let original = b"good\xf0\x9f";
    fs::write(&source, original).unwrap();
    fs::write(&output, b"unchanged").unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    let mut operation = BlockExport::begin_with_format(
        &document,
        range(0, original.len() as u64),
        &output,
        ExportOffset::Append,
        true,
        ExportFormat::Utf8Text(StringEncoding::Utf8),
    )
    .unwrap()
    .unwrap();
    operation.step(&mut document).unwrap();
    let error = operation.step(&mut document).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("incomplete text at the block boundary")
    );
    assert!(!operation.is_staged());
    assert_eq!(fs::read(&output).unwrap(), b"unchanged");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);

    export(
        &mut document,
        range(0, original.len() as u64),
        &output,
        ExportOffset::Append,
        true,
    );
    assert_eq!(fs::read(&output).unwrap(), b"unchangedgood\xf0\x9f");
    assert_eq!(fs::read(&source).unwrap(), original);
    assert!(!document.is_dirty());
}

#[test]
fn block_export_stages_bounded_logical_bytes_and_preserves_the_original() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let output = directory.path().join("export.bin");
    let original: Vec<_> = (0..MAX_READ_BYTES * 2 + 9)
        .map(|index| index as u8)
        .collect();
    fs::write(&source, &original).unwrap();
    let mtime = fs::metadata(&source).unwrap().modified().unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    let start = 7;
    let block = range(start, MAX_READ_BYTES as u64 + 5);
    document
        .overwrite(FileOffset::new(start + 1), &[0xFA])
        .unwrap();

    let mut operation = BlockExport::begin(&document, block, &output, absolute(2), false)
        .unwrap()
        .unwrap();
    assert_eq!(
        operation.step(&mut document).unwrap(),
        ExportProgress::Staging {
            done: 2,
            total: block.len + 2
        }
    );
    assert_eq!(
        operation.step(&mut document).unwrap(),
        ExportProgress::Staging {
            done: MAX_READ_BYTES as u64 + 2,
            total: block.len + 2,
        }
    );
    assert_eq!(
        operation.step(&mut document).unwrap(),
        ExportProgress::Staging {
            done: block.len + 2,
            total: block.len + 2,
        }
    );
    assert!(!output.exists());
    assert!(operation.is_staged());
    assert_eq!(operation.publish(&document).unwrap(), block.len);
    let mut expected = vec![0, 0];
    expected.extend_from_slice(&original[start as usize..(start + block.len) as usize]);
    expected[3] = 0xFA;
    assert_eq!(fs::read(&output).unwrap(), expected);
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(fs::metadata(&source).unwrap().modified().unwrap(), mtime);
    assert!(document.is_dirty());
    assert_eq!(document.patches()[0].bytes, [0xFA]);
}

#[test]
fn translated_block_export_maps_only_logical_source_bytes_across_chunks() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let output = directory.path().join("export.bin");
    let original = vec![0x80; MAX_READ_BYTES + 7];
    let previous = vec![0x80; original.len() + 3];
    fs::write(&source, &original).unwrap();
    fs::write(&output, &previous).unwrap();
    let mtime = fs::metadata(&source).unwrap().modified().unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    document
        .overwrite(FileOffset::new(MAX_READ_BYTES as u64 + 1), &[0x82])
        .unwrap();
    let mut map = std::array::from_fn(|index| index as u8);
    map[0x80] = 0x81;
    map[0x81] = 0x82;
    map[0x82] = 0;
    let block = range(1, MAX_READ_BYTES as u64 + 3);
    let mut operation = BlockExport::begin_with_format(
        &document,
        block,
        &output,
        absolute(2),
        true,
        ExportFormat::Xlt(Box::new(map)),
    )
    .unwrap()
    .unwrap();
    for _ in 0..4 {
        assert!(matches!(
            operation.step(&mut document).unwrap(),
            ExportProgress::Staging { .. }
        ));
    }
    assert_eq!(fs::read(&output).unwrap(), previous);
    assert_eq!(
        operation.step(&mut document).unwrap(),
        ExportProgress::Complete {
            block_bytes: block.len
        },
    );
    let mut expected = previous;
    expected[2..MAX_READ_BYTES + 5].fill(0x81);
    expected[MAX_READ_BYTES + 2] = 0;
    assert_eq!(fs::read(output).unwrap(), expected);
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(fs::metadata(source).unwrap().modified().unwrap(), mtime);
    assert!(document.is_dirty());
}

#[test]
fn block_export_appends_and_overwrites_without_losing_unrelated_bytes() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let output = directory.path().join("existing.bin");
    fs::write(&source, b"ABCDE").unwrap();
    fs::write(&output, b"12345").unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    let block = range(1, 2);
    assert!(
        BlockExport::begin(&document, block, &output, ExportOffset::Append, false)
            .unwrap()
            .is_none()
    );
    assert_eq!(fs::read(&output).unwrap(), b"12345");
    export(&mut document, block, &output, absolute(1), true);
    assert_eq!(fs::read(&output).unwrap(), b"1BC45");
    export(&mut document, block, &output, ExportOffset::Append, true);
    assert_eq!(fs::read(&output).unwrap(), b"1BC45BC");
    assert!(BlockExport::begin(&document, block, &source, absolute(0), true).is_err());
    assert!(BlockExport::begin(&document, range(4, 2), &output, absolute(0), true).is_err());
    assert!(BlockExport::begin(&document, block, &output, absolute(u64::MAX), true).is_err());
    assert_eq!(fs::read(&source).unwrap(), b"ABCDE");
    assert_eq!(fs::read(&output).unwrap(), b"1BC45BC");
    assert!(!document.is_dirty());
}

#[test]
fn canceled_and_conflicting_block_exports_leave_outputs_and_no_temporary_files() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let output = directory.path().join("output.bin");
    fs::write(&source, b"ABCDE").unwrap();
    fs::write(&output, b"12345").unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    let block = range(0, 3);
    let mut canceled = BlockExport::begin(&document, block, &output, ExportOffset::Append, true)
        .unwrap()
        .unwrap();
    canceled.step(&mut document).unwrap();
    canceled.step(&mut document).unwrap();
    assert!(canceled.is_staged());
    let publication = Publication::default();
    assert!(publication.cancel());
    assert!(matches!(
        canceled.publish_with_publication(&document, &publication),
        Err(SaveError::Canceled)
    ));
    assert_eq!(fs::read(&output).unwrap(), b"12345");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);

    let mut conflict = BlockExport::begin(&document, block, &output, absolute(0), true)
        .unwrap()
        .unwrap();
    conflict.step(&mut document).unwrap();
    conflict.step(&mut document).unwrap();
    fs::write(&output, b"external change").unwrap();
    assert!(conflict.step(&mut document).is_err());
    assert!(conflict.step(&mut document).is_err());
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    assert_eq!(fs::read(&output).unwrap(), b"external change");

    let new_path = directory.path().join("new.bin");
    let mut concurrent = BlockExport::begin(&document, block, &new_path, absolute(0), false)
        .unwrap()
        .unwrap();
    concurrent.step(&mut document).unwrap();
    fs::write(&new_path, b"external creation").unwrap();
    assert!(concurrent.step(&mut document).is_err());
    drop(concurrent);
    assert_eq!(fs::read(&new_path).unwrap(), b"external creation");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 3);
}

#[test]
fn staged_block_publication_rejects_another_document_with_the_same_generation() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let output = directory.path().join("output.bin");
    fs::write(&source, b"ABCDE").unwrap();
    fs::write(&output, b"previous output").unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    let mut other = Document::new(FileSource::open(&source).unwrap());
    document.overwrite(FileOffset::new(0), b"X").unwrap();
    other.overwrite(FileOffset::new(0), b"Y").unwrap();
    assert_eq!(document.generation(), other.generation());

    let mut staged = BlockExport::begin(&document, range(0, 3), &output, absolute(0), true)
        .unwrap()
        .unwrap();
    for _ in 0..10 {
        if staged.is_staged() {
            break;
        }
        assert!(matches!(
            staged.step(&mut document).unwrap(),
            ExportProgress::Staging { .. }
        ));
    }
    assert!(staged.is_staged());
    assert!(staged.publish(&other).is_err());
    assert_eq!(fs::read(&output).unwrap(), b"previous output");
    assert_eq!(fs::read(&source).unwrap(), b"ABCDE");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
}
