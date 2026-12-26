//! The PE window over the tolerant reading of a PE header that strict
//! parsing refused (UX register HDR-05, #1037).
//!
//! The window keeps HIEW 8.63's PE summary frame, colors and keys. Missing
//! bytes show as `??`, a stored value that fails its check is red, and the
//! parser's message is on the status row.

use ratatui::buffer::Buffer;

use super::analysis::AnalysisPage;
use super::pe_navigation::{OPTIONAL, TEXT_HEADER, pe32};
use super::*;

const UNCHECKED: &str = "The header failed its checks; the status row says why";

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

/// The image as `pe32()` stores it, with a DOS header that fails its checks
/// (no pages), and with a valid DOS stub, which strict parsing keeps as a
/// DOS program. Both open the PE window over the tolerant reading.
fn with_both_stubs(bytes: Vec<u8>) -> [Vec<u8>; 2] {
    let mut valid = bytes.clone();
    for (at, value) in [(2, 0x80_u16), (4, 1), (8, 4)] {
        valid[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }
    [bytes, valid]
}

/// Open the PE window, and check which reading stands for the file.
fn pe_window(bytes: &[u8]) -> Ui<MemorySource> {
    let app = header(bytes);
    let dos = app.editor.executable().map(|image| image.format);
    assert_eq!(dos.is_some(), bytes[4] != 0, "{dos:?}");
    assert!(dos.is_none_or(|format| format == BinaryFormat::Mz));
    assert!(app.editor.header_inspection().is_some());
    app
}

/// Press each key and check that it only explains why it is gray.
fn gray_keys(app: &mut Ui<MemorySource>, page_now: AnalysisPage, keys: &[(KeyCode, &str)]) {
    for (code, reason) in keys {
        let selected = page(app).map(|(_, selected)| selected);
        key(app, *code);
        assert_eq!(page(app).map(|(page, _)| page), Some(page_now), "{code:?}");
        assert_eq!(page(app).map(|(_, selected)| selected), selected);
        let frame = screen_cells(app, 80, 25);
        assert_eq!(status(&frame, 25, 80), *reason, "{code:?}");
        assert_eq!(app.editor.cursor(), FileOffset::new(0));
    }
}

#[test]
fn a_truncated_pe_opens_the_pe_window_with_the_missing_bytes_marked() {
    let mut fixture = pe32();
    fixture.truncate(OPTIONAL + 58);
    for truncated in with_both_stubs(fixture) {
        let mut app = pe_window(&truncated);
        assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
        // Without a checked PE image, Code reads a valid DOS stub as x86-16.
        let decoder = match app.editor.executable() {
            Some(_) => "x86-16 (built-in)",
            None => "Unavailable",
        };
        for (width, height, left, top) in [(80, 25, 5, 4), (100, 35, 15, 9)] {
            let frame = screen_cells(&mut app, width, height);
            let row = |index: u16| text(&frame, left, top + 1 + index, 70);
            assert_eq!(
                row(0),
                "║ Count of sections              2 │ Machine                Intel386 ║"
            );
            assert_eq!(
                row(5),
                "║ Entry point             00001000 │ Size of code           00000000 ║"
            );
            // SizeOfImage keeps the two bytes that the file stores.
            assert_eq!(
                row(7),
                "║ Size of image           ????3000 │ Size of header         ???????? ║"
            );
            assert_eq!(
                row(9),
                "║ Image base              00400000 │ Subsystem                  ???? ║"
            );
            assert_eq!(
                row(11),
                "║ Stack          ????????/???????? │ Heap          ????????/???????? ║"
            );
            assert_eq!(
                row(12),
                "║ Checksum                ???????? │ Number of dirs         ???????? ║"
            );
            // The section headers are not stored, so the overlay is not
            // known (HDR-07); HIEW reads them as zero.
            assert_eq!(
                row(13),
                "║ Overlay        ????????[????????]                                  ║"
            );
            assert_eq!(row(14), format!("╟{}╢", "─".repeat(68)));
            assert_eq!(row(15), format!("║ Decoder        {decoder:<51} ║"));
            assert_eq!(row(16), format!("╚{}╝", "═".repeat(68)));
            // No stored value fails a check, so all keep the window's colors.
            for (x, y) in [
                (left + 32, top + 8),
                (left + 66, top + 8),
                (left + 17, top + 14),
            ] {
                assert_eq!(frame[(x, y)].fg, Color::Black, "{width}x{height}");
                assert_eq!(frame[(x, y)].bg, Color::Gray, "{width}x{height}");
            }
            assert_eq!(
                status(&frame, height, width),
                "truncated or out-of-range structure at file offset 0x98"
            );
            assert_eq!(frame[(1, height - 2)].fg, Color::Yellow);
            assert_eq!(frame[(1, height - 2)].bg, Color::Blue);
            // HIEW's keys stay in place; those without a checked structure are
            // gray.
            for label in [
                "Flags", "Edit", "Entry", "ObjTbl", "Import", "Export", "Dir",
            ] {
                assert!(!active(&frame, height, width, label), "{label}");
            }
            for label in ["GoHdr", "OldHdr"] {
                assert!(active(&frame, height, width, label), "{label}");
            }
        }
        gray_keys(
            &mut app,
            AnalysisPage::Overview,
            &[
                (
                    KeyCode::F(2),
                    "The header flags are not stored or not valid",
                ),
                (KeyCode::F(3), UNCHECKED),
                (
                    KeyCode::F(5),
                    "The entry point is in no section that the file stores",
                ),
                (KeyCode::F(6), "The section table is not stored"),
                (KeyCode::F(7), UNCHECKED),
                (KeyCode::F(10), UNCHECKED),
                (KeyCode::F(12), UNCHECKED),
            ],
        );
        // OldHdr reads the stored DOS header; Esc returns to the view.
        key(&mut app, KeyCode::F(8));
        assert_eq!(page(&app), Some((AnalysisPage::DosStubHeader, 0)));
        let frame = screen(&mut app, 80, 25);
        assert!(
            frame.contains("Signature                           5A4D"),
            "{frame}"
        );
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none());
        // GoHdr follows the stored signature offset, as in HIEW.
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(4));
        assert!(app.dialog.is_none());
        assert_eq!(app.editor.cursor(), FileOffset::new(0x80));
        assert_eq!(app.top, 0x80);
        assert_unchanged(&mut app, &truncated);
    }
}

#[test]
fn a_pe_section_table_past_the_end_lists_the_stored_rows() {
    let mut fixture = pe32();
    fixture[0x86] = 3;
    fixture.truncate(TEXT_HEADER + 60);
    for table in with_both_stubs(fixture) {
        let mut app = pe_window(&table);
        // The data of .text starts past the end of the file, and the third
        // header is not stored: the overlay is not known, and red (HDR-07).
        for (width, height, left, top) in [(80, 25, 5, 4), (100, 35, 15, 9)] {
            let frame = screen_cells(&mut app, width, height);
            assert_eq!(
                text(&frame, left, top + 14, 70),
                "║ Overlay        ????????[????????]                                  ║"
            );
            assert_eq!(frame[(left + 17, top + 14)].fg, Color::Red);
            assert_eq!(frame[(left + 2, top + 14)].fg, Color::Black);
        }
        gray_keys(
            &mut app,
            AnalysisPage::Overview,
            &[(
                KeyCode::F(5),
                "The entry point is in no section that the file stores",
            )],
        );
        key(&mut app, KeyCode::F(6));
        assert_eq!(page(&app), Some((AnalysisPage::Regions, 0)));
        for (width, height, left, top) in [(100, 35, 16, 10), (80, 25, 6, 5)] {
            let frame = screen_cells(&mut app, width, height);
            assert_eq!(
                text(&frame, left, top + 2, 67),
                "  ║     1 .text    00000280 00001000 00000200 00000200 60000020 ║  "
            );
            // The second header ends after SizeOfRawData; the third is not
            // stored at all.
            assert_eq!(
                text(&frame, left, top + 3, 67),
                "  ║     2 .data    00000100 00002000 00000200 ???????? ???????? ║  "
            );
            assert_eq!(
                text(&frame, left, top + 4, 67),
                "  ║     3 ???????? ???????? ???????? ???????? ???????? ???????? ║  "
            );
            // The data of .text starts past the end of the file.
            assert_eq!(frame[(left + 47, top + 2)].fg, Color::Red);
            assert_eq!(frame[(left + 47, top + 2)].bg, Color::Black);
            assert_eq!(frame[(left + 38, top + 2)].fg, Color::White);
            assert_eq!(frame[(left + 47, top + 3)].fg, Color::Blue);
            assert_eq!(
                status(&frame, height, width),
                "truncated or out-of-range structure at file offset 0xF8"
            );
        }
        // The rows map nothing, so Enter stays; F2 explains stored flags.
        key(&mut app, KeyCode::Enter);
        assert_eq!(page(&app), Some((AnalysisPage::Regions, 0)));
        key(&mut app, KeyCode::F(2));
        assert_eq!(page(&app), Some((AnalysisPage::TeSectionFlags, 0)));
        let frame = screen(&mut app, 80, 25);
        assert!(frame.contains("20000000:Executable"), "{frame}");
        key(&mut app, KeyCode::Esc);
        assert_eq!(page(&app), Some((AnalysisPage::Regions, 0)));
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Down);
        gray_keys(
            &mut app,
            AnalysisPage::Regions,
            &[(
                KeyCode::F(2),
                "The characteristics of this section are not stored or not valid",
            )],
        );
        key(&mut app, KeyCode::Esc);
        assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none());
        assert_unchanged(&mut app, &table);
    }
}

#[test]
fn a_pe_section_table_at_the_section_limit_draws_in_bounded_time() {
    // 4095 declared headers, almost none of them stored: every frame of
    // ObjTbl reads about 41,000 fields by name.
    let mut table = pe32();
    table[0x86..0x88].copy_from_slice(&4095_u16.to_le_bytes());
    table.truncate(TEXT_HEADER + 60);
    let mut app = header(&table);
    let started = std::time::Instant::now();
    key(&mut app, KeyCode::F(6));
    key(&mut app, KeyCode::End);
    assert_eq!(page(&app), Some((AnalysisPage::Regions, 4094)));
    let frame = screen(&mut app, 80, 25);
    assert!(
        frame.contains("4095 ???????? ???????? ???????? ???????? ???????? ????????"),
        "{frame}"
    );
    // A scan per value took about ten seconds here in a debug build; the
    // index by name takes a fraction of a second.
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert_unchanged(&mut app, &table);
}

#[test]
fn a_pe_image_range_past_4_gib_marks_the_base_and_keeps_the_entry() {
    let mut fixture = pe32();
    fixture[OPTIONAL + 28..OPTIONAL + 32].copy_from_slice(&0xffff_f000_u32.to_le_bytes());
    fixture[0x96..0x98].copy_from_slice(&0x0102_u16.to_le_bytes());
    for base in with_both_stubs(fixture) {
        let mut app = pe_window(&base);
        for (width, height, left, top) in [(80, 25, 5, 4), (100, 35, 15, 9)] {
            let frame = screen_cells(&mut app, width, height);
            assert_eq!(
                text(&frame, left, top + 10, 70),
                "║ Image base              FFFFF000 │ Subsystem                   (0) ║"
            );
            assert_eq!(frame[(left + 32, top + 10)].fg, Color::Red);
            assert_eq!(frame[(left + 32, top + 10)].bg, Color::Gray);
            // The section table is stored, so the Overlay row is HIEW's
            // (HDR-07).
            assert_eq!(
                text(&frame, left, top + 14, 70),
                "║ Overlay        00000600[00000020/32/0,031 Kb]                      ║"
            );
            assert_eq!(frame[(left + 17, top + 14)].fg, Color::Black);
            assert_eq!(frame[(left + 2, top + 10)].fg, Color::Black);
            assert_eq!(frame[(left + 32, top + 8)].fg, Color::Black);
            assert_eq!(
                status(&frame, height, width),
                "PE32 virtual image range exceeds 32 bits at file offset 0xB4"
            );
            for label in ["Flags", "GoHdr", "Entry", "ObjTbl", "OldHdr"] {
                assert!(active(&frame, height, width, label), "{label}");
            }
            for label in ["Edit", "Import", "Export", "Dir"] {
                assert!(!active(&frame, height, width, label), "{label}");
            }
        }
        // F2 lists the valid header flags over the window, with its own keys.
        key(&mut app, KeyCode::F(2));
        let frame = screen_cells(&mut app, 80, 25);
        assert!(!text(&frame, 0, 24, 80).contains("GoHdr"));
        // The flags come from the PE reading, not from the DOS program.
        assert!(
            screen(&mut app, 80, 25).contains("0102 =Characteristics"),
            "{}",
            screen(&mut app, 80, 25)
        );
        assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
        key(&mut app, KeyCode::Esc);
        let frame = screen_cells(&mut app, 80, 25);
        assert!(text(&frame, 0, 24, 80).contains("GoHdr"));
        assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
        // ObjTbl lists the valid section headers.
        key(&mut app, KeyCode::F(6));
        let frame = screen_cells(&mut app, 80, 25);
        assert_eq!(
            text(&frame, 6, 8, 67),
            "  ║     2 .data    00000100 00002000 00000200 00000400 C0000040 ║  "
        );
        assert_eq!(frame[(6 + 47, 8)].fg, Color::Blue);
        key(&mut app, KeyCode::Esc);
        // The entry maps through .text, so F5 goes to its file offset.
        key(&mut app, KeyCode::F(5));
        assert!(app.dialog.is_none());
        assert_eq!(app.editor.cursor(), FileOffset::new(0x200));
        assert_unchanged(&mut app, &base);
    }
}

#[test]
fn a_pe_pointer_past_the_end_of_the_file_keeps_hiews_mz_window() {
    // Nothing names PE, so the file is a DOS program, and its MZ window
    // explains the pointer.
    let mut far = pe32();
    far[0x3c..0x40].copy_from_slice(&0x10_0000_u32.to_le_bytes());
    far[4] = 3;
    far[8] = 4;
    let mut app = header(&far);
    for (width, height) in [(80, 25), (100, 35)] {
        let frame = screen(&mut app, width, height);
        assert!(
            frame.contains("Pages in file                       0003"),
            "{frame}"
        );
        assert!(
            frame.contains("Invalid newer-header pointer at 0x3C: no"),
            "{frame}"
        );
    }
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, &far);
}

/// The window of a DOS program shows each message about its header, or a mark
/// that F1 has the rest.
#[test]
fn a_low_mz_window_says_that_help_has_more_messages() {
    const POINTER: &str =
        "Invalid newer-header pointer at 0x3C: no recognized signature at FO 0x100000.";
    const ENTRY: &str = "DOS entry 1000:FFFF has no file-backed load-module byte.";
    for (entry, messages) in [
        (None, vec![POINTER]),
        (Some(0x1000_ffff_u32), vec![ENTRY, POINTER]),
    ] {
        let mut image = vec![0; 512];
        image[..2].copy_from_slice(b"MZ");
        image[4] = 1;
        image[8] = 4;
        image[0x18] = 0x40;
        image[0x3c..0x40].copy_from_slice(&0x10_0000_u32.to_le_bytes());
        if let Some(entry) = entry {
            image[0x14..0x18].copy_from_slice(&entry.to_le_bytes());
        }
        let whole = messages.join(" ");
        let mut app = header(&image);
        for (width, height) in [(80, 23), (80, 24), (80, 25), (80, 28), (100, 35)] {
            let frame = screen(&mut app, width, height);
            // The rows between the entry point and the decoder.
            let rows: Vec<String> = frame
                .lines()
                .skip_while(|row| !row.contains("Entry point"))
                .skip(1)
                .take_while(|row| row.contains('║'))
                .map(|row| {
                    let inside = row.split('║').nth(1).unwrap();
                    inside.trim().to_owned()
                })
                .collect();
            let shown = rows.join(" ");
            match shown.strip_suffix("… F1 Help") {
                None if rows.is_empty() => {
                    // The status row has the first message.
                    let status = frame.lines().nth(usize::from(height) - 2).unwrap();
                    assert!(status.contains(&messages[0][..50]), "{frame}");
                    assert_eq!(height, 23, "{frame}");
                }
                None => assert_eq!(shown, whole, "{frame}"),
                Some(part) => {
                    assert!(height < 28 && whole.starts_with(part), "{frame}");
                }
            }
        }
        key(&mut app, KeyCode::F(1));
        let mut help = String::new();
        for _ in 0..40 {
            help.push_str(&screen(&mut app, 100, 35));
            key(&mut app, KeyCode::Down);
        }
        let words: Vec<&str> = help.split_whitespace().collect();
        let help = words.join(" ");
        for message in &messages {
            assert!(help.contains(&message[..30]), "{message}: {help}");
        }
    }
}

#[test]
fn a_pe_behind_a_valid_dos_stub_opens_hiews_stub_panel_on_oldhdr() {
    let mut fixture = pe32();
    fixture.truncate(OPTIONAL + 58);
    let [_, valid] = with_both_stubs(fixture);
    let mut app = pe_window(&valid);
    // OldHdr opens the DOS stub panel, as HIEW does for any PE, and keeps
    // the PE parser's message on the status row (HDR-06); F8 returns.
    key(&mut app, KeyCode::F(8));
    assert_eq!(page(&app), Some((AnalysisPage::DosStubHeader, 0)));
    for (width, height, left, top) in [(80, 25, 18, 4), (100, 35, 28, 9)] {
        let frame = screen_cells(&mut app, width, height);
        let row = |index: u16| text(&frame, left, top + index, 44);
        assert_eq!(row(0), "╔══════════════ at 00000000 ═══════════════╗");
        assert_eq!(row(3), "║ Pages in file                       0001 ║");
        assert_eq!(row(13), "║ Overlay length                  00000052 ║");
        assert_eq!(row(14), "║ NewExe offset                   00000080 ║");
        assert_eq!(row(15), "║ Entry point                     00000040 ║");
        assert_eq!(row(16), format!("╚{}╝", "═".repeat(42)));
        assert_eq!(
            status(&frame, height, width),
            "truncated or out-of-range structure at file offset 0x98"
        );
        assert_eq!(frame[(1, height - 2)].fg, Color::Yellow);
        let bar = text(&frame, 0, height - 1, width);
        for label in [
            "2GoOvr", "4Image", "5Entry", "6NewExe", "8NewHdr", "10GoHdr",
        ] {
            assert!(bar.contains(label), "{label}\n{bar}");
        }
    }
    key(&mut app, KeyCode::F(8));
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    assert!(screen(&mut app, 80, 25).contains("Count of sections"));
    // Its keys follow the stored DOS header: the entry, the overlay and the
    // PE signature that `e_lfanew` names.
    for (function, offset) in [(5, 0x40), (2, 0x80), (6, 0x80), (4, 0x40), (10, 0)] {
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(function));
        assert!(app.dialog.is_none(), "F{function}");
        assert_eq!(app.editor.cursor(), FileOffset::new(offset), "F{function}");
        key(&mut app, KeyCode::F(8));
    }
    // F3 lists the stored DOS header.
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(3));
    let list = screen(&mut app, 100, 35);
    assert!(list.contains("00000000: Signature"), "{list}");
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    // The program's own pages stay available from the PE window.
    if app.dialog.is_none() {
        key(&mut app, KeyCode::F(8));
    }
    assert_eq!(page(&app), Some((AnalysisPage::Overview, 0)));
    key(&mut app, KeyCode::Char('h'));
    assert_eq!(page(&app), Some((AnalysisPage::Fields, 0)));
    assert!(screen(&mut app, 100, 35).contains("DOS.e_lfanew"));
    // Those pages keep their own keys.
    key(&mut app, KeyCode::Char('t'));
    assert_eq!(page(&app), Some((AnalysisPage::Structures, 0)));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Char('g'));
    assert_eq!(page(&app), Some((AnalysisPage::FileLayout, 0)));
    key(&mut app, KeyCode::Esc);
    assert_unchanged(&mut app, &valid);
}

/// Open `bytes` as the command line does, as `hiewbie cut.exe` in the
/// file's directory: the title shows the name as given, whatever the
/// temporary path is.
fn opened(bytes: &[u8]) -> (Ui<FileSource>, tempfile::TempDir) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("cut.exe");
    std::fs::write(&path, bytes).unwrap();
    let (editor, earlier) = open_document(FileSource::open(&path).unwrap(), true);
    let mut app = Ui::new_deferred(editor, "cut.exe".into());
    app.report_open_file_constraints(earlier);
    (app, directory)
}

#[test]
fn opening_a_pe_whose_section_table_ends_past_size_of_headers_shows_hiews_alert() {
    // pe32() ends its section table at 148h. Cut inside the optional header,
    // SizeOfHeaders reads as zero for HIEW, which alerts before its first
    // screen (HDR-08); the DOS header plays no part.
    let mut fixture = pe32();
    fixture.truncate(OPTIONAL + 58);
    for cut in with_both_stubs(fixture) {
        let (mut app, _directory) = opened(&cut);
        assert!(matches!(
            &app.dialog,
            Some(Dialog::OpenAlert { alerts, reload: false })
                if alerts.len() == 1 && alerts[0].message == "Sections count strange"
        ));
        for (width, height, left, top) in [(80, 25, 18, 11), (100, 35, 28, 16)] {
            let frame = screen_cells(&mut app, width, height);
            // The title row holds only the file name, from column 5.
            assert_eq!(
                text(&frame, 0, 0, width),
                format!("     cut.exe{}", " ".repeat(usize::from(width) - 12))
            );
            for x in [0, 5, width - 1] {
                assert_eq!(frame[(x, 0)].fg, Color::Black);
                assert_eq!(frame[(x, 0)].bg, Color::Gray);
            }
            assert_eq!(text(&frame, left + 43, top - 1, 3), "[x]");
            assert_eq!(text(&frame, left, top, 44), format!("╔{}╗", "═".repeat(42)));
            assert_eq!(
                text(&frame, left, top + 1, 44),
                "║          Sections count strange          ║"
            );
            assert_eq!(
                text(&frame, left, top + 2, 44),
                format!("╚{}╝", "═".repeat(42))
            );
            assert_eq!(frame[(left + 11, top + 1)].fg, Color::LightYellow);
            assert_eq!(frame[(left + 11, top + 1)].bg, Color::Red);
            // HIEW has not drawn the file yet: blank rows and a key bar
            // without labels.
            assert_eq!(text(&frame, 0, 3, width).trim(), "");
            assert_eq!(frame[(5, 3)].bg, Color::Black);
            assert_eq!(status(&frame, height, width), "");
            assert!(!text(&frame, 0, height - 1, width).contains("Help"));
        }
        // Any key closes the alert and does nothing else; the parser's
        // message stays on the status row.
        key(&mut app, KeyCode::F(8));
        assert!(app.dialog.is_none());
        let frame = screen_cells(&mut app, 80, 25);
        assert_eq!(
            status(&frame, 25, 80),
            "truncated or out-of-range structure at file offset 0x98"
        );
        key(&mut app, KeyCode::F(8));
        assert!(screen(&mut app, 80, 25).contains("Count of sections"));
        assert_eq!(app.editor.document().source().len(), cut.len() as u64);
    }
    // A table inside SizeOfHeaders opens without it.
    let (app, _directory) = opened(&pe32());
    assert!(app.dialog.is_none());
}

#[test]
fn reload_shows_hiews_open_alert_again_over_the_cleared_view_and_reread_does_not() {
    use crate::startup::FileStartup;

    let mut fixture = pe32();
    fixture.truncate(OPTIONAL + 58);
    let (mut app, directory) = opened(&fixture);
    let path = directory.path().join("cut.exe");
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    let mut files =
        file_history::FileSession::new(&app, Some(&path), Vec::new(), true, FileStartup::default());
    // Ctrl+F4 ReRead shows no alert. The title it draws names the file as
    // the session opens it, whatever the temporary path is.
    files.refresh(&mut app, true);
    assert!(app.dialog.is_none());
    let titles = [(80, 25), (100, 35)]
        .map(|(width, height)| text(&screen_cells(&mut app, width, height), 0, 0, width));
    // Alt+F4 ReLoad shows it over the view, which keeps its title row and
    // scroll column and is cleared in its colors.
    files.refresh(&mut app, false);
    assert!(matches!(
        &app.dialog,
        Some(Dialog::OpenAlert { alerts, reload: true })
            if alerts.len() == 1 && alerts[0].message == "Sections count strange"
    ));
    for ((width, height, left, top), title) in [(80, 25, 18, 11), (100, 35, 28, 16)]
        .into_iter()
        .zip(titles)
    {
        let frame = screen_cells(&mut app, width, height);
        assert_eq!(text(&frame, 0, 0, width), title);
        assert!(title.starts_with('▲') && title.contains("FRO"), "{title}");
        assert_eq!(text(&frame, 0, 1, 1), "↑");
        assert_eq!(text(&frame, 0, height - 2, 1), "▼");
        assert_eq!(frame[(0, 3)].fg, Color::Green);
        assert_eq!(frame[(0, 3)].bg, Color::Black);
        assert_eq!(text(&frame, 1, 3, width - 1).trim(), "");
        assert_eq!(status(&frame, height, width), "");
        assert_eq!(frame[(5, 3)].fg, Color::LightCyan);
        assert_eq!(frame[(5, 3)].bg, Color::Blue);
        assert_eq!(
            text(&frame, left, top + 1, 44),
            "║          Sections count strange          ║"
        );
        assert_eq!(text(&frame, left + 43, top - 1, 3), "[x]");
        assert!(!text(&frame, 0, height - 1, width).contains("Help"));
    }
    // Any key closes it; the parser's message is on the status row.
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(
        status(&frame, 25, 80),
        "truncated or out-of-range structure at file offset 0x98"
    );
    assert!(text(&frame, 0, 24, 80).contains("Help"));
    assert_eq!(app.editor.document().source().len(), fixture.len() as u64);
}
