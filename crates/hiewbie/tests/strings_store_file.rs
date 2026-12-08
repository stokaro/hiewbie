use std::{fs, path::Path};

use hiewbie::file::{FileSource, Publication, SaveError, TextExportDestination};
use hiewbie_core::strings::{HiewStringType, StringEncoding, StringRequest};
use hiewbie_core::{Command, Document, Editor, FileOffset};

fn collect(path: &Path) -> Editor<FileSource> {
    let source = FileSource::open(path).unwrap();
    let mut editor = Editor::new(Document::new(source), false);
    editor
        .start_strings(&StringRequest {
            encoding: StringEncoding::Hiew(HiewStringType::AsciiAndUnicode),
            ..StringRequest::default()
        })
        .unwrap();
    editor
}

#[test]
fn strings_write_preserves_the_pending_edit_and_explicitly_replaces_outputs() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("input.bin");
    let output = directory.path().join("strings.txt");
    let original = b"ABC\0";
    fs::write(&source, original).unwrap();
    fs::write(&output, b"prior output").unwrap();
    let before = fs::metadata(&source).unwrap().modified().unwrap();
    let mut editor = collect(&source);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0), b"X")
        .unwrap();
    editor
        .start_strings(&StringRequest {
            encoding: StringEncoding::Hiew(HiewStringType::AsciiAndUnicode),
            ..StringRequest::default()
        })
        .unwrap();

    let destination = TextExportDestination::prepare(editor.document().source(), &output).unwrap();
    assert!(destination.requires_confirmation());
    assert!(
        destination
            .write_strings_with_publication(&mut editor, false, &Publication::default())
            .is_err()
    );
    assert_eq!(fs::read(&output).unwrap(), b"prior output");

    let destination = TextExportDestination::prepare(editor.document().source(), &output).unwrap();
    let canceled = Publication::default();
    assert!(canceled.cancel());
    assert!(matches!(
        destination.write_strings_with_publication(&mut editor, true, &canceled),
        Err(SaveError::Canceled)
    ));
    assert_eq!(fs::read(&output).unwrap(), b"prior output");

    let destination = TextExportDestination::prepare(editor.document().source(), &output).unwrap();
    assert_eq!(
        destination
            .write_strings_with_publication(&mut editor, true, &Publication::default())
            .unwrap(),
        1
    );
    assert_eq!(fs::read(output).unwrap(), b" 00000000: XBC\x07\r\n");
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(fs::metadata(source).unwrap().modified().unwrap(), before);
    assert!(editor.is_editing());
    assert!(editor.document().is_dirty());
    assert!(editor.strings().is_some());
}

#[test]
fn strings_write_rejects_source_aliases_and_destination_races() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("input.bin");
    let alias = directory.path().join("alias.bin");
    let output = directory.path().join("strings.txt");
    fs::write(&source, b"ABC\0").unwrap();
    fs::hard_link(&source, &alias).unwrap();
    let mut editor = collect(&source);
    for path in [&source, &alias] {
        assert!(TextExportDestination::prepare(editor.document().source(), path).is_err());
    }

    let destination = TextExportDestination::prepare(editor.document().source(), &output).unwrap();
    assert!(!destination.requires_confirmation());
    fs::write(&output, b"created concurrently").unwrap();
    assert!(
        destination
            .write_strings_with_publication(&mut editor, false, &Publication::default())
            .is_err()
    );
    assert_eq!(fs::read(&output).unwrap(), b"created concurrently");

    let destination = TextExportDestination::prepare(editor.document().source(), &output).unwrap();
    fs::write(&output, b"modified after confirmation").unwrap();
    assert!(
        destination
            .write_strings_with_publication(&mut editor, true, &Publication::default())
            .is_err()
    );
    assert_eq!(fs::read(output).unwrap(), b"modified after confirmation");
    assert_eq!(fs::read(source).unwrap(), b"ABC\0");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 3);
}
