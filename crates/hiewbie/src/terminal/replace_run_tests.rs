//! HIEW 8.63's Ctrl+F3 run (FK-52): a question at each match, an in-place
//! overwrite that keeps the file length, and one write when the run ends.
//! The positions, texts and attributes were measured in HIEW 8.63 on a
//! Windows console with the 32-line fixture of `replace_window_tests`.

use super::replace_window_tests::{attribute, draw, lines, text};
use super::*;
use ratatui::buffer::Buffer;

const LINE: u64 = 47;

fn view(mode: ViewMode) -> Ui<MemorySource> {
    let mut app = ui(&lines());
    app.dispatch(Command::SetMode(mode));
    app
}

/// A file-backed view, so that the run can write.
fn file_view(bytes: &[u8], mode: ViewMode) -> (tempfile::TempDir, PathBuf, Ui<FileSource>) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("lines.txt");
    std::fs::write(&path, bytes).unwrap();
    let document = Document::new(FileSource::open(&path).unwrap());
    let mut app = Ui::new(Editor::new(document, false), "lines.txt".into());
    app.dispatch(Command::SetMode(mode));
    (directory, path, app)
}

/// Ctrl+F3, the pattern in the ASCII field, Enter, the replacement, Enter.
fn start<S: ByteSource>(app: &mut Ui<S>, pattern: &str, replacement: &str) {
    control(app, KeyCode::F(3));
    key(app, KeyCode::Tab);
    type_text(app, pattern);
    key(app, KeyCode::Enter);
    type_text(app, replacement);
    assert_eq!(key(app, KeyCode::Enter), UiAction::Continue);
    settle(app);
}

/// Run the search until the run shows a window.
fn settle<S: ByteSource>(app: &mut Ui<S>) {
    for _ in 0..10_000 {
        if !app.editor.is_searching() {
            return;
        }
        app.advance_search();
    }
    panic!("the run did not settle");
}

fn answer<S: ByteSource>(app: &mut Ui<S>, character: char) {
    key(app, KeyCode::Char(character));
    settle(app);
}

fn prompt<S: ByteSource>(app: &Ui<S>) -> Option<replace_run::Prompt> {
    match app.dialog {
        Some(Dialog::ReplaceRun(prompt)) => Some(prompt),
        _ => None,
    }
}

/// Complete the save the run asked for, as the session does.
fn save(app: &mut Ui<FileSource>) {
    assert_eq!(app.take_replace_save(), Some(UiAction::Save));
    assert!(app.editor.is_editing());
    let saved = hiewbie::file::save_document(app.editor.document_mut()).unwrap();
    app.finish_save(Ok(hiewbie::file::SaveCommit::Replacement(saved)));
    assert_eq!(app.take_replace_save(), None);
}

/// The frame row of the window, found by its top left corner.
fn window_top(frame: &Buffer) -> Option<u16> {
    let area = frame.area;
    (0..area.height).find(|&y| (0..area.width).any(|x| frame[(x, y)].symbol() == "╔"))
}

/// The cells with the match attribute 71h below the title.
fn marked(frame: &Buffer) -> Vec<(u16, u16)> {
    let area = frame.area;
    (1..area.height - 1)
        .flat_map(|y| (0..area.width).map(move |x| (y, x)))
        .filter(|&(y, x)| attribute(frame, x, y) == 0x71)
        .collect()
}

fn title(frame: &Buffer) -> String {
    text(frame, 0, 0, frame.area.width)
}

/// The question in Hex: the `Replace` window centered at 11,18 (80x25) and
/// 16,28 (100x35) with 4Eh cells, a 48h close glyph, a 03h shadow, an empty
/// footer, and only the first byte of the match marked.
#[test]
fn fk52_question_window_matches_hiew_at_80x25_and_100x35() {
    for (width, height, left, top) in [(80, 25, 16, 10), (100, 35, 26, 15)] {
        let mut app = view(ViewMode::Hex);
        start(&mut app, "Line 0", "LINE 9");
        assert_eq!(prompt(&app), Some(replace_run::Prompt::Ask));
        let (frame, caret) = draw(&mut app, width, height);
        assert_eq!(caret, None);
        let rows = [
            "                                             [x]",
            "  ╔════════════════ Replace ═════════════════╗  ",
            "  ║           (Y)es, (N)o, (A)ll ?           ║  ",
            "  ╚══════════════════════════════════════════╝  ",
            "                                                ",
        ];
        for (index, expected) in rows.iter().enumerate() {
            let y = top + index as u16;
            assert_eq!(
                text(&frame, y, left, left + 48),
                *expected,
                "{width}x{height}"
            );
            for x in left..left + 48 {
                let close = index == 0 && x >= left + 45;
                let expected = if close { 0x48 } else { 0x4E };
                assert_eq!(
                    attribute(&frame, x, y),
                    expected,
                    "{width}x{height} {x},{y}"
                );
            }
            if index > 0 {
                for x in left + 48..left + 50 {
                    assert_eq!(attribute(&frame, x, y), 0x03, "{width}x{height} {x},{y}");
                }
            }
        }
        for x in left + 2..left + 50 {
            assert_eq!(attribute(&frame, x, top + 5), 0x03, "{width}x{height} {x}");
        }
        // HIEW marks the cursor byte in both columns, not the whole match.
        assert_eq!(marked(&frame), [(1, 13), (1, 14), (1, 62)]);
        assert!(title(&frame).contains("↓FRO --------"));
        // Every slot is empty: ten eight-cell slots with 07h numbers and 37h
        // captions at 80 columns, twelve at 100 in the BAR-01 layout.
        let footer = text(&frame, height - 1, 0, width);
        let slots = if width == 80 { 10 } else { 12 };
        let numbers: Vec<String> = (1..=slots).map(|slot| slot.to_string()).collect();
        assert_eq!(footer.split_whitespace().collect::<Vec<_>>(), numbers);
        if width == 80 {
            for x in (0..80).step_by(8) {
                assert_eq!(attribute(&frame, x, 24), 0x07, "{x}");
                assert_eq!(attribute(&frame, x + 2, 24), 0x37, "{x}");
            }
        }

        // Y writes the replacement into the view and asks at the next match.
        answer(&mut app, 'y');
        assert_eq!(prompt(&app), Some(replace_run::Prompt::Ask));
        assert_eq!(app.editor.cursor().get(), LINE);
        let (frame, _) = draw(&mut app, width, height);
        assert_eq!(window_top(&frame), Some(top + 1));
        assert_eq!(marked(&frame), [(3, 58), (3, 59), (3, 77)]);
        assert!(text(&frame, 1, 0, width).contains("LINE 90 abcdefgh"));
        assert!(title(&frame).contains("↓FWO --------"));
    }
}

/// The question keeps one row between the match and itself. When that would
/// move it more than three rows below its centered place, it goes above the
/// match, ending three rows above it.
#[test]
fn fk52_question_moves_off_the_match_row() {
    // (match row, frame row) measured in Text with all-N answers.
    let text_rows = [
        (80, 25, [(1, 11), (9, 11), (10, 12), (11, 13), (12, 14)]),
        (100, 35, [(1, 16), (14, 16), (15, 17), (16, 18), (17, 19)]),
    ];
    for (width, height, expected) in text_rows {
        let mut app = view(ViewMode::Text);
        start(&mut app, "Line", "Line");
        let mut seen = Vec::new();
        for _ in 0..24 {
            let (frame, _) = draw(&mut app, width, height);
            let row = marked(&frame).first().map(|&(y, _)| y).unwrap();
            seen.push((row, window_top(&frame).unwrap()));
            answer(&mut app, 'n');
        }
        for pair in expected {
            assert!(
                seen.contains(&pair),
                "{width}x{height} {pair:?} in {seen:?}"
            );
        }
    }

    // Hex places a match beyond the first page half a page into the view.
    for (width, height, expected) in [
        (80, 25, [(1, 11), (12, 14), (13, 8)]),
        (100, 35, [(1, 16), (17, 19), (18, 13)]),
    ] {
        let mut app = view(ViewMode::Hex);
        start(&mut app, "Line", "Line");
        let mut seen = Vec::new();
        for _ in 0..24 {
            let (frame, _) = draw(&mut app, width, height);
            let row = marked(&frame).first().map(|&(y, _)| y).unwrap();
            seen.push((row, window_top(&frame).unwrap()));
            answer(&mut app, 'n');
        }
        for pair in expected {
            assert!(
                seen.contains(&pair),
                "{width}x{height} {pair:?} in {seen:?}"
            );
        }
    }
}

/// Y, N and Esc: the file keeps its bytes until the run ends, then the run
/// writes once through the save path. Each replacement overwrites only its
/// own length, so the file length stays the same.
#[test]
fn fk52_yes_no_and_escape_write_once_when_the_run_ends() {
    let original = lines();
    let (_directory, path, mut app) = file_view(&original, ViewMode::Hex);
    start(&mut app, "Line 0", "X");
    answer(&mut app, 'y');
    answer(&mut app, 'n');
    answer(&mut app, 'y');
    assert_eq!(app.editor.cursor().get(), 3 * LINE);
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert!(!app.editor.is_editing());

    key(&mut app, KeyCode::Esc);
    assert_eq!(
        prompt(&app),
        Some(replace_run::Prompt::Aborted { replaced: 2 })
    );
    save(&mut app);
    let mut expected = original.clone();
    expected[0] = b'X';
    expected[2 * LINE as usize] = b'X';
    assert_eq!(std::fs::read(&path).unwrap(), expected);
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 1504);
    assert!(!app.editor.is_editing());
    assert!(!app.editor.document().is_dirty());
    let shown = screen(&mut app, 80, 25);
    assert!(shown.contains("Aborted by hacker"), "{shown}");
    assert!(shown.contains("↓FUO"), "{shown}");

    key(&mut app, KeyCode::Esc);
    assert_eq!(prompt(&app), Some(replace_run::Prompt::Total(2)));
    assert!(screen(&mut app, 80, 25).contains("Total replaces: 2"));
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor().get(), 3 * LINE);
    // The run is outside the edit undo: F3 Undo in Hex edit keeps the bytes.
    key(&mut app, KeyCode::F(3));
    assert!(app.editor.is_editing());
    key(&mut app, KeyCode::F(3));
    assert_eq!(bytes(&mut app), expected);
}

/// A replaces this match and the rest without asking.
#[test]
fn fk52_all_replaces_the_rest_and_reports_the_total() {
    let original = lines();
    let (_directory, path, mut app) = file_view(&original, ViewMode::Hex);
    start(&mut app, "Line 0", "X");
    answer(&mut app, 'n');
    answer(&mut app, 'a');
    assert_eq!(prompt(&app), Some(replace_run::Prompt::Total(9)));
    save(&mut app);
    let mut expected = original.clone();
    for line in 1..10 {
        expected[line * LINE as usize] = b'X';
    }
    assert_eq!(std::fs::read(&path).unwrap(), expected);
    assert_eq!(app.editor.cursor().get(), 9 * LINE);
    let shown = screen(&mut app, 80, 25);
    assert!(shown.contains("Total replaces: 9"), "{shown}");
    assert!(shown.contains("↓FUO"), "{shown}");
}

/// A longer replacement overwrites the bytes after the match and stops at
/// the end of the file.
#[test]
fn fk52_longer_replacement_overwrites_up_to_the_end_of_the_file() {
    let original = lines();
    let (_directory, path, mut app) = file_view(&original, ViewMode::Hex);
    control(&mut app, KeyCode::F(3));
    type_text(&mut app, "38390D0A");
    key(&mut app, KeyCode::Enter);
    type_text(&mut app, "414243444546");
    key(&mut app, KeyCode::Enter);
    settle(&mut app);
    answer(&mut app, 'a');
    assert_eq!(prompt(&app), Some(replace_run::Prompt::Total(32)));
    save(&mut app);
    let written = std::fs::read(&path).unwrap();
    assert_eq!(written.len(), original.len());
    assert_eq!(&written[0x5AD..0x5B3], b"ABCDEF");
    assert_eq!(&written[0x5B3..0x5B7], b"ne 3");
    assert_eq!(&written[0x5DC..], b"ABCD");
}

/// Y and N both continue after the whole match.
#[test]
fn fk52_next_match_starts_after_the_whole_match() {
    let original: Vec<u8> = [0xCD, 0x21].repeat(900);
    let run = |answers: &[char]| {
        let mut app = ui(&original);
        app.dispatch(Command::SetMode(ViewMode::Hex));
        control(&mut app, KeyCode::F(3));
        type_text(&mut app, "21CD21");
        key(&mut app, KeyCode::Enter);
        type_text(&mut app, "00");
        key(&mut app, KeyCode::Enter);
        settle(&mut app);
        let mut visited = vec![app.editor.cursor().get()];
        for &answer_key in answers {
            answer(&mut app, answer_key);
            visited.push(app.editor.cursor().get());
        }
        (app, visited)
    };
    let (_, visited) = run(&['n', 'n', 'y', 'n']);
    assert_eq!(visited, [0x1, 0x5, 0x9, 0xD, 0x11]);
    let (app, visited) = run(&['a']);
    assert_eq!(prompt(&app), Some(replace_run::Prompt::Total(450)));
    assert_eq!(visited.last(), Some(&0x705));
}

/// The run reaches the end without a replacement: `Target not found`, and
/// closing it returns to the view before the run. Esc without a replacement
/// shows only `Aborted by hacker`. Enter stops without a window.
#[test]
fn fk52_runs_without_replacements_write_nothing() {
    let mut app = view(ViewMode::Text);
    start(&mut app, "Line", "Line");
    for _ in 0..32 {
        answer(&mut app, 'n');
    }
    assert!(matches!(
        prompt(&app),
        Some(replace_run::Prompt::NotFound(_))
    ));
    assert!(screen(&mut app, 80, 25).contains("Target not found"));
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor().get(), 0);
    let shown = screen(&mut app, 80, 25);
    assert!(shown.lines().nth(1).unwrap().contains("Line 00"), "{shown}");
    assert_eq!(app.take_replace_save(), None);

    let mut app = view(ViewMode::Hex);
    start(&mut app, "zzz", "y");
    assert!(matches!(
        prompt(&app),
        Some(replace_run::Prompt::NotFound(_))
    ));

    let mut app = view(ViewMode::Hex);
    start(&mut app, "Line", "Line");
    answer(&mut app, 'n');
    key(&mut app, KeyCode::Esc);
    assert_eq!(
        prompt(&app),
        Some(replace_run::Prompt::Aborted { replaced: 0 })
    );
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor().get(), LINE);

    let mut app = view(ViewMode::Hex);
    start(&mut app, "Line", "Line");
    key(&mut app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert!(!app.editor.document().is_dirty());
    assert_eq!(app.take_replace_save(), None);
}

/// Enter after a replacement stops the run and reports the total.
#[test]
fn fk52_enter_after_a_replacement_reports_the_total() {
    let original = lines();
    let (_directory, path, mut app) = file_view(&original, ViewMode::Hex);
    start(&mut app, "Line 0", "X");
    answer(&mut app, 'y');
    key(&mut app, KeyCode::Enter);
    assert_eq!(prompt(&app), Some(replace_run::Prompt::Total(1)));
    save(&mut app);
    assert_eq!(std::fs::read(&path).unwrap()[..2], *b"Xi");
    assert_eq!(app.editor.cursor().get(), LINE);
}

/// A forward run starts at the first byte in the view and a backward run at
/// the last one, not at the cursor.
#[test]
fn fk52_run_starts_at_the_edge_of_the_view() {
    // HIEW shows the cursor at 100h on row 13, with 40h in the first row.
    let mut app = view(ViewMode::Hex);
    app.dispatch(Command::Goto(FileOffset::new(0x100)));
    app.top = 0x40;
    draw(&mut app, 80, 25);
    assert_eq!(app.top, 0x40);
    start(&mut app, "Line 0", "X");
    assert_eq!(app.editor.cursor().get(), 2 * LINE);
    answer(&mut app, 'a');
    assert_eq!(prompt(&app), Some(replace_run::Prompt::Total(8)));

    let mut app = view(ViewMode::Hex);
    draw(&mut app, 80, 25);
    control(&mut app, KeyCode::F(5));
    type_text(&mut app, "60");
    key(&mut app, KeyCode::Enter);
    draw(&mut app, 80, 25);
    assert_eq!(app.top, 0);
    control(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::F(2));
    key(&mut app, KeyCode::Tab);
    type_text(&mut app, "Line 0");
    key(&mut app, KeyCode::Enter);
    type_text(&mut app, "X");
    key(&mut app, KeyCode::Enter);
    settle(&mut app);
    assert_eq!(app.editor.cursor().get(), 7 * LINE);
    answer(&mut app, 'y');
    assert_eq!(app.editor.cursor().get(), 6 * LINE);
}

/// F9 Review in the replacement part opens hiewbie's review of every match
/// (owner decision of 2026-12-19). The slot is empty in the search part.
#[test]
fn fk52_f9_review_opens_the_review_of_every_match() {
    let mut app = view(ViewMode::Hex);
    control(&mut app, KeyCode::F(3));
    type_text(&mut app, "4C");
    let (frame, _) = draw(&mut app, 80, 25);
    assert_eq!(text(&frame, 24, 64, 72), " 9      ");
    key(&mut app, KeyCode::Enter);
    let (frame, _) = draw(&mut app, 80, 25);
    assert_eq!(text(&frame, 24, 64, 72), " 9Review");
    // F9 needs a replacement, as Enter does.
    key(&mut app, KeyCode::F(9));
    assert!(matches!(app.dialog, Some(Dialog::Search(_))));
    type_text(&mut app, "58");
    assert_eq!(key(&mut app, KeyCode::F(9)), UiAction::ReviewMultiFiles);
    assert!(matches!(app.dialog, Some(Dialog::MultiSearch(_))));
}

/// A read-only file keeps the window open with the reason.
#[test]
fn fk52_read_only_file_does_not_start_a_run() {
    let mut app = Ui::new(
        Editor::new(Document::new(MemorySource::new(lines())), true),
        "lines.txt".into(),
    );
    app.dispatch(Command::SetMode(ViewMode::Hex));
    control(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Tab);
    type_text(&mut app, "Line");
    key(&mut app, KeyCode::Enter);
    type_text(&mut app, "X");
    key(&mut app, KeyCode::Enter);
    assert!(matches!(app.dialog, Some(Dialog::Search(_))));
    assert!(!app.replacing_matches());
}

/// The first column of the fields and the top row of the Ctrl+F3 window,
/// as `replace_window_tests` measured them.
fn fields_at(width: u16) -> (u16, u16) {
    if width == 80 { (14, 8) } else { (24, 13) }
}

/// A run aborted at its first question: nothing is written, and the
/// replacement stays for the next Ctrl+F3 as in HIEW 8.63 (#1010).
fn abort_run(app: &mut Ui<MemorySource>, replacement_in_hex: bool) {
    control(app, KeyCode::F(3));
    key(app, KeyCode::Tab);
    type_text(app, "Line 0");
    key(app, KeyCode::Enter);
    if replacement_in_hex {
        key(app, KeyCode::Tab);
        type_text(app, "58 59");
    } else {
        type_text(app, "X");
    }
    key(app, KeyCode::Enter);
    settle(app);
    key(app, KeyCode::Esc);
    assert_eq!(
        prompt(app),
        Some(replace_run::Prompt::Aborted { replaced: 0 })
    );
    key(app, KeyCode::Esc);
    assert!(app.dialog.is_none());
    assert!(!app.editor.document().is_dirty());
}

/// HIEW 8.63 at 80x25 and 100x35: the next Ctrl+F3 shows the last query with
/// the caret at its end, and the last replacement below it; Enter puts the
/// caret at the end of the replacement.
#[test]
fn fk52_next_window_shows_the_last_replacement_like_hiew() {
    for (width, height) in [(80, 25), (100, 35)] {
        let (field, top) = fields_at(width);
        let mut app = view(ViewMode::Hex);
        abort_run(&mut app, false);
        control(&mut app, KeyCode::F(3));
        let (frame, caret) = draw(&mut app, width, height);
        let rows = [
            (top + 1, "Line 0░"),
            (top + 3, "4C 69 6E 65 20 30 ░"),
            (top + 5, "X░"),
            (top + 7, "58 ░"),
        ];
        for (y, value) in rows {
            let end = field + value.chars().count() as u16;
            assert_eq!(
                text(&frame, y, field, end),
                value,
                "{width}x{height} row {y}"
            );
        }
        assert_eq!(caret, Some((field + 6, top + 1)), "{width}x{height}");
        key(&mut app, KeyCode::Enter);
        let (_, caret) = draw(&mut app, width, height);
        assert_eq!(caret, Some((field + 1, top + 5)), "{width}x{height}");
        // Enter again runs with the same bytes.
        key(&mut app, KeyCode::Enter);
        settle(&mut app);
        assert_eq!(prompt(&app), Some(replace_run::Prompt::Ask));
        answer(&mut app, 'y');
        assert_eq!(&bytes(&mut app)[..6], b"Xine 0");
    }
}

/// A replacement typed in Hex brings both parts back in Hex, with the caret
/// at the end of each (HIEW 8.63 at 80x25 and 100x35).
#[test]
fn fk52_hex_replacement_reopens_both_parts_in_hex() {
    for (width, height) in [(80, 25), (100, 35)] {
        let (field, top) = fields_at(width);
        let mut app = view(ViewMode::Hex);
        abort_run(&mut app, true);
        control(&mut app, KeyCode::F(3));
        let (frame, caret) = draw(&mut app, width, height);
        assert_eq!(text(&frame, top + 5, field, field + 3), "XY░");
        assert_eq!(text(&frame, top + 7, field, field + 7), "58 59 ░");
        assert_eq!(caret, Some((field + 18, top + 3)), "{width}x{height}");
        key(&mut app, KeyCode::Enter);
        let (_, caret) = draw(&mut app, width, height);
        assert_eq!(caret, Some((field + 6, top + 7)), "{width}x{height}");
    }
}

/// The first character typed replaces the shown replacement, also after
/// Tab; a replacement canceled before its run is not kept.
#[test]
fn fk52_typing_replaces_the_shown_replacement_and_cancel_keeps_the_last_run() {
    let (field, top) = fields_at(80);
    let mut app = view(ViewMode::Hex);
    abort_run(&mut app, false);
    control(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Enter);
    type_text(&mut app, "Z");
    let (frame, _) = draw(&mut app, 80, 25);
    assert_eq!(text(&frame, top + 5, field, field + 2), "Z░");
    assert_eq!(text(&frame, top + 7, field, field + 4), "5A ░");
    key(&mut app, KeyCode::Esc);
    control(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Enter);
    let (frame, _) = draw(&mut app, 80, 25);
    assert_eq!(text(&frame, top + 5, field, field + 2), "X░");
    key(&mut app, KeyCode::Tab);
    type_text(&mut app, "41");
    let (frame, caret) = draw(&mut app, 80, 25);
    assert_eq!(text(&frame, top + 5, field, field + 2), "A░");
    assert_eq!(text(&frame, top + 7, field, field + 4), "41 ░");
    assert_eq!(caret, Some((field + 3, top + 7)));
    key(&mut app, KeyCode::Esc);

    // Without a run, the replacement part starts empty.
    let mut app = view(ViewMode::Hex);
    control(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::Tab);
    type_text(&mut app, "Line 0");
    key(&mut app, KeyCode::Enter);
    type_text(&mut app, "X");
    key(&mut app, KeyCode::Esc);
    control(&mut app, KeyCode::F(3));
    let (frame, _) = draw(&mut app, 80, 25);
    assert_eq!(text(&frame, top + 5, field, field + 2), "░░");
}

/// The same after a run that replaced a match and wrote it: the next Ctrl+F3
/// shows the last query and replacement with the caret at the end of the
/// query, Enter moves it to the end of the replacement, and Enter again runs
/// with the same bytes from the first byte in the view (HIEW 8.63, #1010).
#[test]
fn fk52_next_window_after_a_written_run_shows_its_replacement() {
    for (width, height) in [(80, 25), (100, 35)] {
        let (field, top) = fields_at(width);
        let original = lines();
        let (_directory, path, mut app) = file_view(&original, ViewMode::Hex);
        start(&mut app, "Line 0", "X");
        answer(&mut app, 'y');
        key(&mut app, KeyCode::Enter);
        assert_eq!(prompt(&app), Some(replace_run::Prompt::Total(1)));
        save(&mut app);
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none());
        let mut expected = original.clone();
        expected[0] = b'X';
        assert_eq!(std::fs::read(&path).unwrap(), expected);

        control(&mut app, KeyCode::F(3));
        let (frame, caret) = draw(&mut app, width, height);
        let rows = [
            (top + 1, "Line 0░"),
            (top + 3, "4C 69 6E 65 20 30 ░"),
            (top + 5, "X░"),
            (top + 7, "58 ░"),
        ];
        for (y, value) in rows {
            let end = field + value.chars().count() as u16;
            assert_eq!(
                text(&frame, y, field, end),
                value,
                "{width}x{height} row {y}"
            );
        }
        assert_eq!(caret, Some((field + 6, top + 1)), "{width}x{height}");
        key(&mut app, KeyCode::Enter);
        let (_, caret) = draw(&mut app, width, height);
        assert_eq!(caret, Some((field + 1, top + 5)), "{width}x{height}");

        key(&mut app, KeyCode::Enter);
        settle(&mut app);
        assert_eq!(prompt(&app), Some(replace_run::Prompt::Ask));
        assert_eq!(app.editor.cursor().get(), LINE);
        answer(&mut app, 'y');
        key(&mut app, KeyCode::Enter);
        assert_eq!(prompt(&app), Some(replace_run::Prompt::Total(1)));
        save(&mut app);
        expected[LINE as usize] = b'X';
        assert_eq!(std::fs::read(&path).unwrap(), expected, "{width}x{height}");
        assert!(!app.editor.document().is_dirty());
    }
}

/// FK-53 (approved): after a run stopped with Esc, HIEW 8.63 asks
/// `Really quit` at the next Esc in the view; hiewbie quits as it always does.
#[test]
fn fk53_escape_after_an_aborted_run_quits() {
    let mut app = view(ViewMode::Hex);
    abort_run(&mut app, false);
    assert_eq!(key(&mut app, KeyCode::Esc), UiAction::Exit);
}

/// The question belongs to the run. After an F7 Search stopped with Esc,
/// HIEW 8.63 quits at the next Esc in the view, whether `Aborted by hacker`
/// was closed with Esc or Enter and whether Down came in between; so does
/// hiewbie.
#[test]
fn fk53_escape_after_an_aborted_search_quits_like_hiew() {
    for close in [KeyCode::Esc, KeyCode::Enter] {
        let mut app = ui(&vec![0; super::search::SEARCH_STEP_BYTES * 3]);
        app.dispatch(Command::SetMode(ViewMode::Hex));
        key(&mut app, KeyCode::F(7));
        type_text(&mut app, "FF");
        key(&mut app, KeyCode::Enter);
        app.advance_search();
        assert!(app.editor.is_searching());
        assert_eq!(key(&mut app, KeyCode::Esc), UiAction::Continue);
        assert!(matches!(
            app.dialog,
            Some(Dialog::SearchNotice("Aborted by hacker"))
        ));
        assert_eq!(key(&mut app, close), UiAction::Continue);
        assert!(app.dialog.is_none());
        if close == KeyCode::Enter {
            assert_eq!(key(&mut app, KeyCode::Down), UiAction::Continue);
        }
        assert_eq!(key(&mut app, KeyCode::Esc), UiAction::Exit);
    }
}

/// HIEW 8.63 leaves the odd spare cell on the right of a run's notices:
/// `Aborted by hacker` and `Total replaces: 1` start at column 31 and
/// `Target not found` at 32 in the frame at column 18 (80x25); at 100x35
/// the frame is at 28 and `Total replaces: 10` starts at 41.
#[test]
fn fk52_notices_leave_the_odd_cell_on_the_right_like_hiew() {
    let column = |app: &mut Ui<MemorySource>, width: u16, height: u16, message: &str| {
        let (frame, _) = draw(app, width, height);
        (0..height)
            .find_map(|y| {
                let row = text(&frame, y, 0, width);
                row.find(message).map(|at| row[..at].chars().count() as u16)
            })
            .unwrap_or_else(|| panic!("{message} at {width}x{height}"))
    };
    let mut app = view(ViewMode::Hex);
    start(&mut app, "Line 0", "X");
    key(&mut app, KeyCode::Esc);
    assert_eq!(column(&mut app, 80, 25, "Aborted by hacker"), 31);

    let mut app = view(ViewMode::Hex);
    start(&mut app, "Line 0", "X");
    answer(&mut app, 'y');
    key(&mut app, KeyCode::Enter);
    assert_eq!(prompt(&app), Some(replace_run::Prompt::Total(1)));
    assert_eq!(column(&mut app, 80, 25, "Total replaces: 1"), 31);

    let mut app = view(ViewMode::Hex);
    start(&mut app, "Line", "X");
    answer(&mut app, 'a');
    assert_eq!(prompt(&app), Some(replace_run::Prompt::Total(32)));
    assert_eq!(column(&mut app, 100, 35, "Total replaces: 32"), 41);

    let mut app = view(ViewMode::Hex);
    start(&mut app, "zzz", "y");
    assert_eq!(column(&mut app, 80, 25, "Target not found"), 32);
}
