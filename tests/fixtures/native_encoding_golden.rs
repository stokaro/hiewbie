//! Hand-authored encoding answers shared by native and WebAssembly tests.

use hiewbie_core::encoding::{
    CodecBackend, DecodeStatus, Decoder, EncodingId, IsoPatchDraft, IsoPatchProgress,
    character_edit_span, encode, profiles,
};
use hiewbie_core::formats::FileRange;
use hiewbie_core::strings::{StringEncoding, StringProgress, StringRequest, TextUtf8Decoder};
use hiewbie_core::{
    Command, Document, Editor, EncodedCharacter, FileOffset, MemorySource, SearchCase,
    SearchProgress, SearchRequest, ViewMode,
};

struct Unit {
    text: &'static str,
    width: u64,
    status: DecodeStatus,
}

const fn valid(text: &'static str, width: u64) -> Unit {
    Unit {
        text,
        width,
        status: DecodeStatus::Valid,
    }
}

fn check_case(id: EncodingId, bytes: &[u8], expected: &[Unit]) {
    for split in 0..=bytes.len() {
        let mut decoder = Decoder::new(id, 0);
        let first = decoder.feed(&bytes[..split], false, bytes.len()).unwrap();
        assert_eq!(first.consumed, split, "{id} at split {split}");
        let last = decoder.feed(&bytes[split..], true, bytes.len()).unwrap();
        assert_eq!(last.consumed, bytes.len() - split, "{id} at split {split}");
        assert!(last.finished, "{id} at split {split}");
        let mut offset = 0;
        let mut units = first.units.into_iter().chain(last.units);
        for expected in expected {
            let actual = units
                .next()
                .unwrap_or_else(|| panic!("{id} missing unit at {offset}"));
            let end = offset + expected.width;
            assert_eq!(actual.source, offset..end, "{id} at split {split}");
            assert_eq!(actual.text.as_str(), expected.text, "{id} at split {split}");
            assert_eq!(actual.status, expected.status, "{id} at split {split}");
            offset = end;
        }
        assert_eq!(offset, bytes.len() as u64, "{id} at split {split}");
        assert!(units.next().is_none(), "{id} extra unit at split {split}");
    }
}

fn check_consumers(id: EncodingId, letters: &[u8]) {
    let capabilities = id.profile().capabilities;
    let width = letters.len() / 2;
    let bytes = letters.repeat(3);
    let whole = FileRange {
        offset: FileOffset::new(0),
        len: bytes.len() as u64,
    };
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
    editor.dispatch(Command::SetMode(ViewMode::Text)).unwrap();
    editor
        .start_strings(&StringRequest {
            encoding: StringEncoding::Native(id),
            ..StringRequest::default()
        })
        .unwrap();
    let complete =
        (0..=bytes.len()).any(|_| editor.step_strings(1).unwrap() == StringProgress::Complete);
    assert!(complete, "{id} Strings did not finish");
    let hits = editor.strings().unwrap().hits();
    assert_eq!(hits.len(), 1, "{id} Strings hit count");
    assert_eq!(hits[0].range, whole, "{id} Strings range");
    assert_eq!(hits[0].preview, "ABABAB", "{id} Strings preview");

    if capabilities.search {
        editor.start_search(SearchRequest::encoded("BA".into(), id, SearchCase::Exact).unwrap());
        for _ in 0..=bytes.len() {
            if !matches!(
                editor.step_search(1).unwrap(),
                Some(SearchProgress::Pending { .. })
            ) {
                break;
            }
        }
        let expected = FileRange {
            offset: FileOffset::new(width as u64),
            len: letters.len() as u64,
        };
        assert_eq!(
            editor.last_search_match(),
            Some(expected),
            "{id} Search range"
        );
    }

    if capabilities.export {
        let range = FileRange {
            offset: FileOffset::new(width as u64),
            len: (width * 4) as u64,
        };
        let mut export = TextUtf8Decoder::from_document(
            StringEncoding::Native(id),
            range,
            editor.document_mut(),
        )
        .unwrap();
        let mut output = Vec::new();
        for byte in &bytes[width..width * 5] {
            export
                .append(std::slice::from_ref(byte), &mut output)
                .unwrap();
        }
        export.finish().unwrap();
        assert_eq!(output, b"BABA", "{id} Text export");
    }

    assert_eq!(
        editor.document().generation(),
        0,
        "{id} inspection changed the generation"
    );
    assert!(
        !editor.document().is_dirty(),
        "{id} inspection staged an edit"
    );

    if capabilities.edit {
        let range = FileRange {
            offset: FileOffset::new(width as u64),
            len: width as u64,
        };
        stage_replacement(&mut editor, id, range, &letters[..width]);
        let mut expected = bytes.clone();
        expected[width..width * 2].copy_from_slice(&letters[..width]);
        assert!(
            editor.is_editing() && editor.document().is_dirty(),
            "{id} edit state"
        );
        let mut actual = vec![0; expected.len()];
        assert_eq!(
            editor
                .document_mut()
                .read_at(whole.offset, &mut actual)
                .unwrap(),
            actual.len()
        );
        assert_eq!(actual, expected, "{id} edited bytes");
        editor.dispatch(Command::Undo).unwrap();
        assert!(
            !editor.document().is_dirty(),
            "{id} one Undo should restore the document"
        );
        assert_eq!(
            editor
                .document_mut()
                .read_at(whole.offset, &mut actual)
                .unwrap(),
            actual.len()
        );
        assert_eq!(actual, bytes, "{id} restored bytes");
    }
}

fn stage_replacement(
    editor: &mut Editor<MemorySource>,
    id: EncodingId,
    range: FileRange,
    expected: &[u8],
) {
    if id.supports_character_edit() {
        editor.dispatch(Command::Goto(range.offset)).unwrap();
        editor.dispatch(Command::BeginEdit).unwrap();
        let replaced = character_edit_span(editor.document_mut(), id, range.offset, false).unwrap();
        assert_eq!(u64::from(replaced), range.len, "{id} character boundary");
        let encoded = encode(id, "A").unwrap();
        assert_eq!(encoded, expected, "{id} encoded replacement");
        editor
            .dispatch(Command::WriteCharacter {
                encoded: EncodedCharacter::new(&encoded).unwrap(),
                replaced,
            })
            .unwrap();
    } else {
        let mut draft = IsoPatchDraft::begin(editor.document(), id, range, "A".into()).unwrap();
        for _ in 0..=editor.document().len() + 2 {
            if let IsoPatchProgress::Ready(preview) = draft.step(editor.document_mut(), 1).unwrap()
            {
                assert_eq!(preview.range(), range, "{id} reviewed range");
                assert_eq!(preview.bytes(), expected, "{id} reviewed replacement");
                assert!(
                    editor.stage_iso_text_patch(&preview).unwrap(),
                    "{id} staged patch"
                );
                return;
            }
        }
        panic!("{id} Text patch did not finish");
    }
}

/// Verify byte-exact answers at every possible chunk split. The baseline uses
/// two invariant Latin letters per catalog entry and independently specified
/// bytes for ASCII-compatible, Unicode, and EBCDIC profiles.
pub fn check() -> usize {
    for profile in profiles() {
        let bytes: &[u8] = match profile.backend {
            CodecBackend::Utf16Le => b"A\0B\0",
            CodecBackend::Utf16Be | CodecBackend::Utf16Bom => b"\0A\0B",
            CodecBackend::Utf32Le => b"A\0\0\0B\0\0\0",
            CodecBackend::Utf32Be | CodecBackend::Utf32Bom => b"\0\0\0A\0\0\0B",
            CodecBackend::SingleByte(_) if profile.name.ends_with("(EBCDIC)") => b"\xc1\xc2",
            _ => b"AB",
        };
        let width = bytes.len() as u64 / 2;
        check_case(profile.id, bytes, &[valid("A", width), valid("B", width)]);
        if profile.capabilities.encode {
            assert_eq!(encode(profile.id, "AB").unwrap(), bytes, "{}", profile.id);
        }
        check_consumers(profile.id, bytes);
    }

    use DecodeStatus::{Bom, Control, Incomplete, Malformed};
    let vectors: &[(&str, &[u8], &[Unit])] = &[
        (
            "utf-8",
            b"\0\xe2\x80\xae\xf0\x9f\x99\x82\xff\xe2\x82",
            &[
                valid("\0", 1),
                valid("\u{202e}", 3),
                valid("🙂", 4),
                Unit {
                    text: "�",
                    width: 1,
                    status: Malformed,
                },
                Unit {
                    text: "�",
                    width: 2,
                    status: Incomplete,
                },
            ],
        ),
        (
            "utf-16",
            b"\xff\xfe\x3d\xd8B\xde\0",
            &[
                Unit {
                    text: "\u{feff}",
                    width: 2,
                    status: Bom,
                },
                valid("🙂", 4),
                Unit {
                    text: "�",
                    width: 1,
                    status: Incomplete,
                },
            ],
        ),
        (
            "utf-32",
            b"\xff\xfe\0\0B\xf6\x01\0",
            &[
                Unit {
                    text: "\u{feff}",
                    width: 4,
                    status: Bom,
                },
                valid("🙂", 4),
            ],
        ),
        (
            "iso-8859-1",
            b"\x80\xe9",
            &[valid("\u{80}", 1), valid("é", 1)],
        ),
        ("windows-1252", b"\x80\xe9", &[valid("€", 1), valid("é", 1)]),
        ("cp437", b"\x82\xdb", &[valid("é", 1), valid("█", 1)]),
        ("cp866", b"\x80\xe0", &[valid("А", 1), valid("р", 1)]),
        ("windows-1250", b"\x9a", &[valid("š", 1)]),
        ("iso-8859-2", b"\xa1", &[valid("Ą", 1)]),
        ("windows-932", b"\x82\xa0", &[valid("あ", 2)]),
        (
            "whatwg-big5",
            b"A\x88\xa3B",
            &[valid("A", 1), valid("ê\u{0304}", 2), valid("B", 1)],
        ),
        (
            "whatwg-iso-2022-jp",
            b"\x1b$B$\"\x1b(BZ",
            &[
                Unit {
                    text: "",
                    width: 3,
                    status: Control,
                },
                valid("あ", 2),
                Unit {
                    text: "",
                    width: 3,
                    status: Control,
                },
                valid("Z", 1),
            ],
        ),
    ];
    for &(name, bytes, expected) in vectors {
        check_case(EncodingId::resolve(name).unwrap(), bytes, expected);
    }
    profiles().len() + vectors.len()
}
