use hiewbie_core::encoding::{self, EncodingId};
use hiewbie_core::formats::FileRange;
use hiewbie_core::strings::{
    StringEncoding, StringProgress, StringRequest, StringScope, TextUtf8Decoder,
};
use hiewbie_core::{Document, Editor, FileOffset, MemorySource};

fn collect(
    bytes: Vec<u8>,
    id: EncodingId,
    range: Option<FileRange>,
    budget: usize,
) -> Vec<(u64, u64, String)> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), true);
    editor
        .start_strings(&StringRequest {
            encoding: StringEncoding::Native(id),
            scope: range.map_or(StringScope::File, StringScope::Range),
            ..StringRequest::default()
        })
        .unwrap();
    loop {
        if editor.step_strings(budget).unwrap() == StringProgress::Complete {
            break;
        }
    }
    assert!(!editor.document().is_dirty());
    assert_eq!(editor.document().generation(), 0);
    editor
        .strings()
        .unwrap()
        .hits()
        .iter()
        .map(|hit| (hit.range.offset.get(), hit.range.len, hit.preview.clone()))
        .collect()
}

#[test]
fn strings_keep_utf32_byte_spans_through_every_small_chunk_budget() {
    // Independent little-endian fixture: A, U+1F642, B, C, NUL, x, y.
    let bytes = vec![
        0x41, 0, 0, 0, 0x42, 0xf6, 1, 0, 0x42, 0, 0, 0, 0x43, 0, 0, 0, 0, 0, 0, 0, 0x78, 0, 0, 0,
        0x79, 0, 0, 0,
    ];
    for budget in 1..=9 {
        assert_eq!(
            collect(bytes.clone(), EncodingId::UTF32LE, None, budget),
            vec![(0, 16, "A🙂BC".into())]
        );
    }
}

#[test]
fn strings_and_export_share_exact_legacy_mapping_and_undefined_bytes() {
    let id = encoding::resolve("windows-1251").unwrap();
    let bytes = b"\xCF\xF0\xE8\xE2\xE5\xF2\0".to_vec();
    assert_eq!(
        collect(bytes.clone(), id, None, 1),
        vec![(0, 6, "Привет".into())]
    );
    let range = FileRange {
        offset: FileOffset::new(0),
        len: 6,
    };
    let mut document = Document::new(MemorySource::new(bytes));
    let mut decoder =
        TextUtf8Decoder::from_document(StringEncoding::Native(id), range, &mut document).unwrap();
    let mut output = Vec::new();
    decoder.append(b"\xCF\xF0\xE8", &mut output).unwrap();
    decoder.append(b"\xE2\xE5\xF2", &mut output).unwrap();
    decoder.finish().unwrap();
    assert_eq!(output, "Привет".as_bytes());
    assert!(!document.is_dirty());
}

#[test]
fn bom_aware_export_preserves_marker_and_rejects_split_character() {
    let bytes = [0xff, 0xfe, 0, 0, 0x41, 0, 0, 0, 0x42, 0xf6, 1, 0];
    let mut document = Document::new(MemorySource::new(bytes.to_vec()));
    let range = FileRange {
        offset: FileOffset::new(0),
        len: bytes.len() as u64,
    };
    let mut decoder = TextUtf8Decoder::from_document(
        StringEncoding::Native(EncodingId::UTF32),
        range,
        &mut document,
    )
    .unwrap();
    let mut output = Vec::new();
    for byte in bytes {
        decoder.append(&[byte], &mut output).unwrap();
    }
    decoder.finish().unwrap();
    assert_eq!(output, "\u{feff}A🙂".as_bytes());
    let range = FileRange {
        offset: FileOffset::new(9),
        len: 3,
    };
    let mut decoder = TextUtf8Decoder::from_document(
        StringEncoding::Native(EncodingId::UTF32),
        range,
        &mut document,
    )
    .unwrap();
    assert!(decoder.append(&bytes[9..], &mut Vec::new()).is_err());
}

#[test]
fn stateful_strings_and_export_reconstruct_a_selected_range() {
    let id = encoding::resolve("iso-2022-jp").unwrap();
    // JIS X 0208 hiragana A/I/U/E after an ASCII prefix and designation.
    let bytes = b"prefix\0\x1b$B$\x22$\x24$\x26$\x28\x1b(B\0".to_vec();
    let range = FileRange {
        offset: FileOffset::new(10),
        len: 8,
    };
    assert_eq!(
        collect(bytes.clone(), id, Some(range), 1),
        vec![(10, 8, "あいうえ".into())]
    );
    let mut document = Document::new(MemorySource::new(bytes.clone()));
    let mut decoder =
        TextUtf8Decoder::from_document(StringEncoding::Native(id), range, &mut document).unwrap();
    let mut output = Vec::new();
    for byte in &bytes[10..18] {
        decoder.append(&[*byte], &mut output).unwrap();
    }
    decoder.finish().unwrap();
    assert_eq!(output, "あいうえ".as_bytes());
}

#[test]
fn native_export_rejects_a_selection_inside_a_state_designation() {
    let id = encoding::resolve("iso-2022-jp").unwrap();
    let bytes = b"\x1b$B$\x22\x1b(B";
    let mut document = Document::new(MemorySource::new(bytes.to_vec()));
    let range = FileRange {
        offset: FileOffset::new(1),
        len: 2,
    };
    let mut decoder =
        TextUtf8Decoder::from_document(StringEncoding::Native(id), range, &mut document).unwrap();
    assert!(decoder.append(&bytes[1..3], &mut Vec::new()).is_err());
    assert!(!document.is_dirty());
}
