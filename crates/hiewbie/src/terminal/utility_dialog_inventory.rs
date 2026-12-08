use super::observe;
use super::*;
use hiewbie_core::ReferenceScope;
use hiewbie_core::annotations::name_transfer::{NameFormat, parse};
use hiewbie_core::annotations::{
    AnnotationDialog, AnnotationDomain, AnnotationText, TextAnnotation,
};

pub(super) fn record(output: &mut String) {
    names(output);
    macros(output);
    exports(output);
    references(output);
}

fn names(output: &mut String) {
    let mut app = ui(b"ABCD");
    key(&mut app, KeyCode::F(12));
    assert!(
        observe(output, &mut app, "Names with no entries", "H22", 1).contains("Names and comments")
    );
    key(&mut app, KeyCode::Esc);
    app.dispatch(Command::OpenAnnotations(AnnotationDialog::Text(
        TextAnnotation::Name,
    )));
    assert!(observe(output, &mut app, "New name", "H22", 1).contains("File offset"));
    key(&mut app, KeyCode::Esc);
    app.dispatch(Command::SetAnnotationText {
        kind: TextAnnotation::Name,
        domain: AnnotationDomain::File,
        text: AnnotationText::new("entry").unwrap(),
        id: None,
    });
    key(&mut app, KeyCode::F(12));
    assert!(observe(output, &mut app, "Names with a selected name", "H22", 1).contains("entry"));
    app.update_held_modifiers(KeyModifiers::SHIFT, true);
    assert!(observe(output, &mut app, "Names with Shift held", "H22", 1).contains("12Export"));
    app.update_held_modifiers(KeyModifiers::NONE, false);
    key(&mut app, KeyCode::F(5));
    assert!(observe(output, &mut app, "Edit existing name", "H22", 1).contains("entry"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(12));
    assert!(
        observe(output, &mut app, "Names import path", "H10, H22", 1).contains("Import HIEW names")
    );

    let data = app.editor.export_names(NameFormat::Namet).unwrap();
    let preview = app
        .editor
        .preview_name_transfer(parse(&data, NameFormat::Namet).unwrap())
        .unwrap();
    let Some(Dialog::NameTransfer(panel)) = app.dialog.as_mut() else {
        panic!("expected a Names import prompt");
    };
    panel.reviewed(preview);
    let review = observe(output, &mut app, "Names import review", "H22", 1);
    assert!(
        review.contains("1 records") && review.contains("Replac"),
        "{review}"
    );
    key(&mut app, KeyCode::Esc);
    app.key(KeyEvent::new(KeyCode::F(12), KeyModifiers::SHIFT));
    assert!(
        observe(output, &mut app, "Names export path", "H10, H22", 1).contains("Export HIEW names")
    );
}

fn macros(output: &mut String) {
    let mut app = ui(b"ABCD");
    control(&mut app, KeyCode::Char('-'));
    let empty = observe(
        output,
        &mut app,
        "Macro manager with no recording",
        "H24",
        0,
    );
    assert!(empty.contains("No macro loaded") && empty.contains("F1 Help"));
    key(&mut app, KeyCode::Char('l'));
    assert!(
        observe(output, &mut app, "Macro load path", "H10, H24", 0)
            .contains("Load a recording from")
    );
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Char('r'));
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Right);
    app.toggle_recording();
    control(&mut app, KeyCode::Char('-'));
    assert!(
        observe(output, &mut app, "Macro manager with a recording", "H24", 0)
            .contains("2 commands ready")
    );
    key(&mut app, KeyCode::Char('i'));
    assert!(observe(output, &mut app, "Macro step list", "H24", 0).contains("X Delete step"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Char('n'));
    assert!(observe(output, &mut app, "Macro rename", "H10, H24", 0).contains("Rename macro"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Char('s'));
    assert!(
        observe(output, &mut app, "Macro save path", "H10, H24", 0)
            .contains("Save new recording as")
    );
}

fn exports(output: &mut String) {
    let mut app = ui(b"ABCD");
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    let frame = terminal.draw(|frame| app.render(frame)).unwrap();
    app.screen_export = Some(ScreenPrompt::new(
        screen_export::snapshot(frame.buffer).unwrap(),
    ));
    let draft = observe(output, &mut app, "Screen export in HIEW format", "H24", 1);
    assert!(draft.contains("Save screen (HIEW)"));
    key(&mut app, KeyCode::F(2));
    assert!(
        observe(output, &mut app, "Screen export in UTF-8", "H24", 1)
            .contains("Save full screen (UTF-8)")
    );
    app.screen_history.remember("screen.txt".into());
    key(&mut app, KeyCode::PageDown);
    assert!(
        observe(
            output,
            &mut app,
            "Screen export path history",
            "H10, H24",
            1
        )
        .contains("History")
    );
    key(&mut app, KeyCode::Enter);

    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let path = directory.path().join("screen.txt");
    std::fs::write(&source, b"ABCD").unwrap();
    std::fs::write(&path, b"previous screen").unwrap();
    let destination =
        ScreenDestination::prepare(&FileSource::open(source).unwrap(), &path).unwrap();
    assert!(destination.requires_confirmation());
    app.screen_export
        .as_mut()
        .unwrap()
        .confirm_destination(destination);
    assert!(
        observe(
            output,
            &mut app,
            "Screen export replace confirmation",
            "H24",
            1
        )
        .contains("Y replaces")
    );
    key(&mut app, KeyCode::Esc);
    assert_eq!(std::fs::read(path).unwrap(), b"previous screen");

    key(&mut app, KeyCode::F(3));
    type_text(&mut app, "90");
    app.open_patches();
    assert!(observe(output, &mut app, "Pending patch review", "H03, H13", 1).contains("2Export"));
    app.update_held_modifiers(KeyModifiers::SHIFT, true);
    assert!(
        observe(
            output,
            &mut app,
            "Pending patch review with Shift held",
            "H03, H13",
            1
        )
        .contains("2Export")
    );
    app.update_held_modifiers(KeyModifiers::NONE, false);
    key(&mut app, KeyCode::F(2));
    assert!(observe(output, &mut app, "Patch export path", "H10, H13", 1).contains("Export patch"));
    app.confirm_patch_output();
    assert!(
        observe(
            output,
            &mut app,
            "Patch export replace confirmation",
            "H13",
            1
        )
        .contains("Y replaces")
    );
}

fn references(output: &mut String) {
    let data = b"\xEB\x06abcdef\xC3";
    let mut app = ui(data);
    app.dispatch(Command::Goto(FileOffset::new(8)));
    app.dispatch(Command::OpenReferenceList {
        scope: Some(ReferenceScope::Image),
        raw_pointers: None,
    });
    assert!(
        observe(output, &mut app, "Reference list while scanning", "H18", 1).contains("Scanning")
    );
    assert!(app.scanning_reference_list());
    control(&mut app, KeyCode::Char('g'));
    assert!(!app.scanning_reference_list());
    assert!(
        observe(
            output,
            &mut app,
            "Reference list Help while scan is paused",
            "H18",
            0
        )
        .contains("[Reference results]")
    );
    key(&mut app, KeyCode::Esc);
    assert!(app.scanning_reference_list());
    for _ in 0..data.len() {
        if app.editor.step_reference_list(4096).unwrap()
            == hiewbie_core::ReferenceListProgress::Complete
        {
            break;
        }
    }
    let results = observe(output, &mut app, "Reference list with a match", "H18", 1);
    assert!(
        results.contains("1 hits") && results.contains("EB06"),
        "{results}"
    );
}
