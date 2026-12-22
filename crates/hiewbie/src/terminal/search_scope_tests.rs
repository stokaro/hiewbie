//! SEARCH-002, #50 and #213. Generated inputs from the registered Windows
//! boundary, masked-span and active-cancellation observations.

use super::*;
use hiewbie_core::SearchSeed;

fn repeat<S: ByteSource>(app: &mut Ui<S>) {
    app.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
    for _ in 0..4 {
        if app.editor.is_searching() {
            app.advance_search();
        }
    }
    assert!(!app.editor.is_searching());
}

fn mark(app: &mut Ui<MemorySource>, start: u64, end: u64) {
    for offset in [start, end] {
        app.dispatch(Command::Goto(FileOffset::new(offset)));
        key(app, KeyCode::Char('*'));
    }
    key(app, KeyCode::Char('['));
    assert_eq!(app.editor.cursor().get(), start);
}

fn check_hit<S: ByteSource>(app: &mut Ui<S>, offset: u64) {
    assert!(app.dialog.is_none());
    assert_eq!(app.editor.last_search_hit(), Some(FileOffset::new(offset)));
    assert_eq!(
        app.editor.highlighted_search_match(),
        app.editor.last_search_match()
    );
    assert_eq!(app.editor.cursor().get(), offset);
    assert!(
        screen(app, 80, 25)
            .lines()
            .next()
            .unwrap()
            .contains(&format!("{offset:08X}│"))
    );
    assert_eq!(app.editor.document().generation(), 0);
}

#[test]
fn forward_repeat_after_either_file_edge_keeps_the_block() {
    let source = b"A--A--A--A---ABABA";
    for (edge, position) in [(KeyCode::Home, 0), (KeyCode::End, 0x11)] {
        let mut app = ui(source);
        mark(&mut app, 3, 6);
        key(&mut app, KeyCode::F(7));
        key(&mut app, KeyCode::F(4));
        type_text(&mut app, "41");
        key(&mut app, KeyCode::Enter);
        app.advance_search();
        check_hit(&mut app, 3);
        repeat(&mut app);
        check_hit(&mut app, 6);
        control(&mut app, edge);
        assert_eq!(app.editor.cursor().get(), position);
        repeat(&mut app);
        check_hit(&mut app, 3);
        assert!(app.editor.search_uses_block());
        assert_eq!(bytes(&mut app), source);
    }
}

#[test]
fn replacing_the_mark_restarts_the_masked_search_inside_the_new_block() {
    let mut source = vec![b'x'; 0x3_0000];
    for (offset, hit) in [(0xfffe, b"AQA"), (0x1_0020, b"A!A"), (0x1_ffff, b"AZA")] {
        source[offset..offset + 3].copy_from_slice(hit);
    }
    let mut app = ui(&source);
    mark(&mut app, 0xfffe, 0x1_0022);
    key(&mut app, KeyCode::F(7));
    key(&mut app, KeyCode::F(4));
    type_text(&mut app, "41 ?? 41");
    key(&mut app, KeyCode::Enter);
    app.advance_search();
    check_hit(&mut app, 0xfffe);
    key(&mut app, KeyCode::Char('*'));
    mark(&mut app, 0x1_ffff, 0x2_0002);
    let mark = app.editor.block_selection();
    repeat(&mut app);
    check_hit(&mut app, 0x1_ffff);
    repeat(&mut app);
    assert!(matches!(app.dialog, Some(Dialog::SearchMiss(_))));
    assert_eq!(
        app.editor.search_miss_boundary(),
        Some(FileOffset::new(0x2_0002))
    );
    key(&mut app, KeyCode::Esc);
    check_hit(&mut app, 0x1_ffff);
    assert_eq!(app.editor.block_selection(), mark);
    assert_eq!(bytes(&mut app), source);
}

/// Model the full 256 MiB cancellation input with just its nine-byte prefix.
struct SparseSearch;

impl ByteSource for SparseSearch {
    fn len(&self) -> u64 {
        256 << 20
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        let available = self
            .len()
            .saturating_sub(offset.get())
            .min(out.len() as u64) as usize;
        out[..available].fill(0);
        let prefix = b"A--A--A--";
        if offset.get() < prefix.len() as u64 {
            let from = &prefix[offset.get() as usize..];
            let copied = from.len().min(available);
            out[..copied].copy_from_slice(&from[..copied]);
        }
        Ok(available)
    }
}

#[test]
fn cancel_during_backward_scan_repeats_the_interrupted_mask_from_its_origin() {
    let mut app = Ui::new(
        Editor::new(Document::new(SparseSearch), false),
        "cancel.bin".into(),
    );
    key(&mut app, KeyCode::F(7));
    type_text(&mut app, "41");
    key(&mut app, KeyCode::Enter);
    app.advance_search();
    check_hit(&mut app, 0);
    let end = FileOffset::new(SparseSearch.len() - 1);
    app.dispatch(Command::Goto(end));
    key(&mut app, KeyCode::F(7));
    key(&mut app, KeyCode::F(2));
    type_text(&mut app, "5A ?? 5A");
    key(&mut app, KeyCode::Enter);
    app.advance_search();
    assert!(app.editor.is_searching());
    key(&mut app, KeyCode::Esc);
    assert!(screen(&mut app, 80, 25).contains("Aborted by hacker"));
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.editor.cursor(), end);
    assert_eq!(app.editor.search_direction(), SearchDirection::Backward);
    assert_eq!(app.editor.last_search_hit(), Some(FileOffset::new(0)));
    app.key(KeyEvent::new(KeyCode::F(7), KeyModifiers::SHIFT));
    // The full-size fixture starts at its last byte again. The smaller
    // chunked regression checks exhaustion without a 256 MiB debug scan.
    assert_eq!(
        app.editor.step_search(1024).unwrap(),
        Some(hiewbie_core::SearchProgress::Pending {
            next: FileOffset::new(SparseSearch.len() - 1024),
        })
    );
    assert_eq!(app.editor.cursor(), end);
    assert_eq!(app.editor.document().generation(), 0);
    assert!(!app.editor.document().is_dirty());
}

fn alt(app: &mut Ui<impl ByteSource>, letter: char, modifiers: KeyModifiers) {
    app.key(KeyEvent::new(
        KeyCode::Char(letter),
        modifiers | KeyModifiers::ALT,
    ));
}

fn search_input(app: &Ui<impl ByteSource>) -> String {
    let Some(Dialog::Search(dialog)) = &app.dialog else {
        panic!("Search is closed");
    };
    assert_eq!(dialog.field, super::search::SearchField::Hex);
    dialog.input().trim_end().into()
}

fn hex(bytes: &[u8]) -> String {
    let bytes: Vec<_> = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    bytes.join(" ")
}

#[test]
fn search_keeps_the_hit_the_stopped_position_and_file_sets_apart() {
    for mode in [ViewMode::Hex, ViewMode::Text, ViewMode::Code] {
        let mut app = Ui::new(
            Editor::new(Document::new(SparseSearch), false),
            "stopped.bin".into(),
        );
        app.dispatch(Command::SetMode(ViewMode::Hex));
        screen(&mut app, 80, 25);
        key(&mut app, KeyCode::F(7));
        let prompt = screen(&mut app, 80, 25);
        assert!(prompt.contains(" 8GoStop 9Bytes 10Files"));
        // Like GoLast before a hit, the inactive key does nothing.
        key(&mut app, KeyCode::F(8));
        assert_eq!(screen(&mut app, 80, 25), prompt);
        type_text(&mut app, "41");
        key(&mut app, KeyCode::Enter);
        app.advance_search();
        check_hit(&mut app, 0);

        app.dispatch(Command::SetMode(mode));
        screen(&mut app, 80, 25);
        app.dispatch(Command::Goto(FileOffset::new(9)));
        app.dispatch(Command::SetMode(ViewMode::Hex));
        key(&mut app, KeyCode::F(7));
        type_text(&mut app, "5A 5A");
        key(&mut app, KeyCode::Enter);
        app.advance_search();
        key(&mut app, KeyCode::Esc);
        key(&mut app, KeyCode::Esc);
        assert_eq!(app.editor.cursor(), FileOffset::new(9));
        let stopped = app.editor.interrupted_search_position().unwrap();
        assert_eq!(stopped, FileOffset::new(9 + (64 << 10)));

        app.dispatch(Command::SetMode(mode));
        screen(&mut app, 80, 25);
        for (slot, at) in [(8, stopped), (5, FileOffset::new(0)), (8, stopped)] {
            key(&mut app, KeyCode::F(7));
            key(&mut app, KeyCode::F(slot));
            assert!(app.dialog.is_none(), "{mode:?} F{slot}");
            assert_eq!(app.editor.cursor(), at, "{mode:?} F{slot}");
            assert_eq!(app.editor.last_search_hit(), Some(FileOffset::new(0)));
            assert_eq!(app.editor.interrupted_search_position(), Some(stopped));
            screen(&mut app, 80, 25);
            let visible = match mode {
                ViewMode::Text => app.text.rendered.contains(&at.get()),
                _ => app.top <= at.get(),
            };
            assert!(visible, "{mode:?} F{slot}");
        }
        key(&mut app, KeyCode::F(7));
        key(&mut app, KeyCode::F(10));
        assert!(matches!(app.dialog, Some(Dialog::MultiSearch(_))));
        assert_eq!(app.editor.document().generation(), 0);
        assert!(!app.editor.document().is_dirty());
    }
}

#[test]
fn search_takes_16_or_48_bytes_without_starting_a_scan_or_saving_a_copy() {
    let source: Vec<u8> = (0..=79).collect();
    let mut app = ui(&source);
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app.dispatch(Command::Goto(FileOffset::new(4)));

    // In the view the chord still saves a copy.
    alt(&mut app, 's', KeyModifiers::NONE);
    assert!(screen(&mut app, 80, 25).contains("Save"));
    assert!(!matches!(app.dialog, Some(Dialog::Search(_))));
    key(&mut app, KeyCode::Esc);

    key(&mut app, KeyCode::F(7));
    for (letter, modifiers, count) in [
        ('s', KeyModifiers::NONE, 16),
        ('S', KeyModifiers::NONE, 48),
        ('s', KeyModifiers::NONE, 16),
        ('s', KeyModifiers::SHIFT, 48),
        ('S', KeyModifiers::SHIFT, 48),
    ] {
        alt(&mut app, letter, modifiers);
        assert_eq!(search_input(&app), hex(&source[4..4 + count]));
        assert!(!app.editor.is_searching());
    }
    // F9 needs no Alt key. It alternates between both lengths.
    for count in [16, 48, 16] {
        key(&mut app, KeyCode::F(9));
        assert_eq!(search_input(&app), hex(&source[4..4 + count]));
    }
    // Typing continues the pattern and Backspace shortens it.
    key(&mut app, KeyCode::Backspace);
    key(&mut app, KeyCode::Backspace);
    assert_eq!(search_input(&app), hex(&source[4..19]));
    type_text(&mut app, "13");
    assert_eq!(search_input(&app), hex(&source[4..20]));
    key(&mut app, KeyCode::Enter);
    app.advance_search();
    check_hit(&mut app, 4);

    // Fewer bytes near the end, none at the end.
    app.dispatch(Command::Goto(FileOffset::new(70)));
    app.run_view_control(ViewControl::SearchBytes(SearchSeed::Long));
    assert_eq!(search_input(&app), hex(&source[70..]));
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.editor.cursor(), FileOffset::new(70));
    assert_eq!(bytes(&mut app), source);
    assert!(!app.editor.document().is_dirty());
}

#[test]
fn replace_keeps_the_hiew_footer_and_the_text_prompt_takes_exact_bytes() {
    let source = "Straße\r\nпривет".as_bytes();
    let mut app = ui(source);
    app.dispatch(Command::SetMode(ViewMode::Text));
    screen(&mut app, 80, 25);
    key(&mut app, KeyCode::F(7));
    type_text(&mut app, "draft");
    key(&mut app, KeyCode::F(9));
    assert_eq!(search_input(&app), hex(&source[..16]));
    key(&mut app, KeyCode::Esc);

    app.dispatch(Command::SetMode(ViewMode::Hex));
    app.run_view_control(ViewControl::ReplaceCurrent);
    let before = screen(&mut app, 80, 25);
    assert!(!before.contains("GoStop") && !before.contains("9Bytes"));
    alt(&mut app, 's', KeyModifiers::NONE);
    key(&mut app, KeyCode::F(8));
    key(&mut app, KeyCode::F(9));
    assert_eq!(screen(&mut app, 80, 25), before);
    assert_eq!(bytes(&mut app), source);
}
