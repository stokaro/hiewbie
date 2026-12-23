//! Shared native and WASM ARM system-instruction revision checks.

use hiewbie_core::formats::Endian;
use hiewbie_core::formats::VirtualAddress;
use hiewbie_core::instructions::{
    AddressOperand, ArmRevision, DecodeMode, DecodeStatus, DecodedInstruction, decode_one,
};
use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, ReferenceKind, ReferenceListProgress,
    SearchProgress, ViewMode,
};

pub fn check() -> usize {
    let mut cases = 0;
    for row in include_str!("arm-system-revision.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = row.split('\t').collect();
        let [mode, input, _, unrestricted, v6, v6t2] = fields.as_slice() else {
            panic!("malformed fixture row: {row}");
        };
        let mode = mode.parse::<DecodeMode>().unwrap();
        let bytes: Vec<_> = (0..input.len())
            .step_by(2)
            .map(|column| u8::from_str_radix(&input[column..column + 2], 16).unwrap())
            .collect();
        for endian in [Endian::Little, Endian::Big] {
            let stored = storage(&bytes, mode, endian);
            for (revision, expected) in [
                (None, *unrestricted),
                (Some(ArmRevision::V6), *v6),
                (Some(ArmRevision::V6T2), *v6t2),
            ] {
                let mut editor = code_editor(stored.clone(), mode, endian, revision);
                let rows = editor.code_rows(1).unwrap();
                let instruction = &rows[0].instruction;
                let span = if expected.ends_with("-halfword") {
                    &stored[..2]
                } else {
                    &stored
                };
                assert_eq!(instruction.bytes(), span, "{row}, {endian:?} {revision:?}");
                assert!(rows[0].branch_target().is_none(), "{row}");
                assert!(rows[0].operand.is_none(), "{row}");
                let status = match expected {
                    "unsupported" | "unsupported-halfword" => DecodeStatus::Unsupported,
                    "invalid" | "invalid-halfword" => DecodeStatus::InvalidEncoding,
                    "unknown" => DecodeStatus::Unknown,
                    _ => DecodeStatus::Decoded,
                };
                assert_eq!(instruction.status, status, "{row}, {endian:?} {revision:?}");
                if status == DecodeStatus::Decoded {
                    assert_eq!(instruction.text, expected, "{row}, {endian:?} {revision:?}");
                }
                cases += 1;
            }

            let partial = &stored[..stored.len() - 1];
            let mut editor = code_editor(partial.to_vec(), mode, endian, Some(ArmRevision::V6T2));
            let rows = editor.code_rows(1).unwrap();
            assert_eq!(
                rows[0].instruction.status,
                DecodeStatus::Truncated,
                "{row}, {endian:?}"
            );
            assert_eq!(rows[0].instruction.bytes(), partial, "{row}, {endian:?}");
            assert!(rows[0].branch_target().is_none(), "{row}");
            cases += 1;
        }
    }

    for endian in [Endian::Little, Endian::Big] {
        // ITE EQ, MRS and MSR in opposite slots, then an ordinary MOV.
        let stream = [
            0x0c, 0xbf, 0xef, 0xf3, 0, 0x80, 0x9e, 0xf3, 0, 0x8f, 1, 0x20,
        ];
        let mode = DecodeMode::Thumb;
        let mut editor = code_editor(
            storage(&stream, mode, endian),
            mode,
            endian,
            Some(ArmRevision::V6T2),
        );
        let rows = editor.code_rows(4).unwrap();
        for (row, offset, end, text) in [
            (&rows[1], 2, 6, "mrseq.w r0, cpsr"),
            (&rows[2], 6, 10, "msrne.w spsr_fsxc, lr"),
            (&rows[3], 10, 12, "movs r0, 0x1"),
        ] {
            assert_eq!(row.offset.get(), offset as u64);
            assert_eq!(
                row.instruction.bytes(),
                storage(&stream[offset..end], mode, endian)
            );
            assert_eq!(row.instruction.text, text);
            assert_eq!(row.instruction.status, DecodeStatus::Decoded);
            assert!(!row.thumb_it_unknown);
            assert!(row.branch_target().is_none());
            assert!(row.operand.is_none());
            cases += 1;
        }

        // ITE EQ, CP15 DMB in the then slot, wide WFI encoding in the else
        // slot, and an unconditional MOV after the block.
        let stream = [
            0x0c, 0xbf, 0x07, 0xee, 0xba, 0xef, 0xaf, 0xf3, 0x03, 0x80, 1, 0x20,
        ];
        let mode = DecodeMode::Thumb;
        let mut editor = code_editor(
            storage(&stream, mode, endian),
            mode,
            endian,
            Some(ArmRevision::V6T2),
        );
        let rows = editor.code_rows(4).unwrap();
        assert_eq!(rows[1].offset.get(), 2);
        assert_eq!(rows[1].instruction.text, "mcreq p15, 0, lr, c7, c10, 5");
        assert_eq!(rows[2].offset.get(), 6);
        assert_eq!(rows[2].instruction.text, "nopne.w");
        assert_eq!(rows[3].offset.get(), 10);
        assert_eq!(rows[3].instruction.text, "movs r0, 0x1");
        assert!(rows.iter().all(|row| !row.thumb_it_unknown));
        let stream = [0x0c, 0xbf, 0xc3, 0xfa, 0x84, 0xf2, 1, 0x20];
        let mut editor = code_editor(storage(&stream, mode, endian), mode, endian, None);
        let rows = editor.code_rows(3).unwrap();
        assert_eq!(rows[1].instruction.status, DecodeStatus::InvalidEncoding);
        assert!(rows[1].instruction.text.contains("Thumb IT block"));
        assert_eq!(
            rows[1].instruction.bytes(),
            storage(&stream[2..6], mode, endian)
        );
        assert!(rows[1].branch_target().is_none());
        assert_eq!(rows[2].offset, hiewbie_core::FileOffset::new(6));
        cases += 2;

        // ITE EQ, narrow UDF in the then slot, wide UDF in the else
        // slot, and an unconditional MOV after the block.
        let stream = [0x0c, 0xbf, 0x34, 0xde, 0xf1, 0xf7, 0x34, 0xa2, 1, 0x20];
        for revision in [None, Some(ArmRevision::V6T2)] {
            let mut editor = code_editor(storage(&stream, mode, endian), mode, endian, revision);
            let rows = editor.code_rows(4).unwrap();
            for (row, offset, end, text) in [
                (&rows[1], 2, 4, "udfeq 0x34"),
                (&rows[2], 4, 8, "udfne.w 0x1234"),
                (&rows[3], 8, 10, "movs r0, 0x1"),
            ] {
                assert_eq!(row.offset.get(), offset as u64);
                assert_eq!(
                    row.instruction.bytes(),
                    storage(&stream[offset..end], mode, endian)
                );
                assert_eq!(row.instruction.status, DecodeStatus::Decoded);
                assert_eq!(row.instruction.text, text);
                assert!(!row.thumb_it_unknown);
                assert!(row.branch_target().is_none());
                assert!(row.operand.is_none());
            }
            cases += 3;
        }

        // The second halfword of UDF.W also encodes a narrow ADR to 0xd4.
        // ARMv6 sees the ADR separately. ARMv6T2 first finds the next branch.
        let mut stream = vec![0; 0xd6];
        stream[..6].copy_from_slice(&[0xf1, 0xf7, 0x34, 0xa2, 0x66, 0xe0]);
        for (revision, hit) in [(ArmRevision::V6, 2), (ArmRevision::V6T2, 4)] {
            let mut editor =
                code_editor(storage(&stream, mode, endian), mode, endian, Some(revision));
            editor
                .dispatch(Command::Goto(FileOffset::new(0xd4)))
                .unwrap();
            editor.dispatch(Command::FindReferences).unwrap();
            assert_eq!(
                editor.step_search(1024).unwrap(),
                Some(SearchProgress::Found(FileOffset::new(hit))),
                "{endian:?} {revision:?}"
            );
            cases += 1;
        }
    }
    cases + check_coprocessor_references() + check_thumb_system_transfer_sp()
}

fn check_thumb_system_transfer_sp() -> usize {
    let mode = DecodeMode::Thumb;
    // ITE EQ, CP15 write in the first slot and a paired read in the second.
    // The following branch targets the last NOP.
    let stream = [
        0x0c, 0xbf, 0x0d, 0xee, 0x50, 0xdf, 0x5d, 0xec, 0x02, 0x1f, 0x01, 0xe0, 0, 0xbf, 0, 0xbf,
        0, 0xbf,
    ];
    let target = FileOffset::new(16);
    let source = FileOffset::new(10);
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        let stored = storage(&stream, mode, endian);
        let mut editor = code_editor(stored.clone(), mode, endian, None);
        for revision in [None, Some(ArmRevision::V6T2), None] {
            editor.dispatch(Command::SetArmRevision(revision)).unwrap();
            assert!(editor.reference_hit().is_none());
            editor.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
            let rows = editor.code_rows(4).unwrap();
            for (row, start, end, text) in [
                (&rows[1], 2, 6, "mcreq p15, 0, sp, c13, c0, 2"),
                (&rows[2], 6, 10, "mrrcne p15, 0, r1, sp, c2"),
            ] {
                assert_eq!(row.offset, FileOffset::new(start as u64));
                assert_eq!(row.instruction.bytes(), &stored[start..end]);
                assert!(row.operand.is_none() && row.branch_target().is_none());
                if revision.is_none() {
                    assert_eq!(row.instruction.status, DecodeStatus::Decoded);
                    assert_eq!(row.instruction.text, text);
                    assert!(!row.thumb_it_unknown);
                } else {
                    assert_eq!(row.instruction.status, DecodeStatus::InvalidEncoding);
                }
            }
            assert_eq!(rows[3].branch_target().unwrap().address.get(), target.get());
            assert_eq!(rows[3].thumb_it_unknown, revision.is_some());
            editor
                .dispatch(Command::FollowBranch(rows[3].branch_number.unwrap()))
                .unwrap();
            assert_eq!(editor.cursor(), target);
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(0));
            editor.dispatch(Command::Goto(target)).unwrap();
            editor.dispatch(Command::FindReferences).unwrap();
            assert_eq!(
                editor.step_search(1024).unwrap(),
                Some(SearchProgress::Found(source))
            );
            assert_eq!(editor.reference_hit().unwrap().bytes(), &stored[10..12]);
            cases += 1;
        }
    }
    cases
}

fn check_coprocessor_references() -> usize {
    // LDC p6, c4, [pc, #8], assembled for armv6 and thumbv6t2.
    let arm_load = [0x02, 0x46, 0x9f, 0xed];
    let thumb_load = [0x9f, 0xed, 0x02, 0x46];
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        for (mode, revision, load, wrapped_target) in [
            (DecodeMode::Arm, ArmRevision::V6, arm_load, 12),
            (DecodeMode::Thumb, ArmRevision::V6T2, thumb_load, 8),
        ] {
            let source = if mode == DecodeMode::Thumb {
                // ITE EQ, then LDC, else MCR2 with a general-purpose source.
                [0x0c, 0xbf].as_slice()
            } else {
                &[]
            };
            let mut input = [source, &load].concat();
            if mode == DecodeMode::Thumb {
                input.extend([0x44, 0xfe, 0xb7, 0x35, 0x01, 0x20]);
            }
            input.resize(32, 0);
            let mut editor =
                code_editor(storage(&input, mode, endian), mode, endian, Some(revision));
            let rows = editor.code_rows(4).unwrap();
            let (row, target) = if mode == DecodeMode::Thumb {
                assert_eq!(rows[1].instruction.text, "ldceq p6, c4, [pc, 0x8]");
                assert_eq!(rows[2].instruction.text, "mcr2ne p5, 2, r3, c4, c7, 5");
                assert_eq!(rows[2].operand, None);
                assert_eq!(rows[3].instruction.text, "movs r0, 0x1");
                assert!(rows.iter().all(|row| !row.thumb_it_unknown));
                (&rows[1], 12)
            } else {
                assert_eq!(rows[0].instruction.text, "ldc p6, c4, [pc, 0x8]");
                (&rows[0], 16)
            };
            let target = FileOffset::new(target);
            assert_eq!(
                row.operand,
                Some(AddressOperand::Memory(VirtualAddress::new(target.get())))
            );
            assert_eq!(row.branch_target(), None);
            let source = FileOffset::new(source.len() as u64);
            let stored_load = storage(&load, mode, endian);
            editor.dispatch(Command::Goto(target)).unwrap();
            editor
                .dispatch(Command::OpenReferenceList {
                    scope: None,
                    raw_pointers: Some(false),
                })
                .unwrap();
            let progress = (0..32)
                .map(|_| editor.step_reference_list(3).unwrap())
                .find(|progress| *progress != ReferenceListProgress::Scanning);
            assert_eq!(progress, Some(ReferenceListProgress::Complete));
            let hits = editor.reference_list().unwrap().hits();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].source.offset, source);
            assert_eq!(hits[0].kind, ReferenceKind::PcRelative);
            assert_eq!(hits[0].bytes(), stored_load);
            editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
            assert_eq!(editor.cursor(), source);
            editor.dispatch(Command::ReturnNavigation).unwrap();
            assert_eq!(editor.cursor(), target);

            // Set W to make the same literal's PC writeback invalid, then undo.
            let selector = match (mode, endian) {
                (DecodeMode::Arm, Endian::Little) => 2,
                (DecodeMode::Thumb, Endian::Little) => 0,
                _ => 1,
            };
            editor
                .dispatch(Command::Goto(FileOffset::new(
                    source.get() + selector as u64,
                )))
                .unwrap();
            editor.dispatch(Command::BeginEdit).unwrap();
            editor
                .dispatch(Command::WriteByte(stored_load[selector] | 0x20))
                .unwrap();
            editor.dispatch(Command::Goto(source)).unwrap();
            let rejected = &editor.code_rows(1).unwrap()[0];
            assert_eq!(rejected.instruction.status, DecodeStatus::InvalidEncoding);
            assert_eq!(rejected.operand, None);
            assert_eq!(rejected.instruction.bytes().len(), 4);
            assert!(editor.reference_list().is_none());
            editor.dispatch(Command::Undo).unwrap();
            editor.dispatch(Command::Goto(source)).unwrap();
            let restored = &editor.code_rows(1).unwrap()[0];
            assert_eq!(restored.instruction.bytes(), stored_load);
            assert_eq!(
                restored.operand,
                Some(AddressOperand::Memory(VirtualAddress::new(target.get())))
            );

            let row =
                decode_one(&stored_load, VirtualAddress::new(0xffff_fffc), mode, endian).unwrap();
            assert_eq!(
                row.address_operand,
                Some(AddressOperand::Memory(VirtualAddress::new(wrapped_target)))
            );
            assert_eq!(row.direct_branch, None);
            cases += 1;
        }
    }
    cases + check_status_immediates()
}

fn check_status_immediates() -> usize {
    // DDI 0100I A4.1.39. Exercise every immediate and rotation for each PSR.
    // The mask table also checks the renderer's application-level aliases.
    let masks = [
        ("cpsr_c", "spsr_c"),
        ("cpsr_x", "spsr_x"),
        ("cpsr_xc", "spsr_xc"),
        ("apsr_g", "spsr_s"),
        ("cpsr_sc", "spsr_sc"),
        ("cpsr_sx", "spsr_sx"),
        ("cpsr_sxc", "spsr_sxc"),
        ("apsr_nzcvq", "spsr_f"),
        ("cpsr_fc", "spsr_fc"),
        ("cpsr_fx", "spsr_fx"),
        ("cpsr_fxc", "spsr_fxc"),
        ("apsr_nzcvqg", "spsr_fs"),
        ("cpsr_fsc", "spsr_fsc"),
        ("cpsr_fsx", "spsr_fsx"),
        ("cpsr_fsxc", "spsr_fsxc"),
    ];
    let mut cases = 0;
    for rotation in 0..16 {
        for byte in 0..=255 {
            let index = (byte as usize + rotation as usize) % masks.len();
            let (current, saved) = masks[index];
            let mask = index as u32 + 1;
            let repeated = (u64::from(byte) << 32) | u64::from(byte);
            let immediate = (repeated >> (rotation * 2)) as u32;
            for (selector, register) in [(0, current), (0x0040_0000, saved)] {
                let word = 0xe320_f000 | selector | (mask << 16) | (rotation << 8) | byte;
                let text = format!("msr {register}, 0x{immediate:x}");
                for (bytes, endian) in [
                    (word.to_le_bytes(), Endian::Little),
                    (word.to_be_bytes(), Endian::Big),
                ] {
                    let row = decode_one(&bytes, VirtualAddress::new(0), DecodeMode::Arm, endian)
                        .unwrap();
                    assert_eq!(row.status, DecodeStatus::Decoded, "{word:08x}, {endian:?}");
                    assert_eq!(row.bytes(), bytes, "{word:08x}, {endian:?}");
                    assert_eq!(row.text, text, "{word:08x}, {endian:?}");
                    assert_eq!(row.direct_branch, None, "{word:08x}, {endian:?}");
                    assert_eq!(row.address_operand, None, "{word:08x}, {endian:?}");
                    cases += 1;
                }
            }
        }
    }
    cases
}

pub fn check_monitor_call_fields() -> usize {
    const CONDITIONS: [&str; 15] = [
        "eq", "ne", "hs", "lo", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt", "gt", "le", "",
    ];
    const HVC_IMMEDIATES: [u32; 9] = [0, 1, 15, 16, 0x1234, 0x7fff, 0x8000, 0xfffe, 0xffff];
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        let mut check = |word: u32, mode, text: Option<String>| {
            let bytes = storage(&word.to_le_bytes(), mode, endian);
            let row = decode_one(&bytes, VirtualAddress::new(0x1000), mode, endian).unwrap();
            assert_eq!(row.bytes(), bytes, "{word:08x} {mode:?} {endian:?}");
            assert!(row.direct_branch.is_none() && row.address_operand.is_none());
            if let Some(text) = text {
                assert_eq!(row.status, DecodeStatus::Decoded, "{word:08x} {mode:?}");
                assert_eq!(row.text, text, "{word:08x} {mode:?}");
            } else {
                assert_eq!(
                    row.status,
                    DecodeStatus::InvalidEncoding,
                    "{word:08x} {mode:?}"
                );
            }
            cases += 1;
        };
        for (condition, suffix) in CONDITIONS.iter().enumerate() {
            let high = (condition as u32) << 28;
            for immediate in 0..=15 {
                check(
                    high | 0x0160_0070 | immediate,
                    DecodeMode::Arm,
                    Some(format!("smc{suffix} 0x{immediate:x}")),
                );
            }
            for immediate in HVC_IMMEDIATES {
                check(
                    high | 0x0140_0070 | (immediate & 0xfff0) << 4 | (immediate & 15),
                    DecodeMode::Arm,
                    (condition == 14).then(|| format!("hvc 0x{immediate:x}")),
                );
            }
        }
        for bit in 0..12 {
            check(0xe160_007f | (1 << (bit + 8)), DecodeMode::Arm, None);
            check(0x8000_f7ff | (1 << (bit + 16)), DecodeMode::Thumb, None);
        }
        for immediate in 0..=15 {
            check(
                0x8000_f7f0 | immediate,
                DecodeMode::Thumb,
                Some(format!("smc.w 0x{immediate:x}")),
            );
        }
        for immediate in HVC_IMMEDIATES {
            check(
                0x8000_f7e0 | (immediate >> 12) | ((immediate & 0xfff) << 16),
                DecodeMode::Thumb,
                Some(format!("hvc.w 0x{immediate:x}")),
            );
        }
    }
    cases
}

pub fn check_thumb_monitor_call_it() -> usize {
    let mode = DecodeMode::Thumb;
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        for (it, call, expected) in [
            (0xbf08_u16, [0xf7f7_u16, 0x8000], Some("smceq.w 0x7")),
            (0xbf04, [0xf7f7, 0x8000], None),
            (0xbf08, [0xf7e1, 0x8234], None),
            (0xbf04, [0xf7e1, 0x8234], None),
            (0xbf08, [0xf7f7, 0x8001], None),
        ] {
            let [first, second] = call;
            let source: Vec<_> = [it, first, second, 0x2001, 0xe000, 0xbf00, 0xbf00]
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect();
            let stored = storage(&source, mode, endian);
            let mut editor = code_editor(stored.clone(), mode, endian, None);
            let rows = editor.code_rows(5).unwrap();
            let call = &rows[1];
            assert_eq!(call.offset, FileOffset::new(2));
            assert_eq!(call.instruction.bytes(), &stored[2..6]);
            assert!(call.operand.is_none() && call.branch_target().is_none());
            if let Some(expected) = expected {
                assert_eq!(call.instruction.status, DecodeStatus::Decoded);
                assert_eq!(call.instruction.text, expected);
            } else {
                assert_eq!(call.instruction.status, DecodeStatus::InvalidEncoding);
            }
            assert_eq!(rows[2].instruction.text, "movs r0, 0x1");
            assert_eq!(rows[2].thumb_it_unknown, expected.is_none());
            assert_eq!(rows[3].branch_target().unwrap().address.get(), 12);
            editor.dispatch(Command::Goto(FileOffset::new(12))).unwrap();
            editor.dispatch(Command::FindReferences).unwrap();
            assert_eq!(
                editor.step_search(1024).unwrap(),
                Some(SearchProgress::Found(FileOffset::new(8))),
            );
            assert_eq!(editor.reference_hit().unwrap().bytes(), &stored[8..10]);
            cases += 1;
        }
    }
    cases
}

pub fn check_banked_register_transfers() -> usize {
    // Selector order from DDI 0406C.d, tables B9-1 and B9-2.
    const CORE: [&str; 32] = [
        "r8_usr", "r9_usr", "r10_usr", "r11_usr", "r12_usr", "sp_usr", "lr_usr", "", "r8_fiq",
        "r9_fiq", "r10_fiq", "r11_fiq", "r12_fiq", "sp_fiq", "lr_fiq", "", "lr_irq", "sp_irq",
        "lr_svc", "sp_svc", "lr_abt", "sp_abt", "lr_und", "sp_und", "", "", "", "", "lr_mon",
        "sp_mon", "elr_hyp", "sp_hyp",
    ];
    const SAVED: [&str; 32] = [
        "", "", "", "", "", "", "", "", "", "", "", "", "", "", "spsr_fiq", "", "spsr_irq", "",
        "spsr_svc", "", "spsr_abt", "", "spsr_und", "", "", "", "", "", "spsr_mon", "", "spsr_hyp",
        "",
    ];
    const GENERAL: [&str; 16] = [
        "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "sb", "r10", "fp", "ip", "sp", "lr",
        "pc",
    ];
    let arm_revisions = [ArmRevision::V6, ArmRevision::V6T2];
    let mut cases = 0;
    for (saved, names) in [(0, CORE), (1, SAVED)] {
        for (selector, bank) in names.into_iter().enumerate() {
            let high = (selector / 16) as u16;
            let low = (selector % 16) as u16;
            for (register, general) in GENERAL.into_iter().enumerate() {
                let reg = register as u16;
                let mut mrs = 0x1100_0200 | (saved << 22);
                mrs |= (u32::from(low) << 16) | (u32::from(reg) << 12) | (u32::from(high) << 8);
                let mut msr = 0x1120_f200 | (saved << 22);
                msr |= (u32::from(low) << 16) | (u32::from(high) << 8) | u32::from(reg);
                let tmrs = [
                    0xf3e0 | ((saved as u16) << 4) | low,
                    0x8020 | (reg << 8) | (high << 4),
                ];
                let tmsr = [
                    0xf380 | ((saved as u16) << 4) | reg,
                    0x8020 | (low << 8) | (high << 4),
                ];
                for (mode, bytes, expected) in [
                    (
                        DecodeMode::Arm,
                        mrs.to_le_bytes(),
                        format!("mrsne {general}, {bank}"),
                    ),
                    (
                        DecodeMode::Arm,
                        msr.to_le_bytes(),
                        format!("msrne {bank}, {general}"),
                    ),
                    (
                        DecodeMode::Thumb,
                        thumb_word(tmrs),
                        format!("mrs.w {general}, {bank}"),
                    ),
                    (
                        DecodeMode::Thumb,
                        thumb_word(tmsr),
                        format!("msr.w {bank}, {general}"),
                    ),
                ] {
                    for endian in [Endian::Little, Endian::Big] {
                        let stored = storage(&bytes, mode, endian);
                        let row =
                            decode_one(&stored, VirtualAddress::new(0), mode, endian).unwrap();
                        assert_eq!(row.bytes(), stored, "{expected}, {endian:?}");
                        assert_eq!(row.direct_branch, None);
                        assert_eq!(row.address_operand, None);
                        if bank.is_empty() || general == "pc" {
                            assert_eq!(
                                row.status,
                                DecodeStatus::InvalidEncoding,
                                "{expected}, {endian:?}"
                            );
                        } else {
                            assert_eq!(row.status, DecodeStatus::Decoded, "{expected}, {endian:?}");
                            assert_eq!(row.text, expected, "{endian:?}");
                        }
                        cases += 1;
                        if register == 0 {
                            for revision in arm_revisions {
                                let mut editor =
                                    code_editor(stored.clone(), mode, endian, Some(revision));
                                let rows = editor.code_rows(1).unwrap();
                                let row = &rows[0].instruction;
                                let length =
                                    if mode == DecodeMode::Thumb && revision == ArmRevision::V6 {
                                        2
                                    } else {
                                        4
                                    };
                                assert_eq!(
                                    row.bytes(),
                                    &stored[..length],
                                    "{expected}, {revision:?}"
                                );
                                assert_eq!(
                                    row.status,
                                    DecodeStatus::Unsupported,
                                    "{expected}, {revision:?}"
                                );
                                assert_eq!(row.direct_branch, None);
                                assert_eq!(row.address_operand, None);
                                cases += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    for endian in [Endian::Little, Endian::Big] {
        for (mode, bytes) in [
            (DecodeMode::Arm, 0xe100_0201u32.to_le_bytes()),
            (DecodeMode::Arm, 0xe100_0600u32.to_le_bytes()),
            (DecodeMode::Arm, 0xe120_e200u32.to_le_bytes()),
            (DecodeMode::Arm, 0xe120_f600u32.to_le_bytes()),
            (DecodeMode::Thumb, thumb_word([0xf3e0, 0x8021])),
            (DecodeMode::Thumb, thumb_word([0xf3e0, 0xa020])),
            (DecodeMode::Thumb, thumb_word([0xf380, 0x8021])),
            (DecodeMode::Thumb, thumb_word([0xf380, 0xa020])),
        ] {
            let stored = storage(&bytes, mode, endian);
            let row = decode_one(&stored, VirtualAddress::new(0), mode, endian).unwrap();
            assert_eq!(row.bytes(), stored);
            assert_eq!(row.status, DecodeStatus::InvalidEncoding);
            assert_eq!(row.direct_branch, None);
            assert_eq!(row.address_operand, None);
            let short = &stored[..3];
            let row = decode_one(short, VirtualAddress::new(0), mode, endian).unwrap();
            assert_eq!(row.status, DecodeStatus::Truncated);
            assert_eq!(row.bytes(), short);
            cases += 2;
        }

        // ITE EQ, MRS in the then slot, MSR in the else slot, then B from
        // offset 10 to offset 16. The banked rows supply no F6 references.
        let body = [
            0x0c, 0xbf, 0xe0, 0xf3, 0x20, 0x80, 0x80, 0xf3, 0x30, 0x8e, 1, 0xe0, 0, 0xbf, 0, 0xbf,
            0, 0xbf,
        ];
        let mode = DecodeMode::Thumb;
        let mut editor = code_editor(storage(&body, mode, endian), mode, endian, None);
        let rows = editor.code_rows(4).unwrap();
        assert_eq!(rows[1].instruction.text, "mrseq.w r0, r8_usr");
        assert_eq!(rows[2].instruction.text, "msrne.w elr_hyp, r0");
        assert!(rows.iter().all(|row| !row.thumb_it_unknown));
        assert_eq!(rows[3].offset, FileOffset::new(10));
        editor.dispatch(Command::Goto(FileOffset::new(16))).unwrap();
        editor.dispatch(Command::FindReferences).unwrap();
        assert_eq!(
            editor.step_search(1024).unwrap(),
            Some(SearchProgress::Found(FileOffset::new(10)))
        );
        cases += 1;
    }
    cases
}

fn thumb_word([first, second]: [u16; 2]) -> [u8; 4] {
    let [a, b] = first.to_le_bytes();
    let [c, d] = second.to_le_bytes();
    [a, b, c, d]
}

pub fn check_a32_multiple_transfers() -> usize {
    let address_modes = [
        (0x0000_0000, "ldmda", "stmda"),
        (0x0080_0000, "ldm", "stm"),
        (0x0100_0000, "ldmdb", "stmdb"),
        (0x0180_0000, "ldmib", "stmib"),
    ];
    let mut cases = 0;
    for (mode_bits, load_name, store_name) in address_modes {
        for control in 0..8 {
            let load = control & 1 != 0;
            let writeback = control & 2 != 0;
            let user_bank = control & 4 != 0;
            for base in 0..16 {
                let base_bit = 1 << base;
                let lists = [
                    0,
                    1,
                    0x8000,
                    0xffff,
                    base_bit,
                    1 << ((base + 1) % 16),
                    base_bit | 1,
                    base_bit | 0x2000,
                    base_bit | 0x4000,
                    base_bit | 0x8000,
                ];
                for registers in lists {
                    // DDI 0406C.d A8.8.59–62, A8.8.200–203, B9.3.5–6, B9.3.17.
                    let word = 0x1800_0000u32 | mode_bits | control << 20 | base << 16 | registers;
                    let pc_load = load && registers & 0x8000 != 0;
                    for endian in [Endian::Little, Endian::Big] {
                        let stored = storage(&word.to_le_bytes(), DecodeMode::Arm, endian);
                        for revision in [None, Some(ArmRevision::V6), Some(ArmRevision::V6T2)] {
                            let context = (word, endian, revision);
                            let invalid = base == 15
                                || registers == 0
                                || writeback
                                    && (user_bank && !pc_load
                                        || revision.is_none() && load && registers & base_bit != 0);
                            let mut editor =
                                code_editor(stored.clone(), DecodeMode::Arm, endian, revision);
                            let rows = editor.code_rows(1).unwrap();
                            let row = &rows[0];
                            let decoded = &row.instruction;
                            assert_eq!(decoded.bytes(), stored, "{context:?}");
                            assert!(row.branch_target().is_none(), "{context:?}");
                            assert!(row.branch_number.is_none(), "{context:?}");
                            assert!(row.operand.is_none(), "{context:?}");
                            if invalid {
                                assert_eq!(
                                    decoded.status,
                                    DecodeStatus::InvalidEncoding,
                                    "{context:?}"
                                );
                            } else {
                                assert_eq!(decoded.status, DecodeStatus::Decoded, "{context:?}");
                                let mnemonic = match (load, base, writeback, user_bank, mode_bits) {
                                    (true, 13, true, false, 0x0080_0000) => "pop",
                                    (false, 13, true, false, 0x0100_0000) => "push",
                                    (true, ..) => load_name,
                                    (false, ..) => store_name,
                                };
                                assert!(
                                    decoded.text.starts_with(&format!("{mnemonic}ne ")),
                                    "{context:?} {}",
                                    decoded.text
                                );
                                assert_eq!(decoded.text.ends_with('^'), user_bank, "{context:?}");
                            }
                            cases += 1;
                        }
                    }
                }
            }
        }
    }
    cases
}

pub fn check_exception_returns() -> usize {
    let mut cases = 0;
    for row in include_str!("arm-exception-return.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = row.split('\t').collect();
        let [mode, class, input, expected] = fields.as_slice() else {
            panic!("malformed fixture row: {row}");
        };
        let mode = mode.parse::<DecodeMode>().unwrap();
        let bytes: Vec<_> = (0..input.len())
            .step_by(2)
            .map(|column| u8::from_str_radix(&input[column..column + 2], 16).unwrap())
            .collect();
        let invalid = class.starts_with("invalid-");
        for endian in [Endian::Little, Endian::Big] {
            let stored = storage(&bytes, mode, endian);
            for revision in [None, Some(ArmRevision::V6), Some(ArmRevision::V6T2)] {
                let thumb_v6 = mode == DecodeMode::Thumb && revision == Some(ArmRevision::V6);
                if invalid && thumb_v6 {
                    continue;
                }
                let first = u16::from_le_bytes([bytes[0], bytes[1]]);
                let status = if invalid || thumb_v6 && first & 0xf801 == 0xe801 {
                    DecodeStatus::InvalidEncoding
                } else if thumb_v6 || (*class == "eret" && revision.is_some()) {
                    DecodeStatus::Unsupported
                } else {
                    DecodeStatus::Decoded
                };
                let mut editor = code_editor(stored.clone(), mode, endian, revision);
                let rows = editor.code_rows(1).unwrap();
                let instruction = &rows[0].instruction;
                assert_eq!(instruction.status, status, "{row}, {endian:?} {revision:?}");
                assert_eq!(
                    instruction.bytes(),
                    &stored[..if thumb_v6 { 2 } else { stored.len() }],
                    "{row}, {endian:?} {revision:?}"
                );
                assert!(rows[0].branch_target().is_none(), "{row}");
                assert!(rows[0].branch_number.is_none(), "{row}");
                assert!(rows[0].operand.is_none(), "{row}");
                if status == DecodeStatus::Decoded {
                    let text = if *input == "DEF3008F" && revision.is_none() {
                        "eret.w"
                    } else {
                        expected
                    };
                    assert_eq!(instruction.text, text, "{row}, {endian:?} {revision:?}");
                }
                cases += 1;
            }
        }
    }

    let mode = DecodeMode::Thumb;
    for endian in [Endian::Little, Endian::Big] {
        for bytes in [[0x30, 0xe8, 0x00, 0xc0], [0xde, 0xf3, 0x00, 0x8f]] {
            for revision in [None, Some(ArmRevision::V6T2)] {
                for (mask, status) in [
                    (0x08, DecodeStatus::Decoded),
                    (0x04, DecodeStatus::InvalidEncoding),
                ] {
                    let mut stream = vec![mask, 0xbf];
                    stream.extend(bytes);
                    stream.extend([0x01, 0x37]);
                    let mut editor =
                        code_editor(storage(&stream, mode, endian), mode, endian, revision);
                    let rows = editor.code_rows(3).unwrap();
                    assert_eq!(rows[1].offset.get(), 2);
                    assert_eq!(rows[1].instruction.status, status);
                    assert_eq!(rows[1].instruction.bytes(), storage(&bytes, mode, endian));
                    assert!(rows[1].branch_target().is_none());
                    assert!(rows[1].operand.is_none());
                    assert_eq!(rows[2].offset.get(), 6);
                    cases += 1;
                }
                let mut editor = code_editor(storage(&bytes, mode, endian), mode, endian, revision);
                let error = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
                assert!(
                    error.to_string().contains("runtime register state"),
                    "{error}"
                );
                assert_eq!(editor.cursor(), FileOffset::new(0));
                cases += 1;
            }
        }

        for (second, mnemonic, target_mode) in [
            (0x9f, "b.w", DecodeMode::Thumb),
            (0xcf, "blx.w", DecodeMode::Arm),
        ] {
            let bytes = storage(&[0xde, 0xf3, 0x04, second], mode, endian);
            let instruction = decode_one(&bytes, VirtualAddress::new(0), mode, endian).unwrap();
            assert_eq!(instruction.status, DecodeStatus::Decoded);
            assert_eq!(instruction.text.split_whitespace().next(), Some(mnemonic));
            let target = instruction.direct_branch.unwrap();
            assert_eq!(target.address.get(), 0x00bd_ee0c);
            assert_eq!(target.mode, target_mode);
            cases += 1;
        }
    }
    cases
}

pub fn check_return_state_stores() -> usize {
    // LLVM MC 23.1.6 for armv6t2-none-eabi and thumbv6t2-none-eabi.
    // Words contain the assembly control mode 0x12. Mutations sweep all modes.
    let vectors = [
        (DecodeMode::Arm, 0xf84d_0512_u32, "srsda sp,"),
        (DecodeMode::Arm, 0xf86d_0512, "srsda sp!,"),
        (DecodeMode::Arm, 0xf94d_0512, "srsdb sp,"),
        (DecodeMode::Arm, 0xf96d_0512, "srsdb sp!,"),
        (DecodeMode::Arm, 0xf8cd_0512, "srsia sp,"),
        (DecodeMode::Arm, 0xf8ed_0512, "srsia sp!,"),
        (DecodeMode::Arm, 0xf9cd_0512, "srsib sp,"),
        (DecodeMode::Arm, 0xf9ed_0512, "srsib sp!,"),
        (DecodeMode::Thumb, 0xc012_e80d, "srsdb.w sp,"),
        (DecodeMode::Thumb, 0xc012_e82d, "srsdb.w sp!,"),
        (DecodeMode::Thumb, 0xc012_e98d, "srsia.w sp,"),
        (DecodeMode::Thumb, 0xc012_e9ad, "srsia.w sp!,"),
    ];
    let mut cases = 0;
    for (mode, control, text) in vectors {
        let shift = if mode == DecodeMode::Thumb { 16 } else { 0 };
        let fixed = if mode == DecodeMode::Thumb {
            0xffe0_000f_u32
        } else {
            0x000f_ffe0
        };
        for endian in [Endian::Little, Endian::Big] {
            for dest in 0..32_u32 {
                let word = (control & !(31 << shift)) | dest << shift;
                let bytes = storage(&word.to_le_bytes(), mode, endian);
                for revision in [None, Some(ArmRevision::V6), Some(ArmRevision::V6T2)] {
                    if mode == DecodeMode::Thumb && revision == Some(ArmRevision::V6) {
                        continue;
                    }
                    let mut editor = code_editor(bytes.clone(), mode, endian, revision);
                    let rows = editor.code_rows(1).unwrap();
                    let row = &rows[0];
                    let status = match dest {
                        16 | 17 | 18 | 19 | 23 | 27 | 31 => DecodeStatus::Decoded,
                        22 if revision.is_none() => DecodeStatus::Decoded,
                        22 => DecodeStatus::Unsupported,
                        _ => DecodeStatus::InvalidEncoding,
                    };
                    assert_eq!(
                        row.instruction.status, status,
                        "{word:08x}, {mode:?}, {revision:?}"
                    );
                    assert_eq!(row.instruction.bytes(), bytes);
                    assert!(row.branch_target().is_none() && row.operand.is_none());
                    if status == DecodeStatus::Decoded {
                        assert_eq!(row.instruction.text, format!("{text} 0x{dest:x}"));
                    } else {
                        check_refusal(&row.instruction);
                    }
                    cases += 1;
                }
            }

            for bit in 0..32 {
                let flip = 1 << bit;
                if fixed & flip == 0 {
                    continue;
                }
                let bytes = storage(&(control ^ flip).to_le_bytes(), mode, endian);
                let row = decode_one(&bytes, VirtualAddress::new(0), mode, endian).unwrap();
                assert_eq!(row.status, DecodeStatus::InvalidEncoding, "{bytes:02x?}");
                assert_eq!(row.bytes(), bytes);
                assert!(row.address_operand.is_none() && row.direct_branch.is_none());
                cases += 1;
            }
            let bytes = storage(&control.to_le_bytes(), mode, endian);
            if mode == DecodeMode::Thumb {
                let mut editor = code_editor(bytes.clone(), mode, endian, Some(ArmRevision::V6));
                let rows = editor.code_rows(2).unwrap();
                assert_eq!(rows[0].instruction.status, DecodeStatus::InvalidEncoding);
                assert_eq!(rows[0].instruction.bytes(), &bytes[..2]);
                assert_eq!(rows[1].instruction.status, DecodeStatus::Decoded);
                assert_eq!(rows[1].instruction.bytes(), &bytes[2..]);
                cases += 1;
            }
            for cut in 1..4 {
                let row = decode_one(&bytes[..cut], VirtualAddress::new(0), mode, endian).unwrap();
                assert_eq!(row.status, DecodeStatus::Truncated);
                assert_eq!(row.bytes(), &bytes[..cut]);
                cases += 1;
            }
        }
    }

    // Thumb IT carries the condition of a valid SRS. An invalid destination
    // clears the block context and leaves the next row explicitly uncertain.
    for endian in [Endian::Little, Endian::Big] {
        for (dest, expected) in [(0x13, "srsdbeq.w sp!, 0x13"), (0x1a, "")] {
            let mode = DecodeMode::Thumb;
            let bytes = storage(
                &[0x0c, 0xbf, 0x2d, 0xe8, dest, 0xc0, 0x01, 0x20],
                mode,
                endian,
            );
            let mut editor = code_editor(bytes.clone(), mode, endian, Some(ArmRevision::V6T2));
            let rows = editor.code_rows(3).unwrap();
            let invalid = expected.is_empty();
            assert_eq!(rows[1].instruction.bytes(), &bytes[2..6]);
            assert_eq!(rows[2].instruction.bytes(), &bytes[6..]);
            if invalid {
                assert_eq!(rows[1].instruction.status, DecodeStatus::InvalidEncoding);
                assert_eq!(rows[2].instruction.text, "movs r0, 0x1");
            } else {
                assert_eq!(rows[1].instruction.text, expected);
                assert_eq!(rows[2].instruction.text, "movne r0, 0x1");
            }
            assert_eq!(rows[2].thumb_it_unknown, invalid);
            cases += 1;
        }
    }
    cases
}

pub fn check_a32_literal_preload() -> usize {
    let mode = DecodeMode::Arm;
    let address = VirtualAddress::new(0xffff_fffc);
    let mut cases = 0;
    // The aligned PC wraps to four. Bit 23 controls addition and subtraction.
    for endian in [Endian::Little, Endian::Big] {
        for (positive, negative, mnemonic) in [
            (0xf5df_f000, 0xf55f_f000, "pld"),
            (0xf4df_f000, 0xf45f_f000, "pli"),
        ] {
            for offset in 0..=0xfff_u32 {
                for (word, target) in [
                    (positive | offset, 4_u32.wrapping_add(offset)),
                    (negative | offset, 4_u32.wrapping_sub(offset)),
                ] {
                    let bytes = storage(&word.to_le_bytes(), mode, endian);
                    let row = decode_one(&bytes, address, mode, endian).unwrap();
                    assert_eq!(row.status, DecodeStatus::Decoded);
                    assert_eq!(row.bytes(), bytes);
                    assert_eq!(row.text.split_ascii_whitespace().next(), Some(mnemonic));
                    assert_eq!(
                        row.address_operand,
                        Some(AddressOperand::Memory(VirtualAddress::new(u64::from(
                            target,
                        ))))
                    );
                    assert!(row.direct_branch.is_none());
                    cases += 1;
                }
            }
        }
        for (word, at, status) in [
            (0xf5df_f008_u32, 0x1001, DecodeStatus::Decoded), // Detached byte offset.
            (0xf5df_f008, 0xffff_fffd, DecodeStatus::Unsupported),
            (0xf5df_f008, 0x1_0000_0000, DecodeStatus::Decoded),
            (0xf5d0_f008, 0x1000, DecodeStatus::Decoded), // Runtime base.
            (0xf7df_f021, 0x1000, DecodeStatus::Decoded), // PC plus a runtime index.
            (0xf7d0_f02f, 0x1000, DecodeStatus::InvalidEncoding), // PC index.
            (0xf4df_f008, 0x1001, DecodeStatus::Decoded),
            (0xf4df_f008, 0xffff_fffd, DecodeStatus::Unsupported),
            (0xf4df_f008, 0x1_0000_0000, DecodeStatus::Decoded),
            (0xf4d0_f008, 0x1000, DecodeStatus::Decoded),
            (0xf6df_f042, 0x1000, DecodeStatus::Decoded),
            (0xf6d0_f02f, 0x1000, DecodeStatus::InvalidEncoding),
        ] {
            let bytes = storage(&word.to_le_bytes(), mode, endian);
            let row = decode_one(&bytes, VirtualAddress::new(at), mode, endian).unwrap();
            assert_eq!(row.status, status, "{bytes:02x?}");
            assert_eq!(row.bytes(), bytes);
            assert!(row.address_operand.is_none() && row.direct_branch.is_none());
            cases += 1;
        }
    }
    cases
}

pub fn check_a32_preload_profiles() -> usize {
    // Named later instructions are LLVM MC 23 armv7a +mp controls. Reserved
    // and invalid words are derived from DDI 0406C.d and DDI 0597.
    let later = [
        (0xf590_f008_u32, "pldw [r0, 0x8]"),
        (0xf51d_ffff, "pldw [sp, -0xfff]"),
        (0xf514_f000, "pldw [r4, -0x0]"),
        (0xf790_f021, "pldw [r0, r1, lsr 0x20]"),
        (0xf71d_f06e, "pldw [sp, -lr, rrx]"),
        (0xf791_f04d, "pldw [r1, sp, asr 0x20]"),
        (0xf4dd_ffff, "pli [sp, 0xfff]"),
        (0xf454_f000, "pli [r4, -0x0]"),
        (0xf6d0_f021, "pli [r0, r1, lsr 0x20]"),
        (0xf6df_f042, "pli [pc, r2, asr 0x20]"),
        (0xf65e_ffed, "pli [lr, -sp, ror 0x1f]"),
        (0xf654_ff85, "pli [r4, -r5, lsl 0x1f]"),
        (0xf6d4_f065, "pli [r4, r5, rrx]"),
        (0xf410_f008, "nop"),
        (0xf610_f021, "nop"),
        (0xf69f_f02f, "nop"),
    ];
    let baseline = [
        (0xf5d0_f008_u32, "pld [r0, 0x8]"),
        (0xf750_f061, "pld [r0, -r1, rrx]"),
        (0xe590_0000, "ldr r0, [r0]"),
    ];
    let invalid = [
        0xf59f_f008_u32, // PC as an immediate PLDW base.
        0xf79f_f001,     // PC as a register PLDW base.
        0xf790_f00f,     // PC index.
        0xf6d0_f00f,
        0xf4df_e008, // Flipped fixed bits 15:12.
        0xf590_e008,
        0xf6d0_e021,
        0xf5d0_e008,
        0xf410_e008,
    ];
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        for revision in [None, Some(ArmRevision::V6), Some(ArmRevision::V6T2)] {
            let mode = DecodeMode::Arm;
            for (word, status, expected) in later
                .into_iter()
                .map(|(word, text)| {
                    if revision.is_some() {
                        (word, DecodeStatus::Unsupported, None)
                    } else {
                        (word, DecodeStatus::Decoded, Some(text))
                    }
                })
                .chain(
                    baseline
                        .into_iter()
                        .map(|(word, text)| (word, DecodeStatus::Decoded, Some(text))),
                )
                .chain(
                    invalid
                        .into_iter()
                        .map(|word| (word, DecodeStatus::InvalidEncoding, None)),
                )
            {
                let bytes = storage(&word.to_le_bytes(), mode, endian);
                let mut editor = code_editor(bytes.clone(), mode, endian, revision);
                let rows = editor.code_rows(1).unwrap();
                let row = &rows[0];
                assert_eq!(row.instruction.bytes(), bytes);
                assert_eq!(row.instruction.status, status, "{word:08x}, {revision:?}");
                if let Some(text) = expected {
                    assert_eq!(row.instruction.text, text, "{word:08x}, {revision:?}");
                } else {
                    check_refusal(&row.instruction);
                }
                assert!(row.instruction.address_operand.is_none());
                assert!(row.operand.is_none() && row.branch_target().is_none());
                cases += 1;
            }
        }
    }
    cases
}

pub fn check_processor_state_changes() -> usize {
    let mut cases = 0;
    for mode in [DecodeMode::Arm, DecodeMode::Thumb] {
        for endian in [Endian::Little, Endian::Big] {
            for operation in 0..8 {
                if operation == 0 && mode == DecodeMode::Thumb {
                    // This entire selector belongs to wide hints.
                    continue;
                }
                for flags in 0..8 {
                    for target in 0..32 {
                        let word = if mode == DecodeMode::Arm {
                            0xf100_0000 | operation << 17 | flags << 6 | target
                        } else {
                            0x8000_f3af | operation << 24 | flags << 21 | target << 16
                        };
                        let bytes = storage(&u32::to_le_bytes(word), mode, endian);
                        for revision in [None, Some(ArmRevision::V6), Some(ArmRevision::V6T2)] {
                            if mode == DecodeMode::Thumb && revision == Some(ArmRevision::V6) {
                                continue;
                            }
                            let mut editor = code_editor(bytes.clone(), mode, endian, revision);
                            let rows = editor.code_rows(1).unwrap();
                            let row = &rows[0];
                            let valid_mode = if operation % 2 == 0 {
                                target == 0
                            } else {
                                [16, 17, 18, 19, 22, 23, 26, 27, 31].contains(&target)
                            };
                            let valid_mask = match operation {
                                1 => flags == 0,
                                4..=7 => flags != 0,
                                _ => false,
                            };
                            let status = if !valid_mask || !valid_mode {
                                DecodeStatus::InvalidEncoding
                            } else if revision.is_some() && [22, 26].contains(&target) {
                                DecodeStatus::Unsupported
                            } else {
                                DecodeStatus::Decoded
                            };
                            assert_eq!(row.instruction.status, status, "{word:08x}, {revision:?}");
                            assert_eq!(row.instruction.bytes(), bytes);
                            assert!(row.branch_target().is_none() && row.operand.is_none());
                            if status == DecodeStatus::Decoded {
                                let suffix = if mode == DecodeMode::Thumb { ".w" } else { "" };
                                let expected = if operation == 1 {
                                    format!("cps{suffix} 0x{target:x}")
                                } else {
                                    let name = if operation < 6 { "cpsie" } else { "cpsid" };
                                    let mask = ["", "f", "i", "if", "a", "af", "ai", "aif"]
                                        [flags as usize];
                                    let mut expected = format!("{name}{suffix} {mask}");
                                    if operation % 2 != 0 {
                                        expected.push_str(&format!(", 0x{target:x}"));
                                    }
                                    expected
                                };
                                assert_eq!(row.instruction.text, expected, "{word:08x}");
                            } else {
                                check_refusal(&row.instruction);
                            }
                            cases += 1;
                        }
                    }
                }
            }

            // LLVM MC 23.1.6 for armv6t2-none-eabi and thumbv6t2-none-eabi.
            let (control, fixed, expected) = if mode == DecodeMode::Arm {
                (0xf10a_0093_u32, 0x0000_fe00, "cpsie i, 0x13")
            } else {
                (0x8553_f3af, 0x2800_000f, "cpsie.w i, 0x13")
            };
            let bytes = storage(&control.to_le_bytes(), mode, endian);
            let address = VirtualAddress::new(0);
            assert_eq!(
                decode_one(&bytes, address, mode, endian).unwrap().text,
                expected
            );
            cases += 1;
            for bit in 0..32 {
                let flip = 1 << bit;
                if fixed & flip == 0 {
                    continue;
                }
                let bytes = storage(&(control ^ flip).to_le_bytes(), mode, endian);
                let row = decode_one(&bytes, address, mode, endian).unwrap();
                assert_eq!(row.status, DecodeStatus::InvalidEncoding, "{bytes:02x?}");
                assert_eq!(row.bytes(), bytes);
                assert!(row.direct_branch.is_none() && row.address_operand.is_none());
                cases += 1;
            }
            for cut in 1..4 {
                let row = decode_one(&bytes[..cut], address, mode, endian).unwrap();
                assert_eq!(row.status, DecodeStatus::Truncated);
                assert_eq!(row.bytes(), &bytes[..cut]);
                cases += 1;
            }
            if mode == DecodeMode::Thumb {
                let mut editor = code_editor(bytes.clone(), mode, endian, Some(ArmRevision::V6));
                let rows = editor.code_rows(2).unwrap();
                assert_eq!(rows[0].instruction.status, DecodeStatus::Unsupported);
                assert_eq!(rows[0].instruction.bytes(), &bytes[..2]);
                assert_eq!(rows[1].instruction.bytes(), &bytes[2..]);
                cases += 1;
            }
        }
    }
    cases
}

pub fn check_breakpoints_and_wide_hints() -> usize {
    let address = VirtualAddress::new(0x1000);
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        for condition in 0..16 {
            // LLVM MC BKPT #0x1234, with all possible condition-field values.
            let word = (condition << 28) | 0x0121_2374;
            let mode = DecodeMode::Arm;
            let bytes = storage(&u32::to_le_bytes(word), mode, endian);
            let row = decode_one(&bytes, address, mode, endian).unwrap();
            assert_eq!(row.bytes(), bytes);
            match condition {
                14 => assert_eq!(row.text, "bkpt 0x1234"),
                15 => assert!(!row.text.starts_with("bkpt")),
                _ => {
                    assert_eq!(row.status, DecodeStatus::InvalidEncoding);
                    assert!(row.text.starts_with("db ") && row.text.contains("AL condition"));
                }
            }
            assert!(row.direct_branch.is_none() && row.address_operand.is_none());
            cases += 1;
        }
        let mode = DecodeMode::Thumb;
        for value in 0..=u8::MAX {
            let bytes = storage(&[value, 0xbe], mode, endian);
            let row = decode_one(&bytes, address, mode, endian).unwrap();
            assert_eq!(row.text, format!("bkpt 0x{value:x}"));
            assert_eq!(row.bytes(), bytes);
            assert_eq!(row.status, DecodeStatus::Decoded);
            assert!(row.direct_branch.is_none() && row.address_operand.is_none());
            cases += 1;

            let bytes = storage(&[0xaf, 0xf3, value, 0x80], mode, endian);
            let mut editor = code_editor(bytes.clone(), mode, endian, Some(ArmRevision::V6T2));
            let rows = editor.code_rows(1).unwrap();
            assert_eq!(rows[0].instruction.status, DecodeStatus::Decoded);
            assert_eq!(rows[0].instruction.text, "nop.w");
            assert_eq!(rows[0].instruction.bytes(), bytes);
            assert!(rows[0].branch_target().is_none() && rows[0].operand.is_none());
            cases += 1;
        }

        for upper in [0x95, 0xd5] {
            // These share the first halfword of CPS but belong to B.W and BL.
            let bytes = storage(&[0xaf, 0xf3, 0x53, upper], mode, endian);
            let row = decode_one(&bytes, address, mode, endian).unwrap();
            assert_eq!(row.status, DecodeStatus::Decoded);
            assert_eq!(row.bytes(), bytes);
            assert!(row.direct_branch.is_some());
            cases += 1;
        }
        for (middle, expected, after) in [
            (&[0x34, 0xbe][..], Some("bkpt 0x34"), "movne r0, 0x1"),
            (&[0xaf, 0xf3, 0x14, 0x80], Some("nopeq.w"), "movne r0, 0x1"),
            (&[0x62, 0xb6], None, "movs r0, 0x1"),
            (&[0xaf, 0xf3, 0x53, 0x85], None, "movs r0, 0x1"),
        ] {
            let input = [&[0x0c, 0xbf][..], middle, &[1, 0x20]].concat();
            let bytes = storage(&input, mode, endian);
            let mut editor = code_editor(bytes.clone(), mode, endian, Some(ArmRevision::V6T2));
            let rows = editor.code_rows(3).unwrap();
            assert_eq!(rows[1].instruction.bytes(), &bytes[2..2 + middle.len()]);
            if let Some(text) = expected {
                assert_eq!(rows[1].instruction.status, DecodeStatus::Decoded);
                assert_eq!(rows[1].instruction.text, text);
            } else {
                assert_eq!(rows[1].instruction.status, DecodeStatus::InvalidEncoding);
                assert!(
                    rows[1]
                        .instruction
                        .text
                        .contains("not permitted in a Thumb IT block")
                );
            }
            assert_eq!(rows[2].instruction.text, after);
            assert_eq!(rows[2].thumb_it_unknown, expected.is_none());
            cases += 1;
        }
    }
    cases
}

pub fn check_exclusive_transfers() -> usize {
    let arm = DecodeMode::Arm;
    let thumb = DecodeMode::Thumb;
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        // Arm DDI 0406C.d, LDREX(D) and STREX(D). A32 pairs are even and
        // implicit. T32 lets the encoding select both data registers.
        for pair in [false, true] {
            for base in 0..16 {
                for data in 0..16 {
                    let arm_pair_ok = !pair || data % 2 == 0 && data != 14;
                    let arm_load = if pair { 0xe1b0_0f9f } else { 0xe190_0f9f };
                    let thumb_load = if pair { 0x077f_e8d0 } else { 0x0fff_e850 };
                    assert_exclusive(
                        arm_load | base << 16 | data << 12,
                        arm,
                        endian,
                        arm_pair_ok && base != 15 && data != 15,
                    );
                    assert_exclusive(
                        thumb_load | base | data << 28,
                        thumb,
                        endian,
                        base != 15 && data != 15 && (!pair || data != 7),
                    );
                    cases += 2;

                    for status in 0..16 {
                        let valid = base != 15
                            && data != 15
                            && status != 15
                            && status != base
                            && status != data;
                        let arm_store = if pair { 0xe1a0_0f90 } else { 0xe180_0f90 };
                        let thumb_store = if pair {
                            0x0770_e8c0 | status << 16
                        } else {
                            0x00ff_e840 | status << 24
                        };
                        assert_exclusive(
                            arm_store | base << 16 | status << 12 | data,
                            arm,
                            endian,
                            valid && arm_pair_ok && (!pair || status != data + 1),
                        );
                        assert_exclusive(
                            thumb_store | base | data << 28,
                            thumb,
                            endian,
                            valid && (!pair || status != 7),
                        );
                        cases += 2;
                    }
                }
            }
        }

        for (word, mode) in [
            (0xe1d3_2b9f, arm), // Missing fixed bit, not an ordered transfer.
            (0xe1f3_279f, arm),
            (0xe1d3_2f9e, arm), // Changed spare field in a load.
            (0xe1c6_4b95, arm),
            (0xe1e6_5f95, arm), // STREXH status overlaps its source.
            (0xe193_2d9f, arm), // Unallocated order selector.
            (0xe1b4_2c9f, arm), // No nonexclusive acquire doubleword.
            (0xe183_ec92, arm), // Nonexclusive release must not have a status register.
            (0xe193_2e9e, arm), // Ordered load with a changed spare field.
            (0x2eff_e853, thumb),
            (0x2f4e_e8d3, thumb),
            (0x2e4f_e8d3, thumb),
            (0x237e_e8d4, thumb),
            (0x5e44_e8c6, thumb),
            (0x2f6f_e8d3, thumb),
            (0x2fbf_e8c3, thumb),
            (0x2eaf_e8d3, thumb),
            (0x2373_e8c6, thumb), // STREXD status overlaps its second source.
            (0x22ff_e8d4, thumb), // LDAEXD with duplicate destinations.
            (0x23f3_e8c6, thumb), // STLEXD status overlaps its second source.
        ] {
            assert_exclusive(word, mode, endian, false);
            cases += 1;
        }
        for word in [0xf002_e8df_u32, 0xf012_e8d0] {
            // TBB/TBH use the same upper halfword as extended loads.
            let bytes = storage(&word.to_le_bytes(), thumb, endian);
            for revision in [None, Some(ArmRevision::V6T2)] {
                let mut editor = code_editor(bytes.clone(), thumb, endian, revision);
                let row = &editor.code_rows(1).unwrap()[0].instruction;
                assert_eq!(row.status, DecodeStatus::Decoded);
                assert_eq!(row.bytes(), bytes);
                assert!(row.text.starts_with(if word >> 16 & 0x10 == 0 {
                    "tbb "
                } else {
                    "tbh "
                }));
                cases += 1;
            }
        }

        // ITE EQ, an exclusive load in the first slot and a word store in
        // the second. A rejected load retires IT state without splitting it.
        for (field, expected) in [(0x2f, Some("ldrexeq r2, [r3, 0x3fc]")), (0x2e, None)] {
            let input = [
                0x0c, 0xbf, 0x53, 0xe8, 0xff, field, 0x46, 0xe8, 3, 0x54, 1, 0x20,
            ];
            let bytes = storage(&input, thumb, endian);
            for revision in [None, Some(ArmRevision::V6T2)] {
                let mut editor = code_editor(bytes.clone(), thumb, endian, revision);
                let rows = editor.code_rows(4).unwrap();
                assert_eq!(rows[1].instruction.bytes(), &bytes[2..6]);
                assert_eq!(rows[2].instruction.bytes(), &bytes[6..10]);
                assert_eq!(rows[3].instruction.bytes(), &bytes[10..]);
                if let Some(text) = expected {
                    assert_eq!(rows[1].instruction.text, text);
                    assert_eq!(rows[2].instruction.text, "strexne r4, r5, [r6, 0xc]");
                } else {
                    assert_eq!(rows[1].instruction.status, DecodeStatus::InvalidEncoding);
                    assert_eq!(rows[2].instruction.text, "strex r4, r5, [r6, 0xc]");
                }
                assert_eq!(rows[2].thumb_it_unknown, expected.is_none());
                assert_eq!(rows[3].instruction.text, "movs r0, 0x1");
                assert!(
                    rows.iter()
                        .all(|row| row.operand.is_none() && row.branch_target().is_none())
                );
                cases += 1;
            }
        }
    }
    cases
}

fn assert_exclusive(word: u32, mode: DecodeMode, endian: Endian, valid: bool) {
    let bytes = storage(&word.to_le_bytes(), mode, endian);
    let at = VirtualAddress::new(0);
    let row = decode_one(&bytes, at, mode, endian).unwrap();
    let expected = if valid {
        DecodeStatus::Decoded
    } else {
        DecodeStatus::InvalidEncoding
    };
    assert_eq!(row.status, expected, "{mode:?} {word:08x}, {}", row.text);
    assert_eq!(row.bytes(), bytes);
    assert!(row.address_operand.is_none() && row.direct_branch.is_none());
}

/// A version without the instruction names the one that has it. Another
/// refused row starts with its bytes.
fn check_refusal(instruction: &DecodedInstruction) {
    if instruction.status == DecodeStatus::Unsupported {
        assert!(
            instruction.text.contains("requires ") || instruction.text.starts_with("not in "),
            "{}",
            instruction.text
        );
    } else {
        assert!(instruction.text.starts_with("db "), "{}", instruction.text);
    }
}

fn storage(bytes: &[u8], mode: DecodeMode, endian: Endian) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    if endian == Endian::Big {
        let unit = if mode == DecodeMode::Arm { 4 } else { 2 };
        for unit in bytes.chunks_exact_mut(unit) {
            unit.reverse();
        }
    }
    bytes
}

fn code_editor(
    bytes: Vec<u8>,
    mode: DecodeMode,
    endian: Endian,
    revision: Option<ArmRevision>,
) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
    editor.dispatch(Command::SetEndian(Some(endian))).unwrap();
    editor.dispatch(Command::SetArmRevision(revision)).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
}
