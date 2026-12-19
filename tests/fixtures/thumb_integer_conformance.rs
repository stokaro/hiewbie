//! Shared native and WASM checks for Thumb-2 integer rows and boundaries.

use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{
    AddressOperand, ArmRevision, DecodeMode, DecodeStatus, decode_one,
};
use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, ReferenceKind, ReferenceListProgress,
    ViewMode,
};

pub fn check() -> usize {
    let mut cases = 0;
    for row in include_str!("thumb-integer.tsv")
        .lines()
        .chain(include_str!("thumb-modified-immediate.tsv").lines())
        .chain(include_str!("thumb-shifted-register.tsv").lines())
        .chain(include_str!("thumb-multiply.tsv").lines())
        .chain(include_str!("thumb-register.tsv").lines())
        .chain(include_str!("thumb-single-transfer.tsv").lines())
    {
        if row.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = row.split('\t').collect();
        let (encoding, unrestricted, qualified) = match fields.as_slice() {
            [_, encoding, expected] => (*encoding, *expected, *expected),
            [_, encoding, unrestricted, qualified] => (*encoding, *unrestricted, *qualified),
            _ => panic!("malformed fixture row: {row}"),
        };
        let bytes = std::array::from_fn::<_, 4, _>(|index| {
            u8::from_str_radix(&encoding[index * 2..index * 2 + 2], 16).unwrap()
        });
        for endian in [Endian::Little, Endian::Big] {
            let data = storage(&bytes, endian);
            for (revision, expected) in [(None, unrestricted), (Some(ArmRevision::V6T2), qualified)]
            {
                let status = expected_status(expected);
                let mut editor = code_editor(data.clone(), endian, revision);
                let rows = editor.code_rows(1).unwrap();
                let instruction = &rows[0].instruction;
                assert_eq!(instruction.bytes(), data, "{row}, {endian:?}");
                assert_eq!(
                    instruction.status, status,
                    "{row}, {endian:?}, {revision:?}"
                );
                assert!(rows[0].branch_number.is_none(), "{row}, {endian:?}");
                assert!(rows[0].branch_target().is_none(), "{row}, {endian:?}");
                assert!(rows[0].operand.is_none(), "{row}, {endian:?}");
                if status == DecodeStatus::Decoded {
                    assert_eq!(
                        instruction.text, expected,
                        "{row}, {endian:?}, {revision:?}"
                    );
                }
                cases += 1;
            }
            if expected_status(unrestricted) != DecodeStatus::Decoded {
                continue;
            }
            let mut legacy = code_editor(data.clone(), endian, Some(ArmRevision::V6));
            let rows = legacy.code_rows(1).unwrap();
            let first = u16::from_le_bytes([bytes[0], bytes[1]]);
            let status = if first & 0xf801 == 0xe801 {
                DecodeStatus::InvalidEncoding
            } else {
                DecodeStatus::Unsupported
            };
            assert_eq!(rows[0].instruction.status, status, "{row}");
            assert_eq!(rows[0].instruction.bytes(), &data[..2], "{row}");
            cases += 1;
            for length in [2, 3] {
                let mut stream = code_editor(data[..length].to_vec(), endian, None);
                let rows = stream.code_rows(1).unwrap();
                assert_eq!(rows[0].instruction.status, DecodeStatus::Truncated, "{row}");
                assert_eq!(rows[0].instruction.bytes(), &data[..length], "{row}");
                cases += 1;
            }
        }
    }
    cases
        + check_special_data()
        + check_classic_allocation()
        + check_multiple_and_system()
        + check_it_and_references()
        + check_wide_adr_references()
        + check_single_transfer_flow()
        + check_modified_immediate_expansion()
        + check_wide_data_processing_flow([0x03, 0xf0, 0x7f, 0x02], "andeq r2, r3, 0x7f")
        + check_wide_data_processing_flow([0x03, 0xea, 0x44, 0x02], "andeq.w r2, r3, r4, lsl 1")
}

fn expected_status(expected: &str) -> DecodeStatus {
    match expected {
        "invalid" => DecodeStatus::InvalidEncoding,
        "unknown" => DecodeStatus::Unknown,
        "unsupported" => DecodeStatus::Unsupported,
        _ => DecodeStatus::Decoded,
    }
}

fn check_single_transfer_flow() -> usize {
    let literal = [0xdf, 0xf8, 0x04, 0xf0];
    let hints = [
        0x9f, 0xf8, 0x0c, 0xf0, // PLD, file 0x10
        0x9f, 0xf9, 0x08, 0xf0, // PLI, file 0x10
        0xbf, 0xf9, 0x04, 0xf0, // Reserved hint, no address operand
        0x00, 0xbf, 0x00, 0xbf, 0x00, 0xbf,
    ];
    let target = FileOffset::new(0x10);
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        for (revision, hits) in [(None, 2), (Some(ArmRevision::V6T2), 1)] {
            let mut editor = code_editor(storage(&hints, endian), endian, revision);
            let rows = editor.code_rows(3).unwrap();
            let operand = AddressOperand::Memory(VirtualAddress::new(target.get()));
            assert_eq!(rows[0].operand, Some(operand));
            assert_eq!(rows[1].operand, revision.is_none().then_some(operand));
            assert_eq!(rows[2].instruction.text, "nop.w");
            assert!(rows[2].operand.is_none());
            editor.dispatch(Command::Goto(target)).unwrap();
            editor
                .dispatch(Command::OpenReferenceList {
                    scope: None,
                    raw_pointers: Some(false),
                })
                .unwrap();
            let progress = (0..hints.len())
                .map(|_| editor.step_reference_list(3).unwrap())
                .find(|&progress| progress != ReferenceListProgress::Scanning);
            assert_eq!(progress, Some(ReferenceListProgress::Complete));
            let list = editor.reference_list().unwrap();
            assert_eq!(list.hits().len(), hits);
            for (index, hit) in list.hits().iter().enumerate() {
                let start = index * 4;
                assert_eq!(hit.source.offset, FileOffset::new(start as u64));
                assert_eq!(hit.kind, ReferenceKind::PcRelative);
                assert_eq!(hit.bytes(), storage(&hints[start..start + 4], endian));
            }
            cases += 1;
        }
        for (it, expected) in [
            (0x08, DecodeStatus::Decoded),
            (0x0c, DecodeStatus::InvalidEncoding),
        ] {
            let mut bytes = vec![it, 0xbf];
            bytes.extend(literal);
            bytes.extend([0x00, 0xbf]);
            let mut editor = code_editor(storage(&bytes, endian), endian, Some(ArmRevision::V6T2));
            let rows = editor.code_rows(3).unwrap();
            let load = &rows[1].instruction;
            assert_eq!(load.status, expected);
            assert_eq!(load.bytes(), storage(&literal, endian));
            assert_eq!(rows[2].offset.get(), 6);
            if expected == DecodeStatus::Decoded {
                assert_eq!(load.text, "ldreq.w pc, [pc, 0x4]");
                assert_eq!(
                    load.address_operand,
                    Some(AddressOperand::Indirect {
                        slot: VirtualAddress::new(8),
                        width: 4
                    })
                );
            } else {
                assert!(load.address_operand.is_none());
            }
            cases += 1;
        }
        let bytes = storage(&hints[..4], endian);
        let wrapped = decode_one(
            &bytes,
            VirtualAddress::new(0xffff_fffc),
            DecodeMode::Thumb,
            endian,
        )
        .unwrap();
        assert_eq!(
            wrapped.address_operand,
            Some(AddressOperand::Memory(VirtualAddress::new(0x0c)))
        );
        let crossed = decode_one(
            &bytes,
            VirtualAddress::new(0xffff_fffe),
            DecodeMode::Thumb,
            endian,
        )
        .unwrap();
        assert_eq!(crossed.status, DecodeStatus::Unsupported);
        assert!(crossed.address_operand.is_none());
        assert_eq!(crossed.bytes(), bytes);
        cases += 2;
    }
    cases
}

fn check_modified_immediate_expansion() -> usize {
    let mut cases = 0;
    for imm in 0..=0xfff_u16 {
        let payload = u32::from(imm & 0xff);
        let value = match imm >> 8 {
            0 => Some(payload),
            1 if payload != 0 => Some(payload * 0x0001_0001),
            2 if payload != 0 => Some(payload * 0x0100_0100),
            3 if payload != 0 => Some(payload * 0x0101_0101),
            1..=3 => None,
            _ => Some((0x80 | (payload & 0x7f)).rotate_right(u32::from(imm >> 7))),
        };
        let first = 0xf04f | ((imm & 0x800) >> 1);
        let second = 0x0200 | ((imm & 0x700) << 4) | (imm & 0xff);
        for endian in [Endian::Little, Endian::Big] {
            let [a, b] = first.to_le_bytes();
            let [c, d] = second.to_le_bytes();
            let bytes = match endian {
                Endian::Little => [a, b, c, d],
                Endian::Big => [b, a, d, c],
            };
            let row =
                decode_one(&bytes, VirtualAddress::new(0), DecodeMode::Thumb, endian).unwrap();
            assert_eq!(row.bytes(), bytes, "imm12 {imm:03x}, {endian:?}");
            if let Some(value) = value {
                assert_eq!(row.status, DecodeStatus::Decoded, "imm12 {imm:03x}");
                assert_eq!(
                    row.text,
                    format!("mov.w r2, 0x{value:x}"),
                    "imm12 {imm:03x}"
                );
            } else {
                assert_eq!(row.status, DecodeStatus::InvalidEncoding, "imm12 {imm:03x}");
            }
            cases += 1;
        }
    }
    cases
}

fn check_wide_data_processing_flow(encoded_and: [u8; 4], text: &str) -> usize {
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        let revision = Some(ArmRevision::V6T2);
        // ITE EQ, AND in the then slot, MOV in the else slot.
        let mut stream = [0x0c, 0xbf, 0, 0, 0, 0, 0x01, 0x20];
        stream[2..6].copy_from_slice(&encoded_and);
        let mut editor = code_editor(storage(&stream, endian), endian, revision);
        let rows = editor.code_rows(3).unwrap();
        assert_eq!(rows[1].instruction.text, text);
        assert_eq!(rows[2].instruction.text, "movne r0, 0x1");
        stream[5] = 0x0f;
        let mut editor = code_editor(storage(&stream, endian), endian, revision);
        let rows = editor.code_rows(3).unwrap();
        assert_eq!(rows[1].instruction.status, DecodeStatus::InvalidEncoding);
        assert_eq!(rows[2].offset.get(), 6);
        assert!(rows[2].thumb_it_unknown);
        cases += 2;

        // AND PC is invalid. The following B names file offset 0x20 from
        // its true start at byte 4. F6 must retain that exact source span.
        let invalid_and = &stream[2..6];
        let mut stream = [0; 0x24];
        stream[..4].copy_from_slice(invalid_and);
        stream[4..6].copy_from_slice(&[0x0c, 0xe0]);
        let mut editor = code_editor(storage(&stream, endian), endian, revision);
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(rows[0].instruction.status, DecodeStatus::InvalidEncoding);
        assert!(rows[0].branch_number.is_none());
        assert!(rows[0].branch_target().is_none());
        editor
            .dispatch(Command::Goto(FileOffset::new(0x20)))
            .unwrap();
        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: Some(false),
            })
            .unwrap();
        let progress = (0..stream.len())
            .map(|_| editor.step_reference_list(64).unwrap())
            .find(|&progress| progress != ReferenceListProgress::Scanning);
        assert_eq!(progress, Some(ReferenceListProgress::Complete));
        let hits = editor.reference_list().unwrap().hits();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].source.offset, FileOffset::new(4));
        assert_eq!(hits[0].bytes(), storage(&stream[4..6], endian));
        cases += 1;
    }
    cases
}

fn check_multiple_and_system() -> usize {
    let mut cases = 0;
    for row in include_str!("thumb-multiple-system.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let [source, encoding, expected]: [&str; 3] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let (pairs, _) = encoding.as_bytes().as_chunks::<2>();
        let encoded: Vec<_> = pairs
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();
        for endian in [Endian::Little, Endian::Big] {
            let bytes = storage(&encoded, endian);
            for revision in [None, Some(ArmRevision::V6T2), Some(ArmRevision::V6)] {
                if encoded.len() == 4 && revision == Some(ArmRevision::V6) {
                    continue;
                }
                let mut editor = code_editor(bytes.clone(), endian, revision);
                let rows = editor.code_rows(1).unwrap();
                let instruction = &rows[0].instruction;
                assert_eq!(
                    instruction.bytes(),
                    bytes,
                    "{source}, {endian:?}, {revision:?}"
                );
                assert!(rows[0].branch_number.is_none(), "{source}");
                assert!(rows[0].operand.is_none(), "{source}");
                if expected == "invalid" {
                    assert_eq!(
                        instruction.status,
                        DecodeStatus::InvalidEncoding,
                        "{source}"
                    );
                    let error = editor.dispatch(Command::FollowBranch(1)).unwrap_err();
                    assert!(
                        error.to_string().contains("no such destination"),
                        "{source}: {error}"
                    );
                    assert_eq!(editor.cursor(), FileOffset::new(0), "{source}");
                } else {
                    assert_eq!(instruction.status, DecodeStatus::Decoded, "{source}");
                    assert_eq!(instruction.text, expected, "{source}");
                }
                cases += 1;
            }
        }
    }

    for endian in [Endian::Little, Endian::Big] {
        // ITE EQ, an unallocated ARMv6T2 hint, then MOV.
        let stream = storage(&[0x0c, 0xbf, 0x80, 0xbf, 0x01, 0x20], endian);
        let mut editor = code_editor(stream, endian, Some(ArmRevision::V6T2));
        let rows = editor.code_rows(3).unwrap();
        assert_eq!(rows[1].instruction.text, "nopeq");
        assert_eq!(rows[2].instruction.text, "movne r0, 0x1");
        cases += 1;
    }
    cases
}

fn check_special_data() -> usize {
    let mut cases = 0;
    for row in include_str!("thumb-special.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let mut columns = row.split('\t');
        let encoding = u16::from_str_radix(columns.next().unwrap(), 16)
            .unwrap()
            .to_be_bytes();
        let expected = columns.next().unwrap();
        let legacy = columns.next().unwrap_or(expected);
        for endian in [Endian::Little, Endian::Big] {
            let bytes = storage(&encoding, endian);
            for (revision, expected) in [
                (None, expected),
                (Some(ArmRevision::V6), legacy),
                (Some(ArmRevision::V6T2), expected),
            ] {
                let mut editor = code_editor(bytes.clone(), endian, revision);
                let rows = editor.code_rows(1).unwrap();
                let decoded = &rows[0].instruction;
                assert_eq!(decoded.bytes(), bytes, "{row}, {endian:?}, {revision:?}");
                let status = match expected {
                    "invalid" => DecodeStatus::InvalidEncoding,
                    "unsupported" => DecodeStatus::Unsupported,
                    _ => DecodeStatus::Decoded,
                };
                assert_eq!(decoded.status, status, "{row}, {endian:?}, {revision:?}");
                if status == DecodeStatus::Decoded {
                    assert_eq!(decoded.text, expected, "{row}, {endian:?}, {revision:?}");
                }
                let target = match expected {
                    "bx pc" => Some((VirtualAddress::new(4), DecodeMode::Arm)),
                    "mov pc, pc" => Some((VirtualAddress::new(4), DecodeMode::Thumb)),
                    "add pc, pc" => Some((VirtualAddress::new(8), DecodeMode::Thumb)),
                    _ => None,
                };
                assert_eq!(
                    rows[0]
                        .branch_target()
                        .map(|target| (target.address, target.mode)),
                    target,
                    "{row}, {endian:?}"
                );
                if target.is_none() {
                    assert!(rows[0].branch_number.is_none(), "{row}, {endian:?}");
                }
                cases += 1;
            }
        }
    }
    cases
}

fn check_classic_allocation() -> usize {
    let mut cases = 0;
    for word in 0..=u16::MAX {
        let allocated = is_classic_thumb_instruction(word);
        for endian in [Endian::Little, Endian::Big] {
            let bytes = storage(&word.to_le_bytes(), endian);
            let mut editor = code_editor(bytes.clone(), endian, Some(ArmRevision::V6));
            let rows = editor.code_rows(1).unwrap();
            let row = &rows[0];
            assert_eq!(row.instruction.bytes(), bytes, "{word:04x}, {endian:?}");
            assert_eq!(
                row.instruction.status == DecodeStatus::Decoded,
                allocated,
                "{word:04x}, {endian:?}: {}",
                row.instruction.text
            );
            if !allocated {
                assert!(row.branch_target().is_none(), "{word:04x}, {endian:?}");
                assert!(row.operand.is_none(), "{word:04x}, {endian:?}");
            }
            cases += 1;
        }
    }
    cases
}

fn is_classic_thumb_instruction(word: u16) -> bool {
    // DDI 0100I Figure A6-1 and Chapter A7. The split BL/BLX words
    // are qualified as pairs in check_thumb_link_and_pc_move.
    match word {
        0x0000..=0x43ff => true, // Low-register, shift, and immediate data processing.
        0x4440..=0x44ff => true, // High-register ADD.
        0x4540..=0x45ff => word & 0x87 != 0x87, // High-register CMP excludes PC as Rn.
        0x4600..=0x46ff => true, // MOV and the ARMv6 CPY alias.
        0x4700..=0x47ff => word & 7 == 0 && word != 0x47f8, // BX and BLX register.
        0x4800..=0xafff => true, // Single transfers and relative address generation.
        0xb000..=0xb0ff | 0xb200..=0xb2ff => true, // SP adjustment and sign/zero extension.
        0xb400..=0xb5ff | 0xbc00..=0xbdff => word & 0x01ff != 0, // PUSH and POP.
        0xb650 | 0xb658 => true, // SETEND.
        0xb660..=0xb677 => word & 8 == 0 && word & 7 != 0, // CPS mask and fixed bit.
        0xba00..=0xba7f | 0xbac0..=0xbaff => true, // REV, REV16, and REVSH.
        0xbe00..=0xbeff => true, // BKPT.
        0xc000..=0xcfff => word & 0xff != 0, // Low-register LDM and STM.
        0xd000..=0xe7ff => true, // Branches, SVC, and the permanent UDF encoding.
        _ => false,
    }
}

fn check_it_and_references() -> usize {
    for endian in [Endian::Little, Endian::Big] {
        // ITE EQ, USADA8 in the then slot, MOV in the else slot.
        let stream = [0x0c, 0xbf, 0x73, 0xfb, 0x04, 0x52, 0x01, 0x20];
        let mut editor = code_editor(storage(&stream, endian), endian, None);
        let rows = editor.code_rows(3).unwrap();
        assert_eq!(rows[1].instruction.text, "usada8eq r2, r3, r4, r5");
        assert_eq!(rows[2].instruction.text, "movne r0, 0x1");
        assert_eq!(rows[2].offset.get(), 6);
        assert!(!rows[2].thumb_it_unknown);

        // The multiply variant suffix must precede the condition and width.
        let stream = [0x0c, 0xbf, 0x23, 0xfb, 0x14, 0x52, 0x01, 0x20];
        let mut editor = code_editor(storage(&stream, endian), endian, Some(ArmRevision::V6T2));
        let rows = editor.code_rows(3).unwrap();
        assert_eq!(rows[1].instruction.text, "smladxeq.w r2, r3, r4, r5");
        assert_eq!(rows[2].instruction.text, "movne r0, 0x1");
        assert_eq!(rows[2].offset.get(), 6);

        // A branch-looking tail of a wide unknown, invalid, or unsupported row
        // is independently decoded in byte-stepping only. Both branches
        // target the same file byte using different displacements.
        for (prefix, status) in [
            ([0xb0, 0xff, 0x80, 0xe1], DecodeStatus::Unknown),
            ([0xff, 0xff, 0x80, 0xe1], DecodeStatus::InvalidEncoding),
            ([0x03, 0xfa, 0x80, 0xe1], DecodeStatus::InvalidEncoding),
            ([0x03, 0xea, 0x80, 0xe1], DecodeStatus::InvalidEncoding),
            ([0x80, 0xff, 0x80, 0xe1], DecodeStatus::Unsupported),
        ] {
            let mut stream = [0; 0x308];
            stream[..4].copy_from_slice(&prefix);
            stream[4..8].copy_from_slice(&[0x7f, 0xe1, 0x00, 0xbf]);
            for (bytewise, expected) in [(false, &[4][..]), (true, &[2, 4][..])] {
                let mut editor =
                    code_editor(storage(&stream, endian), endian, Some(ArmRevision::V6T2));
                let first = &editor.code_rows(1).unwrap()[0].instruction;
                assert_eq!(first.status, status);
                assert_eq!(first.bytes(), storage(&prefix, endian));
                if bytewise {
                    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
                }
                editor
                    .dispatch(Command::Goto(FileOffset::new(0x306)))
                    .unwrap();
                editor
                    .dispatch(Command::OpenReferenceList {
                        scope: None,
                        raw_pointers: Some(false),
                    })
                    .unwrap();
                let progress = (0..stream.len())
                    .map(|_| editor.step_reference_list(64).unwrap())
                    .find(|&progress| progress != ReferenceListProgress::Scanning);
                assert_eq!(progress, Some(ReferenceListProgress::Complete));
                let page = editor.reference_list().unwrap();
                assert_eq!(page.query().bytewise, bytewise);
                let offsets: Vec<_> = page
                    .hits()
                    .iter()
                    .map(|hit| hit.source.offset.get())
                    .collect();
                assert_eq!(offsets, expected);
                assert_eq!(
                    page.hits().last().unwrap().bytes(),
                    storage(&stream[4..6], endian)
                );
            }
        }
    }
    20
}

fn check_wide_adr_references() -> usize {
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        let target = FileOffset::new(0x20);
        for (opcode, revision, first_status, hits) in [
            (
                [0x0f, 0xf2, 0x1c, 0x0f],
                None,
                DecodeStatus::InvalidEncoding,
                1,
            ),
            ([0x0f, 0xf2, 0x1c, 0x0d], None, DecodeStatus::Decoded, 2),
            (
                [0x0f, 0xf2, 0x1c, 0x0d],
                Some(ArmRevision::V6T2),
                DecodeStatus::Unsupported,
                1,
            ),
        ] {
            let mut stream = [0; 0x24];
            // Both the suspect ADR and the following ADR.W r0 name 0x20,
            // using Align(PC, 4) and the independently assembled immediates.
            stream[..4].copy_from_slice(&opcode);
            stream[4..8].copy_from_slice(&[0x0f, 0xf2, 0x18, 0x00]);
            let mut editor = code_editor(storage(&stream, endian), endian, revision);
            let rows = editor.code_rows(2).unwrap();
            let operand = Some(AddressOperand::Literal(VirtualAddress::new(target.get())));
            assert_eq!(rows[0].instruction.status, first_status, "{opcode:x?}");
            assert_eq!(rows[0].instruction.bytes(), storage(&opcode, endian));
            assert_eq!(
                rows[0].instruction.address_operand,
                if first_status == DecodeStatus::Decoded {
                    operand
                } else {
                    None
                },
            );
            assert_eq!(rows[1].instruction.address_operand, operand);
            // Both rows name 0x20, so they share one key, as in HIEW 8.63.
            assert_eq!(rows[0].branch_number, (hits == 2).then_some(1));
            assert_eq!(rows[1].branch_number, Some(1));
            editor.dispatch(Command::Goto(target)).unwrap();
            editor
                .dispatch(Command::OpenReferenceList {
                    scope: None,
                    raw_pointers: Some(false),
                })
                .unwrap();
            let progress = (0..stream.len())
                .map(|_| editor.step_reference_list(64).unwrap())
                .find(|&progress| progress != ReferenceListProgress::Scanning);
            assert_eq!(progress, Some(ReferenceListProgress::Complete));
            let page = editor.reference_list().unwrap();
            assert_eq!(page.hits().len(), hits);
            assert_eq!(
                page.hits().last().unwrap().source.offset,
                FileOffset::new(4)
            );
            if hits == 2 {
                assert_eq!(page.hits()[0].source.offset, FileOffset::new(0));
            }
            cases += 1;
        }
    }
    cases
}

pub fn check_thumb_link_and_pc_move() -> usize {
    let v6 = Some(ArmRevision::V6);
    let v6t2 = Some(ArmRevision::V6T2);
    let base = VirtualAddress::new(0x1000);
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        let encode = |words: &[u16]| {
            words
                .iter()
                .flat_map(|word| match endian {
                    Endian::Little => word.to_le_bytes(),
                    Endian::Big => word.to_be_bytes(),
                })
                .collect::<Vec<_>>()
        };
        // H1 and H2, H1 and H3 at both source alignments, and MOV PC,PC
        // in ARMv6 and with the two relevant Thumb-2 IT states.
        for (words, source, target, target_mode, revision, text) in [
            (
                [0xf000, 0xf802, 0x2701, 0x2702, 0x2703, 0x2704],
                0,
                8,
                DecodeMode::Thumb,
                v6,
                "bl 0x1008",
            ),
            (
                [0xf000, 0xe802, 0x2701, 0x2702, 0x0000, 0xe1a0],
                0,
                8,
                DecodeMode::Arm,
                v6,
                "blx 0x1008",
            ),
            (
                [0x2701, 0xf000, 0xe802, 0x2702, 0x0000, 0xe1a0],
                2,
                8,
                DecodeMode::Arm,
                v6,
                "blx 0x1008",
            ),
            (
                [0x46ff, 0x2701, 0x2702, 0x2703, 0x2704, 0x2705],
                0,
                4,
                DecodeMode::Thumb,
                v6,
                "mov pc, pc",
            ),
            (
                [0x2701, 0x46ff, 0x2702, 0x2703, 0x2704, 0x2705],
                2,
                6,
                DecodeMode::Thumb,
                None,
                "mov pc, pc",
            ),
            (
                [0xbf08, 0x46ff, 0x2702, 0x2703, 0x2704, 0x2705],
                2,
                6,
                DecodeMode::Thumb,
                v6t2,
                "moveq pc, pc",
            ),
        ] {
            let bytes = encode(&words);
            let mut editor = code_editor(bytes.clone(), endian, revision);
            editor.dispatch(Command::SetRawBase(base)).unwrap();
            let rows = editor.code_rows(3).unwrap();
            let row = rows.iter().find(|row| row.offset.get() == source).unwrap();
            let label = row.branch_number.unwrap();
            let source_bytes = row.instruction.bytes();
            let width = if text.starts_with("bl") { 4 } else { 2 };
            assert_eq!(source_bytes, &bytes[source as usize..][..width]);
            assert_eq!(row.instruction.text, text);
            let branch = row.branch_target().unwrap();
            assert_eq!(branch.address.get(), base.get() + target);
            assert_eq!(branch.mode, target_mode);
            editor.dispatch(Command::FollowBranch(label)).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(target));
            assert_eq!(editor.decode_context().mode, Some(target_mode));
            editor.dispatch(Command::ReturnBranch).unwrap();
            assert_eq!(editor.cursor(), FileOffset::new(0));
            assert_eq!(editor.decode_context().mode, Some(DecodeMode::Thumb));
            check_single_thumb_branch_reference(
                &mut editor,
                FileOffset::new(target),
                FileOffset::new(source),
                source_bytes,
            );
            cases += 1;
        }

        // Every unmatched legacy halfword leaves the independent B intact.
        for (halfword, status) in [
            (0xf000, DecodeStatus::Unsupported),
            (0xf800, DecodeStatus::Unsupported),
            (0xe800, DecodeStatus::Unsupported),
            (0xe801, DecodeStatus::InvalidEncoding),
        ] {
            let words = [halfword, 0xe001, 0x2701, 0x2702, 0x2703];
            let mut editor = code_editor(encode(&words), endian, v6);
            let rows = editor.code_rows(3).unwrap();
            assert_eq!(rows[0].instruction.bytes(), encode(&words[..1]));
            assert_eq!(rows[0].instruction.status, status);
            assert!(rows[0].branch_target().is_none());
            assert_eq!(rows[1].offset.get(), 2);
            assert_eq!(rows[1].branch_target().unwrap().address.get(), 8);
            check_single_thumb_branch_reference(
                &mut editor,
                FileOffset::new(8),
                FileOffset::new(2),
                &encode(&[0xe001]),
            );
            cases += 1;
        }

        let mut editor = code_editor(encode(&[0xf000, 0xe801, 0x2701]), endian, v6);
        let rows = editor.code_rows(3).unwrap();
        assert_eq!(rows[0].instruction.status, DecodeStatus::Unsupported);
        assert_eq!(rows[1].instruction.status, DecodeStatus::InvalidEncoding);
        assert_eq!(rows[2].offset.get(), 4);
        let mut editor = code_editor(encode(&[0xf000]), endian, v6);
        assert_eq!(
            editor.code_rows(1).unwrap()[0].instruction.status,
            DecodeStatus::Truncated
        );
        let mut editor = code_editor(encode(&[0xbf04, 0x46ff, 0x2701]), endian, v6t2);
        let rows = editor.code_rows(3).unwrap();
        assert_eq!(rows[1].instruction.status, DecodeStatus::InvalidEncoding);
        assert!(rows[1].branch_target().is_none());
        let mut editor = code_editor(encode(&[0x46ff]), endian, v6);
        editor
            .dispatch(Command::SetRawBase(VirtualAddress::new(0xffff_fffe)))
            .unwrap();
        let row = &editor.code_rows(1).unwrap()[0];
        assert_eq!(row.branch_target().unwrap().address.get(), 2);
        let label = row.branch_number.unwrap();
        assert!(editor.dispatch(Command::FollowBranch(label)).is_err());
        assert_eq!(editor.cursor(), FileOffset::new(0));
        assert!(editor.dispatch(Command::ReturnBranch).is_err());
        cases += 4;

        // ADD PC, PC reads both operands at the halfword-aligned PC+4;
        // bit 1 must survive the bias before the operands are doubled.
        for (address, target) in [(0x1002, Some(0x200c)), (0xffff_fffe, Some(4)), (1, None)] {
            let mut editor = code_editor(encode(&[0x44ff]), endian, v6);
            editor
                .dispatch(Command::SetRawBase(VirtualAddress::new(address)))
                .unwrap();
            let row = &editor.code_rows(1).unwrap()[0];
            assert_eq!(row.instruction.text, "add pc, pc");
            assert_eq!(
                row.branch_target()
                    .map(|branch| (branch.address, branch.mode)),
                target.map(|address| (VirtualAddress::new(address), DecodeMode::Thumb)),
            );
            cases += 1;
        }
    }
    cases
}

fn check_single_thumb_branch_reference(
    editor: &mut Editor<MemorySource>,
    target: FileOffset,
    source: FileOffset,
    source_bytes: &[u8],
) {
    editor.dispatch(Command::Goto(target)).unwrap();
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: Some(false),
        })
        .unwrap();
    let progress = (0..256)
        .map(|_| editor.step_reference_list(3).unwrap())
        .find(|&progress| progress != ReferenceListProgress::Scanning);
    assert_eq!(progress, Some(ReferenceListProgress::Complete));
    let hits = editor.reference_list().unwrap().hits();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].source.offset, source);
    assert_eq!(hits[0].kind, ReferenceKind::Branch);
    assert_eq!(hits[0].bytes(), source_bytes);
}

pub fn check_thumb_fetch_address_limit() -> usize {
    let base = 0xffff_fff0;
    let thumb2 = Some(ArmRevision::V6T2);
    let mut cases = 0;
    // LLVM MC 23.1.6 for thumbv6t2-none-eabi and thumbv6-none-eabi.
    // The branch PC can wrap inside a valid row. The instruction bytes must fit.
    for (logical, revision, source, target, kind, fits) in [
        (
            &[0xff, 0xf7, 0xfc, 0xbf][..],
            thumb2,
            12,
            8,
            ReferenceKind::Branch,
            true,
        ), // B.W #-8
        (
            &[0xff, 0xf7, 0xfc, 0xbf],
            thumb2,
            14,
            10,
            ReferenceKind::Branch,
            false,
        ),
        (
            &[0xff, 0xf7, 0xfc, 0xff],
            Some(ArmRevision::V6),
            12,
            8,
            ReferenceKind::Branch,
            true,
        ), // BL #-8
        (
            &[0xff, 0xf7, 0xfc, 0xff],
            Some(ArmRevision::V6),
            14,
            10,
            ReferenceKind::Branch,
            false,
        ),
        (
            &[0x5f, 0xf8, 8, 0x30],
            thumb2,
            12,
            8,
            ReferenceKind::PcRelative,
            true,
        ), // LDR.W r3,[pc,#-8]
        (
            &[0x5f, 0xf8, 8, 0x30],
            thumb2,
            14,
            8,
            ReferenceKind::PcRelative,
            false,
        ),
        (
            &[0xfd, 0xe7],
            Some(ArmRevision::V6),
            14,
            12,
            ReferenceKind::Branch,
            true,
        ), // B #-6
    ] {
        let source = FileOffset::new(source);
        let target = FileOffset::new(target);
        let vm_target = VirtualAddress::new(base + target.get());
        for endian in [Endian::Little, Endian::Big] {
            let instruction = storage(logical, endian);
            let mut stream = vec![0; 24];
            let start = source.get() as usize;
            stream[start..start + instruction.len()].copy_from_slice(&instruction);
            let mut editor = code_editor(stream, endian, revision);
            for command in [
                Command::SetRawBase(VirtualAddress::new(base)),
                Command::Goto(source),
            ] {
                editor.dispatch(command).unwrap();
            }
            let row = &editor.code_viewport(source, 1).unwrap()[0];
            assert_eq!(row.instruction.bytes(), instruction);
            assert_eq!(row.branch_number, fits.then_some(1));
            let history = editor.navigation_order();
            if fits {
                assert_eq!(row.instruction.status, DecodeStatus::Decoded);
                let expected_mode = match kind {
                    ReferenceKind::Branch => {
                        assert_eq!(row.branch_target().unwrap().address, vm_target);
                        ViewMode::Code
                    }
                    _ => {
                        assert_eq!(row.operand, Some(AddressOperand::Memory(vm_target)));
                        ViewMode::Hex
                    }
                };
                editor.dispatch(Command::FollowBranch(1)).unwrap();
                assert_eq!((editor.cursor(), editor.mode()), (target, expected_mode));
                editor.dispatch(Command::ReturnBranch).unwrap();
            } else {
                assert_eq!(row.instruction.status, DecodeStatus::Unsupported);
                assert!(row.instruction.text.contains("32-bit address space"));
                assert_eq!(row.instruction.address_operand, None);
                assert_eq!(row.branch_target(), None);
                assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
                assert_eq!(editor.navigation_order(), history);
            }
            assert_eq!((editor.cursor(), editor.mode()), (source, ViewMode::Code));
            for bytewise in [false, true] {
                if bytewise {
                    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
                }
                editor.dispatch(Command::Goto(target)).unwrap();
                editor
                    .dispatch(Command::OpenReferenceList {
                        scope: None,
                        raw_pointers: Some(false),
                    })
                    .unwrap();
                let progress = (0..32)
                    .map(|_| editor.step_reference_list(64).unwrap())
                    .find(|&progress| progress != ReferenceListProgress::Scanning);
                assert_eq!(progress, Some(ReferenceListProgress::Complete));
                let page = editor.reference_list().unwrap();
                assert_eq!(page.query().bytewise, bytewise);
                let hit = page.hits().iter().find(|hit| hit.source.offset == source);
                assert_eq!(hit.is_some(), fits);
                if let Some(hit) = hit {
                    assert_eq!(hit.kind, kind);
                    assert_eq!(hit.bytes(), instruction);
                }
                cases += 1;
            }
        }
    }
    cases
}

pub fn check_a32_fetch_address_limit() -> usize {
    // LLVM MC armv6: B #-12. An unaligned source crossing the limit cannot
    // supply a target, even when the file contains all four original bytes.
    let little = [0xfd, 0xff, 0xff, 0xea];
    for endian in [Endian::Little, Endian::Big] {
        let bytes = match endian {
            Endian::Little => little,
            Endian::Big => u32::from_le_bytes(little).to_be_bytes(),
        };
        let fits = decode_one(
            &bytes,
            VirtualAddress::new(0xffff_fffc),
            DecodeMode::Arm,
            endian,
        )
        .unwrap();
        assert_eq!(fits.status, DecodeStatus::Decoded);
        assert_eq!(
            fits.direct_branch.unwrap().address,
            VirtualAddress::new(0xffff_fff8)
        );
        let crossing = decode_one(
            &bytes,
            VirtualAddress::new(0xffff_fffd),
            DecodeMode::Arm,
            endian,
        )
        .unwrap();
        assert_eq!(crossing.status, DecodeStatus::Unsupported);
        assert!(crossing.text.contains("32-bit address space"));
        assert_eq!(crossing.direct_branch, None);
        assert_eq!(crossing.bytes(), bytes);
    }
    4
}

fn storage(bytes: &[u8], endian: Endian) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    if endian == Endian::Big {
        let (halfwords, _) = bytes.as_chunks_mut::<2>();
        for halfword in halfwords {
            halfword.reverse();
        }
    }
    bytes
}

fn code_editor(
    bytes: Vec<u8>,
    endian: Endian,
    revision: Option<ArmRevision>,
) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::Thumb)))
        .unwrap();
    editor.dispatch(Command::SetEndian(Some(endian))).unwrap();
    editor.dispatch(Command::SetArmRevision(revision)).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
}
