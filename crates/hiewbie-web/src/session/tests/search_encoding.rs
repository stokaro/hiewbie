//! H06–H08 character fields use the active profile and absolute byte offsets.

use super::{FileOffset, MemorySource, Request, Session, file_set_hits, request};

fn session_with_profile(source: &[u8], encoding: &str) -> Session<MemorySource> {
    let mut session = Session::new(MemorySource::new(source.to_vec()));
    session.request(Request::Mode {
        mode: "text".into(),
    });
    request(
        &mut session,
        &format!(
            r#"{{"action":"text_options","encoding":"{encoding}","line_feed":"auto","wrap":true,"tabs":true}}"#
        ),
    );
    assert!(!session.request_failed, "{}", session.status);
    session
}

fn find(session: &mut Session<MemorySource>, text: &str, insensitive: bool, alignment: &str) {
    request(
        session,
        &serde_json::json!({
            "action": "search", "input": text, "hex": false, "backward": false,
            "insensitive": insensitive, "alignment": alignment
        })
        .to_string(),
    );
    assert!(!session.request_failed, "{}", session.status);
    session.request(Request::SearchStep);
}

#[test]
fn oem_character_search_folds_supported_pairs_without_changing_hex_or_file_sets() {
    for (encoding, text, upper, lower) in [
        ("cp437", "é", 0x90, 0x82),
        ("cp866", "ж", 0x86, 0xA6),
        ("cp866", "ё", 0xF0, 0xF1),
        ("cp866", "я", 0x9F, 0xEF),
    ] {
        let bytes = [upper, b'.', b'.', lower, b'.', upper];
        let mut session = session_with_profile(&bytes, encoding);
        assert_eq!(session.frame().text.search_case, "oem");
        find(&mut session, text, true, "even");
        assert_eq!(
            session.editor.last_search_hit(),
            Some(FileOffset::new(0)),
            "{encoding} {text}"
        );
        for offset in [3, 5] {
            session.request(Request::SearchRepeat);
            session.request(Request::SearchStep);
            assert_eq!(session.editor.cursor().get(), offset);
        }
        session.request(Request::Boundary { end: false });
        find(&mut session, text, false, "even");
        assert_eq!(session.editor.cursor().get(), 3);
        session.request(Request::Boundary { end: false });
        request(
            &mut session,
            &format!(
                r#"{{"action":"search","input":"{lower:02X}","hex":true,"backward":false,"insensitive":true}}"#
            ),
        );
        session.request(Request::SearchStep);
        assert_eq!(session.editor.cursor().get(), 3);
        session.request(Request::FileSetSearchStart {
            ticket: 1,
            input: text.into(),
            hex: false,
            backward: false,
            insensitive: true,
        });
        let hits = file_set_hits(&mut session, 1);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].offset, "3");
        assert_eq!(session.editor.document().source().as_slice(), bytes);
        assert!(!session.frame().dirty);
    }
}

#[test]
fn utf16_search_retains_absolute_alignment_case_and_direction() {
    let fixture: Vec<u8> = serde_json::from_str(include_str!(
        "../../../../../tests/fixtures/h19-search.json"
    ))
    .unwrap();
    for encoding in ["utf16-le", "utf16-be", "utf-16le", "utf-16be"] {
        let mut source = fixture.clone();
        if encoding.ends_with("be") {
            for at in [0x5A, 0x5F, 0x64, 0x69] {
                source.swap(at, at + 1);
            }
        }
        let mut session = session_with_profile(&source, encoding);
        let frame = session.frame();
        assert!(frame.text.search_alignment);
        assert_eq!(frame.text.search_case, "ascii");
        for (alignment, upper, lower) in [("odd", 0x5F, 0x69), ("even", 0x5A, 0x64)] {
            // The chosen parity stays absolute even when the start has the opposite parity.
            session.request(Request::Goto {
                input: if alignment == "odd" { "58" } else { "59" }.into(),
            });
            find(&mut session, "a", true, alignment);
            assert_eq!(
                session.editor.cursor().get(),
                upper,
                "{encoding} {alignment}"
            );
            assert_eq!(session.editor.last_search_match().unwrap().len, 2);
            session.request(Request::SearchRepeat);
            session.request(Request::SearchStep);
            assert_eq!(session.editor.cursor().get(), lower);
            session.request(Request::SearchReverse);
            session.request(Request::SearchRepeat);
            session.request(Request::SearchStep);
            assert_eq!(session.editor.cursor().get(), upper);
            session.request(Request::Boundary { end: false });
            find(&mut session, "a", false, alignment);
            assert_eq!(session.editor.cursor().get(), lower);
        }
        assert!(!session.frame().dirty);
        assert_eq!(session.editor.document().source().as_slice(), source);
    }
}

#[test]
fn a_new_character_query_in_hex_or_decode_uses_utf8_without_changing_text() {
    let bytes = [0x86, b'.', 0xD0, 0x96];
    for mode in ["hex", "decode"] {
        let mut session = session_with_profile(&bytes, "cp866");
        session.request(Request::Mode { mode: mode.into() });
        assert!(!session.request_failed, "{}", session.status);
        find(&mut session, "Ж", true, "even");
        assert_eq!(session.editor.last_search_hit(), Some(FileOffset::new(2)));
        assert_eq!(session.frame().text.search_case, "ascii");
        session.request(Request::Boundary { end: false });
        session.request(Request::Mode {
            mode: "text".into(),
        });
        assert_eq!(session.frame().text.search_case, "oem");
        find(&mut session, "Ж", true, "even");
        assert_eq!(session.editor.last_search_hit(), Some(FileOffset::new(0)));
        assert_eq!(session.editor.document().source().as_slice(), bytes);
        assert!(!session.frame().dirty);
    }
}

#[test]
fn utf16_search_at_both_alignments_visits_every_word_in_file_order() {
    let source: Vec<u8> = serde_json::from_str(include_str!(
        "../../../../../tests/fixtures/h19-search.json"
    ))
    .unwrap();
    let mut session = session_with_profile(&source, "utf16-le");
    session.request(Request::Goto { input: "58".into() });
    find(&mut session, "a", true, "both");
    for offset in [0x5A, 0x5F, 0x64, 0x69] {
        assert_eq!(session.editor.cursor().get(), offset);
        session.request(Request::SearchRepeat);
        session.request(Request::SearchStep);
    }
    assert!(!session.frame().dirty);
}

fn refused(session: &mut Session<MemorySource>, encoding: &str) {
    let search = format!(
        r#"{{"action":"search","input":"hello","hex":false,"backward":false,"encoding":"{encoding}"}}"#
    );
    request(session, &search);
    assert!(session.request_failed && !session.editor.is_searching());
}

#[test]
fn hex_and_decode_find_typed_text_in_the_chosen_encoding_at_any_offset() {
    // The word at 10h is even and the one at 41h is odd.
    for (encoding, little) in [("utf16-le", true), ("utf16-be", false)] {
        let word: Vec<u8> = "Hello🙂"
            .encode_utf16()
            .flat_map(|unit| {
                if little {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                }
            })
            .collect();
        let mut bytes = vec![0; 128];
        bytes[0x10..0x10 + word.len()].copy_from_slice(&word);
        bytes[0x41..0x41 + word.len()].copy_from_slice(&word);
        for mode in ["hex", "decode"] {
            let mut session = Session::new(MemorySource::new(bytes.clone()));
            session.request(Request::Mode { mode: mode.into() });
            let search = |session: &mut Session<MemorySource>, encoding: Option<&str>| {
                request(
                    session,
                    &serde_json::json!({
                        "action": "search", "input": "hello🙂", "hex": false,
                        "backward": false, "insensitive": true, "encoding": encoding
                    })
                    .to_string(),
                );
                session.request(Request::SearchStep);
            };
            search(&mut session, None);
            assert_eq!(session.editor.last_search_hit(), None);
            search(&mut session, Some(encoding));
            assert_eq!(
                session.editor.last_search_hit(),
                Some(FileOffset::new(0x10))
            );
            session.request(Request::SearchRepeat);
            session.request(Request::SearchStep);
            assert_eq!(
                session.editor.last_search_hit(),
                Some(FileOffset::new(0x41))
            );
            refused(&mut session, "cp866");
            assert_eq!(session.editor.document().source().as_slice(), bytes);
            session.request(Request::Mode {
                mode: "text".into(),
            });
            refused(&mut session, encoding);
        }
    }
}

#[test]
fn an_unavailable_text_option_cannot_change_a_completed_search() {
    let bytes = b"A--a";
    let mut session = session_with_profile(bytes, "utf8");
    let frame = session.frame();
    assert!(!frame.text.search_alignment);
    assert_eq!(frame.text.search_case, "ascii");
    find(&mut session, "a", true, "even");
    assert_eq!(session.editor.last_search_hit(), Some(FileOffset::new(0)));
    request(
        &mut session,
        r#"{"action":"search","input":"a","hex":false,"backward":true,"alignment":"odd"}"#,
    );
    let refused = session.frame();
    assert!(refused.request_failed && !refused.searching && !refused.search_backward);
    assert!(
        refused
            .status
            .contains("This alignment requires UTF-16 Text")
    );
    session.request(Request::SearchRepeat);
    session.request(Request::SearchStep);
    assert_eq!(session.editor.last_search_hit(), Some(FileOffset::new(3)));
    assert!(!session.frame().dirty);
    assert_eq!(session.editor.document().source().as_slice(), bytes);

    let mut sjis = session_with_profile(bytes, "whatwg-shift-jis");
    let frame = sjis.frame();
    assert_eq!(frame.text.search_case, "exact");
    assert!(!frame.text.search_alignment);
    find(&mut sjis, "a", false, "even");
    assert_eq!(sjis.editor.last_search_hit(), Some(FileOffset::new(3)));
}
