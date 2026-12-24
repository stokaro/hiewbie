//! Follow CS-relative branch slots in synthetic NE images without applying fixups.

use hiewbie_core::formats::{FileRange, NeAddress, VirtualAddress};
use hiewbie_core::instructions::{AddressOperand, DecodeMode};
use hiewbie_core::{
    BookmarkViewport, Command, Document, Editor, Effect, FileOffset, MemorySource, ReferenceKind,
    ReferenceListProgress, ViewMode,
};

use crate::ne_fixture as image;
use image::{CODE, DATA, ENTRY, SEGMENTS};

pub fn check() -> usize {
    let image = image::with_indirect_far_fixups();
    let mut editor = code_editor(image.clone());
    let viewport = BookmarkViewport {
        top: offset(CODE),
        column: 0,
    };
    let records = CODE + 0x22;
    let mut cases = 0;
    for (start, length, slot, width, record, target) in [
        (ENTRY, 5, 0x16, 4, records, 4),
        (CODE + 0x10, 6, 0x1a, 6, records + 8, 2),
    ] {
        editor.dispatch(Command::Goto(offset(start))).unwrap();
        editor.set_navigation_viewport(viewport);
        let rows = editor.code_viewport(viewport.top, 8).unwrap();
        let row = rows.iter().find(|row| row.offset == offset(start)).unwrap();
        assert_eq!(row.instruction.bytes(), &image[start..start + length]);
        assert_eq!(
            row.operand,
            Some(AddressOperand::Indirect {
                slot: address(1, slot),
                width
            })
        );
        assert_eq!(row.indirect_target, Some(address(2, target)));
        assert_eq!(row.branch_target().unwrap().mode, DecodeMode::X86_16);
        let label = row.branch_number.unwrap();
        assert_eq!(
            editor.dispatch(Command::OpenBranchSlot(label)).unwrap(),
            Effect::PositionViewport(offset(CODE + usize::from(slot)))
        );
        assert_eq!(editor.mode(), ViewMode::Hex);
        assert_eq!(
            editor.dispatch(Command::ReturnNavigation).unwrap(),
            Effect::RestoreNavigation(viewport)
        );
        assert_eq!(editor.cursor(), offset(start));
        assert_eq!(editor.mode(), ViewMode::Code);
        editor.code_viewport(viewport.top, 8).unwrap();
        assert_eq!(
            editor.dispatch(Command::FollowBranch(label)).unwrap(),
            Effect::PositionViewport(offset(DATA + usize::from(target)))
        );
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::X86_16));
        assert_eq!(
            editor.dispatch(Command::ReturnNavigation).unwrap(),
            Effect::RestoreNavigation(viewport)
        );
        assert_eq!(editor.cursor(), offset(start));
        cases += 1;

        let destination = offset(DATA + usize::from(target));
        editor.dispatch(Command::Goto(destination)).unwrap();
        assert_eq!(scan(&mut editor), ReferenceListProgress::Complete);
        let hits = editor.reference_list().unwrap().hits();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].kind, ReferenceKind::Branch);
        assert_eq!(hits[0].destination, address(2, target));
        assert_eq!(hits[0].bytes(), &image[start..start + length]);
        assert_eq!(hits[0].source.offset, offset(start));
        assert_eq!(
            hits[1].kind,
            ReferenceKind::Relocation {
                record: FileRange {
                    offset: offset(record),
                    len: 8
                }
            }
        );
        let at = CODE + usize::from(slot);
        assert_eq!(hits[1].source.offset, offset(at));
        assert_eq!(hits[1].bytes(), &image[at..at + width]);
        editor.dispatch(Command::FollowReferenceHit(1)).unwrap();
        assert_eq!(editor.cursor(), offset(at));
        assert_eq!(editor.mode(), ViewMode::Hex);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), destination);
        assert_eq!(editor.mode(), ViewMode::Code);
        cases += 1;

        editor.dispatch(Command::Goto(offset(at))).unwrap();
        assert_eq!(scan(&mut editor), ReferenceListProgress::Complete);
        let hits = editor.reference_list().unwrap().hits();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, ReferenceKind::AbsoluteMemory);
        assert_eq!(hits[0].source.offset, offset(start));
        assert_eq!(hits[0].destination, address(1, slot));
        cases += 1;
    }

    // Keep the slot inspectable if its target is external, additive, ambiguous,
    // or in data. Misleading instruction bytes and partial slots are excluded.
    editor.dispatch(Command::Goto(offset(ENTRY))).unwrap();
    let second = records + 8;
    for (at, replacement, slot_available) in [
        (records + 1, &[1, 0x16, 0, 1, 0, 4, 0][..], true), // External by ordinal.
        (records + 1, &[4], true),                          // Additive pointer.
        (second + 1, &[4, 0x17, 0], true),                  // Overlapping slot write.
        (SEGMENTS + 8 + 4, &[1, 0], true),                  // Destination is data.
        (ENTRY, &[0x3e], false),                            // Runtime DS base.
        (ENTRY + 2, &[0x1f], false),                        // Runtime BX address.
        (ENTRY + 3, &[0x1e], false),                        // Zero-fill inside the slot.
        (ENTRY + 3, &[0xfe, 0xff], false),                  // 16-bit span overflow.
        (second + 1, &[4, 6, 0], false),                    // Loader writes the instruction.
        (second, &[0x7f], false),                           // Incomplete fixup stream.
    ] {
        assert_eq!(scan(&mut editor), ReferenceListProgress::Complete);
        editor
            .document_mut()
            .overwrite(offset(at), replacement)
            .unwrap();
        assert!(editor.reference_list().is_none());
        let row = &editor.code_rows(1).unwrap()[0];
        assert!(row.branch_target().is_none(), "edit at {at:X}");
        assert_eq!(row.operand.is_some(), slot_available, "edit at {at:X}");
        let history = editor.navigation_order();
        for command in [Command::FollowBranch(1), Command::OpenBranchSlot(1)] {
            let opened = editor.dispatch(command);
            assert_eq!(opened.is_ok(), slot_available, "edit at {at:X}");
            if slot_available {
                assert_eq!(editor.cursor(), offset(CODE + 0x16));
                assert_eq!(editor.mode(), ViewMode::Hex);
                editor.dispatch(Command::ReturnNavigation).unwrap();
            } else {
                assert_eq!(editor.navigation_order(), history);
            }
            assert_eq!(editor.cursor(), offset(ENTRY));
        }
        assert!(editor.document_mut().undo().unwrap());
        let row = &editor.code_rows(1).unwrap()[0];
        assert_eq!(row.branch_target().unwrap().address, address(2, 4));
        assert_eq!(editor.cursor(), offset(ENTRY));
        cases += 1;
    }
    assert_eq!(editor.document().source().as_slice(), &image);
    assert!(!editor.document().is_dirty());
    cases
}

pub fn check_near() -> usize {
    let image = image::with_indirect_near_slots();
    let mut editor = code_editor(image.clone());
    let viewport = BookmarkViewport {
        top: offset(CODE),
        column: 0,
    };
    for (start, length, slot, width, target, relocated) in [
        (ENTRY, 5, 0x16, 2, 0x0c, false),
        (CODE + 0x10, 6, 0x1a, 4, 0x0e, true),
    ] {
        editor.dispatch(Command::Goto(offset(start))).unwrap();
        editor.set_navigation_viewport(viewport);
        let rows = editor.code_viewport(viewport.top, 16).unwrap();
        let row = rows.iter().find(|row| row.offset == offset(start)).unwrap();
        let slot_address = address(1, slot);
        let destination = address(1, target);
        assert_eq!(
            row.operand,
            Some(AddressOperand::Indirect {
                slot: slot_address,
                width
            })
        );
        assert_eq!(row.indirect_target, Some(destination));
        let label = row.branch_number.unwrap();
        let slot_file = offset(CODE + usize::from(slot));
        let target_file = offset(CODE + usize::from(target));
        assert_eq!(
            editor.dispatch(Command::OpenBranchSlot(label)).unwrap(),
            Effect::PositionViewport(slot_file)
        );
        assert_eq!(
            editor.dispatch(Command::ReturnNavigation).unwrap(),
            Effect::RestoreNavigation(viewport)
        );
        editor.code_viewport(viewport.top, 16).unwrap();
        editor.dispatch(Command::FollowBranch(label)).unwrap();
        assert_eq!(editor.cursor(), target_file);
        assert_eq!(editor.mode(), ViewMode::Code);
        assert_eq!(
            editor.dispatch(Command::ReturnNavigation).unwrap(),
            Effect::RestoreNavigation(viewport)
        );
        assert_eq!(editor.cursor(), offset(start));

        editor.dispatch(Command::Goto(target_file)).unwrap();
        assert_eq!(scan(&mut editor), ReferenceListProgress::Complete);
        let hits = editor.reference_list().unwrap().hits();
        assert_eq!(hits.len(), 1 + usize::from(relocated));
        assert_eq!(hits[0].kind, ReferenceKind::Branch);
        assert_eq!(hits[0].source.offset, offset(start));
        assert_eq!(hits[0].bytes(), &image[start..start + length]);
        if relocated {
            assert_eq!(hits[1].source.offset, slot_file);
            assert_eq!(hits[1].bytes(), &image[CODE + 0x1a..CODE + 0x1e]);
            assert_eq!(
                hits[1].kind,
                ReferenceKind::Relocation {
                    record: FileRange {
                        offset: offset(CODE + 0x22),
                        len: 8,
                    }
                }
            );
        }
        editor.dispatch(Command::Goto(slot_file)).unwrap();
        assert_eq!(scan(&mut editor), ReferenceListProgress::Complete);
        let hits = editor.reference_list().unwrap().hits();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, ReferenceKind::AbsoluteMemory);
        assert_eq!(hits[0].source.offset, offset(start));
    }

    let start = offset(CODE + 0x10);
    editor.dispatch(Command::Goto(start)).unwrap();
    for (at, replacement, slot_available) in [
        (CODE + 0x23, &[4][..], true),          // Additive fixup.
        (CODE + 0x26, &[2], true),              // A relocation to a different segment.
        (CODE + 0x22, &[5], true),              // Only the low word of the slot is written.
        (CODE + 0x1a, &[0x0e, 0, 1, 0], false), // Bad link in the fixup chain.
    ] {
        editor
            .document_mut()
            .overwrite(offset(at), replacement)
            .unwrap();
        let row = &editor.code_rows(1).unwrap()[0];
        assert!(row.branch_target().is_none());
        assert_eq!(row.operand.is_some(), slot_available);
        let opened = editor.dispatch(Command::FollowBranch(1));
        assert_eq!(opened.is_ok(), slot_available);
        if slot_available {
            assert_eq!(editor.mode(), ViewMode::Hex);
            editor.dispatch(Command::ReturnNavigation).unwrap();
        }
        assert_eq!(editor.cursor(), start);
        assert!(editor.document_mut().undo().unwrap());
        assert_eq!(
            editor.code_rows(1).unwrap()[0].indirect_target,
            Some(address(1, 0x0e))
        );
    }

    editor.dispatch(Command::Goto(offset(ENTRY))).unwrap();
    editor
        .document_mut()
        .overwrite(offset(CODE + 0x16), &[0x0a, 0])
        .unwrap();
    assert_eq!(
        editor.code_rows(1).unwrap()[0].indirect_target,
        Some(address(1, 0x0a))
    );
    assert!(editor.document_mut().undo().unwrap());
    assert_eq!(
        editor.code_rows(1).unwrap()[0].indirect_target,
        Some(address(1, 0x0c))
    );
    assert!(!editor.document().is_dirty());
    7
}

fn code_editor(bytes: Vec<u8>) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
}

fn scan(editor: &mut Editor<MemorySource>) -> ReferenceListProgress {
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: Some(false),
        })
        .unwrap();
    // Small steps exercise both continuations and overlapping lookahead windows.
    (0..1024)
        .map(|_| editor.step_reference_list(3).unwrap())
        .find(|progress| *progress != ReferenceListProgress::Scanning)
        .unwrap()
}

fn address(segment: u16, offset: u16) -> VirtualAddress {
    NeAddress { segment, offset }.packed()
}

fn offset(value: usize) -> FileOffset {
    FileOffset::new(value as u64)
}
