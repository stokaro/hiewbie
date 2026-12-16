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
fn cold_strings_scope_indexes_before_publishing_iso2022_source_spans() {
    let target = 2 * MAX_READ_BYTES + 1;
    let mut bytes = b"\x1b$B".to_vec();
    bytes.extend(b"$\x22".repeat(target / 2 + 8));
    let mut editor = memory(&bytes);
    let request = StringRequest {
        encoding: StringEncoding::Native(crate::encoding::resolve("iso-2022-jp").unwrap()),
        scope: StringScope::Range(FileRange {
            offset: FileOffset::new(target as u64),
            len: 8,
        }),
        ..StringRequest::default()
    };
    editor.start_strings(&request).unwrap();
    assert_eq!(editor.step_strings(4096).unwrap(), StringProgress::Scanning);
    assert_eq!(
        editor
            .strings()
            .unwrap()
            .decoder_index_position()
            .unwrap()
            .indexed_until,
        0
    );
    assert!(hits(&editor).is_empty());
    assert_eq!(editor.step_strings(4096).unwrap(), StringProgress::Scanning);
    assert_eq!(
        editor
            .strings()
            .unwrap()
            .decoder_index_position()
            .unwrap()
            .indexed_until,
        4096
    );
    assert_eq!(editor.strings().unwrap().scanned(), 0);
    editor.cancel_strings();
    assert!(editor.strings().is_none());

    editor.start_strings(&request).unwrap();
    editor.step_strings(4096).unwrap();
    editor.step_strings(4096).unwrap();
    assert_eq!(
        editor
            .strings()
            .unwrap()
            .decoder_index_position()
            .unwrap()
            .indexed_until,
        8192
    );
    for _ in 0..128 {
        if editor.step_strings(4096).unwrap() == StringProgress::Complete {
            break;
        }
    }
    assert_eq!(hits(&editor), [(target as u64, 8, 4, "ああああ")]);
    assert_eq!(editor.cursor(), FileOffset::new(0));
    assert_eq!(editor.document().source().as_slice(), bytes);
    assert!(!editor.document().is_dirty());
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

fn put_utf16le(bytes: &mut [u8], offset: usize, text: &str) {
    for (index, word) in text.encode_utf16().enumerate() {
        let start = offset + index * 2;
        bytes[start..start + 2].copy_from_slice(&word.to_le_bytes());
    }
}

#[test]
fn hiew_types_merge_ascii_and_absolute_utf16_alignments_in_source_order() {
    // The generated H22 fixture used for the Windows observation.
    let mut bytes = [0; 128];
    bytes[..3].copy_from_slice(b"ABC");
    bytes[8..12].copy_from_slice(b"WIDE");
    bytes[0x18..0x20].copy_from_slice(b"ALPHA123");
    bytes[0x30..0x37].copy_from_slice(b"Caf\x82Len");
    put_utf16le(&mut bytes, 0x50, "UNICODE");
    put_utf16le(&mut bytes, 0x61, "ODDSTR");
    let expected = [
        (0, 3, 3, "ABC"),
        (8, 4, 4, "WIDE"),
        (0x18, 8, 8, "ALPHA123"),
        (0x34, 3, 3, "Len"),
        (0x50, 14, 7, "UNICODE"),
        (0x61, 12, 6, "ODDSTR"),
    ];

    for (kind, (label, rows)) in HiewStringType::ALL.into_iter().zip([
        ("A01", &expected[..]),
        ("A--", &expected[..4]),
        ("-0-", &expected[4..5]),
        ("--1", &expected[5..]),
        ("-01", &expected[4..]),
    ]) {
        assert_eq!(StringEncoding::Hiew(kind).to_string(), label);
        for budget in [1, 2, 7, 32, MAX_READ_BYTES] {
            let mut editor = memory(&bytes);
            editor
                .start_strings(&StringRequest {
                    encoding: StringEncoding::Hiew(kind),
                    ..StringRequest::default()
                })
                .unwrap();
            assert_eq!(page(&mut editor, budget), StringProgress::Complete);
            assert_eq!(hits(&editor), rows, "{label}, budget {budget}");
            let scan = editor.strings().unwrap();
            assert_eq!(scan.scanned(), bytes.len() as u64);
            for hit in scan.hits() {
                assert!(hit.zero_terminated);
                match hit.encoding {
                    StringEncoding::Ascii => assert!(hit.range.offset.get() < 0x50),
                    StringEncoding::AlignedUtf16 { odd, .. } => {
                        assert_eq!(hit.range.offset.get() & 1, u64::from(odd));
                    }
                    ref other => panic!("unexpected hit encoding {other:?}"),
                }
            }
        }
    }
}

fn h22_store_fixture() -> [u8; 96] {
    let mut bytes = [0; 96];
    bytes[..3].copy_from_slice(b"ABC");
    bytes[8..0x10].copy_from_slice(b"XYZ\x82POST");
    bytes[0x18..0x21].copy_from_slice(b"RUN4\x82TAIL");
    put_utf16le(&mut bytes, 0x30, "THR");
    put_utf16le(&mut bytes, 0x41, "ODD");
    bytes
}

#[test]
fn hiew_minimum_includes_only_a_complete_in_scope_zero_terminator() {
    let mut editor = memory(&h22_store_fixture());
    let mut request = StringRequest {
        encoding: StringEncoding::Hiew(HiewStringType::AsciiAndUnicode),
        ..StringRequest::default()
    };
    editor.start_strings(&request).unwrap();
    page(&mut editor, 3);
    assert_eq!(
        hits(&editor),
        [
            (0, 3, 3, "ABC"),
            (0x0c, 4, 4, "POST"),
            (0x18, 4, 4, "RUN4"),
            (0x1d, 4, 4, "TAIL"),
            (0x30, 6, 3, "THR"),
            (0x41, 6, 3, "ODD"),
        ]
    );
    let marks: Vec<_> = editor
        .strings()
        .unwrap()
        .hits()
        .iter()
        .map(|hit| hit.zero_terminated)
        .collect();
    assert_eq!(marks, [true, true, false, true, true, true]);

    for (len, present) in [(6, false), (7, false), (8, true)] {
        request.scope = StringScope::Range(FileRange {
            offset: FileOffset::new(0x41),
            len,
        });
        editor.start_strings(&request).unwrap();
        page(&mut editor, 1);
        assert_eq!(hits(&editor).len(), usize::from(present));
    }

    request.scope = StringScope::File;
    request.filter = "T*".into();
    editor.start_strings(&request).unwrap();
    page(&mut editor, 5);
    assert_eq!(hits(&editor), [(0x1d, 4, 4, "TAIL"), (0x30, 6, 3, "THR")]);
}

#[test]
fn hiew_unicode_uses_oem_best_fit_without_matching_substitutions_as_text() {
    let mut bytes = [0; 256];
    // These UTF-16LE runs were exercised with the licensed Windows editor.
    for (offset, text) in [
        (0x10, "EVEN"),
        (0x21, "ODDEX"),
        (0x30, "CaféLen"),
        (0x50, "Привет"),
        (0x70, "ABC\tDEF"),
        (0x90, "ABC─DEF"),
        (0xa8, "JKLΩMNO"),
        (0xc0, "PQRĀSTU"),
        (0xd8, "VWX\u{a0}YZA"),
    ] {
        put_utf16le(&mut bytes, offset, text);
    }
    let mut editor = memory(&bytes);
    editor
        .start_strings(&StringRequest {
            encoding: StringEncoding::Hiew(HiewStringType::Utf16Both),
            ..StringRequest::default()
        })
        .unwrap();
    page(&mut editor, 13);
    assert_eq!(
        hits(&editor),
        [
            (0x10, 8, 4, "EVEN"),
            (0x21, 10, 5, "ODDEX"),
            (0x30, 14, 7, "CaféLen"),
            (0x78, 6, 3, "DEF"),
            (0x98, 6, 3, "DEF"),
            (0xa8, 14, 7, "JKLΩMNO"),
            (0xc0, 14, 7, "PQRASTU"),
            (0xe0, 6, 3, "YZA"),
        ]
    );
}

#[test]
fn hiew_pagination_preserves_interleaved_rows_and_bounds_every_step() {
    struct CountBytes {
        data: Vec<u8>,
        bytes_read: usize,
    }
    impl ByteSource for CountBytes {
        fn len(&self) -> u64 {
            self.data.len() as u64
        }

        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            let start = offset.get() as usize;
            out.copy_from_slice(&self.data[start..start + out.len()]);
            self.bytes_read += out.len();
            Ok(out.len())
        }
    }

    let mut data = vec![b'X'; 8192];
    let mut chunk = [0; 32];
    chunk[2..6].copy_from_slice(b"BYTE");
    put_utf16le(&mut chunk, 8, "EVEN");
    put_utf16le(&mut chunk, 21, "ODD");
    for _ in 0..171 {
        data.extend_from_slice(&chunk);
    }
    let mut editor = Editor::new(
        Document::new(CountBytes {
            data,
            bytes_read: 0,
        }),
        true,
    );
    editor
        .start_strings(&StringRequest {
            encoding: StringEncoding::Hiew(HiewStringType::AsciiAndUnicode),
            ..StringRequest::default()
        })
        .unwrap();

    let read_page = |editor: &mut Editor<CountBytes>, budget| {
        for _ in 0..8192 {
            let before = editor.document().source().bytes_read;
            let progress = editor.step_strings(budget).unwrap();
            assert!(editor.document().source().bytes_read - before <= budget);
            if progress != StringProgress::Scanning {
                return progress;
            }
        }
        panic!("page did not complete");
    };
    let offsets = |editor: &Editor<CountBytes>| {
        editor
            .strings()
            .unwrap()
            .hits()
            .iter()
            .map(|hit| hit.range.offset.get())
            .collect::<Vec<_>>()
    };

    let expected: Vec<_> = [0]
        .into_iter()
        .chain((0..171).flat_map(|index| [2, 8, 21].map(|start| 8192 + index * 32 + start)))
        .collect();
    assert_eq!(read_page(&mut editor, 11), StringProgress::More);
    assert_eq!(offsets(&editor), expected[..PAGE_HITS]);
    assert!(editor.next_string_page().unwrap());
    assert_eq!(read_page(&mut editor, 64), StringProgress::Complete);
    assert_eq!(offsets(&editor), expected[PAGE_HITS..]);
    assert!(!editor.next_string_page().unwrap());
    assert!(editor.previous_string_page().unwrap());
    assert_eq!(read_page(&mut editor, 79), StringProgress::More);
    assert_eq!(offsets(&editor), expected[..PAGE_HITS]);
}

#[test]
fn hiew_character_boundaries_match_the_oem_437_store_probe() {
    // At each slot the full run includes the test byte. A nonzero
    // delimiter leaves only the NUL-terminated trailing three characters.
    for (kind, width, printable) in [
        (
            HiewStringType::Ascii,
            1,
            &[(0x20, 0x5d), (0x5f, 0x5f), (0x61, 0x7d)][..],
        ),
        (
            HiewStringType::Utf16Even,
            2,
            &[
                (0x20, 0x3e),
                (0x40, 0x5d),
                (0x5f, 0x5f),
                (0x61, 0x7d),
                (0x80, 0xaf),
                (0xe0, 0xf1),
            ][..],
        ),
    ] {
        let mut bytes = vec![0; 256 * width * 8];
        let mut expected = Vec::new();
        for byte in 0..=u8::MAX {
            let at = usize::from(byte) * width * 8;
            let glyph = cp437(byte);
            if width == 1 {
                bytes[at..at + 7].copy_from_slice(&[b'A', b'B', b'C', byte, b'D', b'E', b'F']);
            } else {
                put_utf16le(&mut bytes, at, &format!("ABC{glyph}DEF"));
            }
            if printable
                .iter()
                .any(|&(first, last)| (first..=last).contains(&byte))
            {
                expected.push((at as u64, format!("ABC{glyph}DEF")));
            } else {
                if byte == 0 {
                    expected.push((at as u64, "ABC".to_owned()));
                }
                expected.push(((at + 4 * width) as u64, "DEF".to_owned()));
            }
        }
        let mut editor = memory(&bytes);
        editor
            .start_strings(&StringRequest {
                encoding: StringEncoding::Hiew(kind),
                ..StringRequest::default()
            })
            .unwrap();
        assert_eq!(page(&mut editor, 29), StringProgress::Complete);
        let actual: Vec<_> = editor
            .strings()
            .unwrap()
            .hits()
            .iter()
            .map(|hit| {
                assert!(hit.zero_terminated);
                (hit.range.offset.get(), hit.preview.clone())
            })
            .collect();
        assert_eq!(actual, expected);
    }
}

fn stored(editor: &mut Editor<MemorySource>, budget: usize) -> Vec<u8> {
    let mut store = editor.begin_string_store().unwrap();
    let mut chunk = Vec::new();
    let mut file = Vec::new();
    loop {
        let progress = store
            .step(editor.document_mut(), budget, &mut chunk)
            .unwrap();
        file.extend_from_slice(&chunk);
        if matches!(progress, StringStoreProgress::Complete { .. }) {
            break;
        }
    }
    file
}

#[test]
fn hiew_store_matches_the_windows_fixture_exactly() {
    let mut editor = memory(&h22_store_fixture());
    editor
        .start_strings(&StringRequest {
            encoding: StringEncoding::Hiew(HiewStringType::AsciiAndUnicode),
            ..StringRequest::default()
        })
        .unwrap();
    let expected = concat!(
        " 00000000: ABC\x07\r\n",
        " 0000000C: POST\x07\r\n",
        " 00000018: RUN4\r\n",
        " 0000001D: TAIL\x07\r\n",
        " 00000030: THR\x07\r\n",
        " 00000041: ODD\x07\r\n",
    );
    for budget in [1, 23, MAX_READ_BYTES] {
        assert_eq!(stored(&mut editor, budget), expected.as_bytes());
        assert_eq!(editor.strings().unwrap().scanned(), 0);
        assert!(editor.strings().unwrap().hits().is_empty());
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn hiew_store_keeps_offsets_and_terminators_across_the_read_boundary() {
    for offset in [0xffff, 0x10000, 0x10001] {
        let mut source = vec![0; offset + 14];
        source[..4].copy_from_slice(b"HEAD");
        source[offset..offset + 4].copy_from_slice(b"TAIL");
        let mut editor = memory(&source);
        let request = StringRequest {
            encoding: StringEncoding::Hiew(HiewStringType::AsciiAndUnicode),
            ..StringRequest::default()
        };
        editor.start_strings(&request).unwrap();
        assert_eq!(page(&mut editor, MAX_READ_BYTES), StringProgress::Complete);
        assert_eq!(
            hits(&editor),
            [(0, 4, 4, "HEAD"), (offset as u64, 4, 4, "TAIL")]
        );
        let expected = format!(" 00000000: HEAD\x07\r\n {offset:08X}: TAIL\x07\r\n");
        for budget in [113, MAX_READ_BYTES] {
            assert_eq!(stored(&mut editor, budget), expected.as_bytes());
        }
        let mut clipped = request.clone();
        clipped.scope = StringScope::Range(FileRange {
            offset: FileOffset::new(offset as u64),
            len: 4,
        });
        editor.start_strings(&clipped).unwrap();
        assert_eq!(
            stored(&mut editor, 3),
            format!(" {offset:08X}: TAIL\r\n").as_bytes()
        );
        assert_eq!(editor.document().generation(), 0);
    }
}

#[test]
fn hiew_store_caps_long_rows_and_writes_the_full_filtered_collection() {
    let mut bytes = vec![0; 0x6000];
    for (index, length) in [1022, 1023, 1024, 1025, 2000].into_iter().enumerate() {
        let start = 0x1000 * index;
        bytes[start..start + length].fill(b'X');
    }
    for index in 0..520 {
        let start = 0x4800 + index * 8;
        bytes[start..start + 7].copy_from_slice(b"FILTER1");
    }
    put_utf16le(&mut bytes, 0x5f00, "CaféLen");
    let mut editor = memory(&bytes);
    let mut request = StringRequest {
        encoding: StringEncoding::Hiew(HiewStringType::AsciiAndUnicode),
        ..StringRequest::default()
    };
    editor.start_strings(&request).unwrap();
    let file = stored(&mut editor, 223);
    let rows: Vec<_> = file.split(|&byte| byte == b'\n').collect();
    for (index, length) in [1022, 1023, 1024, 1024, 1024].into_iter().enumerate() {
        let line = rows[index];
        assert_eq!(&line[..11], format!(" {:08X}: ", 0x1000 * index).as_bytes());
        assert_eq!(&line[11..11 + length], vec![b'X'; length]);
        let suffix: &[u8] = if length < 1024 { b"\x07\r" } else { b"\r" };
        assert_eq!(&line[11 + length..], suffix);
    }
    assert_eq!(rows[525], b" 00005F00: Caf\x82Len\x07\r");

    request.filter = "FILTER*".into();
    editor.start_strings(&request).unwrap();
    assert_eq!(page(&mut editor, 47), StringProgress::More);
    assert!(editor.next_string_page().unwrap());
    assert_eq!(page(&mut editor, 47), StringProgress::Complete);
    let file = stored(&mut editor, 113);
    let expected: String = (0..520)
        .map(|index| format!(" {:08X}: FILTER1\x07\r\n", 0x4800 + index * 8))
        .collect();
    assert_eq!(file, expected.as_bytes());
    assert_eq!(editor.strings().unwrap().page(), 2);
    assert_eq!(editor.strings().unwrap().hits().len(), 8);
}

#[test]
fn strings_store_rejects_an_edit_after_capture() {
    let mut editor = Editor::new(
        Document::new(MemorySource::new(b"original\0text".to_vec())),
        false,
    );
    editor.start_strings(&StringRequest::default()).unwrap();
    let mut store = editor.begin_string_store().unwrap();
    assert!(matches!(
        store
            .step(editor.document_mut(), 1, &mut Vec::new())
            .unwrap(),
        StringStoreProgress::Collecting { .. }
    ));
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0), b"O")
        .unwrap();
    let mut output = vec![b'!'];
    assert!(matches!(
        store.step(editor.document_mut(), 1, &mut output),
        Err(Error::StaleSearch { .. })
    ));
    assert!(output.is_empty());
}
