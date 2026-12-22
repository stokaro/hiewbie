use super::*;
use crate::pe_directory_fixture as fixture;
use crate::{Command, Document, MemorySource};

fn editor(bytes: Vec<u8>) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.refresh_analysis();
    editor
}

/// Text and source for the targets, each read from a place outside the slots.
fn names(editor: &mut Editor<MemorySource>, values: &[u64]) -> Vec<Option<PointerName>> {
    let pointers: Vec<_> = values
        .iter()
        .map(|&value| (FileOffset::new(0x10), value))
        .collect();
    editor.pointer_names(&pointers)
}

#[test]
fn string_table_entries_are_named_at_their_length_and_first_character() {
    for machine in [0x14c, 0x8664] {
        let mut editor = editor(fixture::string_table_sample(machine));
        let base = editor.executable().unwrap().image_base.unwrap().get();
        let at = |file: u64| base + 0x1100 + file - 0x300;
        let string = |id, text: &str| {
            Some(PointerName {
                text: text.into(),
                source: PointerNameSource::ResourceString { id },
            })
        };
        let before = editor.cursor();
        let shown = names(
            &mut editor,
            &[at(0x500), at(0x502), at(0x54c), at(0x504), 0, u64::MAX],
        );
        assert_eq!(shown[0], string(0, "Alpha"));
        assert_eq!(shown[1], string(0, "Alpha"));
        assert_eq!(shown[2], string(1, "日本語"));
        // The middle of a string is no entry, and the next length word ends
        // no zero-terminated text.
        assert_eq!(shown[3..], [None, None, None]);
        assert_eq!(editor.cursor(), before);
        assert!(!editor.document().is_dirty());

        // Raw bytes have no string tables.
        editor.dispatch(Command::SetRaw(true)).unwrap();
        assert_eq!(names(&mut editor, &[0x500, at(0x500)]), [None, None]);
    }
}

#[test]
fn a_text_needs_four_printable_characters_and_a_zero_or_the_full_length() {
    let read = |bytes: &[u8]| text(bytes.iter().copied().map(u16::from));
    assert_eq!(read(b"abcd\0"), Some("abcd".into()));
    assert_eq!(read(b"a\tb\r\n\0rest"), Some("a\tb\r\n".into()));
    for bytes in [
        &b"abc\0"[..],
        b"\0abcd",
        b"abcd",
        b"ab\x01cd\0",
        b"ab\xe9cd\0",
    ] {
        assert_eq!(read(bytes), None, "{bytes:?}");
    }
    let long = [b'x'; TEXT_CHARACTERS];
    assert_eq!(read(&long).map(|text| text.len()), Some(TEXT_CHARACTERS));
    assert_eq!(read(&long[1..]), None);
    assert_eq!(text("Wide\0".encode_utf16()), Some("Wide".into()));
    assert_eq!(text([0x57, 0x3a9, 0x57, 0x57, 0x57, 0].into_iter()), None);
}

#[test]
fn a_text_at_the_end_of_the_file_reads_only_its_bytes() {
    let mut bytes = fixture::string_table_sample(0x14c);
    // The section with the strings becomes the end of the file.
    let regions = editor(bytes.clone()).executable().unwrap().regions.clone();
    let region = regions
        .iter()
        .find(|region| region.file.contains(FileOffset::new(0x500)))
        .unwrap();
    let end = region.file.offset.get() + region.file.len;
    bytes.truncate(end as usize);
    bytes[end as usize - 6..].copy_from_slice(b"Close\0");
    let mut editor = editor(bytes);
    let address = editor
        .analysis
        .address_at(FileOffset::new(end - 6))
        .unwrap();
    assert!(address.1);
    let shown = names(&mut editor, &[address.0.get()]);
    assert_eq!(
        shown,
        [Some(PointerName {
            text: "Close".into(),
            source: PointerNameSource::Text { wide: false },
        })]
    );
}
