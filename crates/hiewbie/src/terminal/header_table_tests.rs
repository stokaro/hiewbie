//! Regions (Alt+F6) and file ranges (G) as tables over the header window
//! (#957, UX register HDR-02 and HDR-03).
//!
//! HIEW 8.63 has neither page. The tables take the frame, colors and
//! placement of its Mach-O section table over the header.

use ratatui::buffer::Buffer;

use super::analysis::AnalysisPage;
use super::structures::corpus;
use super::*;

fn fixture(name: &str) -> Vec<u8> {
    corpus::corpus()
        .into_iter()
        .find_map(|(file, bytes)| (file == name).then_some(bytes))
        .unwrap_or_else(|| panic!("missing fixture {name}"))
}

fn text(frame: &Buffer, x: u16, y: u16, width: u16) -> String {
    (x..x + width).map(|x| frame[(x, y)].symbol()).collect()
}

fn header(bytes: &[u8]) -> Ui<MemorySource> {
    let mut app = ui(bytes);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    app
}

fn page(app: &Ui<MemorySource>) -> Option<(AnalysisPage, usize)> {
    match &app.dialog {
        Some(Dialog::Analysis(dialog)) => Some((dialog.page, dialog.selected)),
        _ => None,
    }
}

fn footer(app: &mut Ui<MemorySource>) -> String {
    screen(app, 80, 25)
        .lines()
        .last()
        .unwrap_or_default()
        .to_owned()
}

const REGION_TITLE: &str = "╔═  Region name    Memory address    MemSize  FileOffs FileSize Flg ═╗";
const RANGE_TITLE: &str = "╔═   Start             Size     Range                               ═╗";

#[test]
fn regions_open_over_the_header_in_the_section_table_frame() {
    for (name, row) in [
        (
            "macho64-main",
            "║ __TEXT           00000000`00001000 00001000 00000000 00000800 rwx  ║",
        ),
        (
            "elf32-linked",
            "║ LOAD[0]          00000000`00400000 00001000 00000000 00000800 rwx  ║",
        ),
    ] {
        let original = fixture(name);
        let mut app = header(&original);
        let wide = (100, 35, 15, 16);
        // The table frame sits below the header's top rows, as SecTbl does.
        for (width, height, left, top) in [(80, 25, 5, 11), wide] {
            app.dispatch(Command::GotoFileTarget(FileOffset::new(0x100)));
            if page(&app).is_none() {
                key(&mut app, KeyCode::F(8));
            }
            app.key(KeyEvent::new(KeyCode::F(6), KeyModifiers::ALT));
            assert_eq!(page(&app), Some((AnalysisPage::Regions, 0)), "{name}");
            let frame = screen_cells(&mut app, width, height);
            assert_eq!(text(&frame, left, top, 70), REGION_TITLE, "{name}");
            assert_eq!(text(&frame, left, top + 1, 70), row, "{name}");
            assert_eq!(text(&frame, left, top + 2, 4), "╚═══", "{name}");
            assert_eq!(text(&frame, left + 69, top - 1, 3), "[x]", "{name}");
            assert_eq!(frame[(left + 2, top + 1)].bg, Color::Black);
            assert_eq!(frame[(left + 2, top + 1)].fg, Color::White);
            if (width, height) == (80, 25) {
                assert_eq!(
                    footer(&mut app),
                    " 1Help   2       3       4       5       6       7       8       9      10"
                );
            }
            // Enter follows the region's file bytes.
            key(&mut app, KeyCode::Enter);
            assert!(app.dialog.is_none(), "{name}");
            assert_eq!(app.editor.cursor(), FileOffset::new(0), "{name}");
        }
        assert_unchanged(&mut app, &original);
    }
}

#[test]
fn a_region_table_marks_a_cursor_outside_every_region() {
    let mut bytes = fixture("macho64-main");
    bytes.resize(0x900, 0);
    let mut app = ui(&bytes);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app.dispatch(Command::GotoFileTarget(FileOffset::new(0x880)));
    key(&mut app, KeyCode::F(8));
    app.key(KeyEvent::new(KeyCode::F(6), KeyModifiers::ALT));
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(text(&frame, 5, 13, 15), "╚═ Offset out ═");
    // HIEW ignores the function keys that a table leaves empty.
    key(&mut app, KeyCode::F(4));
    assert_eq!(page(&app), Some((AnalysisPage::Regions, 0)));
    key(&mut app, KeyCode::Esc);
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
}

#[test]
fn file_ranges_open_over_every_header_and_f2_marks_a_block() {
    for (name, bytes, rows) in [
        (
            "macho64-main",
            fixture("macho64-main"),
            vec![
                "║ FO 00000000`00000000 00000800 Load-backed bytes                    ║",
                "║ VA 00000000`00001800 00000800 Zero-fill in region 0                ║",
            ],
        ),
        (
            "PE32",
            super::pe_header_edits::image(32, 0x14c),
            vec![
                "║ FO 00000000`00000000 00000400 Load-backed bytes                    ║",
                "║ FO 00000000`00000400 00000180 Load-backed bytes                    ║",
            ],
        ),
    ] {
        let mut app = header(&bytes);
        key(&mut app, KeyCode::Char('g'));
        assert_eq!(page(&app), Some((AnalysisPage::FileLayout, 0)), "{name}");
        for (width, height) in [(80, 25), (100, 35)] {
            let frame = screen_cells(&mut app, width, height);
            let screen = screen(&mut app, width, height);
            let top = screen
                .lines()
                .position(|line| line.contains("═   Start"))
                .unwrap_or_else(|| panic!("{name}: {screen}"));
            let top = u16::try_from(top).expect("screen row");
            let left = (width - 70) / 2;
            assert_eq!(text(&frame, left, top, 70), RANGE_TITLE, "{name}");
            for (index, row) in rows.iter().enumerate() {
                assert_eq!(
                    text(&frame, left, top + 1 + index as u16, 70),
                    *row,
                    "{name}"
                );
            }
            // The header window stays visible above the table.
            assert!(
                screen
                    .lines()
                    .take(usize::from(top))
                    .any(|line| line.contains('╔')),
                "{name}: {screen}"
            );
        }
        assert_eq!(
            footer(&mut app),
            " 1Help   2Block  3       4       5       6       7       8       9      10",
            "{name}"
        );
        key(&mut app, KeyCode::F(2));
        assert!(app.dialog.is_none(), "{name}");
        let first = if name == "PE32" { 0x400 } else { 0x800 };
        assert_eq!(
            app.editor
                .block_selection()
                .map(|block| (block.range.offset.get(), block.range.len)),
            Some((0, first)),
            "{name}"
        );
    }
}
