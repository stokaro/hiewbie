//! The NetWare window over the tolerant reading of a NetWare header that
//! strict parsing refused (UX register HDR-05, #1037).
//!
//! The window keeps HIEW 8.63's NetWare summary frame, colors and keys.
//! Missing bytes show as `??`, a stored value that fails its check is red,
//! and the parser's message is on the status row.

use ratatui::buffer::Buffer;

use super::analysis::AnalysisPage;
use super::structures::netware;
use super::*;

const UNCHECKED: &str = "The header failed its checks; the status row says why";

/// Open the NetWare window in Hex over the tolerant reading.
fn netware_window(bytes: &[u8], format: BinaryFormat) -> Ui<MemorySource> {
    let mut app = ui(bytes);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    assert!(app.editor.executable().is_none());
    let reading = app.editor.header_inspection().map(|image| image.format);
    assert_eq!(reading, Some(format));
    assert_eq!(page(&app), Some(AnalysisPage::Overview));
    app
}

fn page(app: &Ui<MemorySource>) -> Option<AnalysisPage> {
    match &app.dialog {
        Some(Dialog::Analysis(dialog)) => Some(dialog.page),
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

/// Whether the first cell of `needle` is red, the color of a value that
/// fails its check.
fn red(frame: &Buffer, needle: &str) -> bool {
    let (x, y) = find(frame, needle);
    frame[(x, y)].fg == Color::Red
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

/// The summary rows below the frame's top edge.
fn rows(frame: &Buffer) -> Vec<String> {
    let (left, top) = find(frame, "╔");
    (1..=11)
        .map(|row| text(frame, left, top + row, 70))
        .collect()
}

/// Press each key and check its reason on the status row; the page stays.
fn gray_keys(app: &mut Ui<MemorySource>, keys: &[(KeyCode, bool, &str)]) {
    for &(code, ctrl, reason) in keys {
        if ctrl {
            control(app, code);
        } else {
            key(app, code);
        }
        assert_eq!(page(app), Some(AnalysisPage::Overview), "{code:?}");
        let frame = screen_cells(app, 80, 25);
        assert_eq!(status(&frame, 25, 80), reason, "{code:?}");
    }
}

#[test]
fn overlapping_netware_payloads_keep_the_netware_window() {
    let mut fixture = netware::netware(1);
    // The data starts inside the code.
    netware::put32(&mut fixture, 50, netware::CODE as u32 + 0x10);
    let mut app = netware_window(&fixture, BinaryFormat::Lan);
    for (width, height, left, top) in [(80, 25, 5, 6), (100, 35, 15, 11)] {
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(find(&frame, "╔"), (left, top));
        assert_eq!(find(&frame, "╚"), (left, top + 12));
        let expected = [
            "║ Description: Generated example                                     ║",
            "║ Screen name:                                                       ║",
            "║ Thread name:                                                       ║",
            "║ Name                FIXTURE.LAN │ Module version          00000004 ║",
            "║ Type                 LAN driver │ Unload        00000018(00000118) ║",
            "║ Start        00000004(00000104) │ Exit          00000010(00000110) ║",
            "║ Stack allocation           4096 │ Size of uninit data           48 ║",
            "║ Code        00000100[       32] │ Data         00000110[       16] ║",
            "║ Custom      00000142[        8] │ Autoload     00000000[        0] ║",
            "║ Fixup       00000000[        0] │ Public       00000000[        0] ║",
            "║ Import      00000000[        0] │ Export       00000000[        0] ║",
        ];
        assert_eq!(rows(&frame), expected);
        assert!(red(&frame, "00000110[       16]"));
        assert!(!red(&frame, "00000100[       32]"));
        assert!(!red(&frame, "FIXTURE.LAN"));
        assert_eq!(
            status(&frame, height, width),
            "overlapping NetWare payload ranges at file offset 0x110"
        );
        assert_eq!(frame[(1, height - 2)].fg, Color::Yellow);
        assert_eq!(frame[(1, height - 2)].bg, Color::Blue);
        for label in ["Flags", "Unload", "Entry", "Exit"] {
            assert!(active(&frame, height, width, label), "{label}");
        }
        for label in ["Edit", "Librar"] {
            assert!(!active(&frame, height, width, label), "{label}");
        }
    }
    gray_keys(
        &mut app,
        &[
            (KeyCode::F(3), false, UNCHECKED),
            (KeyCode::F(7), false, UNCHECKED),
            (
                KeyCode::F(10),
                true,
                "No file-backed NetWare initialized data",
            ),
        ],
    );
    // The flags panel opens over the summary; Esc returns to it.
    key(&mut app, KeyCode::F(2));
    assert_eq!(page(&app), Some(AnalysisPage::NetwareFlags));
    let flags = screen(&mut app, 80, 25);
    assert!(flags.contains("Module flags: 00000000"), "{flags}");
    assert!(flags.contains("2: Syncronize       :No"), "{flags}");
    key(&mut app, KeyCode::Esc);
    assert_eq!(page(&app), Some(AnalysisPage::Overview));
    // The procedures and the code map through the stored code.
    for (code, ctrl, target) in [
        (KeyCode::F(5), false, netware::ENTRY),
        (KeyCode::F(4), false, netware::CODE + 0x18),
        (KeyCode::F(6), false, netware::EXIT),
        (KeyCode::F(9), true, netware::CODE),
        (KeyCode::F(2), true, netware::CUSTOM),
    ] {
        if ctrl {
            control(&mut app, code);
        } else {
            key(&mut app, code);
        }
        assert!(app.dialog.is_none(), "{code:?}");
        assert_eq!(app.editor.cursor().get(), target as u64, "{code:?}");
        key(&mut app, KeyCode::F(8));
    }
    assert_unchanged(&mut app, &fixture);
}

#[test]
fn netware_values_that_fail_their_checks_are_red() {
    let mut fixture = netware::netware(0);
    netware::put32(&mut fixture, 24, 5);
    netware::put32(&mut fixture, 122, 9);
    fixture[28] = 13;
    // The code starts inside the variable header.
    netware::put32(&mut fixture, 42, 0x90);
    let mut app = netware_window(&fixture, BinaryFormat::Nlm);
    for (width, height) in [(80, 25), (100, 35)] {
        let frame = screen_cells(&mut app, width, height);
        let rows = rows(&frame);
        assert_eq!(
            rows[3],
            "║ Name                FIXTURE.NLM │ Module version          00000005 ║"
        );
        assert_eq!(
            rows[4],
            "║ Type                   00000009 │ Unload        00000018(--------) ║"
        );
        assert_eq!(
            rows[5],
            "║ Start        00000004(--------) │ Exit          00000010(--------) ║"
        );
        for value in ["FIXTURE.NLM", "00000005", "00000009", "00000090[       32]"] {
            assert!(red(&frame, value), "{value}");
        }
        assert!(!red(&frame, "00000004(--------)"));
        // The message is cut at the screen's last column.
        let message =
            "format inspection does not yet support NetWare fixed header version other than 4";
        let shown = &message[..message.len().min(usize::from(width) - 1)];
        assert_eq!(status(&frame, height, width), shown.trim_end());
        for label in ["Unload", "Entry", "Exit"] {
            assert!(!active(&frame, height, width, label), "{label}");
        }
    }
    gray_keys(
        &mut app,
        &[
            (
                KeyCode::F(5),
                false,
                "Only a version 4 header has a checked start procedure",
            ),
            (
                KeyCode::F(4),
                false,
                "Only a version 4 header has a checked check-unload procedure",
            ),
            (KeyCode::F(9), true, "No file-backed NetWare code"),
        ],
    );
    assert_unchanged(&mut app, &fixture);
}

#[test]
fn a_truncated_netware_header_marks_missing_bytes() {
    let mut fixture = netware::netware(2);
    fixture.truncate(150);
    let mut app = netware_window(&fixture, BinaryFormat::Dsk);
    for (width, height) in [(80, 25), (100, 35)] {
        let frame = screen_cells(&mut app, width, height);
        let rows = rows(&frame);
        assert_eq!(
            rows[1],
            "║ Screen name: ??                                                    ║"
        );
        assert_eq!(
            rows[2],
            "║ Thread name: ??                                                    ║"
        );
        assert_eq!(
            rows[6],
            "║ Stack allocation       ??????00 │ Size of uninit data           48 ║"
        );
        assert!(red(&frame, "00000100[       32]"));
        assert_eq!(
            status(&frame, height, width),
            "truncated or out-of-range structure at file offset 0xA2"
        );
        assert!(active(&frame, height, width, "Flags"));
    }
    gray_keys(
        &mut app,
        &[(
            KeyCode::F(5),
            false,
            "The code offset or size is not stored or not valid",
        )],
    );
    assert_unchanged(&mut app, &fixture);

    // Cut inside the fixed header: the flags are not stored.
    let mut fixture = netware::netware(0);
    fixture.truncate(100);
    let mut app = netware_window(&fixture, BinaryFormat::Nlm);
    for (width, height) in [(80, 25), (100, 35)] {
        let frame = screen_cells(&mut app, width, height);
        let rows = rows(&frame);
        assert_eq!(
            rows[0],
            "║ Description: ??                                                    ║"
        );
        assert_eq!(
            rows[5],
            "║ Start        ????????(--------) │ Exit          ????????(--------) ║"
        );
        assert_eq!(
            rows[10],
            "║ Import      00000000[        0] │ Export       00000000[ ????0000] ║"
        );
        assert!(!active(&frame, height, width, "Flags"));
    }
    gray_keys(
        &mut app,
        &[
            (
                KeyCode::F(2),
                false,
                "The module flags are not stored or not valid",
            ),
            (
                KeyCode::F(5),
                false,
                "The start offset is not stored or not valid",
            ),
        ],
    );
    assert_unchanged(&mut app, &fixture);
}
