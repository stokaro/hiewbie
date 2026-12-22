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
fn hdr_28_info_shows_the_stored_fields_and_the_status_row_stays_with_the_view() {
    let image = imports(32);
    let mut ui = ui(&image);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    let status = |ui: &mut Ui<MemorySource>| screen(ui, 80, 25).lines().nth(23).unwrap().to_owned();
    let view = status(&mut ui);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(7), KeyCode::Down]);
    assert_eq!(status(&mut ui), view);
    let list = screen(&mut ui, 80, 25);
    let footer = list.lines().last().unwrap();
    assert!(footer.starts_with(" 1Help   2Info   3byOrd"), "{footer}");

    key(&mut ui, KeyCode::F(2));
    let rows = frame_rows(&mut ui, (80, 25), (10, 8, 60, 8));
    assert_eq!(rows[0], format!("╔{0} Import {0}╗", "═".repeat(25)));
    for (row, text) in [
        "Name     aVeryLongImportedNameThatNeedsMoreThanFortyColu",
        "         mns",
        "DLL      middle.dll",
        "Target   slot VA 401568",
        "Record   FO 678+4",
        "Details  hint 258; IAT pointer slot",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(rows[row + 1], format!("║ {text:<56} ║"));
    }
    let cells = screen_cells(&mut ui, 80, 25);
    assert_eq!(cells_attributes(&cells, 10, 9, 60), [0x30; 60]);
    let shown = screen(&mut ui, 80, 25);
    assert_eq!(shown.lines().nth(23).unwrap(), view);
    assert!(!shown.lines().last().unwrap().contains("Help"));

    // Any key closes the window and does nothing else.
    for code in [
        KeyCode::Esc,
        KeyCode::Enter,
        KeyCode::Down,
        KeyCode::F(7),
        KeyCode::Char('r'),
    ] {
        key(&mut ui, code);
        assert_eq!(screen(&mut ui, 80, 25), list, "{code:?}");
        key(&mut ui, KeyCode::Char('i'));
        assert_eq!(screen(&mut ui, 80, 25), shown, "{code:?}");
    }
    key(&mut ui, KeyCode::Esc);

    // HIEW lists a zero hint for a delay import. Info has the stored one.
    press(&mut ui, &[KeyCode::Down, KeyCode::Down]);
    assert!(row_info(&mut ui).contains("Details  hint 7; delay IAT pointer slot"));

    // HIEW sorts exports with F2, so Info is on F6 there.
    press(&mut ui, &[KeyCode::Esc, KeyCode::Esc]);
    let image = fixture::with_sorted_exports(32, true);
    let mut ui = super::ui(&image);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(9), KeyCode::Down]);
    let list = screen(&mut ui, 80, 25);
    assert!(list.lines().last().unwrap().contains("6Info "));
    key(&mut ui, KeyCode::F(6));
    let info = screen(&mut ui, 80, 25);
    assert!(info.contains("═ Export ═") && info.contains("║ Target   forwarder FO 790 "));
    key(&mut ui, KeyCode::F(6));
    assert_eq!(screen(&mut ui, 80, 25), list);
    assert_unchanged(&mut ui, &image);
}

#[test]
fn hdr_28_info_scrolls_a_text_that_is_higher_than_the_screen() {
    let image = imports(32);
    let mut ui = ui(&image);
    press(
        &mut ui,
        &[KeyCode::F(8), KeyCode::F(7), KeyCode::Down, KeyCode::F(2)],
    );
    // A ten-row screen has room for two of the six lines.
    let text = |ui: &mut Ui<MemorySource>| {
        let rows = frame_rows(ui, (80, 10), (10, 3, 60, 4));
        let labels = rows[1..3].iter();
        labels
            .map(|row| {
                row.chars()
                    .skip(2)
                    .take(9)
                    .collect::<String>()
                    .trim()
                    .to_owned()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(text(&mut ui), ["Name", ""]);
    for (code, labels) in [
        (KeyCode::Down, ["", "DLL"]),
        (KeyCode::PageDown, ["Target", "Record"]),
        (KeyCode::End, ["Record", "Details"]),
        (KeyCode::Down, ["Record", "Details"]),
        (KeyCode::Up, ["Target", "Record"]),
        (KeyCode::PageUp, ["", "DLL"]),
        (KeyCode::Home, ["Name", ""]),
    ] {
        key(&mut ui, code);
        assert_eq!(text(&mut ui), labels, "{code:?}");
    }
    key(&mut ui, KeyCode::Enter);
    assert_eq!(dialog(&ui).selected, 1);
    assert!(!screen(&mut ui, 80, 10).contains("═ Import ═"));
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

/// HIEW 8.69 fixes a crash in the DLL list with long names (#195).
#[test]
fn a_dll_name_longer_than_the_screen_is_cut_in_both_windows() {
    let mut image = fixture::with_three_ordinary_imports(32);
    let section = image.len();
    image.resize(section + 0x2000, 0);
    let size = (image.len() - 0x200) as u32;
    let header = 0x98 + 224;
    fixture::dword(&mut image, header + 8, size);
    fixture::dword(&mut image, header + 16, size);
    fixture::dword(&mut image, 0x98 + 56, 0x1_0000);
    image[section..section + 6000].fill(b'L');
    let descriptor = fixture::ORDINARY + 40;
    fixture::dword(&mut image, descriptor + 12, fixture::rva(section));
    let mut ui = ui(&image);
    press(&mut ui, &[KeyCode::F(8), KeyCode::F(7)]);
    for (width, height) in [(80, 25), (60, 20), (335, 55)] {
        let view = screen(&mut ui, width, height);
        assert!(view.contains(&"L".repeat(10)), "{view}");
    }
    key(&mut ui, KeyCode::F(7));
    for (width, height) in [(80, 25), (60, 20), (335, 55)] {
        let view = screen(&mut ui, width, height);
        assert!(view.contains("═ Import DLLs ═"), "{view}");
        assert!(view.contains(&"L".repeat(10)), "{view}");
    }
    press(&mut ui, &[KeyCode::Down, KeyCode::Enter]);
    let view = screen(&mut ui, 80, 25);
    assert!(
        view.contains(&"L".repeat(10)) && !view.contains("alpha.dll"),
        "{view}"
    );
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

/// HIEW 8.63 fills the address of an export that has no byte in the file with F.
/// Info shows where it is.
#[test]
fn an_export_without_file_bytes_has_the_address_of_hiew() {
    for (bits, none, header) in [
        (32, ".FFFFFFFF", ".00400100"),
        (64, ".FFFFFFFF`FFFFFFFF", ".00000000`00400100"),
    ] {
        let mut image = fixture::with_sorted_exports(bits, true);
        let optional = 0x98;
        let section = optional + if bits == 64 { 240 } else { 224 };
        fixture::dword(&mut image, optional + 56, 0x9000);
        fixture::dword(&mut image, section + 8, 0x8000);
        for (index, rva) in [(0, 0x5000), (2, 0x100), (3, 0x00f0_0000)] {
            fixture::dword(&mut image, 0x740 + index * 4, rva);
        }
        let mut ui = ui(&image);
        press(&mut ui, &[KeyCode::F(8), KeyCode::F(9)]);
        let rows = frame_rows(&mut ui, (80, 25), (6, 3, 68, 19));
        for (row, text) in [
            (1, format!("║     1  {none} zulu")),
            (3, format!("║     3  {header} alpha")),
            (4, format!("║     4  {none} delta")),
        ] {
            assert_eq!(rows[row], format!("{text:<67}║"));
        }
        key(&mut ui, KeyCode::F(6));
        assert!(screen(&mut ui, 80, 25).contains("VA 405000"));
        key(&mut ui, KeyCode::Esc);
        key(&mut ui, KeyCode::Enter);
        assert_eq!(dialog(&ui).selected, 0);
        assert_eq!(ui.editor.cursor().get(), 0);
        assert!(!ui.message.is_empty());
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
