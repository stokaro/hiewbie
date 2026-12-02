//! Literal-pool loads assembled with LLVM MC 23.1.6 for armv6 and thumbv6t2.

use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{
    AddressOperand, ArmRevision, DecodeMode, DecodeStatus, decode_one,
};
use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, ReferenceKind, ReferenceListProgress,
    ViewMode,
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
                assert_eq!(
                    row.status,
                    if supported {
                        DecodeStatus::Decoded
                    } else {
                        DecodeStatus::Unsupported
                    },
                    "{text} in {revision}"
                );
                assert_eq!(row.bytes(), &bytes);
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
