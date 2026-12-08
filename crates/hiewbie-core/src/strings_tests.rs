use super::*;
use crate::{Command, Editor, Effect, MemorySource, SearchProgress, ViewMode};
use std::io;

fn memory(bytes: &[u8]) -> Editor<MemorySource> {
    Editor::new(Document::new(MemorySource::new(bytes.to_vec())), true)
}

fn page<S: ByteSource>(editor: &mut Editor<S>, budget: usize) -> StringProgress {
    loop {
        let progress = editor.step_strings(budget).unwrap();
        if progress != StringProgress::Scanning {
            return progress;
        }
    }
}

fn hits(editor: &Editor<MemorySource>) -> Vec<(u64, u64, u64, &str)> {
    editor
        .strings()
        .unwrap()
        .hits()
        .iter()
        .map(|hit| {
            (
                hit.range.offset.get(),
                hit.range.len,
                hit.characters,
                hit.preview.as_str(),
            )
        })
        .collect()
}

#[test]
fn ascii_uses_selected_inclusive_range_and_keeps_controls_as_boundaries() {
    let mut editor = memory(b"outside!\0Alpha\0xx\xff Bravo!tail");
    editor.dispatch(Command::Goto(FileOffset::new(9))).unwrap();
    editor.dispatch(Command::ToggleBlock).unwrap();
    editor.dispatch(Command::Goto(FileOffset::new(24))).unwrap();
    editor.dispatch(Command::ToggleBlock).unwrap();
    let block = editor.block_selection().unwrap();
    let request = StringRequest {
        scope: StringScope::Selection,
        ..StringRequest::default()
    };
    editor.start_strings(&request).unwrap();
    assert_eq!(page(&mut editor, 2), StringProgress::Complete);
    assert_eq!(hits(&editor), [(9, 5, 5, "Alpha"), (18, 7, 7, " Bravo!")]);
    assert_eq!(editor.cursor().get(), 24);
    assert_eq!(editor.block_selection(), Some(block));
    assert!(
        matches!(editor.dispatch(Command::GotoString(1)).unwrap(), Effect::PositionViewport(offset) if offset.get()==18)
    );
    assert!(!editor.document().is_dirty());
    assert_eq!(editor.document().generation(), 0);
}

#[test]
fn legacy_pages_and_filter_produce_exact_source_spans() {
    for (encoding, input, expected, pattern) in [
        (StringEncoding::Cp437, &b"x\0Caf\x82\0"[..], "Café", "Ca?é"),
        (
            StringEncoding::Cp866,
            &b"x\0\x8f\xe0\xa8\xa2\xa5\xe2\0"[..],
            "Привет",
            "При*",
        ),
    ] {
        let mut editor = memory(input);
        editor
            .start_strings(&StringRequest {
                encoding,
                filter: pattern.into(),
                ..StringRequest::default()
            })
            .unwrap();
        page(&mut editor, 1);
        let len = input.len() as u64 - 3;
        assert_eq!(hits(&editor), [(2, len, len, expected)]);
    }
}

#[test]
fn utf8_recovers_from_malformed_prefix_without_losing_next_start() {
    let mut input = "Aé🦀Z".as_bytes().to_vec();
    input.extend_from_slice(b"\xe2\x80BETA");
    input.extend_from_slice("\u{202e}Gamma".as_bytes());
    input.extend_from_slice(b"\xf0\x9f");
    for budget in [1, 2, 3, 4, 7, 32] {
        let mut editor = memory(&input);
        editor
            .start_strings(&StringRequest {
                encoding: StringEncoding::Utf8,
                ..StringRequest::default()
            })
            .unwrap();
        page(&mut editor, budget);
        assert_eq!(
            hits(&editor),
            [(0, 8, 4, "Aé🦀Z"), (10, 4, 4, "BETA"), (17, 5, 5, "Gamma")]
        );
    }
}

#[test]
fn utf16_orders_respect_scope_alignment_and_odd_eof() {
    for (encoding, little) in [
        (StringEncoding::Utf16Le, true),
        (StringEncoding::Utf16Be, false),
    ] {
        let mut input = vec![0xff];
        for word in "a🦀Жb"
            .encode_utf16()
            .chain([0xd800])
            .chain("Beta".encode_utf16())
            .chain([0xdc00])
            .chain("Last".encode_utf16())
        {
            input.extend_from_slice(&if little {
                word.to_le_bytes()
            } else {
                word.to_be_bytes()
            });
        }
        input.push(0x22);
        let len = input.len() as u64 - 1;
        for budget in [1, 3, 4, 9] {
            let mut editor = memory(&input);
            editor
                .start_strings(&StringRequest {
                    encoding: encoding.clone(),
                    scope: StringScope::Range(FileRange {
                        offset: FileOffset::new(1),
                        len,
                    }),
                    ..StringRequest::default()
                })
                .unwrap();
            page(&mut editor, budget);
            assert_eq!(
                hits(&editor),
                [(1, 10, 4, "a🦀Жb"), (13, 8, 4, "Beta"), (23, 8, 4, "Last")]
            );
        }
    }
}

#[test]
fn text_utf16_profiles_preserve_file_alignment_surrogates_and_oem_spans() {
    for endian in [Endian::Little, Endian::Big] {
        let mut bytes = vec![0xff];
        for word in "a🦀Жb\0ЖEST".encode_utf16() {
            bytes.extend_from_slice(&match endian {
                Endian::Little => word.to_le_bytes(),
                Endian::Big => word.to_be_bytes(),
            });
        }
        bytes.push(0x22);
        for budget in [1, 2, 7] {
            for (output_page, expected) in [
                (None, [(1, 10, 4, "a🦀Жb"), (13, 8, 4, "ЖEST")]),
                (
                    LegacyCodePage::from_number(866),
                    [(1, 10, 4, "a?åb"), (13, 8, 4, "åEST")],
                ),
                (
                    LegacyCodePage::from_number(866)
                        .map(|page| page.with_display(crate::codepage::ConsoleCodePage::Cp866)),
                    [(1, 10, 4, "a?Жb"), (13, 8, 4, "ЖEST")],
                ),
            ] {
                let mut editor = memory(&bytes);
                editor
                    .start_strings(&StringRequest {
                        encoding: StringEncoding::AlignedUtf16 {
                            endian,
                            odd: true,
                            output_page,
                        },
                        ..StringRequest::default()
                    })
                    .unwrap();
                assert_eq!(page(&mut editor, budget), StringProgress::Complete);
                assert_eq!(hits(&editor), expected);
                editor.dispatch(Command::GotoString(1)).unwrap();
                assert_eq!(editor.cursor(), FileOffset::new(13));
                assert!(!editor.document().is_dirty());
            }
        }
        let mut editor = memory(&bytes);
        editor
            .start_strings(&StringRequest {
                encoding: StringEncoding::AlignedUtf16 {
                    endian,
                    odd: true,
                    output_page: None,
                },
                scope: StringScope::Range(FileRange {
                    offset: FileOffset::new(2),
                    len: 20,
                }),
                ..StringRequest::default()
            })
            .unwrap();
        page(&mut editor, 1);
        assert_eq!(hits(&editor), [(13, 8, 4, "ЖEST")]);
    }
}

#[test]
fn xlt_strings_apply_the_display_map_and_console_page_before_filtering() {
    use crate::translation::{XltConsolePage, parse_xlt};

    let mut xlt = b"HiewXlat\0\0\0\0\0\0\x05\x40Synthetic map\0\0\0".to_vec();
    for _ in 0..3 {
        xlt.extend(0..=u8::MAX);
    }
    xlt[32 + 0x90] = 0x86;
    let mut table = parse_xlt(&xlt).unwrap().remove(0);
    table.set_console_page(XltConsolePage::Cp866);
    let encoding = StringEncoding::Xlt(Arc::new(table));
    let mut editor = memory(b"\0\x90EST\0\x90OTHER\x07");
    editor
        .start_strings(&StringRequest {
            encoding: encoding.clone(),
            filter: "ЖE?T".into(),
            ..StringRequest::default()
        })
        .unwrap();
    page(&mut editor, 1);
    assert_eq!(hits(&editor), [(1, 4, 4, "ЖEST")]);
    assert!(!editor.document().is_dirty());

    let mut decoder = TextUtf8Decoder::new(
        encoding,
        FileRange {
            offset: FileOffset::new(1),
            len: 5,
        },
    )
    .unwrap();
    let mut output = Vec::new();
    decoder.append(b"\x90EST", &mut output).unwrap();
    decoder.append(b"\0", &mut output).unwrap();
    decoder.finish().unwrap();
    assert_eq!(output, "ЖEST\0".as_bytes());
}

#[test]
fn capped_pages_can_be_revisited_without_caching_the_inventory() {
    let bytes = b"word\x00".repeat(PAGE_HITS * (PAGE_HISTORY + 1) + 1);
    let mut editor = memory(&bytes);
    editor.start_strings(&StringRequest::default()).unwrap();
    for number in 0..=PAGE_HISTORY {
        assert_eq!(page(&mut editor, 4096), StringProgress::More);
        let scan = editor.strings().unwrap();
        assert_eq!(scan.page(), number as u64 + 1);
        assert_eq!(scan.hits().len(), PAGE_HITS);
        assert_eq!(
            scan.hits()[0].range.offset.get(),
            (number * PAGE_HITS * 5) as u64
        );
        assert!(editor.next_string_page().unwrap());
    }
    assert_eq!(page(&mut editor, 4096), StringProgress::Complete);
    assert_eq!(editor.strings().unwrap().hits().len(), 1);
    for _ in 0..PAGE_HISTORY {
        assert!(editor.previous_string_page().unwrap());
    }
    assert!(!editor.previous_string_page().unwrap());
    assert_eq!(page(&mut editor, 331), StringProgress::More);
    assert_eq!(editor.strings().unwrap().page(), 2);
    assert_eq!(
        editor.strings().unwrap().hits()[0].range.offset.get(),
        (PAGE_HITS * 5) as u64
    );
}

#[test]
fn long_runs_hold_only_a_bounded_preview_and_count_every_byte() {
    struct Repeated {
        max: usize,
        reads: usize,
    }
    impl ByteSource for Repeated {
        fn len(&self) -> u64 {
            16 * 1024 * 1024 + 9
        }
        fn read_at(&mut self, _offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            self.max = self.max.max(out.len());
            self.reads += 1;
            out.fill(b'a');
            Ok(out.len())
        }
    }
    let mut editor = Editor::new(Document::new(Repeated { max: 0, reads: 0 }), true);
    editor
        .start_strings(&StringRequest {
            filter: "a*a".into(),
            ..StringRequest::default()
        })
        .unwrap();
    assert_eq!(
        editor.step_strings(32 * 1024).unwrap(),
        StringProgress::Scanning
    );
    assert!(editor.strings().unwrap().hits().is_empty());
    editor.cancel_strings();
    assert_eq!(editor.document().source().reads, 1);
    assert_eq!(editor.cursor().get(), 0);
    editor
        .start_strings(&StringRequest {
            filter: "a*a".into(),
            ..StringRequest::default()
        })
        .unwrap();
    page(&mut editor, 32768);
    let hit = &editor.strings().unwrap().hits()[0];
    assert_eq!(hit.range.len, editor.document().len());
    assert_eq!(hit.characters, hit.range.len);
    assert_eq!(hit.preview.len(), PREVIEW_CHARS);
    assert_eq!(editor.document().source().max, 32768);
    assert!(!editor.document().is_dirty());
}

#[test]
fn edits_and_image_selection_invalidate_old_navigation() {
    let mut editor = Editor::new(
        Document::new(MemorySource::new(b"hello\0goodbye".to_vec())),
        false,
    );
    editor.start_strings(&StringRequest::default()).unwrap();
    page(&mut editor, 5);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0), b"H")
        .unwrap();
    assert!(editor.strings().is_none());
    assert!(matches!(
        editor.dispatch(Command::GotoString(1)),
        Err(Error::StaleSearch { .. })
    ));
    assert_eq!(editor.cursor().get(), 0);

    let bytes = crate::macho_fixtures::fat_objects(true, false);
    let mut editor = memory(&bytes);
    editor
        .start_strings(&StringRequest {
            scope: StringScope::Image,
            ..StringRequest::default()
        })
        .unwrap();
    let slice = editor.executable().unwrap().slice;
    assert_eq!(editor.strings().unwrap().range(), slice);
    page(&mut editor, 64);
    editor.dispatch(Command::SelectSlice(1)).unwrap();
    assert!(editor.strings().is_none());
    assert!(editor.dispatch(Command::GotoString(0)).is_err());
}

#[test]
fn references_use_the_selected_mapped_data_address_without_moving_to_it_first() {
    let mut bytes = crate::symbol_fixtures::pe64();
    // LEA RAX,[RIP+0x28] at offset 201 resolves file offset 230.
    bytes[0x200..0x208].copy_from_slice(&[0xcc, 0x48, 0x8d, 0x05, 0x28, 0, 0, 0]);
    bytes[0x230..0x235].copy_from_slice(b"hello");
    let mut editor = memory(&bytes);
    editor
        .dispatch(Command::Goto(FileOffset::new(0x209)))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
        .start_strings(&StringRequest {
            scope: StringScope::Range(FileRange {
                offset: FileOffset::new(0x230),
                len: 5,
            }),
            ..StringRequest::default()
        })
        .unwrap();
    page(&mut editor, 2);
    editor.dispatch(Command::FindStringReferences(0)).unwrap();
    assert_eq!(editor.cursor().get(), 0x209);
    let result = loop {
        match editor.step_search(128).unwrap().unwrap() {
            SearchProgress::Pending { .. } => continue,
            finished => break finished,
        }
    };
    assert_eq!(result, SearchProgress::Found(FileOffset::new(0x201)));
    editor.dispatch(Command::GotoString(0)).unwrap();
    assert_eq!(editor.cursor().get(), 0x230);
}

#[test]
fn filter_window_and_printable_policy_are_explicit() {
    let mut input = vec![b'a'; FILTER_WINDOW];
    input.extend_from_slice(b"z\0hi-there!Alpha");
    let mut editor = memory(&input);
    editor
        .start_strings(&StringRequest {
            filter: "*z".into(),
            ..StringRequest::default()
        })
        .unwrap();
    page(&mut editor, 13);
    assert!(hits(&editor).is_empty());
    editor
        .start_strings(&StringRequest {
            policy: StringPolicy::Alphanumeric,
            scope: StringScope::Range(FileRange {
                offset: FileOffset::new(FILTER_WINDOW as u64 + 2),
                len: 14,
            }),
            ..StringRequest::default()
        })
        .unwrap();
    page(&mut editor, 3);
    assert_eq!(
        hits(&editor),
        [(1005, 5, 5, "there"), (1011, 5, 5, "Alpha")]
    );
}
