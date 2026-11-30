use std::fs::{self, File};
use std::io::{Read, Write};

use hiewbie::file::{BlockImport, FileSource, ImportBudget, save_document};
use hiewbie_core::{
    BlockPlacement, ByteSource, Command, Document, Editor, FileOffset, MAX_READ_BYTES,
};

fn offset(value: u64) -> FileOffset {
    FileOffset::new(value)
}

fn logical(editor: &mut Editor<FileSource>, offset: u64, len: usize) -> Vec<u8> {
    let mut bytes = vec![0; len];
    assert_eq!(
        editor
            .document_mut()
            .read_at(FileOffset::new(offset), &mut bytes)
            .unwrap(),
        len
    );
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
    assert!(editor.document().patches().is_empty());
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
            operation.stage_step(&editor).unwrap();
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
