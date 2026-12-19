//! Literal-pool loads assembled with LLVM MC 23.1.6 for armv6 and thumbv6t2.

use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{
    AddressOperand, ArmRevision, DecodeMode, DecodeStatus, decode_one,
};
use hiewbie_core::{
    Command, Document, Editor, Effect, FileOffset, MemorySource, ReferenceKind,
    ReferenceListProgress, ViewMode,
};

pub fn check() -> usize {
    let arm = DecodeMode::Arm;
    let thumb = DecodeMode::Thumb;
    let mut cases = 0;
    for (mode, little, text, target) in [
        (
            arm,
            [0x11, 0x00, 0x5f, 0xe5],
            "ldrb r0, [pc, -0x11]",
            0x0ff7,
        ),
        (arm, [0xb2, 0x14, 0xdf, 0xe1], "ldrh r1, [pc, 0x42]", 0x104a),
        (
            arm,
            [0xd4, 0x22, 0x5f, 0x11],
            "ldrsbne r2, [pc, -0x24]",
            0x0fe4,
        ),
        (
            arm,
            [0xf8, 0x31, 0x5f, 0xe1],
            "ldrsh r3, [pc, -0x18]",
            0x0ff0,
        ),
        (
            arm,
            [0xd0, 0x81, 0x4f, 0xe1],
            "ldrd r8, sb, [pc, -0x10]",
            0x0ff8,
        ),
        (
            arm,
            [0xdc, 0xc0, 0xcf, 0xe1],
            "ldrd ip, sp, [pc, 0xc]",
            0x1014,
        ),
        (
            thumb,
            [0x1f, 0xf8, 0x11, 0x00],
            "ldrb.w r0, [pc, -0x11]",
            0x0ff3,
        ),
        (
            thumb,
            [0xbf, 0xf8, 0x42, 0x10],
            "ldrh.w r1, [pc, 0x42]",
            0x1046,
        ),
        (
            thumb,
            [0x1f, 0xf9, 0x24, 0x20],
            "ldrsb.w r2, [pc, -0x24]",
            0x0fe0,
        ),
        (
            thumb,
            [0x3f, 0xf9, 0x18, 0x30],
            "ldrsh.w r3, [pc, -0x18]",
            0x0fec,
        ),
        (
            thumb,
            [0x5f, 0xe9, 0x04, 0x85],
            "ldrd r8, r5, [pc, -0x10]",
            0x0ff4,
        ),
        (
            thumb,
            [0xdf, 0xe9, 0x03, 0x43],
            "ldrd r4, r3, [pc, 0xc]",
            0x1010,
        ),
    ] {
        for endian in [Endian::Little, Endian::Big] {
            let bytes = storage(little, mode, endian);
            let address = if mode == thumb { 0x1002 } else { 0x1000 };
            let decoded = decode_one(&bytes, VirtualAddress::new(address), mode, endian).unwrap();
            assert_eq!(decoded.status, DecodeStatus::Decoded, "{text}");
            assert_eq!(decoded.text, text);
            assert_eq!(decoded.bytes(), &bytes);
            assert_eq!(decoded.address_operand, memory(target));
            assert!(decoded.direct_branch.is_none());
            let truncated =
                decode_one(&bytes[..3], VirtualAddress::new(address), mode, endian).unwrap();
            assert_eq!(truncated.status, DecodeStatus::Truncated);
            assert_eq!(truncated.address_operand, None);

            for revision in [ArmRevision::V6, ArmRevision::V6T2] {
                let mut editor = code_editor(bytes.to_vec(), mode, endian, revision);
                let row = &editor.code_rows(1).unwrap()[0].instruction;
                let supported = mode == arm || revision == ArmRevision::V6T2;
                let first = u16::from_le_bytes([little[0], little[1]]);
                let (length, status) = if supported {
                    (4, DecodeStatus::Decoded)
                } else if first & 0xf801 == 0xe801 {
                    (2, DecodeStatus::InvalidEncoding)
                } else {
                    (2, DecodeStatus::Unsupported)
                };
                assert_eq!(row.status, status, "{text} in {revision}");
                assert_eq!(row.bytes(), &bytes[..length]);
                assert_eq!(row.address_operand.is_some(), supported);
                cases += 1;
            }
            cases += 2;
        }
    }

    for endian in [Endian::Little, Endian::Big] {
        for (mode, little) in [
            (arm, [0xd0, 0x91, 0x4f, 0xe1]),   // odd first register in A32 LDRD
            (arm, [0xd0, 0xe1, 0x4f, 0xe1]),   // pair includes PC
            (arm, [0x11, 0xf0, 0x5f, 0xe5]),   // LDRB with PC destination
            (arm, [0xd0, 0x81, 0x4f, 0xe0]),   // A32 post-indexed literal LDRD
            (arm, [0xd0, 0x81, 0x6f, 0xe1]),   // A32 literal LDRD with writeback
            (thumb, [0x5f, 0xe9, 0x04, 0x88]), // duplicate T32 LDRD destinations
            (thumb, [0x5f, 0xe9, 0x04, 0xf8]), // PC in T32 LDRD pair
            (thumb, [0x7f, 0xe9, 0x04, 0x85]), // T32 literal LDRD with writeback
        ] {
            let bytes = storage(little, mode, endian);
            let row = decode_one(&bytes, VirtualAddress::new(0), mode, endian).unwrap();
            assert_eq!(row.status, DecodeStatus::InvalidEncoding, "{bytes:02x?}");
            assert_eq!(row.bytes(), &bytes);
            assert_eq!(row.address_operand, None);
            cases += 1;
        }
        let bytes = storage([0x5f, 0xe9, 4, 0xd5], thumb, endian); // SP needs Armv8-A.
        let mut editor = code_editor(bytes.to_vec(), thumb, endian, ArmRevision::V6T2);
        let row = &editor.code_rows(1).unwrap()[0].instruction;
        assert_eq!(row.status, DecodeStatus::Unsupported);
        assert_eq!(row.address_operand, None);
        let row = decode_one(&bytes, VirtualAddress::new(0), thumb, endian).unwrap();
        assert_eq!(row.status, DecodeStatus::Decoded);
        assert_eq!(row.address_operand, memory(0xffff_fff4));
        cases += 2;

        let bytes = storage([0xdc, 0xc0, 0xcf, 0xe1], arm, endian);
        let row = decode_one(&bytes, VirtualAddress::new(0xffff_fffc), arm, endian).unwrap();
        assert_eq!(row.address_operand, memory(16));
        let row = decode_one(&bytes, VirtualAddress::new(0x1_0000_0000), arm, endian).unwrap();
        assert_eq!(row.address_operand, None);
        cases += 2;

        // NOP, IT EQ, and a dual-register literal load in the IT block.
        let input = [
            storage([0x00, 0xbf, 0x08, 0xbf], thumb, endian),
            storage([0xdf, 0xe9, 3, 0x43], thumb, endian),
        ]
        .concat();
        let mut editor = code_editor(input, thumb, endian, ArmRevision::V6T2);
        let rows = editor.code_rows(3).unwrap();
        assert_eq!(rows[2].instruction.text, "ldrdeq r4, r3, [pc, 0xc]");
        assert_eq!(rows[2].instruction.address_operand, memory(20));
        cases += 1;

        for (mode, load, target) in [
            (arm, [0xdc, 0xc0, 0xcf, 0xe1], 20),
            (thumb, [0xdf, 0xe9, 3, 0x43], 16),
        ] {
            let source = storage(load, mode, endian);
            let mut input = source.to_vec();
            input.resize(32, 0);
            let mut editor = code_editor(input, mode, endian, ArmRevision::V6T2);
            editor
                .dispatch(Command::Goto(FileOffset::new(target)))
                .unwrap();
            editor
                .dispatch(Command::OpenReferenceList {
                    scope: None,
                    raw_pointers: Some(false),
                })
                .unwrap();
            let progress = (0..32)
                .map(|_| editor.step_reference_list(64).unwrap())
                .find(|progress| *progress != ReferenceListProgress::Scanning);
            assert_eq!(progress, Some(ReferenceListProgress::Complete));
            let hits = editor.reference_list().unwrap().hits();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].source.offset, FileOffset::new(0));
            assert_eq!(hits[0].kind, ReferenceKind::PcRelative);
            assert_eq!(hits[0].bytes(), &source);
            editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(0));
            editor.dispatch(Command::ReturnNavigation).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(target));
            assert_eq!(editor.decode_context().mode, Some(mode));
            cases += 1;
        }
    }
    cases
}

pub fn check_arm_transfer_zero_offsets() -> usize {
    // LLVM MC 23.1.6, armv6-none-eabi and thumbv6t2-none-eabi.
    let arm = DecodeMode::Arm;
    let thumb = DecodeMode::Thumb;
    let a32 = [
        (0xe514_2000u32, "ldr r2, [r4, -0x0]", None),
        (0xe534_2000, "ldr r2, [r4, -0x0]!", None),
        (0xe414_2000, "ldr r2, [r4], -0x0", None),
        (0xe594_2000, "ldr r2, [r4]", None),
        (0xe504_2000, "str r2, [r4, -0x0]", None),
        (0xe154_20b0, "ldrh r2, [r4, -0x0]", None),
        (0xe174_20b0, "ldrh r2, [r4, -0x0]!", None),
        (0xe054_20b0, "ldrh r2, [r4], -0x0", None),
        (0xe144_20d0, "ldrd r2, r3, [r4, -0x0]", None),
        (0xe144_20f0, "strd r2, r3, [r4, -0x0]", None),
        (0xed34_4900, "ldc p9, c4, [r4, -0x0]!", None),
        (0xec34_4900, "ldc p9, c4, [r4], -0x0", None),
        (0xed1f_4900, "ldc p9, c4, [pc, -0x0]", memory(0x1008)),
        (0xed24_4900, "stc p9, c4, [r4, -0x0]!", None),
        (0xf55f_f000, "pld [pc, -0x0]", memory(0x1008)),
        (0xe51f_0000, "ldr r0, [pc, -0x0]", memory(0x1008)),
        (0xe15f_00b0, "ldrh r0, [pc, -0x0]", memory(0x1008)),
    ];
    let t32 = [
        (
            [0x1f, 0xed, 0x00, 0x49],
            "ldc p9, c4, [pc, -0x0]",
            memory(0x1004),
        ),
        ([0x34, 0xed, 0x00, 0x49], "ldc p9, c4, [r4, -0x0]!", None),
        ([0x34, 0xec, 0x00, 0x49], "ldc p9, c4, [r4], -0x0", None),
        ([0x94, 0xed, 0x00, 0x49], "ldc p9, c4, [r4]", None),
        ([0x54, 0xe9, 0x00, 0x23], "ldrd r2, r3, [r4, -0x0]", None),
    ];
    let mut cases = 0;
    for (mode, little, text, target) in a32
        .map(|(word, text, target)| (arm, word.to_le_bytes(), text, target))
        .into_iter()
        .chain(t32.map(|(bytes, text, target)| (thumb, bytes, text, target)))
    {
        for endian in [Endian::Little, Endian::Big] {
            let bytes = storage(little, mode, endian);
            let address = if mode == arm { 0x1000 } else { 0x1002 };
            let row = decode_one(&bytes, VirtualAddress::new(address), mode, endian).unwrap();
            assert_eq!(row.status, DecodeStatus::Decoded, "{text}");
            assert_eq!(row.text, text);
            assert_eq!(row.bytes(), bytes);
            assert_eq!(row.address_operand, target);
            assert!(row.direct_branch.is_none());
            for revision in [ArmRevision::V6, ArmRevision::V6T2] {
                let mut editor = code_editor(bytes.to_vec(), mode, endian, revision);
                let row = &editor.code_rows(1).unwrap()[0].instruction;
                if mode == thumb && revision == ArmRevision::V6 {
                    // Classic Thumb reads this prefix as a detached BLX suffix.
                    let first = u16::from_le_bytes([little[0], little[1]]);
                    let status = if first & 1 == 0 {
                        DecodeStatus::Unsupported
                    } else {
                        DecodeStatus::InvalidEncoding
                    };
                    assert_eq!(row.status, status, "{text} in {revision}");
                    assert_eq!(row.bytes(), &bytes[..2]);
                    assert_eq!(row.address_operand, None);
                } else {
                    assert_eq!(row.status, DecodeStatus::Decoded, "{text} in {revision}");
                    assert_eq!(row.text, text);
                    assert_eq!(row.bytes(), bytes);
                }
                cases += 1;
            }
            cases += 1;
        }
    }
    for endian in [Endian::Little, Endian::Big] {
        // IT EQ, LDC with writeback, then unconditional NOP.
        let input = [
            storage([0x08, 0xbf, 0x34, 0xed], thumb, endian),
            storage([0x00, 0x49, 0x00, 0xbf], thumb, endian),
        ]
        .concat();
        let mut editor = code_editor(input, thumb, endian, ArmRevision::V6T2);
        let rows = editor.code_rows(3).unwrap();
        assert_eq!(rows[1].offset, FileOffset::new(2));
        assert_eq!(rows[1].instruction.text, "ldceq p9, c4, [r4, -0x0]!");
        assert_eq!(rows[2].offset, FileOffset::new(6));
        assert_eq!(rows[2].instruction.text, "nop");
        cases += 1;
    }
    for (mode, little, target) in [
        (arm, [0x00, 0x00, 0x5f, 0xe5], 8),
        (thumb, [0x1f, 0xed, 0x00, 0x49], 4),
    ] {
        for endian in [Endian::Little, Endian::Big] {
            let bytes = storage(little, mode, endian);
            let mut input = bytes.to_vec();
            input.resize(16, 0);
            let mut editor = code_editor(input, mode, endian, ArmRevision::V6T2);
            editor
                .dispatch(Command::Goto(FileOffset::new(target)))
                .unwrap();
            editor
                .dispatch(Command::OpenReferenceList {
                    scope: None,
                    raw_pointers: Some(false),
                })
                .unwrap();
            let progress = (0..32)
                .map(|_| editor.step_reference_list(64).unwrap())
                .find(|progress| *progress != ReferenceListProgress::Scanning);
            assert_eq!(progress, Some(ReferenceListProgress::Complete));
            let [hit] = editor.reference_list().unwrap().hits() else {
                panic!("expected one reference to the PC-relative zero displacement");
            };
            assert_eq!(hit.source.offset, FileOffset::new(0));
            assert_eq!(hit.kind, ReferenceKind::PcRelative);
            assert_eq!(hit.bytes(), bytes);
            editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(0));
            assert!(
                editor.code_rows(1).unwrap()[0]
                    .instruction
                    .text
                    .contains("-0x0")
            );
            editor.dispatch(Command::ReturnNavigation).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(target));
            cases += 1;
        }
    }
    cases
}

pub fn check_a32_single_transfers() -> usize {
    // LLVM MC 23.1.6, armv6-none-eabi, .syntax unified and .arm.
    let positives = [
        (0xe591_0014, "ldr r0, [r1, 0x14]", None),
        (0x1532_5010, "ldrne r5, [r2, -0x10]!", None),
        (0xe493_f020, "ldr pc, [r3], 0x20", None),
        (0xe71f_76c4, "ldr r7, [pc, -r4, asr 13]", None),
        (0xe478_5005, "ldrbt r5, [r8], -0x5", None),
        (0xe6bd_6066, "ldrt r6, [sp],  r6, rrx", None),
        (0xe7e4_2105, "strb r2, [r4, r5, lsl 2]!", None),
        (0xe68d_8660, "str r8, [sp],  r0, ror 12", None),
        (0xe7a2_1002, "str r1, [r2, r2]!", None),
        (0xe6a2_f003, "strt pc, [r2],  r3", None),
        (0xe661_4320, "strbt r4, [r1], - r0, lsr 6", None),
        (0xe58f_f004, "str pc, [pc, 0x4]", memory(0x100c)),
        (0xe54f_1004, "strb r1, [pc, -0x4]", memory(0x1004)),
        (0xe52d_3004, "push {r3}", None),
        (0xe49d_f004, "pop {pc}", None),
        (0xe59f_6004, "ldr r6, [pc, 0x4]", memory(0x100c)),
        (0xe5df_0000, "ldrb r0, [pc]", memory(0x1008)),
        (0xe651_0f92, "uadd8 r0, r1, r2", None),
        (0xf5df_f000, "pld [pc]", memory(0x1008)),
    ];
    let rejected = [
        0xe491_1004, // LDR post-indexed with a base/destination collision.
        0xe5bf_f008, // LDR PC literal with writeback.
        0xe49f_0004, // LDR literal using post-indexing.
        0xe5d0_f000, // LDRB with PC destination.
        0xe5c0_f000, // STRB with PC source.
        0xe790_100f, // LDR with PC as offset register.
        0xe4b0_f004, // LDRT with PC destination.
        0xe661_f320, // STRBT with PC source.
        0xe6a2_f00f, // STRT with PC as offset register.
        0xe67f_5005, // LDRBT with PC base.
        0xe5a1_1004, // STR pre-indexed with a base/source collision.
        0xe5af_f008, // STR to a PC base with writeback.
        0xe52d_d004, // Single-register PUSH with SP in the list.
        0xe49d_d004, // Single-register POP with SP in the list.
    ];
    let mode = DecodeMode::Arm;
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        let address = VirtualAddress::new(0x1000);
        for (word, text, operand) in positives {
            let bytes = storage(u32::to_le_bytes(word), mode, endian);
            let row = decode_one(&bytes, address, mode, endian).unwrap();
            assert_eq!(row.status, DecodeStatus::Decoded, "{word:08x}");
            assert_eq!(row.text, text);
            assert_eq!(row.address_operand, operand, "{text}");
            assert_eq!(row.bytes(), bytes);
            assert!(row.direct_branch.is_none());
            for cut in 1..4 {
                let tail = decode_one(&bytes[..cut], address, mode, endian).unwrap();
                assert_eq!(tail.status, DecodeStatus::Truncated);
                assert_eq!(tail.bytes(), &bytes[..cut]);
                cases += 1;
            }
            for revision in [ArmRevision::V6, ArmRevision::V6T2] {
                let mut editor = code_editor(bytes.to_vec(), mode, endian, revision);
                let row = &editor.code_rows(1).unwrap()[0].instruction;
                assert_eq!(row.status, DecodeStatus::Decoded, "{text} in {revision}");
                assert_eq!(row.text, text);
                assert_eq!(row.bytes(), bytes);
                cases += 1;
            }
            cases += 1;
        }
        for word in rejected {
            let bytes = storage(u32::to_le_bytes(word), mode, endian);
            let row = decode_one(&bytes, address, mode, endian).unwrap();
            assert_eq!(
                row.status,
                DecodeStatus::InvalidEncoding,
                "{word:08x}: {}",
                row.text
            );
            assert_eq!(row.bytes(), bytes);
            assert_eq!(row.address_operand, None);
            assert!(row.direct_branch.is_none());
            for revision in [ArmRevision::V6, ArmRevision::V6T2] {
                let mut editor = code_editor(bytes.to_vec(), mode, endian, revision);
                let rows = editor.code_rows(1).unwrap();
                assert_eq!(rows[0].instruction.status, DecodeStatus::InvalidEncoding);
                assert_eq!(rows[0].instruction.bytes(), bytes);
                assert_eq!(rows[0].branch_number, None);
                cases += 1;
            }
            cases += 1;
        }

        let store = storage(0xe58f_f004u32.to_le_bytes(), mode, endian);
        let row = decode_one(&store, VirtualAddress::new(0xffff_fffc), mode, endian).unwrap();
        assert_eq!(row.address_operand, memory(8));
        let row = decode_one(&store, VirtualAddress::new(0x1001), mode, endian).unwrap();
        assert_eq!(row.status, DecodeStatus::Decoded);
        assert_eq!(row.address_operand, None);
        cases += 2;

        let words = [
            0xe5bf_f008, // Invalid PC writeback, still a complete A32 row.
            0xe58f_000c, // STR at 0x04 writes to 0x18.
            0xe1a0_0000,
            0xe59f_f004, // LDR PC at 0x0c reads the slot at 0x18.
            0xe1a0_0000,
            0xe54f_1004, // STRB at 0x14 writes to 0x18.
            0x0000_0020, // File-backed slot with an A32 destination.
            0xe1a0_0000,
            0xe12f_ff1e, // BX LR.
        ];
        let bytes = words
            .into_iter()
            .flat_map(|word| storage(u32::to_le_bytes(word), mode, endian))
            .collect();
        let mut editor = code_editor(bytes, mode, endian, ArmRevision::V6);
        let rows = editor.code_rows(4).unwrap();
        assert_eq!(rows[0].instruction.status, DecodeStatus::InvalidEncoding);
        assert_eq!(rows[0].branch_number, None);
        assert_eq!(rows[1].offset, FileOffset::new(4));
        assert_eq!(
            rows[3].instruction.address_operand,
            Some(AddressOperand::Indirect {
                slot: VirtualAddress::new(0x18),
                width: 4,
            })
        );
        editor
            .dispatch(Command::Goto(FileOffset::new(0x18)))
            .unwrap();
        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: Some(false),
            })
            .unwrap();
        let progress = (0..32)
            .map(|_| editor.step_reference_list(64).unwrap())
            .find(|progress| *progress != ReferenceListProgress::Scanning);
        assert_eq!(progress, Some(ReferenceListProgress::Complete));
        let hits = editor.reference_list().unwrap().hits();
        assert_eq!(hits.len(), 3);
        for (hit, (from, word)) in hits
            .iter()
            .zip([(4, words[1]), (12, words[3]), (20, words[5])])
        {
            assert_eq!(hit.source.offset, FileOffset::new(from));
            assert_eq!(hit.kind, ReferenceKind::PcRelative);
            assert_eq!(hit.bytes(), storage(word.to_le_bytes(), mode, endian));
        }
        editor.dispatch(Command::FollowReferenceHit(2)).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(20));
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0x18));
        cases += 1;
    }
    cases
}

pub fn check_a32_extra_transfers() -> usize {
    // LLVM MC 23.1.6, armv6-none-eabi and armv6t2-none-eabi.
    let armv6 = [
        (0xe1d1_0fbf, "ldrh r0, [r1, 0xff]", None),
        (0xe165_3fbf, "strh r3, [r5, -0xff]!", None),
        (0x1112_50d7, "ldrsbne r5, [r2, -r7]", None),
        (0xe092_10f3, "ldrsh r1, [r2], r3", None),
        (0xe1a2_10b2, "strh r1, [r2, r2]!", None),
        (0xe184_00d5, "ldrd r0, r1, [r4, r5]", None),
        (0xe043_c0d4, "ldrd ip, sp, [r3], -0x4", None),
        (0xe1c7_6fff, "strd r6, r7, [r7, 0xff]", None),
        (0xe184_00f1, "strd r0, r1, [r4, r1]", None),
        (0xe15f_14b5, "ldrh r1, [pc, -0x45]", memory(0x0fc3)),
        (0xe1df_25d6, "ldrsb r2, [pc, 0x56]", memory(0x105e)),
        (0xe15f_33f4, "ldrsh r3, [pc, -0x34]", memory(0x0fd4)),
        (0xe1cf_42d4, "ldrd r4, r5, [pc, 0x24]", memory(0x102c)),
        (0xe1cf_12b4, "strh r1, [pc, 0x24]", memory(0x102c)),
        (0xe14f_42f4, "strd r4, r5, [pc, -0x24]", memory(0x0fe4)),
        (0xe000_0291, "mul r0, r1, r2", None),
        (0xe102_0091, "swp r0, r1, [r2]", None),
        (0xe191_0f9f, "ldrex r0, [r1]", None),
        (0xe651_0f92, "uadd8 r0, r1, r2", None),
        (0xf5df_f000, "pld [pc]", memory(0x1008)),
    ];
    let later = [
        (0x10f1_34b2, "ldrhtne r3, [r1], 0x42", None),
        (0xe024_20b5, "strht r2, [r4], -r5", None),
        (0xe074_31d2, "ldrsbt r3, [r4], -0x12", None),
        (0xe0b4_50f5, "ldrsht r5, [r4], r5", None),
    ];
    let rejected = [
        0xe1d0_f0b0, // LDRH into PC.
        0xe1c0_f0b0, // STRH from PC.
        0xe1d0_f0d0, // LDRSB into PC.
        0xe1d0_f0f0, // LDRSH into PC.
        0xe190_10ff, // LDRSH with PC offset.
        0xe180_10bf, // STRH with PC offset.
        0xe190_11b1, // LDRH register with nonzero fixed field.
        0xe0d1_10b4, // LDRH base/destination collision.
        0xe161_10b4, // STRH base/source collision.
        0xe07f_10b4, // LDRHT with PC base.
        0xe0b1_10d4, // LDRSBT base/destination collision.
        0xe0a4_20bf, // STRHT with PC offset.
        0xe1c1_10d0, // LDRD odd first destination.
        0xe1c0_e0d0, // LDRD pair includes PC.
        0xe1c1_10f0, // STRD odd first source.
        0xe1c0_e0f0, // STRD pair includes PC.
        0xe184_00d0, // LDRD offset overlaps first destination.
        0xe184_00d1, // LDRD offset overlaps second destination.
        0xe184_00df, // LDRD with PC offset.
        0xe0e4_00d4, // Unallocated dual load with P=0/W=1.
        0xe0e4_00f4, // Unallocated dual store with P=0/W=1.
        0xe1e1_00d4, // LDRD writeback overlaps second destination.
        0xe0c1_00f4, // STRD writeback overlaps second source.
        0xe1ef_01b0, // STRH with PC writeback.
        0xe06f_40d4, // LDRD literal with P=0/W=1.
        0xe0df_10b4, // LDRH literal uses post-indexing.
        0xe1ff_20d4, // LDRSB literal with PC writeback.
    ];
    let mode = DecodeMode::Arm;
    let address = VirtualAddress::new(0x1000);
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        let accepted = armv6
            .into_iter()
            .map(|case| (case, false))
            .chain(later.into_iter().map(|case| (case, true)));
        for ((word, text, operand), requires_thumb2) in accepted {
            let bytes = storage(u32::to_le_bytes(word), mode, endian);
            let row = decode_one(&bytes, address, mode, endian).unwrap();
            assert_eq!(row.status, DecodeStatus::Decoded, "{word:08x}");
            assert_eq!(row.text, text);
            assert_eq!(row.address_operand, operand, "{text}");
            assert_eq!(row.bytes(), bytes);
            assert!(row.direct_branch.is_none());
            for cut in 1..4 {
                let tail = decode_one(&bytes[..cut], address, mode, endian).unwrap();
                assert_eq!(tail.status, DecodeStatus::Truncated);
                assert_eq!(tail.bytes(), &bytes[..cut]);
                cases += 1;
            }
            for revision in [ArmRevision::V6, ArmRevision::V6T2] {
                let mut editor = code_editor(bytes.to_vec(), mode, endian, revision);
                editor.dispatch(Command::SetRawBase(address)).unwrap();
                let row = &editor.code_rows(1).unwrap()[0].instruction;
                if requires_thumb2 && revision == ArmRevision::V6 {
                    assert_eq!(row.status, DecodeStatus::Unsupported, "{text}");
                } else {
                    assert_eq!(row.status, DecodeStatus::Decoded, "{text} in {revision}");
                    assert_eq!(row.text, text);
                    assert_eq!(row.address_operand, operand, "{text}");
                }
                assert_eq!(row.bytes(), bytes);
                cases += 1;
            }
            cases += 1;
        }
        for word in rejected {
            let bytes = storage(u32::to_le_bytes(word), mode, endian);
            let row = decode_one(&bytes, address, mode, endian).unwrap();
            assert_eq!(
                row.status,
                DecodeStatus::InvalidEncoding,
                "{word:08x}: {}",
                row.text
            );
            assert_eq!(row.bytes(), bytes);
            assert_eq!(row.address_operand, None);
            assert!(row.direct_branch.is_none());
            for revision in [ArmRevision::V6, ArmRevision::V6T2] {
                let mut editor = code_editor(bytes.to_vec(), mode, endian, revision);
                let row = &editor.code_rows(1).unwrap()[0];
                assert_eq!(
                    row.instruction.status,
                    DecodeStatus::InvalidEncoding,
                    "{word:08x} in {revision}"
                );
                assert_eq!(row.instruction.bytes(), bytes);
                assert_eq!(row.branch_number, None);
                cases += 1;
            }
            cases += 1;
        }
        for (word, ip, operand) in [
            (0xe1cf_12b4, 0xffff_fffc, memory(0x28)),
            (0xe14f_42f4, 0, memory(0xffff_ffe4)),
            (0xe14f_42f4, 0x1001, None),
        ] {
            let bytes = storage(u32::to_le_bytes(word), mode, endian);
            let row = decode_one(&bytes, VirtualAddress::new(ip), mode, endian).unwrap();
            assert_eq!(row.status, DecodeStatus::Decoded);
            assert_eq!(row.address_operand, operand);
            cases += 1;
        }
        check_a32_extra_transfer_references(endian);
        cases += 1;
    }
    cases
}

fn check_a32_extra_transfer_references(endian: Endian) {
    let mode = DecodeMode::Arm;
    let words = [
        0xe1ef_01b0, // Rejected STRH with PC writeback.
        0xe1cf_00bc, // STRH from 0x04 to 0x18.
        0xe1df_20b8, // LDRH from 0x08 to 0x18.
        0xe1cf_40f4, // STRD from 0x0c to 0x18.
        0xe1cf_60d0, // LDRD from 0x10 to 0x18.
        0xe14f_80f4, // STRD from 0x14 to 0x18.
        0xe1a0_0000,
        0xe1a0_0000,
    ];
    let bytes = words
        .into_iter()
        .flat_map(|word| storage(u32::to_le_bytes(word), mode, endian))
        .collect();
    let mut editor = code_editor(bytes, mode, endian, ArmRevision::V6);
    let rows = editor.code_rows(6).unwrap();
    assert_eq!(rows[0].instruction.status, DecodeStatus::InvalidEncoding);
    assert_eq!(rows[0].branch_number, None);
    for (index, row) in rows.iter().enumerate().skip(1) {
        assert_eq!(row.offset, FileOffset::new(index as u64 * 4));
        assert_eq!(row.instruction.address_operand, memory(0x18));
    }
    editor
        .dispatch(Command::Goto(FileOffset::new(0x18)))
        .unwrap();
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: Some(false),
        })
        .unwrap();
    let progress = (0..32)
        .map(|_| editor.step_reference_list(64).unwrap())
        .find(|progress| *progress != ReferenceListProgress::Scanning);
    assert_eq!(progress, Some(ReferenceListProgress::Complete));
    let hits = editor.reference_list().unwrap().hits();
    assert_eq!(hits.len(), 5);
    for (index, (hit, word)) in hits.iter().zip(&words[1..6]).enumerate() {
        assert_eq!(hit.source.offset, FileOffset::new((index as u64 + 1) * 4));
        assert_eq!(hit.kind, ReferenceKind::PcRelative);
        assert_eq!(hit.bytes(), storage(word.to_le_bytes(), mode, endian));
    }
    editor.dispatch(Command::FollowReferenceHit(4)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(20));
    editor.dispatch(Command::ReturnNavigation).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0x18));
}

pub fn check_thumb_dual_transfers() -> usize {
    let mut cases = 0;
    let mode = DecodeMode::Thumb;
    for endian in [Endian::Little, Endian::Big] {
        // Vary all register roles and P/U/W combinations that allocate a
        // dual transfer. PC-based loads with writeback are illegal.
        let address = VirtualAddress::new(0x1002);
        for (index, writeback) in [(0x100, 0), (0x100, 0x20), (0, 0x20)] {
            for (sign, target) in [(0, 0x1004 - 0x2cc), (0x80, 0x1004 + 0x2cc)] {
                for load in [false, true] {
                    for base in 0..16 {
                        for rt in 0..16 {
                            for rt2 in 0..16 {
                                let first =
                                    0xe840 | index | sign | writeback | u16::from(load) << 4 | base;
                                let second = rt << 12 | rt2 << 8 | 0xb3;
                                let bytes = thumb_word(first, second, endian);
                                let row = decode_one(&bytes, address, mode, endian).unwrap();
                                let literal = load && base == 15 && writeback == 0;
                                let valid = rt != 15
                                    && rt2 != 15
                                    && !(load && rt == rt2)
                                    && (base != 15 || literal)
                                    && (writeback == 0 || (base != rt && base != rt2));
                                let status = if valid {
                                    DecodeStatus::Decoded
                                } else {
                                    DecodeStatus::InvalidEncoding
                                };
                                assert_eq!(row.status, status, "{first:04x} {second:04x}");
                                assert_eq!(row.bytes(), bytes);
                                assert_eq!(
                                    row.address_operand,
                                    if valid && literal {
                                        memory(target)
                                    } else {
                                        None
                                    },
                                    "{first:04x} {second:04x}"
                                );
                                assert!(row.direct_branch.is_none());
                                cases += 1;
                            }
                        }
                    }
                }
            }
        }

        // Every signed displacement around an aligned Thumb PC that has
        // wrapped to zero. A fetch beginning at 0xfffffffc fits exactly.
        for offset in 0..=255_u16 {
            for (first, target) in [
                (0xe95f, 0_u32.wrapping_sub(u32::from(offset) * 4)),
                (0xe9df, u32::from(offset) * 4),
            ] {
                let bytes = thumb_word(first, 0x2300 | offset, endian);
                let row =
                    decode_one(&bytes, VirtualAddress::new(0xffff_fffc), mode, endian).unwrap();
                assert_eq!(row.status, DecodeStatus::Decoded);
                assert_eq!(row.address_operand, memory(u64::from(target)));
                assert_eq!(row.bytes(), bytes);
                cases += 1;
            }
        }

        // LLVM MC 23.1.6 thumbv6t2 encodings. Also verify the accepted
        // Armv8-A data-SP variant and an illegal writeback in ARMv6T2.
        for (first, second, default, older) in [
            (
                0xe9d4,
                0x2303,
                "ldrd r2, r3, [r4, 0xc]",
                DecodeStatus::Decoded,
            ),
            (
                0xe954,
                0x2303,
                "ldrd r2, r3, [r4, -0xc]",
                DecodeStatus::Decoded,
            ),
            (
                0xe9f4,
                0x2303,
                "ldrd r2, r3, [r4, 0xc]!",
                DecodeStatus::Decoded,
            ),
            (
                0xe8f4,
                0x2303,
                "ldrd r2, r3, [r4], 0xc",
                DecodeStatus::Decoded,
            ),
            (
                0xe9ed,
                0x2204,
                "strd r2, r2, [sp, 0x10]!",
                DecodeStatus::Decoded,
            ),
            (
                0xe954,
                0x2300,
                "ldrd r2, r3, [r4, -0x0]",
                DecodeStatus::Decoded,
            ),
            (
                0xe974,
                0x2300,
                "ldrd r2, r3, [r4, -0x0]!",
                DecodeStatus::Decoded,
            ),
            (
                0xe874,
                0x2300,
                "ldrd r2, r3, [r4], -0x0",
                DecodeStatus::Decoded,
            ),
            (
                0xe944,
                0x2300,
                "strd r2, r3, [r4, -0x0]",
                DecodeStatus::Decoded,
            ),
            (
                0xe964,
                0x2300,
                "strd r2, r3, [r4, -0x0]!",
                DecodeStatus::Decoded,
            ),
            (
                0xe864,
                0x2300,
                "strd r2, r3, [r4], -0x0",
                DecodeStatus::Decoded,
            ),
            (
                0xe95f,
                0x2300,
                "ldrd r2, r3, [pc, -0x0]",
                DecodeStatus::Decoded,
            ),
            (
                0xe9d4,
                0xd303,
                "ldrd sp, r3, [r4, 0xc]",
                DecodeStatus::Unsupported,
            ),
            (
                0xe9d4,
                0x2d03,
                "ldrd r2, sp, [r4, 0xc]",
                DecodeStatus::Unsupported,
            ),
            (
                0xe9c4,
                0xd303,
                "strd sp, r3, [r4, 0xc]",
                DecodeStatus::Unsupported,
            ),
            (0xe9e3, 0x2303, "", DecodeStatus::InvalidEncoding),
            (
                0xe95f,
                0xd303,
                "ldrd sp, r3, [pc, -0xc]",
                DecodeStatus::Unsupported,
            ),
        ] {
            let bytes = thumb_word(first, second, endian);
            let mut editor = code_editor(bytes.to_vec(), mode, endian, ArmRevision::V6T2);
            let rows = editor.code_rows(1).unwrap();
            let row = &rows[0].instruction;
            assert_eq!(row.status, older);
            assert_eq!(row.bytes(), bytes);
            if older == DecodeStatus::Decoded {
                assert_eq!(row.text, default);
            } else {
                assert!(row.address_operand.is_none());
            }
            if !default.is_empty() {
                let row = decode_one(&bytes, address, mode, endian).unwrap();
                assert_eq!(row.status, DecodeStatus::Decoded);
                assert_eq!(row.text, default);
            }
            cases += 1;
        }

        let bytes = thumb_word(0xe9df, 0x2303, endian);
        for size in 1..4 {
            let partial = decode_one(&bytes[..size], address, mode, endian).unwrap();
            assert_eq!(partial.status, DecodeStatus::Truncated);
            assert_eq!(partial.bytes(), &bytes[..size]);
            assert!(partial.address_operand.is_none());
            cases += 1;
        }
        let row = decode_one(&bytes, VirtualAddress::new(0xffff_fffe), mode, endian).unwrap();
        assert_eq!(row.status, DecodeStatus::Unsupported);
        assert!(row.address_operand.is_none());
        let row = decode_one(&bytes, VirtualAddress::new(0x1_0000_0000), mode, endian).unwrap();
        assert_eq!(row.status, DecodeStatus::Decoded);
        assert!(row.address_operand.is_none());
        cases += 2;

        // A valid dual transfer in IT preserves its condition. A rejected
        // pair consumes four bytes and invalidates subsequent IT context.
        for (pair, text) in [(0x2303, Some("ldrdeq r2, r3, [r4, 0xc]")), (0x2203, None)] {
            let source = [
                word16_thumb(0xbf0c, endian).as_slice(),
                &thumb_word(0xe9d4, pair, endian),
                &word16_thumb(0x2001, endian),
            ]
            .concat();
            let mut editor = code_editor(source.clone(), mode, endian, ArmRevision::V6T2);
            let rows = editor.code_rows(3).unwrap();
            assert_eq!(rows[1].instruction.bytes(), &source[2..6]);
            assert_eq!(rows[2].instruction.bytes(), &source[6..]);
            if let Some(text) = text {
                assert_eq!(rows[1].instruction.text, text);
                assert_eq!(rows[2].instruction.text, "movne r0, 0x1");
            } else {
                assert_eq!(rows[1].instruction.status, DecodeStatus::InvalidEncoding);
                assert_eq!(rows[2].instruction.text, "movs r0, 0x1");
            }
            assert_eq!(rows[2].thumb_it_unknown, text.is_none());
            cases += 1;
        }
    }
    cases
}

fn thumb_word(first: u16, second: u16, endian: Endian) -> [u8; 4] {
    storage(
        (u32::from(first) | u32::from(second) << 16).to_le_bytes(),
        DecodeMode::Thumb,
        endian,
    )
}

fn word16_thumb(word: u16, endian: Endian) -> [u8; 2] {
    match endian {
        Endian::Little => word.to_le_bytes(),
        Endian::Big => word.to_be_bytes(),
    }
}

pub fn check_raw_arm_data_navigation() -> usize {
    let arm = DecodeMode::Arm;
    let thumb = DecodeMode::Thumb;
    let source = FileOffset::new(0);
    let mut cases = 0;
    // LLVM MC 23.1.6, armv6-none-eabi and thumbv6t2-none-eabi.
    for (mode, little, width, offset, literal) in [
        (arm, [4, 0, 0x8f, 0xe2], 4, 12, true),      // ADR r0, #4
        (arm, [0xb4, 0, 0xcf, 0xe1], 4, 12, false),  // STRH r0, [pc, #4]
        (thumb, [3, 0xa0, 0, 0], 2, 16, true),       // ADR r0, #12
        (thumb, [0xdf, 0xf8, 4, 0x30], 4, 8, false), // LDR.W r3, [pc, #4]
    ] {
        let target = FileOffset::new(offset);
        for endian in [Endian::Little, Endian::Big] {
            let instruction = storage(little, mode, endian);
            let instruction = &instruction[..width];
            for base in [0, 0x1000] {
                for backed in [true, false] {
                    let mut bytes = vec![0; offset as usize + usize::from(backed)];
                    bytes[..width].copy_from_slice(instruction);
                    let mut editor = code_editor(bytes, mode, endian, ArmRevision::V6T2);
                    if base != 0 {
                        editor
                            .dispatch(Command::SetRawBase(VirtualAddress::new(base)))
                            .unwrap();
                    }
                    let row = &editor.code_viewport(source, 1).unwrap()[0];
                    let address = VirtualAddress::new(base + offset);
                    let operand = if literal {
                        AddressOperand::Literal(address)
                    } else {
                        AddressOperand::Memory(address)
                    };
                    assert_eq!(row.instruction.bytes(), instruction);
                    assert_eq!(row.instruction.address_operand, Some(operand));
                    assert_eq!(row.operand, backed.then_some(operand));
                    assert_eq!(row.branch_number, backed.then_some(1));
                    let history = editor.navigation_order();
                    let follow = editor.dispatch(Command::FollowBranch(1));
                    if backed {
                        assert_eq!(follow.unwrap(), Effect::PositionViewport(target));
                        assert_eq!((editor.cursor(), editor.mode()), (target, ViewMode::Hex));
                        assert_eq!(
                            editor.dispatch(Command::ReturnBranch).unwrap(),
                            Effect::PositionViewport(source)
                        );
                        assert_eq!((editor.cursor(), editor.mode()), (source, ViewMode::Code));
                        assert_eq!(editor.decode_context().mode, Some(mode));
                        assert_raw_arm_reference(&mut editor, target, instruction, true);
                    } else {
                        assert!(follow.is_err());
                        assert_eq!((editor.cursor(), editor.mode()), (source, ViewMode::Code));
                        assert_eq!(editor.navigation_order(), history);
                    }
                    cases += 1;
                }
            }
        }
    }
    cases
}

pub fn check_arm_branch_slot_address_limit() -> usize {
    let source = FileOffset::new(0);
    let destination = FileOffset::new(8);
    let mut cases = 0;
    // LLVM MC 23.1.6. Both instructions read a word from the given PC offset.
    for (mode, little, offset, valid) in [
        (DecodeMode::Arm, [4, 0xf0, 0x9f, 0xe5], 12, true),
        (DecodeMode::Arm, [6, 0xf0, 0x9f, 0xe5], 14, false),
        (DecodeMode::Thumb, [0xdf, 0xf8, 8, 0xf0], 12, true),
        (DecodeMode::Thumb, [0xdf, 0xf8, 10, 0xf0], 14, false),
    ] {
        let slot = FileOffset::new(offset);
        let base = VirtualAddress::new(0xffff_fff0);
        let pointer = 0xffff_fff8_u32 + u32::from(mode == DecodeMode::Thumb);
        for endian in [Endian::Little, Endian::Big] {
            let instruction = storage(little, mode, endian);
            let mut bytes = vec![0; 24];
            bytes[..4].copy_from_slice(&instruction);
            let word = match endian {
                Endian::Little => pointer.to_le_bytes(),
                Endian::Big => pointer.to_be_bytes(),
            };
            bytes[offset as usize..offset as usize + 4].copy_from_slice(&word);
            let mut editor = code_editor(bytes, mode, endian, ArmRevision::V6T2);
            editor.dispatch(Command::SetRawBase(base)).unwrap();
            let row = &editor.code_viewport(source, 1).unwrap()[0];
            assert_eq!(row.instruction.bytes(), instruction);
            assert_eq!(row.branch_number, Some(1));
            let history = editor.navigation_order();
            let open = editor.dispatch(Command::OpenBranchSlot(1));
            if valid {
                assert_eq!(open.unwrap(), Effect::PositionViewport(slot));
                assert_eq!((editor.cursor(), editor.mode()), (slot, ViewMode::Hex));
                editor.dispatch(Command::ReturnBranch).unwrap();
                editor.code_viewport(source, 1).unwrap();
                // The second key follows the loaded destination.
                assert_eq!(
                    editor.dispatch(Command::FollowBranch(2)).unwrap(),
                    Effect::PositionViewport(destination)
                );
                assert_eq!(
                    (editor.cursor(), editor.mode()),
                    (destination, ViewMode::Code)
                );
                editor.dispatch(Command::ReturnBranch).unwrap();
            } else {
                let follow = editor.dispatch(Command::FollowBranch(1));
                for result in [open, follow] {
                    let error = result.unwrap_err().to_string();
                    assert!(error.contains("32-bit address space"), "{error}");
                }
                assert_eq!(editor.navigation_order(), history);
                assert!(editor.dispatch(Command::ReturnBranch).is_err());
            }
            assert_eq!((editor.cursor(), editor.mode()), (source, ViewMode::Code));
            editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
            assert_raw_arm_reference(&mut editor, slot, &instruction, valid);
            cases += 1;
        }
    }
    cases
}

fn assert_raw_arm_reference(
    editor: &mut Editor<MemorySource>,
    target: FileOffset,
    instruction: &[u8],
    present: bool,
) {
    editor.dispatch(Command::Goto(target)).unwrap();
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: Some(false),
        })
        .unwrap();
    let progress = (0..32)
        .map(|_| editor.step_reference_list(64).unwrap())
        .find(|progress| *progress != ReferenceListProgress::Scanning);
    assert_eq!(progress, Some(ReferenceListProgress::Complete));
    let hits = editor.reference_list().unwrap().hits();
    assert_eq!(hits.len(), usize::from(present), "target {target:?}");
    if let Some(hit) = hits.first() {
        assert_eq!(hit.source.offset, FileOffset::new(0));
        assert_eq!(hit.kind, ReferenceKind::PcRelative);
        assert_eq!(hit.bytes(), instruction);
    }
}

fn memory(address: u64) -> Option<AddressOperand> {
    Some(AddressOperand::Memory(VirtualAddress::new(address)))
}

fn storage(mut bytes: [u8; 4], mode: DecodeMode, endian: Endian) -> [u8; 4] {
    if endian == Endian::Big {
        for unit in bytes.chunks_exact_mut(mode.alignment()) {
            unit.reverse();
        }
    }
    bytes
}

fn code_editor(
    bytes: Vec<u8>,
    mode: DecodeMode,
    endian: Endian,
    revision: ArmRevision,
) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    for command in [
        Command::SetRaw(true),
        Command::SetDecodeMode(Some(mode)),
        Command::SetEndian(Some(endian)),
        Command::SetArmRevision(Some(revision)),
        Command::SetMode(ViewMode::Code),
    ] {
        editor.dispatch(command).unwrap();
    }
    editor
}
