//! The stored PE import tables for #189 in both PE widths.
use super::pe_loader_fixture as fixture;
use super::*;
use crate::terminal::analysis::AnalysisPage;

const ALT_F6: KeyEvent = KeyEvent::new(KeyCode::F(6), KeyModifiers::ALT);

fn imports(image: &[u8]) -> Ui<MemorySource> {
    let mut ui = ui(image);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut ui, KeyCode::F(8));
    key(&mut ui, KeyCode::F(7));
    assert_eq!(page(&ui), Some(AnalysisPage::Imports));
    ui
}

fn raw(image: &[u8]) -> Ui<MemorySource> {
    let mut ui = imports(image);
    key(&mut ui, KeyCode::F(6));
    assert_eq!(page(&ui), Some(AnalysisPage::PeRawImports));
    key(&mut ui, KeyCode::Home);
    ui
}

fn page(ui: &Ui<MemorySource>) -> Option<AnalysisPage> {
    match &ui.dialog {
        Some(Dialog::Analysis(dialog)) => Some(dialog.page),
        _ => None,
    }
}

#[test]
fn hdr_26_shows_the_stored_values_of_both_tables() {
    for (bits, rows) in [
        (
            32,
            [
                "Num INT      IAT      Hint  Name",
                " 0     00001530 00001550 DLL   probe.dll",
                "     0 00001590 00001590     0 ordinary_symbol",
                " 0     00001220 00001250 Delay probe.dll",
                "     0 000012E0 00401046     7 named_symbol",
                "     1 80000011 00401046   Ord #17",
                "═ PE32 ",
            ],
        ),
        (
            64,
            [
                "Num INT              IAT              Hint  Name",
                " 0     0000000000001530 0000000000001550 DLL   probe.dll",
                "     0 0000000000001590 0000000000001590     0 ordinary_symbol",
                " 0     0000000000001220 0000000000001250 Delay probe.dll",
                "     0 00000000000012E0 0000000000401046     7 named_symbol",
                "     1 8000000000000011 0000000000401046   Ord #17",
                "═ PE32+ ",
            ],
        ),
    ] {
        let image = fixture::with_ordinary_import(bits, false, false);
        let mut ui = raw(&image);
        for (width, height) in [(80, 25), (100, 35)] {
            let frame = screen(&mut ui, width, height);
            for row in rows {
                assert!(frame.contains(row), "{row}\n{frame}");
            }
            assert!(
                frame.contains("FO 700+14 Time 0 Chain 0 Name 1180"),
                "{frame}"
            );
        }
        key(&mut ui, KeyCode::Down);
        let frame = screen(&mut ui, 80, 25);
        let width = bits / 8;
        assert!(
            frame.contains(&format!(
                "INT FO 730+{width}; IAT FO 750+{width}; name FO 790 ordinary_symbol"
            )),
            "{frame}"
        );
        key(&mut ui, KeyCode::Down);
        let frame = screen(&mut ui, 80, 25);
        assert!(
            frame.contains(
                "FO 300+20 Attr 1 Name 1180 Mod 1200 Bound 1280 Unload 12B0 Time 12345678"
            ),
            "{frame}"
        );
        assert_unchanged(&mut ui, &image);
    }
}

#[test]
fn hdr_26_keys_separate_the_entry_the_iat_and_the_name() {
    for bits in [32, 64] {
        let image = fixture::with_ordinary_import(bits, false, false);
        for (down, press, offset) in [
            (0, KeyCode::Char('r'), fixture::ORDINARY),
            (0, KeyCode::Enter, fixture::ORDINARY_IAT),
            (0, KeyCode::F(5), 0x380),
            (1, KeyCode::Char('r'), 0x730),
            (1, KeyCode::Enter, fixture::ORDINARY_IAT),
            (1, KeyCode::F(5), 0x790),
            (3, KeyCode::Char('r'), fixture::LOOKUP),
            (3, KeyCode::Enter, fixture::IAT),
            (3, KeyCode::F(5), 0x4e0),
        ] {
            let mut ui = raw(&image);
            for _ in 0..down {
                key(&mut ui, KeyCode::Down);
            }
            key(&mut ui, press);
            assert!(ui.dialog.is_none(), "{bits} {down} {press:?}");
            assert_eq!(
                ui.editor.cursor(),
                FileOffset::new(offset as u64),
                "{bits} {down} {press:?}"
            );
            assert_unchanged(&mut ui, &image);
        }
        // An ordinal stores no name.
        let mut ui = raw(&image);
        key(&mut ui, KeyCode::End);
        key(&mut ui, KeyCode::F(5));
        assert_eq!(page(&ui), Some(AnalysisPage::PeRawImports));
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    }
}

#[test]
fn hdr_26_returns_to_the_same_import_row_and_filters() {
    for descriptor in [false, true] {
        let mut ui = imports(&fixture::with_three_ordinary_imports(64));
        if descriptor {
            // F7 picks the second DLL.
            key(&mut ui, KeyCode::F(7));
            key(&mut ui, KeyCode::Down);
            key(&mut ui, KeyCode::Enter);
        } else {
            key(&mut ui, KeyCode::Down);
        }
        key(&mut ui, KeyCode::F(9));
        for symbol in "*_fn".chars() {
            key(&mut ui, KeyCode::Char(symbol));
        }
        key(&mut ui, KeyCode::Enter);
        let before = screen(&mut ui, 80, 25);
        assert!(before.contains("middle_fn"), "{before}");
        assert_eq!(before.contains("alpha_fn"), !descriptor, "{before}");

        key(&mut ui, KeyCode::F(6));
        let frame = screen(&mut ui, 80, 25);
        // The list opens on the import that was selected.
        assert!(frame.contains("name FO 6E4 middle_fn"), "{frame}");
        assert!(frame.contains("alpha_fn"), "{frame}");
        key(&mut ui, KeyCode::End);
        key(&mut ui, KeyCode::Esc);
        assert_eq!(page(&ui), Some(AnalysisPage::Imports));
        assert_eq!(screen(&mut ui, 80, 25), before);

        // Alt+F6 keeps the earlier F6 command.
        ui.key(ALT_F6);
        assert!(screen(&mut ui, 80, 25).contains("alpha_fn"));
        key(&mut ui, KeyCode::Esc);
        assert_eq!(page(&ui), Some(AnalysisPage::Overview));
    }
}

#[test]
fn hdr_26_damaged_and_bound_tables_show_the_reason() {
    for bits in [32, 64] {
        let mut ui = raw(&fixture::with_ordinary_import(bits, false, true));
        let frame = screen(&mut ui, 80, 25);
        assert!(frame.contains("? bound address"), "{frame}");
        assert!(frame.contains("FO 700+14 Time FFFFFFFF"), "{frame}");
        key(&mut ui, KeyCode::Down);
        let frame = screen(&mut ui, 80, 25);
        assert!(frame.contains("no INT; IAT FO 750"), "{frame}");
        // The only stored entry is the bound address.
        key(&mut ui, KeyCode::Char('r'));
        assert_eq!(
            ui.editor.cursor(),
            FileOffset::new(fixture::ORDINARY_IAT as u64)
        );

        let mut ui = raw(&fixture::with_unterminated_ordinary_iat(bits));
        let frame = screen(&mut ui, 80, 25);
        assert!(frame.contains("! Slot 1: the lookup table ends"), "{frame}");
        assert!(frame.contains("omega_fn"), "{frame}");
    }
}

#[test]
fn hdr_26_help_and_unbound_function_keys_keep_the_row() {
    let mut ui = raw(&fixture::with_three_ordinary_imports(32));
    key(&mut ui, KeyCode::Down);
    let before = screen(&mut ui, 80, 25);
    for number in [2, 3, 4, 6, 7, 8, 9, 10] {
        key(&mut ui, KeyCode::F(number));
        assert_eq!(page(&ui), Some(AnalysisPage::PeRawImports), "F{number}");
    }
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[PE raw imports]"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), before);
}

#[test]
fn hdr_26_rows_go_stale_after_an_edit() {
    let image = fixture::with_ordinary_import(32, false, false);
    let mut ui = raw(&image);
    ui.editor.dispatch(Command::BeginEdit).unwrap();
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(0x730), &[4])
        .unwrap();
    ui.editor.refresh_analysis();
    for press in [KeyCode::Enter, KeyCode::Char('r'), KeyCode::F(5)] {
        key(&mut ui, press);
        assert_eq!(page(&ui), Some(AnalysisPage::PeRawImports), "{press:?}");
        assert_eq!(ui.editor.cursor(), FileOffset::new(0), "{press:?}");
    }
    // The import list behind it is just as old.
    key(&mut ui, KeyCode::Esc);
    assert_eq!(page(&ui), Some(AnalysisPage::Imports));
    key(&mut ui, KeyCode::F(6));
    assert_eq!(page(&ui), Some(AnalysisPage::Imports));
}
