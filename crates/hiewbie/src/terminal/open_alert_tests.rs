//! HIEW 8.63's alerts on opening a damaged file, one after another, with the
//! progress window that HIEW leaves above some of them, and its alerts on
//! Enter in a universal member table (UX register HDR-08 to HDR-23 and
//! MACHO-04 to MACHO-07).

use ratatui::buffer::Buffer;

use super::analysis::AnalysisPage;
use super::*;

fn text(frame: &Buffer, x: u16, y: u16, width: u16) -> String {
    (x..x + width).map(|x| frame[(x, y)].symbol()).collect()
}

/// The status row, from column 1.
fn status(frame: &Buffer, height: u16, width: u16) -> String {
    text(frame, 1, height - 2, width - 1).trim_end().to_owned()
}

fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

const OPTIONAL: usize = 0x98;

/// A PE32+ of 800h bytes that strict parsing accepts, with `.text` at RVA
/// 1000h stored at 200h, and its import, resource and TLS directories at
/// RVA 9000h, which no section maps.
fn damaged_pe() -> Vec<u8> {
    let mut bytes = vec![0; 0x800];
    bytes[..2].copy_from_slice(b"MZ");
    put32(&mut bytes, 0x3c, 0x80);
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    bytes[0x84..0x86].copy_from_slice(&0x8664_u16.to_le_bytes());
    bytes[0x86..0x88].copy_from_slice(&1_u16.to_le_bytes());
    bytes[0x94..0x96].copy_from_slice(&0xf0_u16.to_le_bytes());
    bytes[0x96..0x98].copy_from_slice(&0x22_u16.to_le_bytes());
    bytes[OPTIONAL..OPTIONAL + 2].copy_from_slice(&0x20b_u16.to_le_bytes());
    bytes[OPTIONAL + 24..OPTIONAL + 32].copy_from_slice(&0x1_4000_0000_u64.to_le_bytes());
    for (field, value) in [
        (16, 0x1000),
        (32, 0x1000),
        (36, 0x200),
        (40, 6),
        (48, 6),
        (56, 0x2000),
        (60, 0x200),
        (108, 16),
    ] {
        put32(&mut bytes, OPTIONAL + field, value);
    }
    bytes[OPTIONAL + 68..OPTIONAL + 70].copy_from_slice(&3_u16.to_le_bytes());
    for index in [1, 2, 9] {
        put32(&mut bytes, OPTIONAL + 112 + 8 * index, 0x9000);
        put32(&mut bytes, OPTIONAL + 116 + 8 * index, 0x28);
    }
    let section = OPTIONAL + 0xf0;
    bytes[section..section + 5].copy_from_slice(b".text");
    for (field, value) in [
        (8, 0x600),
        (12, 0x1000),
        (16, 0x500),
        (20, 0x200),
        (36, 0x6000_0020),
    ] {
        put32(&mut bytes, section + field, value);
    }
    bytes[0x200] = 0xc3;
    bytes
}

/// Open `bytes` as the command line does, as `hiewbie cut.exe`.
fn opened(bytes: &[u8]) -> (Ui<FileSource>, tempfile::TempDir) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("cut.exe");
    std::fs::write(&path, bytes).unwrap();
    let (editor, pending) = open_document(FileSource::open(&path).unwrap(), true);
    let mut app = Ui::new_deferred(editor, "cut.exe".into());
    app.report_open_file_constraints(pending);
    (app, directory)
}

fn shown(app: &Ui<FileSource>) -> Vec<String> {
    match &app.dialog {
        Some(Dialog::OpenAlert { alerts, .. }) => {
            alerts.iter().map(|alert| alert.message.clone()).collect()
        }
        _ => Vec::new(),
    }
}

/// HIEW's alert frame of 44 by 3 cells at `left`, `top` with `message`
/// centered, the odd spare cell on the right.
fn assert_alert(frame: &Buffer, (left, top): (u16, u16), message: &str) {
    let spare = 42 - message.len();
    assert_eq!(
        text(frame, left, top + 1, 44),
        format!(
            "║{}{message}{}║",
            " ".repeat(spare / 2),
            " ".repeat(spare - spare / 2)
        )
    );
    assert_eq!(text(frame, left, top, 44), format!("╔{}╗", "═".repeat(42)));
    assert_eq!(text(frame, left + 43, top - 1, 3), "[x]");
    let cell = &frame[(left + 2, top + 1)];
    assert_eq!((cell.fg, cell.bg), (Color::LightYellow, Color::Red));
}

/// HIEW's progress window with `progress`: as wide as the text plus 16
/// cells, centered, three rows above the alert's window, which covers its
/// bottom rows.
fn assert_progress(frame: &Buffer, width: u16, alert_top: u16, progress: &str) {
    let surface = progress.len() as u16 + 16;
    let left = (width - surface) / 2;
    let top = alert_top - 4;
    assert_eq!(text(frame, left + surface - 3, top, 3), "[x]");
    assert_eq!(frame[(left + surface - 3, top)].fg, Color::DarkGray);
    assert_eq!(
        text(frame, left + 2, top + 1, surface - 4),
        format!("╔{}╗", "═".repeat(usize::from(surface) - 6))
    );
    assert_eq!(
        text(frame, left + 2, top + 2, surface - 4),
        format!("║     {progress}     ║")
    );
    for x in [left, left + 7, left + surface - 1] {
        let cell = &frame[(x, top + 2)];
        assert_eq!((cell.fg, cell.bg), (Color::LightYellow, Color::Green));
    }
    // A dim shadow two cells wide on the right.
    assert_eq!(frame[(left + surface, top + 1)].bg, Color::Black);
    assert_ne!(frame[(left - 1, top + 2)].bg, Color::Green);
}

#[test]
fn hiews_open_alerts_show_one_after_another_with_their_progress_windows() {
    let bytes = damaged_pe();
    let (mut app, _directory) = opened(&bytes);
    assert_eq!(
        shown(&app),
        ["Import: Invalid data", "Read error", "Tls: Read error"]
    );
    for (message, progress) in [
        ("Import: Invalid data", Some("Preparing import...")),
        ("Read error", Some("Preparing resource...")),
        ("Tls: Read error", None),
    ] {
        for (width, height, left, top) in [(80, 25, 18, 11), (100, 35, 28, 16)] {
            let frame = screen_cells(&mut app, width, height);
            assert_alert(&frame, (left, top), message);
            match progress {
                Some(progress) => assert_progress(&frame, width, top, progress),
                None => assert!(
                    (top - 4..top - 1).all(|y| text(&frame, 0, y, width).trim().is_empty()),
                    "{message}"
                ),
            }
            // HIEW has not drawn the file yet.
            assert_eq!(
                text(&frame, 0, 0, width),
                format!("     cut.exe{}", " ".repeat(usize::from(width) - 12))
            );
            assert_eq!(status(&frame, height, width), "");
        }
        // Any key closes one alert and does nothing else.
        key(&mut app, KeyCode::F(8));
    }
    // After the last one the parser's message about the first table that
    // an alert names stays on the status row.
    assert!(app.dialog.is_none());
    // Strict parsing accepts the file.
    assert!(app.editor.executable().is_some());
    let frame = screen_cells(&mut app, 100, 35);
    assert_eq!(
        status(&frame, 35, 100),
        "PE.Directory[1] Import: RVA 0x9000; size 0x28; RVA extent has no file-backed mapping"
    );
    assert_eq!(app.editor.document().source().len(), bytes.len() as u64);
}

#[test]
fn reload_shows_every_open_alert_again_and_reread_none() {
    use crate::startup::FileStartup;

    let (mut app, directory) = opened(&damaged_pe());
    for _ in 0..3 {
        key(&mut app, KeyCode::Esc);
    }
    assert!(app.dialog.is_none());
    let path = directory.path().join("cut.exe");
    let mut files =
        file_history::FileSession::new(&app, Some(&path), Vec::new(), true, FileStartup::default());
    files.refresh(&mut app, true);
    assert!(app.dialog.is_none());
    files.refresh(&mut app, false);
    assert!(matches!(
        &app.dialog,
        Some(Dialog::OpenAlert { reload: true, .. })
    ));
    assert_eq!(
        shown(&app),
        ["Import: Invalid data", "Read error", "Tls: Read error"]
    );
    let frame = screen_cells(&mut app, 80, 25);
    assert_progress(&frame, 80, 11, "Preparing import...");
    assert!(text(&frame, 0, 0, 80).contains("FRO"));
    key(&mut app, KeyCode::Esc);
    assert_eq!(shown(&app), ["Read error", "Tls: Read error"]);
}

#[test]
fn an_elf_symbol_alert_leaves_the_symbol_parsers_message() {
    let mut bytes = vec![0; 0x400];
    bytes[..4].copy_from_slice(b"\x7fELF");
    bytes[4] = 2;
    bytes[5] = 1;
    bytes[6] = 1;
    bytes[16] = 1;
    bytes[18] = 0x3e;
    bytes[20] = 1;
    bytes[0x34] = 0x40;
    bytes[0x28..0x30].copy_from_slice(&0x300_u64.to_le_bytes());
    bytes[0x3a] = 0x40;
    bytes[0x3c] = 4;
    for (index, kind, offset, size, link, info) in [
        (1, 4, 0x200_u64, 0x18_u64, 2, 1),
        (2, 2, 0x1_0000, 0x30, 3, 1),
        (3, 3, 0x280, 0x10, 0, 0),
    ] {
        let row = 0x300 + 0x40 * index;
        put32(&mut bytes, row + 4, kind);
        bytes[row + 0x18..row + 0x20].copy_from_slice(&offset.to_le_bytes());
        bytes[row + 0x20..row + 0x28].copy_from_slice(&size.to_le_bytes());
        put32(&mut bytes, row + 0x28, link);
        put32(&mut bytes, row + 0x2c, info);
        put32(&mut bytes, row + 0x38, [0, 0x18, 0x18, 0][index]);
    }
    let (mut app, _directory) = opened(&bytes);
    assert_eq!(shown(&app), ["Symbol section 2 load failed"]);
    for (width, height, left, top) in [(80, 25, 18, 11), (100, 35, 28, 16)] {
        let frame = screen_cells(&mut app, width, height);
        assert_alert(&frame, (left, top), "Symbol section 2 load failed");
    }
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    // The symbol parser's message about the table it could not read.
    let frame = screen_cells(&mut app, 100, 35);
    assert_eq!(
        status(&frame, 35, 100),
        "format inspection does not yet support ELF metadata section lies outside its file"
    );
}

/// A little-endian ELF64 relocatable file of 800h bytes whose section
/// table at 300h holds a null section, a RELA section for section 1 that
/// links the symbol table 2, and the string table 3, with `entry` as its
/// section header entry size.
fn elf64(entry: u16) -> Vec<u8> {
    let mut bytes = vec![0; 0x800];
    bytes[..4].copy_from_slice(b"\x7fELF");
    bytes[4] = 2;
    bytes[5] = 1;
    bytes[6] = 1;
    bytes[16] = 1;
    bytes[18] = 0x3e;
    bytes[20] = 1;
    bytes[0x34] = 0x40;
    bytes[0x28..0x30].copy_from_slice(&0x300_u64.to_le_bytes());
    bytes[0x3a..0x3c].copy_from_slice(&entry.to_le_bytes());
    bytes[0x3c] = 4;
    for (index, kind, offset, size, link, info) in [
        (1, 4, 0x200_u64, 0x18_u64, 2, 1),
        (2, 2, 0x240, 0x30, 3, 1),
        (3, 3, 0x280, 0x10, 0, 0),
    ] {
        let row = 0x300 + 0x40 * index;
        put32(&mut bytes, row + 4, kind);
        bytes[row + 0x18..row + 0x20].copy_from_slice(&offset.to_le_bytes());
        bytes[row + 0x20..row + 0x28].copy_from_slice(&size.to_le_bytes());
        put32(&mut bytes, row + 0x28, link);
        put32(&mut bytes, row + 0x2c, info);
        put32(&mut bytes, row + 0x38, [0, 0x18, 0x18, 0][index]);
    }
    bytes
}

#[test]
fn an_invalid_section_entry_size_alerts_and_keeps_the_elf_window() {
    for (entry, problem) in [
        // Hiewbie reads larger entries with their own stride.
        (0x80, None),
        (
            0x28,
            Some(
                "ELF section inventory unavailable: ELF section header entry is too small \
                 at file offset 0x3A",
            ),
        ),
    ] {
        let (mut app, _directory) = opened(&elf64(entry));
        assert_eq!(shown(&app), ["Invalid shentsize"], "{entry:#x}");
        for (width, height, left, top) in [(80, 25, 18, 11), (100, 35, 28, 16)] {
            let frame = screen_cells(&mut app, width, height);
            assert_alert(&frame, (left, top), "Invalid shentsize");
            // No progress window above it.
            assert!((top - 4..top - 1).all(|y| text(&frame, 0, y, width).trim().is_empty()));
            assert_eq!(
                text(&frame, 0, 0, width),
                format!("     cut.exe{}", " ".repeat(usize::from(width) - 12))
            );
        }
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none());
        // Where HIEW reads the file as raw data, hiewbie keeps its ELF
        // reading and F8 opens the ELF header window.
        assert!(app.editor.executable().is_some());
        match problem {
            Some(problem) => {
                let frame = screen_cells(&mut app, 100, 35);
                assert_eq!(status(&frame, 35, 100), problem);
            }
            // The same status row as for entries of 40h.
            None => {
                let (clean, _directory) = opened(&elf64(0x40));
                assert!(clean.dialog.is_none());
                assert_eq!(app.message, clean.message);
            }
        }
        key(&mut app, KeyCode::F(8));
        let frame = screen_cells(&mut app, 80, 25);
        assert!(
            (0..25).any(|y| text(&frame, 0, y, 80)
                .contains(&format!("entry size                  {entry:<3}"))),
            "{entry:#x}"
        );
    }
}

#[test]
fn an_invalid_program_entry_size_alerts_before_the_section_check() {
    for (count, problem) in [
        // Hiewbie's parser accepts any entry size without program headers.
        (0, None),
        (
            1,
            Some("invalid ELF header table extent or stride at file offset 0x40"),
        ),
    ] {
        let mut bytes = elf64(0x80);
        bytes[0x20..0x28].copy_from_slice(&0x40_u64.to_le_bytes());
        bytes[0x36] = 0x20;
        bytes[0x38] = count;
        let (mut app, _directory) = opened(&bytes);
        assert_eq!(shown(&app), ["Invalid phentsize"], "{count}");
        for (width, height, left, top) in [(80, 25, 18, 11), (100, 35, 28, 16)] {
            let frame = screen_cells(&mut app, width, height);
            assert_alert(&frame, (left, top), "Invalid phentsize");
            assert!((top - 4..top - 1).all(|y| text(&frame, 0, y, width).trim().is_empty()));
        }
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none());
        match problem {
            // The strict parser refuses the program header table.
            Some(problem) => {
                let frame = screen_cells(&mut app, 100, 35);
                assert_eq!(status(&frame, 35, 100), problem);
            }
            None => {
                let (clean, _directory) = opened(&elf64(0x40));
                assert_eq!(app.message, clean.message);
            }
        }
        // Where HIEW reads raw data, F8 opens hiewbie's ELF header window.
        key(&mut app, KeyCode::F(8));
        let frame = screen_cells(&mut app, 80, 25);
        assert!(
            (0..25).any(|y| text(&frame, 0, y, 80).contains("entry size                  32 ")),
            "{count}"
        );
    }
}

/// A PE32+ whose resource tree at RVA 1100h (file 300h) goes four
/// directories deep, without the other damage of [`damaged_pe`].
fn extra_level() -> Vec<u8> {
    let mut bytes = damaged_pe();
    for index in [1, 9] {
        put32(&mut bytes, OPTIONAL + 112 + 8 * index, 0);
        put32(&mut bytes, OPTIONAL + 116 + 8 * index, 0);
    }
    put32(&mut bytes, OPTIONAL + 112 + 16, 0x1100);
    put32(&mut bytes, OPTIONAL + 116 + 16, 0xa0);
    for level in 0..4 {
        let at = 0x300 + 0x30 * level;
        bytes[at + 14] = 1;
        put32(&mut bytes, at + 16, 1);
        let target = if level == 3 {
            0xf0
        } else {
            0x8000_0000 | (0x30 * (level as u32 + 1))
        };
        put32(&mut bytes, at + 20, target);
    }
    put32(&mut bytes, 0x3f0, 0x1200);
    put32(&mut bytes, 0x3f4, 0x10);
    bytes
}

#[test]
fn a_fourth_resource_level_alerts_under_the_resource_progress_window() {
    let (mut app, _directory) = opened(&extra_level());
    assert_eq!(shown(&app), ["??? Extra level"]);
    for (width, height, left, top) in [(80, 25, 18, 11), (100, 35, 28, 16)] {
        let frame = screen_cells(&mut app, width, height);
        assert_alert(&frame, (left, top), "??? Extra level");
        assert_progress(&frame, width, top, "Preparing resource...");
    }
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    // The resource parser's message about the same directory.
    let frame = screen_cells(&mut app, 100, 35);
    assert_eq!(
        status(&frame, 35, 100),
        "PE.Directory[2] Resource: resource directory exceeds three levels at file offset 0x374"
    );
}

/// A universal Mach-O of 3000h bytes whose two x86-64 members start at
/// 1000h and 2000h; `first` replaces the offset of member 0.
fn universal(first: u32) -> Vec<u8> {
    let mut bytes = vec![0; 0x3000];
    bytes[..4].copy_from_slice(&[0xca, 0xfe, 0xba, 0xbe]);
    bytes[4..8].copy_from_slice(&2_u32.to_be_bytes());
    for (index, offset) in [(0, first), (1, 0x2000)] {
        let row = 8 + 20 * index;
        bytes[row..row + 4].copy_from_slice(&0x0100_0007_u32.to_be_bytes());
        bytes[row + 4..row + 8].copy_from_slice(&3_u32.to_be_bytes());
        bytes[row + 8..row + 12].copy_from_slice(&offset.to_be_bytes());
        bytes[row + 12..row + 16].copy_from_slice(&0x800_u32.to_be_bytes());
        bytes[row + 16..row + 20].copy_from_slice(&12_u32.to_be_bytes());
    }
    for at in [0x1000, 0x2000] {
        bytes[at..at + 4].copy_from_slice(&[0xcf, 0xfa, 0xed, 0xfe]);
        put32(&mut bytes, at + 4, 0x0100_0007);
        put32(&mut bytes, at + 8, 3);
        put32(&mut bytes, at + 12, 2);
    }
    bytes
}

fn members(bytes: &[u8]) -> Ui<MemorySource> {
    let mut app = ui(bytes);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(&mut app, KeyCode::F(8));
    if !matches!(&app.dialog, Some(Dialog::Analysis(dialog)) if dialog.page == AnalysisPage::Slices)
    {
        key(&mut app, KeyCode::Char('s'));
    }
    app
}

fn slices(app: &Ui<MemorySource>) -> Option<usize> {
    match &app.dialog {
        Some(Dialog::Analysis(dialog)) if dialog.page == AnalysisPage::Slices => {
            Some(dialog.selected)
        }
        _ => None,
    }
}

#[test]
fn enter_on_a_damaged_universal_member_shows_hiews_alert_over_the_table() {
    for (first, message) in [
        (0x2f80, "Offset out file"),
        (0x2f00, "Macho magic 00000000 is not support"),
    ] {
        let bytes = universal(first);
        let mut app = members(&bytes);
        // The table starts on the member that hiewbie reads.
        assert_eq!(slices(&app), Some(1));
        key(&mut app, KeyCode::Up);
        assert_eq!(slices(&app), Some(0));
        key(&mut app, KeyCode::Enter);
        assert_eq!(slices(&app), Some(0), "{message}");
        for (width, height, left, top) in [(80, 25, 18, 11), (100, 35, 28, 16)] {
            let frame = screen_cells(&mut app, width, height);
            assert_alert(&frame, (left, top), message);
            // The header window stays under the alert and the table.
            assert!(
                (0..height).any(|y| text(&frame, 0, y, width).contains("Magic:")),
                "{message}"
            );
        }
        // Any key closes the alert; hiewbie then reads the member and its
        // parser's message stays on the status row.
        key(&mut app, KeyCode::Esc);
        assert_eq!(slices(&app), Some(0));
        let frame = screen_cells(&mut app, 80, 25);
        assert_eq!(
            status(&frame, 25, 80),
            "universal member 0 has no thin Mach-O header to read"
        );
        assert!(
            (0..25).all(|y| !text(&frame, 0, y, 80).contains(message)),
            "{message}"
        );
        assert_eq!(app.editor.document().source().len(), bytes.len() as u64);
    }
    // A member that hiewbie reads shows no alert, whatever its CPU.
    let mut arm = universal(0x1000);
    put32(&mut arm, 0x1004, 0x0100_000c);
    let mut app = members(&arm);
    key(&mut app, KeyCode::Enter);
    let frame = screen_cells(&mut app, 80, 25);
    assert!((0..25).all(|y| !text(&frame, 0, y, 80).contains("is not support")));
}
