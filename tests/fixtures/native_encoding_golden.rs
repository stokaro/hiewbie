//! Hand-authored encoding answers shared by native and WebAssembly tests.

use hiewbie_core::encoding::{CodecBackend, DecodeStatus, Decoder, EncodingId, encode, profiles};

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
