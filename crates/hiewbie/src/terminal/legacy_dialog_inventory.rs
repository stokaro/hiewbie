use super::*;
use crate::terminal::analysis::AnalysisPage;
use crate::terminal::tests::dialog_inventory::{
    help_binding_index, observe, record_modified_help, select_help_binding,
};

/// Independent walks; each builds its own editor.
pub(in crate::terminal::tests) const LEGACY_WALKS: [fn(&mut String); 5] = [
    dos_overlays,
    dos_com,
    ne_headers,
    linear_headers,
    netware_headers,
];

#[track_caller]
fn assert_page(app: &Ui<MemorySource>, page: AnalysisPage) {
    assert!(
        matches!(&app.dialog, Some(Dialog::Analysis(dialog)) if dialog.page == page),
        "expected the {page:?} analysis page"
    );
}

fn observe_header(output: &mut String, app: &mut Ui<MemorySource>, context: &str) -> String {
    key(app, KeyCode::F(8));
    assert_page(app, AnalysisPage::Overview);
    observe(output, app, context, "H21", 1)
}

fn observe_nested(
    output: &mut String,
    app: &mut Ui<MemorySource>,
    pages: &[(u8, AnalysisPage, &str)],
) {
    for &(slot, page, context) in pages {
        key(app, KeyCode::F(slot));
        assert_page(app, page);
        observe(output, app, context, "H21", 1);
        key(app, KeyCode::Esc);
        assert_page(app, AnalysisPage::Overview);
    }
}

/// F3 draws HIEW 8.63's header list over the window; Escape closes it.
fn observe_list(
    output: &mut String,
    app: &mut Ui<MemorySource>,
    page: AnalysisPage,
    context: &str,
) {
    key(app, KeyCode::F(3));
    assert_page(app, page);
    let frame = observe(output, app, context, "H21", 1);
    assert!(frame.contains("9Update"), "{frame}");
    key(app, KeyCode::Esc);
    assert_page(app, page);
}

/// Hiewbie's window for the explicit DOS COM interpretation (COM-01).
fn dos_com(output: &mut String) {
    let mut app = ui(b"\xb4\x09\xba\x08\x01\xcd\x21\xc3Hello$");
    app.dispatch(Command::SetDosCom(true));
    let frame = observe_header(output, &mut app, "DOS COM program");
    assert!(frame.contains("Entry file offset"), "{frame}");
}

fn dos_overlays(output: &mut String) {
    let image = dos::nested_overlays(false);
    let mut app = ui(&image);
    let root = observe_header(output, &mut app, "DOS header before overlays");
    key(&mut app, KeyCode::F(12));
    let frame = observe(
        output,
        &mut app,
        "DOS header on the first overlay",
        "H21",
        1,
    );
    assert!(frame.contains("at 00000140"));
    key(&mut app, KeyCode::F(12));
    let frame = observe(
        output,
        &mut app,
        "DOS header on the final overlay",
        "H21",
        1,
    );
    assert!(frame.contains("at 000001D0"));

    if cfg!(target_os = "macos") {
        assert!(frame.contains("C-n Prev"));
        control(&mut app, KeyCode::Char('n'));
    } else {
        key(&mut app, KeyCode::F(11));
    }
    assert!(screen(&mut app, 100, 30).contains("at 00000140"));
    key(&mut app, KeyCode::F(11));
    assert_eq!(screen(&mut app, 100, 30), root);

    observe_list(output, &mut app, AnalysisPage::Overview, "DOS header list");
    key(&mut app, KeyCode::F(12));
    observe_list(
        output,
        &mut app,
        AnalysisPage::Overview,
        "DOS header list of the first overlay",
    );
    key(&mut app, KeyCode::F(11));
    key(&mut app, KeyCode::Char('h'));
    assert_page(&app, AnalysisPage::Fields);
    observe(output, &mut app, "DOS header field list", "H21", 1);
    key(&mut app, KeyCode::F(3));
    assert!(
        matches!(&app.dialog, Some(Dialog::Input(input)) if matches!(input.kind, PromptKind::HeaderField))
    );
    assert!(
        observe(output, &mut app, "DOS header field input", "H10, H21", 1)
            .contains("Enter previews; Enter again confirms")
    );

    control(&mut app, KeyCode::Char('g'));
    assert!(screen(&mut app, 100, 30).contains("[Header field]"));
    key(&mut app, KeyCode::Esc);
    assert!(app.has_input_caret());
    assert_eq!(app.editor.cursor(), FileOffset::new(0));
    assert_eq!(bytes(&mut app), image);
    assert!(!app.editor.document().is_dirty());
}

fn ne_headers(output: &mut String) {
    let image = ne::with_loader();
    let mut app = ui(&image);
    let summary = observe_header(output, &mut app, "NE header without a self-loader");
    key(&mut app, KeyCode::F(10));
    assert_eq!(screen(&mut app, 100, 30), summary);
    observe_nested(
        output,
        &mut app,
        &[
            (2, AnalysisPage::NeFlags, "NE header flags"),
            (6, AnalysisPage::NeSegments, "NE segment list"),
            (7, AnalysisPage::NeModules, "NE module references"),
        ],
    );
    observe_list(output, &mut app, AnalysisPage::Overview, "NE header list");
    key(&mut app, KeyCode::F(8));
    assert_page(&app, AnalysisPage::DosStubHeader);
    observe(output, &mut app, "NE DOS stub header", "H21", 1);
    observe_list(
        output,
        &mut app,
        AnalysisPage::DosStubHeader,
        "NE DOS stub header list",
    );
    key(&mut app, KeyCode::F(8));
    assert_page(&app, AnalysisPage::Overview);

    let chord = KeyEvent::new(KeyCode::F(2), KeyModifiers::CONTROL);
    control(&mut app, KeyCode::Char('g'));
    let active = app.active_help().unwrap();
    record_modified_help(output, "NE header Help shortcuts", "H21", active);
    let index = help_binding_index(active, chord);
    select_help_binding(index, |code| {
        key(&mut app, code);
    });
    let mut direct = ui(&image);
    key(&mut direct, KeyCode::F(8));
    direct.key(chord);
    assert_eq!(app.editor.cursor(), FileOffset::new(ne::SEGMENTS as u64));
    assert_eq!(app.editor.cursor(), direct.editor.cursor());
    assert!(app.dialog.is_none());
    assert_eq!(bytes(&mut app), image);

    let mut app = ui(&ne::with_named_exports());
    key(&mut app, KeyCode::F(8));
    observe_nested(
        output,
        &mut app,
        &[(9, AnalysisPage::NeExports, "NE exports")],
    );

    for (image, context) in [
        (
            ne::with_self_loader(),
            "NE self-loader with a checked startup target",
        ),
        (
            ne::with_chained_self_loader(),
            "NE self-loader with three checked targets",
        ),
    ] {
        let mut app = ui(&image);
        key(&mut app, KeyCode::F(8));
        observe_nested(
            output,
            &mut app,
            &[(10, AnalysisPage::NeSelfLoader, context)],
        );
    }
}

fn linear_headers(output: &mut String) {
    for (lx, name) in [(false, "LE"), (true, "LX")] {
        let image = linear::with_tables(lx);
        let mut app = ui(&image);
        let summary = observe_header(output, &mut app, &format!("{name} header"));
        key(&mut app, KeyCode::F(10));
        assert_eq!(screen(&mut app, 100, 30), summary);
        control(&mut app, KeyCode::Char('g'));
        let index = help_binding_index(
            app.active_help().unwrap(),
            KeyEvent::new(KeyCode::F(10), KeyModifiers::NONE),
        );
        select_help_binding(index, |code| {
            key(&mut app, code);
        });
        assert_eq!(screen(&mut app, 100, 30), summary);
        let flags = format!("{name} header flags");
        let objects = format!("{name} object list");
        let imports = format!("{name} imported modules");
        let exports = format!("{name} exports");
        observe_nested(
            output,
            &mut app,
            &[
                (2, AnalysisPage::LinearFlags, &flags),
                (6, AnalysisPage::LinearObjects, &objects),
                (7, AnalysisPage::LinearImports, &imports),
                (9, AnalysisPage::LinearExports, &exports),
            ],
        );
        observe_list(
            output,
            &mut app,
            AnalysisPage::Overview,
            &format!("{name} header list"),
        );
        key(&mut app, KeyCode::F(8));
        assert_page(&app, AnalysisPage::DosStubHeader);
        observe(
            output,
            &mut app,
            &format!("{name} DOS stub header"),
            "H21",
            1,
        );
        observe_list(
            output,
            &mut app,
            AnalysisPage::DosStubHeader,
            &format!("{name} DOS stub header list"),
        );
        key(&mut app, KeyCode::F(8));
        assert_page(&app, AnalysisPage::Overview);
        assert_eq!(app.editor.cursor(), FileOffset::new(0));
        assert_eq!(bytes(&mut app), image);
        assert!(!app.editor.document().is_dirty());
    }
}

fn netware_headers(output: &mut String) {
    let image = netware::with_loader(0);
    let mut app = ui(&image);
    observe_header(output, &mut app, "NetWare module header");
    observe_nested(
        output,
        &mut app,
        &[
            (2, AnalysisPage::NetwareFlags, "NetWare module flags"),
            (
                7,
                AnalysisPage::NetwareLibraries,
                "NetWare autoload libraries",
            ),
        ],
    );

    observe_list(
        output,
        &mut app,
        AnalysisPage::Overview,
        "NetWare header list",
    );
    key(&mut app, KeyCode::Char('h'));
    assert_page(&app, AnalysisPage::Fields);
    observe(output, &mut app, "NetWare header field list", "H21", 1);
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    key(&mut app, KeyCode::F(8));

    let chord = KeyEvent::new(KeyCode::F(10), KeyModifiers::CONTROL);
    control(&mut app, KeyCode::Char('g'));
    let active = app.active_help().unwrap();
    record_modified_help(output, "NetWare header Help shortcuts", "H21", active);
    let index = help_binding_index(active, chord);
    select_help_binding(index, |code| {
        key(&mut app, code);
    });
    let mut direct = ui(&image);
    key(&mut direct, KeyCode::F(8));
    direct.key(chord);
    assert_eq!(app.editor.cursor(), FileOffset::new(netware::DATA as u64));
    assert_eq!(app.editor.cursor(), direct.editor.cursor());
    assert!(app.dialog.is_none());
    assert_eq!(bytes(&mut app), image);
    assert!(!app.editor.document().is_dirty());
}
