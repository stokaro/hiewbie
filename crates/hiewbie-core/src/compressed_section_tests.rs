use crate::formats::compressed::{LogicalOffset, MAX_COMPRESSED_SECTION_OUTPUT};
use crate::{ByteSource, Command, Document, Editor, FileOffset, MemorySource};

#[path = "../../../tests/fixtures/elf_compression.rs"]
mod fixture;

use fixture::{DATA, Encoding, elf, header_len, put, section};
use std::cell::Cell;

fn editor(bytes: Vec<u8>) -> Editor<MemorySource> {
    Editor::new(Document::new(MemorySource::new(bytes)), false)
}

fn decoded<S: ByteSource>(
    editor: &mut Editor<S>,
    index: usize,
) -> Result<crate::formats::compressed::DecodedSection, crate::formats::FormatError> {
    editor.refresh_analysis();
    let image = editor.executable().unwrap();
    let reference = image.compressed_section_ref(index).unwrap();
    let mut job = editor.start_compressed_section(reference)?;
    loop {
        if let Some(view) = editor.step_compressed_section(&mut job)? {
            return Ok(view);
        }
    }
}

#[test]
fn all_compression_encodings_keep_exact_provenance_in_both_classes_and_orders() {
    for bits in [32, 64] {
        for big in [false, true] {
            for encoding in [Encoding::Zlib, Encoding::Zstd, Encoding::Gnu] {
                let original = elf(bits, big, encoding, true);
                let mut editor = editor(original.clone());
                let view = decoded(&mut editor, 1).unwrap();
                let source = view.source();
                assert_eq!(source.section_header.offset.get(), section(bits, 1) as u64);
                assert_eq!(source.compression_header.offset.get(), DATA as u64);
                assert_eq!(
                    source.payload.offset.get(),
                    (DATA + header_len(bits, encoding)) as u64
                );
                assert_eq!(
                    view.read(LogicalOffset::new(0), view.len()).unwrap(),
                    fixture::BYTES
                );
                assert!(view.read(LogicalOffset::new(u64::MAX), 1).is_none());
                let image = editor.executable().unwrap();
                let (index, relocation) = image
                    .records
                    .iter()
                    .enumerate()
                    .find(|(_, record)| record.name == "Relocation[5:0]")
                    .expect("decoded relocation");
                assert!(relocation.target.is_none());
                assert_eq!(relocation.record.offset.get(), fixture::REL as u64);
                assert_eq!(image.logical_record(index).unwrap().section, 5);
                assert_eq!(image.logical_target(index).unwrap().section, 1);
                assert_eq!(image.logical_target(index).unwrap().offset.get(), 8);
                assert!(relocation.detail.contains(if big {
                    "raw=0x11223344"
                } else {
                    "raw=0x44332211"
                }));
                let (index, dependency) = image
                    .records
                    .iter()
                    .enumerate()
                    .find(|(_, record)| record.name == "Relocation[5:0].Symbol")
                    .unwrap();
                assert!(dependency.detail.contains("sample"));
                assert_eq!(image.logical_target(index).unwrap().section, 4);
                let raw_ref = image.structure_ref(index).unwrap();
                assert!(editor.dispatch(Command::GotoStructure(raw_ref)).is_err());
                editor
                    .dispatch(Command::GotoStructureRecord(raw_ref))
                    .unwrap();
                assert_eq!(editor.cursor().get(), fixture::REL as u64);
                editor.refresh_symbols();
                let table = editor.symbols().unwrap();
                assert_eq!(table.entries.len(), 1, "{:?}", table.notes);
                assert_eq!(table.entries[0].name, "sample");
                assert_eq!(table.logical_record(0).unwrap().section, 4);
                assert_eq!(table.logical_target(0).unwrap().section, 1);
                assert!(matches!(
                    table.entries[0].target,
                    crate::symbols::SymbolTarget::Unavailable
                ));
                assert!(!editor.document().is_dirty());
            }
        }
    }
}

#[test]
fn stale_decode_cannot_publish_through_edits_or_forced_raw_interpretation() {
    let mut editor = editor(elf(64, false, Encoding::Zstd, false));
    editor.refresh_analysis();
    let reference = editor
        .executable()
        .unwrap()
        .compressed_section_ref(1)
        .unwrap();
    let mut job = editor.start_compressed_section(reference).unwrap();
    assert!(editor.step_compressed_section(&mut job).unwrap().is_none());
    editor
        .document_mut()
        .overwrite(FileOffset::new(0x100), &[1])
        .unwrap();
    assert!(editor.step_compressed_section(&mut job).is_err());
    assert!(editor.start_compressed_section(reference).is_err());
    let view = decoded(&mut editor, 1).unwrap();
    assert!(view.is_current(editor.document().generation(), editor.executable().unwrap()));
    editor.dispatch(Command::SetRaw(true)).unwrap();
    assert!(editor.executable().is_none());
}

#[test]
fn malformed_compressed_payloads_do_not_hide_raw_structures() {
    for encoding in [Encoding::Zlib, Encoding::Zstd] {
        let original = elf(64, false, encoding, false);
        let payload = DATA + 24;
        let size_at = section(64, 1) + 32;
        let payload_len = if matches!(encoding, Encoding::Zlib) {
            fixture::zlib(fixture::BYTES).len()
        } else {
            fixture::zstd(fixture::BYTES).len()
        };
        for (change, expected) in [
            (0, "trailing or concatenated"),
            (1, "truncated"),
            (2, "output bytes"),
            (3, "size"),
        ] {
            let mut bytes = original.clone();
            match change {
                0 => put(&mut bytes, size_at, 8, (24 + payload_len + 1) as u64, false),
                1 => put(&mut bytes, size_at, 8, (24 + payload_len - 1) as u64, false),
                2 => put(
                    &mut bytes,
                    DATA + 8,
                    8,
                    MAX_COMPRESSED_SECTION_OUTPUT as u64 + 1,
                    false,
                ),
                3 => put(
                    &mut bytes,
                    DATA + 8,
                    8,
                    fixture::BYTES.len() as u64 + 1,
                    false,
                ),
                _ => unreachable!(),
            }
            let mut editor = editor(bytes);
            let error = decoded(&mut editor, 1).unwrap_err().to_string();
            assert!(error.contains(expected), "{payload:X} {error}");
            assert!(
                editor
                    .executable()
                    .unwrap()
                    .records
                    .iter()
                    .any(|row| row.name == "Section[1].Compressed" && row.target.is_some())
            );
            assert!(!editor.document().is_dirty());
        }
    }
}

#[test]
fn compression_nobits_and_linked_allocated_sections_cannot_start_a_job() {
    for (file_type, section_type) in [(1, 8), (2, 1), (3, 1)] {
        let mut bytes = elf(64, false, Encoding::Zlib, false);
        put(&mut bytes, 16, 2, file_type, false);
        put(&mut bytes, section(64, 1) + 4, 4, section_type, false);
        let mut editor = editor(bytes);
        editor.refresh_analysis();
        let image = editor.executable().unwrap();
        assert!(image.compressed_section_ref(1).is_none());
        assert!(image.records.iter().any(|row| row.name == "Section[1]"));
    }
}

#[test]
fn sparse_compressed_payload_beyond_four_gib_has_bounded_reads_and_short_read_errors() {
    const HIGH: u64 = 1 << 32;
    struct Sparse<'a> {
        original: Vec<u8>,
        bytes_read: &'a Cell<usize>,
        short: bool,
    }
    impl ByteSource for Sparse<'_> {
        fn len(&self) -> u64 {
            HIGH + self.original.len() as u64
        }

        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
            self.bytes_read.set(self.bytes_read.get() + out.len());
            let at = offset.get();
            if self.short && at == HIGH + DATA as u64 + 24 {
                return Ok(0);
            }
            let source = if at >= HIGH { at - HIGH } else { at };
            let start = source as usize;
            let count = out.len().min(self.original.len().saturating_sub(start));
            out[..count].copy_from_slice(&self.original[start..start + count]);
            Ok(count)
        }
    }
    for short in [false, true] {
        let mut bytes = elf(64, false, Encoding::Zlib, false);
        put(
            &mut bytes,
            section(64, 1) + 24,
            8,
            HIGH + DATA as u64,
            false,
        );
        let bytes_read = Cell::new(0);
        let source = Sparse {
            original: bytes,
            bytes_read: &bytes_read,
            short,
        };
        let mut editor = Editor::new(Document::new(source), false);
        let result = decoded(&mut editor, 1);
        if short {
            assert!(result.is_err());
            assert!(editor.executable().is_some());
        } else {
            let view = result.unwrap();
            assert_eq!(
                view.read(LogicalOffset::new(0), fixture::BYTES.len())
                    .unwrap(),
                fixture::BYTES
            );
            assert_eq!(view.source().payload.offset.get(), HIGH + DATA as u64 + 24);
        }
        assert!(bytes_read.get() < 4096, "{}", bytes_read.get());
    }
}

fn from_hex(bytes: &str) -> Vec<u8> {
    let (pairs, _) = bytes.as_bytes().as_chunks::<2>();
    pairs
        .iter()
        .map(|byte| u8::from_str_radix(std::str::from_utf8(byte).unwrap(), 16).unwrap())
        .collect()
}

fn with_payload(encoding: Encoding, size: u64, payload: &[u8]) -> Vec<u8> {
    const AT: usize = 0x900;
    let mut bytes = elf(64, false, encoding, false);
    bytes.resize(AT + 24 + payload.len(), 0);
    let header = section(64, 1);
    put(&mut bytes, header + 24, 8, AT as u64, false);
    put(
        &mut bytes,
        header + 32,
        8,
        (24 + payload.len()) as u64,
        false,
    );
    put(
        &mut bytes,
        AT,
        4,
        if matches!(encoding, Encoding::Zlib) {
            1
        } else {
            2
        },
        false,
    );
    put(&mut bytes, AT + 8, 8, size, false);
    put(&mut bytes, AT + 16, 8, 1, false);
    bytes[AT + 24..].copy_from_slice(payload);
    bytes
}

#[test]
fn independent_compressors_and_checksums_require_single_complete_streams() {
    // Python zlib 1.2.12 and Zstandard CLI 1.6.0 --check produced these frames
    // from sixteen copies of the literal below.
    let expected = b"hiewbie bounded section payload\n".repeat(16);
    for (encoding, hex) in [
        (
            Encoding::Zlib,
            "789ccbc84c2d4fca4c5548ca2fcd4b494d51284e4d2ec9cccf532848acccc94f4ce1ca18951fd6f20029dfc071",
        ),
        (
            Encoding::Zstd,
            "28b52ffd04584d010004026869657762696520626f756e6465642073656374696f6e207061796c6f61640a0100e81eaa7a0281c06a12",
        ),
    ] {
        let payload = from_hex(hex);
        let mut source = editor(with_payload(encoding, expected.len() as u64, &payload));
        let view = decoded(&mut source, 1).unwrap();
        assert_eq!(
            view.read(LogicalOffset::new(0), expected.len()).unwrap(),
            expected
        );
        let mut bad = payload.clone();
        *bad.last_mut().unwrap() ^= 1;
        let mut corrupt = editor(with_payload(encoding, expected.len() as u64, &bad));
        assert!(
            decoded(&mut corrupt, 1)
                .unwrap_err()
                .to_string()
                .contains("checksum")
        );
        let mut concatenated = editor(with_payload(
            encoding,
            expected.len() as u64,
            &payload.repeat(2),
        ));
        assert!(
            decoded(&mut concatenated, 1)
                .unwrap_err()
                .to_string()
                .contains("concatenated")
        );
    }
}

#[test]
fn decoder_bounds_expansion_windows_and_zero_output_work() {
    let bomb = from_hex(concat!(
        "789cedc13101000000c2a0da8bef610da",
        "000000000000000000000000000000000000000000000000000000000000000000000",
        "000000000000000000000000000000000000000000000000000000000000000000000",
        "000000000000000000000000000000000000000000000000000000000000000000000",
        "000000000000000000000000000000000000000000000000000000000000000000",
        "6eda160e11"
    ));
    let mut expansion = editor(with_payload(Encoding::Zlib, 20, &bomb));
    assert!(
        decoded(&mut expansion, 1)
            .unwrap_err()
            .to_string()
            .contains("expands beyond")
    );

    // RFC 8878 window descriptor 0x70 requests a 16 MiB window. No block read
    // is needed to reject it, despite the small expected output.
    let frame = [0x28, 0xb5, 0x2f, 0xfd, 0x00, 0x70, 1, 0, 0];
    let mut window = editor(with_payload(Encoding::Zstd, 0, &frame));
    assert!(
        decoded(&mut window, 1)
            .unwrap_err()
            .to_string()
            .contains("frame window")
    );

    let mut many = vec![0x28, 0xb5, 0x2f, 0xfd, 0x20, 0];
    many.resize(many.len() + 17_000 * 3, 0);
    many.extend_from_slice(&[1, 0, 0]);
    let mut work = editor(with_payload(Encoding::Zstd, 0, &many));
    assert!(
        decoded(&mut work, 1)
            .unwrap_err()
            .to_string()
            .contains("decode steps")
    );
}
