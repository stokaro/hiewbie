use super::*;
use crate::formats::VirtualAddress;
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

/// #1493: a pointer counts in the addresses that the view shows.
#[test]
fn a_pointer_leads_to_the_address_that_the_view_shows() {
    use crate::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};
    use crate::isa_images::{Header, elf};
    use crate::{CursorOffsetTarget, IntegerWidth, ViewMode};

    let raw = |len: usize, value: u32| {
        let mut bytes = vec![0x90; len];
        bytes[4..8].copy_from_slice(&value.to_le_bytes());
        bytes
    };
    let x86 = Header {
        machine: 3,
        wide: false,
        big: false,
        flags: 0,
    };
    for (bytes, base, source, value, target) in [
        // The address is also a place in the file, which it does not mean.
        (raw(0x200, 0x110), Some(0x100), 4, 0x110, 0x10),
        (
            raw(0x40, 0x0800_0010),
            Some(0x0800_0000),
            4,
            0x0800_0010,
            0x10,
        ),
        (elf(x86, &raw(0x20, 0x10110)), None, 0x104, 0x10110, 0x110),
        // Without a base a raw file has file offsets.
        (raw(0x40, 0x10), None, 4, 0x10, 0x10),
    ] {
        let mut editor = editor(bytes);
        if let Some(base) = base {
            let base = Command::SetRawBase(VirtualAddress::new(base));
            editor.dispatch(base).unwrap();
        }
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(target)))
            .unwrap();
        editor
            .dispatch(Command::SetAnnotationText {
                kind: TextAnnotation::Name,
                domain: AnnotationDomain::File,
                text: AnnotationText::new("Right").unwrap(),
                id: None,
            })
            .unwrap();
        let source = FileOffset::new(source);
        editor.dispatch(Command::Goto(source)).unwrap();
        let shown = editor.pointer_names(&[(source, value)]);
        let name = shown[0].as_ref().map(|name| name.text.as_str());
        assert_eq!(name, Some("Right"), "{value:X}");
        let follow = Command::FollowCursorOffset {
            source,
            target: CursorOffsetTarget::Absolute {
                width: IntegerWidth::Dword,
                mode: ViewMode::Code,
            },
        };
        editor.dispatch(follow).unwrap();
        assert_eq!(editor.cursor().get(), target, "{value:X}");

        // Beside file offsets the value is a file offset too, here behind the
        // end of the file. A raw file with a base has no such view.
        if editor.executable().is_some() {
            editor.dispatch(Command::Goto(source)).unwrap();
            editor.dispatch(Command::ToggleFileOffsets).unwrap();
            assert!(editor.dispatch(follow).is_err());
            assert_eq!(editor.cursor(), source);
        }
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
