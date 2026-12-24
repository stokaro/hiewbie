//! Generated ELF program tables exercise both directions of address mapping.
use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, ReferenceKind, ReferenceListProgress,
    SearchProgress, ViewMode, instructions::DecodeMode,
};

const FILE: usize = 0x100;
const VA: u64 = 0x40_1000;

/// Each region records its file offset, virtual address, file size, and memory size.
fn image(machine: u16, regions: &[(u64, u64, u64, u64)]) -> Vec<u8> {
    let mut bytes = vec![0x90; FILE + 0x20];
    bytes[..FILE].fill(0);
    bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    for (at, value) in [
        (16, 2),
        (18, machine),
        (52, 64),
        (54, 56),
        (56, regions.len() as u16),
    ] {
        bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }
    bytes[20] = 1;
    bytes[24..32].copy_from_slice(&VA.to_le_bytes());
    bytes[32] = 64;
    for (index, &(file, address, file_size, memory_size)) in regions.iter().enumerate() {
        let start = 64 + index * 56;
        bytes[start] = 1; // PT_LOAD
        bytes[start + 4] = 5; // Read and execute.
        for (index, value) in [file, address, address, file_size, memory_size, 1]
            .into_iter()
            .enumerate()
        {
            let at = start + 8 + 8 * index;
            bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
        }
    }
    bytes
}

pub fn check() -> usize {
    let mut cases = 0;
    for (name, regions, first) in [
        (
            "adjacent",
            [(0x100, VA, 1, 1), (0x101, VA + 1, 15, 15)],
            true,
        ),
        (
            "discontinuous",
            [(0x100, VA, 1, 1), (0x101, VA + 0x101, 15, 15)],
            false,
        ),
        (
            "aliased opcode",
            [(0x100, VA, 16, 16), (0x110, VA, 4, 4)],
            false,
        ),
        (
            "aliased operand",
            [(0x100, VA, 16, 16), (0x110, VA + 1, 1, 1)],
            false,
        ),
        (
            "zero-fill alias",
            [(0x100, VA, 16, 16), (0x110, VA + 1, 0, 1)],
            false,
        ),
        (
            "physical alias",
            [(0x100, VA, 16, 16), (0x101, VA + 0x101, 1, 1)],
            false,
        ),
    ] {
        let mut bytes = image(62, &regions);
        bytes[FILE..FILE + 2].copy_from_slice(&[0xeb, 4]); // JMP to FILE+6.
        bytes[FILE + 8..FILE + 10].copy_from_slice(&[0xeb, 0xfc]); // JMP back to FILE+6.
        let mut expected = Vec::new();
        if first {
            expected.push((FILE, &[0xeb, 4][..], ReferenceKind::Branch));
        }
        expected.push((FILE + 8, &[0xeb, 0xfc][..], ReferenceKind::Branch));
        cases += check_reference_list(&bytes, DecodeMode::X86_64, FILE + 6, &expected, name);
    }

    let mut a64 = image(183, &[(0x100, VA, 2, 2), (0x102, VA + 2, 14, 14)]);
    // LLVM MC AArch64: 'b #8', 'nop', 'ret'.
    a64[FILE..FILE + 12]
        .copy_from_slice(&[2, 0, 0, 0x14, 0x1f, 0x20, 3, 0xd5, 0xc0, 3, 0x5f, 0xd6]);
    cases += check_reference_list(
        &a64,
        DecodeMode::Aarch64,
        FILE + 8,
        &[(FILE, &[2, 0, 0, 0x14], ReferenceKind::Branch)],
        "split A64 branch",
    );

    for (mask, expected) in [
        (
            0x08,
            &[(FILE + 2, &[1, 0xe0][..], ReferenceKind::Branch)][..],
        ),
        (0x04, &[][..]),
    ] {
        let mut thumb = image(62, &[(0x100, VA, 2, 2), (0x102, VA + 2, 14, 14)]);
        // IT EQ or ITT EQ, B to FILE+8, then three NOPs.
        thumb[FILE..FILE + 10].copy_from_slice(&[mask, 0xbf, 1, 0xe0, 0, 0xbf, 0, 0xbf, 0, 0xbf]);
        // Bytewise scanning intentionally has no IT state. Test the aligned query only.
        cases += check_reference_list(
            &thumb,
            DecodeMode::Thumb,
            FILE + 8,
            expected,
            "split Thumb IT",
        );
    }
    let a64_branch = 0x1400_0002_u32.to_le_bytes(); // b #8
    let a64_address = 0x1000_0020_u32.to_le_bytes(); // adr x0, #4
    for (name, backed, expected) in [("complete", 12, true), ("partly zero-filled", 9, false)] {
        let mut bytes = image(183, &[(FILE as u64, VA, backed, 12)]);
        bytes[FILE..FILE + 4].copy_from_slice(&a64_branch);
        bytes[FILE + 4..FILE + 8].copy_from_slice(&a64_address);
        bytes[FILE + 8..FILE + 12].copy_from_slice(&0xd65f_03c0_u32.to_le_bytes());
        let mut hits = Vec::new();
        if expected {
            hits.push((FILE, a64_branch.as_slice(), ReferenceKind::Branch));
        }
        hits.push((FILE + 4, a64_address.as_slice(), ReferenceKind::PcRelative));
        cases += check_reference_list(&bytes, DecodeMode::Aarch64, FILE + 8, &hits, name);
    }
    for (name, backed, expected) in [
        ("wide Thumb target", 8, true),
        ("half a Thumb target", 6, false),
    ] {
        let mut bytes = image(62, &[(FILE as u64, VA, backed, 8)]);
        // B to a wide instruction at FILE+4.
        bytes[FILE..FILE + 8].copy_from_slice(&[0, 0xe0, 0xc0, 0x46, 0, 0xf0, 0, 0xf8]);
        let hits = [(FILE, &[0, 0xe0][..], ReferenceKind::Branch)];
        cases += check_reference_list(
            &bytes,
            DecodeMode::Thumb,
            FILE + 4,
            if expected { &hits } else { &[] },
            name,
        );
    }

    let arm_literal = 0xe59f_f000_u32.to_le_bytes(); // ldr pc, [pc, #0]
    for (name, backed, expected) in [
        ("complete ARM pointer", 12, true),
        ("partial ARM pointer", 9, false),
    ] {
        let mut bytes = image(62, &[(FILE as u64, VA, backed, 12)]);
        bytes[FILE..FILE + 4].copy_from_slice(&arm_literal);
        let hits = [(FILE, arm_literal.as_slice(), ReferenceKind::PcRelative)];
        cases += check_reference_list(
            &bytes,
            DecodeMode::Arm,
            FILE + 8,
            if expected { &hits } else { &[] },
            name,
        );
    }

    let x86_jmp = [0xff, 0x25, 0x0a, 0, 0, 0]; // JMP [RIP + 10] to the slot at FILE+16.
    let x86_mov = [0x8b, 0x05, 0x04, 0, 0, 0]; // MOV EAX, [RIP + 4] to the same address.
    for (name, backed, expected) in [
        ("complete x86 pointer", 24, true),
        ("partial x86 pointer", 17, false),
    ] {
        let mut bytes = image(62, &[(FILE as u64, VA, backed, 24)]);
        bytes[FILE..FILE + 6].copy_from_slice(&x86_jmp);
        bytes[FILE + 6..FILE + 12].copy_from_slice(&x86_mov);
        let mut hits = Vec::new();
        if expected {
            hits.push((FILE, x86_jmp.as_slice(), ReferenceKind::PcRelative));
        }
        hits.push((FILE + 6, x86_mov.as_slice(), ReferenceKind::PcRelative));
        cases += check_reference_list(&bytes, DecodeMode::X86_64, FILE + 16, &hits, name);
    }
    cases
}

fn check_reference_list(
    bytes: &[u8],
    mode: DecodeMode,
    target: usize,
    expected: &[(usize, &[u8], ReferenceKind)],
    name: &str,
) -> usize {
    let offset = |offset: usize| FileOffset::new(offset as u64);
    let mut cases = 0;
    for (budget, bytewise) in [(1, false), (2, false), (128, false), (1, true)] {
        if bytewise && mode == DecodeMode::Thumb {
            continue;
        }
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), true);
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(offset(target))).unwrap();
        if bytewise {
            editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
        }
        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: None,
            })
            .unwrap();
        for _ in 0..bytes.len() {
            if editor.step_reference_list(budget).unwrap() != ReferenceListProgress::Scanning {
                break;
            }
        }
        let list = editor.reference_list().unwrap();
        assert_eq!(list.progress(), ReferenceListProgress::Complete, "{name}");
        let hits: Vec<_> = list
            .hits()
            .iter()
            .map(|hit| {
                assert_eq!(hit.instruction_mode, Some(mode), "{name}");
                (hit.source.offset.get() as usize, hit.bytes(), hit.kind)
            })
            .collect();
        assert_eq!(
            hits, expected,
            "{name}, budget {budget}, bytewise {bytewise}"
        );
        assert_eq!(editor.cursor(), offset(target), "{name}");
        assert!(!editor.document().is_dirty(), "{name}");
        cases += 1;
    }
    cases
}

pub fn check_hiew_hint_references() -> usize {
    let start = FileOffset::new(FILE as u64);
    let branch = FileOffset::new((FILE + 0x10) as u64);
    let target = FileOffset::new((FILE + 0x18) as u64);
    for (opcode, modrm) in [(0x0d, 0x05), (0x18, 0x05), (0x18, 0x3d), (0x1f, 0x05)] {
        let mut bytes = image(62, &[(FILE as u64, VA, 0x20, 0x20)]);
        bytes[FILE..FILE + 7].copy_from_slice(&[0x0f, opcode, modrm, 0x11, 0, 0, 0]);
        bytes[FILE + 0x10..FILE + 0x12].copy_from_slice(&[0xeb, 0x06]);
        let mut editor =
            Editor::new(Document::new(MemorySource::new(bytes)), true).with_hiew_x86_decode();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(target)).unwrap();
        for (command, source) in [
            (Command::FindReferences, start),
            (Command::NextReference, branch),
        ] {
            editor.dispatch(command).unwrap();
            let result = (0..4)
                .map(|_| editor.step_search(1024).unwrap())
                .find(|progress| !matches!(progress, Some(SearchProgress::Pending { .. })))
                .flatten();
            assert_eq!(
                result,
                Some(SearchProgress::Found(source)),
                "{opcode:02x}/{modrm:02x}"
            );
        }
    }
    8
}

/// Only the branch at 0x20 lies in the marked range. Both branches reach 0x30.
pub fn check_selection_scope() -> usize {
    use hiewbie_core::{ReferenceDomain, ReferenceScope};

    let mut cases = 0;
    for (mode, outside, inside) in [
        (DecodeMode::X86_16, &[0xeb, 0x1e][..], &[0xeb, 0x0e][..]),
        (DecodeMode::X86_32, &[0xeb, 0x1e], &[0xeb, 0x0e]),
        (DecodeMode::X86_64, &[0xeb, 0x1e], &[0xeb, 0x0e]),
        // A32 uses PC + 8, Thumb uses PC + 4, A64 uses the instruction address.
        (DecodeMode::Arm, &[6, 0, 0, 0xea], &[2, 0, 0, 0xea]),
        (DecodeMode::Thumb, &[14, 0xe0], &[6, 0xe0]),
        (DecodeMode::Aarch64, &[8, 0, 0, 0x14], &[4, 0, 0, 0x14]),
    ] {
        let mut bytes = vec![0; 0x40];
        bytes[0x10..0x10 + outside.len()].copy_from_slice(outside);
        bytes[0x20..0x20 + inside.len()].copy_from_slice(inside);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        let start = FileOffset::new(0x20);
        let target = FileOffset::new(0x30);
        for at in [start, FileOffset::new(0x27)] {
            editor.dispatch(Command::Goto(at)).unwrap();
            editor.dispatch(Command::ToggleBlock).unwrap();
        }
        let selection = editor.block_selection().unwrap();
        editor.dispatch(Command::Goto(target)).unwrap();
        for bytewise in [false, true] {
            if bytewise {
                editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
                assert!(editor.reference_list().is_none());
            }
            editor
                .dispatch(Command::OpenReferenceList {
                    scope: Some(ReferenceScope::Selection),
                    raw_pointers: Some(false),
                })
                .unwrap();
            for _ in 0..64 {
                if editor.step_reference_list(1).unwrap() != ReferenceListProgress::Scanning {
                    break;
                }
            }
            let list = editor.reference_list().unwrap();
            assert_eq!(list.progress(), ReferenceListProgress::Complete, "{mode}");
            let query = list.query();
            assert_eq!(query.domain, ReferenceDomain::Raw);
            assert_eq!(query.scope, ReferenceScope::Selection);
            assert_eq!((query.range.offset, query.range.len), (start, 8));
            assert_eq!(query.destination.get(), 0x30);
            assert_eq!(query.bytewise, bytewise);
            assert_eq!(query.source_modes(), &[mode]);
            let starts = if bytewise {
                "Every addressable byte is a candidate"
            } else if mode.is_x86() {
                "Decode forward from scope start"
            } else {
                "ISA-aligned starts from scope start"
            };
            assert_eq!(query.instruction_starts(), starts);
            assert_eq!(
                query.classes(),
                if mode.is_x86() {
                    "Branch"
                } else {
                    "Branch, PC-relative"
                }
            );
            assert_eq!(list.hits().len(), 1, "{mode}, bytewise {bytewise}");
            let hit = &list.hits()[0];
            assert_eq!(hit.source.offset, start);
            assert_eq!(hit.bytes(), inside);
            assert_eq!(hit.kind, ReferenceKind::Branch);
            assert_eq!(hit.instruction_mode, Some(mode));
            editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
            assert_eq!((editor.cursor(), editor.mode()), (start, ViewMode::Code));
            editor.dispatch(Command::ReturnNavigation).unwrap();
            assert_eq!((editor.cursor(), editor.mode()), (target, ViewMode::Code));
            assert_eq!(editor.block_selection(), Some(selection));
            assert_eq!(editor.document().source().as_slice(), &bytes);
            assert_eq!(editor.document().generation(), 0);
            cases += 1;
        }
    }
    cases
}

pub fn check_branch_navigation() -> usize {
    use hiewbie_core::{BookmarkViewport, Effect};

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Alias {
        None,
        Source,
        Slot,
        Target,
    }
    use Alias::{None as Unique, Slot, Source, Target};

    let source = FileOffset::new(FILE as u64);
    let slot = FileOffset::new((FILE + 8) as u64);
    let destination = FileOffset::new((FILE + 0x14) as u64);
    let origin = BookmarkViewport {
        top: source,
        column: 2,
    };
    let primary = (0x100, VA, 0x18, 0x18);
    let mut cases = 0;
    for (name, extra, alias) in [
        ("unique", (0x118, VA + 0x30, 1, 1), Unique),
        ("virtual source alias", (0x118, VA, 6, 6), Source),
        ("virtual source tail alias", (0x118, VA + 3, 1, 1), Source),
        (
            "physical source tail alias",
            (0x103, VA + 0x30, 1, 1),
            Source,
        ),
        ("virtual slot tail alias", (0x118, VA + 9, 1, 1), Slot),
        ("physical slot tail alias", (0x109, VA + 0x30, 1, 1), Slot),
        (
            "zero-fill destination alias",
            (0x118, VA + 0x14, 0, 1),
            Target,
        ),
        (
            "physical destination alias",
            (0x114, VA + 0x30, 1, 1),
            Target,
        ),
    ] {
        let mut bytes = image(62, &[primary, extra]);
        // JMP [RIP + 2], slot at FILE+8, destination at FILE+0x14.
        bytes[FILE..FILE + 6].copy_from_slice(&[0xff, 0x25, 2, 0, 0, 0]);
        bytes[FILE + 8..FILE + 16].copy_from_slice(&(VA + 0x14).to_le_bytes());
        bytes[FILE + 0x14] = 0xc3;
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), true);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(source)).unwrap();
        editor.set_navigation_viewport(origin);
        let row = &editor.code_viewport(source, 1).unwrap()[0];
        assert_eq!(row.branch_number.is_some(), alias != Source, "{name}");
        assert_eq!(row.indirect_target.is_some(), alias == Unique, "{name}");
        let check_error = |error: hiewbie_core::Error| {
            let error = error.to_string();
            assert!(
                error.contains("overlapping mappings") || error.contains("ambiguous file mapping"),
                "{name}: {error}"
            );
        };
        let order_before_slot = editor.navigation_order();
        if alias == Target || alias == Unique {
            assert_eq!(
                editor.dispatch(Command::OpenBranchSlot(1)).unwrap(),
                Effect::PositionViewport(slot),
                "{name}"
            );
            assert_eq!(
                (editor.cursor(), editor.mode()),
                (slot, ViewMode::Hex),
                "{name}"
            );
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(
                (editor.cursor(), editor.mode()),
                (source, ViewMode::Code),
                "{name}"
            );
        } else {
            check_error(editor.dispatch(Command::OpenBranchSlot(1)).unwrap_err());
            assert_eq!(editor.navigation_order(), order_before_slot, "{name}");
        }
        let order = editor.navigation_order();
        editor.set_navigation_viewport(origin);
        let effect = editor.dispatch(Command::FollowBranch(1));
        if alias == Unique {
            assert_eq!(effect.unwrap(), Effect::None);
            assert_eq!(
                (editor.cursor(), editor.mode()),
                (destination, ViewMode::Code)
            );
            assert_eq!(
                editor.dispatch(Command::ReturnBranch).unwrap(),
                Effect::RestoreNavigation(origin)
            );
        } else if alias == Target {
            // The slot is checked, its destination is not: the key opens it.
            assert_eq!(effect.unwrap(), Effect::PositionViewport(slot), "{name}");
            assert_eq!((editor.cursor(), editor.mode()), (slot, ViewMode::Hex));
            editor.dispatch(Command::ReturnBranch).unwrap();
        } else {
            check_error(effect.unwrap_err());
            assert_eq!(editor.navigation_order(), order, "{name}");
            assert!(editor.dispatch(Command::ReturnBranch).is_err(), "{name}");
        }
        assert_eq!(
            (editor.cursor(), editor.mode()),
            (source, ViewMode::Code),
            "{name}"
        );
        if alias == Source {
            // An explicit raw interpretation can inspect and follow the same bytes.
            editor.dispatch(Command::SetRaw(true)).unwrap();
            editor
                .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
                .unwrap();
            editor
                .dispatch(Command::SetRawBase(
                    hiewbie_core::formats::VirtualAddress::new(VA - FILE as u64),
                ))
                .unwrap();
            assert_eq!(
                editor.code_viewport(source, 1).unwrap()[0]
                    .instruction
                    .bytes(),
                &bytes[FILE..FILE + 6]
            );
            editor.dispatch(Command::FollowBranch(1)).unwrap();
            assert_eq!(editor.cursor(), destination, "{name}");
        }
        assert_eq!(editor.document().source().as_slice(), &bytes);
        cases += 1;
    }

    // A non-PE direct branch must also reject the inverse physical alias.
    let mut bytes = image(62, &[primary, (0x114, VA + 0x30, 1, 1)]);
    bytes[FILE..FILE + 2].copy_from_slice(&[0xeb, 0x12]);
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), true);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::Goto(source)).unwrap();
    editor.code_viewport(source, 1).unwrap();
    let order = editor.navigation_order();
    assert!(
        editor
            .dispatch(Command::FollowBranch(1))
            .unwrap_err()
            .to_string()
            .contains("overlapping mappings")
    );
    assert_eq!((editor.cursor(), editor.mode()), (source, ViewMode::Code));
    assert_eq!(editor.navigation_order(), order);
    assert!(editor.dispatch(Command::ReturnBranch).is_err());
    cases + 1
}
