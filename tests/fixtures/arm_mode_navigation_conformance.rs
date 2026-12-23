//! ARM/Thumb navigation across the end of an ELF mapping-symbol section.
use hiewbie_core::assembly::AssemblyError;
use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{AddressOperand, ArmRevision, DecodeMode, DecodeStatus};
use hiewbie_core::{
    Command, Document, Editor, Error, FileOffset, InstructionSearchPart, InstructionSearchStep,
    MemorySource, ReferenceKind, ReferenceListProgress, SearchProgress, ViewMode,
};

const ARM_ENTRY: usize = 0x100;
const THUMB_START: usize = 0x104;
const ARM_TAIL: usize = 0x108;
const DESTINATION: usize = 0x110;
const IMAGE_ADDRESS: u32 = 0x1000;

/// Override a mapped Thumb entry, then return to automatic mode without
/// moving the cursor. The first row must use the new width immediately.
pub fn check_mode_switches() -> usize {
    let mut cases = 0;
    for (data, order) in [
        (Endian::Little, Endian::Little),
        (Endian::Big, Endian::Big),
        (Endian::Big, Endian::Little),
    ] {
        let bytes = fixture(data, order, IMAGE_ADDRESS, 0xe1a0_0000, [0x2007, 0x46c0]);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::SetArmRevision(Some(ArmRevision::V6)))
            .unwrap();
        let cursor = FileOffset::new(THUMB_START as u64);
        editor.dispatch(Command::Goto(cursor)).unwrap();
        for profile in [
            None,
            Some(DecodeMode::Arm),
            Some(DecodeMode::Thumb),
            Some(DecodeMode::Arm),
            None,
        ] {
            editor.dispatch(Command::SetDecodeMode(profile)).unwrap();
            let mode = profile.unwrap_or(DecodeMode::Thumb);
            let width = if mode == DecodeMode::Arm { 4 } else { 2 };
            let rows = editor.code_rows(2).unwrap();
            assert_eq!(editor.decode_mode_override(), profile);
            assert_eq!(editor.decode_context().endian, order);
            assert_eq!(editor.cursor(), cursor);
            assert_eq!(rows[0].mode, Some(mode));
            assert_eq!(rows[0].offset, cursor);
            assert_eq!(
                rows[0].instruction.bytes(),
                &bytes[THUMB_START..THUMB_START + width]
            );
            assert_eq!(rows[1].offset.get() as usize, THUMB_START + width);
            if mode == DecodeMode::Thumb {
                assert_eq!(rows[0].instruction.text, "movs r0, 0x7");
            }
            // Assemble follows the row, also where a mapping symbol gives it.
            let (register_move, required) = if mode == DecodeMode::Arm {
                (word32(0xe1a0_8008, order).to_vec(), ArmRevision::V6K)
            } else {
                (word16(0x46c0, order).to_vec(), ArmRevision::V6T2)
            };
            assert_eq!(
                editor.assemble_at_cursor("mov r8, r8").unwrap(),
                [register_move]
            );
            assert!(matches!(
                editor.assemble_at_cursor("nop"),
                Err(Error::Assembly(AssemblyError::RequiresArm(version))) if version == required
            ));
            assert_eq!(editor.document().generation(), 0);
            assert!(!editor.document().is_dirty());
            cases += 1;
        }
    }
    cases
}

/// Each instruction set has the bytes of a match in the region of the other
/// one. An instruction search stops only in its own regions.
pub fn check_instruction_search() -> usize {
    let mut cases = 0;
    for (data, order) in [
        (Endian::Little, Endian::Little),
        (Endian::Big, Endian::Big),
        (Endian::Big, Endian::Little),
    ] {
        let halves = match order {
            Endian::Little => [0x0000, 0xe1a0],
            Endian::Big => [0xe1a0, 0x0000],
        };
        for (mode, source, tail, code, hits) in [
            (
                DecodeMode::Arm,
                "mov r0, r0",
                0xe1a0_0000,
                halves,
                &[ARM_ENTRY, ARM_TAIL][..],
            ),
            (
                DecodeMode::Thumb,
                "movs r0, 7",
                0x2007_2007,
                [0x46c0, 0x2007],
                &[THUMB_START + 2, DESTINATION],
            ),
        ] {
            let bytes = fixture(data, order, IMAGE_ADDRESS, tail, code);
            for step in [InstructionSearchStep::Command, InstructionSearchStep::Byte] {
                let mut editor =
                    Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
                editor
                    .dispatch(Command::Goto(FileOffset::new(ARM_ENTRY as u64)))
                    .unwrap();
                let mut request = editor
                    .instruction_search_request(
                        &[InstructionSearchPart {
                            source: source.into(),
                            candidate: 0,
                        }],
                        mode,
                        step,
                    )
                    .unwrap();
                request.scope = Some(
                    FileOffset::new(ARM_ENTRY as u64)..FileOffset::new(DESTINATION as u64 + 4),
                );
                editor.start_search(request);
                let finish = |editor: &mut Editor<MemorySource>| {
                    (0..512)
                        .map(|_| editor.step_search(16).unwrap().unwrap())
                        .find(|progress| !matches!(progress, SearchProgress::Pending { .. }))
                        .unwrap()
                };
                for hit in hits {
                    assert_eq!(
                        finish(&mut editor),
                        SearchProgress::Found(FileOffset::new(*hit as u64)),
                        "{mode} {order:?} {step:?}"
                    );
                    editor.repeat_search();
                }
                assert_eq!(finish(&mut editor), SearchProgress::NotFound);
                cases += 1;
            }
        }
    }
    cases
}

pub fn check() -> usize {
    let mut cases = 0;
    for (data_order, instruction_order) in [
        (Endian::Little, Endian::Little),
        (Endian::Big, Endian::Big),
        (Endian::Big, Endian::Little),
    ] {
        // The classic ADD needs an image at VA zero so that doubling
        // its PC lands in this small load region at file offset 0x110.
        for (image_address, source, arm_tail, thumb_code) in [
            (IMAGE_ADDRESS, THUMB_START, 0xe1a0_0000, [0xe004, 0x46c0]),
            (IMAGE_ADDRESS, ARM_TAIL, 0xfa00_0000, [0x46c0, 0x46c0]),
            (0, THUMB_START, 0xe1a0_0000, [0x44ff, 0x4578]),
        ] {
            let bytes = fixture(
                data_order,
                instruction_order,
                image_address,
                arm_tail,
                thumb_code,
            );
            let origin = FileOffset::new(THUMB_START as u64);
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
                VirtualAddress::new(u64::from(image_address) + (DESTINATION - ARM_ENTRY) as u64)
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
                "{data_order:?}, {instruction_order:?}, source={source:#x}"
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
            let source_width = if source == ARM_TAIL { 4 } else { 2 };
            assert_eq!(hits[0].bytes(), &bytes[source..source + source_width]);
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(editor.cursor(), origin);
            assert_eq!(editor.decode_context(), context);
            assert_eq!(editor.decode_mode_override(), None);
            assert!(!editor.document().is_dirty());
            if thumb_code[0] == 0x44ff {
                let rows = editor.code_rows(2).unwrap();
                assert_eq!(rows[0].instruction.text, "add pc, pc");
                assert_eq!(rows[1].instruction.text, "cmp r0, pc");
                assert!(rows[1].branch_target().is_none());
                editor
                    .dispatch(Command::SetArmRevision(Some(ArmRevision::V6T2)))
                    .unwrap();
                assert!(editor.reference_list().is_none());
                assert!(editor.dispatch(Command::ReturnBranch).is_err());
                assert_eq!(editor.cursor(), origin);
                let rows = editor.code_rows(2).unwrap();
                for (index, row) in rows.iter().enumerate() {
                    let start = THUMB_START + index * 2;
                    assert_eq!(row.instruction.bytes(), &bytes[start..start + 2]);
                    assert_eq!(row.instruction.status, DecodeStatus::InvalidEncoding);
                    assert!(row.branch_target().is_none());
                }
            }
            cases += 1;
        }
    }
    cases
}

pub fn check_a32_multiply_navigation() -> usize {
    check_a32_integer_navigation(
        0xe00f_0593,
        0xe002_0593,
        "mul r2, r3, r5",
        Some(ArmRevision::V6),
    )
}

pub fn check_a32_media_navigation() -> usize {
    check_a32_integer_navigation(
        0xe16e_1f13,
        0xe16f_1f13,
        "clz r1, r3",
        Some(ArmRevision::V6),
    )
}

pub fn check_a32_bit_field_navigation() -> usize {
    check_a32_integer_navigation(
        0x17df_fe13,
        0x17df_2e13,
        "bfine r2, r3, 0x1c, 0x4",
        Some(ArmRevision::V6T2),
    ) + check_a32_integer_navigation(
        0xe30f_fedc,
        0xe30f_3edc,
        "movw r3, 0xfedc",
        Some(ArmRevision::V6T2),
    )
}

pub fn check_a32_register_branch_navigation() -> usize {
    check_a32_integer_navigation(0xe12e_ff1f, 0xe12f_ff1f, "bx pc", Some(ArmRevision::V6))
}

pub fn check_a32_monitor_call_navigation() -> usize {
    check_a32_integer_navigation(0xe161_0071, 0xe160_0071, "smc 0x1", None)
}

pub fn check_cp15_memory_navigation() -> usize {
    let target = FileOffset::new(DESTINATION as u64);
    let data_operand = AddressOperand::Memory(VirtualAddress::new(0x1010));
    let mut cases = 0;
    for (data_order, instruction_order) in [
        (Endian::Little, Endian::Little),
        (Endian::Big, Endian::Big),
        (Endian::Big, Endian::Little),
    ] {
        for (mode, revision, start) in [
            (DecodeMode::Arm, ArmRevision::V6, ARM_ENTRY),
            (DecodeMode::Thumb, ArmRevision::V6T2, THUMB_START),
        ] {
            // LDC p6, c4, [pc, #8] at either source refers to VA 0x1010.
            // The neighboring A32 LDR supplies a second hit at that address.
            let source = FileOffset::new(start as u64);
            let load = 0xe59f_0000;
            let mut input = fixture(data_order, instruction_order, IMAGE_ADDRESS, load, [0; 2]);
            let (stored, cp_byte) = if mode == DecodeMode::Arm {
                (word32(0xed9f_4602, instruction_order), 1)
            } else {
                let [a, b] = word16(0xed9f, instruction_order);
                let [c, d] = word16(0x4602, instruction_order);
                ([a, b, c, d], 3)
            };
            let cp_byte = if instruction_order == Endian::Little {
                cp_byte
            } else {
                2
            };
            input[start..start + 4].copy_from_slice(&stored);
            let load_bytes = word32(load, instruction_order);
            let mut editor = Editor::new(Document::new(MemorySource::new(input.clone())), false);
            for command in [
                Command::SetMode(ViewMode::Code),
                Command::SetArmRevision(Some(revision)),
                Command::Goto(source),
            ] {
                editor.dispatch(command).unwrap();
            }
            let row = &editor.code_rows(1).unwrap()[0];
            assert_eq!(row.instruction.text, "ldc p6, c4, [pc, 0x8]");
            assert_eq!(row.operand, Some(data_operand));
            assert_eq!(row.instruction.bytes(), stored);
            assert_eq!(editor.decode_context().endian, instruction_order);
            assert_eq!(editor.executable().unwrap().endian, data_order);
            pc_relative_references(&mut editor, target, Some((source, &stored)), &load_bytes);
            editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
            assert_eq!(editor.cursor(), source);
            assert_eq!(editor.decode_context().mode, Some(mode));
            editor.dispatch(Command::ReturnNavigation).unwrap();
            assert_eq!(editor.cursor(), target);

            let mut reserved = stored;
            reserved[cp_byte] = 0x4f; // Move the memory operation from CP6 to CP15.
            editor
                .dispatch(Command::Goto(FileOffset::new((start + cp_byte) as u64)))
                .unwrap();
            editor.dispatch(Command::BeginEdit).unwrap();
            editor
                .dispatch(Command::WriteByte(reserved[cp_byte]))
                .unwrap();
            assert!(editor.reference_list().is_none());
            editor.dispatch(Command::Goto(source)).unwrap();
            let rows = editor.code_rows(2).unwrap();
            assert_eq!(rows[0].instruction.status, DecodeStatus::InvalidEncoding);
            assert_eq!(rows[0].instruction.bytes(), reserved);
            assert!(rows[0].operand.is_none());
            assert!(rows[0].branch_number.is_none());
            assert_eq!(rows[1].offset.get(), (start + 4) as u64);
            editor.dispatch(Command::Undo).unwrap();
            assert!(editor.reference_list().is_none());
            editor.dispatch(Command::DiscardEdit).unwrap();
            pc_relative_references(&mut editor, target, Some((source, &stored)), &load_bytes);
            assert!(!editor.document().is_dirty());

            input[start..start + 4].copy_from_slice(&reserved);
            let mut editor = Editor::new(Document::new(MemorySource::new(input)), true);
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            editor
                .dispatch(Command::SetArmRevision(Some(revision)))
                .unwrap();
            pc_relative_references(&mut editor, target, None, &load_bytes);
            cases += 1;
        }
    }
    cases
}

pub fn check_a32_preload_navigation() -> usize {
    check_a32_preload(
        0xf5df_f000,
        "pld",
        &[Some(ArmRevision::V6), Some(ArmRevision::V6T2)],
    )
}

pub fn check_a32_pli_navigation() -> usize {
    check_a32_preload(0xf4df_f000, "pli", &[None])
}

fn check_a32_preload(word: u32, mnemonic: &str, revisions: &[Option<ArmRevision>]) -> usize {
    let source = FileOffset::new(ARM_ENTRY as u64);
    let target = FileOffset::new(DESTINATION as u64);
    let operand = AddressOperand::Memory(VirtualAddress::new(0x1010));
    let mut cases = 0;
    for (data_order, instruction_order) in [
        (Endian::Little, Endian::Little),
        (Endian::Big, Endian::Big),
        (Endian::Big, Endian::Little),
    ] {
        let mut bytes = fixture(
            data_order,
            instruction_order,
            IMAGE_ADDRESS,
            0xe59f_0000,
            [0; 2],
        );
        let preload = word32(word | 8, instruction_order);
        bytes[ARM_ENTRY..THUMB_START].copy_from_slice(&preload);
        // A look-alike instruction in a marked data range would have the same target.
        bytes[0x185] = b'd';
        bytes[THUMB_START..ARM_TAIL].copy_from_slice(&word32(word | 4, instruction_order));
        let load = word32(0xe59f_0000, instruction_order);

        for &revision in revisions {
            let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
            for command in [
                Command::SetMode(ViewMode::Code),
                Command::SetArmRevision(revision),
                Command::Goto(source),
            ] {
                editor.dispatch(command).unwrap();
            }
            let rows = editor.code_rows(3).unwrap();
            assert_eq!(rows[0].instruction.bytes(), preload);
            assert_eq!(rows[0].instruction.text, format!("{mnemonic} [pc, 0x8]"));
            assert_eq!(rows[0].operand, Some(operand));
            assert!(rows[0].branch_target().is_none());
            assert_eq!(rows[1].instruction.status, DecodeStatus::Data);
            assert_eq!(rows[2].operand, Some(operand));
            editor
                .dispatch(Command::FollowBranch(rows[0].branch_number.unwrap()))
                .unwrap();
            assert_eq!((editor.cursor(), editor.mode()), (target, ViewMode::Hex));
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!((editor.cursor(), editor.mode()), (source, ViewMode::Code));

            pc_relative_references(&mut editor, target, Some((source, &preload)), &load);
            editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
            assert_eq!(editor.cursor(), source);
            editor.dispatch(Command::ReturnNavigation).unwrap();
            assert_eq!(editor.cursor(), target);

            // Replace Rn=PC with Rn=R0 while preserving the displacement.
            let byte = if instruction_order == Endian::Little {
                2
            } else {
                1
            };
            editor
                .dispatch(Command::Goto(FileOffset::new((ARM_ENTRY + byte) as u64)))
                .unwrap();
            editor.dispatch(Command::BeginEdit).unwrap();
            editor
                .dispatch(Command::WriteByte(preload[byte] & 0xf0))
                .unwrap();
            assert!(editor.reference_list().is_none());
            editor.dispatch(Command::Goto(source)).unwrap();
            let rows = editor.code_rows(1).unwrap();
            assert_eq!(rows[0].instruction.text, format!("{mnemonic} [r0, 0x8]"));
            assert_eq!(rows[0].operand, None);
            editor.dispatch(Command::Undo).unwrap();
            assert!(!editor.document().is_dirty());
            editor.dispatch(Command::DiscardEdit).unwrap();
            pc_relative_references(&mut editor, target, Some((source, &preload)), &load);
            assert!(!editor.document().is_dirty());
            cases += 1;

            if revision.is_none() {
                for older_profile in [ArmRevision::V6, ArmRevision::V6T2] {
                    editor
                        .dispatch(Command::SetArmRevision(Some(older_profile)))
                        .unwrap();
                    assert!(editor.reference_list().is_none());
                    editor.dispatch(Command::Goto(source)).unwrap();
                    let rows = editor.code_rows(1).unwrap();
                    assert_eq!(rows[0].instruction.status, DecodeStatus::Unsupported);
                    assert_eq!(rows[0].instruction.bytes(), preload);
                    assert!(rows[0].branch_number.is_none() && rows[0].operand.is_none());
                    pc_relative_references(&mut editor, target, None, &load);
                    editor.dispatch(Command::SetArmRevision(None)).unwrap();
                    assert!(editor.reference_list().is_none());
                    pc_relative_references(&mut editor, target, Some((source, &preload)), &load);
                    cases += 1;
                }
            }
        }

        // A clean fixture with the edited register has only the load hit.
        let mut edited = bytes.clone();
        edited[ARM_ENTRY..THUMB_START]
            .copy_from_slice(&word32((word & !0x000f_0000) | 8, instruction_order));
        let mut editor = Editor::new(Document::new(MemorySource::new(edited)), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        pc_relative_references(&mut editor, target, None, &load);
        cases += 1;

        // Shrink the file-backed PT_LOAD while retaining a virtual-only tail.
        bytes[68..72].copy_from_slice(&word32(0x10, data_order));
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(source)).unwrap();
        let rows = editor.code_rows(1).unwrap();
        assert_eq!(rows[0].instruction.address_operand, Some(operand));
        assert_eq!(rows[0].operand, None);
        assert_eq!(rows[0].branch_number, None);
        assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
        assert_eq!(editor.cursor(), source);
        cases += 1;
    }
    cases
}

pub fn check_thumb_dual_navigation() -> usize {
    let source = FileOffset::new(THUMB_START as u64);
    let target = FileOffset::new(DESTINATION as u64);
    let operand = AddressOperand::Memory(VirtualAddress::new(0x1010));
    let mut cases = 0;
    for (data_order, instruction_order) in [
        (Endian::Little, Endian::Little),
        (Endian::Big, Endian::Big),
        (Endian::Big, Endian::Little),
    ] {
        let arm = 0xe59f_0000; // A32 LDR at 0x1008 also refers to 0x1010.
        let thumb = [0xe9df, 0x2302]; // LDRD r2, r3, [PC, #8] at 0x1004.
        let mut bytes = fixture(data_order, instruction_order, IMAGE_ADDRESS, arm, thumb);
        bytes[68..72].copy_from_slice(&word32(0x18, data_order));
        bytes[72..76].copy_from_slice(&word32(0x18, data_order));
        let source_bytes: &[u8; 4] = bytes[THUMB_START..ARM_TAIL].try_into().unwrap();
        let arm_bytes = word32(arm, instruction_order);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        for command in [
            Command::SetMode(ViewMode::Code),
            Command::SetArmRevision(Some(ArmRevision::V6T2)),
            Command::Goto(source),
        ] {
            editor.dispatch(command).unwrap();
        }
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows[0].instruction.bytes(), source_bytes);
        assert_eq!(rows[0].instruction.text, "ldrd r2, r3, [pc, 0x8]");
        assert_eq!(rows[0].operand, Some(operand));
        assert!(rows[0].branch_target().is_none());
        assert_eq!(rows[1].offset.get(), ARM_TAIL as u64);
        assert_eq!(editor.decode_context().endian, instruction_order);
        assert_eq!(editor.executable().unwrap().endian, data_order);
        editor
            .dispatch(Command::FollowBranch(rows[0].branch_number.unwrap()))
            .unwrap();
        assert_eq!((editor.cursor(), editor.mode()), (target, ViewMode::Hex));
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!((editor.cursor(), editor.mode()), (source, ViewMode::Code));

        pc_relative_references(
            &mut editor,
            target,
            Some((source, source_bytes)),
            &arm_bytes,
        );
        editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
        assert_eq!(editor.cursor(), source);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), target);

        let rt2_byte = if instruction_order == Endian::Little {
            3
        } else {
            2
        };
        editor
            .dispatch(Command::Goto(FileOffset::new(
                (THUMB_START + rt2_byte) as u64,
            )))
            .unwrap();
        editor.dispatch(Command::BeginEdit).unwrap();
        editor.dispatch(Command::WriteByte(0x22)).unwrap(); // Duplicate the destination.
        assert!(editor.reference_list().is_none());
        editor.dispatch(Command::Goto(source)).unwrap();
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows[0].instruction.status, DecodeStatus::InvalidEncoding);
        assert_eq!(rows[0].instruction.bytes().len(), 4);
        assert_eq!(rows[0].branch_number, None);
        assert_eq!(rows[1].operand, Some(operand));
        editor.dispatch(Command::Undo).unwrap();
        assert!(editor.reference_list().is_none());
        editor.dispatch(Command::DiscardEdit).unwrap();
        pc_relative_references(
            &mut editor,
            target,
            Some((source, source_bytes)),
            &arm_bytes,
        );

        editor
            .dispatch(Command::SetArmRevision(Some(ArmRevision::V6)))
            .unwrap();
        assert!(editor.reference_list().is_none());
        editor.dispatch(Command::Goto(source)).unwrap();
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows[0].instruction.bytes(), &source_bytes[..2]);
        assert_eq!(rows[0].operand, None);
        assert_eq!(rows[1].instruction.bytes(), &source_bytes[2..]);
        pc_relative_references(&mut editor, target, None, &arm_bytes);
        editor
            .dispatch(Command::SetArmRevision(Some(ArmRevision::V6T2)))
            .unwrap();
        assert!(editor.reference_list().is_none());
        pc_relative_references(
            &mut editor,
            target,
            Some((source, source_bytes)),
            &arm_bytes,
        );
        assert!(!editor.document().is_dirty());

        // Search the edited bytes through a separate read-only document.
        // The interactive F6 command requires a completed edit transaction.
        let mut edited = bytes.clone();
        edited[THUMB_START + rt2_byte] = 0x22;
        let mut editor = Editor::new(Document::new(MemorySource::new(edited)), true);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::SetArmRevision(Some(ArmRevision::V6T2)))
            .unwrap();
        pc_relative_references(&mut editor, target, None, &arm_bytes);
        cases += 1;
    }
    cases
}

fn pc_relative_references(
    editor: &mut Editor<MemorySource>,
    target: FileOffset,
    first_source: Option<(FileOffset, &[u8; 4])>,
    load: &[u8; 4],
) {
    editor.dispatch(Command::Goto(target)).unwrap();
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
    assert_eq!(hits.len(), 1 + usize::from(first_source.is_some()));
    assert!(hits.iter().all(|hit| hit.kind == ReferenceKind::PcRelative));
    let last = hits.last().unwrap();
    assert_eq!(last.source.offset, FileOffset::new(ARM_TAIL as u64));
    assert_eq!(last.bytes(), load);
    if let Some((source, bytes)) = first_source {
        assert_eq!(hits[0].source.offset, source);
        assert_eq!(hits[0].bytes(), bytes);
    }
}

fn check_a32_integer_navigation(
    invalid_word: u32,
    valid_word: u32,
    text: &str,
    revision: Option<ArmRevision>,
) -> usize {
    let origin = FileOffset::new(ARM_ENTRY as u64);
    let source = FileOffset::new(ARM_TAIL as u64);
    let target = FileOffset::new(DESTINATION as u64);
    let mut cases = 0;
    for (data_order, instruction_order) in [
        (Endian::Little, Endian::Little),
        (Endian::Big, Endian::Big),
        (Endian::Big, Endian::Little),
    ] {
        let mut bytes = fixture(
            data_order,
            instruction_order,
            IMAGE_ADDRESS,
            0xea00_0000,
            [0; 2],
        );
        bytes[0x185] = b'd'; // The middle mapping symbol changes from $t to $d.
        // The middle word would branch to the same destination if decoded.
        bytes[THUMB_START..ARM_TAIL].copy_from_slice(&word32(0xea00_0001, instruction_order));
        let invalid = word32(invalid_word, instruction_order);
        let valid = word32(valid_word, instruction_order);
        bytes[ARM_ENTRY..THUMB_START].copy_from_slice(&invalid);
        bytes[DESTINATION..DESTINATION + 4]
            .copy_from_slice(&word32(0xe1a0_0000, instruction_order));

        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        for command in [
            Command::SetMode(ViewMode::Code),
            Command::SetArmRevision(revision),
            Command::Goto(origin),
        ] {
            editor.dispatch(command).unwrap();
        }
        let rows = editor.code_rows(4).unwrap();
        assert_eq!(editor.decode_context().endian, instruction_order);
        assert_eq!(editor.executable().unwrap().endian, data_order);
        assert_eq!(rows[0].instruction.bytes(), invalid);
        assert_eq!(rows[0].instruction.status, DecodeStatus::InvalidEncoding);
        assert!(rows[0].branch_number.is_none() && rows[0].operand.is_none());
        assert_eq!(rows[1].instruction.status, DecodeStatus::Data);
        assert_eq!(rows[1].instruction.bytes(), &bytes[THUMB_START..ARM_TAIL]);
        let branch = rows.iter().find(|row| row.offset == source).unwrap();
        editor
            .dispatch(Command::FollowBranch(branch.branch_number.unwrap()))
            .unwrap();
        assert_eq!(editor.cursor(), target);
        assert_eq!(editor.decode_context().mode, Some(DecodeMode::Arm));
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), origin);

        editor.dispatch(Command::Goto(target)).unwrap();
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
        assert_eq!(hits[0].source.offset, source);
        assert_eq!(hits[0].bytes(), &bytes[ARM_TAIL..ARM_TAIL + 4]);
        editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
        assert_eq!(editor.cursor(), source);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), target);

        let register_byte = (0..invalid.len())
            .find(|&index| invalid[index] != valid[index])
            .unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(
                (ARM_ENTRY + register_byte) as u64,
            )))
            .unwrap();
        editor.dispatch(Command::BeginEdit).unwrap();
        editor
            .dispatch(Command::WriteByte(valid[register_byte]))
            .unwrap();
        assert!(editor.reference_list().is_none());
        editor.dispatch(Command::Goto(origin)).unwrap();
        let repaired = &editor.code_rows(1).unwrap()[0].instruction;
        assert_eq!(repaired.bytes(), valid);
        assert_eq!(repaired.text, text);
        editor.dispatch(Command::Undo).unwrap();
        editor.dispatch(Command::Goto(origin)).unwrap();
        let restored = &editor.code_rows(1).unwrap()[0].instruction;
        assert_eq!(restored.bytes(), invalid);
        assert_eq!(restored.status, DecodeStatus::InvalidEncoding);
        assert!(!editor.document().is_dirty());
        cases += 1;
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

fn fixture(
    data_order: Endian,
    instruction_order: Endian,
    image_address: u32,
    arm_tail: u32,
    thumb_code: [u16; 2],
) -> Vec<u8> {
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
        (24, image_address),
        (28, 52),
        (32, 0x200),
        (36, flags),
        (52, 1),
        (56, ARM_ENTRY as u32),
        (60, image_address),
        (64, image_address),
        (68, 0x14),
        (72, 0x14),
        (76, 5),
        (80, 0x100),
    ] {
        bytes[at..at + 4].copy_from_slice(&word32(word, data_order));
    }
    // The executable PT_LOAD continues past the end of this .text section.
    for (section, values) in [
        (1, [1, 6, image_address, ARM_ENTRY as u32, 12, 0, 0, 4, 0]),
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
        bytes[at + 4..at + 8].copy_from_slice(&word32(image_address + relative, data_order));
        bytes[at + 14..at + 16].copy_from_slice(&word16(1, data_order));
    }
    bytes[0x180..0x180 + STRINGS.len()].copy_from_slice(STRINGS);
    // LLVM MC 23.1.6 with armv6-none-eabi. The inactive source contains
    // a plain MOV. The branch variants keep the same physical destination.
    for (at, word) in [(ARM_ENTRY, 0xe1a0_0000), (ARM_TAIL, arm_tail)] {
        bytes[at..at + 4].copy_from_slice(&word32(word, instruction_order));
    }
    for (at, word) in [
        (THUMB_START, thumb_code[0]),
        (THUMB_START + 2, thumb_code[1]),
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
