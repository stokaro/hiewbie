//! The LE/LX window over the tolerant reading of an LE or LX header that
//! strict parsing refused (UX register HDR-05, #1037).
//!
//! The window keeps HIEW 8.63's LE/LX summary frame, colors and keys.
//! Missing bytes show as `??`, a stored value that fails its check is red,
//! and the parser's message is on the status row. Each case runs behind the
//! fixture's valid DOS stub, where strict parsing keeps the file a DOS
//! program, and behind a DOS header that fails too.

use ratatui::buffer::Buffer;

use super::analysis::AnalysisPage;
use super::*;
use crate::terminal::linear_fixture as linear;

const UNCHECKED: &str = "The header failed its checks; the status row says why";

/// The fixture as given, and with a DOS header that fails its checks.
fn with_both_stubs(bytes: Vec<u8>) -> [Vec<u8>; 2] {
    let mut broken = bytes.clone();
    linear::word(&mut broken, 4, 0);
    [bytes, broken]
}

/// Open the LE/LX window in Hex, and check which reading stands for the
/// file.
fn linear_window(bytes: &[u8], lx: bool) -> Ui<MemorySource> {
    let mut app = ui(bytes);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    let program = app.editor.executable().map(|image| image.format);
    assert_eq!(program.is_some(), bytes[4] != 0, "{program:?}");
    assert!(program.is_none_or(|format| format == BinaryFormat::Mz));
    let reading = app.editor.header_inspection().map(|image| image.format);
    let format = if lx {
        BinaryFormat::Lx
    } else {
        BinaryFormat::Le
    };
    assert_eq!(reading, Some(format));
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    app
}

fn page(app: &Ui<MemorySource>) -> Option<(AnalysisPage, usize)> {
    match &app.dialog {
        Some(Dialog::Analysis(dialog)) => Some((dialog.page, dialog.selected)),
        _ => None,
    }
}

fn text(frame: &Buffer, x: u16, y: u16, width: u16) -> String {
    (x..x + width).map(|x| frame[(x, y)].symbol()).collect()
}

/// Where `needle` starts on the screen.
fn find(frame: &Buffer, needle: &str) -> (u16, u16) {
    let area = frame.area;
    for y in 0..area.height {
        let row = text(frame, 0, y, area.width);
        if let Some(at) = row.find(needle) {
            return (row[..at].chars().count() as u16, y);
        }
    }
    panic!("{needle} is not on the screen");
}

/// The status row of a header window, from column 1.
fn status(frame: &Buffer, height: u16, width: u16) -> String {
    text(frame, 1, height - 2, width - 1).trim_end().to_owned()
}

/// Whether the function-key label is in the color of an active key.
fn active(frame: &Buffer, height: u16, width: u16, label: &str) -> bool {
    let bar = text(frame, 0, height - 1, width);
    let color = |label: &str| frame[(bar.find(label).unwrap() as u16, height - 1)].fg;
    color(label) == color("Help")
}

/// Press each key and check its reason on the status row; the page stays.
fn gray_keys(app: &mut Ui<MemorySource>, page_now: AnalysisPage, keys: &[(KeyCode, &str)]) {
    for &(code, reason) in keys {
        key(app, code);
        assert_eq!(page(app), Some((page_now, 0)), "{code:?}");
        let frame = screen_cells(app, 80, 25);
        assert_eq!(status(&frame, 25, 80), reason, "{code:?}");
    }
}

#[test]
fn a_linear_object_with_too_many_pages_keeps_the_linear_window() {
    for lx in [false, true] {
        let mut fixture = linear::sample(lx);
        // The second object's 1100h bytes fill two pages, not three.
        linear::dword(&mut fixture, linear::OBJECTS + 24 + 16, 3);
        for bytes in with_both_stubs(fixture) {
            let mut app = linear_window(&bytes, lx);
            for (width, height) in [(80, 25), (100, 35)] {
                let frame = screen_cells(&mut app, width, height);
                let (left, top) = find(&frame, "║ Object table count");
                let rows = [
                    "║ Object table count             2 │ Page count                      2 ║",
                    "║ Starting EIP   00000001:00000010 │ Page size                00001000 ║",
                    if lx {
                        "║ Starting ESP   00000000:00000000 │ Page offset shift        00000004 ║"
                    } else {
                        "║ Starting ESP   00000000:00000000 │ Bytes on last page       00000060 ║"
                    },
                    "║ Fixup section size      00000000 │ Loader section size      000000C0 ║",
                    "║ Object table   000000C4/00000204 │ Object page     000000F4/00000234 ║",
                ];
                for (row, expected) in rows.into_iter().enumerate() {
                    assert_eq!(text(&frame, left, top + row as u16, 72), expected);
                }
                assert_eq!(
                    status(&frame, height, width),
                    "invalid linear executable object extent at file offset 0x21C"
                );
                assert_eq!(frame[(1, height - 2)].fg, Color::Yellow);
                assert_eq!(frame[(1, height - 2)].bg, Color::Blue);
                for label in ["Flags", "GoHdr", "Entry", "ObjTbl", "OldHdr", "EntDDB"] {
                    assert!(active(&frame, height, width, label), "{label}");
                }
                for label in ["Edit", "Import", "Export"] {
                    assert!(!active(&frame, height, width, label), "{label}");
                }
            }
            gray_keys(
                &mut app,
                AnalysisPage::Overview,
                &[
                    (KeyCode::F(3), UNCHECKED),
                    (KeyCode::F(7), UNCHECKED),
                    (KeyCode::F(9), UNCHECKED),
                ],
            );
            // ObjTbl lists every object; the second one's page count is red.
            key(&mut app, KeyCode::F(6));
            assert_eq!(page(&app), Some((AnalysisPage::LinearObjects, 0)));
            for (width, height) in [(80, 25), (100, 35)] {
                let frame = screen_cells(&mut app, width, height);
                let (x, y) = find(&frame, "1         1         3 00003000");
                assert_eq!(
                    text(&frame, x, y, 56),
                    "1         1         3 00003000 00010000 ..x..........x.x"
                );
                assert_eq!(
                    text(&frame, x, y + 1, 56),
                    "2         4         3 00001100 00030000 ..x...........xx"
                );
                // The selected row keeps its colors; the count below is red.
                assert_eq!(frame[(x + 20, y + 1)].fg, Color::Red);
                assert_eq!(frame[(x + 10, y + 1)].fg, Color::Blue);
                assert_eq!(frame[(x + 20, y)].fg, frame[(x, y)].fg);
                // The rows map nothing, so the cursor is never inside one.
                assert!(find(&frame, "═ Offset out ").1 > y + 1);
                assert_eq!(
                    status(&frame, height, width),
                    "invalid linear executable object extent at file offset 0x21C"
                );
            }
            // The arrows move; Enter maps nothing, so the table stays.
            key(&mut app, KeyCode::Down);
            key(&mut app, KeyCode::Enter);
            assert_eq!(page(&app), Some((AnalysisPage::LinearObjects, 1)));
            key(&mut app, KeyCode::Esc);
            assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
            // F2 explains the stored flags.
            key(&mut app, KeyCode::F(2));
            assert_eq!(page(&app), Some((AnalysisPage::LinearFlags, 0)));
            let flags = screen(&mut app, 80, 25);
            assert!(flags.contains("CPU type(0002)           80386"), "{flags}");
            assert!(flags.contains("Byte ordering    Little endian"), "{flags}");
            key(&mut app, KeyCode::Esc);
            assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
            // OldHdr opens the DOS stub panel, as HIEW does, with the parser's
            // message on the status row (HDR-06).
            key(&mut app, KeyCode::F(8));
            assert_eq!(page(&app), Some((AnalysisPage::DosStubHeader, 0)));
            let old = screen(&mut app, 100, 35);
            assert!(
                old.contains("Signature                           5A4D"),
                "{old}"
            );
            assert_eq!(
                status(&screen_cells(&mut app, 100, 35), 35, 100),
                "invalid linear executable object extent at file offset 0x21C"
            );
            key(&mut app, KeyCode::Esc);
            assert!(app.dialog.is_none());
            // GoHdr and Entry follow stored offsets and keep Hex.
            key(&mut app, KeyCode::F(8));
            key(&mut app, KeyCode::F(4));
            assert!(app.dialog.is_none());
            assert_eq!(app.editor.cursor(), FileOffset::new(linear::HEADER as u64));
            assert_eq!(app.top, linear::HEADER as u64);
            key(&mut app, KeyCode::F(8));
            key(&mut app, KeyCode::F(5));
            assert!(app.dialog.is_none());
            assert_eq!(app.editor.cursor(), FileOffset::new(linear::ENTRY as u64));
            assert_eq!(app.editor.mode(), ViewMode::Hex);
            assert_unchanged(&mut app, &bytes);
        }
    }
}

#[test]
fn a_linear_page_size_that_fails_its_check_is_red_and_maps_no_entry() {
    for lx in [false, true] {
        let mut fixture = linear::sample(lx);
        linear::dword(&mut fixture, linear::HEADER + 0x28, 0x1800);
        for bytes in with_both_stubs(fixture) {
            let mut app = linear_window(&bytes, lx);
            for (width, height) in [(80, 25), (100, 35)] {
                let frame = screen_cells(&mut app, width, height);
                let (left, top) = find(&frame, "║ Starting EIP");
                assert_eq!(
                    text(&frame, left, top, 72),
                    "║ Starting EIP   00000001:00000010 │ Page size                00001800 ║"
                );
                assert_eq!(frame[(left + 62, top)].fg, Color::Red);
                assert_eq!(frame[(left + 62, top)].bg, Color::Gray);
                assert_eq!(frame[(left + 30, top)].fg, Color::Black);
                assert!(
                    status(&frame, height, width).contains("page size"),
                    "{}",
                    status(&frame, height, width)
                );
                assert!(!active(&frame, height, width, "Entry"));
                assert!(active(&frame, height, width, "ObjTbl"));
            }
            gray_keys(
                &mut app,
                AnalysisPage::Overview,
                &[(
                    KeyCode::F(5),
                    "The page size, page map or data pages are not stored or not valid",
                )],
            );
            assert_unchanged(&mut app, &bytes);
        }
    }
}

#[test]
fn a_truncated_linear_header_marks_missing_bytes() {
    for lx in [false, true] {
        let mut fixture = linear::sample(lx);
        fixture.truncate(linear::HEADER + 0x45);
        for bytes in with_both_stubs(fixture) {
            let mut app = linear_window(&bytes, lx);
            for (width, height) in [(80, 25), (100, 35)] {
                let frame = screen_cells(&mut app, width, height);
                let (left, top) = find(&frame, "║ Object table count");
                assert_eq!(
                    text(&frame, left, top, 72),
                    "║ Object table count      ??????02 │ Page count                      2 ║"
                );
                assert_eq!(
                    text(&frame, left, top + 4, 72),
                    "║ Object table   000000C4/00000204 │ Object page     ????????/???????? ║"
                );
                assert_eq!(
                    text(&frame, left, top + 15, 72),
                    "║ Debug info     ????????/???????? │ Debug length             ???????? ║"
                );
                // Missing bytes are not failures: they keep the window's colors.
                assert_eq!(frame[(left + 33, top)].fg, Color::Black);
                assert!(
                    status(&frame, height, width).starts_with("truncated or out-of-range"),
                    "{}",
                    status(&frame, height, width)
                );
                for label in ["Flags", "GoHdr", "OldHdr"] {
                    assert!(active(&frame, height, width, label), "{label}");
                }
                for label in ["Edit", "Entry", "ObjTbl", "Import", "Export"] {
                    assert!(!active(&frame, height, width, label), "{label}");
                }
            }
            gray_keys(
                &mut app,
                AnalysisPage::Overview,
                &[
                    (KeyCode::F(6), "The object table is not stored"),
                    (
                        KeyCode::F(5),
                        "The entry object is not in the stored object table",
                    ),
                ],
            );
            // The stored flags still open F2; the missing fields show `??`.
            key(&mut app, KeyCode::F(2));
            let flags = screen(&mut app, 80, 25);
            assert!(flags.contains("Module flags          00000000"), "{flags}");
            assert!(flags.contains("NonRes checksum    ????????"), "{flags}");
            key(&mut app, KeyCode::Esc);
            key(&mut app, KeyCode::Esc);
            assert!(app.dialog.is_none());
            assert_unchanged(&mut app, &bytes);
        }
    }
}
