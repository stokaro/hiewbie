//! Hiewbie's window for the explicit DOS COM interpretation (UX register
//! COM-01, #957): the frame, colors and key bar of HIEW's MZ window over the
//! program mapping, at 80x25 and 100x35.
use super::*;

const HELLO: &[u8] = b"\xb4\x09\xba\x08\x01\xcd\x21\xc3Hello$";
const SIZES: [(u16, u16); 2] = [(80, 25), (100, 35)];

fn com(bytes: &[u8]) -> Ui<MemorySource> {
    let mut app = ui(bytes);
    app.dispatch(Command::SetDosCom(true));
    key(&mut app, KeyCode::F(8));
    app
}

fn text(cells: &ratatui::buffer::Buffer, x: u16, y: u16, width: u16) -> String {
    (x..x + width).map(|x| cells[(x, y)].symbol()).collect()
}

/// The seven rows of the window, as drawn inside its frame.
fn rows(app: &mut Ui<MemorySource>, width: u16, height: u16) -> Vec<String> {
    let cells = screen_cells(app, width, height);
    let x = 18 + (width - 80) / 2;
    let top = (0..height)
        .find(|&y| cells[(x, y)].symbol() == "╔")
        .expect("the COM window frame");
    (top + 1..top + 8).map(|y| text(&cells, x, y, 44)).collect()
}

fn row(label: &str, value: &str) -> String {
    format!("║ {label:<28}{value:>12} ║")
}

#[test]
fn com_window_takes_the_mz_frame_and_keys_at_80x25_and_100x35() {
    for (width, height) in SIZES {
        let x = 18 + (width - 80) / 2;
        let mut app = com(HELLO);
        let cells = screen_cells(&mut app, width, height);
        // A 7-row panel and the decoder rows, centered where HIEW centers its
        // 14-row MZ window.
        let top = (height - 11) / 2;
        assert_eq!(
            text(&cells, x, top, 44),
            "╔══════════════ at 00000000 ═══════════════╗",
            "{width}x{height}"
        );
        assert_eq!(text(&cells, x, top + 8, 2), "╟─");
        assert_eq!(
            text(&cells, x, top + 9, 44),
            "║ Decoder                x86-16 (built-in) ║"
        );
        assert_eq!(text(&cells, x, top + 10, 2), "╚═");
        assert_eq!(
            rows(&mut app, width, height),
            [
                row("Program size", "0000000E"),
                row("Mapped bytes", "0000000E"),
                row("Bytes past the segment", "00000000"),
                row("First address, PSP-relative", "PSP:0100"),
                row("Last address, PSP-relative", "PSP:010D"),
                row("CS:IP, PSP-relative", "PSP:0100"),
                row("Entry file offset", "00000000"),
            ]
        );
        // The colors of HIEW's MZ window, as hiewbie draws it on the same
        // bytes without the COM interpretation (FK-19).
        let mut raw = ui(HELLO);
        key(&mut raw, KeyCode::F(8));
        let mz = screen_cells(&mut raw, width, height);
        let mz_top = (0..height).find(|&y| mz[(x, y)].symbol() == "╔").unwrap();
        for dx in [0, 1, 2, 30, 43] {
            for (y, mz_y) in [(top, mz_top), (top + 1, mz_top + 1)] {
                let (a, b) = (&cells[(x + dx, y)], &mz[(x + dx, mz_y)]);
                assert_eq!((a.fg, a.bg), (b.fg, b.bg), "{width}x{height} {dx}");
            }
        }
        let footer = screen(&mut app, width, height);
        let footer = footer.lines().last().unwrap();
        assert!(footer.starts_with(" 1Help "), "{footer}");
        assert!(footer.contains("5Entry"), "{footer}");
        for label in ["GoOvr", "Edit", "Image", "NewExe", "NewHdr", "GoHdr"] {
            assert!(!footer.contains(label), "{footer}");
        }
    }
    // F5 goes to the program at PSP:0100, which is file offset 0.
    let mut app = ui(HELLO);
    app.dispatch(Command::SetDosCom(true));
    app.dispatch(Command::Goto(FileOffset::new(9)));
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(5));
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor(), FileOffset::new(0));
    assert_unchanged(&mut app, HELLO);
}

#[test]
fn com_window_marks_an_empty_program_and_keeps_entry_gray() {
    for (width, height) in SIZES {
        let mut app = com(&[]);
        assert_eq!(
            rows(&mut app, width, height),
            [
                row("Program size", "00000000"),
                row("Mapped bytes", "00000000"),
                row("Bytes past the segment", "00000000"),
                row("First address, PSP-relative", "none"),
                row("Last address, PSP-relative", "none"),
                row("CS:IP, PSP-relative", "PSP:0100"),
                row("Entry file offset", "none"),
            ]
        );
        let entry = |app: &mut Ui<MemorySource>| {
            let cells = screen_cells(app, width, height);
            let footer = screen(app, width, height);
            let x = footer.lines().last().unwrap().find("Entry").unwrap() as u16;
            let cell = &cells[(x, height - 1)];
            (cell.fg, cell.bg)
        };
        let mut enabled = com(HELLO);
        assert_ne!(entry(&mut app), entry(&mut enabled), "{width}x{height}");
        key(&mut app, KeyCode::F(5));
        assert!(app.dialog.is_some());
        assert_eq!(app.editor.cursor(), FileOffset::new(0));
    }
}

#[test]
fn com_window_counts_bytes_past_the_segment_without_wrapping() {
    for (len, mapped, past, last) in [
        (1, "00000001", "00000000", "PSP:0100"),
        (0xff00, "0000FF00", "00000000", "PSP:FFFF"),
        (0xff10, "0000FF00", "00000010", "PSP:FFFF"),
        (0x2_0000, "0000FF00", "00010100", "PSP:FFFF"),
    ] {
        let mut app = com(&vec![0x90; len]);
        for (width, height) in SIZES {
            let rows = rows(&mut app, width, height);
            assert_eq!(rows[0], row("Program size", &format!("{len:08X}")));
            assert_eq!(rows[1], row("Mapped bytes", mapped), "{len:X}");
            assert_eq!(rows[2], row("Bytes past the segment", past), "{len:X}");
            assert_eq!(rows[4], row("Last address, PSP-relative", last), "{len:X}");
            assert_eq!(rows[6], row("Entry file offset", "00000000"));
        }
    }
}
