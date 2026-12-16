//! Review and commit the same relative instruction at two real file positions.
//! Expected encodings come from the independent Clang integrated assembler.

use hiewbie_core::{
    AssemblyPadding, AssemblySpan, Command, Document, Editor, FileOffset, MemorySource, ViewMode,
    formats::VirtualAddress, instructions::DecodeMode,
};

#[path = "aarch64_images.rs"]
mod aarch64_images;

fn image(mode: DecodeMode, big: bool) -> Vec<u8> {
    let mut image = aarch64_images::arm64_elf(big);
    if mode.is_x86() {
        image[18..20].copy_from_slice(&62u16.to_le_bytes());
        // A two-byte NOP lets a short jump fit the default span in each mode.
        image[0x100..0x106].copy_from_slice(&[0x66, 0x90, 0xcc, 0xcc, 0x66, 0x90]);
    }
    // Keep the ELF entry and PT_LOAD addresses 0x20 above the raw PCs.
    let entry = if big {
        0x1120u64.to_be_bytes()
    } else {
        0x1120u64.to_le_bytes()
    };
    for at in [24, 80, 88] {
        image[at..at + 8].copy_from_slice(&entry);
    }
    image
}

fn assert_bytes(editor: &mut Editor<MemorySource>, expected: &[u8]) {
    let mut actual = vec![0; expected.len()];
    assert_eq!(editor.document().len(), expected.len() as u64);
    assert_eq!(
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut actual)
            .unwrap(),
        expected.len()
    );
    assert_eq!(actual, expected);
}

pub fn check() -> usize {
    let mut cases = 0;
    for (mode, big) in [
        (DecodeMode::X86_16, false),
        (DecodeMode::X86_32, false),
        (DecodeMode::X86_64, false),
        (DecodeMode::Aarch64, false),
        (DecodeMode::Aarch64, true),
    ] {
        let original = image(mode, big);
        // A fixed target at 1138 and sources at 1100, 1104, 1120, 1124.
        for (raw, offset, pc, short, word) in [
            (true, 0x100, 0x1100, [0xeb, 0x36], [14, 0, 0, 0x14]),
            (true, 0x104, 0x1104, [0xeb, 0x32], [13, 0, 0, 0x14]),
            (false, 0x100, 0x1120, [0xeb, 0x16], [6, 0, 0, 0x14]),
            (false, 0x104, 0x1124, [0xeb, 0x12], [5, 0, 0, 0x14]),
        ] {
            let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), false);
            if raw {
                editor.dispatch(Command::SetRaw(true)).unwrap();
                editor
                    .dispatch(Command::SetRawBase(VirtualAddress::new(0x1000)))
                    .unwrap();
            }
            if raw || mode.is_x86() {
                editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
            }
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            let at = FileOffset::new(offset);
            editor.dispatch(Command::Goto(at)).unwrap();
            editor.dispatch(Command::BeginEdit).unwrap();
            let (source, expected) = if mode.is_x86() {
                ("jmps 1138", short.as_slice())
            } else {
                ("b 1138", word.as_slice())
            };
            assert_eq!(editor.assembly_site().unwrap().0, mode);
            let preview = editor
                .preview_assembly_patch(
                    source,
                    0,
                    AssemblySpan::CurrentInstruction,
                    AssemblyPadding::Preserve,
                )
                .unwrap();
            assert_eq!(preview.address(), VirtualAddress::new(pc));
            assert_eq!(preview.range().offset, at);
            assert_eq!(preview.range().len, expected.len() as u64);
            let span = offset as usize..offset as usize + expected.len();
            assert_eq!(preview.original(), &original[span.clone()]);
            assert_eq!(preview.replacement(), expected);
            assert_eq!(editor.cursor(), at);
            assert_eq!(editor.document().generation(), 0);
            assert_bytes(&mut editor, &original);
            let mut changed = original.clone();
            changed[span].copy_from_slice(expected);
            editor.apply_assembly_patch(&preview).unwrap();
            assert_eq!(editor.cursor().get(), offset + expected.len() as u64);
            assert_bytes(&mut editor, &changed);
            assert!(editor.document().is_dirty());
            editor.dispatch(Command::Undo).unwrap();
            assert_bytes(&mut editor, &original);
            assert!(!editor.document_mut().undo().unwrap());
            editor.dispatch(Command::Redo).unwrap();
            assert_bytes(&mut editor, &changed);
            assert!(!editor.document_mut().redo().unwrap());
            cases += 1;
        }
    }
    cases
}
