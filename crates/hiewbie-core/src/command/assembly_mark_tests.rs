//! `$` and `$1` to `$8` in assembly input, and the instruction search with
//! operands that count from the instruction.

use super::{edit, hex, pe, raw};
use crate::assembly::AssemblyError;
use crate::instructions::DecodeMode;
use crate::{
    BookmarkCommand, BookmarkViewport, Command, Document, Editor, Error, FileOffset,
    InstructionSearchPart, InstructionSearchStep, MemorySource, SearchProgress, ViewMode,
    macho_fixtures,
};

fn go(editor: &mut Editor<MemorySource>, offset: u64) {
    editor
        .dispatch(Command::Goto(FileOffset::new(offset)))
        .unwrap();
}

/// Store the places in the first free slots of the view, and return to the
/// first one.
fn store(editor: &mut Editor<MemorySource>, places: &[u64]) {
    let back = editor.cursor();
    if editor.is_editing() {
        editor.dispatch(Command::DiscardEdit).unwrap();
    }
    for &place in places {
        go(editor, place);
        let bookmark = BookmarkCommand::Store(BookmarkViewport::default());
        editor.dispatch(Command::Bookmark(bookmark)).unwrap();
    }
    go(editor, back.get());
}

fn encodings(editor: &mut Editor<MemorySource>, source: &str) -> Vec<String> {
    let encodings = editor.assemble_at_cursor(source).unwrap();
    encodings.iter().map(|bytes| hex(bytes)).collect()
}

fn refusal(editor: &mut Editor<MemorySource>, source: &str) -> String {
    match editor.assemble_at_cursor(source) {
        Err(Error::Assembly(error)) => error.to_string(),
        other => panic!("{source}: {other:?}"),
    }
}

/// The places and lengths that a search from the start of the file finds.
fn found(
    editor: &mut Editor<MemorySource>,
    source: &str,
    candidate: usize,
    mode: DecodeMode,
) -> Vec<(u64, u64)> {
    let part = InstructionSearchPart {
        source: source.into(),
        candidate,
    };
    let request = editor
        .instruction_search_request(&[part], mode, InstructionSearchStep::Byte)
        .unwrap();
    editor.start_search_at(request, FileOffset::new(0));
    let mut found = Vec::new();
    loop {
        match editor.step_search(4096).unwrap() {
            Some(SearchProgress::Found(at)) => {
                found.push((at.get(), editor.last_search_match().unwrap().len));
                editor.repeat_search();
            }
            Some(SearchProgress::Pending { .. }) => {}
            _ => return found,
        }
    }
}

#[test]
fn a_bookmark_number_is_its_address_in_raw_code() {
    use DecodeMode::*;
    for (mode, base, source, expected) in [
        (X86_16, 0x100, "jmps $1", "EB3E"),
        (X86_16, 0x100, "mov ax,$1", "B84001"),
        (X86_32, 0x40_1000, "call $1", "E83B000000"),
        (X86_32, 0x40_1000, "mov eax,[$1]", "A140104000"),
        (X86_32, 0x40_1000, "mov eax,$1+4", "B844104000"),
        // The distance between two bookmarks.
        (X86_32, 0x40_1000, "mov ecx,$2-$1", "B920000000"),
        (X86_64, 0x1_4000_1000, "lea rcx,[$1]", "488D0D39000000"),
        (X86_64, 0x1_4000_1000, "jmp $2-10", "E94B000000"),
        (Aarch64, 0x1_4000_1000, "b $1", "10000014"),
        (Aarch64, 0x1_4000_1000, "adr x0, $2", "00030010"),
        (Arm, 0x8000, "b $1", "0E0000EA"),
        (Thumb, 0x8000, "b $1", "1EE0"),
    ] {
        let mut editor = raw(&[0; 0x100], mode, base);
        store(&mut editor, &[0x40, 0x60]);
        assert!(
            encodings(&mut editor, source).contains(&expected.to_owned()),
            "{mode:?} {source}: {:?}",
            encodings(&mut editor, source)
        );
    }
}

#[test]
fn a_bookmark_number_is_a_virtual_address_and_not_a_file_offset() {
    for (wide, expected) in [(false, "A130104000"), (true, "8B052A000000")] {
        let mut editor = edit(pe(wide, &[0x90; 16]));
        // File offset 230h is RVA 1030h.
        store(&mut editor, &[0x230]);
        editor.dispatch(Command::BeginEdit).unwrap();
        assert_eq!(encodings(&mut editor, "jmp $1")[0], "E92B000000");
        assert_eq!(encodings(&mut editor, "mov eax,[$1]")[0], expected);
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn a_bookmark_without_an_address_is_refused_with_its_number() {
    let mut editor = edit(pe(false, &[0x90; 16]));
    assert_eq!(refusal(&mut editor, "jmp $1"), "Bookmark 1 is empty");
    store(&mut editor, &[0x230, 0xfff]);
    assert_eq!(refusal(&mut editor, "jmp $3"), "Bookmark 3 is empty");
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    assert_eq!(refusal(&mut editor, "jmp $1"), "Bookmark 1 is empty");
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let delete = Command::Bookmark(BookmarkCommand::Delete);
    editor.dispatch(delete).unwrap();
    assert_eq!(refusal(&mut editor, "jmp $2"), "Bookmark 2 is empty");
    // Other numbers are names.
    for name in ["$0", "$9", "$10", "$1x"] {
        assert!(matches!(
            editor.assemble_at_cursor(&format!("jmp {name}")),
            Err(Error::Assembly(AssemblyError::UnresolvedSymbol(found))) if found == name
        ));
    }
    assert!(!editor.document().is_dirty());

    // Bytes behind the sections have no address.
    let mut image = pe(false, &[0x90; 16]);
    image.extend([0; 0x40]);
    let mut editor = edit(image);
    store(&mut editor, &[0x1010]);
    assert_eq!(refusal(&mut editor, "jmp $1"), "Bookmark 1 has no address");
}

#[test]
fn a_saved_bookmark_waits_for_the_save_of_an_insertion() {
    let mut editor = raw(&[0x90; 0x40], DecodeMode::X86_32, 0x1000);
    store(&mut editor, &[0x20]);
    editor.set_bookmark_persistence(true);
    assert_eq!(encodings(&mut editor, "jmps $1"), ["EB1E"]);
    let insert = Command::InsertFill { length: 1, byte: 0 };
    editor.dispatch(insert).unwrap();
    assert_eq!(
        refusal(&mut editor, "jmps $1"),
        "Bookmark 1 has no address before you save the file"
    );
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(encodings(&mut editor, "jmps $1"), ["EB1E"]);
}

#[test]
fn a_bookmark_of_another_member_is_refused() {
    let member = macho_fixtures::object(0x0100_0007, false, &[]);
    let mut bytes = vec![0; 0x4000 + 2 * member.len().next_multiple_of(0x4000)];
    let starts = [0x4000, 0x4000 + member.len().next_multiple_of(0x4000)];
    bytes[..8].copy_from_slice(&[0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 2]);
    for (index, start) in starts.into_iter().enumerate() {
        let subtype = u32::from_le_bytes(member[8..12].try_into().unwrap());
        let entry = [0x0100_0007, subtype, start as u32, member.len() as u32, 14];
        for (field, value) in entry.into_iter().enumerate() {
            let at = 8 + index * 20 + field * 4;
            bytes[at..at + 4].copy_from_slice(&u32::to_be_bytes(value));
        }
        bytes[start..start + member.len()].copy_from_slice(&member);
    }
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::SelectSlice(0)).unwrap();
    let code = |index: usize| (starts[index] + macho_fixtures::CONTENT) as u64;
    go(&mut editor, code(0));
    store(&mut editor, &[code(0) + 0x10]);
    assert_eq!(encodings(&mut editor, "jmps $1"), ["EB0E"]);
    editor.dispatch(Command::SelectSlice(1)).unwrap();
    go(&mut editor, code(1));
    assert_eq!(
        refusal(&mut editor, "jmps $1"),
        "Bookmark 1 is in another part of the file"
    );
}

#[test]
fn a_symbol_with_the_spelling_of_a_mark_needs_the_at_sign() {
    let mut bytes = macho_fixtures::object(0x0100_0007, false, &[]);
    let name = b"_target\0";
    let at = bytes
        .windows(name.len())
        .position(|found| found == name)
        .unwrap();
    bytes[at..at + 3].copy_from_slice(b"$1\0");
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let code = macho_fixtures::CONTENT as u64;
    go(&mut editor, code);
    let symbol = encodings(&mut editor, "jmp @$1");
    assert_eq!(refusal(&mut editor, "jmp $1"), "Bookmark 1 is empty");
    store(&mut editor, &[code + 0x10]);
    assert_eq!(encodings(&mut editor, "jmp $1"), ["E90B000000"]);
    assert_eq!(encodings(&mut editor, "jmp @$1"), symbol);
    assert_ne!(symbol, ["E90B000000"]);
}

#[test]
fn a_search_finds_every_instruction_that_uses_a_bookmark() {
    let mode = DecodeMode::X86_32;
    let mut editor = raw(&[0x90; 0x60], mode, 0x40_1000);
    let calls = [0x03_u64, 0x20, 0x31];
    editor.dispatch(Command::DiscardEdit).unwrap();
    let mut bytes = vec![0x90; 0x60];
    for at in calls {
        go(&mut editor, at);
        let call = &editor.assemble_at_cursor("call 401050").unwrap()[0];
        bytes[at as usize..at as usize + 5].copy_from_slice(call);
    }
    let mut editor = raw(&bytes, mode, 0x40_1000);
    store(&mut editor, &[0x50]);
    assert_eq!(
        found(&mut editor, "call $1", 0, mode),
        calls.map(|at| (at, 5))
    );
}

#[test]
fn a_search_uses_the_encodings_of_the_list_and_counts_from_rip() {
    let mode = DecodeMode::X86_64;
    for (source, len) in [
        ("mov eax,[1040]", 6),
        ("lea rcx,[1040]", 7),
        ("mov d,[1040],5", 10),
        // The predicate byte is behind the distance.
        ("cmpeqss xmm0,[1040]", 9),
        ("jmp [1040]", 6),
    ] {
        let mut bytes = vec![0x90; 0x80];
        let mut empty = raw(&bytes, mode, 0x1000);
        empty.dispatch(Command::DiscardEdit).unwrap();
        for at in [0x03, 0x25, 0x51_usize] {
            go(&mut empty, at as u64);
            let encoding = empty.assemble_at_cursor(source).unwrap().remove(0);
            assert_eq!(encoding.len(), len, "{source}");
            bytes[at..at + len].copy_from_slice(&encoding);
        }
        go(&mut empty, 0);
        let listed = empty.assemble_search_instruction(source, mode).unwrap();
        let absolute = &listed[1];
        bytes[0x70..0x70 + absolute.len()].copy_from_slice(absolute);
        let mut editor = raw(&bytes, mode, 0x1000);
        let len = len as u64;
        assert_eq!(
            found(&mut editor, source, 0, mode),
            [(0x03, len), (0x25, len), (0x51, len)],
            "{source}"
        );
        assert_eq!(
            found(&mut editor, source, 1, mode),
            [(0x70, absolute.len() as u64)],
            "{source}"
        );
    }
}

#[test]
fn a_search_takes_the_address_of_each_instruction_for_the_dollar_sign() {
    use DecodeMode::*;
    for (mode, source, code, expected) in [
        (X86_16, "jmps $", "90EBFE9090EBFE", vec![(1, 2), (5, 2)]),
        (X86_32, "jmps $", "90EBFE9090EBFE", vec![(1, 2), (5, 2)]),
        (X86_64, "jmps $", "90EBFE9090EBFE", vec![(1, 2), (5, 2)]),
        // The usual way to read EIP.
        (X86_32, "call $+5", "9090E80000000058", vec![(2, 5)]),
        (
            X86_64,
            "mov eax,[$+10]",
            "908B050A000000908B050A000000",
            vec![(1, 6), (8, 6)],
        ),
        (
            Aarch64,
            "b $",
            "1F2003D50000001400000014",
            vec![(4, 4), (8, 4)],
        ),
        (Arm, "b $", "00F020E3FEFFFFEAFEFFFFEA", vec![(4, 4), (8, 4)]),
    ] {
        let bytes: Vec<u8> = (0..code.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&code[at..at + 2], 16).unwrap())
            .collect();
        for base in [0, 0x1_0000] {
            let mut editor = raw(&bytes, mode, base);
            assert_eq!(
                found(&mut editor, source, 0, mode),
                expected,
                "{mode:?} {base:X} {source}"
            );
        }
    }
    // These bytes are different at every address.
    let mut editor = raw(&[0x90; 16], X86_32, 0x1000);
    let part = InstructionSearchPart {
        source: "mov eax,$".into(),
        candidate: 0,
    };
    let error = editor
        .instruction_search_request(&[part], X86_32, InstructionSearchStep::Command)
        .err()
        .unwrap();
    assert_eq!(
        error.to_string(),
        "Search takes $ only as a distance from it"
    );
}
