//! ARM/Thumb navigation across the end of an ELF mapping-symbol section.
use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{ArmRevision, DecodeMode, DecodeStatus};
use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, ReferenceKind, ReferenceListProgress,
    SearchProgress, ViewMode,
};

const ARM_ENTRY: usize = 0x100;
const THUMB_START: usize = 0x104;
const ARM_TAIL: usize = 0x108;
const DESTINATION: usize = 0x110;
const IMAGE_ADDRESS: u32 = 0x1000;

pub fn check() -> usize {
    let mut cases = 0;
    for (data_order, instruction_order) in [
        (Endian::Little, Endian::Little),
        (Endian::Big, Endian::Big),
        (Endian::Big, Endian::Little),
    ] {
        for exchange in [false, true] {
            let bytes = fixture(data_order, instruction_order, exchange);
            let origin = FileOffset::new(THUMB_START as u64);
            let source = if exchange { ARM_TAIL } else { THUMB_START };
            let target = FileOffset::new(DESTINATION as u64);
            let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            editor
                .dispatch(Command::SetArmRevision(Some(ArmRevision::V6)))
                .unwrap();
            editor.dispatch(Command::Goto(origin)).unwrap();
            let rows = editor.code_rows(4).unwrap();
            let context = editor.decode_context();
            assert_eq!(context.mode, Some(DecodeMode::Thumb));
            assert_eq!(context.endian, instruction_order);
            assert_eq!(editor.executable().unwrap().endian, data_order);
            let branch = rows
                .iter()
                .find(|row| row.offset.get() == source as u64)
                .unwrap();
            let branch_number = branch.branch_number.unwrap();
            let destination = branch.branch_target().unwrap();
            assert_eq!(destination.mode, DecodeMode::Thumb);
            assert_eq!(
                destination.address,
                VirtualAddress::new(u64::from(IMAGE_ADDRESS) + (DESTINATION - ARM_ENTRY) as u64)
            );
            editor
                .dispatch(Command::FollowBranch(branch_number))
                .unwrap();
            assert_eq!(editor.cursor(), target);
            assert_eq!(editor.decode_mode_override(), None);
            let row = &editor.code_rows(1).unwrap()[0];
            assert_eq!(
                row.mode,
                Some(DecodeMode::Thumb),
                "{data_order:?}, {instruction_order:?}, exchange={exchange}"
            );
            assert_eq!(row.instruction.status, DecodeStatus::Decoded);
            assert_eq!(row.instruction.text, "movs r0, 0x7");
            assert_eq!(
                row.instruction.bytes(),
                &bytes[DESTINATION..DESTINATION + 2]
            );
            assert_eq!(editor.decode_context(), context);

            editor
                .dispatch(Command::OpenReferenceList {
                    scope: None,
                    raw_pointers: Some(false),
                })
                .unwrap();
            let progress = (0..64)
                .map(|_| editor.step_reference_list(3).unwrap())
                .find(|progress| *progress != ReferenceListProgress::Scanning);
            assert_eq!(progress, Some(ReferenceListProgress::Complete));
            let hits = editor.reference_list().unwrap().hits();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].kind, ReferenceKind::Branch);
            assert_eq!(hits[0].source.offset, FileOffset::new(source as u64));
            let source_width = if exchange { 4 } else { 2 };
            assert_eq!(hits[0].bytes(), &bytes[source..source + source_width]);
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(editor.cursor(), origin);
            assert_eq!(editor.decode_context(), context);
            assert_eq!(editor.decode_mode_override(), None);
            assert!(!editor.document().is_dirty());
            cases += 1;
        }
    }
    cases
}

pub fn check_thumb_reference_history() -> usize {
    let target = FileOffset::new(0x58);
    let first = FileOffset::new(0x44);
    let second = FileOffset::new(0x4c);
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        let mut bytes = word16(0xbf00, endian).repeat(32);
        // LLVM MC Armv7 Thumb, ITT EQ and ITT NE, each ending in a B to
        // 0x58. Both IT starts are outside Decode's entry lookbehind.
        for halfword in [
            0xbf04, 0xbf00, 0xe008, 0xbf00, 0xbf1c, 0xbf00, 0xe004, 0xbf00, 0xbf00, 0xbf00, 0xbf00,
            0xbf00, 0xbf00,
        ] {
            bytes.extend_from_slice(&word16(halfword, endian));
        }
        for bytewise in [false, true] {
            let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            editor
                .dispatch(Command::SetDecodeMode(Some(DecodeMode::Thumb)))
                .unwrap();
            editor.dispatch(Command::SetEndian(Some(endian))).unwrap();
            editor.dispatch(Command::Goto(target)).unwrap();
            if bytewise {
                editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
            }
            let expect_row = |editor: &mut Editor<MemorySource>, offset: FileOffset, text: &str| {
                let start = offset.get() as usize;
                let row = &editor.code_rows(1).unwrap()[0];
                assert_eq!(row.offset, offset);
                assert_eq!(row.instruction.bytes(), &bytes[start..start + 2]);
                let expected = if bytewise { "b 0x58" } else { text };
                assert_eq!(row.instruction.text, expected, "{endian:?} at {offset:?}");
                assert_eq!(row.thumb_it_unknown, bytewise);
            };
            for (command, offset, text) in [
                (Command::FindReferences, first, "beq 0x58"),
                (Command::NextReference, second, "bne 0x58"),
            ] {
                editor.dispatch(command).unwrap();
                let result = (0..bytes.len())
                    .map(|_| editor.step_search(1).unwrap().unwrap())
                    .find(|progress| !matches!(progress, SearchProgress::Pending { .. }));
                assert_eq!(result, Some(SearchProgress::Found(offset)));
                assert_eq!(editor.reference_hit().unwrap().source.offset, offset);
                expect_row(&mut editor, offset, text);
            }
            for (offset, text) in [
                (second, "bne 0x58"),
                (first, "beq 0x58"),
                (second, "bne 0x58"),
            ] {
                editor.dispatch(Command::ReturnBranch).unwrap();
                expect_row(&mut editor, offset, text);
            }
            let generation = editor.document().generation();
            editor
                .document_mut()
                .overwrite(FileOffset::new(0x48), &word16(0xbf04, endian))
                .unwrap();
            assert_ne!(editor.document().generation(), generation);
            assert!(editor.dispatch(Command::ReturnBranch).is_err());
            assert_eq!(editor.cursor(), second);
            assert!(editor.code_rows(1).unwrap()[0].thumb_it_unknown);
            assert!(editor.document_mut().undo().unwrap());
            assert!(editor.dispatch(Command::ReturnBranch).is_err());
            assert!(!editor.document().is_dirty());
            cases += 1;
        }
    }
    cases
}

fn fixture(data_order: Endian, instruction_order: Endian, exchange: bool) -> Vec<u8> {
    const STRINGS: &[u8] = b"\0$a\0$t\0$a.end\0";
    let mut bytes = vec![0; 0x2a0];
    let order = if data_order == Endian::Little { 1 } else { 2 };
    bytes[..7].copy_from_slice(&[0x7f, b'E', b'L', b'F', 1, order, 1]);
    for (at, word) in [
        (16, 2),
        (18, 40),
        (40, 52),
        (42, 32),
        (44, 1),
        (46, 40),
        (48, 4),
    ] {
        bytes[at..at + 2].copy_from_slice(&word16(word, data_order));
    }
    let flags = 0x0500_0200
        | if data_order != instruction_order {
            0x0080_0000
        } else {
            0
        };
    for (at, word) in [
        (20, 1),
        (24, IMAGE_ADDRESS),
        (28, 52),
        (32, 0x200),
        (36, flags),
        (52, 1),
        (56, ARM_ENTRY as u32),
        (60, IMAGE_ADDRESS),
        (64, IMAGE_ADDRESS),
        (68, 0x14),
        (72, 0x14),
        (76, 5),
        (80, 0x100),
    ] {
        bytes[at..at + 4].copy_from_slice(&word32(word, data_order));
    }
    // The executable PT_LOAD continues past the end of this .text section.
    for (section, values) in [
        (1, [1, 6, IMAGE_ADDRESS, ARM_ENTRY as u32, 12, 0, 0, 4, 0]),
        (2, [2, 0, 0, 0x130, 64, 3, 4, 4, 16]),
        (3, [3, 0, 0, 0x180, STRINGS.len() as u32, 0, 0, 1, 0]),
    ] {
        for (index, word) in values.into_iter().enumerate() {
            let at = 0x200 + section * 40 + (index + 1) * 4;
            bytes[at..at + 4].copy_from_slice(&word32(word, data_order));
        }
    }
    for (index, (name, relative)) in [(1, 0), (4, 4), (7, 8)].into_iter().enumerate() {
        let at = 0x140 + index * 16;
        bytes[at..at + 4].copy_from_slice(&word32(name, data_order));
        bytes[at + 4..at + 8].copy_from_slice(&word32(IMAGE_ADDRESS + relative, data_order));
        bytes[at + 14..at + 16].copy_from_slice(&word16(1, data_order));
    }
    bytes[0x180..0x180 + STRINGS.len()].copy_from_slice(STRINGS);
    // LLVM MC 23.1.6, armv6-none-eabi. ARM MOV and BLX #0, Thumb B #8
    // and MOVS r0, #7. The inactive source contains a plain MOV.
    let arm_mov = 0xe1a0_0000;
    let arm_branch = if exchange { 0xfa00_0000 } else { arm_mov };
    for (at, word) in [(ARM_ENTRY, arm_mov), (ARM_TAIL, arm_branch)] {
        bytes[at..at + 4].copy_from_slice(&word32(word, instruction_order));
    }
    let thumb_branch = if exchange { 0x46c0 } else { 0xe004 };
    for (at, word) in [
        (THUMB_START, thumb_branch),
        (THUMB_START + 2, 0x46c0),
        (DESTINATION, 0x2007),
        (DESTINATION + 2, 0x46c0),
    ] {
        bytes[at..at + 2].copy_from_slice(&word16(word, instruction_order));
    }
    bytes
}

fn word16(value: u16, endian: Endian) -> [u8; 2] {
    match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    }
}

fn word32(value: u32, endian: Endian) -> [u8; 4] {
    match endian {
        Endian::Little => value.to_le_bytes(),
        Endian::Big => value.to_be_bytes(),
    }
}
