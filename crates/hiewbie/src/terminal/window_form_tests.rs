//! hiewbie's own windows have the form of HIEW's lists: a cyan surface with a
//! double frame, column names in the top border, and blue rows.

use super::extensions_tests::BYTE_MAP_ARTIFACT;
use super::pe_checksum_fixture as pe_directories;
use super::pe_edit_ui::{cells_attributes, cells_text};
use super::*;
use crate::terminal::screen_export::{ScreenPrompt, snapshot};

const WIDTH: u16 = 80;
const HEIGHT: u16 = 25;

/// Check the surface and the colors of a list whose frame has 72 columns from
/// column 4, and return the text inside the frame with both borders.
fn list(app: &mut Ui<MemorySource>, selected: Option<u16>) -> Vec<String> {
    let cells = screen_cells(app, WIDTH, HEIGHT);
    assert_eq!(cells_text(&cells, 75, 2, 3), "[x]");
    assert_eq!(cells_attributes(&cells, 75, 2, 3), [0x38; 3]);
    for (column, row) in [
        (2, 2),
        (4, 3),
        (75, 3),
        (4, 10),
        (77, 12),
        (75, 21),
        (4, 21),
    ] {
        assert_eq!(
            cells_attributes(&cells, column, row, 1),
            [0x30],
            "{column}, {row}"
        );
    }
    for row in 4..21 {
        // The selection covers the blank columns beside the text as well.
        let color = if selected == Some(row) { 0x0f } else { 0x31 };
        let colors = cells_attributes(&cells, 6, row, 1);
        assert!(
            colors == [color] || (colors == [0x30] && selected != Some(row)),
            "{row}: {colors:x?}"
        );
    }
    (3..22).map(|row| cells_text(&cells, 4, row, 72)).collect()
}

fn framed(text: &str) -> String {
    format!("║{text:<70}║")
}

#[test]
fn pe_resources_have_the_columns_of_hiew() {
    let mut app = ui(&pe_directories::resource_store_sample(0x14c));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(12));
    let rows = list(&mut app, Some(4));
    let title = "╔═    Type    |    Size|   ID|Name ";
    assert_eq!(rows[0], format!("{title:═<71}╗"));
    assert_eq!(rows[1], framed(" Icon                5  1033 7"));
    assert_eq!(rows[2], framed(" RCData              3  1041 11"));
    assert_eq!(rows[18], format!("╚{}╝", "═".repeat(70)));
    let screen = screen(&mut app, WIDTH, HEIGHT);
    for text in ["generation", "coverage", "Detail at", "--structures"] {
        assert!(!screen.contains(text), "{text}: {screen}");
    }

    // What the columns have no place for is under F5.
    key(&mut app, KeyCode::F(5));
    let info = screen_cells(&mut app, WIDTH, HEIGHT);
    let info: String = (0..HEIGHT)
        .map(|row| cells_text(&info, 0, row, WIDTH) + "\n")
        .collect();
    for text in [
        "═ Record ═",
        "Record   FO ",
        "Target   FO ",
        "Details  ",
        "generation",
    ] {
        assert!(info.contains(text), "{text}: {info}");
    }
    key(&mut app, KeyCode::Esc);
    assert_eq!(list(&mut app, Some(4)), rows);
}

#[test]
fn structure_records_are_a_hiew_list() {
    let mut app = ui(&pe_directories::resource_store_sample(0x14c));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::Char('t'));
    key(&mut app, KeyCode::Down);
    let rows = list(&mut app, Some(5));
    assert!(
        rows[0].starts_with("╔═ Num Status | Record | Name ═"),
        "{rows:#?}"
    );
    assert!(rows[1].starts_with("║    0 interpreted | data directory | PE.Directory[0] Export "));
    assert!(rows[18].contains(" records, 'R' = record "), "{rows:#?}");
}

/// 64 bytes with a change of two bytes at 0 and of eight at 5.
fn edited() -> Ui<MemorySource> {
    let mut app = ui(&[0x11; 64]);
    key(&mut app, KeyCode::F(3));
    type_text(&mut app, "AABB");
    app.dispatch(Command::Goto(FileOffset::new(5)));
    type_text(&mut app, "0102030405060708");
    app
}

#[test]
fn pending_changes_show_their_bytes_in_the_rows() {
    let mut app = edited();
    app.open_patches();
    let rows = list(&mut app, Some(4));
    let title = "╔═ Was at   Now at       Length  Before          After ";
    assert_eq!(rows[0], format!("{title:═<71}╗"));
    assert_eq!(
        rows[1],
        framed("  00000000 00000000          2  11 11           AA BB")
    );
    assert_eq!(
        rows[2],
        framed("  00000005 00000005          8  11 11 11 11 11→ 01 02 03 04 05→")
    );
    assert!(
        rows[3..18].iter().all(|row| *row == framed("")),
        "{rows:#?}"
    );
    assert!(rows[18].contains("═ 2 ranges, 64 -> 64 bytes, 'Space' = mark ═"));

    // The bytes that the row has no place for are under the list.
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Char(' '));
    let rows = list(&mut app, Some(5));
    assert!(rows[2].starts_with("║ *00000005 "), "{rows:#?}");
    assert_eq!(rows[16], framed(" Before: 11 11 11 11 11 11 11 11"));
    assert_eq!(rows[17], framed(" After:  01 02 03 04 05 06 07 08"));
}

#[test]
fn patch_groups_are_a_list_and_their_name_is_asked_in_a_prompt() {
    let mut app = edited();
    app.open_patches();
    assert!(matches!(
        key(&mut app, KeyCode::F(5)),
        UiAction::OpenPatchGroups
    ));
    app.patch_groups.loaded = true;
    app.show_patch_groups(None);
    key(&mut app, KeyCode::F(2));
    let prompt = screen(&mut app, WIDTH, HEIGHT);
    assert!(prompt.contains(" Name of the group "), "{prompt}");
    assert!(app.has_input_caret());
    type_text(&mut app, "First check");
    assert!(matches!(
        key(&mut app, KeyCode::Enter),
        UiAction::StorePatchGroups
    ));
    let rows = list(&mut app, Some(4));
    let title = "╔═    Group                              Size    First at ";
    assert_eq!(rows[0], format!("{title:═<71}╗"));
    assert_eq!(
        rows[1],
        framed(" [x] First check                        10 B    00000000")
    );
    assert!(rows[18].contains("═ 'Space' = on or off ═"), "{rows:#?}");
}

#[test]
fn a_view_of_a_plugin_is_a_window_or_a_pane_in_the_same_form() {
    let directory = tempfile::tempdir().unwrap();
    let mut app = ui(&vec![0; 8 * 1024]);
    std::fs::write(directory.path().join("byte-map.hxe"), BYTE_MAP_ARTIFACT).unwrap();
    app.extension_directory = Some(directory.path().to_owned());
    index_command(&mut app, "extension.byte-map.open");
    assert!(app.run_pending_extension());
    let rows = list(&mut app, Some(4));
    assert!(rows[0].contains("═ File map ═"), "{rows:#?}");
    let bar = screen(&mut app, WIDTH, HEIGHT);
    assert!(
        bar.lines()
            .last()
            .unwrap()
            .starts_with(" 1Help   2       3 "),
        "{bar}"
    );

    // Beside the editor: the same frame and the keys under it.
    let cells = screen_cells(&mut app, 120, HEIGHT);
    assert_eq!(cells_attributes(&cells, 80, 1, 40), [0x30; 40]);
    assert_eq!(cells_attributes(&cells, 82, 2, 1), [0x0f]);
    assert_eq!(cells_attributes(&cells, 82, 3, 1), [0x31]);
    assert!(cells_text(&cells, 80, 1, 40).contains("═ File map ═"));
    assert_eq!(cells_text(&cells, 80, 24, 8), " 1Help  ");

    // The editor has the keys: the title says how to come back.
    key(&mut app, KeyCode::Esc);
    let cells = screen_cells(&mut app, 120, HEIGHT);
    assert!(cells_text(&cells, 80, 1, 40).contains("═ 'Tab' = File map ═"));
    assert_eq!(cells_attributes(&cells, 82, 2, 1), [0x3f]);
    assert_eq!(cells_text(&cells, 80, 24, 8), " 1      ");
}

#[test]
fn the_hint_about_a_part_of_the_screen_covers_its_whole_row() {
    let mut app = ui(&[0x41; 512]);
    let cells = screen_cells(&mut app, WIDTH, HEIGHT);
    let captured = snapshot(&cells, crate::settings::PositionBar::Left).unwrap();
    app.screen_export = Some(ScreenPrompt::new(captured));
    key(&mut app, KeyCode::F(3));
    for start in [false, true] {
        if start {
            key(&mut app, KeyCode::Char('*'));
        }
        let text = screen(&mut app, WIDTH, HEIGHT);
        let hint = text
            .lines()
            .find(|line| line.contains("Enter takes the part"));
        let hint = hint.unwrap_or_else(|| panic!("{text}"));
        let end = if start {
            "Esc goes back"
        } else {
            "Enter takes the part"
        };
        assert!(hint.trim_end().ends_with(end), "{hint}");
    }
}
