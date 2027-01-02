//! The comparison of two files in the editor (#257).

use super::*;

struct Pair {
    _folder: tempfile::TempDir,
    path: std::path::PathBuf,
    app: Ui<MemorySource>,
}

/// The editor with `left` and the comparison with a file that has `right`.
fn compared(left: &[u8], right: &[u8]) -> Pair {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("other.bin");
    std::fs::write(&path, right).unwrap();
    let mut app = ui(left);
    assert!(matches!(
        alt(&mut app, KeyCode::Char('d')),
        UiAction::OpenCompare
    ));
    app.open_compare_prompt(Some(&path));
    assert!(screen(&mut app, 100, 30).contains("Compare with the file"));
    key(&mut app, KeyCode::Enter);
    assert!(matches!(app.dialog, Some(Dialog::Compare(_))));
    Pair {
        _folder: folder,
        path,
        app,
    }
}

fn settle(app: &mut Ui<MemorySource>) {
    while app.compare_pending() {
        app.step_compare();
    }
}

/// The titles of both halves: the offsets of the cursors.
fn offsets(app: &mut Ui<MemorySource>) -> (u64, u64) {
    let shown = screen(app, 80, 25);
    let offset = |line: &str| {
        let (before, _) = line.split_once(" of ").unwrap();
        u64::from_str_radix(before.rsplit(' ').next().unwrap(), 16).unwrap()
    };
    let titles: Vec<u64> = shown
        .lines()
        .filter(|line| line.contains(" of 0"))
        .map(offset)
        .collect();
    assert_eq!(titles.len(), 2, "{shown}");
    (titles[0], titles[1])
}

fn find(app: &mut Ui<MemorySource>, function: u8) -> (u64, u64) {
    key(app, KeyCode::F(function));
    settle(app);
    offsets(app)
}

/// The bytes of a half with the style of a change, from the top.
fn red(app: &mut Ui<MemorySource>, lower: bool) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let cells = terminal.backend().buffer();
    let rows = if lower { 12..22 } else { 1..11 };
    rows.flat_map(|y| (12..59).map(move |x| (x, y)))
        .filter(|&at| cells[at].bg == Color::Red || cells[at].fg == Color::Red)
        .map(|at| cells[at].symbol().to_owned())
        .collect::<String>()
        .as_bytes()
        .chunks(2)
        .map(|pair| String::from_utf8(pair.to_vec()).unwrap())
        .collect()
}

#[test]
fn differences_are_red_in_both_halves_and_f7_f6_walk_them() {
    let left: Vec<u8> = (0..=255).cycle().take(0x1000).collect();
    let mut right = left.clone();
    right[0x25..0x27].copy_from_slice(&[0xAA, 0xBB]);
    right[0x800] = 0xCC;
    right.extend([1, 2, 3]);
    let mut pair = compared(&left, &right);
    let app = &mut pair.app;
    assert_eq!(offsets(app), (0, 0));
    assert_eq!(red(app, false), ["25", "26"]);
    assert_eq!(red(app, true), ["AA", "BB"]);

    assert_eq!(find(app, 7), (0x25, 0x25));
    let shown = screen(app, 80, 25);
    assert!(shown.contains("2 bytes differ at equal offsets"), "{shown}");
    assert!(shown.contains(" of 00001003  by offset"), "{shown}");
    assert_eq!(find(app, 7), (0x800, 0x800));
    assert_eq!(find(app, 7), (0xFFF, 0x1000));
    assert!(screen(app, 80, 25).contains("3 bytes only below"));
    key(app, KeyCode::F(7));
    settle(app);
    assert!(screen(app, 80, 25).contains("No difference behind the cursor"));
    assert_eq!(find(app, 6), (0x800, 0x800));
    assert_eq!(find(app, 6), (0x25, 0x25));
    key(app, KeyCode::F(6));
    settle(app);
    assert!(screen(app, 80, 25).contains("No difference before the cursor"));
    assert_eq!(bytes(app), left);
    assert_eq!(std::fs::read(&pair.path).unwrap(), right);
}

#[test]
fn an_anchor_pairs_bytes_at_other_offsets_and_can_be_forgotten() {
    let left: Vec<u8> = (0..=255).cycle().take(0x400).collect();
    // Twenty bytes came in at 100h.
    let mut right = left.clone();
    right.splice(0x100..0x100, [0xEE; 20]);
    let mut pair = compared(&left, &right);
    let app = &mut pair.app;
    assert_eq!(find(app, 7), (0x100, 0x100));
    // Only the lower file moves, by offset.
    key(app, KeyCode::F(3));
    key(app, KeyCode::Tab);
    key(app, KeyCode::F(5));
    type_text(app, "114");
    key(app, KeyCode::Enter);
    assert_eq!(offsets(app), (0x100, 0x114));
    assert!(screen(app, 80, 25).contains("not linked"));
    key(app, KeyCode::F(4));
    let shown = screen(app, 80, 25);
    assert!(shown.contains("100 belongs to 114"), "{shown}");
    assert!(shown.contains("1 anchor"), "{shown}");
    assert!(red(app, false).is_empty() && red(app, true).is_empty());
    // Both move together again, from either file.
    key(app, KeyCode::Down);
    assert_eq!(offsets(app), (0x110, 0x124));
    key(app, KeyCode::Tab);
    key(app, KeyCode::PageDown);
    let (above, below) = offsets(app);
    assert_eq!(below - above, 20);
    // The first bytes stay together, so the new bytes stand in front of the anchor.
    assert_eq!(find(app, 6), (0x100, 0x100));
    assert!(screen(app, 80, 25).contains("20 bytes only below"));
    key(app, KeyCode::F(6));
    settle(app);
    assert!(screen(app, 80, 25).contains("No difference before the cursor"));

    key(app, KeyCode::F(8));
    assert!(screen(app, 80, 25).contains("begin together again"));
    key(app, KeyCode::Home);
    assert_eq!(find(app, 7), (0x100, 0x100));
    key(app, KeyCode::F(8));
    assert!(screen(app, 80, 25).contains("There are no anchors"));
}

#[test]
fn the_comparison_shows_pending_edits_and_comes_back_after_the_editor() {
    let mut pair = compared(&[0; 64], &[0; 64]);
    let app = &mut pair.app;
    key(app, KeyCode::F(7));
    settle(app);
    assert!(screen(app, 80, 25).contains("No difference behind the cursor"));
    for _ in 0..2 {
        key(app, KeyCode::Down);
    }
    // Enter goes to the place in the editor, where an edit begins.
    key(app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.cursor().get(), 0x20);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    key(app, KeyCode::F(3));
    type_text(app, "5A");
    alt(app, KeyCode::Char('d'));
    app.open_compare_prompt(None);
    let shown = screen(app, 80, 25);
    assert!(shown.contains("with edits"), "{shown}");
    assert_eq!(offsets(app), (0x20, 0x20));
    assert_eq!(red(app, true), ["00"]);

    // A new build: the lower file is longer, and the place stays.
    std::fs::write(&pair.path, [0; 100]).unwrap();
    assert!(matches!(key(app, KeyCode::F(9)), UiAction::RefreshCompare));
    let Some(Dialog::Compare(panel)) = app.dialog.take() else {
        panic!("the comparison is open");
    };
    app.resume_compare(panel);
    let shown = screen(app, 80, 25);
    assert!(shown.contains("The upper one has edits"), "{shown}");
    assert!(shown.contains("of 00000064"), "{shown}");
    assert_eq!(offsets(app), (0x20, 0x20));
    // The file went away.
    std::fs::remove_file(&pair.path).unwrap();
    let Some(Dialog::Compare(panel)) = app.dialog.take() else {
        panic!("the comparison is open");
    };
    app.resume_compare(panel);
    assert!(screen(app, 80, 25).contains("F9 reads both files again: the lower file: "));
    key(app, KeyCode::Esc);
    assert!(app.editor.document().is_dirty());
    assert_eq!(bytes(app)[0x20], 0x5A);
}

#[test]
fn a_changed_file_is_reported_and_read_again_without_its_lost_anchors() {
    let left: Vec<u8> = (0..=255).cycle().take(0x400).collect();
    let mut pair = compared(&left, &left);
    let app = &mut pair.app;
    // Two anchors: 10 with 20 and 300 with 310.
    for (above, below) in [("10", "20"), ("300", "310")] {
        key(app, KeyCode::F(5));
        type_text(app, above);
        key(app, KeyCode::Enter);
        key(app, KeyCode::F(3));
        key(app, KeyCode::Tab);
        key(app, KeyCode::F(5));
        type_text(app, below);
        key(app, KeyCode::Enter);
        key(app, KeyCode::F(4));
        key(app, KeyCode::Tab);
    }
    assert!(screen(app, 80, 25).contains("2 anchors"));

    // A build cuts the lower file during the comparison.
    std::fs::write(&pair.path, &left[..0x200]).unwrap();
    assert!(screen(app, 80, 25).contains("F9 reads both files again: "));
    key(app, KeyCode::F(7));
    settle(app);
    assert!(screen(app, 80, 25).contains("F9 reads both files again: "));
    assert!(matches!(key(app, KeyCode::F(9)), UiAction::RefreshCompare));
    let Some(Dialog::Compare(panel)) = app.dialog.take() else {
        panic!("the comparison is open");
    };
    app.resume_compare(panel);
    let shown = screen(app, 80, 25);
    assert!(
        shown.contains("Read again. 1 anchor has no place any more"),
        "{shown}"
    );
    assert!(shown.contains("of 00000200  1 anchor"), "{shown}");

    // A new file under the same name, with the bytes of before.
    let new = pair.path.with_extension("new");
    std::fs::write(&new, &left).unwrap();
    std::fs::rename(&new, &pair.path).unwrap();
    // Windows looks at the name only now and then between two reads.
    if cfg!(unix) {
        assert!(screen(app, 80, 25).contains("F9 reads both files again: "));
    }
    let Some(Dialog::Compare(panel)) = app.dialog.take() else {
        panic!("the comparison is open");
    };
    app.resume_compare(panel);
    let shown = screen(app, 80, 25);
    assert!(shown.contains("Both files were read again"), "{shown}");
    assert!(shown.contains("of 00000400  1 anchor"), "{shown}");
}

#[test]
fn a_long_search_goes_on_in_slices_and_escape_stops_it() {
    let length = 256 * 1024 * 1024;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("long.bin");
    std::fs::File::create(&path)
        .unwrap()
        .set_len(length)
        .unwrap();
    struct Zeros(u64);
    impl ByteSource for Zeros {
        fn len(&self) -> u64 {
            self.0
        }
        fn read_at(&mut self, _: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
            out.fill(0);
            Ok(out.len())
        }
    }
    let mut app = Ui::new(
        Editor::new(Document::new(Zeros(length)), true),
        "zeros.bin".into(),
    );
    app.open_compare_prompt(Some(&path));
    app.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    app.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::NONE));
    assert!(app.step_compare());
    assert!(app.compare_pending());
    // Other keys wait for the end of the search.
    app.key(KeyEvent::new(KeyCode::F(8), KeyModifiers::NONE));
    assert!(app.compare_pending());
    app.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(!app.compare_pending());
    assert!(matches!(app.dialog, Some(Dialog::Compare(_))));
}

#[test]
fn nothing_of_the_editor_shows_beside_the_rows() {
    let text = b"The editor draws these letters up to the last column. ".repeat(40);
    let mut pair = compared(&text, &text);
    for (width, height) in [(80, 25), (132, 50)] {
        let shown = screen(&mut pair.app, width, height);
        let mut rows = shown.lines();
        // The title of the editor has the version of the program.
        let title = rows.next().unwrap();
        assert!(!title.contains(env!("CARGO_PKG_VERSION")), "{title}");
        for row in rows.take(8) {
            // An address, 16 bytes and their characters.
            assert!(row.trim_end().chars().count() <= 77, "{row}");
        }
    }
}

#[test]
fn every_size_shows_both_cursors() {
    let left: Vec<u8> = (0..=255).cycle().take(0x300).collect();
    let mut pair = compared(&left, &left[..0x180]);
    let app = &mut pair.app;
    key(app, KeyCode::End);
    for (width, height) in [(80, 25), (132, 50), (80, 8), (40, 6), (10, 3)] {
        screen(app, width, height);
    }
    assert_eq!(offsets(app), (0x2FF, 0x17F));
    key(app, KeyCode::Home);
    assert_eq!(offsets(app), (0, 0));
    // A file that is not there keeps the question open.
    let mut app = ui(&[0; 4]);
    app.open_compare_prompt(Some(std::path::Path::new("/no/such/file")));
    key(&mut app, KeyCode::Enter);
    assert!(matches!(app.dialog, Some(Dialog::FileName(_))));
}

#[test]
fn f10_finds_an_insertion_and_keeps_the_anchors_of_the_user() {
    // No block of sixteen bytes comes twice.
    let left: Vec<u8> = (0..1024u32)
        .flat_map(|number| number.wrapping_mul(0x9E37_79B9).to_le_bytes())
        .collect();
    let mut right = left.clone();
    right.splice(0x200..0x200, [0xEE; 32]);
    right[0x900] ^= 0xFF;
    let mut pair = compared(&left, &right);
    let app = &mut pair.app;
    // By offset nearly everything behind the insertion differs.
    assert!(screen(app, 80, 25).contains(" by offset"));
    assert_eq!(find(app, 7), (0x200, 0x200));
    key(app, KeyCode::F(10));
    settle(app);
    let shown = screen(app, 80, 25);
    assert!(
        shown.contains("1 new anchor: 32 bytes inserted, 0 removed, 1 changed"),
        "{shown}"
    );
    assert!(shown.contains("  1 anchor"), "{shown}");
    assert_eq!(offsets(app), (0x200, 0x220));
    assert_eq!(find(app, 7), (0x8E0, 0x900));

    // Again: nothing new. The anchor of the user stays.
    key(app, KeyCode::F(10));
    settle(app);
    let shown = screen(app, 80, 25);
    assert!(
        shown.contains("No new anchor: 32 bytes inserted"),
        "{shown}"
    );

    // Esc stops the work, and the comparison is the one of before.
    key(app, KeyCode::F(8));
    key(app, KeyCode::F(10));
    key(app, KeyCode::Esc);
    assert!(screen(app, 80, 25).contains("The search was stopped"));
    assert!(screen(app, 80, 25).contains(" by offset"));
}
