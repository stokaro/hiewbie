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

#[test]
fn fields_open_in_hiews_field_list_sorted_by_offset() {
    let original = fixture("macho64-main");
    let mut app = header(&original);
    app.key(KeyEvent::new(KeyCode::F(4), KeyModifiers::ALT));
    assert_eq!(page(&app), Some((AnalysisPage::Fields, 0)));
    // The frame of HIEW's ELF F3 field editor: 72×19 at (4,3) for 17 rows.
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(text(&frame, 75, 2, 3), "[x]");
    assert_eq!(text(&frame, 4, 3, 2), "╔═");
    for (y, row) in [
        (
            4,
            "║ 00000000: MachO.Magic                          FEEDFACF/4277009103   ║",
        ),
        (
            5,
            "║ 00000004: MachO.CpuType                        01000007/16777223     ║",
        ),
        (
            14,
            "║ 00000028: Segment[0].Name                      __TEXT                ║",
        ),
        (
            15,
            "║ 00000038: Segment[0].VirtualAddress            00000000`00001000     ║",
        ),
    ] {
        assert_eq!(text(&frame, 4, y, 72), row);
    }
    assert_eq!(text(&frame, 4, 21, 2), "╚═");
    assert_eq!(frame[(2, 2)].bg, Color::Magenta);
    assert_eq!(
        (frame[(6, 4)].fg, frame[(6, 4)].bg),
        (Color::White, Color::Black)
    );
    assert_eq!(
        (frame[(6, 5)].fg, frame[(6, 5)].bg),
        (Color::White, Color::Magenta)
    );
    assert_eq!(
        footer(&mut app),
        " 1Help   2       3Edit   4       5       6       7       8       9      10"
    );
    // At 100 columns the list grows to every field.
    let frame = screen_cells(&mut app, 100, 35);
    assert_eq!(
        text(&frame, 14, 6, 72),
        "║ 00000000: MachO.Magic                          FEEDFACF/4277009103   ║"
    );
    assert_eq!(text(&frame, 14, 29, 2), "╚═");

    // Enter follows the selected field's bytes.
    for _ in 0..10 {
        key(&mut app, KeyCode::Down);
    }
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0x28));
    assert_unchanged(&mut app, &original);
}

#[test]
fn every_field_list_is_in_file_order_and_f3_edits_the_selected_field() {
    for name in ["elf64-linked", "te-x86", "macho64-relocatable"] {
        let original = fixture(name);
        let mut app = header(&original);
        app.key(KeyEvent::new(KeyCode::F(4), KeyModifiers::ALT));
        let Some(Dialog::Analysis(dialog)) = &app.dialog else {
            panic!("{name}: no field list");
        };
        let image = app.editor.executable().expect("executable");
        let offsets: Vec<u64> = (0..dialog.field_count(image))
            .filter_map(|row| image.header_field(dialog.field_index(row)?))
            .map(|field| field.range.offset.get())
            .collect();
        assert_eq!(offsets.len(), image.header_field_count(), "{name}");
        assert!(offsets.is_sorted(), "{name}: {offsets:X?}");
        // F3 opens the field prompt; Escape returns to the list unchanged.
        key(&mut app, KeyCode::F(3));
        assert!(matches!(app.dialog, Some(Dialog::Input(_))), "{name}");
        key(&mut app, KeyCode::Esc);
        assert_unchanged(&mut app, &original);
    }
}
