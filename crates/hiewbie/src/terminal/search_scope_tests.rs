//! SEARCH-002, #50 and #213. Generated inputs from the registered Windows
//! boundary, masked-span and active-cancellation observations.

use super::*;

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
