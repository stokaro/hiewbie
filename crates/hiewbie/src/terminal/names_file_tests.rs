//! The Names file keys against HIEW 8.63 (#942): F10 Load, F11 Store, F12
//! Import and Shift+F12 Export, with their path prompt.

use super::*;
use hiewbie_core::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};

use super::annotations::ListPrompt;
use super::name_transfer::{Prompt, PromptAction, Transfer};

/// A HIEW 8.63 binary Names file with the name `AlphaMix` at file offset 4.
const ALPHA_MIX: &[u8] = include_bytes!("../../../../tests/fixtures/hiew_names/rawone.names");

/// The same name as hiewbie writes it: the BriefLZ stream keeps the zero
/// bytes as literals where HIEW 8.63 uses a match.
const STORED_ALPHA_MIX: &[u8] = b"HiewNames\0\0\0\0\0\x07PBLZ\x01\x12\0\0\0\x16\0\0\0\x94T\x93\xba\x04\0\0\0\0\0\0\0\0\0\0AlphaMix\0\0\0";

fn text(frame: &ratatui::buffer::Buffer, y: u16, from: u16, to: u16) -> String {
    (from..to).map(|x| frame[(x, y)].symbol()).collect()
}

fn colors(frame: &ratatui::buffer::Buffer, x: u16, y: u16) -> (Color, Color) {
    (frame[(x, y)].fg, frame[(x, y)].bg)
}

/// The text of the selected Names row at 80×25.
fn selected_row<S: ByteSource>(app: &mut Ui<S>) -> String {
    let frame = screen_cells(app, 80, 25);
    (4..21)
        .find(|&y| colors(&frame, 8, y) == (Color::White, Color::Black))
        .map(|y| text(&frame, y, 8, 30).trim_end().to_owned())
        .unwrap_or_default()
}

fn caret<S: ByteSource>(app: &mut Ui<S>, width: u16, height: u16) -> (u16, u16) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let position = terminal.get_cursor_position().unwrap();
    (position.x, position.y)
}

fn put<S: ByteSource>(app: &mut Ui<S>, offset: u64, kind: TextAnnotation, text: &str) {
    app.dispatch(Command::Goto(FileOffset::new(offset)));
    app.dispatch_checked(Command::SetAnnotationText {
        kind,
        domain: AnnotationDomain::File,
        text: AnnotationText::new(text).unwrap(),
        id: None,
    })
    .unwrap();
}

/// The rows of Names at 80×25 from the first, without the frame.
fn rows<S: ByteSource>(app: &mut Ui<S>) -> Vec<String> {
    let frame = screen_cells(app, 80, 25);
    (4..21)
        .map(|y| text(&frame, y, 8, 72).trim_end().to_owned())
        .take_while(|row| !row.is_empty())
        .collect()
}

fn footer(frame: &ratatui::buffer::Buffer, width: u16, height: u16) -> String {
    text(frame, height - 1, 0, width)
}

fn window<S: ByteSource>(app: &mut Ui<S>) -> Option<&mut annotations::Panel> {
    match app.dialog.as_mut() {
        Some(Dialog::Annotations(panel)) => Some(panel),
        _ => None,
    }
}

/// `Names` over a document with HIEW's sample names, with a path prompt
/// whose field and folder the test chooses.
fn prompt_over_names(transfer: Transfer, path: &str) -> Ui<MemorySource> {
    let source: Vec<u8> = (0..0x200u32)
        .map(|index| b'a' + (index % 26) as u8)
        .collect();
    let mut app = ui(&source);
    put(&mut app, 0, TextAnnotation::Name, "zeta");
    put(&mut app, 6, TextAnnotation::Name, "beta");
    key(&mut app, KeyCode::F(12));
    let prompt = Prompt::new(
        transfer,
        Some(path),
        Path::new("fixture.bin"),
        Some(PathBuf::from("probe")),
    );
    window(&mut app)
        .unwrap()
        .set_prompt(Some(ListPrompt::File(Box::new(prompt))));
    app
}

#[test]
fn names_file_prompt_takes_the_hiew_cells_at_both_screen_sizes() {
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        for transfer in [
            Transfer::Load,
            Transfer::Store,
            Transfer::Import,
            Transfer::Export,
        ] {
            let mut app = prompt_over_names(transfer, "lines-32.names");
            let frame = screen_cells(&mut app, width, height);
            // A 70 by 5 gray surface in the middle of the screen, a double
            // frame inset two columns and the close box above its corner.
            let (left, top) = ((width - 70) / 2, (height - 5) / 2);
            assert_eq!(text(&frame, top, left + 67, left + 70), "[x]");
            assert_eq!(
                colors(&frame, left + 67, top),
                (Color::DarkGray, Color::Gray)
            );
            assert_eq!(colors(&frame, left, top), (Color::Black, Color::Gray));
            assert_eq!(frame[(left + 2, top + 1)].symbol(), "╔");
            assert_eq!(frame[(left + 67, top + 3)].symbol(), "╝");
            // No title: the top border is plain.
            assert_eq!(text(&frame, top + 1, left + 3, left + 67), "═".repeat(64));
            // The 62-cell field, white on cyan and filled with ░.
            let field = text(&frame, top + 2, left + 4, left + 66);
            assert_eq!(field, format!("lines-32.names{}", "░".repeat(48)));
            assert_eq!(
                colors(&frame, left + 4, top + 2),
                (Color::White, Color::Cyan)
            );
            assert_eq!(
                colors(&frame, left + 65, top + 2),
                (Color::White, Color::Cyan)
            );
            for x in [left + 3, left + 66] {
                assert_eq!(colors(&frame, x, top + 2), (Color::Black, Color::Gray));
            }
            // The current folder, centered between the lower corners.
            assert_eq!(
                text(&frame, top + 3, left + 3, left + 67),
                format!("{}probe{}", "═".repeat(29), "═".repeat(30))
            );
            assert_eq!(caret(&mut app, width, height), (left + 18, top + 2));
            // The shadow two columns right and one row down is black.
            assert_eq!(frame[(left + 70, top + 2)].bg, Color::Black);
            assert_eq!(frame[(left + 2, top + 5)].bg, Color::Black);
            // F9 Files, except under Export, which shows no key.
            let bar = footer(&frame, width, height);
            if transfer == Transfer::Export {
                assert!(bar.chars().all(|c| c.is_ascii_digit() || c == ' '), "{bar}");
            } else {
                assert!(bar.contains(" 9Files 10"), "{bar}");
                assert_eq!(bar.matches(char::is_alphabetic).count(), 5, "{bar}");
            }
        }
    }
}

#[test]
fn names_file_prompt_marks_a_path_that_starts_left_of_the_field() {
    let long = format!("a/{}.names", "b".repeat(70));
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        let mut app = prompt_over_names(Transfer::Load, &long);
        let frame = screen_cells(&mut app, width, height);
        let (left, top) = ((width - 70) / 2, (height - 5) / 2);
        // HIEW 8.63 shows the last 61 characters, the caret cell and `<`
        // in the blank cell before the field.
        assert_eq!(frame[(left + 3, top + 2)].symbol(), "<");
        assert_eq!(
            colors(&frame, left + 3, top + 2),
            (Color::Black, Color::Gray)
        );
        assert_eq!(
            text(&frame, top + 2, left + 4, left + 66),
            format!("{}░", &long[long.len() - 61..])
        );
        assert_eq!(caret(&mut app, width, height), (left + 65, top + 2));
    }
    // A path that fits shows no mark.
    let mut app = prompt_over_names(Transfer::Load, &long[..60]);
    assert_eq!(screen_cells(&mut app, 80, 25)[(8, 12)].symbol(), " ");
}

#[test]
fn names_file_keys_replace_extend_and_remember_the_typed_path() {
    let mut app = prompt_over_names(Transfer::Load, "first.names");
    // The first typed character replaces the proposed path.
    type_text(&mut app, "x");
    assert_eq!(text(&screen_cells(&mut app, 80, 25), 12, 9, 12), "x░░");
    // Escape returns to Names.
    key(&mut app, KeyCode::Esc);
    assert!(matches!(
        app.dialog,
        Some(Dialog::Annotations(annotations::Panel::List {
            prompt: None,
            ..
        }))
    ));

    // F10 proposes the document path with `.names`, F12 with `.namet`.
    for (slot, modifiers, extension) in [
        (10, KeyModifiers::NONE, ".names"),
        (11, KeyModifiers::NONE, ".names"),
        (12, KeyModifiers::NONE, ".namet"),
        (12, KeyModifiers::SHIFT, ".namet"),
    ] {
        app.key(KeyEvent::new(KeyCode::F(slot), modifiers));
        let field = text(&screen_cells(&mut app, 80, 25), 12, 9, 71);
        let proposed = std::path::absolute("fixture.bin")
            .unwrap()
            .with_extension(&extension[1..]);
        let proposed = proposed.to_str().unwrap();
        let shown = &proposed[proposed.len().saturating_sub(61)..];
        assert_eq!(field.trim_end_matches('░'), shown, "F{slot}");
        // Backspace as the first key removes the last character.
        key(&mut app, KeyCode::Backspace);
        let frame = screen_cells(&mut app, 80, 25);
        let field = text(&frame, 12, 9, 71);
        assert!(
            field.trim_end_matches('░').ends_with(&extension[..5]),
            "{field}"
        );
        // HIEW 8.63 shows `9Files` under Export too once a key came.
        assert!(footer(&frame, 80, 25).contains(" 9Files 10"), "F{slot}");
        key(&mut app, KeyCode::Esc);
    }

    // F9 lists the folder in the main loop; the chosen path goes into the
    // field, and typing extends it.
    key(&mut app, KeyCode::F(10));
    assert_eq!(key(&mut app, KeyCode::F(9)), UiAction::BrowseNamesFile);
    window(&mut app)
        .unwrap()
        .file_prompt()
        .unwrap()
        .finish_browsing(Some(Path::new("picked.names")));
    type_text(&mut app, "2");
    assert_eq!(
        text(&screen_cells(&mut app, 80, 25), 12, 9, 23),
        "picked.names2░"
    );
    // Enter resolves the path in the folder under the field and leaves the
    // file work to the main loop.
    let UiAction::NamesFile(request) = key(&mut app, KeyCode::Enter) else {
        panic!("expected a Names file request");
    };
    assert_eq!(request.transfer, Transfer::Load);
    assert_eq!(request.typed, "picked.names2");
    assert_eq!(
        request.path,
        std::env::current_dir().unwrap().join("picked.names2")
    );
    assert!(!request.then_clear && !request.replace);

    // F10 and F11 share the last entered path, F12 and Shift+F12 another.
    key(&mut app, KeyCode::F(11));
    assert_eq!(
        text(&screen_cells(&mut app, 80, 25), 12, 9, 23),
        "picked.names2░"
    );
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(12));
    type_text(&mut app, "text.namet");
    assert!(matches!(
        key(&mut app, KeyCode::Enter),
        UiAction::NamesFile(_)
    ));
    // An escaped prompt changes nothing.
    key(&mut app, KeyCode::F(10));
    type_text(&mut app, "dropped");
    key(&mut app, KeyCode::Esc);
    app.key(KeyEvent::new(KeyCode::F(12), KeyModifiers::SHIFT));
    assert_eq!(
        text(&screen_cells(&mut app, 80, 25), 12, 9, 20),
        "text.namet░"
    );
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(10));
    assert_eq!(
        text(&screen_cells(&mut app, 80, 25), 12, 9, 23),
        "picked.names2░"
    );
}

#[test]
fn names_file_prompt_action_keeps_unknown_keys_out_of_the_field() {
    let mut prompt = Prompt::new(
        Transfer::Export,
        Some("out.namet"),
        Path::new("fixture.bin"),
        None,
    );
    assert!(prompt.functions().is_empty());
    // F10 does nothing; typing after it extends the path.
    assert!(matches!(
        prompt.key(KeyEvent::new(KeyCode::F(10), KeyModifiers::NONE)),
        PromptAction::Continue
    ));
    prompt.key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
    assert_eq!(prompt.draft(), Path::new("out.namet2"));
    // F9 lists the folder under Export too.
    assert!(matches!(
        prompt.key(KeyEvent::new(KeyCode::F(9), KeyModifiers::NONE)),
        PromptAction::Browse
    ));
    assert!(!prompt.functions().is_empty());
}

/// A file-backed document, so that the keys read and write real files.
fn file_app() -> (tempfile::TempDir, PathBuf, Vec<u8>, Ui<FileSource>) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("lines.txt");
    let bytes: Vec<u8> = (0..0x200u32)
        .map(|index| b'a' + (index % 26) as u8)
        .collect();
    std::fs::write(&path, &bytes).unwrap();
    let document = Document::new(FileSource::open(&path).unwrap());
    let app = Ui::new(Editor::new(document, false), path.clone().into_os_string());
    (directory, path, bytes, app)
}

/// What the main loop does with a Names action.
fn settle(app: &mut Ui<FileSource>, action: UiAction) {
    match action {
        UiAction::NamesFile(request) => {
            let read = matches!(request.transfer, Transfer::Load | Transfer::Import)
                .then(|| hiewbie::file::name_transfer::read_names_file(&request.path));
            app.names_file(request, read);
        }
        UiAction::ImportNames(delta) => app.import_names(delta),
        UiAction::KeepImportedNames => app.keep_imported_names(),
        UiAction::Continue => {}
        action => panic!("unexpected {action:?}"),
    }
}

/// Opens the prompt of a Names key, types `path` over the proposed one and
/// presses Enter.
fn submit(app: &mut Ui<FileSource>, slot: u8, modifiers: KeyModifiers, path: &str) {
    app.key(KeyEvent::new(KeyCode::F(slot), modifiers));
    type_text(app, path);
    let action = key(app, KeyCode::Enter);
    settle(app, action);
}

fn press(app: &mut Ui<FileSource>, code: KeyCode) {
    let action = key(app, code);
    settle(app, action);
}

fn no_sidecar(directory: &tempfile::TempDir) {
    let names: Vec<_> = std::fs::read_dir(directory.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(
        !names.iter().any(|name| name.contains("hiewbie")),
        "{names:?}"
    );
}

#[test]
fn names_f11_stores_hiew_bytes_and_f10_loads_them_over_the_names() {
    let (directory, path, original, mut app) = file_app();
    let stored = directory.path().join("lines.names");
    put(&mut app, 4, TextAnnotation::Name, "AlphaMix");
    key(&mut app, KeyCode::F(12));
    // F11 writes HIEW's bytes for the name, and replaces an existing file
    // without a question.
    std::fs::write(&stored, b"old").unwrap();
    submit(&mut app, 11, KeyModifiers::NONE, stored.to_str().unwrap());
    assert_eq!(std::fs::read(&stored).unwrap(), STORED_ALPHA_MIX);
    assert!(matches!(
        window(&mut app),
        Some(annotations::Panel::List { prompt: None, .. })
    ));
    // The names are saved: F8 clears them without a question.
    key(&mut app, KeyCode::F(8));
    assert!(rows(&mut app).is_empty());

    // F10 replaces the names and comments, and keeps the color marks. It
    // reads the file that HIEW 8.63 wrote.
    std::fs::write(&stored, ALPHA_MIX).unwrap();
    put(&mut app, 4, TextAnnotation::Name, "beta");
    put(&mut app, 8, TextAnnotation::Comment, "keep");
    app.dispatch(Command::SelectFileBlock(FileRange {
        offset: FileOffset::new(0x20),
        len: 4,
    }));
    app.dispatch_checked(Command::SetAnnotationColor(
        hiewbie_core::annotations::MarkColor::Green.into(),
    ))
    .unwrap();
    // The prompt offers the path entered last for F11.
    key(&mut app, KeyCode::F(10));
    let action = key(&mut app, KeyCode::Enter);
    settle(&mut app, action);
    assert_eq!(
        rows(&mut app),
        [" 00000004  AlphaMix", " 00000020  ■■ Green  length 4"]
    );
    assert!(app.annotation_visit.dirty);
    // A loaded file counts as saved.
    key(&mut app, KeyCode::F(8));
    assert_eq!(rows(&mut app), [" 00000020  ■■ Green  length 4"]);
    assert_eq!(std::fs::read(&path).unwrap(), original);
    no_sidecar(&directory);
}

#[test]
fn names_f12_import_and_f10_load_keep_zero_fill_and_reject_a_section_gap() {
    let (directory, path, _, _) = file_app();
    let mut bytes = pe_fixture();
    // The last 100h bytes of .text and all of .bss have no file offset.
    bytes[0x86..0x88].copy_from_slice(&2_u16.to_le_bytes());
    bytes[0xd0..0xd4].copy_from_slice(&0x3000_u32.to_le_bytes());
    bytes[0x190..0x194].copy_from_slice(&0x300_u32.to_le_bytes());
    bytes[0x1b0..0x1b4].copy_from_slice(b".bss");
    bytes[0x1b8..0x1bc].copy_from_slice(&0x80_u32.to_le_bytes());
    bytes[0x1bc..0x1c0].copy_from_slice(&0x2000_u32.to_le_bytes());
    bytes[0x1d4..0x1d8].copy_from_slice(&0xc000_0080_u32.to_le_bytes());
    std::fs::write(&path, &bytes).unwrap();
    let import = directory.path().join("input.namet");
    let store = directory.path().join("transfer.names");
    std::fs::write(&import, b".1400011ff  tail\n.140001fff  bss\n").unwrap();
    let document = Document::new(FileSource::open(&path).unwrap());
    let mut app = Ui::new(Editor::new(document, false), path.clone().into_os_string());
    app.dispatch(Command::SetMode(ViewMode::Hex));
    let cursor = app.editor.cursor();
    key(&mut app, KeyCode::F(12));
    submit(&mut app, 12, KeyModifiers::NONE, import.to_str().unwrap());
    type_text(&mut app, "1");
    press(&mut app, KeyCode::Enter);
    let message = screen(&mut app, 80, 25);
    assert!(message.contains("2 names are imported"), "{message}");
    press(&mut app, KeyCode::Enter);
    let expected = [
        ".00000001`40002000  [virtual] bss",
        ".00000001`40001200  [virtual] tail",
    ];
    assert_eq!(rows(&mut app), expected);
    submit(&mut app, 11, KeyModifiers::NONE, store.to_str().unwrap());
    press(&mut app, KeyCode::F(8));
    assert!(rows(&mut app).is_empty());
    submit(&mut app, 10, KeyModifiers::NONE, store.to_str().unwrap());
    assert_eq!(rows(&mut app), expected);
    press(&mut app, KeyCode::F(3));
    assert_eq!(rows(&mut app), [expected[1], expected[0]]);

    let before = app.editor.annotations().clone();
    std::fs::write(&import, b"00000001  backed\n.140001300  gap\n").unwrap();
    submit(&mut app, 12, KeyModifiers::NONE, import.to_str().unwrap());
    press(&mut app, KeyCode::Enter);
    let message = screen(&mut app, 100, 35);
    assert!(message.contains("Line 2:"), "{message}");
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.editor.annotations(), &before);
    assert_eq!(app.editor.cursor(), cursor);
    assert!(!app.editor.document().is_dirty());
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    no_sidecar(&directory);
}

#[test]
fn names_f10_and_f11_failures_keep_the_typed_path_above_the_message() {
    let (directory, path, original, mut app) = file_app();
    put(&mut app, 4, TextAnnotation::Name, "AlphaMix");
    key(&mut app, KeyCode::F(12));
    let text_file = directory.path().join("seed.namet");
    std::fs::write(&text_file, b" 00000004  seed\r\n").unwrap();
    let missing = directory.path().join("nodir").join("x.names");
    for (slot, typed, message) in [
        (10, "missing.names".to_owned(), "Couldn't open file"),
        (10, text_file.to_str().unwrap().to_owned(), "Invalid data"),
        (
            11,
            missing.to_str().unwrap().to_owned(),
            "Couldn't create/open file",
        ),
    ] {
        submit(&mut app, slot, KeyModifiers::NONE, &typed);
        for (width, height) in [(80u16, 25u16), (100, 35)] {
            let frame = screen_cells(&mut app, width, height);
            // HIEW 8.63's green box: sixteen cells wider than the path,
            // three rows above the red message, the path on its middle row.
            let length = typed.chars().count() as u16;
            let box_width = (length + 16).min(width);
            let (left, top) = ((width - box_width) / 2, (height - 5) / 2 - 3);
            assert_eq!(
                colors(&frame, left, top),
                (Color::LightYellow, Color::Green),
                "{typed}"
            );
            assert_eq!(
                text(&frame, top, left + box_width - 3, left + box_width),
                "[x]"
            );
            assert_eq!(
                colors(&frame, left + box_width - 3, top),
                (Color::DarkGray, Color::Green)
            );
            let shown = text(&frame, top + 2, left + 3, left + box_width - 3);
            if length <= width - 16 {
                assert_eq!(shown.trim(), typed);
            }
            // The red message over it, in the middle of the screen.
            let message_top = (height - 5) / 2;
            let message_left = (width - 48) / 2;
            assert_eq!(
                colors(&frame, message_left, message_top),
                (Color::LightYellow, Color::Red)
            );
            assert_eq!(
                text(&frame, message_top + 2, message_left + 3, message_left + 45).trim(),
                message
            );
        }
        // Any key closes both and changes nothing.
        key(&mut app, KeyCode::Char('q'));
        assert_eq!(rows(&mut app), [" 00000004  AlphaMix"]);
    }
    assert!(!missing.exists());
    assert_eq!(std::fs::read(&path).unwrap(), original);
    no_sidecar(&directory);
}

#[test]
fn names_f12_imports_after_shift_offsets_and_reports_the_skipped_lines() {
    let (directory, path, original, mut app) = file_app();
    put(&mut app, 4, TextAnnotation::Name, "old4");
    put(&mut app, 0x10, TextAnnotation::Name, "old10");
    put(&mut app, 0x10, TextAnnotation::Comment, "oldc");
    let import = directory.path().join("coll.namet");
    std::fs::write(
        &import,
        b" 00000004  new4\r\n garbage\r\n 00000010  new10\r\n 00000010 *newc\r\n 00000020  fresh\r\n",
    )
    .unwrap();
    key(&mut app, KeyCode::F(12));
    let before = rows(&mut app);
    assert_eq!(selected_row(&mut app), " 00000010  old10");
    submit(&mut app, 12, KeyModifiers::NONE, import.to_str().unwrap());
    // HIEW 8.63 asks how far to move the records.
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(text(&frame, 11, 30, 49), "╔═ Shift offsets ═╗");
    assert_eq!(text(&frame, 12, 32, 47), format!("+0{}", "░".repeat(13)));
    assert_eq!(caret(&mut app, 80, 25), (34, 12));
    // Enter reports the lines it skips: syntax errors and collisions with
    // names and comments of the same kind, in a window eight columns
    // narrower than the screen.
    let action = key(&mut app, KeyCode::Enter);
    assert_eq!(action, UiAction::ImportNames(0));
    settle(&mut app, action);
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        let frame = screen_cells(&mut app, width, height);
        // Eight rows centered, the odd spare row above them.
        let top = (height - 8).div_ceil(2);
        assert_eq!(text(&frame, top, width - 7, width - 4), "[x]");
        assert_eq!(frame[(6, top + 1)].symbol(), "╔");
        assert_eq!(frame[(width - 7, top + 6)].symbol(), "╝");
        let lines: Vec<String> = (top + 2..top + 6)
            .map(|y| text(&frame, y, 8, width - 8).trim_end().to_owned())
            .collect();
        assert_eq!(
            lines,
            [
                "Collision on line 1: 00000004  new4",
                "Syntax on line 2: garbage",
                "Collision on line 3: 00000010  new10",
                "Collision on line 4: 00000010 *newc",
            ]
        );
        assert_eq!(colors(&frame, 8, top + 2), (Color::Black, Color::Gray));
        assert!(
            footer(&frame, width, height)
                .chars()
                .all(|c| c.is_ascii_digit() || c == ' ' || c == '▒')
        );
    }
    // Names shows the old entries until the count closes. A function key
    // leaves the report open.
    assert_eq!(rows(&mut app), before);
    press(&mut app, KeyCode::F(8));
    assert!(screen(&mut app, 80, 25).contains("Syntax on line 2: garbage"));
    press(&mut app, KeyCode::Char('q'));
    assert!(screen(&mut app, 80, 25).contains("1 names are imported"));
    assert_eq!(rows(&mut app), before);
    press(&mut app, KeyCode::Esc);
    assert_eq!(
        rows(&mut app),
        [
            " 00000020  fresh",
            " 00000010  old10",
            " 00000004  old4",
            " 00000010 ;oldc",
        ]
    );
    // The selection stays on the same entry, now on the second row.
    assert_eq!(selected_row(&mut app), " 00000010  old10");
    assert!(app.annotation_visit.dirty);

    // The distance moves file offsets, here in decimal.
    let moved = directory.path().join("moved.namet");
    std::fs::write(&moved, b" 00000004  imported\r\n").unwrap();
    submit(&mut app, 12, KeyModifiers::NONE, moved.to_str().unwrap());
    type_text(&mut app, "10t");
    press(&mut app, KeyCode::Enter);
    assert!(screen(&mut app, 80, 25).contains("1 names are imported"));
    press(&mut app, KeyCode::Enter);
    assert!(rows(&mut app).contains(&" 0000000E  imported".to_owned()));

    // Hiewbie refuses a record outside the file and changes nothing (H22-14).
    let count = rows(&mut app).len();
    let outside = directory.path().join("outside.namet");
    std::fs::write(&outside, b" 00000001  inside\r\n 00100000  outside\r\n").unwrap();
    submit(&mut app, 12, KeyModifiers::NONE, outside.to_str().unwrap());
    press(&mut app, KeyCode::Enter);
    let message = screen(&mut app, 80, 25);
    assert!(
        message.contains("Line 2: Address is outside the backed file"),
        "{message}"
    );
    press(&mut app, KeyCode::Esc);
    assert_eq!(rows(&mut app).len(), count);

    // A missing file names the typed path.
    submit(&mut app, 12, KeyModifiers::NONE, "missing.namet");
    assert!(screen(&mut app, 80, 25).contains("Couldn't open file missing.namet"));
    key(&mut app, KeyCode::Esc);
    // Escape at the distance imports nothing.
    let count = rows(&mut app).len();
    submit(&mut app, 12, KeyModifiers::NONE, moved.to_str().unwrap());
    key(&mut app, KeyCode::Esc);
    assert_eq!(rows(&mut app).len(), count);
    assert_eq!(std::fs::read(&path).unwrap(), original);
    no_sidecar(&directory);
}

/// The report lines at 80×25: the text rows, the last row and the range in
/// the bottom frame.
fn report_rows<S: ByteSource>(app: &mut Ui<S>) -> (Vec<String>, String) {
    let frame = screen_cells(app, 80, 25);
    let lines = (4..21)
        .map(|y| text(&frame, y, 8, 60).trim_end().to_owned())
        .collect();
    (lines, text(&frame, 21, 6, 74))
}

#[test]
fn names_f12_report_counts_and_scrolls_the_lines_it_cannot_show() {
    let (directory, _path, _original, mut app) = file_app();
    let many = directory.path().join("many.namet");
    let lines: String = (0..30)
        .map(|i| format!(" {:08X}  m{i:02}\r\n", 4 * i))
        .collect();
    std::fs::write(&many, lines).unwrap();
    key(&mut app, KeyCode::F(12));
    submit(&mut app, 12, KeyModifiers::NONE, many.to_str().unwrap());
    press(&mut app, KeyCode::Enter);
    assert!(screen(&mut app, 80, 25).contains("30 names are imported"));
    press(&mut app, KeyCode::Esc);
    // The same file again collides on every line.
    key(&mut app, KeyCode::F(12));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    let line = |index: usize| {
        format!(
            "Collision on line {}: {:08X}  m{index:02}",
            index + 1,
            4 * index
        )
    };
    for (width, height, shown) in [(80u16, 25u16, 16u16), (100, 35, 26)] {
        let frame = screen_cells(&mut app, width, height);
        // The window grows to four rows less than the screen.
        assert_eq!(text(&frame, 2, width - 7, width - 4), "[x]");
        assert_eq!(frame[(width - 7, height - 4)].symbol(), "╝");
        assert_eq!(
            text(&frame, 4 + shown - 1, 8, 60).trim_end(),
            line(usize::from(shown) - 1)
        );
        // H22-16: the last row counts every line below, and the bottom
        // frame shows the range.
        assert_eq!(
            text(&frame, 4 + shown, 8, 60).trim_end(),
            format!("...and more ({})...", 30 - shown)
        );
        let bottom = text(&frame, height - 4, 6, width - 6);
        assert!(bottom.contains(&format!(" 1-{shown} of 30 ")), "{bottom}");
        assert_eq!(colors(&frame, 8, 4), (Color::Black, Color::Gray));
    }
    // The movement keys scroll the report at 80×25.
    let expect = |app: &mut Ui<FileSource>, first: usize, below: usize| {
        let (rows, bottom) = report_rows(app);
        let shown = if below == 0 { 17 } else { 16 };
        let expected: Vec<String> = (first..first + shown).map(line).collect();
        assert_eq!(rows[..shown], expected[..]);
        if below != 0 {
            assert_eq!(rows[16], format!("...and more ({below})..."));
        }
        let range = format!(" {}-{} of 30 ", first + 1, first + shown);
        assert!(bottom.contains(&range), "{bottom}");
    };
    press(&mut app, KeyCode::Down);
    expect(&mut app, 1, 13);
    press(&mut app, KeyCode::End);
    expect(&mut app, 13, 0);
    press(&mut app, KeyCode::Down);
    expect(&mut app, 13, 0);
    press(&mut app, KeyCode::Up);
    expect(&mut app, 12, 2);
    press(&mut app, KeyCode::PageUp);
    expect(&mut app, 0, 14);
    press(&mut app, KeyCode::PageDown);
    expect(&mut app, 13, 0);
    press(&mut app, KeyCode::Home);
    expect(&mut app, 0, 14);
    // Nothing was added, so another key returns to Names without a count.
    press(&mut app, KeyCode::Esc);
    assert!(matches!(
        window(&mut app),
        Some(annotations::Panel::List { prompt: None, .. })
    ));
    assert_eq!(rows(&mut app).len(), 17);
}

#[test]
fn names_shift_f12_exports_namet_and_asks_before_replacing_a_file() {
    let (directory, path, original, mut app) = file_app();
    put(&mut app, 4, TextAnnotation::Name, "alpha");
    put(&mut app, 8, TextAnnotation::Comment, "note");
    put(&mut app, 0xC, TextAnnotation::Name, "gamma");
    let output = directory.path().join("out.namet");
    key(&mut app, KeyCode::F(12));
    submit(&mut app, 12, KeyModifiers::SHIFT, output.to_str().unwrap());
    const EXPORTED: &[u8] = b" 00000004  alpha\r\n 00000008 *note\r\n 0000000C  gamma\r\n";
    assert_eq!(std::fs::read(&output).unwrap(), EXPORTED);
    // An export does not save the names: F8 still asks.
    key(&mut app, KeyCode::F(8));
    assert!(screen(&mut app, 80, 25).contains("Names are changed. Save to file ?"));
    key(&mut app, KeyCode::Char('q'));
    assert!(screen(&mut app, 80, 25).contains("Names are changed"));
    // Leave the question through Y and its store prompt instead.
    key(&mut app, KeyCode::Char('y'));
    let stored = directory.path().join("kept.names");
    type_text(&mut app, stored.to_str().unwrap());
    let action = key(&mut app, KeyCode::Enter);
    assert!(matches!(&action, UiAction::NamesFile(request) if request.then_clear));
    settle(&mut app, action);
    assert!(rows(&mut app).is_empty());
    assert!(stored.exists());

    // An existing file brings HIEW's menu: Overwrite or Cancel.
    put(&mut app, 4, TextAnnotation::Name, "omega");
    app.key(KeyEvent::new(KeyCode::F(12), KeyModifiers::SHIFT));
    press(&mut app, KeyCode::Enter);
    let frame = screen_cells(&mut app, 80, 25);
    assert_eq!(text(&frame, 10, 52, 55), "[x]");
    assert_eq!(colors(&frame, 52, 10), (Color::DarkGray, Color::Cyan));
    assert_eq!(colors(&frame, 24, 10), (Color::Black, Color::Cyan));
    assert_eq!(text(&frame, 11, 26, 53), "╔ File already exists... ═╗");
    assert_eq!(text(&frame, 12, 27, 52), "        Overwrite        ");
    assert_eq!(colors(&frame, 28, 12), (Color::White, Color::Black));
    assert_eq!(colors(&frame, 27, 12), (Color::Black, Color::Cyan));
    assert_eq!(text(&frame, 13, 27, 52), "         Cancel          ");
    assert_eq!(colors(&frame, 28, 13), (Color::Blue, Color::Cyan));
    assert_eq!(frame[(26, 14)].symbol(), "╚");
    assert_eq!(frame[(55, 12)].bg, Color::Black);
    // Cancel keeps the file.
    press(&mut app, KeyCode::Down);
    assert_eq!(
        colors(&screen_cells(&mut app, 80, 25), 28, 13),
        (Color::White, Color::Black)
    );
    press(&mut app, KeyCode::Enter);
    assert_eq!(std::fs::read(&output).unwrap(), EXPORTED);
    app.key(KeyEvent::new(KeyCode::F(12), KeyModifiers::SHIFT));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Esc);
    assert_eq!(std::fs::read(&output).unwrap(), EXPORTED);
    // Overwrite replaces it.
    app.key(KeyEvent::new(KeyCode::F(12), KeyModifiers::SHIFT));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    assert_eq!(std::fs::read(&output).unwrap(), b" 00000004  omega\r\n");
    // A folder that does not exist.
    let missing = directory.path().join("nodir").join("x.namet");
    submit(&mut app, 12, KeyModifiers::SHIFT, missing.to_str().unwrap());
    assert!(screen(&mut app, 80, 25).contains("Couldn't open file"));
    assert!(!missing.exists());
    assert_eq!(std::fs::read(&path).unwrap(), original);
    no_sidecar(&directory);
}

#[test]
fn names_f8_store_prompt_clears_the_names_after_enter_or_escape() {
    for escape in [false, true] {
        let (directory, path, original, mut app) = file_app();
        put(&mut app, 4, TextAnnotation::Name, "AlphaMix");
        key(&mut app, KeyCode::F(12));
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::Char('Y'));
        // HIEW 8.63 offers F11 Store with the document's `.names` file.
        let frame = screen_cells(&mut app, 80, 25);
        assert!(footer(&frame, 80, 25).contains(" 9Files 10"));
        assert!(
            text(&frame, 12, 9, 71)
                .trim_end_matches('░')
                .ends_with("lines.names")
        );
        let action = key(&mut app, if escape { KeyCode::Esc } else { KeyCode::Enter });
        settle(&mut app, action);
        assert!(rows(&mut app).is_empty());
        let stored = directory.path().join("lines.names");
        if escape {
            assert!(!stored.exists());
        } else {
            assert_eq!(std::fs::read(&stored).unwrap(), STORED_ALPHA_MIX);
        }
        assert_eq!(std::fs::read(&path).unwrap(), original);
    }
}

/// A file-backed document with HIEW's `lines.names` beside it and a store
/// for the remembered answers.
fn sibling_app(
    directory: &tempfile::TempDir,
    mode: crate::settings::AutoloadNames,
) -> Ui<FileSource> {
    let path = directory.path().join("lines.txt");
    let document = Document::new(FileSource::open(&path).unwrap());
    let mut app = Ui::new(Editor::new(document, false), path.into_os_string());
    app.autoload_names = mode;
    app.names_answers = Some(directory.path().join("state").join("names-import.json"));
    app
}

/// H22-17, an approved addition: without a sidecar, hiewbie offers to import
/// HIEW's `<file>.names` once and remembers the answer when asked to.
#[test]
fn names_beside_a_document_are_offered_once_and_kept_in_the_sidecar_store() {
    use crate::settings::AutoloadNames;
    let (directory, path, original, _app) = file_app();
    let names = directory.path().join("lines.names");
    std::fs::write(&names, ALPHA_MIX).unwrap();
    let mut app = sibling_app(&directory, AutoloadNames::Ask);
    assert_eq!(app.offer_sibling_names(), None);
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        let frame = screen_cells(&mut app, width, height);
        let lines: Vec<String> = (0..height)
            .map(|y| text(&frame, y, 0, width).trim().to_owned())
            .collect();
        let title = lines
            .iter()
            .position(|line| line.contains("Names file"))
            .unwrap();
        assert!(
            lines[title + 1].contains("lines.names holds HIEW names for this file."),
            "{lines:?}"
        );
        assert!(
            lines[title + 2].contains("Y Import   N Skip   A Always import   X Never import"),
            "{lines:?}"
        );
        assert!(
            footer(&frame, width, height)
                .trim()
                .chars()
                .all(|c| c.is_ascii_digit() || c == ' ')
        );
    }
    // Other keys keep the question; A imports and remembers.
    assert_eq!(key(&mut app, KeyCode::Char('q')), UiAction::Continue);
    assert!(window(&mut app).is_some());
    let action = key(&mut app, KeyCode::Char('a'));
    assert_eq!(
        action,
        UiAction::SiblingNames {
            path: names.clone(),
            import: true,
            remember: true,
        }
    );
    assert!(app.dialog.is_none());
    app.remember_sibling_names(&names, true);
    let read = hiewbie::file::name_transfer::read_names_file(&names);
    assert_eq!(app.load_sibling_names(read), Ok(1));
    key(&mut app, KeyCode::F(12));
    assert_eq!(rows(&mut app), [" 00000004  AlphaMix"]);
    assert!(!app.names_changed());
    assert!(app.annotation_visit.dirty);
    // The next visit imports at once.
    let mut again = sibling_app(&directory, AutoloadNames::Ask);
    assert_eq!(again.offer_sibling_names(), Some(names.clone()));
    assert!(again.dialog.is_none());
    // A remembered skip leaves the names without a question.
    again.remember_sibling_names(&names, false);
    let mut skipped = sibling_app(&directory, AutoloadNames::Ask);
    assert_eq!(skipped.offer_sibling_names(), None);
    assert!(skipped.dialog.is_none());
    // N and Escape skip this time only.
    std::fs::remove_file(directory.path().join("state").join("names-import.json")).unwrap();
    for answer in [KeyCode::Char('n'), KeyCode::Esc] {
        let mut app = sibling_app(&directory, AutoloadNames::Ask);
        assert_eq!(app.offer_sibling_names(), None);
        assert!(window(&mut app).is_some());
        assert_eq!(key(&mut app, answer), UiAction::Continue);
        assert!(app.dialog.is_none());
        assert!(app.editor.annotations().entries().is_empty());
    }
    let mut app = sibling_app(&directory, AutoloadNames::Ask);
    assert_eq!(app.offer_sibling_names(), None);
    assert_eq!(
        key(&mut app, KeyCode::Char('x')),
        UiAction::SiblingNames {
            path: names.clone(),
            import: false,
            remember: true,
        }
    );
    // The profile can import at once, as HIEW 8.63 does, or never.
    let mut always = sibling_app(&directory, AutoloadNames::Always);
    assert_eq!(always.offer_sibling_names(), Some(names.clone()));
    let mut never = sibling_app(&directory, AutoloadNames::Never);
    assert_eq!(never.offer_sibling_names(), None);
    assert!(never.dialog.is_none());
    // An open-time window keeps the screen.
    let mut busy = sibling_app(&directory, AutoloadNames::Ask);
    busy.dialog = Some(Dialog::Annotations(annotations::Panel::list(0)));
    assert_eq!(busy.offer_sibling_names(), None);
    assert!(matches!(
        window(&mut busy),
        Some(annotations::Panel::List { .. })
    ));
    // A broken file is reported, and the names stay as they were.
    std::fs::write(&names, b"HiewNames").unwrap();
    let mut broken = sibling_app(&directory, AutoloadNames::Always);
    let read = hiewbie::file::name_transfer::read_names_file(&names);
    assert_eq!(
        broken.load_sibling_names(read),
        Err("Invalid data".to_owned())
    );
    assert!(broken.editor.annotations().entries().is_empty());
    assert_eq!(std::fs::read(&path).unwrap(), original);
    no_sidecar(&directory);
}

/// The remembered answers are untrusted: a damaged or oversized file is
/// reported, kept, and the question still comes.
#[test]
fn damaged_names_answers_are_reported_and_the_question_still_comes() {
    use crate::settings::AutoloadNames;
    let (directory, _path, _original, _app) = file_app();
    let names = directory.path().join("lines.names");
    std::fs::write(&names, ALPHA_MIX).unwrap();
    let store = directory.path().join("state").join("names-import.json");
    std::fs::create_dir_all(store.parent().unwrap()).unwrap();
    for (damaged, reason) in [
        (b"{not json".to_vec(), "Invalid Names answers"),
        (vec![b' '; 64 * 1024 + 1], "exceeds the 65536-byte limit"),
    ] {
        std::fs::write(&store, &damaged).unwrap();
        let mut app = sibling_app(&directory, AutoloadNames::Ask);
        assert_eq!(app.offer_sibling_names(), None);
        assert!(
            matches!(window(&mut app), Some(annotations::Panel::Sibling { .. })),
            "{reason}"
        );
        assert!(app.message.contains(reason), "{}", app.message);
        // Remembering an answer keeps the damaged file for recovery.
        app.message.clear();
        app.remember_sibling_names(&names, true);
        assert!(app.message.contains(reason), "{}", app.message);
        assert_eq!(std::fs::read(&store).unwrap(), damaged);
    }
}

/// A device never gets the offer, even with a `.names` file beside its node.
#[test]
fn a_device_has_no_sibling_names() {
    let directory = tempfile::tempdir().unwrap();
    let node = directory.path().join("disk3");
    std::fs::write(directory.path().join("disk3.names"), ALPHA_MIX).unwrap();
    assert_eq!(
        annotations::sibling_file(&node, "names", false),
        Some(directory.path().join("disk3.names"))
    );
    assert_eq!(annotations::sibling_file(&node, "names", true), None);
}

#[test]
fn a_names_document_is_not_its_own_sibling() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("table.names");
    std::fs::write(&path, ALPHA_MIX).unwrap();
    let document = Document::new(FileSource::open(&path).unwrap());
    let mut app = Ui::new(Editor::new(document, false), path.into_os_string());
    app.autoload_names = crate::settings::AutoloadNames::Always;
    assert_eq!(app.offer_sibling_names(), None);
}

/// #193: the sidecar keeps the Names file that F10 or F11 used last, and the
/// next visit proposes it. HIEW 8.68 keeps the path in its state file.
#[test]
fn the_names_file_of_load_and_store_is_proposed_on_the_next_visit() {
    use hiewbie::file::annotations::NamesFile;
    let (directory, _path, original, mut app) = file_app();
    let folder = directory.path().join("имена");
    std::fs::create_dir(&folder).unwrap();
    let shared = folder.join("общие.names");
    put(&mut app, 4, TextAnnotation::Name, "AlphaMix");
    app.annotation_visit.dirty = false;
    assert!(!app.annotation_visit.needs_save());
    let store = |app: &mut Ui<FileSource>, transfer: u8, path: &Path| {
        key(app, KeyCode::F(12));
        key(app, KeyCode::F(transfer));
        type_text(app, path.to_str().unwrap());
        let action = key(app, KeyCode::Enter);
        settle(app, action);
        key(app, KeyCode::Esc);
    };
    store(&mut app, 11, &shared);
    // Ctrl+F10 writes the path, but leaving does not ask about it.
    assert!(app.annotation_visit.needs_save());
    assert!(!app.annotation_visit.dirty);
    let stored = Some(NamesFile::Relative("имена/общие.names".into()));
    assert_eq!(app.annotation_visit.names_file(), stored.as_ref());

    let reopen = |stored: &Option<NamesFile>| {
        let path = directory.path().join("lines.txt");
        let document = Document::new(FileSource::open(&path).unwrap());
        let mut app = Ui::new(Editor::new(document, false), path.into_os_string());
        app.restore_names_file(stored.clone());
        app
    };
    let proposed = |app: &mut Ui<FileSource>, transfer: u8| {
        key(app, KeyCode::F(12));
        key(app, KeyCode::F(transfer));
        let path = window(app).unwrap().file_prompt().unwrap().draft();
        key(app, KeyCode::Esc);
        key(app, KeyCode::Esc);
        path
    };
    let mut again = reopen(&stored);
    assert!(!again.annotation_visit.needs_save());
    assert_eq!(proposed(&mut again, 10), shared);
    // Opening the file read nothing from the Names file.
    assert!(again.editor.annotations().entries().is_empty());
    store(&mut again, 10, &shared);
    assert_eq!(again.editor.annotations().entries().len(), 1);
    // F11 needs a name to store.
    let mut again = reopen(&stored);
    put(&mut again, 4, TextAnnotation::Name, "AlphaMix");
    assert_eq!(proposed(&mut again, 11), shared);

    // A missing file is reported by F10, and the path stays.
    std::fs::rename(&shared, folder.join("renamed.names")).unwrap();
    let mut missing = reopen(&stored);
    key(&mut missing, KeyCode::F(12));
    key(&mut missing, KeyCode::F(10));
    let action = key(&mut missing, KeyCode::Enter);
    settle(&mut missing, action);
    let frame = screen_cells(&mut missing, 80, 25);
    assert!((0..25).any(|y| text(&frame, y, 0, 80).contains("Couldn't open file")));
    assert_eq!(missing.annotation_visit.names_file(), stored.as_ref());

    // The file named after the document needs no path in the sidecar.
    let mut default = reopen(&stored);
    put(&mut default, 4, TextAnnotation::Name, "AlphaMix");
    store(&mut default, 11, &directory.path().join("lines.names"));
    assert_eq!(default.annotation_visit.names_file(), None);
    assert!(default.annotation_visit.needs_save());

    // A path that this system cannot read is kept but not proposed.
    let foreign = Some(NamesFile::Absolute(if cfg!(windows) {
        "/srv/x.names".into()
    } else {
        r"C:\work\x.names".into()
    }));
    let mut other = reopen(&foreign);
    assert_eq!(
        proposed(&mut other, 10),
        std::path::absolute(directory.path().join("lines.names")).unwrap()
    );
    assert_eq!(other.annotation_visit.names_file(), foreign.as_ref());
    assert!(!other.annotation_visit.needs_save());
    assert_eq!(
        std::fs::read(directory.path().join("lines.txt")).unwrap(),
        original
    );
}

/// A PE file with a COFF map of the same build beside it.
fn mapped_app(
    directory: &tempfile::TempDir,
    mode: crate::settings::AutoloadNames,
) -> Ui<FileSource> {
    let path = directory.path().join("app.exe");
    let document = Document::new(FileSource::open(&path).unwrap());
    let mut app = Ui::new(Editor::new(document, false), path.into_os_string());
    app.autoload_map = mode;
    app.names_answers = Some(directory.path().join("state").join("names-import.json"));
    app
}

const APP_MAP: &str = " app\n\n Timestamp is 00000000 (Thu Jan  1 00:00:00 1970)\n\n Preferred load address is 0000000140000000\n\n Address Publics by Value Rva+Base Lib:Object\n\n 0001:00000000 entry 0000000140001000 f app.obj\n 0001:00000004 first 0000000140001004 f app.obj\n 0001:00000004 second 0000000140001004 f app.obj\n";

/// #193: a profile can import `<file>.map` beside a PE file. By default the
/// map stays alone, as in HIEW 8.63.
#[test]
fn a_linker_map_beside_a_pe_file_is_imported_only_on_request() {
    use crate::settings::AutoloadNames;
    let directory = tempfile::tempdir().unwrap();
    let original = super::symbols::fixtures::pe64();
    std::fs::write(directory.path().join("app.exe"), &original).unwrap();
    let map = directory.path().join("app.map");
    std::fs::write(&map, APP_MAP).unwrap();
    let mut never = mapped_app(&directory, AutoloadNames::Never);
    assert_eq!(never.offer_sibling_names(), None);
    assert!(never.dialog.is_none());

    let mut app = mapped_app(&directory, AutoloadNames::Ask);
    assert_eq!(app.offer_sibling_names(), None);
    for (width, height) in [(80u16, 25u16), (100, 35)] {
        let frame = screen_cells(&mut app, width, height);
        let screen: String = (0..height).map(|y| text(&frame, y, 0, width)).collect();
        for part in [
            "Linker map",
            "app.map is a linker map for this file.",
            "Y Import   N Skip   A Always import   X Never import",
        ] {
            assert!(screen.contains(part), "{part}");
        }
    }
    let action = key(&mut app, KeyCode::Char('a'));
    assert_eq!(
        action,
        UiAction::SiblingNames {
            path: map.clone(),
            import: true,
            remember: true,
        }
    );
    app.remember_sibling_names(&map, true);
    let read = || hiewbie::file::name_transfer::read_names_file(&map);
    // Two of three rows: a shared address takes its first name.
    assert_eq!(app.load_sibling_map(read()), Ok((2, 1)));
    let names: Vec<_> = app
        .editor
        .annotations()
        .entries()
        .iter()
        .map(|entry| (entry.anchor.address, entry.value.text().unwrap().to_owned()))
        .collect();
    assert_eq!(
        names,
        [
            (0x1_4000_1000, "entry".to_owned()),
            (0x1_4000_1004, "first".to_owned())
        ]
    );
    assert!(app.annotation_visit.dirty);
    assert!(!app.editor.document().is_dirty());
    // The answer is kept apart from the one about a .names file.
    let state = directory.path().join("state");
    assert!(state.join("map-import.json").is_file());
    assert!(!state.join("names-import.json").exists());
    let mut again = mapped_app(&directory, AutoloadNames::Ask);
    assert_eq!(again.offer_sibling_names(), Some(map.clone()));

    // HIEW's own file comes first. The map follows when that one is refused.
    let names = directory.path().join("app.names");
    std::fs::write(&names, ALPHA_MIX).unwrap();
    let mut both = mapped_app(&directory, AutoloadNames::Always);
    both.autoload_names = AutoloadNames::Always;
    assert_eq!(both.offer_sibling_names(), Some(names.clone()));
    both.autoload_names = AutoloadNames::Never;
    assert_eq!(both.offer_sibling_names(), Some(map.clone()));
    both.autoload_names = AutoloadNames::Ask;
    both.remember_sibling_names(&names, false);
    assert_eq!(both.offer_sibling_names(), Some(map.clone()));
    std::fs::remove_file(&names).unwrap();

    // A map of another build or a damaged map changes nothing.
    for (text, reason) in [
        (
            APP_MAP.replace("is 00000000", "is 5f000000"),
            "The map is from another build of this file",
        ),
        (
            APP_MAP.replace("0001:00000000 entry", "0001:00000002 entry"),
            "COFF symbol section and offset disagree",
        ),
        (
            APP_MAP.replace("address is 0000000140000000", "address is 0000000180000000"),
            "preferred base does not match",
        ),
        ("not a map".to_owned(), "Expected a PE COFF /MAP"),
        (" ".repeat(8 * 1024 * 1024 + 1), "exceeds 8 MiB"),
    ] {
        std::fs::write(&map, text).unwrap();
        let mut app = mapped_app(&directory, AutoloadNames::Always);
        assert_eq!(app.offer_sibling_names(), Some(map.clone()));
        let error = app.load_sibling_map(read()).unwrap_err();
        assert!(error.contains(reason), "{error}");
        assert!(app.editor.annotations().entries().is_empty());
        assert!(!app.annotation_visit.dirty);
    }

    // Only a PE file has a linker map.
    for bytes in [b"plain text".to_vec(), original[..0x82].to_vec()] {
        std::fs::write(directory.path().join("app.exe"), bytes).unwrap();
        let mut other = mapped_app(&directory, AutoloadNames::Always);
        assert_eq!(other.offer_sibling_names(), None);
    }
}
