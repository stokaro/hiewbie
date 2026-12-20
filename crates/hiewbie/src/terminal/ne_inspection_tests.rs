//! The NE window over the tolerant reading of an NE header that strict
//! parsing refused (UX register HDR-05, #1037).
//!
//! The window keeps HIEW 8.63's NE summary frame, colors and keys. Missing
//! bytes show as `??`, a stored value that fails its check is red, and the
//! parser's message is on the status row. Each case runs behind the
//! fixture's valid DOS stub, where strict parsing keeps the file a DOS
//! program, and behind a DOS header that fails too.

use ratatui::buffer::Buffer;

use super::analysis::AnalysisPage;
use super::structures::ne;
use super::*;

const UNCHECKED: &str = "The header failed its checks; the status row says why";

/// The fixture as given, and with a DOS header that fails its checks.
fn with_both_stubs(bytes: Vec<u8>) -> [Vec<u8>; 2] {
    let mut broken = bytes.clone();
    ne::put16(&mut broken, 4, 0);
    [bytes, broken]
}

/// Open the NE window in Hex, and check which reading stands for the file.
fn ne_window(bytes: &[u8]) -> Ui<MemorySource> {
    let mut app = ui(bytes);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    let program = app.editor.executable().map(|image| image.format);
    assert_eq!(program.is_some(), bytes[4] != 0, "{program:?}");
    assert!(program.is_none_or(|format| format == BinaryFormat::Mz));
    let reading = app.editor.header_inspection().map(|image| image.format);
    assert_eq!(reading, Some(BinaryFormat::Ne));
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
fn gray_keys(app: &mut Ui<MemorySource>, page_now: AnalysisPage, keys: &[(KeyEvent, &str)]) {
    for &(event, reason) in keys {
        app.key(event);
        assert_eq!(page(app), Some((page_now, 0)), "{event:?}");
        let frame = screen_cells(app, 80, 25);
        assert_eq!(status(&frame, 25, 80), reason, "{event:?}");
    }
}

fn plain(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

#[test]
fn an_ne_segment_past_the_end_keeps_the_ne_window() {
    let mut fixture = ne::ne();
    // The data segment's 110h bytes at 300h run past the end of the file.
    ne::put16(&mut fixture, ne::SEGMENTS + 8 + 2, 0x110);
    for bytes in with_both_stubs(fixture) {
        let mut app = ne_window(&bytes);
        for (width, height) in [(80, 25), (100, 35)] {
            let frame = screen_cells(&mut app, width, height);
            let (left, top) = find(&frame, "║ Count of file segments");
            assert_eq!(
                text(&frame, left, top, 72),
                "║ Count of file segments         4 │ OS type         (0002)    Windows ║"
            );
            assert_eq!(
                text(&frame, left, top + 2, 72),
                "║ CS:IP setting          0001:0004 │ Checksum                 00000000 ║"
            );
            assert_eq!(
                text(&frame, left, top + 6, 72),
                "║ Segment table      0040/000000C0 │                                   ║"
            );
            assert_eq!(
                status(&frame, height, width),
                "truncated or out-of-range structure at file offset 0x300"
            );
            assert_eq!(frame[(1, height - 2)].fg, Color::Yellow);
            assert_eq!(frame[(1, height - 2)].bg, Color::Blue);
            for label in ["Flags", "GoHdr", "Entry", "SegTbl", "OldHdr"] {
                assert!(active(&frame, height, width, label), "{label}");
            }
            for label in ["Edit", "ModRef", "Export", "SelfLd"] {
                assert!(!active(&frame, height, width, label), "{label}");
            }
        }
        gray_keys(
            &mut app,
            AnalysisPage::Overview,
            &[
                (plain(KeyCode::F(3)), UNCHECKED),
                (plain(KeyCode::F(7)), UNCHECKED),
                (plain(KeyCode::F(9)), UNCHECKED),
                (plain(KeyCode::F(10)), UNCHECKED),
            ],
        );
        // SegTbl lists every descriptor; the data segment's length is red.
        key(&mut app, KeyCode::F(6));
        assert_eq!(page(&app), Some((AnalysisPage::NeSegments, 0)));
        for (width, height) in [(80, 25), (100, 35)] {
            let frame = screen_cells(&mut app, width, height);
            let (x, y) = find(&frame, "1/0001 CODE");
            assert_eq!(
                text(&frame, x, y, 61),
                "1/0001 CODE 00000200-00000220 0020 0020 0020 ................"
            );
            assert_eq!(
                text(&frame, x, y + 1, 61),
                "2/0002 DATA 00000300-00000410 0030 0110 0020 ...............x"
            );
            assert_eq!(
                text(&frame, x, y + 3, 61),
                "4/0004 DATA 00000320-00000330 0032 0010 0020 ............x..x"
            );
            // The selected row keeps its colors; the length below is red.
            assert_eq!(frame[(x + 35, y + 1)].fg, Color::Red);
            assert_eq!(frame[(x + 30, y + 1)].fg, Color::Blue);
            assert_eq!(frame[(x + 35, y)].fg, frame[(x, y)].fg);
            // The rows map nothing, so the cursor is never inside one.
            assert!(find(&frame, "═ Offset out ").1 > y + 3);
        }
        // The arrows move; Enter maps nothing, so the table stays.
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Enter);
        assert_eq!(page(&app), Some((AnalysisPage::NeSegments, 1)));
        key(&mut app, KeyCode::End);
        assert_eq!(page(&app), Some((AnalysisPage::NeSegments, 3)));
        key(&mut app, KeyCode::Esc);
        assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
        // F2 explains the stored flags.
        key(&mut app, KeyCode::F(2));
        assert_eq!(page(&app), Some((AnalysisPage::NeFlags, 0)));
        assert!(screen(&mut app, 80, 25).contains("Program flags: 00"));
        key(&mut app, KeyCode::Esc);
        // OldHdr opens the DOS stub panel, as HIEW does, with the NE
        // parser's message on the status row (HDR-06).
        key(&mut app, KeyCode::F(8));
        assert_eq!(page(&app), Some((AnalysisPage::DosStubHeader, 0)));
        let old = screen(&mut app, 100, 35);
        assert!(
            old.contains("Signature                           5A4D"),
            "{old}"
        );
        assert_eq!(
            status(&screen_cells(&mut app, 100, 35), 35, 100),
            "truncated or out-of-range structure at file offset 0x300"
        );
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none());
        // GoHdr, SegRaw and Entry follow stored offsets and keep Hex.
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(4));
        assert!(app.dialog.is_none());
        assert_eq!(app.editor.cursor(), FileOffset::new(ne::HEADER as u64));
        assert_eq!(app.top, ne::HEADER as u64);
        key(&mut app, KeyCode::F(8));
        control(&mut app, KeyCode::F(2));
        assert_eq!(app.editor.cursor(), FileOffset::new(ne::SEGMENTS as u64));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(5));
        assert!(app.dialog.is_none());
        assert_eq!(app.editor.cursor(), FileOffset::new(ne::ENTRY as u64));
        assert_eq!(app.editor.mode(), ViewMode::Hex);
        assert_unchanged(&mut app, &bytes);
    }
}

#[test]
fn an_ne_shift_that_fails_its_check_is_red_and_places_no_segment() {
    let mut fixture = ne::ne();
    ne::put16(&mut fixture, ne::HEADER + 0x32, 49);
    for bytes in with_both_stubs(fixture) {
        let mut app = ne_window(&bytes);
        for (width, height) in [(80, 25), (100, 35)] {
            let frame = screen_cells(&mut app, width, height);
            let (left, top) = find(&frame, "║ Segment alignment shift");
            assert_eq!(
                text(&frame, left, top, 36),
                "║ Segment alignment shift       49 │"
            );
            assert_eq!(frame[(left + 33, top)].fg, Color::Red);
            assert_eq!(frame[(left + 33, top)].bg, Color::Gray);
            assert_eq!(frame[(left + 2, top)].fg, Color::Black);
            assert_eq!(frame[(left + 33, top + 1)].fg, Color::Black);
            assert_eq!(
                status(&frame, height, width),
                "NE sector alignment shift overflows a file offset at file offset 0xB2"
            );
            assert!(!active(&frame, height, width, "Entry"));
        }
        gray_keys(
            &mut app,
            AnalysisPage::Overview,
            &[(
                plain(KeyCode::F(5)),
                "The segment that holds the entry is not stored or not valid",
            )],
        );
        // No area can be placed: it shows dashes in red, apart from the
        // segment without file data.
        key(&mut app, KeyCode::F(6));
        let frame = screen_cells(&mut app, 80, 25);
        let (x, y) = find(&frame, "1/0001 CODE");
        assert_eq!(
            text(&frame, x, y + 1, 61),
            "2/0002 DATA ----------------- 0030 0010 0020 ...............x"
        );
        assert_eq!(frame[(x + 12, y + 1)].fg, Color::Red);
        assert_eq!(text(&frame, x, y + 2, 29), "3/0003 DATA 00000000-00000000");
        assert_eq!(frame[(x + 12, y + 2)].fg, Color::Blue);
        assert_unchanged(&mut app, &bytes);
    }
}

#[test]
fn a_truncated_ne_header_marks_missing_bytes() {
    let mut fixture = ne::ne();
    fixture.truncate(ne::HEADER + 0x1d);
    for bytes in with_both_stubs(fixture) {
        let mut app = ne_window(&bytes);
        for (width, height) in [(80, 25), (100, 35)] {
            let frame = screen_cells(&mut app, width, height);
            let (left, top) = find(&frame, "║ Count of file segments");
            assert_eq!(
                text(&frame, left, top, 72),
                "║ Count of file segments      ??04 │ OS type         (00??)            ║"
            );
            assert_eq!(
                text(&frame, left, top + 1, 72),
                "║ Segment alignment shift     ???? │ Linker version               5.00 ║"
            );
            assert_eq!(
                text(&frame, left, top + 6, 72),
                "║ Segment table      ????/???????? │                                   ║"
            );
            assert_eq!(
                text(&frame, left, top + 12, 72),
                "║ Non-resident Names      ???????? │ Size of non-res.name         ???? ║"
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
            for label in ["Edit", "Entry", "SegTbl", "ModRef", "Export", "SelfLd"] {
                assert!(!active(&frame, height, width, label), "{label}");
            }
        }
        gray_keys(
            &mut app,
            AnalysisPage::Overview,
            &[
                (plain(KeyCode::F(6)), "The segment table is not stored"),
                (
                    KeyEvent::new(KeyCode::F(2), KeyModifiers::CONTROL),
                    "No file-backed NE segment table",
                ),
                (
                    plain(KeyCode::F(5)),
                    "CS names no segment that the table stores",
                ),
            ],
        );
        // The stored flags still open F2.
        key(&mut app, KeyCode::F(2));
        let flags = screen(&mut app, 80, 25);
        assert!(flags.contains("Program flags: 00"), "{flags}");
        assert!(flags.contains("0037:           Other flags: ??"), "{flags}");
        key(&mut app, KeyCode::Esc);
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none());
        assert_unchanged(&mut app, &bytes);
    }
}
