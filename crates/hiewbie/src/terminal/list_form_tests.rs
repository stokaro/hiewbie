//! The HIEW list form of the windows that HIEW 8.63 does not have: the
//! commands, the function-key menus, the steps of a macro and Search Files.
//! The results of a plugin are in `extensions_tests.rs`.

use hiewbie::file::multi_search::{FileSet, ScanState};
use std::sync::atomic::AtomicBool;

use super::pe_edit_ui::{cells_attributes, cells_text};
use super::*;

/// The text of a row with its frame, and the attributes that tell a list:
/// frame and surface 30h, rows 31h, the selected row 0Fh as a stripe one cell
/// inside the frame, the close mark 38h and a note 16h under the window.
pub(super) struct Form {
    cells: ratatui::buffer::Buffer,
    /// The first column, first row, width and height of the frame.
    frame: (u16, u16, u16, u16),
}

impl Form {
    pub(super) fn new(cells: ratatui::buffer::Buffer, frame: (u16, u16, u16, u16)) -> Self {
        let form = Self { cells, frame };
        let (x, y, width, height) = frame;
        for (row, corners) in [(0, ['╔', '╗']), (height - 1, ['╚', '╝'])] {
            let text = form.text(row);
            assert_eq!(
                [text.chars().next(), text.chars().last()],
                corners.map(Some)
            );
            // A key that does nothing now is 37h in the lower border.
            for (at, attribute) in cells_attributes(&form.cells, x, y + row, width)
                .into_iter()
                .enumerate()
            {
                assert!(
                    attribute == 0x30 || row > 0 && attribute == 0x37,
                    "{at}: {text}"
                );
            }
        }
        // The close mark ends one row above the frame and two columns after it.
        assert_eq!(cells_text(&form.cells, x + width - 1, y - 1, 3), "[x]");
        assert_eq!(
            cells_attributes(&form.cells, x + width - 1, y - 1, 3),
            [0x38; 3]
        );
        form
    }

    /// Row `row` of the window, counted from its upper border.
    pub(super) fn text(&self, row: u16) -> String {
        let (x, y, width, _) = self.frame;
        cells_text(&self.cells, x, y + row, width)
    }

    /// Asserts the attribute of the stripe of a row and of the cells beside it.
    pub(super) fn assert_row(&self, row: u16, attribute: u8) {
        let (x, y, width, _) = self.frame;
        let mut expected = vec![attribute; width.into()];
        for side in [0, 1, width - 2, width - 1] {
            expected[usize::from(side)] = 0x30;
        }
        assert_eq!(
            cells_attributes(&self.cells, x, y + row, width),
            expected,
            "{}",
            self.text(row)
        );
    }

    /// Asserts that the rows from `first` to the lower border are empty.
    pub(super) fn assert_empty_from(&self, first: u16) {
        let (_, _, width, height) = self.frame;
        for row in first..height - 1 {
            assert_eq!(
                self.text(row),
                format!("║{}║", " ".repeat(usize::from(width) - 2))
            );
            self.assert_row(row, 0x30);
        }
    }

    /// The last row of the view, without its scroll column.
    pub(super) fn note(&self, above: u16) -> String {
        let area = self.cells.area;
        let y = area.height - 2 - above;
        assert_eq!(
            cells_attributes(&self.cells, 1, y, area.width - 1),
            vec![0x16; usize::from(area.width) - 1]
        );
        cells_text(&self.cells, 1, y, area.width - 1)
            .trim_end()
            .to_owned()
    }
}

fn form(
    app: &mut Ui<MemorySource>,
    (width, height): (u16, u16),
    frame: (u16, u16, u16, u16),
) -> Form {
    Form::new(screen_cells(app, width, height), frame)
}

fn border(left: usize, text: &str, right: usize, [start, end]: [char; 2]) -> String {
    format!(
        "{start}{}{text}{}{end}",
        "═".repeat(left),
        "═".repeat(right)
    )
}

const TOP: [char; 2] = ['╔', '╗'];
const BOTTOM: [char; 2] = ['╚', '╝'];

fn open_commands(app: &mut Ui<MemorySource>) {
    key(app, KeyCode::F(1));
    key(app, KeyCode::Char('/'));
}

#[test]
fn the_commands_are_a_hiew_list_with_the_filter_in_its_first_row() {
    let mut app = ui(&[0x90; 256]);
    open_commands(&mut app);
    type_text(&mut app, "export block");
    let list = form(&mut app, (80, 25), (4, 3, 72, 18));
    assert_eq!(
        list.text(0),
        "╔═ Name                               Key       ID                    ═╗"
    );
    assert_eq!(
        list.text(1),
        format!("║ Filter export block{} ║", "░".repeat(49))
    );
    assert_eq!(
        cells_attributes(&list.cells, 6, 4, 69),
        [vec![0x30; 7], vec![0x3f; 61], vec![0x30]].concat()
    );
    assert_eq!(
        list.text(2),
        "║ Export selected block               F2        block.export           ║"
    );
    list.assert_row(2, 0x0f);
    assert_eq!(
        list.text(3),
        "║ Print selected block as text        Shift-F4  block.print            ║"
    );
    list.assert_row(3, 0x31);
    list.assert_empty_from(4);
    assert_eq!(
        list.text(17),
        border(14, " Commands   Finish marking a block first ", 15, BOTTOM)
    );
    assert_eq!(
        list.note(0),
        "block.export: Request platform export of the fixed file range"
    );

    // A command that does not work now has the color of an inactive caption.
    control(&mut app, KeyCode::Char('u'));
    type_text(&mut app, "copy");
    let list = form(&mut app, (80, 25), (4, 3, 72, 18));
    let block = (2..17).find(|&row| list.text(row).contains("Copy selected block"));
    list.assert_row(block.unwrap(), 0x37);

    // The border counts the rows.
    control(&mut app, KeyCode::Char('u'));
    type_text(&mut app, "view.");
    let list = form(&mut app, (80, 25), (4, 3, 72, 18));
    list.assert_row(2, 0x0f);
    list.assert_row(3, 0x31);
    assert!(
        list.text(17).contains("═ Commands   1/"),
        "{}",
        list.text(17)
    );
    key(&mut app, KeyCode::Down);
    let list = form(&mut app, (80, 25), (4, 3, 72, 18));
    list.assert_row(2, 0x31);
    list.assert_row(3, 0x0f);

    // An empty answer keeps the cyan rows.
    type_text(&mut app, "unmatched");
    let list = form(&mut app, (80, 25), (4, 3, 72, 18));
    list.assert_empty_from(2);
    assert!(
        list.text(17)
            .contains("═ Commands   No matching commands ═")
    );

    control(&mut app, KeyCode::Char('u'));
    for (size, frame) in [
        ((100, 35), (4, 3, 92, 28)),
        ((40, 12), (4, 3, 32, 5)),
        ((66, 20), (4, 3, 58, 13)),
    ] {
        let list = form(&mut app, size, frame);
        list.assert_row(2, 0x0f);
        assert_eq!(
            list.note(0),
            if size.0 == 40 {
                "decoder profile"
            } else {
                "analysis.choose-profile: Choose a decoder profile"
            }
        );
    }
    // The full ID of a cut row is under the list.
    let list = form(&mut app, (80, 25), (4, 3, 72, 18));
    assert!(list.text(2).ends_with(" analysis.choose-profi→ ║"));
}

#[test]
fn the_arguments_and_the_steps_of_a_command_open_over_the_list() {
    let mut app = ui(&[0x90; 256]);
    open_commands(&mut app);
    type_text(&mut app, "navigate.goto");
    key(&mut app, KeyCode::Enter);
    let cells = screen_cells(&mut app, 80, 25);
    let rows: Vec<_> = (9..15).map(|y| cells_text(&cells, 7, y, 66)).collect();
    let blank = " ".repeat(64);
    assert_eq!(
        rows,
        [
            format!("{}[x]", " ".repeat(65)).chars().take(66).collect(),
            border(24, " navigate.goto ", 25, TOP),
            format!("║ JSON {{}}{} ║", "░".repeat(55)),
            format!("║ {:<62} ║", "offset (required)  file-offset"),
            border(64, "", 0, BOTTOM),
            format!(" {blank} "),
        ]
    );
    // A prompt is gray, its field white on cyan, and the list stays cyan.
    assert_eq!(cells_attributes(&cells, 7, 10, 66), [0x70; 66]);
    assert_eq!(cells_attributes(&cells, 9, 11, 5), [0x70; 5]);
    assert_eq!(cells_attributes(&cells, 14, 11, 57), [0x3f; 57]);
    assert_eq!(cells_attributes(&cells, 72, 9, 3), [0x78; 3]);
    let list = Form::new(cells, (4, 3, 72, 18));
    list.assert_row(2, 0x0f);

    // An error takes a row of the prompt.
    key(&mut app, KeyCode::Enter);
    let error = screen(&mut app, 80, 25);
    assert!(
        error.contains("║  ║ missing command argument offset  "),
        "{error}"
    );
    key(&mut app, KeyCode::Esc);

    control(&mut app, KeyCode::Char('u'));
    type_text(&mut app, "export block");
    key(&mut app, KeyCode::F(2));
    let cells = screen_cells(&mut app, 80, 25);
    assert_eq!(cells_text(&cells, 7, 8, 66), border(28, " Steps ", 29, TOP));
    assert_eq!(cells_attributes(&cells, 7, 9, 66), [0x30; 66]);
    Form::new(cells, (4, 3, 72, 18)).assert_row(2, 0x0f);
}

#[test]
fn a_function_key_menu_is_a_hiew_list() {
    let mut app = ui(&[0x90; 256]);
    key(&mut app, KeyCode::F(1));
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::Down);
    for (size, frame) in [
        ((80, 25), (4, 3, 72, 19)),
        ((100, 35), (4, 3, 92, 29)),
        ((40, 12), (4, 3, 32, 6)),
    ] {
        let list = form(&mut app, size, frame);
        assert!(list.text(0).contains("═ Shift function keys ═"));
        list.assert_row(1, 0x31);
        list.assert_row(2, 0x0f);
        assert_eq!(list.note(0), "edit.open-insert");
    }
    let list = form(&mut app, (80, 25), (4, 3, 72, 19));
    assert_eq!(list.text(0), border(24, " Shift function keys ", 25, TOP));
    assert_eq!(
        [list.text(1), list.text(2)],
        [
            format!("║ {:<68} ║", "F2  DelBlk   Finish marking a block first"),
            format!("║ {:<68} ║", "F3  Insert   Insert bytes at the cursor"),
        ]
    );
    list.assert_empty_from(11);
    assert_eq!(
        list.text(18),
        border(19, " '/' = commands, 'I' = license ", 20, BOTTOM)
    );
}

#[test]
fn the_steps_of_a_macro_are_a_hiew_list() {
    let mut app = ui(&[0x90; 256]);
    app.toggle_recording();
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Right);
    app.toggle_recording();
    control(&mut app, KeyCode::Char('-'));
    key(&mut app, KeyCode::Char('i'));
    let list = form(&mut app, (80, 25), (4, 3, 72, 19));
    assert_eq!(list.text(0), border(26, " Macro 0 commands ", 26, TOP));
    for (row, attribute) in [(1, 0x0f), (2, 0x31)] {
        assert_eq!(
            list.text(row),
            format!("║   {row} {:<64} ║", r#"navigate.move {"delta":"1"}"#)
        );
        list.assert_row(row, attribute);
    }
    list.assert_empty_from(3);
    // Up does nothing on the first step, so it has the color of an inactive
    // caption.
    let cells = screen_cells(&mut app, 80, 25);
    assert_eq!(
        cells_text(&cells, 18, 21, 43),
        "═ 'U' = Up, 'D' = Down, 'X' = Delete step ═"
    );
    assert_eq!(
        cells_attributes(&cells, 18, 21, 20),
        [vec![0x30; 2], vec![0x37; 8], vec![0x30; 10]].concat()
    );

    // A narrow border has no room for the keys.
    let narrow = form(&mut app, (40, 12), (4, 3, 32, 6));
    assert_eq!(narrow.text(5), border(30, "", 0, BOTTOM));
    assert_eq!(narrow.note(0), "'U' = Up, 'D' = Down, 'X' = Delete step");
    assert!(narrow.text(1).ends_with("→ ║"));
    form(&mut app, (100, 35), (4, 3, 92, 29)).assert_row(1, 0x0f);
}

/// Opens Search Files and gives it `count` files with two hits each.
fn review_files(app: &mut Ui<MemorySource>, folder: &std::path::Path, count: usize) {
    let paths = (0..count).map(|index| {
        let path = folder.join(format!("file-{index:02}.bin"));
        std::fs::write(&path, b"ABCDABCD").unwrap();
        path
    });
    let paths: Vec<_> = paths.collect();
    key(app, KeyCode::F(7));
    key(app, KeyCode::F(10));
    type_text(app, "41 42");
    let Some(Dialog::MultiSearch(panel)) = &mut app.dialog else {
        panic!("F10 in Search must open Find in files");
    };
    let query = panel.query().unwrap();
    panel.reviewed(Ok((
        FileSet::prepare(paths, None, || false).unwrap(),
        query,
    )));
}

fn scan_files(app: &mut Ui<MemorySource>) {
    key(app, KeyCode::Enter);
    let Some(Dialog::MultiSearch(panel)) = &mut app.dialog else {
        panic!("Enter in the review must keep the window");
    };
    while panel
        .scan()
        .is_some_and(|scan| scan.state() == ScanState::Running)
    {
        panel.scan_slice(&AtomicBool::new(false));
    }
}

#[test]
fn search_files_lists_its_files_and_its_hits_as_hiew_does() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = ui(&[0x90; 256]);
    review_files(&mut app, folder.path(), 20);
    // The list shows the end of a path of any length after some steps right.
    let first = folder.path().join("file-00.bin");
    let steps = first
        .to_string_lossy()
        .chars()
        .count()
        .saturating_sub(43)
        .div_ceil(16)
        .max(1);
    let shown = |index: usize| {
        let path = folder.path().join(format!("file-{index:02}.bin"));
        let path: String = path.to_string_lossy().chars().skip(16 * steps).collect();
        assert!(path.chars().count() <= 43, "{path}");
        path
    };
    for _ in 0..steps {
        key(&mut app, KeyCode::Right);
    }
    let list = form(&mut app, (80, 25), (4, 3, 72, 18));
    assert_eq!(list.text(0), border(27, " Find in files ", 28, TOP));
    assert_eq!(list.text(1), format!("║ {:<68} ║", shown(0)));
    list.assert_row(1, 0x0f);
    assert_eq!(list.text(16), format!("║ {:<68} ║", shown(15)));
    list.assert_row(16, 0x31);
    assert_eq!(list.text(17), border(26, " 20 files to scan ", 26, BOTTOM));
    assert_eq!(
        list.note(1),
        "Arguments · Hex and wildcard · Forward · Case: Exact"
    );
    assert_eq!(list.note(0), "41 42");

    // Page Down turns the visible page.
    key(&mut app, KeyCode::PageDown);
    let list = form(&mut app, (80, 25), (4, 3, 72, 18));
    assert_eq!(list.text(1), format!("║ {:<68} ║", shown(16)));
    list.assert_row(1, 0x0f);
    list.assert_empty_from(5);
    key(&mut app, KeyCode::Home);
    for (size, frame) in [((100, 35), (4, 3, 92, 28)), ((40, 12), (4, 3, 32, 5))] {
        let list = form(&mut app, size, frame);
        list.assert_row(1, 0x0f);
        assert!(list.text(frame.3 - 1).contains(" 20 files to scan "));
        assert_eq!(list.note(0), "41 42");
    }

    scan_files(&mut app);
    let list = form(&mut app, (80, 25), (4, 3, 72, 19));
    assert_eq!(
        list.text(0),
        format!("╔═     Offset       Bytes File{}═╗", " ".repeat(40))
    );
    assert!(list.text(1).starts_with("║ 0000000000000000      2 "));
    assert!(list.text(2).starts_with("║ 0000000000000004      2 "));
    list.assert_row(1, 0x0f);
    list.assert_row(2, 0x31);
    assert_eq!(
        list.text(18),
        border(
            10,
            " Find in files   Complete: 20/20 files · 40 hits ",
            11,
            BOTTOM
        )
    );
    // The names of the columns scroll with the rows.
    key(&mut app, KeyCode::Right);
    let list = form(&mut app, (80, 25), (4, 3, 72, 19));
    assert!(
        list.text(0).starts_with("╔═  Bytes File "),
        "{}",
        list.text(0)
    );
    assert!(list.text(1).starts_with("║       2 "), "{}", list.text(1));

    // The message of an error is under the list, which stays as it was.
    let Some(Dialog::MultiSearch(panel)) = &mut app.dialog else {
        panic!("the results must stay open");
    };
    panel.error("File changed after the file set was reviewed");
    let list = form(&mut app, (80, 25), (4, 3, 72, 19));
    assert_eq!(list.note(0), "File changed after the file set was reviewed");
    list.assert_row(1, 0x0f);

    // The diagnostics of these files are empty.
    key(&mut app, KeyCode::F(8));
    let list = form(&mut app, (80, 25), (4, 3, 72, 19));
    assert!(list.text(0).starts_with("╔═ File · Problem "));
    list.assert_empty_from(1);
    for (size, frame) in [((100, 35), (4, 3, 92, 29)), ((40, 12), (4, 3, 32, 6))] {
        form(&mut app, size, frame).assert_empty_from(1);
    }
}
