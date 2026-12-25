//! Generated near CS pointer navigation and reference checks for native and WASM.

use hiewbie_core::{
    BookmarkViewport, Command, Document, Editor, Effect, FileOffset, MemorySource, ReferenceKind,
    ReferenceScope, SearchProgress, ViewMode, formats::VirtualAddress,
    instructions::AddressOperand,
};

use super::dos_fixture::{ENTRY, LOAD, far_jump_mz, near_slot_mz, put16, put32};

pub fn check() -> usize {
    let slot = FileOffset::new((LOAD + 0x50) as u64);
    let target = FileOffset::new((LOAD + 0x60) as u64);
    let entry = FileOffset::new(ENTRY as u64);
    let viewport = BookmarkViewport {
        top: FileOffset::new((ENTRY - 2) as u64),
        column: 0,
    };
    let mut cases = 0;
    for (wide, call) in [(false, true), (false, false), (true, true), (true, false)] {
        let bytes = near_slot_mz(wide, call);
        let mut editor = code_editor(bytes.clone());
        editor.set_navigation_viewport(viewport);
        let row = &editor.code_viewport(entry, 1).unwrap()[0];
        assert_eq!(row.branch_number, Some(1));
        assert_eq!(row.branch_target().unwrap().address.get(), 0x60);
        assert!(!row.opens_address_cell());
        assert_eq!(
            row.operand,
            Some(AddressOperand::Indirect {
                slot: VirtualAddress::new(0x50),
                width: if wide { 4 } else { 2 },
            })
        );
        assert_eq!(
            editor.dispatch(Command::OpenBranchSlot(1)).unwrap(),
            Effect::PositionViewport(slot)
        );
        assert_eq!((editor.mode(), editor.cursor()), (ViewMode::Hex, slot));
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(
            editor.dispatch(Command::FollowBranch(1)).unwrap(),
            Effect::PositionViewport(target)
        );
        assert_eq!((editor.mode(), editor.cursor()), (ViewMode::Code, target));
        assert_eq!(
            editor.dispatch(Command::ReturnBranch).unwrap(),
            Effect::RestoreNavigation(viewport)
        );
        assert_eq!(editor.cursor(), entry);
        assert_eq!(editor.document().generation(), 0);
        assert!(!editor.document().is_dirty());
        cases += 1;

        for (destination, kind, budget) in [
            (target, ReferenceKind::Branch, 1),
            (slot, ReferenceKind::AbsoluteMemory, 7),
        ] {
            editor.dispatch(Command::Goto(destination)).unwrap();
            assert_eq!(
                find_reference(&mut editor, budget),
                SearchProgress::Found(entry)
            );
            let hit = editor.reference_hit().unwrap();
            assert_eq!(hit.kind, kind);
            assert_eq!(hit.source.offset, entry);
            assert_eq!(hit.destination.get(), destination.get() - LOAD as u64);
            assert_eq!(hit.bytes(), &bytes[ENTRY..ENTRY + if wide { 6 } else { 5 }]);
            cases += 1;
        }
    }

    for failure in [
        "no CS",
        "relocated operand",
        "relocated slot",
        "oversized IP",
        "partial slot",
    ] {
        let mut bytes = near_slot_mz(true, true);
        match failure {
            "no CS" => bytes[ENTRY] = 0x90,
            "relocated operand" | "relocated slot" => {
                put16(&mut bytes, 6, 1);
                put16(
                    &mut bytes,
                    0x1c,
                    if failure == "relocated operand" {
                        8
                    } else {
                        0x22
                    },
                );
            }
            "oversized IP" => put32(&mut bytes, slot.get() as usize, 0x1_0030),
            "partial slot" => put16(&mut bytes, ENTRY + 4, 0xce),
            _ => unreachable!(),
        }
        let mut editor = code_editor(bytes);
        let rows = editor.code_viewport(entry, 3).unwrap();
        assert!(
            rows.iter().all(|row| row.branch_target().is_none()),
            "{failure}"
        );
        let history = editor.navigation_order();
        let followed = editor.dispatch(Command::FollowBranch(1));
        if matches!(failure, "relocated slot" | "oversized IP") {
            // The key opens the slot, whose target is unknown.
            assert_eq!(followed.unwrap(), Effect::PositionViewport(slot));
            assert_eq!((editor.cursor(), editor.mode()), (slot, ViewMode::Hex));
            editor.dispatch(Command::ReturnBranch).unwrap();
        } else {
            assert!(followed.is_err(), "{failure}");
            assert_eq!(editor.navigation_order(), history);
        }
        assert_eq!((editor.cursor(), editor.mode()), (entry, ViewMode::Code));
        editor.dispatch(Command::Goto(target)).unwrap();
        assert_eq!(
            find_reference(&mut editor, 3),
            SearchProgress::NotFound,
            "{failure}"
        );
        cases += 1;
    }
    let mut editor = code_editor(near_slot_mz(false, true));
    editor.dispatch(Command::Goto(slot)).unwrap();
    editor
        .dispatch(Command::OpenReferenceList {
            scope: Some(ReferenceScope::Image),
            raw_pointers: None,
        })
        .unwrap();
    assert!(
        editor
            .reference_list()
            .unwrap()
            .query()
            .classes()
            .contains("CS-relative near and far slots")
    );
    cases += 1;

    let mut bytes = near_slot_mz(false, true);
    let changed_target = FileOffset::new((LOAD + 0x70) as u64);
    bytes[changed_target.get() as usize] = 0xc3;
    let mut editor = code_editor(bytes);
    editor.dispatch(Command::Goto(target)).unwrap();
    assert_eq!(find_reference(&mut editor, 4), SearchProgress::Found(entry));
    editor
        .document_mut()
        .overwrite(slot, &0x40_u16.to_le_bytes())
        .unwrap();
    assert!(editor.dispatch(Command::NextReference).is_err());
    editor.dispatch(Command::Goto(entry)).unwrap();
    assert_eq!(
        editor.dispatch(Command::FollowBranch(1)).unwrap(),
        Effect::PositionViewport(changed_target)
    );
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert!(editor.document_mut().undo().unwrap());
    assert_eq!(
        editor.dispatch(Command::FollowBranch(1)).unwrap(),
        Effect::PositionViewport(target)
    );
    cases += 1;

    // The far jump establishes a different CS. Its subsequent near branch
    // resolves both its slot and IP against that segment until return.
    let mut bytes = far_jump_mz();
    let in_segment = LOAD + 0x14;
    bytes[in_segment..in_segment + 6].copy_from_slice(&[0x90, 0x2e, 0xff, 0x26, 0x30, 0]);
    put16(&mut bytes, LOAD + 0x40, 0x38);
    bytes[LOAD + 0x48] = 0xc3;
    let mut editor = code_editor(bytes);
    assert_eq!(
        editor.dispatch(Command::FollowBranch(1)).unwrap(),
        Effect::PositionViewport(FileOffset::new(in_segment as u64))
    );
    let far_target = FileOffset::new(in_segment as u64);
    let near_source = FileOffset::new((in_segment + 1) as u64);
    let near_target = FileOffset::new((LOAD + 0x48) as u64);
    let rows = editor.code_viewport(far_target, 2).unwrap();
    assert_eq!(rows[1].offset, near_source);
    assert_eq!(rows[1].branch_number, Some(1));
    assert_eq!(
        editor.dispatch(Command::FollowBranch(1)).unwrap(),
        Effect::PositionViewport(near_target)
    );
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), far_target);
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), entry);
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    editor.dispatch(Command::Goto(near_target)).unwrap();
    assert_eq!(
        find_reference(&mut editor, 7),
        SearchProgress::Found(near_source)
    );
    cases += 1;
    cases
}

pub fn check_com() -> usize {
    let entry = FileOffset::new(0);
    let slot = FileOffset::new(8);
    let target = FileOffset::new(16);
    let viewport = BookmarkViewport {
        top: entry,
        column: 0,
    };
    let mut cases = 0;
    for hiew in [false, true] {
        for (opcode, wide) in [(0x16, false), (0x26, false), (0x16, true), (0x26, true)] {
            let bytes = com_slot(opcode, wide);
            let mut editor = com_editor(bytes.clone(), hiew);
            editor.set_navigation_viewport(viewport);
            let row = &editor.code_viewport(entry, 1).unwrap()[0];
            assert_eq!(row.branch_number, Some(1));
            assert_eq!(row.branch_target().unwrap().address.get(), 0x110);
            assert_eq!(
                row.operand,
                Some(AddressOperand::Indirect {
                    slot: VirtualAddress::new(0x108),
                    width: if wide { 4 } else { 2 },
                })
            );
            assert_eq!(
                editor.dispatch(Command::OpenBranchSlot(1)).unwrap(),
                Effect::PositionViewport(slot)
            );
            assert_eq!((editor.mode(), editor.cursor()), (ViewMode::Hex, slot));
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!((editor.mode(), editor.cursor()), (ViewMode::Code, entry));
            assert_eq!(
                editor.dispatch(Command::FollowBranch(1)).unwrap(),
                Effect::PositionViewport(target)
            );
            assert_eq!((editor.mode(), editor.cursor()), (ViewMode::Code, target));
            assert_eq!(
                editor.dispatch(Command::ReturnBranch).unwrap(),
                Effect::RestoreNavigation(viewport)
            );
            assert_eq!(editor.cursor(), entry);
            assert!(!editor.document().is_dirty());
            cases += 1;

            for (destination, kind, budget) in [
                (slot, ReferenceKind::AbsoluteMemory, 1),
                (target, ReferenceKind::Branch, 7),
            ] {
                for bytewise in [false, true] {
                    editor.dispatch(Command::Goto(destination)).unwrap();
                    if bytewise {
                        editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
                    }
                    assert_eq!(
                        find_reference(&mut editor, budget),
                        SearchProgress::Found(entry),
                        "opcode={opcode:02x} wide={wide} hiew={hiew} bytewise={bytewise} {kind:?}"
                    );
                    let hit = editor.reference_hit().unwrap();
                    assert_eq!(hit.kind, kind);
                    assert_eq!(hit.source.offset, entry);
                    assert_eq!(hit.destination.get(), destination.get() + 0x100);
                    assert_eq!(hit.bytes(), &bytes[..if wide { 6 } else { 5 }]);
                }
                editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
                cases += 1;
            }
        }
    }

    for (failure, slot_available) in [
        ("other segment", false),
        ("indexed", false),
        ("PSP slot", false),
        ("truncated slot", false),
        ("PSP target", true),
        ("unbacked target", true),
        ("oversized IP", true),
        ("far word", true),
        ("far dword", true),
    ] {
        let wide = matches!(failure, "oversized IP" | "far dword");
        let opcode = if failure.starts_with("far") {
            0x2e
        } else {
            0x26
        };
        let mut bytes = com_slot(opcode, wide);
        match failure {
            "other segment" => bytes[0] = 0x3e,
            "indexed" => bytes[2] = 0x60,
            "PSP slot" => put16(&mut bytes, 3, 0x80),
            "truncated slot" => put16(&mut bytes, 3, 0x117),
            "PSP target" => put16(&mut bytes, 8, 0x80),
            "unbacked target" => put16(&mut bytes, 8, 0x118),
            "oversized IP" => put32(&mut bytes, 8, 0x1_0110),
            "far word" | "far dword" => {}
            _ => unreachable!(),
        }
        let mut editor = com_editor(bytes, false);
        let row = &editor.code_viewport(entry, 1).unwrap()[0];
        assert_eq!(row.operand.is_some(), slot_available, "{failure}");
        assert!(row.branch_target().is_none(), "{failure}");
        let history = editor.navigation_order();
        if failure.starts_with("far") {
            let problem = row.branch_problem().unwrap();
            assert!(problem.contains("runtime segment"), "{problem}");
        }
        if slot_available {
            for command in [Command::FollowBranch(1), Command::OpenBranchSlot(1)] {
                assert_eq!(
                    editor.dispatch(command).unwrap(),
                    Effect::PositionViewport(slot),
                    "{failure}"
                );
                assert_eq!((editor.cursor(), editor.mode()), (slot, ViewMode::Hex));
                editor.dispatch(Command::ReturnBranch).unwrap();
            }
        } else {
            assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
            assert_eq!(editor.navigation_order(), history);
        }
        assert_eq!((editor.cursor(), editor.mode()), (entry, ViewMode::Code));
        editor.dispatch(Command::Goto(target)).unwrap();
        assert_eq!(
            find_reference(&mut editor, 3),
            SearchProgress::NotFound,
            "{failure}"
        );
        editor.dispatch(Command::Goto(slot)).unwrap();
        assert_eq!(
            find_reference(&mut editor, 3),
            if slot_available {
                SearchProgress::Found(entry)
            } else {
                SearchProgress::NotFound
            },
            "{failure}"
        );
        cases += 1;
    }

    // Only the bytes that load from 0100h to FFFFh are addressable.
    for slot_ip in [0xfffe, 0xffff] {
        let mut bytes = com_slot(0x26, false);
        put16(&mut bytes, 3, slot_ip);
        bytes.resize(0xff04, 0x90);
        put16(&mut bytes, usize::from(slot_ip) - 0x100, 0x110);
        let mut editor = com_editor(bytes, false);
        let expected = slot_ip == 0xfffe;
        let row = &editor.code_viewport(entry, 1).unwrap()[0];
        assert_eq!(row.operand.is_some(), expected);
        assert_eq!(row.branch_target().is_some(), expected);
        editor.dispatch(Command::Goto(target)).unwrap();
        assert_eq!(
            find_reference(&mut editor, 65536),
            if expected {
                SearchProgress::Found(entry)
            } else {
                SearchProgress::NotFound
            }
        );
        cases += 1;
    }

    for (source, expected) in [(0xfefb, true), (0xfefc, false)] {
        let template = com_slot(0x26, false);
        let mut bytes = vec![0x90; 0xff04];
        bytes[8..24].copy_from_slice(&template[8..]);
        bytes[source..source + 5].copy_from_slice(&template[..5]);
        let mut editor = com_editor(bytes, true);
        let source = FileOffset::new(source as u64);
        let row = &editor.code_viewport(source, 1).unwrap()[0];
        assert_eq!(row.operand.is_some(), expected);
        assert_eq!(row.branch_target().is_some(), expected);
        editor.dispatch(Command::Goto(target)).unwrap();
        assert_eq!(
            find_reference(&mut editor, 65536),
            if expected {
                SearchProgress::Found(source)
            } else {
                SearchProgress::NotFound
            }
        );
        cases += 1;
    }

    let mut editor = com_editor(com_slot(0x26, false), true);
    let changed = FileOffset::new(20);
    editor.dispatch(Command::Goto(target)).unwrap();
    assert_eq!(find_reference(&mut editor, 5), SearchProgress::Found(entry));
    editor
        .document_mut()
        .overwrite(slot, &0x114_u16.to_le_bytes())
        .unwrap();
    assert!(editor.dispatch(Command::NextReference).is_err());
    editor.dispatch(Command::Goto(entry)).unwrap();
    assert_eq!(
        editor.dispatch(Command::FollowBranch(1)).unwrap(),
        Effect::PositionViewport(changed)
    );
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert!(editor.document_mut().undo().unwrap());
    assert_eq!(
        editor.dispatch(Command::FollowBranch(1)).unwrap(),
        Effect::PositionViewport(target)
    );
    cases + 1
}

fn com_slot(opcode: u8, wide: bool) -> Vec<u8> {
    let mut bytes = vec![0x90; 24];
    let mut source = vec![0x2e];
    if wide {
        source.push(0x66);
    }
    source.extend([0xff, opcode, 0x08, 0x01]);
    bytes[..source.len()].copy_from_slice(&source);
    put32(&mut bytes, 8, 0x110);
    bytes[16] = 0xc3;
    bytes[20] = 0xc3;
    bytes
}

fn com_editor(bytes: Vec<u8>, hiew: bool) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    if hiew {
        editor = editor.with_hiew_x86_decode();
    }
    editor.dispatch(Command::SetDosCom(true)).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
}

fn code_editor(bytes: Vec<u8>) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::GotoEntry).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
}

fn find_reference(editor: &mut Editor<MemorySource>, budget: usize) -> SearchProgress {
    editor.dispatch(Command::FindReferences).unwrap();
    for _ in 0..editor.document().len() {
        let step = editor.step_search(budget).unwrap().unwrap();
        if !matches!(step, SearchProgress::Pending { .. }) {
            return step;
        }
    }
    panic!("DOS reference scan failed to advance");
}
