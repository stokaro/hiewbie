use std::{cell::Cell, io};

use hiewbie_core::encoding::{
    self, BomPolicy, CodecBackend, DecodeError, DecodeStatus, DecodedUnit, Decoder,
    DecoderIndexProgress, DetectionEvidence, EncodingId, MAX_DECODE_BYTES, MAX_DECODE_UNITS,
    MAX_SEEK_BYTES, decode, decoder_at, decoder_at_with_cancel, detect, encode, encode_with_bom,
    index_decoder_step, profiles, resolve,
};
use hiewbie_core::formats::FileRange;
use hiewbie_core::strings::{StringEncoding, TextUtf8Decoder};
use hiewbie_core::{ByteSource, Document, Error, FileOffset, MemorySource};

#[path = "../../../tests/fixtures/native_encoding_golden.rs"]
mod native_encoding_golden;

#[test]
fn portable_encoding_golden_corpus_matches_expected_bytes_and_source_spans() {
    let cases = native_encoding_golden::check();
    assert!(cases > profiles().len());
    println!("Portable encoding golden corpus passed: {cases} vectors");
}

fn text(units: &[DecodedUnit]) -> String {
    units.iter().map(|unit| unit.text.as_str()).collect()
}

fn partition(units: &[DecodedUnit], start: u64, length: usize) {
    let mut at = start;
    for unit in units {
        assert_eq!(unit.source.start, at, "{unit:?}");
        assert!(unit.source.end > unit.source.start);
        at = unit.source.end;
    }
    assert_eq!(at, start + length as u64);
}

fn split_decode(id: EncodingId, bytes: &[u8], at: usize, offset: u64) -> Vec<DecodedUnit> {
    let mut decoder = Decoder::new(id, offset);
    let mut units = Vec::new();
    let first = decoder
        .feed_with(&bytes[..at], false, MAX_DECODE_UNITS, |unit| {
            units.push(unit)
        })
        .unwrap();
    assert_eq!(first.consumed, at);
    let next = decoder
        .feed_with(&bytes[at..], true, MAX_DECODE_UNITS, |unit| {
            units.push(unit)
        })
        .unwrap();
    assert_eq!(next.consumed, bytes.len() - at);
    assert!(next.finished);
    partition(&units, offset, bytes.len());
    units
}

#[test]
fn unicode_roundtrips_non_bmp_and_retains_every_source_byte() {
    for id in [
        EncodingId::UTF8,
        EncodingId::UTF16LE,
        EncodingId::UTF16BE,
        EncodingId::UTF16,
        EncodingId::UTF32LE,
        EncodingId::UTF32BE,
        EncodingId::UTF32,
    ] {
        let value = "A\0čЖ日😀\u{10ffff}";
        let bytes = encode(id, value).unwrap();
        let whole = decode(id, &bytes, 0).unwrap();
        assert_eq!(text(&whole), value, "{id}");
        assert!(whole.iter().all(DecodedUnit::is_valid));
        partition(&whole, 0, bytes.len());
        for split in 0..=bytes.len() {
            assert_eq!(
                split_decode(id, &bytes, split, 0),
                whole,
                "{id} split{split}"
            );
        }
    }
    let units = decode(EncodingId::UTF16LE, b"\x3d\xd8\0\xde", 0x1_0000_0000).unwrap();
    assert_eq!(units[0].source, 0x1_0000_0000..0x1_0000_0004);
    assert_eq!(units[0].text.as_str(), "😀");
}

#[test]
fn bom_modes_have_explicit_endianness_and_conflict_status() {
    for (generic, explicit, bom) in [
        (
            EncodingId::UTF16,
            EncodingId::UTF16LE,
            b"\xff\xfe".as_slice(),
        ),
        (
            EncodingId::UTF16,
            EncodingId::UTF16BE,
            b"\xfe\xff".as_slice(),
        ),
        (
            EncodingId::UTF32,
            EncodingId::UTF32LE,
            b"\xff\xfe\0\0".as_slice(),
        ),
        (
            EncodingId::UTF32,
            EncodingId::UTF32BE,
            b"\0\0\xfe\xff".as_slice(),
        ),
    ] {
        let mut bytes = bom.to_vec();
        bytes.extend(encode(explicit, "A😀").unwrap());
        let expected = decode(generic, &bytes, 0).unwrap();
        assert_eq!(expected[0].status, DecodeStatus::Bom);
        assert_eq!(expected[0].source, 0..bom.len() as u64);
        assert_eq!(text(&expected), "\u{feff}A😀");
        for split in 0..=bytes.len() {
            assert_eq!(split_decode(generic, &bytes, split, 0), expected);
        }
        let opposite = if explicit == EncodingId::UTF16LE {
            EncodingId::UTF16BE
        } else if explicit == EncodingId::UTF16BE {
            EncodingId::UTF16LE
        } else if explicit == EncodingId::UTF32LE {
            EncodingId::UTF32BE
        } else {
            EncodingId::UTF32LE
        };
        assert_eq!(
            decode(opposite, &bytes, 0).unwrap()[0].status,
            DecodeStatus::BomConflict
        );
    }
    assert_eq!(encode(EncodingId::UTF16, "A").unwrap(), b"\0A");
    assert_eq!(encode(EncodingId::UTF32, "A").unwrap(), b"\0\0\0A");
    assert_eq!(
        encode_with_bom(EncodingId::UTF32LE, "A", BomPolicy::Add).unwrap(),
        b"\xff\xfe\0\0A\0\0\0"
    );
    assert_eq!(
        encode_with_bom(EncodingId::UTF8, "\u{feff}A", BomPolicy::Add).unwrap(),
        b"\xef\xbb\xbfA"
    );
}

#[test]
fn malformed_unicode_never_drops_or_rounds_source_bytes() {
    let cases: &[(EncodingId, &[u8])] = &[
        (
            EncodingId::UTF8,
            b"A\xf0\x80\x80\x80\xed\xa0\x80\xf4\x90\x80\x80\xe2\x82",
        ),
        (EncodingId::UTF16LE, b"\0\xdc\0\xd8A\0\x3d\xd8\0"),
        (
            EncodingId::UTF32LE,
            b"\0\xd8\0\0\0\0\x11\0\xff\xff\xff\xffA\0",
        ),
    ];
    for &(id, bytes) in cases {
        let expected = decode(id, bytes, 0).unwrap();
        assert!(
            expected
                .iter()
                .any(|unit| unit.status == DecodeStatus::Malformed)
        );
        assert_eq!(expected.last().unwrap().status, DecodeStatus::Incomplete);
        for split in 0..=bytes.len() {
            assert_eq!(split_decode(id, bytes, split, 0), expected);
        }
    }
    let unaligned = decode(EncodingId::UTF32LE, b"xyzA\0\0\0", 1).unwrap();
    assert_eq!(unaligned[0].source, 1..4);
    assert_eq!(unaligned[0].status, DecodeStatus::Malformed);
    assert_eq!(unaligned[1].source, 4..8);
    assert_eq!(unaligned[1].text.as_str(), "A");
    let odd = decode(EncodingId::UTF16LE, b"xA\0", 1).unwrap();
    assert_eq!(odd[0].source, 1..2);
    assert_eq!(odd[1].source, 2..4);
}

#[test]
fn source_text_keeps_controls_while_presentation_can_sanitize_them() {
    let value = "\0\t\x1b\u{202e}\u{200b}e\u{301}😀\u{fe0f}";
    let units = decode(EncodingId::UTF8, value.as_bytes(), 0).unwrap();
    assert_eq!(text(&units), value);
    assert!(encoding::is_display_control('\x1b'));
    assert!(encoding::is_display_control('\u{202e}'));
    assert!(encoding::is_display_control('\u{200b}'));
    assert!(!encoding::is_display_control('e'));
    partition(&units, 0, value.len());
}

#[test]
fn legacy_strict_encoding_has_no_best_fit_or_web_label_aliases() {
    let latin = resolve("iso-8859-1").unwrap();
    let windows = resolve("windows-1252").unwrap();
    assert_eq!(text(&decode(latin, b"\x80", 0).unwrap()), "\u{80}");
    assert_eq!(text(&decode(windows, b"\x80", 0).unwrap()), "€");
    let error = encode(latin, "A€").unwrap_err();
    assert!(matches!(
        error,
        encoding::EncodeError::Unmappable {
            text_offset: 1,
            character: '€',
            ..
        }
    ));
    assert!(encode(resolve("cp437").unwrap(), "—").is_err());
    assert!(encode(EncodingId::ASCII, "á").is_err());
    assert_eq!(
        text(&decode(resolve("cp866").unwrap(), b"\x80\xe0", 0).unwrap()),
        "Ар"
    );
}

#[test]
fn every_profile_streams_arbitrary_bytes_with_stable_ownership() {
    let bytes = [
        0xff, 0xfe, 0, 0, 0x1b, b'$', b'B', 0x24, 0x22, 0x1b, b'(', b'B', 0x81, 0x30, 0x81, 0x30,
        0xf0, 0x9f, 0x98, 0x80, 0x82, 0xa0, 0x8e, 0xa1, 0x8f, 0xa2, 0xaf, 0, 0x1b, b'(',
    ];
    for profile in profiles() {
        let whole =
            decode(profile.id, &bytes, 0).unwrap_or_else(|error| panic!("{}: {error}", profile.id));
        partition(&whole, 0, bytes.len());
        for split in 0..=bytes.len() {
            assert_eq!(
                split_decode(profile.id, &bytes, split, 0),
                whole,
                "{} split{split}",
                profile.id
            );
        }
        let mut decoder = Decoder::new(profile.id, 0);
        let mut incremental = Vec::new();
        for byte in bytes {
            let result = decoder
                .feed_with(&[byte], false, 4, |unit| incremental.push(unit))
                .unwrap();
            assert_eq!(result.consumed, 1);
        }
        decoder
            .feed_with(&[], true, 4, |unit| incremental.push(unit))
            .unwrap();
        assert_eq!(incremental, whole, "{} one byte at a time", profile.id);
    }
}

#[test]
fn whatwg_adapters_match_upstream_even_on_invalid_state_changes() {
    let samples: &[&[u8]] = &[
        b"A\0\x82\xa0\x81\x30\x81\x30\xff\x8e\xa1\x8f\xa2\xaf",
        b"\x1b$B$\"\x1b(BX\x1b(J\\~\x1b(I!\x1b(B",
        b"\x1b(B\x1b$B$\"\x1b(B\x1b(J",
        b"\x1b$B$\x1b(B\x1b(X\x1b$\x1b!\x1b(",
        b"\x1b\x1b$B\x1b$B\x1b(B\x1b(J\\\x0e\x0f",
    ];
    for profile in profiles() {
        let CodecBackend::EncodingRs(name) = profile.backend else {
            continue;
        };
        let codec = encoding_rs::Encoding::for_label(name.as_bytes()).unwrap();
        for &bytes in samples {
            let (expected, _) = codec.decode_without_bom_handling(bytes);
            let actual = decode(profile.id, bytes, 0).unwrap();
            assert_eq!(text(&actual), expected, "{} {bytes:02x?}", profile.id);
            partition(&actual, 0, bytes.len());
        }
    }
}

#[test]
fn deterministic_adversarial_bytes_match_upstream_and_stream_partitions() {
    let mut random = 0x6920_2607u32;
    for profile in profiles()
        .iter()
        .filter(|profile| matches!(profile.backend, CodecBackend::EncodingRs(_)))
    {
        let CodecBackend::EncodingRs(name) = profile.backend else {
            unreachable!()
        };
        let codec = encoding_rs::Encoding::for_label(name.as_bytes()).unwrap();
        for case in 0..64 {
            let mut input = [0; 128];
            for byte in &mut input {
                random ^= random << 13;
                random ^= random >> 17;
                random ^= random << 5;
                *byte = (random >> 24) as u8;
            }
            // Deliberately concentrate stateful edge cases amid arbitrary data.
            let insertion = case % 100;
            input[insertion..insertion + 12].copy_from_slice(b"\x1b$B\x1b(B\x1b(X\x1b$B");
            let actual = decode(profile.id, &input, 0).unwrap();
            partition(&actual, 0, input.len());
            let (expected, _) = codec.decode_without_bom_handling(&input);
            assert_eq!(text(&actual), expected, "{} case{case}", profile.id);
            for split in [
                1,
                2,
                3,
                insertion,
                insertion + 3,
                insertion + 6,
                input.len() - 1,
            ] {
                assert_eq!(
                    split_decode(profile.id, &input, split, 0),
                    actual,
                    "{} case{case} split{split}",
                    profile.id
                );
            }
        }
    }
}

#[test]
fn stateful_escapes_own_bytes_and_redundant_prior_escape_is_diagnosed() {
    let id = resolve("whatwg-iso-2022-jp").unwrap();
    let units = decode(id, b"\x1b$B$\"\x1b(BZ", 0).unwrap();
    assert_eq!(
        units
            .iter()
            .map(|unit| unit.source.clone())
            .collect::<Vec<_>>(),
        [0..3, 3..5, 5..8, 8..9]
    );
    assert_eq!(units[0].status, DecodeStatus::Control);
    assert_eq!(units[1].text.as_str(), "あ");
    let redundant = decode(id, b"\x1b(B\x1b$B$\"", 0).unwrap();
    assert_eq!(redundant[0].source, 0..3);
    assert_eq!(redundant[0].status, DecodeStatus::Malformed);
    assert_eq!(redundant[1].source, 3..6);
    assert_eq!(redundant[1].status, DecodeStatus::Control);
    assert!(id.profile().capabilities.edit);
    assert!(!id.supports_character_edit());
    let mut document = Document::new(MemorySource::new(b"\x1b$B$\"".to_vec()));
    assert!(matches!(
        encoding::character_edit_span(&mut document, id, FileOffset::new(3), false),
        Err(Error::Unavailable(_))
    ));
    assert!(!document.is_dirty());
    assert!(id.profile().capabilities.search);
    assert!(Decoder::new(id, 100).feed(b"A", false, 1).is_err());
}

#[test]
fn strict_cjk_encoder_roundtrips_unicode_and_rejects_compatibility_substitutions() {
    for (name, value) in [
        ("windows-932", "日本語"),
        ("shift-jis", "あ¥"),
        ("euc-jp", "日本語"),
        ("windows-949", "한글"),
        ("euc-kr", "한글"),
        ("big5", "中文"),
        ("gbk", "中文"),
        ("whatwg-iso-2022-jp", "A日本語Z"),
        ("whatwg-gb18030-2022", "😀中文"),
        ("whatwg-big5", "中文"),
        ("whatwg-euc-kr", "한글"),
    ] {
        let id = resolve(name).unwrap();
        let bytes = encode(id, value).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(text(&decode(id, &bytes, 0).unwrap()), value, "{name}");
    }
    assert!(encode(resolve("whatwg-shift-jis").unwrap(), "¥").is_err());
    assert!(encode(resolve("whatwg-iso-2022-jp").unwrap(), "\x1b").is_err());
}

#[test]
fn bounded_steps_and_checkpoints_keep_stream_state_and_offsets() {
    let bytes = vec![b'A'; MAX_DECODE_BYTES + 10];
    let mut decoder = Decoder::new(EncodingId::UTF8, 0);
    let result = decoder
        .feed_with(&bytes, true, MAX_DECODE_UNITS, |_| {})
        .unwrap();
    assert_eq!(result.consumed, MAX_DECODE_BYTES);
    assert!(!result.finished);
    assert!(
        decoder
            .feed(&bytes[result.consumed..], true, MAX_DECODE_UNITS)
            .unwrap()
            .finished
    );
    assert!(decoder.feed(&[], true, 1).unwrap().finished);
    assert_eq!(decoder.feed(b"X", false, 1), Err(DecodeError::Finished));
    let mut decoder = Decoder::new(EncodingId::UTF8, 1 << 40);
    assert_eq!(decoder.feed(b"\xf0\x9f", false, 1).unwrap().units.len(), 0);
    let mut copy = decoder.checkpoint();
    let a = decoder.feed(b"\x98\x80", true, 1).unwrap();
    let b = copy.feed(b"\x98\x80", true, 1).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.units[0].source, (1 << 40)..(1 << 40) + 4);
    let mut overflow = Decoder::new(EncodingId::UTF8, u64::MAX);
    assert_eq!(
        overflow.feed(b"A", true, 1),
        Err(DecodeError::OffsetOverflow)
    );
    assert_eq!(overflow.offset(), u64::MAX);
    assert_eq!(overflow.feed(&[], false, 0), Err(DecodeError::OutputLimit));
}

#[test]
fn detection_prefers_utf32_bom_and_abstains_for_ambiguous_binary_and_legacy_data() {
    assert_eq!(detect(b"\xff\xfe", false).encoding, None);
    assert_eq!(detect(b"\xff\xfe\0", false).encoding, None);
    assert_eq!(
        detect(b"\xff\xfe", true).encoding,
        Some(EncodingId::UTF16LE)
    );
    assert_eq!(
        detect(b"\xff\xfe\0\0A\0\0\0", true).encoding,
        Some(EncodingId::UTF32LE)
    );
    assert_eq!(
        detect(b"\0\0\xfe\xff\0\0\0A", true).encoding,
        Some(EncodingId::UTF32BE)
    );
    assert_eq!(
        detect(b"ASCII", true).evidence,
        DetectionEvidence::AsciiCompatible
    );
    assert_eq!(detect(&[], true).evidence, DetectionEvidence::Unknown);
    assert_eq!(detect(&[0; 100], true).evidence, DetectionEvidence::Binary);
    assert_eq!(
        detect(b"MZHello world", true).evidence,
        DetectionEvidence::Binary
    );
    assert_eq!(detect(b"\xcf\xf0\xe8\xe2\xe5\xf2", true).encoding, None);
    assert!(detect(b"\xff\xfeA", true).malformed);
    assert!(!detect(b"\xff\xfeA", false).malformed);
    for id in [
        EncodingId::UTF16LE,
        EncodingId::UTF16BE,
        EncodingId::UTF32LE,
        EncodingId::UTF32BE,
    ] {
        let bytes = encode(id, "This is a sufficiently varied text sample.").unwrap();
        assert_eq!(detect(&bytes, true).encoding, Some(id));
    }
}

#[test]
fn scoped_detection_can_inspect_embedded_text_and_preserves_history() {
    let profile = resolve("windows-1250").unwrap();
    let source = encode(
        profile,
        &"Příliš žluťoučký kůň úpěl ďábelské ódy.\n".repeat(10),
    )
    .unwrap();
    let mut image = b"MZ\0\0".to_vec();
    image.extend_from_slice(&source);
    image.extend_from_slice(&[0; 128]);
    let mut document = Document::new(MemorySource::new(image.clone()));
    assert_eq!(
        document.auto_text_detection().unwrap().evidence,
        DetectionEvidence::Binary
    );

    let scope = FileRange {
        offset: FileOffset::new(4),
        len: source.len() as u64,
    };
    document
        .replace_literal(FileOffset::new(4), 1, b"J")
        .unwrap();
    assert!(document.undo().unwrap());
    let report = encoding::detect_range(&mut document, scope, 65_536).unwrap();
    assert_eq!(report.scope, scope);
    assert_eq!(report.sample, scope);
    assert!(report.complete);
    assert!(report.revision.matches(&document));
    assert_eq!(report.result.evidence, DetectionEvidence::StatisticalLegacy);
    assert_eq!(report.result.encoding, Some(profile));
    assert!(!document.is_dirty());
    let mut bytes = vec![0; image.len()];
    document.read_at(FileOffset::new(0), &mut bytes).unwrap();
    assert_eq!(bytes, image);
    assert!(document.redo().unwrap());
    assert!(!report.revision.matches(&document));
    assert!(document.is_dirty());

    let short = encoding::detect_range(&mut document, scope, 255).unwrap();
    assert_eq!(short.sample.len, 255);
    assert!(!short.complete);
    assert_eq!(short.result.evidence, DetectionEvidence::Unknown);
    assert!(matches!(
        encoding::detect_range(
            &mut document,
            FileRange {
                offset: scope.offset,
                len: u64::MAX
            },
            0
        ),
        Err(Error::OutOfBounds { .. })
    ));
}

#[test]
fn source_seek_retains_character_boundaries_and_resolves_generic_bom() {
    let bytes = b"A\x82\xa0B".to_vec();
    let id = resolve("windows-932").unwrap();
    let mut document = Document::new(MemorySource::new(bytes));
    let mut decoder = decoder_at(&mut document, id, 2).unwrap();
    let unit = decoder.feed(b"\xa0B", true, 1).unwrap().units.remove(0);
    assert_eq!(unit.source, 1..3);
    assert_eq!(unit.text.as_str(), "あ");
    let mut document = Document::new(MemorySource::new(b"\xff\xfe\0\0A\0\0\0".to_vec()));
    let mut decoder = decoder_at(&mut document, EncodingId::UTF32, 5).unwrap();
    assert_eq!(decoder.resolved_encoding(), EncodingId::UTF32LE);
    let unit = decoder.feed(b"\0\0\0", true, 1).unwrap().units.remove(0);
    assert_eq!(unit.source, 4..8);
    assert_eq!(unit.text.as_str(), "A");
    assert!(!document.is_dirty());
    assert_eq!(document.generation(), 0);
}

struct Sparse {
    at: u64,
    bytes: &'static [u8],
    fill: u8,
    read: Cell<usize>,
}

impl ByteSource for Sparse {
    fn len(&self) -> u64 {
        self.at + self.bytes.len() as u64 + 16
    }
    fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> io::Result<usize> {
        let count = output.len().min((self.len() - offset.get()) as usize);
        self.read.set(self.read.get() + count);
        for (index, byte) in output[..count].iter_mut().enumerate() {
            let position = offset.get() + index as u64;
            *byte = position
                .checked_sub(self.at)
                .and_then(|value| usize::try_from(value).ok())
                .and_then(|value| self.bytes.get(value))
                .copied()
                .unwrap_or(self.fill);
        }
        Ok(count)
    }
}

#[test]
fn cached_unicode_state_is_isolated_by_profile_and_rebuilt_after_bom_changes() {
    let cases = [
        (
            EncodingId::UTF16,
            EncodingId::UTF16LE,
            EncodingId::UTF16BE,
            b"\xff\xfeB\0".as_slice(),
            b"\xfe\xffB\0".as_slice(),
            "B",
            "䈀",
        ),
        (
            EncodingId::UTF32,
            EncodingId::UTF32LE,
            EncodingId::UTF32BE,
            b"\xff\xfe\0\0\0\x01\0\0".as_slice(),
            b"\0\0\xfe\xff\0\x01\0\0".as_slice(),
            "Ā",
            "𐀀",
        ),
    ];
    for (generic, little, big, initial, changed, little_text, big_text) in cases {
        let source = |bytes| Sparse {
            at: 0,
            bytes,
            fill: b'\0',
            read: Cell::new(0),
        };
        let width = initial.len() / 2;
        let mut document = Document::new(source(initial));
        let check = |document: &mut Document<Sparse>, profile, resolved, expected, reads| {
            document.source().read.set(0);
            let DecoderIndexProgress::Ready(mut decoder) =
                index_decoder_step(document, profile, width as u64, width, || false).unwrap()
            else {
                panic!("a bounded step must reach the end of the BOM");
            };
            assert_eq!(document.source().read.get(), reads);
            assert_eq!(decoder.resolved_encoding(), resolved);
            let units = decoder.feed(&initial[width..], false, 1).unwrap().units;
            assert_eq!(units[0].source, width as u64..initial.len() as u64);
            assert_eq!(units[0].text.as_str(), expected);
        };

        check(&mut document, generic, little, little_text, width);
        check(&mut document, generic, little, little_text, 0);
        check(&mut document, big, big, big_text, width);
        check(&mut document, generic, little, little_text, 0);

        document
            .overwrite(FileOffset::new(0), &changed[..width])
            .unwrap();
        check(&mut document, generic, big, big_text, width);
        check(&mut document, little, little, little_text, width);
        assert!(document.undo().unwrap());
        check(&mut document, generic, little, little_text, width);
        assert!(document.redo().unwrap());
        check(&mut document, generic, big, big_text, width);
        check(&mut document, generic, big, big_text, 0);

        document.rebase(source(initial));
        check(&mut document, generic, little, little_text, width);
        assert!(!document.is_dirty());
    }
}

#[test]
fn one_tebibyte_seek_is_bounded_cancellable_and_requires_honest_state() {
    let at = 1 << 40;
    let id = resolve("whatwg-iso-2022-jp").unwrap();
    let mut document = Document::new(Sparse {
        at,
        bytes: b"\x1b$B$\"\x1b(B",
        fill: b'A',
        read: Cell::new(0),
    });
    let mut decoder = decoder_at(&mut document, id, at + 4).unwrap();
    let unit = decoder
        .feed(b"\"", true, 2)
        .unwrap()
        .units
        .into_iter()
        .find(|unit| unit.status == DecodeStatus::Valid)
        .unwrap();
    assert_eq!(unit.source, at + 3..at + 5);
    assert_eq!(unit.text.as_str(), "あ");
    assert!(document.source().read.get() <= MAX_SEEK_BYTES);
    document.source().read.set(0);
    assert!(decoder_at(&mut document, id, at - 1).is_err());
    assert!(document.source().read.get() <= MAX_SEEK_BYTES);
    document.source().read.set(0);
    assert!(decoder_at_with_cancel(&mut document, id, at, || true).is_err());
    assert_eq!(document.source().read.get(), 0);
    let mut document = Document::new(Sparse {
        at,
        bytes: b" \x82\xa0",
        fill: b'A',
        read: Cell::new(0),
    });
    let mut decoder = decoder_at(&mut document, resolve("windows-932").unwrap(), at + 2).unwrap();
    let unit = decoder.feed(b"\xa0", true, 1).unwrap().units.remove(0);
    assert_eq!(unit.source, at + 1..at + 3);
    assert!(document.source().read.get() <= MAX_SEEK_BYTES);
}

struct JisRun {
    designation: u64,
    length: u64,
    read: Cell<usize>,
}

impl ByteSource for JisRun {
    fn len(&self) -> u64 {
        self.length
    }

    fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> io::Result<usize> {
        let start = offset.get();
        let count = (output.len() as u64).min(self.length - start) as usize;
        self.read.set(self.read.get() + count);
        for (index, byte) in output[..count].iter_mut().enumerate() {
            let at = start + index as u64;
            *byte = match at.checked_sub(self.designation) {
                None => b'A',
                Some(position @ 0..=2) => b"\x1b$B"[position as usize],
                Some(position) if position % 2 == 1 => b'$',
                Some(_) => b'"',
            };
        }
        Ok(count)
    }
}

#[test]
fn shared_decoder_checkpoint_keeps_exact_spans_beyond_the_cold_seek_window() {
    let designation = 1u64 << 40;
    let id = resolve("whatwg-iso-2022-jp").unwrap();
    let mut document = Document::new(JisRun {
        designation,
        length: designation + 3 * MAX_SEEK_BYTES as u64,
        read: Cell::new(0),
    });
    let nearby = designation + (MAX_SEEK_BYTES - 1) as u64;
    assert!(decoder_at(&mut document, id, nearby).is_ok());
    let following = nearby + 5;
    document.source().read.set(0);
    let mut cursor = decoder_at(&mut document, id, following).unwrap();
    assert_eq!(document.source().read.get(), 5);
    assert_eq!(cursor.offset(), following);
    let unit = cursor.feed(b"\"", false, 1).unwrap().units.remove(0);
    assert_eq!(unit.source, following - 1..following + 1);
    assert_eq!(unit.text.as_str(), "あ");
    document.source().read.set(0);
    assert_eq!(
        decoder_at(&mut document, id, following).unwrap().offset(),
        following
    );
    assert_eq!(document.source().read.get(), 0);

    let range = FileRange {
        offset: FileOffset::new(following + 1),
        len: 4,
    };
    let mut exported = Vec::new();
    let mut export =
        TextUtf8Decoder::from_document(StringEncoding::Native(id), range, &mut document).unwrap();
    assert_eq!(document.source().read.get(), 1);
    let mut bytes = [0; 4];
    document.read_at(range.offset, &mut bytes).unwrap();
    export.append(&bytes, &mut exported).unwrap();
    export.finish().unwrap();
    assert_eq!(exported, "ああ".as_bytes());
    assert_eq!(document.generation(), 0);
    assert!(!document.is_dirty());

    document
        .overwrite(FileOffset::new(designation), b"ABC")
        .unwrap();
    assert!(decoder_at(&mut document, id, following).is_err());
    assert!(document.undo().unwrap());
    assert!(decoder_at(&mut document, id, following).is_err());
    assert!(decoder_at(&mut document, id, nearby).is_ok());
    assert!(decoder_at(&mut document, id, following).is_ok());
    assert!(document.redo().unwrap());
    assert!(decoder_at(&mut document, id, following).is_err());
    assert!(document.undo().unwrap());
    assert!(decoder_at(&mut document, id, nearby).is_ok());
    assert!(decoder_at(&mut document, id, following).is_ok());

    document.rebase(JisRun {
        designation: 0,
        length: document.len(),
        read: Cell::new(0),
    });
    assert!(decoder_at(&mut document, id, following).is_err());
}

#[test]
fn far_iso_index_reuses_budgeted_work_and_cancellation_does_not_publish() {
    let id = resolve("whatwg-iso-2022-jp").unwrap();
    let mut document = Document::new(JisRun {
        designation: 0,
        length: 1 << 40,
        read: Cell::new(0),
    });
    let target = 160_000;
    assert!(matches!(
        index_decoder_step(&mut document, id, target, 10_000, || false),
        Ok(DecoderIndexProgress::Pending {
            indexed_until: 10_000
        })
    ));
    assert_eq!(document.source().read.get(), 10_000);

    document.source().read.set(0);
    let mut polls = 0;
    assert!(matches!(
        index_decoder_step(&mut document, id, target, 20_000, || {
            polls += 1;
            polls == 3
        }),
        Err(Error::Canceled(_))
    ));
    assert_eq!(document.source().read.get(), 4096);

    let mut previous = 10_000;
    let mut cursor = loop {
        document.source().read.set(0);
        match index_decoder_step(&mut document, id, target, 32_000, || false).unwrap() {
            DecoderIndexProgress::Pending { indexed_until } => {
                assert_eq!(indexed_until, previous + 32_000);
                assert_eq!(document.source().read.get(), 32_000);
                previous = indexed_until;
            }
            DecoderIndexProgress::Ready(cursor) => {
                assert_eq!(document.source().read.get() as u64, target - previous);
                break cursor;
            }
        }
    };
    let unit = cursor.feed(b"\"", false, 1).unwrap().units.remove(0);
    assert_eq!(unit.source, target - 1..target + 1);
    assert_eq!(unit.text.as_str(), "あ");
    document.source().read.set(0);
    assert!(decoder_at(&mut document, id, target).is_ok());
    assert_eq!(document.source().read.get(), 0);

    document.overwrite(FileOffset::new(0), b"ABC").unwrap();
    assert!(matches!(
        index_decoder_step(&mut document, id, target, 1, || false),
        Ok(DecoderIndexProgress::Pending { indexed_until: 1 })
    ));
}

#[test]
fn indexing_inside_consecutive_iso_escapes_keeps_each_source_range() {
    let id = resolve("whatwg-iso-2022-jp").unwrap();
    let source = b"\x1b$B\x1b(J\\\x1b(";
    let mut document = Document::new(MemorySource::new(source.to_vec()));
    assert!(matches!(
        index_decoder_step(&mut document, id, 4, 3, || false),
        Ok(DecoderIndexProgress::Pending { indexed_until: 3 })
    ));
    let DecoderIndexProgress::Ready(mut cursor) =
        index_decoder_step(&mut document, id, 4, 1, || false).unwrap()
    else {
        panic!("one byte remained to reach the second escape");
    };
    let units = cursor.feed(&source[4..], true, 8).unwrap().units;
    assert_eq!(
        units
            .iter()
            .map(|unit| (unit.source.clone(), unit.status))
            .collect::<Vec<_>>(),
        [
            (0..3, DecodeStatus::Malformed),
            (3..6, DecodeStatus::Control),
            (6..7, DecodeStatus::Valid),
            (7..8, DecodeStatus::Incomplete),
            (8..9, DecodeStatus::Valid),
        ],
    );
    assert_eq!(units[2].text.as_str(), "¥");
    assert_eq!(units[4].text.as_str(), "(");
}
