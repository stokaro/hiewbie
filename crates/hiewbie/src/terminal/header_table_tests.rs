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

/// The decoder chooser row at `y` of the frame whose left column is `left`.
fn chooser_row(frame: &Buffer, left: u16, y: u16) -> String {
    text(frame, left, y, 30)
}

fn decoder_chooser(app: &mut Ui<MemorySource>, width: u16, height: u16) -> Buffer {
    screen_cells(app, width, height)
}

#[test]
fn ctrl_a_opens_the_decoder_chooser_in_the_select_mode_frame() {
    for (width, height, left, top) in [(80, 25, 25, 5), (100, 35, 35, 10)] {
        let mut app = ui(&fixture("macho64-main"));
        app.dispatch(Command::SetMode(ViewMode::Hex));
        control(&mut app, KeyCode::Char('a'));
        let frame = decoder_chooser(&mut app, width, height);
        assert_eq!(text(&frame, left + 29, top - 1, 3), "[x]", "{width}");
        let rows = [
            "╔═════════ Decoder ══════════╗",
            "║ Auto                x86-64 ║",
            "║ x86-16                     ║",
            "║ x86-32                     ║",
            "║ x86-64                     ║",
            "║ ARM                        ║",
            "║ Thumb                      ║",
            "║ AArch64                    ║",
            "╟────────────────────────────╢",
            "║ Endian        auto, little ║",
            "║ Raw                    off ║",
            "║ Raw base             image ║",
            "║ ARM revision           any ║",
            "║ CPU                    off ║",
            "╚════════════════════════════╝",
        ];
        for (index, expected) in rows.iter().enumerate() {
            assert_eq!(
                chooser_row(&frame, left, top + index as u16),
                *expected,
                "{width}x{height} row {index}"
            );
        }
        // HIEW's chooser colors: the selected row 0Fh, the others 31h, and
        // the frame and settings 30h.
        let focused = &frame[(left + 2, top + 1)];
        assert_eq!((focused.fg, focused.bg), (Color::White, Color::Black));
        let other = &frame[(left + 2, top + 2)];
        assert_eq!((other.fg, other.bg), (Color::Blue, Color::Cyan));
        let setting = &frame[(left + 2, top + 9)];
        assert_eq!((setting.fg, setting.bg), (Color::Black, Color::Cyan));
    }
    let mut app = ui(&fixture("macho64-main"));
    control(&mut app, KeyCode::Char('a'));
    assert_eq!(
        footer(&mut app),
        " 1Help   2Endian 3Raw    4Base   5ArmRev 6CPU    7       8       9      10"
    );
}

#[test]
fn the_decoder_chooser_keys_change_the_settings_rows() {
    let mut app = ui(&fixture("macho64-main"));
    control(&mut app, KeyCode::Char('a'));
    let setting = |app: &mut Ui<MemorySource>, row: u16| {
        let frame = decoder_chooser(app, 80, 25);
        chooser_row(&frame, 25, 5 + row)
    };
    key(&mut app, KeyCode::F(2));
    assert_eq!(setting(&mut app, 9), "║ Endian              little ║");
    key(&mut app, KeyCode::F(2));
    assert_eq!(setting(&mut app, 9), "║ Endian                 big ║");
    key(&mut app, KeyCode::F(2));
    assert_eq!(setting(&mut app, 9), "║ Endian        auto, little ║");
    // The letters keep working.
    type_text(&mut app, "b");
    assert_eq!(setting(&mut app, 9), "║ Endian                 big ║");
    type_text(&mut app, "e");

    key(&mut app, KeyCode::F(3));
    assert_eq!(setting(&mut app, 10), "║ Raw                     on ║");
    assert_ne!(setting(&mut app, 11), "║ Raw base             image ║");
    key(&mut app, KeyCode::F(3));
    assert_eq!(setting(&mut app, 10), "║ Raw                    off ║");

    key(&mut app, KeyCode::F(4));
    assert!(matches!(
        &app.dialog,
        Some(Dialog::Input(input)) if input.kind == PromptKind::RawBase
    ));
    type_text(&mut app, "4000");
    key(&mut app, KeyCode::Enter);
    assert_eq!(page(&app), Some((AnalysisPage::Profiles, 0)));
    assert_eq!(setting(&mut app, 10), "║ Raw                     on ║");
    assert_eq!(setting(&mut app, 11), "║ Raw base              4000 ║");

    for revision in [
        "armv4t", "armv5t", "armv5te", "armv5tej", "armv6", "armv6k", "armv6t2", "armv7", "armv8",
        "any",
    ] {
        key(&mut app, KeyCode::F(5));
        assert_eq!(
            setting(&mut app, 12),
            format!("║ ARM revision {revision:>13} ║")
        );
    }

    // CPU notes follow the selected decoder.
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::F(6));
    assert_ne!(setting(&mut app, 13), "║ CPU                    off ║");
    assert_eq!(page(&app), Some((AnalysisPage::Profiles, 3)));
    assert_eq!(bytes(&mut app), fixture("macho64-main"));
}

#[test]
fn decoder_rows_scroll_and_the_settings_stay_on_a_short_screen() {
    let mut app = ui(&fixture("macho64-main"));
    control(&mut app, KeyCode::Char('a'));
    key(&mut app, KeyCode::End);
    let output = screen(&mut app, 80, 16);
    assert!(
        output.contains("║ AArch64                    ║"),
        "{output}"
    );
    assert!(!output.contains("║ Auto "), "{output}");
    assert!(
        output.contains("║ CPU                    off ║"),
        "{output}"
    );
}

#[test]
fn decoder_help_lists_the_engines_and_the_letter_keys() {
    let mut app = ui(&fixture("macho64-main"));
    control(&mut app, KeyCode::Char('a'));
    key(&mut app, KeyCode::F(1));
    let output = screen(&mut app, 80, 35);
    for line in [
        "Decoder engines",
        "x86-16, x86-32, x86-64: iced-x86 1.22.0",
        "ARM, Thumb, AArch64: yaxpeax-arm 0.5.0",
        "F2       - Endian - Cycle little, big and inferred byte order",
        "L / B / E         - Little, big or inferred byte order",
    ] {
        assert!(output.contains(line), "{line}: {output}");
    }
}

const MEMBER_TITLE: &str = "╔═ Offset    Size   Align  Cputype   CpuSubtype  ═╗";

#[test]
fn s_lists_universal_members_in_hiews_member_table_over_the_header() {
    // HIEW 8.63 shows this table before the first screen: frame 14,11 at
    // 80×25 and 24,16 at 100×35, the selected row text 0Fh with one 30h cell
    // on each side, the other rows 31h.
    for (width, height, left, top) in [(80, 25, 14, 11), (100, 35, 24, 16)] {
        let mut app = header(&fixture("macho-universal"));
        key(&mut app, KeyCode::Char('s'));
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(text(&frame, left, top, 51), MEMBER_TITLE, "{width}");
        assert_eq!(
            text(&frame, left, top + 1, 51),
            "║ 00001000 00000800  4096   X86_64       00000000 ║"
        );
        // MACHO-01 names the member that HIEW shows as 0100000C.
        assert_eq!(
            text(&frame, left, top + 2, 51),
            "║ 00002000 00000800  4096    ARM64       00000000 ║"
        );
        assert_eq!(text(&frame, left + 50, top - 1, 3), "[x]");
        let cell = |x: u16, y: u16| (frame[(x, y)].fg, frame[(x, y)].bg);
        assert_eq!(cell(left + 1, top + 1), (Color::Black, Color::Cyan));
        assert_eq!(cell(left + 2, top + 1), (Color::White, Color::Black));
        assert_eq!(cell(left + 48, top + 1), (Color::White, Color::Black));
        assert_eq!(cell(left + 49, top + 1), (Color::Black, Color::Cyan));
        assert_eq!(cell(left + 2, top + 2), (Color::Blue, Color::Cyan));
        // The selected member's header stays visible above the table.
        assert!(
            screen(&mut app, width, height).contains("X86_64"),
            "{width}"
        );
    }
    let mut app = header(&fixture("macho-universal"));
    key(&mut app, KeyCode::Char('s'));
    assert_eq!(
        footer(&mut app),
        " 1Help   2       3       4       5       6       7       8       9      10"
    );
}

#[test]
fn enter_switches_members_and_escape_keeps_the_current_one() {
    let original = fixture("macho-universal");
    let mut app = header(&original);
    key(&mut app, KeyCode::Char('s'));
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Esc);
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    assert_eq!(app.editor.executable().unwrap().selected_slice, Some(0));

    key(&mut app, KeyCode::Char('s'));
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    assert_eq!(app.editor.executable().unwrap().selected_slice, Some(1));
    // The table opens again on the member in view.
    key(&mut app, KeyCode::Char('s'));
    assert_eq!(page(&app), Some((AnalysisPage::Slices, 1)));
    let frame = screen_cells(&mut app, 80, 25);
    let cell = &frame[(16, 13)];
    assert_eq!((cell.fg, cell.bg), (Color::White, Color::Black));
    assert_eq!(bytes(&mut app), original);
}

#[test]
fn s_on_a_single_image_reports_that_it_has_no_members() {
    let pe = super::pe_header_edits::image(32, 0x14c);
    for (name, bytes) in [
        ("macho64-main", fixture("macho64-main")),
        ("elf64-linked", fixture("elf64-linked")),
        ("pe32", pe),
    ] {
        let mut app = header(&bytes);
        key(&mut app, KeyCode::Char('s'));
        assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)), "{name}");
        assert!(app.message.contains("not a universal Mach-O"), "{name}");
    }
}

#[test]
fn a_member_row_keeps_its_columns_for_wide_values() {
    use hiewbie_core::formats::{FatSlice, FileRange, Machine};

    let slice = |cpu_type, alignment| FatSlice {
        index: 0,
        machine: Machine::Other(0),
        cpu_type,
        cpu_subtype: 0x8000_0002,
        file: FileRange {
            offset: FileOffset::new(0x4000),
            len: 0x1234,
        },
        alignment,
    };
    assert_eq!(
        portable_header::universal_member_row(&slice(0x0100_0012, 1 << 20)),
        "00004000 00001234  2^20 POWERPC64      80000002"
    );
    assert_eq!(
        portable_header::universal_member_row(&slice(0x77, 16)),
        "00004000 00001234    16 00000077       80000002"
    );
}
