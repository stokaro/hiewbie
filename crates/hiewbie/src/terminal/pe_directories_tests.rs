//! HIEW 8.63 cells and bytes for the PE directory table of #1311.
use super::pe_edit_ui::{
    analysis_page as page, cells_attributes, cells_text, press, press_deferred, read_only,
};
use super::pe_header_edits as fixture;
use super::*;
use crate::terminal::analysis::AnalysisPage;

/// First data directory entry of the PE32 image.
const TABLE: usize = 0xf8;

fn image() -> Vec<u8> {
    let mut bytes = fixture::image(32, 0x14c);
    fixture::dword(&mut bytes, TABLE + 8, 0x1100);
    fixture::dword(&mut bytes, TABLE + 12, 0x28);
    bytes
}

fn selected(ui: &Ui<MemorySource>) -> usize {
    match &ui.dialog {
        Some(Dialog::Analysis(dialog)) => dialog.selected,
        _ => panic!("no analysis window"),
    }
}

#[test]
fn table_matches_hiew_cells_at_80x25_and_100x35() {
    let names = [
        "Export",
        "Import",
        "Resource",
        "Exception",
        "Security",
        "Fixups",
        "Debug",
        "Description",
        "MIPS GP",
        "TLS",
        "Load config",
        "Bound Import",
        "Import Table",
        "Delay Import",
        "COM Runtime",
        "(reserved)",
    ];
    let mut ui = ui(&image());
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(10)]);
    for (width, height, x, top) in [(80, 25, 23, 4), (100, 35, 33, 9)] {
        let cells = screen_cells(&mut ui, width, height);
        assert_eq!(
            cells_text(&cells, x, top, 34),
            "╔═    Name       RVA      Size  ═╗",
            "{width}x{height}"
        );
        for (row, name) in names.iter().enumerate() {
            let y = top + 1 + row as u16;
            let (rva, size) = if row == 1 { (0x1100, 0x28) } else { (0, 0) };
            assert_eq!(
                cells_text(&cells, x, y, 34),
                format!("║ {name:<12} {rva:08X} {size:08X} ║"),
                "{width}x{height}"
            );
            let attribute = if row == 0 { 0x0f } else { 0x31 };
            assert_eq!(cells_attributes(&cells, x + 2, y, 30), [attribute; 30]);
        }
        assert_eq!(
            cells_text(&cells, x, top + 17, 34),
            format!("╚{}╝", "═".repeat(32))
        );
    }
}

#[test]
fn edit_changes_the_selected_directory_and_keeps_the_table() {
    let image = image();
    let mut ui = ui(&image);
    press(
        &mut ui,
        &[KeyCode::F(8), KeyCode::F(10), KeyCode::Down, KeyCode::F(3)],
    );
    let text = screen(&mut ui, 80, 25);
    assert!(text.contains("00000100: RVA                                  00001100/4352"));
    assert!(text.contains("00000104: Size                                 00000028/40"));
    // Escape drops the change without a question, as in HIEW.
    type_text(&mut ui, "7");
    press(&mut ui, &[KeyCode::Enter, KeyCode::Esc]);
    assert_eq!(bytes(&mut ui), image);
    assert_eq!(
        (page(&ui), selected(&ui)),
        (Some(AnalysisPage::PeDirectories), 1)
    );

    key(&mut ui, KeyCode::F(3));
    type_text(&mut ui, "1200");
    press(&mut ui, &[KeyCode::Enter, KeyCode::Down]);
    type_text(&mut ui, "3c");
    press(&mut ui, &[KeyCode::Enter, KeyCode::F(9)]);
    assert_eq!(
        (page(&ui), selected(&ui)),
        (Some(AnalysisPage::PeDirectories), 1)
    );
    assert_eq!(
        ui.message,
        "Import directory staged | Close the header, then F9 saves"
    );
    let mut expected = image.clone();
    fixture::dword(&mut expected, TABLE + 8, 0x1200);
    fixture::dword(&mut expected, TABLE + 12, 0x3c);
    assert_eq!(bytes(&mut ui), expected);
    assert!(screen(&mut ui, 80, 25).contains("Import       00001200 0000003C"));

    // F9 has no function in the table, and the view saves.
    key(&mut ui, KeyCode::F(9));
    assert_eq!(page(&ui), Some(AnalysisPage::PeDirectories));
    press(&mut ui, &[KeyCode::Esc, KeyCode::Esc]);
    assert!(ui.dialog.is_none());
    assert_eq!(
        ui.message,
        "Header changes staged | F9 saves | Esc discards"
    );
    assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
}

#[test]
fn a_changed_directory_stays_selected_when_the_worker_reads_the_table_again() {
    let image = image();
    for change in [
        &[KeyCode::F(7)][..],
        &[
            KeyCode::F(3),
            KeyCode::Char('9'),
            KeyCode::Enter,
            KeyCode::F(9),
        ],
    ] {
        let mut ui = ui(&image);
        press_deferred(&mut ui, &[KeyCode::F(8), KeyCode::F(10), KeyCode::Down]);
        press_deferred(&mut ui, change);
        assert_ne!(bytes(&mut ui), image, "{change:?}");
        assert_eq!(
            (page(&ui), selected(&ui)),
            (Some(AnalysisPage::PeDirectories), 1),
            "{change:?}"
        );
        assert_eq!(
            ui.message,
            "Import directory staged | Close the header, then F9 saves"
        );
    }
}

#[test]
fn clear_writes_two_zeros_that_one_undo_restores() {
    let image = image();
    let mut ui = ui(&image);
    press(
        &mut ui,
        &[KeyCode::F(8), KeyCode::F(10), KeyCode::Down, KeyCode::F(7)],
    );
    let mut expected = image.clone();
    expected[TABLE + 8..TABLE + 16].fill(0);
    assert_eq!(bytes(&mut ui), expected);
    assert_eq!(
        (page(&ui), selected(&ui)),
        (Some(AnalysisPage::PeDirectories), 1)
    );
    ui.editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut ui), image);
    // An empty row has nothing to clear and nothing to go to.
    let mut ui = super::ui(&image);
    press(
        &mut ui,
        &[
            KeyCode::F(8),
            KeyCode::F(10),
            KeyCode::F(7),
            KeyCode::F(5),
            KeyCode::Enter,
        ],
    );
    assert_eq!(page(&ui), Some(AnalysisPage::PeDirectories));
    assert_unchanged(&mut ui, &image);
}

#[test]
fn rva_key_opens_the_bytes_of_the_directory() {
    for go in [KeyCode::F(5), KeyCode::Enter] {
        let mut ui = ui(&image());
        press(&mut ui, &[KeyCode::F(8), KeyCode::F(10), KeyCode::Down, go]);
        assert!(ui.dialog.is_none());
        assert_eq!(ui.editor.mode(), ViewMode::Hex);
        assert_eq!(ui.editor.cursor().get(), 0x500);
    }
}

#[test]
fn table_keeps_its_height_with_any_number_of_directories() {
    // The optional header of this image has room for 16.
    for (count, rows) in [(6_u32, 6), (16, 16), (20, 16)] {
        let mut image = image();
        fixture::dword(&mut image, TABLE - 4, count);
        let mut ui = ui(&image);
        press(&mut ui, &[KeyCode::F(8), KeyCode::F(10), KeyCode::End]);
        assert_eq!(selected(&ui), rows - 1, "{count}");
        let cells = screen_cells(&mut ui, 80, 25);
        assert_eq!(
            cells_text(&cells, 23, 21, 34),
            format!("╚{}╝", "═".repeat(32))
        );
    }
    let mut image = image();
    fixture::dword(&mut image, TABLE - 4, 0);
    let mut ui = ui(&image);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(10)]);
    assert_eq!(page(&ui), Some(AnalysisPage::Overview));
}

#[test]
fn read_only_files_show_the_table_without_changing_it() {
    let image = image();
    let mut ui = read_only(&image);
    press(
        &mut ui,
        &[
            KeyCode::F(8),
            KeyCode::F(10),
            KeyCode::Down,
            KeyCode::F(3),
            KeyCode::F(7),
        ],
    );
    assert!(!screen(&mut ui, 80, 25).contains(": RVA"));
    assert_unchanged(&mut ui, &image);
}

#[test]
fn info_window_shows_the_record_and_the_target() {
    let mut ui = ui(&image());
    press(
        &mut ui,
        &[KeyCode::F(8), KeyCode::F(10), KeyCode::Down, KeyCode::F(2)],
    );
    let text = screen(&mut ui, 80, 25);
    for row in ["Name     Import", "Record   FO 100+8", "Target"] {
        assert!(text.contains(row), "{row}\n{text}");
    }
    key(&mut ui, KeyCode::Esc);
    assert_eq!(
        (page(&ui), selected(&ui)),
        (Some(AnalysisPage::PeDirectories), 1)
    );
}
