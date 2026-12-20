//! Checks that #1037 asks of every format whose header fails its checks
//! (UX register HDR-05): no field of the tolerant reading reaches an editor
//! or a save, Help explains the `??` and red cells, and a universal Mach-O
//! cut inside its directory marks the missing bytes.

use ratatui::buffer::Buffer;

use super::analysis::AnalysisPage;
use super::pe_navigation::{OPTIONAL, pe32};
use super::structures::corpus::{elf, macho, te};
use super::structures::{ne, netware};
use super::*;
use crate::terminal::linear_fixture as linear;

const X86_64: u32 = 0x0100_0007;

fn text(frame: &Buffer, x: u16, y: u16, width: u16) -> String {
    (x..x + width).map(|x| frame[(x, y)].symbol()).collect()
}

fn cut(mut bytes: Vec<u8>, len: usize) -> Vec<u8> {
    bytes.truncate(len);
    bytes
}

/// One file of each format, cut inside its fixed header where the format's
/// own window test cuts it.
fn truncated() -> Vec<(&'static str, Vec<u8>)> {
    let mut program = vec![0; 0x200];
    program[..2].copy_from_slice(b"MZ");
    program[4] = 1;
    program[8] = 2;
    program[20] = 0x10;
    vec![
        ("TE", cut(te::te32(), 39)),
        ("PE", cut(pe32(), OPTIONAL + 58)),
        ("ELF", cut(elf::elf(64, false, 2), 50)),
        ("MZ", cut(program, 11)),
        ("Mach-O", cut(macho::main_entry(X86_64, false), 22)),
        ("universal Mach-O", cut(macho::fat_objects(false, true), 30)),
        ("NE", cut(ne::ne(), ne::HEADER + 0x1d)),
        ("LE", cut(linear::sample(false), linear::HEADER + 0x45)),
        ("LX", cut(linear::sample(true), linear::HEADER + 0x45)),
        ("NetWare", cut(netware::netware(2), 150)),
    ]
}

/// F8 in Hex opens the format's window over the tolerant reading.
fn window(name: &str, bytes: &[u8]) -> Ui<MemorySource> {
    let mut app = ui(bytes);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    assert!(app.editor.header_inspection().is_some(), "{name}");
    assert!(
        matches!(app.dialog, Some(Dialog::Analysis(_))),
        "{name}: F8 opens the window"
    );
    app
}

fn page(app: &Ui<MemorySource>) -> Option<AnalysisPage> {
    match &app.dialog {
        Some(Dialog::Analysis(dialog)) => Some(dialog.page),
        _ => None,
    }
}

/// Edit, typed values and Update reach no byte through a field that the file
/// does not store, and nothing is left to save.
#[test]
fn no_field_of_a_truncated_header_reaches_an_editor_or_a_save() {
    for (name, bytes) in truncated() {
        let mut app = window(name, &bytes);
        let opened = page(&app);
        for code in [
            KeyCode::F(3),
            KeyCode::Char('1'),
            KeyCode::Char('A'),
            KeyCode::F(9),
        ] {
            key(&mut app, code);
            assert!(!app.editor.is_editing(), "{name}: {code:?}");
            assert!(!app.editor.document().is_dirty(), "{name}: {code:?}");
        }
        assert_eq!(page(&app), opened, "{name}: the window stays");
        for _ in 0..4 {
            if app.dialog.is_some() {
                key(&mut app, KeyCode::Esc);
            }
        }
        assert!(app.dialog.is_none(), "{name}");
        assert_unchanged(&mut app, &bytes);
    }
}

/// Help in each window says what `??` and red values mean (HDR-05).
#[test]
fn help_in_each_header_window_explains_missing_and_failing_values() {
    for (name, bytes) in truncated() {
        let mut app = window(name, &bytes);
        key(&mut app, KeyCode::F(1));
        // A wide screen keeps each note on one row.
        let mut help = String::new();
        for _ in 0..8 {
            help.push_str(&screen(&mut app, 240, 60));
            key(&mut app, KeyCode::PageDown);
        }
        assert!(
            help.contains("?? marks a byte past the end of the file"),
            "{name}: {help}"
        );
        assert!(help.contains("fails its check"), "{name}");
    }
}

/// A universal Mach-O cut inside its second directory row keeps the stored
/// row, marks the missing bytes with `??` and gives the parser's message.
#[test]
fn a_universal_directory_cut_inside_a_row_marks_its_missing_bytes() {
    let bytes = cut(macho::fat_objects(false, true), 30);
    let mut app = window("universal Mach-O", &bytes);
    assert_eq!(page(&app), Some(AnalysisPage::Slices));
    let first = "║ 00001000 00000800  4096   X86_64       00000000 ║";
    for (width, height, left, top) in [(80, 25, 14, 12), (100, 35, 24, 17)] {
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(
            text(&frame, left, top - 1, 51),
            "╔═ Offset    Size   Align  Cputype   CpuSubtype  ═╗"
        );
        assert_eq!(text(&frame, left, top, 51), first);
        // The second row keeps the two stored bytes of its CPU type.
        assert_eq!(
            text(&frame, left, top + 1, 51),
            "║ ???????? ????????    ?? 0100????       ???????? ║"
        );
        // The first member ends past the end of the file: its size is red.
        assert_eq!(frame[(left + 11, top)].fg, Color::Red);
        assert_ne!(frame[(left + 2, top)].fg, Color::Red);
        assert_eq!(
            text(&frame, 1, height - 2, 54),
            "truncated or out-of-range structure at file offset 0x8"
        );
    }
    // Neither member has a header to read. Enter shows HIEW's alert for a
    // member that starts too close to the end of the file (MACHO-04); after
    // it the status row says why the member is not read, and nothing is
    // edited.
    for (row, message) in [
        (0, "universal member 0 has no thin Mach-O header to read"),
        (1, "universal member 1 has no thin Mach-O header to read"),
    ] {
        if row == 1 {
            key(&mut app, KeyCode::Down);
        }
        key(&mut app, KeyCode::Enter);
        let frame = screen_cells(&mut app, 80, 25);
        assert!(
            (0..25).any(|y| text(&frame, 0, y, 80).contains("Offset out file")),
            "{row}"
        );
        key(&mut app, KeyCode::Esc);
        assert_eq!(page(&app), Some(AnalysisPage::Slices));
        let frame = screen_cells(&mut app, 80, 25);
        assert_eq!(text(&frame, 1, 23, message.len() as u16), message);
    }
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    assert_unchanged(&mut app, &bytes);
}
