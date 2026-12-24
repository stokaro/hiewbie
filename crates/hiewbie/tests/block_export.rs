use std::fs;
use std::path::Path;

use hiewbie::file::{
    BlockExport, ExportFormat, ExportOffset, ExportProgress, FileSource, Publication, SaveError,
};
use hiewbie_core::encoding;
use hiewbie_core::formats::{Endian, FileRange};
use hiewbie_core::strings::StringEncoding;
use hiewbie_core::{Document, FileOffset, MAX_READ_BYTES};

#[allow(dead_code, reason = "Shared executable fixture coverage is selective")]
#[path = "../../../tests/fixtures/isa_images.rs"]
mod isa_images;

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
fn cold_utf8_export_indexes_context_and_keeps_output_private_until_publication() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let output = directory.path().join("export.txt");
    let target = 3 * MAX_READ_BYTES + 1;
    let mut original = b"\x1b$B".to_vec();
    original.extend(b"$\x22".repeat(target / 2 + 8));
    let previous = b"0123456789ABCDEFG";
    fs::write(&source, &original).unwrap();
    fs::write(&output, previous).unwrap();
    let mtime = fs::metadata(&source).unwrap().modified().unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    let begin = |doc: &Document<FileSource>| {
        BlockExport::begin_with_format(
            doc,
            range(target as u64, 8),
            &output,
            absolute(2),
            true,
            ExportFormat::Utf8Text(StringEncoding::Native(
                encoding::resolve("iso-2022-jp").unwrap(),
            )),
        )
        .unwrap()
        .unwrap()
    };
    let mut canceled = begin(&document);
    // The existing destination prefix is staged before the decoded range.
    assert!(matches!(
        canceled.step(&mut document).unwrap(),
        ExportProgress::Staging { done: 0, .. }
    ));
    assert!(matches!(
        canceled.step(&mut document).unwrap(),
        ExportProgress::Indexing(_)
    ));
    assert!(matches!(canceled.step(&mut document).unwrap(),
        ExportProgress::Indexing(position) if position.indexed_until == MAX_READ_BYTES as u64
    ));
    drop(canceled);
    assert_eq!(fs::read(&output).unwrap(), previous);

    let mut retry = begin(&document);
    retry.step(&mut document).unwrap();
    retry.step(&mut document).unwrap();
    assert!(matches!(retry.step(&mut document).unwrap(),
        ExportProgress::Indexing(position) if position.indexed_until == 2 * MAX_READ_BYTES as u64
    ));
    for _ in 0..16 {
        if retry.is_staged() {
            break;
        }
        retry.step(&mut document).unwrap();
        assert_eq!(fs::read(&output).unwrap(), previous);
    }
    assert!(retry.is_staged());
    assert_eq!(retry.publish(&document).unwrap(), 12);
    assert_eq!(fs::read(&output).unwrap(), "01ああああEFG".as_bytes());
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(fs::metadata(&source).unwrap().modified().unwrap(), mtime);
    assert!(!document.is_dirty());
}

#[test]
fn unicode_oem_export_starts_at_the_mark_and_keeps_bytes_outside_the_output() {
    let workspace = tempfile::tempdir().unwrap();
    let source = workspace.path().join("source.bin");
    let output = workspace.path().join("output.bin");
    for (number, words, expected) in [
        ("cp437", [0x0041u16, 0x00e9, 0x0393, 0x0042], b"A\x82\xe2B"),
        ("cp866", [0x0041u16, 0x0410, 0x0401, 0x0042], b"A\x80\xf0B"),
    ] {
        let input: Vec<u8> = [0xff]
            .into_iter()
            .chain(words.into_iter().flat_map(u16::to_le_bytes))
            .collect();
        fs::write(&source, &input).unwrap();
        fs::write(&output, b"left----right").unwrap();
        let stamp = fs::metadata(&source).unwrap().modified().unwrap();
        let mut document = Document::new(FileSource::open(&source).unwrap());
        let page = encoding::resolve(number).unwrap();
        for (offset, start) in [(absolute(4), 4), (ExportOffset::Append, 13)] {
            let mut export = BlockExport::begin_with_format(
                &document,
                range(1, 8),
                &output,
                offset,
                true,
                ExportFormat::UnicodeOem(page),
            )
            .unwrap()
            .unwrap();
            let previous = fs::read(&output).unwrap();
            while !export.is_staged() {
                export.step(&mut document).unwrap();
                assert_eq!(fs::read(&output).unwrap(), previous);
            }
            assert_eq!(export.publish(&document).unwrap(), 4);
            let mut published = previous;
            published.resize(published.len().max(start + expected.len()), 0);
            published[start..start + expected.len()].copy_from_slice(expected);
            assert_eq!(fs::read(&output).unwrap(), published);
        }
        assert_eq!(fs::read(&source).unwrap(), input);
        assert_eq!(fs::metadata(&source).unwrap().modified().unwrap(), stamp);
        assert!(!document.is_dirty());
    }
}

#[test]
fn unicode_oem_export_refuses_partial_or_late_invalid_text_without_publication() {
    let workspace = tempfile::tempdir().unwrap();
    let source = workspace.path().join("source.bin");
    let output = workspace.path().join("output.bin");
    let mut bytes = [b'A', 0].repeat(MAX_READ_BYTES / 2 - 1);
    bytes.extend_from_slice(&[0x3d, 0xd8]);
    fs::write(&output, b"keep me").unwrap();
    let output_stamp = fs::metadata(&output).unwrap().modified().unwrap();
    let cp437 = encoding::resolve("cp437").unwrap();
    for tail in [[0x80, 0xde], [0x41, 0x00]] {
        let mut input = bytes.clone();
        input.extend_from_slice(&tail);
        fs::write(&source, &input).unwrap();
        let stamp = fs::metadata(&source).unwrap().modified().unwrap();
        let mut document = Document::new(FileSource::open(&source).unwrap());
        let result = BlockExport::begin_with_format(
            &document,
            range(0, 3),
            &output,
            absolute(0),
            true,
            ExportFormat::UnicodeOem(cp437),
        );
        assert!(result.is_err());
        let mut export = BlockExport::begin_with_format(
            &document,
            range(0, input.len() as u64),
            &output,
            absolute(0),
            true,
            ExportFormat::UnicodeOem(cp437),
        )
        .unwrap()
        .unwrap();
        assert!(matches!(
            export.step(&mut document).unwrap(),
            ExportProgress::Staging { .. }
        ));
        assert!(export.step(&mut document).is_err());
        assert_eq!(fs::read_dir(workspace.path()).unwrap().count(), 2);
        assert_eq!(fs::read(&output).unwrap(), b"keep me");
        assert_eq!(
            fs::metadata(&output).unwrap().modified().unwrap(),
            output_stamp
        );
        assert_eq!(fs::read(&source).unwrap(), input);
        assert_eq!(fs::metadata(&source).unwrap().modified().unwrap(), stamp);
        assert!(!document.is_dirty());
    }
}

#[test]
fn native_stateful_export_rejects_partial_designation_before_publication() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("stateful.bin");
    let output = directory.path().join("existing.txt");
    let original = b"\x1b$B$\x22\x1b(B";
    fs::write(&source, original).unwrap();
    fs::write(&output, b"unchanged").unwrap();
    let mtime = fs::metadata(&source).unwrap().modified().unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    let id = hiewbie_core::encoding::resolve("iso-2022-jp").unwrap();
    let mut operation = BlockExport::begin_with_format(
        &document,
        range(1, 2),
        &output,
        absolute(0),
        true,
        ExportFormat::Utf8Text(StringEncoding::Native(id)),
    )
    .unwrap()
    .unwrap();
    assert!(operation.step(&mut document).is_err());
    assert!(!operation.is_staged());
    assert_eq!(fs::read(&output).unwrap(), b"unchanged");
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(fs::metadata(&source).unwrap().modified().unwrap(), mtime);
    assert!(!document.is_dirty());
    assert_eq!(document.generation(), 0);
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
    assert_eq!(document.patches().unwrap()[0].bytes, [0xFA]);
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

#[test]
fn printed_hex_replaces_whole_output_without_touching_read_only_source() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let output = directory.path().join("dump.txt");
    let original = b"@ABCDEFGHIJKLMNO";
    fs::write(&source, original).unwrap();
    fs::write(&output, [b'~'; 150]).unwrap();
    let original_permissions = fs::metadata(&source).unwrap().permissions();
    let mut permissions = original_permissions.clone();
    permissions.set_readonly(true);
    fs::set_permissions(&source, permissions).unwrap();
    let modified = fs::metadata(&source).unwrap().modified().unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    let marked = range(2, 4);
    let begin = |path, position, replace| {
        BlockExport::begin_with_format(
            &document,
            marked,
            path,
            position,
            replace,
            ExportFormat::PrintHex,
        )
    };
    assert!(begin(&output, absolute(0), false).unwrap().is_none());
    assert!(begin(&source, absolute(0), true).is_err());
    assert!(begin(&output, ExportOffset::Append, true).is_err());
    let invalid_output = directory.path().join("missing/dump.txt");
    assert!(begin(&invalid_output, absolute(0), true).is_err());
    let mut operation = begin(&output, absolute(0), true).unwrap().unwrap();
    while !operation.is_staged() {
        operation.step(&mut document).unwrap();
    }
    assert_eq!(fs::read(&output).unwrap(), [b'~'; 150]);
    drop(operation);
    let mut operation = BlockExport::begin_with_format(
        &document,
        marked,
        &output,
        absolute(0),
        true,
        ExportFormat::PrintHex,
    )
    .unwrap()
    .unwrap();
    while !operation.is_staged() {
        operation.step(&mut document).unwrap();
    }
    assert_eq!(operation.publish(&document).unwrap(), 79);
    assert_eq!(
        fs::read(&output).unwrap(),
        b" 00000000:        42 43-44 45      -           -               BCDE          \r\n"
    );
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(fs::metadata(&source).unwrap().modified().unwrap(), modified);
    assert!(!document.is_dirty());
    fs::set_permissions(&source, original_permissions).unwrap();
}

#[test]
fn printed_block_for_the_clipboard_stays_bounded_and_leaves_no_output_file() {
    use hiewbie_core::{Command, Editor, ViewMode};

    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    fs::write(&source, b"@ABCDEFGHIJKLMNO").unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    let begin = |document: &Document<FileSource>, format, limit| {
        BlockExport::begin_clipboard(document, range(2, 4), format, limit)
    };
    assert!(begin(&document, ExportFormat::Raw, 1024).is_err());

    // The same text as a printed file, read back instead of published.
    let mut operation = begin(&document, ExportFormat::PrintHex, 1024).unwrap();
    assert!(operation.is_clipboard());
    while !operation.is_staged() {
        operation.step(&mut document).unwrap();
    }
    assert_eq!(
        operation.take_text(&document).unwrap(),
        " 00000000:        42 43-44 45      -           -               BCDE          \r\n"
    );

    // A clipboard stage is never published as a file.
    let mut operation = begin(&document, ExportFormat::PrintHex, 1024).unwrap();
    while !operation.is_staged() {
        operation.step(&mut document).unwrap();
    }
    assert!(operation.publish(&document).is_err());

    // Text beyond the limit stops staging.
    let mut operation = begin(&document, ExportFormat::PrintHex, 78).unwrap();
    assert!(operation.step(&mut document).is_err());

    let mut editor = Editor::new(document, true);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let mut operation = begin(editor.document(), ExportFormat::PrintCode, 1024).unwrap();
    while !operation.is_staged() {
        operation.step_with_editor(&mut editor).unwrap();
    }
    assert!(
        operation
            .take_text(editor.document())
            .unwrap()
            .starts_with(" 00000002: 42 ")
    );
    assert_eq!(fs::read(&source).unwrap(), b"@ABCDEFGHIJKLMNO");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn printed_decode_uses_active_profile_and_stops_at_the_selected_final_byte() {
    use hiewbie_core::{Command, Editor, ViewMode};

    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("code.bin");
    let output = directory.path().join("code.txt");
    let original = [0x90, 0x90, 0xE8, 0x01, 0x02, 0x03, 0x04, 0xCC];
    fs::write(&source, original).unwrap();
    let mut editor = Editor::new(Document::new(FileSource::open(&source).unwrap()), true);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let mut operation = BlockExport::begin_with_format(
        editor.document(),
        range(1, 3),
        &output,
        absolute(0),
        false,
        ExportFormat::PrintCode,
    )
    .unwrap()
    .unwrap();
    while !operation.is_staged() {
        operation.step_with_editor(&mut editor).unwrap();
    }
    operation.publish(editor.document()).unwrap();
    assert_eq!(
        fs::read(&output).unwrap(),
        b" 00000001: 90  nop\r\n 00000002: E8 01  [partial instruction]\r\n"
    );
    assert_eq!(fs::read(&source).unwrap(), original);
    assert!(!editor.document().is_dirty());
}

#[test]
fn printed_decode_has_file_offsets_in_its_operands() {
    use hiewbie_core::{Command, Editor, ViewMode};

    // mov ecx,[401014h]; mov ecx,[401800h] in memory only; jmp 401014h
    let code = [
        0x8b, 0x0d, 0x0e, 0, 0, 0, 0x8b, 0x0d, 0xf4, 0x07, 0, 0, 0xeb, 0x06,
    ];
    let mut image = isa_images::pe(0x8664, true, &code);
    let section = 0x58 + 0xf0;
    image[section + 8..][..4].copy_from_slice(&0x1000_u32.to_le_bytes());
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("code.exe");
    let output = directory.path().join("code.txt");
    fs::write(&source, &image).unwrap();
    let mut editor = Editor::new(Document::new(FileSource::open(&source).unwrap()), true);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let mut operation = BlockExport::begin_with_format(
        editor.document(),
        range(isa_images::PE_OFFSET, code.len() as u64),
        &output,
        absolute(0),
        false,
        ExportFormat::PrintCode,
    )
    .unwrap()
    .unwrap();
    while !operation.is_staged() {
        operation.step_with_editor(&mut editor).unwrap();
    }
    operation.publish(editor.document()).unwrap();
    assert_eq!(
        fs::read_to_string(&output).unwrap(),
        " 00000200: 8B 0D 0E 00 00 00  mov ecx,[0x214]\r\n \
         00000206: 8B 0D F4 07 00 00  mov ecx,[VA 0x401800]\r\n \
         0000020C: EB 06  jmp short 0x0000000000000214\r\n"
    );
}

#[test]
fn cpu_catalog_prints_a_note_only_for_a_complete_selected_instruction() {
    use hiewbie_core::{Command, Editor, ViewMode, instructions::CpuProfile};

    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("x87.bin");
    let original = [0xdf, 0xc3, 0xdd, 0xc9];
    fs::write(&source, original).unwrap();
    let mut editor = Editor::new(Document::new(FileSource::open(&source).unwrap()), true);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    for (profile, expected) in [
        (
            CpuProfile::IntelX87,
            &b" 00000000: DF C3  ffreep st(3) ; Intel free + pop\r\n 00000002: DD  [partial instruction]\r\n"[..],
        ),
        (
            CpuProfile::AMD_PICKER,
            b" 00000000: DF C3  db 0xdf, 0xc3 ; AMD reserved x87\r\n 00000002: DD  [partial instruction]\r\n",
        ),
    ] {
        editor
            .dispatch(Command::SetCpuProfile(Some(profile)))
            .unwrap();
        // A new destination each time; an existing file needs confirmation.
        let output = directory.path().join(format!("{profile}.txt"));
        let mut operation = BlockExport::begin_with_format(
            editor.document(),
            range(0, 3),
            &output,
            absolute(0),
            false,
            ExportFormat::PrintCode,
        )
        .unwrap()
        .unwrap();
        while !operation.is_staged() {
            operation.step_with_editor(&mut editor).unwrap();
        }
        operation.publish(editor.document()).unwrap();
        assert_eq!(fs::read(&output).unwrap(), expected, "{profile}");
    }
    assert_eq!(fs::read(&source).unwrap(), original);
    assert!(!editor.document().is_dirty());
}

#[test]
fn sixteen_mib_fill_and_raw_export_stream_exact_pending_and_saved_bytes() {
    use std::io::{Read, Write};

    use hiewbie::file::save_document;
    use hiewbie_core::{BlockFillProgress, BlockPattern, Command, Editor};

    const SPAN: usize = 16 * 1024 * 1024;
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("fill.bin");
    let output = directory.path().join("raw.bin");
    let mut file = fs::File::create(&source).unwrap();
    let mut buffer = vec![0xAA; MAX_READ_BYTES];
    file.write_all(b"head").unwrap();
    for _ in 0..SPAN / buffer.len() {
        file.write_all(&buffer).unwrap();
    }
    file.write_all(b"tail").unwrap();
    drop(file);
    let original_time = fs::metadata(&source).unwrap().modified().unwrap();
    let source_range = range(4, SPAN as u64);
    let mut editor = Editor::new(Document::new(FileSource::open(&source).unwrap()), false);
    editor
        .dispatch(Command::SelectFileBlock(source_range))
        .unwrap();
    let pattern = BlockPattern::new(b"XYZ").unwrap();
    editor.dispatch(Command::FillBlock(pattern)).unwrap();
    assert!(matches!(
        editor.advance_block_fill().unwrap(),
        BlockFillProgress::Checking { checked, .. } if checked == MAX_READ_BYTES as u64
    ));
    editor.cancel_block_fill();
    assert!(!editor.document().is_dirty());

    editor.dispatch(Command::FillBlock(pattern)).unwrap();
    let mut checked_before = 0;
    while let BlockFillProgress::Checking { checked, total } = editor.advance_block_fill().unwrap()
    {
        assert_eq!(total, SPAN as u64);
        assert!(checked - checked_before <= MAX_READ_BYTES as u64);
        assert!(!editor.document().is_dirty());
        checked_before = checked;
    }
    assert!(editor.document().is_dirty());
    editor.dispatch(Command::Undo).unwrap();
    assert!(!editor.document().is_dirty());
    editor.dispatch(Command::Redo).unwrap();
    assert!(editor.document().is_dirty());

    let mut canceled =
        BlockExport::begin(editor.document(), source_range, &output, absolute(0), false)
            .unwrap()
            .unwrap();
    canceled.step(editor.document_mut()).unwrap();
    drop(canceled);
    assert!(!output.exists());

    let mut export =
        BlockExport::begin(editor.document(), source_range, &output, absolute(0), false)
            .unwrap()
            .unwrap();
    while !export.is_staged() {
        let before = export.progress().0;
        export.step(editor.document_mut()).unwrap();
        assert!(export.progress().0 - before <= MAX_READ_BYTES as u64);
        assert!(!output.exists());
    }
    assert_eq!(export.publish(editor.document()).unwrap(), SPAN as u64);
    assert_eq!(
        fs::metadata(&source).unwrap().modified().unwrap(),
        original_time
    );
    let mut original = fs::File::open(&source).unwrap();
    let mut guard = [0; 4];
    original.read_exact(&mut guard).unwrap();
    assert_eq!(&guard, b"head");
    for _ in 0..SPAN / buffer.len() {
        original.read_exact(&mut buffer).unwrap();
        assert!(buffer.iter().all(|&byte| byte == 0xAA));
    }
    original.read_exact(&mut guard).unwrap();
    assert_eq!(&guard, b"tail");
    drop(original);

    let replacement = save_document(editor.document_mut()).unwrap();
    editor.document_mut().rebase(replacement);
    let mut saved = fs::File::open(&source).unwrap();
    let mut raw = fs::File::open(&output).unwrap();
    let mut comparison = vec![0; buffer.len()];
    saved.read_exact(&mut guard).unwrap();
    assert_eq!(&guard, b"head");
    for chunk in 0..SPAN / buffer.len() {
        raw.read_exact(&mut buffer).unwrap();
        saved.read_exact(&mut comparison).unwrap();
        assert_eq!(buffer, comparison);
        let base = chunk * buffer.len();
        assert!(
            buffer
                .iter()
                .enumerate()
                .all(|(i, &byte)| byte == b"XYZ"[(base + i) % 3])
        );
    }
    saved.read_exact(&mut guard).unwrap();
    assert_eq!(&guard, b"tail");
    assert_eq!(saved.read(&mut guard).unwrap(), 0);
    assert_eq!(raw.read(&mut guard).unwrap(), 0);
    assert!(!editor.document().is_dirty());
}
