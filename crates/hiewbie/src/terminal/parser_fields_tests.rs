//! The fields that a `.ksy` description finds, in the resident view (#254).

use super::*;
use hiewbie_core::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};

const KSY: &[u8] = include_bytes!("../../../../plugins/ksy/ksy.hxe");
const DESCRIPTION: &str = include_str!("../../../../plugins/ksy/tests/parcel.ksy");
const PARCEL: &[u8] = include_bytes!("../../../../plugins/ksy/tests/parcel.bin");

struct Opened {
    _directory: tempfile::TempDir,
    app: Ui<MemorySource>,
}

/// The editor with the fields of `bytes`, whose format begins at `start`.
fn opened(bytes: &[u8], cursor: u64, start: usize) -> Opened {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("ksy.hxe"), KSY).unwrap();
    let description = directory.path().join("parcel.ksy");
    std::fs::write(&description, DESCRIPTION).unwrap();
    let mut app = ui(bytes);
    app.extension_directory = Some(directory.path().to_owned());
    app.dispatch(Command::Goto(FileOffset::new(cursor)));
    index_command(&mut app, "extension.ksy.open");
    app.paste(description.to_str().unwrap());
    key(&mut app, KeyCode::Tab);
    for _ in 0..start {
        key(&mut app, KeyCode::Right);
    }
    key(&mut app, KeyCode::Enter);
    assert!(app.run_pending_extension(), "{}", screen(&mut app, 120, 40));
    Opened {
        _directory: directory,
        app,
    }
}

/// The path and the value of the selected field.
fn selected(app: &Ui<MemorySource>) -> (String, String) {
    let field = app.extension_resident.as_ref().unwrap().selected_field();
    let field = field.expect("a field is selected");
    (field.path.clone(), field.value.clone())
}

fn update(app: &mut Ui<MemorySource>) {
    app.fit_extension_view(Rect::new(0, 0, 120, 25));
    app.schedule_resident_extension();
    assert!(app.run_pending_extension());
}

fn go(app: &mut Ui<MemorySource>, offset: u64) -> String {
    app.dispatch(Command::Goto(FileOffset::new(offset)));
    update(app);
    selected(app).0
}

#[test]
fn a_field_goes_to_its_bytes_and_a_byte_to_its_field() {
    let mut opened = opened(PARCEL, 0x14, 0);
    let app = &mut opened.app;
    // The view opens at the innermost field with the cursor.
    assert_eq!(
        selected(app),
        ("items[0].body.text".into(), "\"hi\"".into())
    );
    let shown = screen(app, 120, 40);
    assert!(shown.contains("text = \"hi\""), "{shown}");

    // From a field to its bytes.
    for _ in 0..4 {
        key(app, KeyCode::Down);
    }
    assert_eq!(selected(app).0, "items[1].len");
    key(app, KeyCode::Enter);
    assert_eq!(app.editor.cursor().get(), 0x17);
    // From bytes to their field.
    update(app);
    for (offset, path) in [
        (0, "magic"),
        (3, "magic"),
        (0x10, "items[0].body.signed"),
        // Two fields have this byte, and the shorter one is shown.
        (0x12, "first_text"),
        (0x1B, "items[1].body"),
        (0x24, "down[3]"),
    ] {
        assert_eq!(go(app, offset), path, "{offset:X}");
    }
    // The last byte of the file belongs to no field: the last one stays.
    assert_eq!(go(app, 0x25), "down[3]");
}

#[test]
fn an_edit_and_its_undo_read_the_fields_again_and_keep_other_marks() {
    let mut opened = opened(PARCEL, 8, 0);
    let app = &mut opened.app;
    key(app, KeyCode::Esc);
    app.dispatch(Command::SetAnnotationText {
        id: None,
        domain: AnnotationDomain::File,
        kind: TextAnnotation::Comment,
        text: AnnotationText::new("my note").unwrap(),
    });
    let notes = app.editor.annotations().clone();
    assert_eq!(selected(app), ("number".into(), "4660 (0x1234)".into()));

    app.editor.dispatch(Command::BeginEdit).unwrap();
    app.editor.dispatch(Command::WriteByte(0x56)).unwrap();
    update(app);
    let number = |app: &Ui<MemorySource>| {
        let resident = app.extension_resident.as_ref().unwrap();
        resident.field("number").unwrap().value.clone()
    };
    assert_eq!(number(app), "22068 (0x5634)");
    app.editor.dispatch(Command::Undo).unwrap();
    update(app);
    assert_eq!(number(app), "4660 (0x1234)");

    // An edit that breaks the format leaves the fields before it, and says so.
    app.dispatch(Command::Goto(FileOffset::new(0xD)));
    app.editor.dispatch(Command::WriteByte(0xFF)).unwrap();
    update(app);
    let shown = screen(app, 160, 40);
    assert!(
        shown.contains("║ Incomplete: items[0].body: needs 255 bytes at F")
            && shown.contains("═ 16 rows ═"),
        "{shown}"
    );
    let resident = app.extension_resident.as_ref().unwrap();
    assert!(resident.field("number").is_some());
    assert!(resident.field("items[1]").is_none());
    assert_eq!(*app.editor.annotations(), notes);
}

#[test]
fn a_format_can_begin_at_the_cursor() {
    let mut bytes = vec![0xCC; 0x30];
    bytes.extend(PARCEL);
    let mut opened = opened(&bytes, 0x30, 1);
    let app = &mut opened.app;
    assert_eq!(selected(app).0, "magic");
    // The place of the format stays when the cursor moves.
    assert_eq!(go(app, 0x38), "number");
    assert_eq!(go(app, 0x30 + 0x1B), "items[1].body");
    key(app, KeyCode::Enter);
    assert_eq!(app.editor.cursor().get(), 0x30 + 0x19);
}
