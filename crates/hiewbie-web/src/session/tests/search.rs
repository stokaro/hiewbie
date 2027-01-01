//! Browser H07, H08 and H19 replay through the same requests as the page.

use super::{Request, SearchAlignment, Session, request};
use hiewbie_core::{FileOffset, MemorySource, ViewMode};

#[test]
fn closing_search_updates_repeat_direction_and_scope_but_not_its_pattern() {
    let input = b"Line 00 abcdefgh\r\nLine 05 ijklmnop\r\n";
    for mode in ["hex", "text"] {
        for block in [false, true] {
            let mut session = Session::new(MemorySource::new(input.to_vec()));
            let generation = session.editor.document().generation();
            session.request(Request::Mode { mode: "hex".into() });
            for input in ["2", "5"] {
                session.request(Request::Goto {
                    input: input.into(),
                });
                session.request(Request::MarkBlock);
            }
            let marked = session.editor.block_selection();
            session.request(Request::Mode { mode: mode.into() });
            session.request(Request::Goto { input: "0".into() });
            let hex = mode == "hex";
            session.request(Request::Search {
                input: if hex { "6E 65 20 30" } else { "ne 0" }.into(),
                hex,
                backward: false,
                insensitive: false,
                alignment: SearchAlignment::Even,
                encoding: None,
                block,
                count: false,
            });
            session.request(Request::SearchStep);
            let first = session.editor.last_search_match().unwrap();
            assert_eq!((first.offset.get(), first.len), (2, 4));
            request(
                &mut session,
                &format!(
                    r#"{{"action":"search_dismiss","backward":false,"block":{}}}"#,
                    !block
                ),
            );
            assert_eq!(session.editor.search_uses_block(), !block);
            assert_eq!(session.editor.last_search_match(), Some(first));
            assert_eq!(session.editor.cursor(), first.offset);
            session.request(Request::SearchRepeat);
            session.request(Request::SearchStep);
            if !block {
                assert_eq!(session.frame().status, "Target not found");
                assert_eq!(session.editor.cursor(), first.offset);
                // Widening after a miss resumes from the last hit.
                request(
                    &mut session,
                    r#"{"action":"search_dismiss","backward":false,"block":false}"#,
                );
                session.request(Request::SearchRepeat);
                session.request(Request::SearchStep);
            }
            assert_eq!(session.editor.cursor(), FileOffset::new(20));
            request(
                &mut session,
                r#"{"action":"search_dismiss","backward":true,"block":false}"#,
            );
            session.request(Request::SearchRepeat);
            session.request(Request::SearchStep);
            assert_eq!(session.editor.cursor(), first.offset);
            assert_eq!(session.editor.last_search_match(), Some(first));
            assert_eq!(session.editor.block_selection(), marked);
            assert_eq!(session.editor.document().generation(), generation);
            assert_eq!(session.editor.document().source().as_slice(), input);
            let frame = session.frame();
            assert!(!frame.dirty && !frame.editing && !frame.searching);
        }
    }
}

#[test]
fn search_form_commits_only_a_completed_pattern_scan() {
    let bytes = b"aa-bb-aa";
    let mut session = Session::new(MemorySource::new(bytes.to_vec()));
    request(
        &mut session,
        r#"{"action":"search_dismiss","backward":true,"block":true}"#,
    );
    session.request(Request::SearchRepeat);
    let empty = session.frame();
    assert!(empty.search_prompt && empty.search_backward && empty.search_block);
    assert!(!empty.search_completed);
    request(
        &mut session,
        r#"{"action":"search","input":"61","hex":true,"backward":true,"block":true}"#,
    );
    let refused = session.frame();
    assert!(refused.request_failed && !refused.search_completed && refused.search_block);
    assert!(!session.editor.search_uses_block());

    for (pattern, result) in [
        ("ff", "Target not found"),
        ("61", "Match at 0000000000000000"),
    ] {
        session.request(Request::Search {
            input: pattern.into(),
            hex: true,
            backward: false,
            insensitive: false,
            alignment: SearchAlignment::Even,
            encoding: None,
            block: false,
            count: false,
        });
        assert!(!session.frame().search_completed);
        // The browser can batch eight steps before sending a frame.
        for _ in 0..8 {
            session.request(Request::SearchStep);
        }
        let done = session.frame();
        assert!(done.search_completed && !done.search_backward && !done.search_block);
        assert_eq!(done.status, result);
        assert!(!session.frame().search_completed);
    }
    let saved = session.editor.highlighted_search_match().unwrap();
    request(
        &mut session,
        r#"{"action":"search","input":"62","hex":true,"backward":true}"#,
    );
    assert!(session.frame().searching);
    request(
        &mut session,
        r#"{"action":"search_dismiss","backward":true,"block":true}"#,
    );
    assert!(session.frame().request_failed);
    session.request(Request::SearchCancel);
    let canceled = session.frame();
    assert!(!canceled.search_completed && canceled.search_backward && !canceled.search_block);
    assert_eq!(session.editor.highlighted_search_match(), Some(saved));
    session.request(Request::SearchRepeat);
    session.request(Request::SearchStep);
    assert_eq!(session.frame().status, "Target not found");
    assert_eq!(session.editor.cursor(), FileOffset::new(0));
    session.request(Request::SearchDifferentByte);
    session.request(Request::SearchStep);
    assert!(!session.frame().search_completed);
    session.request(Request::SearchReverse);
    let reversed = session.frame();
    assert!(!reversed.search_backward && !reversed.dirty && !reversed.editing);
    assert_eq!(session.editor.document().source().as_slice(), bytes);
}

#[test]
fn repeat_restarts_in_a_replacement_mark_but_file_search_stays_unrestricted() {
    for scoped in [false, true] {
        let data = b"AQA---A!A---AZA---A";
        let mut session = Session::new(MemorySource::new(data.to_vec()));
        session.request(Request::Mode { mode: "hex".into() });
        for offset in ["0", "8"] {
            session.request(Request::Goto {
                input: offset.into(),
            });
            session.request(Request::MarkBlock);
        }
        session.request(Request::Goto { input: "0".into() });
        session.request(Request::Search {
            input: "41 ?? 41".into(),
            hex: true,
            backward: false,
            insensitive: false,
            alignment: SearchAlignment::Even,
            encoding: None,
            block: scoped,
            count: false,
        });
        session.request(Request::SearchStep);
        assert_eq!(session.editor.last_search_hit(), Some(FileOffset::new(0)));
        session.request(Request::MarkBlock);
        for offset in ["C", "F"] {
            session.request(Request::Goto {
                input: offset.into(),
            });
            session.request(Request::MarkBlock);
        }
        let mark = session.editor.block_selection().unwrap();
        assert_eq!(mark.range.offset.get(), 12);
        session.request(Request::SearchRepeat);
        session.request(Request::SearchStep);
        assert_eq!(session.editor.cursor().get(), if scoped { 12 } else { 6 });
        assert_eq!(session.editor.block_selection(), Some(mark));
        assert_eq!(session.frame().search_block, scoped);
        assert_eq!(session.editor.document().source().as_slice(), data);
        assert!(!session.frame().dirty);
    }
}

#[test]
fn the_interrupted_position_is_a_named_command_apart_from_the_last_hit() {
    let source = vec![b'-'; 1 << 20];
    let stopped = r#"{"action":"named","id":"navigate.interrupted-search"}"#;
    for mode in ["hex", "text", "decode"] {
        let mut session = Session::new(MemorySource::new(source.clone()));
        session.request(Request::Mode { mode: mode.into() });
        request(&mut session, stopped);
        assert!(session.frame().request_failed);
        session.request(Request::Search {
            input: "41 42".into(),
            hex: true,
            backward: false,
            insensitive: false,
            alignment: SearchAlignment::Even,
            encoding: None,
            block: false,
            count: false,
        });
        session.request(Request::SearchStep);
        session.request(Request::SearchCancel);
        assert_eq!(session.editor.cursor().get(), 0);
        let position = session.editor.interrupted_search_position().unwrap();
        assert!(position.get() > 0);
        request(&mut session, stopped);
        let frame = session.frame();
        assert!(!frame.request_failed && !frame.can_go_last);
        assert_eq!(session.editor.cursor(), position);
        assert_eq!(
            frame.status,
            format!("The search stopped at {:016X}", position.get())
        );
        request(&mut session, r#"{"action":"named","id":"navigate.return"}"#);
        assert_eq!(session.editor.cursor().get(), 0);
        assert_eq!(session.editor.document().source().as_slice(), source);
        assert!(!session.frame().dirty);
    }
}

#[test]
fn go_last_restores_the_pattern_after_other_and_rejects_stale_bytes() {
    let source = b"AAAABAAACCCAAA";
    let last = r#"{"action":"named","id":"navigate.last-search-hit"}"#;
    for mode in ["hex", "text", "decode"] {
        let mut session = Session::new(MemorySource::new(source.to_vec()));
        session.request(Request::Mode { mode: mode.into() });
        let generation = session.editor.document().generation();
        assert!(!session.frame().can_go_last);
        request(&mut session, last);
        assert!(session.frame().request_failed);
        session.request(Request::Search {
            input: "41 41 41 42".into(),
            hex: true,
            backward: false,
            insensitive: false,
            alignment: SearchAlignment::Even,
            encoding: None,
            block: false,
            count: false,
        });
        session.request(Request::SearchStep);
        let hit = session.editor.last_search_match().unwrap();
        assert_eq!((hit.offset.get(), hit.len), (1, 4));
        session.request(Request::SearchDifferentByte);
        session.request(Request::SearchStep);
        assert_eq!(session.editor.cursor().get(), 4);
        assert!(session.editor.highlighted_search_match().is_none());
        assert!(session.frame().can_go_last);
        request(&mut session, last);
        let restored = session.frame();
        assert_eq!(restored.status, "Last match at 0000000000000001");
        assert_eq!(restored.cursor, "0000000000000001");
        assert!(!restored.request_failed && !restored.search_completed);
        assert_eq!(session.editor.highlighted_search_match(), Some(hit));
        request(&mut session, r#"{"action":"named","id":"navigate.return"}"#);
        assert_eq!(session.editor.cursor().get(), 4);
        assert_eq!(session.editor.document().generation(), generation);
        assert!(!session.frame().dirty);

        session.request(Request::Mode { mode: "hex".into() });
        session.request(Request::Begin);
        session.request(Request::Key { input: 'F' });
        session.request(Request::Key { input: 'F' });
        session.request(Request::Discard);
        let cursor = session.editor.cursor();
        assert!(!session.frame().can_go_last);
        request(&mut session, last);
        assert!(session.frame().request_failed);
        assert_eq!(session.editor.cursor(), cursor);
        assert!(session.editor.last_search_hit().is_none());
        assert_eq!(session.editor.document().source().as_slice(), source);
        assert!(!session.frame().dirty);
    }
}

fn browser_boundary(session: &mut Session<MemorySource>, end: bool) {
    request(session, &format!(r#"{{"action":"boundary","end":{end}}}"#));
    assert!(!session.frame().request_failed);
}

fn search_boundary_fixture(session: &mut Session<MemorySource>, backward: bool, block: bool) {
    let hex = session.editor.mode() == ViewMode::Hex;
    session.request(Request::Search {
        input: if hex { "41" } else { "A" }.into(),
        hex,
        backward,
        insensitive: false,
        alignment: SearchAlignment::Even,
        encoding: None,
        block,
        count: false,
    });
    session.request(Request::SearchStep);
}

#[test]
fn browser_boundaries_restart_repeat_in_the_saved_direction_and_area() {
    let source = b"A--A--A--A---ABABA";
    for mode in ["hex", "text", "decode"] {
        for block in [false, true] {
            for backward in [false, true] {
                let mut session = Session::new(MemorySource::new(source.to_vec()));
                session.request(Request::Mode { mode: "hex".into() });
                if block {
                    for input in ["3", "6"] {
                        session.request(Request::Goto {
                            input: input.into(),
                        });
                        session.request(Request::MarkBlock);
                    }
                }
                session.request(Request::Mode { mode: mode.into() });
                session.request(Request::Goto {
                    input: if backward { "3" } else { "6" }.into(),
                });
                search_boundary_fixture(&mut session, backward, block);
                let edge = match (block, backward) {
                    (false, false) => 0,
                    (false, true) => 17,
                    (true, false) => 3,
                    (true, true) => 6,
                };
                let selected = session.editor.block_selection();
                for end in [true, false] {
                    browser_boundary(&mut session, end);
                    assert_eq!(session.editor.cursor().get(), if end { 17 } else { 0 });
                    session.request(Request::SearchRepeat);
                    session.request(Request::SearchStep);
                    assert_eq!(
                        session.editor.cursor().get(),
                        edge,
                        "{mode} {end} {block} {backward}"
                    );
                    assert_eq!(
                        session.editor.last_search_hit(),
                        Some(FileOffset::new(edge))
                    );
                    assert_eq!(session.editor.block_selection(), selected);
                    // F5 preserves the previous hit even at a document boundary.
                    session.request(Request::Goto {
                        input: if end { "0" } else { "11" }.into(),
                    });
                    session.request(Request::SearchRepeat);
                    session.request(Request::SearchStep);
                    let next = if backward {
                        if block { 3 } else { 15 }
                    } else {
                        edge + 3
                    };
                    assert_eq!(session.editor.cursor().get(), next);
                }
                assert!(!session.frame().dirty);
                assert_eq!(session.editor.document().source().as_slice(), source);
            }
        }
    }
}

#[test]
fn text_search_scrolls_from_the_visible_page_without_moving_repeat() {
    // Same rows, CRLF and 23-row body as the registered H07 replay.
    let source: String = (0..70)
        .map(|line| {
            let body = if matches!(line, 6 | 35 | 65) {
                "xyzNEEDLEtail"
            } else {
                "plain text"
            };
            format!("line {line:02} {body}\r\n")
        })
        .collect();
    let mut session = Session::new(MemorySource::new(source.as_bytes().to_vec()));
    session.request(Request::Mode {
        mode: "text".into(),
    });
    session.request(Request::Resize {
        columns: 80,
        rows: 23,
    });
    session.frame();
    let search = |backward| Request::Search {
        input: "NEEDLE".into(),
        hex: false,
        backward,
        insensitive: false,
        alignment: SearchAlignment::Even,
        encoding: None,
        block: false,
        count: false,
    };
    let scroll = |direction, page: bool| Request::Move {
        direction,
        row: !page,
        page,
    };
    for (command, offset, first) in [
        (search(false), 0x83, 0),
        (scroll(1, false), 0x14, 1),
        (Request::SearchRepeat, 0x2CA, 24),
        (scroll(-1, false), 0x1CF, 23),
        (Request::SearchRepeat, 0x525, 54),
        (Request::Boundary { end: true }, source.len() as u64 - 1, 47),
        (search(true), 0x525, 54),
        (scroll(-1, true), 0x26F, 31),
        (Request::SearchRepeat, 0x2CA, 24),
    ] {
        session.request(command);
        if session.editor.is_searching() {
            session.request(Request::SearchStep);
        }
        let frame = session.frame();
        assert!(!frame.request_failed && !frame.editing && !frame.dirty);
        assert_eq!(session.editor.cursor().get(), offset, "first row {first}");
        let start = format!("line {first:02} ");
        assert_eq!(session.top, source.find(&start).unwrap() as u64);
        let line: String = frame.lines[0]
            .iter()
            .map(|cell| cell.text.as_str())
            .collect();
        assert!(line.starts_with(&format!("↑{start}")), "{line}");
    }
    assert_eq!(
        session.editor.document().source().as_slice(),
        source.as_bytes()
    );
}

#[test]
fn text_keeps_an_on_page_hit_and_retires_its_scroll_origin_on_goto() {
    let bytes = b"0\r\n1\r\n2\r\n3\r\nA\r\n5\r\n6\r\n";
    let mut session = Session::new(MemorySource::new(bytes.to_vec()));
    session.request(Request::Mode {
        mode: "text".into(),
    });
    session.request(Request::Resize {
        columns: 80,
        rows: 5,
    });
    session.frame();
    search_boundary_fixture(&mut session, false, false);
    assert_eq!(session.editor.cursor().get(), 12);
    assert_eq!(session.top, 0, "the hit is on the last visible row");
    let up = || Request::Move {
        direction: -1,
        row: true,
        page: false,
    };
    session.request(up());
    assert_eq!(session.editor.cursor().get(), 0);
    search_boundary_fixture(&mut session, false, false);
    session.request(Request::Goto { input: "C".into() });
    session.request(up());
    assert_eq!(session.editor.cursor().get(), 9);
    assert!(!session.frame().dirty);
    assert_eq!(session.editor.document().source().as_slice(), bytes);
}

#[test]
fn browser_text_end_distinguishes_a_new_query_from_repeat_and_goto() {
    for lines in [3, 40] {
        let bytes = b"A12\r\n".repeat(lines);
        let mut session = Session::new(MemorySource::new(bytes.clone()));
        session.request(Request::Mode {
            mode: "text".into(),
        });
        session.request(Request::Resize {
            columns: 80,
            rows: 5,
        });
        let expected_top = lines.saturating_sub(5) as u64 * 5;
        browser_boundary(&mut session, true);
        assert_eq!(session.top, expected_top);
        search_boundary_fixture(&mut session, false, false);
        assert_eq!(
            session.editor.last_search_hit(),
            Some(FileOffset::new(expected_top))
        );
        browser_boundary(&mut session, true);
        search_boundary_fixture(&mut session, true, false);
        assert_eq!(
            session.editor.last_search_hit(),
            Some(FileOffset::new(bytes.len() as u64 - 5))
        );
        browser_boundary(&mut session, true);
        session.request(Request::Goto {
            input: format!("{:X}", bytes.len() - 1),
        });
        search_boundary_fixture(&mut session, false, false);
        assert_eq!(session.frame().status, "Target not found");
        assert!(!session.frame().dirty);
        assert_eq!(session.editor.document().source().as_slice(), bytes);
    }
}

#[test]
fn browser_boundaries_preserve_the_insertion_position() {
    for mode in ["text", "hex"] {
        let mut session = Session::new(MemorySource::new(b"abc".to_vec()));
        session.request(Request::Mode { mode: mode.into() });
        session.request(Request::Begin);
        request(
            &mut session,
            r#"{"action":"named","id":"edit.toggle-insert"}"#,
        );
        browser_boundary(&mut session, true);
        assert_eq!(session.editor.cursor().get(), 3);
        browser_boundary(&mut session, false);
        assert_eq!(session.editor.cursor().get(), 0);
        let frame = session.frame();
        assert!(frame.editing && frame.insert_mode && !frame.dirty);
        assert_eq!(session.editor.document().source().as_slice(), b"abc");
    }
}

#[test]
fn a_count_reports_the_total_and_keeps_the_last_match() {
    let mut session = Session::new(MemorySource::new(b"ab ab ab ab".to_vec()));
    request(&mut session, r#"{"action":"search_count"}"#);
    assert!(session.frame().search_prompt);
    for (count, status) in [
        (false, "Match at 0000000000000000"),
        (true, "Total matches: 4"),
    ] {
        request(
            &mut session,
            &format!(
                r#"{{"action":"search","input":"61 62","hex":true,"backward":false,"count":{count}}}"#
            ),
        );
        session.request(Request::SearchStep);
        assert_eq!(session.status, status);
        assert_eq!(session.editor.cursor(), FileOffset::new(0));
    }
    session.request(Request::SearchRepeat);
    session.request(Request::SearchStep);
    assert_eq!(session.editor.cursor(), FileOffset::new(3));
    session.request(Request::SearchCount);
    session.request(Request::SearchCancel);
    assert!(
        session.status.contains("0 matches so far"),
        "{}",
        session.status
    );
    assert_eq!(session.editor.last_search_hit(), Some(FileOffset::new(3)));
}
