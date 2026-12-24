use crate::descriptor_images::{self as images, CODE, DATA, EM_IA_64, EM_PPC64};
use crate::{Command, Document, Editor, FileOffset, MemorySource, ViewMode};

use super::VirtualAddress;

const START: FileOffset = FileOffset::new(0x40);

fn editor(image: Vec<u8>, mode: ViewMode) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(image)), true);
    editor.dispatch(Command::Goto(START)).unwrap();
    editor.dispatch(Command::SetMode(mode)).unwrap();
    editor
}

/// Press Entry in `mode`, check the place, and return.
fn entry(image: &[u8], mode: ViewMode, to: u64, opens: ViewMode) -> Option<&'static str> {
    let mut editor = editor(image.to_vec(), mode);
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(to), "{mode:?}");
    assert_eq!(editor.mode(), opens, "{mode:?}");
    let problem = editor.entry_problem();
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), START);
    assert_eq!(editor.mode(), mode);
    problem
}

/// Images with a descriptor at [`DATA`], and where they store code and data.
fn described(data: impl Fn(bool) -> Vec<u8>) -> [(Vec<u8>, u64, u64); 4] {
    let elf = |big| images::elf((EM_PPC64, 1), big, DATA, &data(big));
    [
        (elf(true), images::CODE_AT, images::DATA_AT),
        (elf(false), images::CODE_AT, images::DATA_AT),
        (
            images::pe(DATA, &data(false)),
            images::CODE_AT,
            images::DATA_AT,
        ),
        (
            images::te(DATA, &data(false)),
            images::TE_CODE_AT,
            images::TE_DATA_AT,
        ),
    ]
}

#[test]
fn entry_in_code_follows_the_function_descriptor() {
    for (image, code, data) in described(|big| images::descriptor(CODE + 0x10, big)) {
        let mut opened = editor(image.clone(), ViewMode::Hex);
        opened.dispatch(Command::GotoEntry).unwrap();
        let executable = opened.executable().unwrap();
        let address = VirtualAddress::new(CODE + 0x10);
        assert_eq!(executable.entry_descriptor(), Some(Ok(address)));
        assert_eq!(executable.entry, Some(VirtualAddress::new(DATA)));

        assert_eq!(
            entry(&image, ViewMode::Code, code + 0x10, ViewMode::Code),
            None
        );
        assert_eq!(entry(&image, ViewMode::Hex, data, ViewMode::Hex), None);
        assert_eq!(entry(&image, ViewMode::Text, data, ViewMode::Text), None);
    }
}

#[test]
fn an_unusable_descriptor_opens_in_hex_with_the_reason() {
    for (address, reason) in [
        (0x9000_0000, "names no byte of the file"),
        (0, "names no byte of the file"),
        (DATA + 8, "names data"),
    ] {
        for (image, _, data) in described(|big| images::descriptor(address, big)) {
            let problem = entry(&image, ViewMode::Code, data, ViewMode::Hex).unwrap();
            assert!(problem.contains(reason), "{problem}");
        }
    }
    // Four bytes are left for the descriptor.
    let bytes = [0; 0x200];
    for (image, at) in [
        (
            images::elf((EM_PPC64, 1), true, DATA, &bytes[..4]),
            images::DATA_AT,
        ),
        (images::pe(DATA + 0x1fc, &bytes), images::DATA_AT + 0x1fc),
        (images::te(DATA + 0x1fc, &bytes), images::TE_DATA_AT + 0x1fc),
    ] {
        let problem = entry(&image, ViewMode::Code, at, ViewMode::Hex).unwrap();
        assert!(problem.ends_with("is cut"), "{problem}");
    }
}

#[test]
fn an_entry_point_that_names_code_has_no_descriptor() {
    let data = images::descriptor(CODE + 0x10, false);
    for (image, at) in [
        (
            images::elf((EM_PPC64, 1), false, CODE, &data),
            images::CODE_AT,
        ),
        (
            images::elf((EM_PPC64, 2), false, CODE, &data),
            images::CODE_AT,
        ),
        (
            images::elf((EM_IA_64, 0x10), false, CODE, &data),
            images::CODE_AT,
        ),
        (images::pe(CODE, &data), images::CODE_AT),
        // The second ABI of PowerPC and an IA-64 ELF file have none at all.
        (
            images::elf((EM_PPC64, 2), false, DATA, &data),
            images::DATA_AT,
        ),
        (
            images::elf((EM_IA_64, 0x10), false, DATA, &data),
            images::DATA_AT,
        ),
    ] {
        for mode in [ViewMode::Code, ViewMode::Hex] {
            assert_eq!(entry(&image, mode, at, mode), None);
        }
        let mut opened = editor(image, ViewMode::Hex);
        opened.dispatch(Command::GotoEntry).unwrap();
        assert_eq!(opened.executable().unwrap().entry_descriptor(), None);
    }
}

#[test]
fn an_edited_descriptor_changes_the_destination_of_entry() {
    let image = images::pe(DATA, &images::descriptor(CODE, false));
    let mut editor = editor(image, ViewMode::Code);
    editor
        .document_mut()
        .overwrite(FileOffset::new(images::DATA_AT), &[0x20])
        .unwrap();
    editor.dispatch(Command::GotoEntry).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(images::CODE_AT + 0x20));
    assert_eq!(editor.mode(), ViewMode::Code);
}
