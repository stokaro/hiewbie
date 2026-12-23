//! Branches in rows without a virtual address: object files and PE overlays.
//! The addresses come from a run of licensed HIEW 8.63 on the same code.

use crate::formats::VirtualAddress;
use crate::instructions::DecodeMode;
use crate::object_images::{FIRST_SECTION, Object, Section, elf_object};
use crate::{Command, Document, Editor, FileOffset, MemorySource, ViewMode};

#[path = "../../../../tests/fixtures/isa_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod images;

fn open(bytes: Vec<u8>, at: u64) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::Goto(FileOffset::new(at))).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
}

/// The target of each branch with its virtual address, all marked `X`.
fn marked(editor: &mut Editor<MemorySource>, rows: usize) -> Vec<(u64, Option<u64>)> {
    let rows = editor.code_rows(rows).unwrap();
    rows.iter()
        .filter_map(|row| {
            let target = row.instruction.direct_branch?;
            assert!(!row.mapped && row.branch_outside_file, "{row:?}");
            assert_eq!((row.branch_number, row.branch_label), (None, None));
            let address = row.branch_virtual_address.map(VirtualAddress::get);
            Some((target.address.get(), address))
        })
        .collect()
}

#[test]
fn branches_of_an_object_file_show_file_offsets_without_a_key() {
    // jmp 48, call 4C, nop, jnz 42, xor eax,eax, jz FFFFFF56, ret
    let x86 = [
        0xeb, 0x06, 0xe8, 0x05, 0, 0, 0, 0x90, 0x75, 0xf8, 0x31, 0xc0, 0x0f, 0x84, 0x04, 0xff,
        0xff, 0xff, 0xc3,
    ];
    let arm: Vec<u8> = [0xea00_0001_u32, 0xeb00_0002, 0x1aff_fffc, 0xe12f_ff1e]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let x86_targets = |low: u64| vec![(0x48, None), (0x4c, None), (0x42, None), (low, None)];
    for (machine, wide, code, mode, targets) in [
        (
            62,
            true,
            &x86[..],
            DecodeMode::X86_64,
            x86_targets(0xffff_ffff_ffff_ff56),
        ),
        (
            3,
            false,
            &x86[..],
            DecodeMode::X86_32,
            x86_targets(0xffff_ff56),
        ),
        (
            40,
            false,
            &arm[..],
            DecodeMode::Arm,
            vec![(0x4c, None), (0x54, None), (0x40, None)],
        ),
    ] {
        let object = Object {
            machine,
            wide,
            big: false,
            flags: if machine == 40 { 0x0500_0000 } else { 0 },
        };
        let section = Section {
            name: ".text",
            code,
            relocated: &[],
        };
        let mut editor = open(elf_object(object, &[section]), FIRST_SECTION);
        let count = targets.len() + usize::from(machine != 40) * 3;
        assert_eq!(marked(&mut editor, count), targets, "{mode}");
        assert_eq!(editor.decode_context().mode, Some(mode));
        assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
        assert_eq!(editor.cursor().get(), FIRST_SECTION);
    }
}

#[test]
fn a_branch_after_the_last_section_shows_the_address_of_a_section_byte() {
    let mut image = images::pe(0x8664, true, &[0xc3; 0x200]);
    let overlay = image.len() as u64;
    // jmp to itself, then jmp to the first byte of the section.
    let back = (images::PE_OFFSET as i64 - overlay as i64 - 7) as i32;
    image.extend([0xeb, 0xfe, 0xe9]);
    image.extend(back.to_le_bytes());
    let mut editor = open(image, overlay);
    assert_eq!(
        marked(&mut editor, 2),
        [(overlay, None), (images::PE_OFFSET, Some(images::PE_CODE)),]
    );
    assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
    assert_eq!(editor.cursor().get(), overlay);
}
