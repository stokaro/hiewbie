//! The PE exception table for #189 on generated AMD64, AArch64 and x86 images.
use super::pe_checksum_fixture as fixture;
use super::*;
use crate::terminal::analysis::AnalysisPage;

const ALT_F4: KeyEvent = KeyEvent::new(KeyCode::F(4), KeyModifiers::ALT);

pub(super) fn amd64() -> Vec<u8> {
    let mut bytes = fixture::sample(0x8664);
    for (at, value) in [
        (0x4b8, 0x1000),
        (0x4bc, 0x1001),
        (0x4c0, 0x1370),
        (0x57c, 0x1100),
    ] {
        fixture::dword(&mut bytes, at, value);
    }
    // Version 1 with an exception handler and three unwind slots.
    bytes[0x570..0x574].copy_from_slice(&[0x09, 4, 3, 0xa5]);
    bytes
}

fn aarch64() -> Vec<u8> {
    let mut bytes = fixture::sample(0xaa64);
    fixture::dword(&mut bytes, 0x98 + 112 + 3 * 8 + 4, 24);
    for (at, value) in [
        (0x4b8, 0x1000),
        (0x4bc, (3 << 23) | (2 << 13) | (4 << 2) | 1),
        (0x4c0, 0x1010),
        (0x4c4, 0x1370),
        (0x4c8, 0x1040),
        (0x4cc, 0x12b8 | 3),
        (0x570, 5 | (1 << 20) | (1 << 22) | (2 << 27)),
        (0x580, 0x1100),
    ] {
        fixture::dword(&mut bytes, at, value);
    }
    bytes
}

/// PE32 with two SafeSEH handlers; the second lies outside the file.
fn x86() -> Vec<u8> {
    let mut bytes = fixture::sample(0x14c);
    fixture::dword(&mut bytes, 0x98 + 96 + 10 * 8 + 4, 72);
    bytes[0x4d0..0x4d0 + 72].fill(0);
    for (at, value) in [
        (0x4d0, 72),
        (0x4d0 + 64, 0x40_1440),
        (0x4d0 + 68, 2),
        (0x640, 0x1100),
        (0x644, 0x9000),
    ] {
        fixture::dword(&mut bytes, at, value);
    }
    bytes
}

fn table(image: &[u8]) -> Ui<MemorySource> {
    let mut ui = ui(image);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut ui, KeyCode::F(8));
    ui.key(ALT_F4);
    ui
}

fn page(ui: &Ui<MemorySource>) -> Option<AnalysisPage> {
    match &ui.dialog {
        Some(Dialog::Analysis(dialog)) => Some(dialog.page),
        _ => None,
    }
}

#[test]
fn hdr_25_lists_the_stored_exception_fields_by_machine() {
    for (image, rows) in [
        (
            amd64(),
            &[
                "Num Begin    End      Unwind   Handler  Note",
                "    0 00001000 00001001 00001370 00001100",
                "═ AMD64 ",
                "FO 4B8+C: RVA 0x1370; version 1; flags 0x1",
            ][..],
        ),
        (
            aarch64(),
            &[
                "    0 00001000 00001010 -------- -------- packed unwind",
                "    1 00001010 00001024 00001370 00001100",
                "    2 00001040 -------- -------- -------- refers to an entry",
                "═ AArch64 ",
            ],
        ),
        (
            x86(),
            &[
                "    0 -------- -------- -------- 00001100 SafeSEH",
                "    1 -------- -------- -------- 00009000 not in the file",
                "═ x86 SafeSEH ",
            ],
        ),
    ] {
        let mut ui = table(&image);
        assert_eq!(page(&ui), Some(AnalysisPage::PeExceptions));
        for (width, height) in [(80, 25), (100, 35)] {
            let frame = screen(&mut ui, width, height);
            for row in rows {
                assert!(frame.contains(row), "{row}\n{frame}");
            }
            assert!(!frame.contains("incomplete"), "{frame}");
        }
        assert_unchanged(&mut ui, &image);
    }
}

#[test]
fn hdr_25_keys_separate_function_handler_unwind_and_entry() {
    let image = amd64();
    for (press, offset) in [
        (KeyCode::Enter, 0x200),
        (KeyCode::F(5), 0x300),
        (KeyCode::F(6), 0x570),
        (KeyCode::Char('r'), 0x4b8),
    ] {
        let mut ui = table(&image);
        key(&mut ui, press);
        assert!(ui.dialog.is_none(), "{press:?}");
        assert_eq!(ui.editor.cursor(), FileOffset::new(offset), "{press:?}");
        key(&mut ui, KeyCode::Backspace);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0), "{press:?}");
        assert_unchanged(&mut ui, &image);
    }
    // The SafeSEH handler is the target of the entry itself.
    let image = x86();
    for (press, offset) in [(KeyCode::Enter, 0x300), (KeyCode::F(5), 0x300)] {
        let mut ui = table(&image);
        key(&mut ui, press);
        assert_eq!(ui.editor.cursor(), FileOffset::new(offset), "{press:?}");
    }
}

#[test]
fn hdr_25_missing_links_keep_the_row_and_the_cursor() {
    // A packed AArch64 function has neither a handler nor an unwind record.
    let mut ui = table(&aarch64());
    for press in [KeyCode::F(5), KeyCode::F(6)] {
        key(&mut ui, press);
        assert_eq!(page(&ui), Some(AnalysisPage::PeExceptions), "{press:?}");
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    }
    // A SafeSEH address outside the file has no target.
    let mut ui = table(&x86());
    key(&mut ui, KeyCode::Down);
    for press in [KeyCode::Enter, KeyCode::F(5), KeyCode::F(6)] {
        key(&mut ui, press);
        assert_eq!(page(&ui), Some(AnalysisPage::PeExceptions), "{press:?}");
        assert_eq!(ui.editor.cursor(), FileOffset::new(0));
    }
    key(&mut ui, KeyCode::Char('r'));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x644));
}

#[test]
fn hdr_25_help_and_escape_return_to_the_same_place() {
    let mut ui = table(&aarch64());
    key(&mut ui, KeyCode::Down);
    let before = screen(&mut ui, 80, 25);
    key(&mut ui, KeyCode::F(1));
    assert!(screen(&mut ui, 80, 25).contains("[PE exceptions]"));
    key(&mut ui, KeyCode::Esc);
    assert_eq!(screen(&mut ui, 80, 25), before);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(page(&ui), Some(AnalysisPage::Overview));
}

#[test]
fn hdr_25_damaged_tables_stay_bounded_and_keep_raw_access() {
    // The second entry overlaps the first. The row before it stays.
    let mut damaged = amd64();
    fixture::dword(&mut damaged, 0x98 + 112 + 3 * 8 + 4, 24);
    for (at, value) in [(0x4c4, 0x1000), (0x4c8, 0x1001), (0x4cc, 0x1370)] {
        fixture::dword(&mut damaged, at, value);
    }
    let mut ui = table(&damaged);
    let frame = screen(&mut ui, 80, 25);
    assert!(frame.contains("═ AMD64 incomplete "), "{frame}");
    assert!(frame.contains("    0 00001000 00001001"), "{frame}");
    assert!(!frame.contains("    1 0000"), "{frame}");

    // An unknown unwind version keeps its record and has no handler.
    let mut unknown = amd64();
    unknown[0x570] = 3;
    let mut ui = table(&unknown);
    let frame = screen(&mut ui, 80, 25);
    assert!(
        frame.contains("00001370 -------- unknown unwind"),
        "{frame}"
    );
    key(&mut ui, KeyCode::F(6));
    assert_eq!(ui.editor.cursor(), FileOffset::new(0x570));

    // Without a readable entry the key is gray and names the raw table.
    let mut empty = fixture::sample(0x8664);
    fixture::dword(&mut empty, 0x98 + 112 + 3 * 8 + 4, 7);
    let ui = table(&empty);
    assert_eq!(page(&ui), Some(AnalysisPage::Overview));
    assert!(ui.message.contains("F10 Dir"), "{}", ui.message);
}

#[test]
fn hdr_25_rows_go_stale_after_an_edit() {
    let mut ui = table(&amd64());
    ui.editor.dispatch(Command::BeginEdit).unwrap();
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(0x4b8), &[4])
        .unwrap();
    ui.editor.refresh_analysis();
    for press in [KeyCode::Enter, KeyCode::F(5), KeyCode::F(6)] {
        key(&mut ui, press);
        assert_eq!(ui.editor.cursor(), FileOffset::new(0), "{press:?}");
    }
    assert!(!screen(&mut ui, 80, 25).contains("00001000 00001001"));
}
