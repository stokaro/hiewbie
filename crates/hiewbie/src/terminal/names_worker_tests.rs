//! F12, Shift+F12 and F5 read the symbol tables on the worker, as F8 does.

use super::*;
use hiewbie_core::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};

/// A library as the terminal opens it at its export `Alpha`, with the first
/// analysis done.
fn opened() -> Ui<MemorySource> {
    let image = super::code_names::named_dll(false, &[0xc3], ["Alpha", "B", "C", "D", "E", "F"]);
    let editor = Editor::new(Document::new(MemorySource::new(image)), false);
    let mut app = Ui::new_deferred(editor, "names.dll".into());
    app.analysis_preparation = None;
    prepare(&mut app, false);
    app.dispatch(Command::SetMode(ViewMode::Code));
    app.dispatch(Command::Goto(FileOffset::new(0x280)));
    let _ = screen(&mut app, 80, 25);
    app
}

fn prepare(app: &mut Ui<MemorySource>, include_symbols: bool) {
    let running = std::sync::atomic::AtomicBool::new(false);
    let prepared = app.editor.prepare_analysis(include_symbols, &running);
    app.editor.apply_analysis(prepared.unwrap()).unwrap();
}

/// What the main loop does with the names that `waiting` needs.
fn finish(app: &mut Ui<MemorySource>, waiting: NamesFor) {
    assert_eq!(
        app.analysis_preparation.take(),
        Some(AnalysisPreparation::Names(waiting))
    );
    assert!(app.editor.analysis_preparation_needed(true));
    prepare(app, true);
    app.complete_names_preparation(waiting);
}

fn shift_f12(app: &mut Ui<MemorySource>) {
    let _ = app.key(KeyEvent::new(KeyCode::F(12), KeyModifiers::SHIFT));
}

fn give_name(app: &mut Ui<MemorySource>, name: &str) {
    app.dispatch_checked(Command::SetAnnotationText {
        kind: TextAnnotation::Name,
        domain: AnnotationDomain::File,
        text: AnnotationText::new(name).unwrap(),
        id: None,
    })
    .unwrap();
}

#[test]
fn the_name_window_opens_after_the_symbols_are_read() {
    let mut app = opened();
    shift_f12(&mut app);
    assert!(app.dialog.is_none());
    finish(&mut app, NamesFor::Name);
    let text = screen(&mut app, 80, 25);
    assert!(text.contains("Export: Alpha"), "{text}");
    key(&mut app, KeyCode::Esc);
    // The tables of this revision are there.
    shift_f12(&mut app);
    assert!(app.analysis_preparation.is_none());
    assert!(app.dialog.is_some());
}

#[test]
fn the_list_of_names_reads_symbols_only_for_named_places() {
    let mut app = opened();
    key(&mut app, KeyCode::F(12));
    assert!(app.analysis_preparation.is_none());
    assert!(matches!(app.dialog, Some(Dialog::Annotations(_))));
    let _ = screen(&mut app, 80, 25);
    assert!(app.editor.analysis_preparation_needed(true));
    // A key of the list can bring names.
    give_name(&mut app, "mine");
    app.prepare_open_names();
    finish(&mut app, NamesFor::OpenList);
    assert!(matches!(app.dialog, Some(Dialog::Annotations(_))));

    let mut app = opened();
    give_name(&mut app, "mine");
    key(&mut app, KeyCode::F(12));
    assert!(app.dialog.is_none());
    finish(&mut app, NamesFor::List);
    assert!(screen(&mut app, 80, 25).contains("mine"));
}

#[test]
fn a_canceled_read_leaves_the_open_list_without_names_of_the_file() {
    let mut app = opened();
    key(&mut app, KeyCode::F(12));
    give_name(&mut app, "mine");
    app.analysis_canceled_generation = Some(app.editor.document().generation());
    app.prepare_open_names();
    assert!(app.analysis_preparation.is_none());
    assert!(screen(&mut app, 80, 25).contains("mine"));
    assert!(app.editor.analysis_preparation_needed(true));
}

#[test]
fn goto_reads_symbols_for_a_name_and_not_for_an_address() {
    let mut app = opened();
    for entry in ["10", ".401000", "FFFF0000"] {
        key(&mut app, KeyCode::F(5));
        control(&mut app, KeyCode::Char('u'));
        app.paste(entry);
        key(&mut app, KeyCode::Enter);
        assert!(app.analysis_preparation.is_none(), "{entry}");
    }
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Esc);
    let before = app.editor.cursor();
    key(&mut app, KeyCode::F(5));
    control(&mut app, KeyCode::Char('u'));
    app.paste("Alpha");
    key(&mut app, KeyCode::Enter);
    // The field stays while the worker reads, and after Esc.
    assert!(matches!(&app.dialog, Some(Dialog::Input(prompt)) if prompt.input.text() == "Alpha"));
    assert_eq!(app.editor.cursor(), before);
    finish(&mut app, NamesFor::Goto);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor().get(), 0x280);
}
