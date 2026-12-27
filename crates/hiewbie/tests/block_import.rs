use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use hiewbie::file::{BlockImport, FileSource, ImportBudget, ImportMode, save_document};
use hiewbie_core::{
    BlockPlacement, ByteSource, Command, Document, Editor, FileOffset, MAX_READ_BYTES,
};

fn offset(value: u64) -> FileOffset {
    FileOffset::new(value)
}

fn logical(editor: &mut Editor<FileSource>, offset: u64, len: usize) -> Vec<u8> {
    let mut bytes = vec![0; len];
    let mut at = offset;
    for part in bytes.chunks_mut(MAX_READ_BYTES) {
        let read = editor
            .document_mut()
            .read_at(FileOffset::new(at), part)
            .unwrap();
        assert_eq!(read, part.len());
        at += read as u64;
    }
    bytes
}

#[test]
fn sixteen_mib_import_is_bounded_reversible_and_persists_from_the_snapshot() {
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("destination.bin");
    let source = directory.path().join("source.bin");
    fs::write(&destination, b"headtail").unwrap();
    let chunk: Vec<_> = (0..MAX_READ_BYTES)
        .map(|index| (index / 259) as u8)
        .collect();
    let limit = 16 * 1024 * 1024;
    let mut file = File::create(&source).unwrap();
    for _ in 0..limit / chunk.len() {
        file.write_all(&chunk).unwrap();
    }
    drop(file);
    let mut editor = Editor::new(
        Document::new(FileSource::open(&destination).unwrap()),
        false,
    );
    editor.dispatch(Command::Goto(offset(4))).unwrap();
    let budget = ImportBudget::default();
    for publish in [false, true] {
        let mut operation =
            BlockImport::prepare(&editor, &source, offset(0), None, BlockPlacement::Insert)
                .unwrap();
        assert_eq!(operation.source_range().len, limit as u64);
        operation.start(&budget).unwrap();
        while operation.copied() < limit as u64 {
            let before = operation.copied();
            assert!(!operation.step(&mut editor).unwrap());
            assert!(operation.copied() - before <= MAX_READ_BYTES as u64);
            assert!(!editor.document().is_dirty());
        }
        assert_eq!(fs::read(&destination).unwrap(), b"headtail");
        if publish {
            assert!(operation.step(&mut editor).unwrap());
        }
    }
    assert!(editor.is_editing());
    assert!(editor.document().patches().unwrap().is_empty());
    assert_eq!(editor.document().len(), limit as u64 + 8);
    assert_eq!(
        logical(&mut editor, 4 + MAX_READ_BYTES as u64 - 2, 4),
        [
            chunk[MAX_READ_BYTES - 2],
            chunk[MAX_READ_BYTES - 1],
            chunk[0],
            chunk[1]
        ]
    );
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(&mut editor, 0, 8), b"headtail");
    assert!(!editor.document().is_dirty());
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(editor.document().len(), limit as u64 + 8);

    fs::write(&source, b"source changed after import").unwrap();
    let saved = save_document(editor.document_mut()).unwrap();
    assert_eq!(saved.len(), limit as u64 + 8);
    editor.complete_save(saved);
    let mut output = File::open(&destination).unwrap();
    let mut edge = [0; 4];
    output.read_exact(&mut edge).unwrap();
    assert_eq!(&edge, b"head");
    let mut actual = vec![0; chunk.len()];
    for _ in 0..limit / chunk.len() {
        output.read_exact(&mut actual).unwrap();
        assert_eq!(actual, chunk);
    }
    output.read_exact(&mut edge).unwrap();
    assert_eq!(&edge, b"tail");
    assert_eq!(output.read(&mut edge).unwrap(), 0);
    assert_eq!(fs::read(source).unwrap(), b"source changed after import");
}

/// Import `range` of `source` at the cursor with XOR.
fn import_xor(editor: &mut Editor<FileSource>, source: &Path, start: u64, len: Option<u64>) {
    let mut operation =
        BlockImport::prepare(editor, source, offset(start), len, ImportMode::Xor).unwrap();
    operation.start(&ImportBudget::default()).unwrap();
    while !operation.step(editor).unwrap() {
        assert!(!operation.is_staged() || operation.copied() == operation.source_range().len);
    }
}

#[test]
fn an_import_with_xor_combines_the_bytes_and_a_second_one_restores_them() {
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("destination.bin");
    let source = directory.path().join("source.bin");
    let len = MAX_READ_BYTES + 777;
    let original: Vec<u8> = (0..len + 9).map(|at| (at * 7 + at / 251) as u8).collect();
    let key: Vec<u8> = (0..len + 5).map(|at| (at * 13 + at / 257) as u8).collect();
    fs::write(&destination, &original).unwrap();
    fs::write(&source, &key).unwrap();
    let mut editor = Editor::new(
        Document::new(FileSource::open(&destination).unwrap()),
        false,
    );
    editor.dispatch(Command::Goto(offset(4))).unwrap();
    // Three bytes of the source stay out, and so do four and five of the file.
    import_xor(&mut editor, &source, 3, Some(len as u64));
    let mut expected = original.clone();
    for (at, byte) in expected[4..4 + len].iter_mut().enumerate() {
        *byte ^= key[3 + at];
    }
    assert_eq!(logical(&mut editor, 0, original.len()), expected);
    assert_eq!(editor.document().len(), original.len() as u64);

    editor.dispatch(Command::Undo).unwrap();
    assert!(!editor.document().is_dirty());
    assert_eq!(logical(&mut editor, 0, original.len()), original);
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(logical(&mut editor, 0, original.len()), expected);
    let saved = save_document(editor.document_mut()).unwrap();
    editor.complete_save(saved);
    assert_eq!(fs::read(&destination).unwrap(), expected);

    // The second time restores the bytes.
    editor.dispatch(Command::Goto(offset(4))).unwrap();
    import_xor(&mut editor, &source, 3, Some(len as u64));
    assert_eq!(logical(&mut editor, 0, original.len()), original);
    assert_eq!(fs::read(&source).unwrap(), key);
}

#[test]
fn an_import_with_xor_refuses_a_range_past_the_end_and_a_changed_document() {
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("destination.bin");
    let source = directory.path().join("source.bin");
    fs::write(&destination, b"abcd").unwrap();
    fs::write(&source, b"\x01\x02\x03\x04\x05").unwrap();
    let mut editor = Editor::new(
        Document::new(FileSource::open(&destination).unwrap()),
        false,
    );
    let prepare = |editor: &Editor<FileSource>, len| {
        BlockImport::prepare(editor, &source, offset(0), len, ImportMode::Xor)
    };
    // The source is one byte longer, and nothing of it is dropped.
    assert!(prepare(&editor, None).is_err());
    assert!(prepare(&editor, Some(0)).is_err());
    assert!(prepare(&editor, Some(4)).is_ok());
    editor.dispatch(Command::Goto(offset(1))).unwrap();
    assert!(prepare(&editor, Some(4)).is_err());

    let mut operation = prepare(&editor, Some(3)).unwrap();
    operation.start(&ImportBudget::default()).unwrap();
    operation.stage_step(&mut editor).unwrap();
    editor.document_mut().overwrite(offset(1), b"Z").unwrap();
    assert!(operation.apply(&mut editor).is_err());
    assert_eq!(logical(&mut editor, 0, 4), b"aZcd");
}

#[test]
fn import_alias_bounds_late_cancellation_and_source_change_do_not_publish_edits() {
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("destination.bin");
    let source = directory.path().join("source.bin");
    let alias = directory.path().join("alias.bin");
    fs::write(&destination, b"abcd").unwrap();
    fs::write(&source, b"XYdef").unwrap();
    fs::hard_link(&destination, &alias).unwrap();
    let mut editor = Editor::new(
        Document::new(FileSource::open(&destination).unwrap()),
        false,
    );
    let budget = ImportBudget::default();
    let prepare = |editor: &Editor<FileSource>| {
        BlockImport::prepare(
            editor,
            &source,
            offset(1),
            Some(3),
            BlockPlacement::Overwrite,
        )
        .unwrap()
    };
    assert!(
        BlockImport::prepare(&editor, &alias, offset(0), None, BlockPlacement::Overwrite).is_err()
    );
    assert!(
        BlockImport::prepare(
            &editor,
            &source,
            offset(4),
            Some(2),
            BlockPlacement::Overwrite
        )
        .is_err()
    );
    assert!(
        BlockImport::prepare(&editor, &source, offset(0), None, BlockPlacement::Overwrite).is_err()
    );
    assert!(
        BlockImport::prepare(
            &editor,
            &source,
            offset(0),
            Some(0),
            BlockPlacement::Overwrite
        )
        .is_err()
    );
    editor.dispatch(Command::Goto(offset(1))).unwrap();
    let mut canceled = prepare(&editor);
    canceled.start(&budget).unwrap();
    assert!(!canceled.step(&mut editor).unwrap());
    assert_eq!(canceled.copied(), 3);
    drop(canceled);
    assert!(!editor.document().is_dirty());

    let mut changed = prepare(&editor);
    changed.start(&budget).unwrap();
    assert!(!changed.step(&mut editor).unwrap());
    fs::write(&source, b"changed concurrently").unwrap();
    assert!(changed.step(&mut editor).is_err());
    assert_eq!(logical(&mut editor, 0, 4), b"abcd");
    assert!(!editor.is_editing());
    assert_eq!(editor.document().generation(), 0);
    assert_eq!(editor.cursor(), offset(1));

    fs::write(&source, b"XYdef").unwrap();
    let other = directory.path().join("other.bin");
    fs::write(&other, b"abcd").unwrap();
    let mut replacement = Editor::new(Document::new(FileSource::open(other).unwrap()), false);
    replacement.dispatch(Command::Goto(offset(1))).unwrap();
    let mut stale = prepare(&editor);
    stale.start(&budget).unwrap();
    assert!(!stale.step(&mut editor).unwrap());
    assert!(stale.step(&mut replacement).is_err());
    assert!(!replacement.document().is_dirty());
    assert_eq!(logical(&mut replacement, 0, 4), b"abcd");
}

#[test]
fn saving_an_import_after_destination_change_preserves_both_effects() {
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("destination.bin");
    let source = directory.path().join("source.bin");
    fs::write(&destination, b"abcd").unwrap();
    fs::write(&source, b"Q").unwrap();
    let mut editor = Editor::new(
        Document::new(FileSource::open(&destination).unwrap()),
        false,
    );
    let mut operation =
        BlockImport::prepare(&editor, &source, offset(0), None, BlockPlacement::Insert).unwrap();
    operation.start(&ImportBudget::default()).unwrap();
    assert!(!operation.step(&mut editor).unwrap());
    assert!(operation.step(&mut editor).unwrap());
    fs::write(&destination, b"changed destination").unwrap();
    let generation = editor.document().generation();
    assert!(save_document(editor.document_mut()).is_err());
    assert_eq!(fs::read(destination).unwrap(), b"changed destination");
    assert_eq!(fs::read(source).unwrap(), b"Q");
    assert!(editor.document().is_dirty());
    assert!(editor.is_editing());
    assert_eq!(editor.document().generation(), generation);
    assert_eq!(logical(&mut editor, 0, 1), b"Q");
}

#[test]
fn prepared_import_adopts_only_the_checked_document_revision() {
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("destination.bin");
    let other = directory.path().join("other.bin");
    let source = directory.path().join("source.bin");
    fs::write(&destination, b"AB").unwrap();
    fs::write(&other, b"EF").unwrap();
    fs::write(&source, b"CD").unwrap();
    let mut editor = Editor::new(
        Document::new(FileSource::open(&destination).unwrap()),
        false,
    );
    let mut unrelated = Editor::new(Document::new(FileSource::open(&other).unwrap()), false);
    assert_eq!(
        editor.document().generation(),
        unrelated.document().generation()
    );

    let budget = ImportBudget::default();
    for replace_editor in [true, false] {
        let mut operation =
            BlockImport::prepare(&editor, &source, offset(0), None, BlockPlacement::Insert)
                .unwrap();
        operation.start(&budget).unwrap();
        while !operation.is_staged() {
            operation.stage_step(&mut editor).unwrap();
        }
        let snapshot = operation.prepare_apply(&editor).unwrap();
        assert_eq!(snapshot.imported_bytes(), 2);
        if replace_editor {
            assert!(snapshot.apply(&mut unrelated).is_err());
            assert!(!unrelated.document().is_dirty());
            assert_eq!(logical(&mut unrelated, 0, 2), b"EF");
        } else {
            snapshot.apply(&mut editor).unwrap();
        }
    }
    assert_eq!(logical(&mut editor, 0, 4), b"CDAB");
    assert_eq!(fs::read(destination).unwrap(), b"AB");
}

#[test]
fn previous_block_retains_exact_range_and_rejects_replaced_sources_and_aliases() {
    use hiewbie::file::PreviousBlockSource;
    use hiewbie_core::formats::FileRange;

    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("prior.bin");
    let alias = directory.path().join("alias.bin");
    let destination = directory.path().join("current.bin");
    fs::write(&source, b"wXYZt").unwrap();
    fs::hard_link(&source, &alias).unwrap();
    fs::write(&destination, b"abcd").unwrap();
    let old_visit = FileSource::open(&source).unwrap();
    let range = FileRange {
        offset: offset(1),
        len: 3,
    };
    let previous = PreviousBlockSource::capture(&old_visit, range).unwrap();
    drop(old_visit);

    let for_path =
        |path, read_only| Editor::new(Document::new(FileSource::open(path).unwrap()), read_only);
    let alias_editor = for_path(&alias, false);
    assert!(matches!(
        BlockImport::prepare_previous(&alias_editor, &previous, BlockPlacement::Insert),
        Err(hiewbie::file::SaveError::Unsupported(_))
    ));
    let read_only = for_path(&destination, true);
    assert!(matches!(
        BlockImport::prepare_previous(&read_only, &previous, BlockPlacement::Insert),
        Err(hiewbie::file::SaveError::Document(
            hiewbie_core::Error::ReadOnly
        ))
    ));
    let mut editor = for_path(&destination, false);
    editor.dispatch(Command::Goto(offset(2))).unwrap();
    let budget = ImportBudget::default();
    let mut operation =
        BlockImport::prepare_previous(&editor, &previous, BlockPlacement::Insert).unwrap();
    assert_eq!(operation.source_range(), range);
    assert_eq!(operation.source_len(), 5);
    assert_eq!(operation.destination(), offset(2));
    operation.start(&budget).unwrap();
    while !operation.step(&mut editor).unwrap() {}
    assert_eq!(logical(&mut editor, 0, 7), b"abXYZcd");
    assert_eq!(fs::read(&destination).unwrap(), b"abcd");
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(logical(&mut editor, 0, 4), b"abcd");
    assert!(!editor.document().is_dirty());

    let mut editor = for_path(&destination, false);
    editor.dispatch(Command::Goto(offset(2))).unwrap();
    let mut raced =
        BlockImport::prepare_previous(&editor, &previous, BlockPlacement::Insert).unwrap();
    raced.start(&budget).unwrap();
    assert!(!raced.step(&mut editor).unwrap());
    fs::rename(&source, directory.path().join("old.bin")).unwrap();
    fs::write(&source, b"pABCq").unwrap();
    assert!(raced.step(&mut editor).is_err());
    assert!(BlockImport::prepare_previous(&editor, &previous, BlockPlacement::Insert).is_err());
    assert_eq!(logical(&mut editor, 0, 4), b"abcd");
    assert!(!editor.document().is_dirty());
    assert_eq!(fs::read(&destination).unwrap(), b"abcd");
}
