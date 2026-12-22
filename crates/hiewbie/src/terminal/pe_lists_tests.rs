//! The PE import and export lists against HIEW 8.63 (#1173).

use super::pe_edit_ui::{cells_attributes, cells_text};
use super::{pe_loader_fixture as fixture, *};
use crate::terminal::analysis::AnalysisDialog;

const LIBRARY: &[u8] = b"aLongLibraryNameForTheList.dll\0";
const NAME: &[u8] = b"aVeryLongImportedNameThatNeedsMoreThanFortyColumns\0";

/// Three ordinary imports, one with a long DLL name and a long function name,
/// and two delay imports.
fn imports(bits: u8) -> Vec<u8> {
    let mut image = fixture::with_three_ordinary_imports(bits);
    let omega = fixture::ORDINARY + 40;
    fixture::dword(&mut image, omega + 12, fixture::rva(0x7a0));
    image[0x7a0..0x7a0 + LIBRARY.len()].copy_from_slice(LIBRARY);
    // The import of middle.dll gets a hint and the long name.
    for table in [0x660 + 0x18, 0x750 + 0x18] {
        fixture::dword(&mut image, table, fixture::rva(0x7c0));
    }
    fixture::word(&mut image, 0x7c0, 258);
    image[0x7c2..0x7c2 + NAME.len()].copy_from_slice(NAME);
    image
}

fn press(ui: &mut Ui<MemorySource>, codes: &[KeyCode]) {
    for &code in codes {
        key(ui, code);
    }
}

fn dialog(ui: &Ui<MemorySource>) -> &AnalysisDialog {
    let Some(Dialog::Analysis(dialog)) = &ui.dialog else {
        panic!("expected a header list");
    };
    dialog
}

/// The frame of a list: its first column, first row, width and height.
fn frame_rows(
    ui: &mut Ui<MemorySource>,
    area: (u16, u16),
    frame: (u16, u16, u16, u16),
) -> Vec<String> {
    let cells = screen_cells(ui, area.0, area.1);
    let (x, y, width, height) = frame;
    (y..y + height)
        .map(|row| cells_text(&cells, x, row, width))
        .collect()
}

#[test]
fn pe_import_list_matches_the_hiew_frame_columns_and_colors() {
    for bits in [32, 64] {
        let image = imports(bits);
        let mut ui = ui(&image);
        press(&mut ui, &[KeyCode::F(8), KeyCode::F(7)]);
        let empty = format!("║{}║", " ".repeat(66));
        let star = format!("{}*{}", "═".repeat(32), "═".repeat(33));
        let rows = frame_rows(&mut ui, (80, 25), (6, 3, 68, 19));
        let list = [
            format!("╔{star}╗"),
            "║     0 alpha_fn                         │               alpha.dll ║".into(),
            "║   258 aVeryLongImportedNameThatNeedsMo→│              middle.dll ║".into(),
            "║     0 omega_fn                         │aLongLibraryNameForTheLi ║".into(),
            "║     0 named_symbol                     ║               probe.dll ║".into(),
            "║    17                                  ║               probe.dll ║".into(),
        ];
        assert_eq!(rows[..6], list);
        assert!(rows[6..18].iter().all(|row| *row == empty), "{rows:#?}");
        assert_eq!(rows[18], format!("╚{star}╝"));

        let cells = screen_cells(&mut ui, 80, 25);
        assert_eq!(cells_text(&cells, 73, 2, 3), "[x]");
        assert_eq!(cells_attributes(&cells, 73, 2, 3), [0x38; 3]);
        assert_eq!(cells_attributes(&cells, 6, 4, 2), [0x30; 2]);
        assert_eq!(cells_attributes(&cells, 8, 4, 64), [0x0f; 64]);
        assert_eq!(cells_attributes(&cells, 8, 5, 64), [0x31; 64]);
        assert_eq!(cells_attributes(&cells, 72, 4, 2), [0x30; 2]);

        // A larger screen widens the name column.
        let rows = frame_rows(&mut ui, (100, 35), (6, 3, 88, 29));
        assert_eq!(
            rows[2],
            "║   258 aVeryLongImportedNameThatNeedsMoreThanFortyColumns   │              middle.dll ║"
        );
        assert!(rows[0].starts_with('╔') && rows[28].starts_with('╚'));
        assert_unchanged(&mut ui, &image);
    }
}

#[test]
fn pe_import_list_names_cut_text_and_the_stored_entry_on_the_status_row() {
    let image = imports(32);
    let mut ui = ui(&image);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(7)]);
    let status = |ui: &mut Ui<MemorySource>, width| {
        let text = screen(ui, width, 25);
        text.lines().nth(23).unwrap().to_owned()
    };
    assert_eq!(
        status(&mut ui, 80),
        "▼slot VA 401550; record FO 660+4; hint 0; IAT pointer slot"
    );
    key(&mut ui, KeyCode::Down);
    let long = "middle.dll!aVeryLongImportedNameThatNeedsMoreThanFortyColumns; slot VA 401568";
    assert!(status(&mut ui, 80).contains(long));
    // The name fits a wider list, so its label goes away.
    assert!(status(&mut ui, 100).contains("▼slot VA 401568; record FO 678+4; hint 258"));
    key(&mut ui, KeyCode::Down);
    assert!(status(&mut ui, 80).contains("aLongLibraryNameForTheList.dll!omega_fn; slot VA"));
    // HIEW lists a zero hint for a delay import. The status row has the stored one.
    key(&mut ui, KeyCode::Down);
    assert!(status(&mut ui, 100).contains("hint 7; delay IAT pointer slot"));
}

#[test]
fn pe_dll_windows_fit_their_longest_name_and_a_choice_clears_the_masks() {
    let image = imports(32);
    let mut ui = ui(&image);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(7), KeyCode::F(9)]);
    ui.paste("a*");
    press(&mut ui, &[KeyCode::Enter, KeyCode::F(7)]);
    let rows = frame_rows(&mut ui, (80, 25), (21, 3, 38, 19));
    assert_eq!(rows[0], "╔═══════════ Import DLLs ════════════╗");
    assert_eq!(rows[1], "║     aLongLibraryNameForTheList.dll ║");
    assert_eq!(rows[2], "║     alpha.dll                      ║");
    assert_eq!(rows[3], "║     middle.dll                     ║");
    assert_eq!(rows[18], format!("╚{}╝", "═".repeat(36)));
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(cells_attributes(&cells, 21, 4, 2), [0x30; 2]);
    assert_eq!(cells_attributes(&cells, 23, 4, 34), [0x0f; 34]);
    assert_eq!(cells_attributes(&cells, 23, 5, 34), [0x31; 34]);
    press(&mut ui, &[KeyCode::Down, KeyCode::Down, KeyCode::Enter]);
    let rows = frame_rows(&mut ui, (80, 25), (6, 3, 68, 19));
    let top = format!("╔{}middle.dll{}╗", "═".repeat(28), "═".repeat(28));
    assert_eq!(rows[0], top);
    assert_eq!(
        rows[1],
        "║   258 aVeryLongImportedNameThatNeedsMo→│              middle.dll ║"
    );
    assert_eq!(rows[18], format!("╚{}*{}╝", "═".repeat(32), "═".repeat(33)));

    // F10 starts with the chosen name, and a new DLL mask replaces the choice.
    key(&mut ui, KeyCode::F(10));
    assert!(screen(&mut ui, 80, 25).contains("║ middle.dll░"));
    ui.paste("probe*");
    key(&mut ui, KeyCode::Enter);
    let list = screen(&mut ui, 80, 25);
    assert!(list.contains("═probe*═") && list.contains("named_symbol"));
    assert!(!list.contains("middle.dll"));

    // The Delay window keeps the smallest width of HIEW.
    key(&mut ui, KeyCode::F(8));
    let rows = frame_rows(&mut ui, (80, 25), (30, 3, 20, 19));
    assert_eq!(rows[0], "╔═══ Delay DLLs ═══╗");
    assert_eq!(rows[1], "║     probe.dll    ║");
    assert_unchanged(&mut ui, &image);
}

#[test]
fn pe_export_list_matches_the_hiew_columns() {
    for (bits, zulu, route) in [
        (
            32,
            "║     1  .00401040 zulu",
            "║     2= .00401590 route = other.forward",
        ),
        (
            64,
            "║     1  .00000000`00401040 zulu",
            "║     2= .00000000`00401590 route = other.forward",
        ),
    ] {
        let image = fixture::with_sorted_exports(bits, true);
        let mut ui = ui(&image);
        press(&mut ui, &[KeyCode::F(8), KeyCode::F(9)]);
        let rows = frame_rows(&mut ui, (80, 25), (6, 3, 68, 19));
        assert_eq!(rows[0], format!("╔{}╗", "═".repeat(66)));
        assert_eq!(rows[1], format!("{zulu:<67}║"));
        assert_eq!(rows[2], format!("{route:<67}║"));
        assert_eq!(rows[18], format!("╚{}*{}╝", "═".repeat(32), "═".repeat(33)));
        assert_unchanged(&mut ui, &image);
    }
}

#[test]
fn pe_lists_scroll_and_page_as_hiew() {
    let image = imports(32);
    let mut ui = ui(&image);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(7)]);
    // Two rows of the five imports fit in a ten-row screen.
    let visible = |ui: &mut Ui<MemorySource>| {
        let rows = frame_rows(ui, (80, 10), (6, 3, 68, 4));
        let numbers: Vec<String> = rows[1..3]
            .iter()
            .map(|row| row.chars().skip(8).take(5).collect())
            .collect();
        (dialog(ui).selected, numbers.join(" "))
    };
    let first = visible(&mut ui);
    for (code, selected, moved) in [
        (KeyCode::Down, 1, false),
        (KeyCode::PageDown, 3, true),
        (KeyCode::Up, 2, true),
        (KeyCode::PageUp, 0, false),
        (KeyCode::End, 4, true),
        (KeyCode::Up, 3, true),
        (KeyCode::Home, 0, false),
    ] {
        key(&mut ui, code);
        let (row, numbers) = visible(&mut ui);
        assert_eq!(row, selected, "{code:?}");
        assert_eq!(numbers != first.1, moved, "{code:?} {numbers}");
    }
}
