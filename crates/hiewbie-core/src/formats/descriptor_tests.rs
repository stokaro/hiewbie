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

/// The entry point of the header and the code that its descriptor names.
type Described = (VirtualAddress, Option<Result<VirtualAddress, &'static str>>);

fn described_entry(image: Vec<u8>) -> Described {
    let mut opened = editor(image, ViewMode::Hex);
    opened.dispatch(Command::GotoEntry).unwrap();
    let executable = opened.executable().unwrap();
    (executable.entry.unwrap(), executable.entry_descriptor())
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
        let address = VirtualAddress::new(CODE + 0x10);
        assert_eq!(
            described_entry(image.clone()),
            (VirtualAddress::new(DATA), Some(Ok(address)))
        );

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

/// IA-64 images with a descriptor in a section with code, where they store it
/// and where they store the code.
fn in_code_sections(code: u64) -> [(Vec<u8>, u64, u64); 4] {
    let bytes = images::descriptor(code, false);
    let mut data = [
        (images::pe(DATA, &bytes), images::DATA_AT, images::CODE_AT),
        (
            images::te(DATA, &bytes),
            images::TE_DATA_AT,
            images::TE_CODE_AT,
        ),
    ];
    data[0].0[images::DATA_ACCESS_AT] = images::EXECUTABLE_DATA;
    data[1].0[images::TE_DATA_ACCESS_AT] = images::EXECUTABLE_DATA;
    let text = [
        (images::pe(CODE, &[]), images::CODE_AT, images::CODE_AT),
        (
            images::te(CODE, &[]),
            images::TE_CODE_AT,
            images::TE_CODE_AT,
        ),
    ];
    let text = text.map(|(mut image, at, code)| {
        image[at as usize..][..bytes.len()].copy_from_slice(&bytes);
        (image, at, code)
    });
    let [first, second] = data;
    let [third, fourth] = text;
    [first, second, third, fourth]
}

#[test]
fn a_descriptor_in_a_section_with_code_is_followed_when_it_names_code() {
    for (image, at, code) in in_code_sections(CODE + 0x10) {
        assert_eq!(
            entry(&image, ViewMode::Code, code + 0x10, ViewMode::Code),
            None
        );
        assert_eq!(entry(&image, ViewMode::Hex, at, ViewMode::Hex), None);
        let address = VirtualAddress::new(CODE + 0x10);
        assert_eq!(described_entry(image).1, Some(Ok(address)));
    }
    // Other bytes at the entry point are code.
    for code in [0, 0x9000_0000, 0x0123_4567_89ab_cdef] {
        for (image, at, _) in in_code_sections(code) {
            for mode in [ViewMode::Code, ViewMode::Hex] {
                assert_eq!(entry(&image, mode, at, mode), None);
            }
            assert_eq!(described_entry(image).1, None);
        }
    }
    // Fewer than eight bytes are left in the section.
    let mut image = images::pe(DATA + 0x1fc, &[0; 0x200]);
    image[images::DATA_ACCESS_AT] = images::EXECUTABLE_DATA;
    let at = images::DATA_AT + 0x1fc;
    assert_eq!(entry(&image, ViewMode::Code, at, ViewMode::Code), None);
}

/// A symbol or a branch that leads to such bytes opens them in Hex.
#[test]
fn only_the_first_bytes_of_the_entry_point_are_a_descriptor_in_code() {
    for (image, at, _) in in_code_sections(CODE + 0x10) {
        let mut editor = editor(image, ViewMode::Hex);
        editor.dispatch(Command::GotoEntry).unwrap();
        let executable = editor.executable().unwrap();
        assert!(executable.is_function_descriptor(FileOffset::new(at)));
        assert!(!executable.is_function_descriptor(FileOffset::new(at + 16)));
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
