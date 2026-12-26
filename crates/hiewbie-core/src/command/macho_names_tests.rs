//! The symbols of a Mach-O file as names in Decode.

use std::collections::BTreeSet;

use super::code_names::CodeNameSource;
use crate::macho_names::{self as fixture, BASE};
use crate::{Command, Document, Editor, FileOffset, MemorySource, ViewMode};

fn editor(image: Vec<u8>) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(image)), false);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::GotoEntry).unwrap();
    editor
}

/// The name of one byte and where it comes from.
fn name(editor: &mut Editor<MemorySource>, offset: usize) -> Option<(String, CodeNameSource)> {
    let offset = FileOffset::new(offset as u64);
    editor
        .names_at(&BTreeSet::from([offset]))
        .remove(&offset)
        .map(|name| (name.text, name.source))
}

#[test]
fn a_symbol_with_bytes_in_the_file_names_its_address() {
    let mut editor = editor(fixture::program());
    let symbol = |text: &str| Some((text.to_owned(), CodeNameSource::Symbol));
    let import = |text: &str| Some((text.to_owned(), CodeNameSource::ImportedSymbol));
    for (offset, expected) in [
        (fixture::START, symbol("_start")),
        // The record of the debugger at this address is no name.
        (fixture::ALPHA, symbol("_alpha")),
        // The first of two symbols, as in HIEW 8.63.
        (fixture::TWO, symbol("_two_first")),
        (fixture::LONG, symbol(fixture::LONG_FUNCTION)),
        (fixture::COUNTER, symbol("_gCounter")),
        (fixture::STUB, import("_ext_function")),
        (fixture::LAZY, import("_ext_function")),
        (fixture::GOT, import("dyld_stub_binder")),
        (fixture::ALPHA + 1, None),
        (fixture::HELPER, None),
        // Undefined symbols have the address 0.
        (0, None),
    ] {
        assert_eq!(name(&mut editor, offset), expected, "{offset:X}");
    }
}

#[test]
fn a_stub_has_no_name_of_its_own_row() {
    let mut editor = editor(fixture::program());
    for (offset, expected) in [
        (fixture::ALPHA, Some("_alpha")),
        (fixture::STUB, None),
        (fixture::HELPER, None),
    ] {
        editor
            .dispatch(Command::Goto(FileOffset::new(offset as u64)))
            .unwrap();
        let rows = editor.code_rows(1).unwrap();
        let names = editor.code_names(&rows);
        let shown = names.at_row(&rows[0]).map(|name| name.text.as_str());
        assert_eq!(shown, expected, "{offset:X}");
    }
}

/// A damaged table takes away the names that it holds, and no more.
#[test]
fn damaged_tables_keep_the_other_names() {
    let sound = fixture::program();
    let record = |index: usize| fixture::SYMBOLS + 16 * index;
    let change = |at: usize, bytes: &[u8]| {
        let mut image = sound.clone();
        image[at..at + bytes.len()].copy_from_slice(bytes);
        editor(image)
    };
    // The string index of `_alpha` is outside the string table.
    let mut image = change(record(9), &0x00ff_ffff_u32.to_le_bytes());
    assert_eq!(name(&mut image, fixture::ALPHA), None);
    assert!(name(&mut image, fixture::START).is_some());
    // `_alpha` names a section that the file does not have.
    let mut image = change(record(9) + 5, &[99]);
    assert_eq!(name(&mut image, fixture::ALPHA), None);
    // Its address is behind its section.
    let mut image = change(record(9) + 8, &(BASE + 0x9000).to_le_bytes());
    assert_eq!(name(&mut image, fixture::ALPHA), None);
    // The stub names a symbol that the table does not have, and then a local
    // one, which has no record.
    for index in [0x0100_0000_u32, 0x8000_0000] {
        let mut image = change(fixture::imports() + 4, &index.to_le_bytes());
        assert_eq!(name(&mut image, fixture::STUB), None, "{index:X}");
        assert!(name(&mut image, fixture::LAZY).is_some());
        assert!(name(&mut image, fixture::START).is_some());
    }
}

#[test]
fn an_edit_keeps_the_names_and_a_raw_file_has_none() {
    let mut editor = editor(fixture::program());
    assert!(name(&mut editor, fixture::START).is_some());
    editor.dispatch(Command::BeginEdit).unwrap();
    // A typed byte in the record of a symbol counts after the save.
    let record = fixture::SYMBOLS as u64 + 16 * 12;
    editor
        .dispatch(Command::Goto(FileOffset::new(record + 4)))
        .unwrap();
    editor.dispatch(Command::WriteByte(0)).unwrap();
    editor.code_rows(1).unwrap();
    for (offset, expected) in [(fixture::START, "_start"), (fixture::COUNTER, "_gCounter")] {
        let found = name(&mut editor, offset).map(|name| name.0);
        assert_eq!(found.as_deref(), Some(expected));
    }
    editor.dispatch(Command::DiscardEdit).unwrap();
    editor.code_rows(1).unwrap();
    assert!(name(&mut editor, fixture::COUNTER).is_some());
    editor.dispatch(Command::SetRaw(true)).unwrap();
    assert_eq!(name(&mut editor, fixture::START), None);
}

/// The assembler takes a name that a row shows, and gives the bytes of the row.
#[test]
fn a_shown_name_assembles_to_the_bytes_of_its_row() {
    let image = fixture::program();
    let mut editor = editor(image.clone());
    editor.dispatch(Command::BeginEdit).unwrap();
    for (offset, source, len) in [
        (0x470, "call _alpha", 5),
        (0x475, "call _beta_local", 5),
        (0x47a, "jmp _alpha", 5),
        (0x47f, "jz _alpha", 6),
        (0x485, "jmps _short_target", 2),
        (0x487, "call _two_first", 5),
        (0x496, "mov eax,[_gCounter]", 6),
        (0x4a2, "lea rax,[_alpha]", 7),
    ] {
        editor
            .dispatch(Command::Goto(FileOffset::new(offset)))
            .unwrap();
        let found = editor.assemble_at_cursor(source).unwrap();
        let bytes = &image[offset as usize..offset as usize + len];
        assert!(
            found.iter().any(|form| form == bytes),
            "{source}: {found:X?}"
        );
    }
    // A name of another file has a stub and a pointer, so it stands for no
    // address.
    assert!(editor.assemble_at_cursor("call _ext_function").is_err());
}
