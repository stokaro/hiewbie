//! A32 media selectors and adjacent Thumb-2 forms from Arm DDI 0406C.d.
//! The positive operands and bytes are independent LLVM MC 23.1.6 controls.

use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{
    ArmRevision, DecodeMode, DecodeStatus, DecodedInstruction, decode_one,
};
use hiewbie_core::{Command, Document, Editor, MemorySource, ViewMode};

const ADDRESS: VirtualAddress = VirtualAddress::new(0x1000);
const ORDERS: [Endian; 2] = [Endian::Little, Endian::Big];

pub fn check_a32() -> usize {
    let mut cases = 0;
    for (word, mnemonic, operands) in [
        (0xe16f_1f13, "clz", "r1, r3"),
        (0xe105_1053, "qadd", "r1, r3, r5"),
        (0xe125_1053, "qsub", "r1, r3, r5"),
        (0xe145_1053, "qdadd", "r1, r3, r5"),
        (0xe165_1053, "qdsub", "r1, r3, r5"),
        (0xe6ff_2f33, "rbit", "r2, r3"),
        (0xe681_0fb2, "sel", "r0, r1, r2"),
        (0xe6bf_2f33, "rev", "r2, r3"),
        (0xe6bf_2fb3, "rev16", "r2, r3"),
        (0xe6ff_2fb3, "revsh", "r2, r3"),
        (0xe681_0792, "pkhbt", "r0, r1, r2, lsl 0xf"),
        (0xe681_0052, "pkhtb", "r0, r1, r2, asr 0x20"),
        (0xe6bf_0fd2, "ssat", "r0, 0x20, r2, asr 0x1f"),
        (0xe6e0_0012, "usat", "r0, 0x0, r2"),
        (0xe6af_0f32, "ssat16", "r0, 0x10, r2"),
        (0xe6e0_0f32, "usat16", "r0, 0x0, r2"),
        (0xe681_0472, "sxtab16", "r0, r1, r2, ror 0x8"),
        (0xe6cf_0c72, "uxtb16", "r0, r2, ror 0x18"),
    ] {
        let text = format!("{mnemonic} {operands}");
        for endian in ORDERS {
            let bytes = storage(word, endian);
            for revision in [ArmRevision::V6, ArmRevision::V6T2] {
                let expected = if mnemonic == "rbit" && revision == ArmRevision::V6 {
                    DecodeStatus::Unsupported
                } else {
                    DecodeStatus::Decoded
                };
                let mut editor = code_editor(&bytes, DecodeMode::Arm, endian, Some(revision));
                let rows = editor.code_rows(1).unwrap();
                assert_row(&rows[0].instruction, &bytes, expected, Some(&text));
                cases += 1;
            }
            for (condition, suffix) in [
                "eq", "ne", "hs", "lo", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt", "gt", "le",
                "",
            ]
            .into_iter()
            .enumerate()
            {
                let word = (word & 0x0fff_ffff) | (condition as u32) << 28;
                let bytes = storage(word, endian);
                let row = decode_one(&bytes, ADDRESS, DecodeMode::Arm, endian).unwrap();
                assert_row(
                    &row,
                    &bytes,
                    DecodeStatus::Decoded,
                    Some(&format!("{mnemonic}{suffix} {operands}")),
                );
                cases += 1;
            }
            for cut in 1..4 {
                let row = decode_one(&bytes[..cut], ADDRESS, DecodeMode::Arm, endian).unwrap();
                assert_row(&row, &bytes[..cut], DecodeStatus::Truncated, None);
                cases += 1;
            }
        }
    }

    for endian in ORDERS {
        for (word, middle_fixed, high_fixed) in [
            (0xe16f_1f13, 15, Some(15)),
            (0xe105_1053, 0, None),
            (0xe125_1053, 0, None),
            (0xe145_1053, 0, None),
            (0xe165_1053, 0, None),
            (0xe6bf_2f33, 15, Some(15)),
            (0xe6ff_2f33, 15, Some(15)),
        ] {
            for (shift, fixed) in [
                (0, None),
                (8, Some(middle_fixed)),
                (12, None),
                (16, high_fixed),
            ] {
                for value in 0..=15 {
                    let mutated = (word & !(15 << shift)) | value << shift;
                    let expected = if fixed.map_or(value != 15, |required| value == required) {
                        DecodeStatus::Decoded
                    } else {
                        DecodeStatus::InvalidEncoding
                    };
                    check_word(mutated, endian, expected, None);
                    cases += 1;
                }
            }
        }
        cases += check_selectors(endian);
    }
    cases
}

pub fn check_a32_bit_fields_and_wide_moves() -> usize {
    let controls = [
        (0xe7df_201f, "bfc r2, 0x0, 0x20"),
        (0x17df_2e13, "bfine r2, r3, 0x1c, 0x4"),
        (0xe7a0_2fd3, "sbfx r2, r3, 0x1f, 0x1"),
        (0xe7ff_2053, "ubfx r2, r3, 0x0, 0x20"),
        (0xe30f_3edc, "movw r3, 0xfedc"),
        (0x1341_e234, "movtne lr, 0x1234"),
    ];
    let mut cases = 0;
    for endian in ORDERS {
        for (word, text) in controls {
            let bytes = storage(word, endian);
            check_word(word, endian, DecodeStatus::Decoded, Some(text));
            for (revision, status) in [
                (ArmRevision::V6, DecodeStatus::Unsupported),
                (ArmRevision::V6T2, DecodeStatus::Decoded),
            ] {
                let mut editor = code_editor(&bytes, DecodeMode::Arm, endian, Some(revision));
                let rows = editor.code_rows(1).unwrap();
                assert_row(&rows[0].instruction, &bytes, status, Some(text));
            }
            for cut in 1..4 {
                let row = decode_one(&bytes[..cut], ADDRESS, DecodeMode::Arm, endian).unwrap();
                assert_row(&row, &bytes[..cut], DecodeStatus::Truncated, None);
            }
            check_word(
                word & !0xf000 | 0xf000,
                endian,
                DecodeStatus::InvalidEncoding,
                None,
            );
            cases += 7;
        }

        for (base, mnemonic, operands, extract) in [
            (0xe7c0_201f, "bfc", "r2", false),
            (0xe7c0_2013, "bfi", "r2, r3", false),
            (0xe7a0_2053, "sbfx", "r2, r3", true),
            (0xe7e0_2053, "ubfx", "r2, r3", true),
        ] {
            for low in 0..32_u32 {
                for field in 0..32_u32 {
                    let word = base | field << 16 | low << 7;
                    let width = if extract {
                        (low + field < 32).then_some(field + 1)
                    } else {
                        field.checked_sub(low).map(|delta| delta + 1)
                    };
                    if let Some(width) = width {
                        let text = format!("{mnemonic} {operands}, 0x{low:x}, 0x{width:x}");
                        check_word(word, endian, DecodeStatus::Decoded, Some(&text));
                    } else {
                        check_word(word, endian, DecodeStatus::InvalidEncoding, None);
                    }
                    cases += 1;
                }
            }
            if extract {
                check_word(base | 15, endian, DecodeStatus::InvalidEncoding, None);
                cases += 1;
            }
        }
    }
    cases
}

fn check_selectors(endian: Endian) -> usize {
    let mut cases = 0;
    let groups = ["", "s", "q", "sh", "", "u", "uq", "uh"];
    let lanes = ["add16", "asx", "sax", "sub16", "add8", "", "", "sub8"];
    // The eight rows of the packing/reversal table, with bit zero for op2=000.
    let packing = [0x7d, 0, 0x5f, 0x7f, 0x08, 0, 0x5f, 0x7f];
    for (group, prefix) in groups.into_iter().enumerate() {
        for (operation, lane) in lanes.into_iter().enumerate() {
            let selector = (group as u32) << 20 | (operation as u32) << 5;
            let parallel = 0xe601_0f12 | selector;
            let valid = !prefix.is_empty() && !lane.is_empty();
            if valid {
                let text = format!("{prefix}{lane} r0, r1, r2");
                check_word(parallel, endian, DecodeStatus::Decoded, Some(&text));
                for shift in [0, 12, 16] {
                    check_word(
                        parallel | (15 << shift),
                        endian,
                        DecodeStatus::InvalidEncoding,
                        None,
                    );
                    cases += 1;
                }
                for fixed in 0..15 {
                    let word = (parallel & !0xf00) | fixed << 8;
                    check_word(word, endian, DecodeStatus::InvalidEncoding, None);
                    cases += 1;
                }
            } else {
                check_word(parallel, endian, DecodeStatus::InvalidEncoding, None);
            }

            let mut word = 0xe681_0012 | selector;
            // Supply valid non-selector fields for each candidate class.
            if operation == 3 {
                word |= 0x0400;
            } else if operation % 2 == 1 {
                word |= 0x0f00;
                if matches!(group, 3 | 7) {
                    word |= 0x000f_0000;
                }
            }
            if packing[group] & (1 << operation) == 0 {
                check_word(word, endian, DecodeStatus::InvalidEncoding, None);
            } else {
                check_word(word, endian, DecodeStatus::Decoded, None);
                for shift in [0, 12] {
                    check_word(
                        word | (15 << shift),
                        endian,
                        DecodeStatus::InvalidEncoding,
                        None,
                    );
                    cases += 1;
                }
                if operation == 3 {
                    for bad in [0x100, 0x200, 0x300] {
                        check_word(word | bad, endian, DecodeStatus::InvalidEncoding, None);
                        cases += 1;
                    }
                }
                if matches!((group, operation), (0, 5) | (2 | 6, 1)) {
                    for fixed in 0..15 {
                        check_word(
                            (word & !0xf00) | fixed << 8,
                            endian,
                            DecodeStatus::InvalidEncoding,
                            None,
                        );
                        cases += 1;
                    }
                }
            }
            cases += 2;
        }
    }
    cases
}

pub fn check_t32() -> usize {
    let mut cases = 0;
    for endian in ORDERS {
        for (first, second, text) in [
            (0xfab3, 0xf183, "clz.w r1, r3"),
            (0xfa85, 0xf183, "qadd.w r1, r3, r5"),
            (0xfa85, 0xf1a3, "qsub.w r1, r3, r5"),
            (0xfa85, 0xf193, "qdadd.w r1, r3, r5"),
            (0xfa85, 0xf1b3, "qdsub.w r1, r3, r5"),
        ] {
            let bytes = thumb_storage([first, second], endian);
            for revision in [None, Some(ArmRevision::V6), Some(ArmRevision::V6T2)] {
                let mut editor = code_editor(&bytes, DecodeMode::Thumb, endian, revision);
                let rows = editor.code_rows(1).unwrap();
                if revision == Some(ArmRevision::V6) {
                    assert_row(
                        &rows[0].instruction,
                        &bytes[..2],
                        DecodeStatus::Unsupported,
                        None,
                    );
                } else {
                    assert_row(
                        &rows[0].instruction,
                        &bytes,
                        DecodeStatus::Decoded,
                        Some(text),
                    );
                }
                cases += 1;
            }

            let clz = first == 0xfab3;
            let fixed_high = (second & 0x0fff) | 0xe000;
            let mut malformed = vec![(first, fixed_high)];
            if clz {
                malformed.push((first, (second & !15) | 4));
            } else {
                malformed.push(((first & !15) | 15, second));
            }
            malformed.extend([
                (first, (second & !0x0f00) | 0x0f00),
                (if clz { (first & !15) | 15 } else { first }, second | 15),
            ]);
            for (a, b) in malformed {
                let bytes = thumb_storage([a, b], endian);
                let row = decode_one(&bytes, ADDRESS, DecodeMode::Thumb, endian).unwrap();
                assert_row(&row, &bytes, DecodeStatus::InvalidEncoding, None);
                cases += 1;
            }

            let mut sp = vec![
                thumb_storage([first, (second & !0x0f00) | 0x0d00], endian),
                thumb_storage(
                    [
                        if clz { (first & !15) | 13 } else { first },
                        (second & !15) | 13,
                    ],
                    endian,
                ),
            ];
            if !clz {
                sp.push(thumb_storage([(first & !15) | 13, second], endian));
            }
            for bytes in sp {
                let decoded = decode_one(&bytes, ADDRESS, DecodeMode::Thumb, endian).unwrap();
                assert_row(&decoded, &bytes, DecodeStatus::Decoded, None);
                let mut editor =
                    code_editor(&bytes, DecodeMode::Thumb, endian, Some(ArmRevision::V6T2));
                let rows = editor.code_rows(1).unwrap();
                assert_row(
                    &rows[0].instruction,
                    &bytes,
                    DecodeStatus::Unsupported,
                    None,
                );
                cases += 2;
            }
        }

        for first in [0xfab3, 0xfab4] {
            let bytes = thumb_storage([0xbf0c, first, 0xf183, 0xfa85, 0xf1b3, 0x2001], endian);
            let mut editor =
                code_editor(&bytes, DecodeMode::Thumb, endian, Some(ArmRevision::V6T2));
            let rows = editor.code_rows(4).unwrap();
            let (clz_status, qdsub, unknown) = if first == 0xfab3 {
                (DecodeStatus::Decoded, "qdsubne.w r1, r3, r5", false)
            } else {
                (DecodeStatus::InvalidEncoding, "qdsub.w r1, r3, r5", true)
            };
            assert_row(
                &rows[1].instruction,
                &bytes[2..6],
                clz_status,
                Some("clzeq.w r1, r3"),
            );
            assert_row(
                &rows[2].instruction,
                &bytes[6..10],
                DecodeStatus::Decoded,
                Some(qdsub),
            );
            assert_row(
                &rows[3].instruction,
                &bytes[10..12],
                DecodeStatus::Decoded,
                Some("movs r0, 0x1"),
            );
            assert!(!rows[0].thumb_it_unknown && !rows[1].thumb_it_unknown);
            assert_eq!(rows[2].thumb_it_unknown, unknown);
            assert!(!rows[3].thumb_it_unknown);
            cases += 3;
        }
    }
    cases
}

fn check_word(word: u32, endian: Endian, status: DecodeStatus, text: Option<&str>) {
    let bytes = storage(word, endian);
    let row = decode_one(&bytes, ADDRESS, DecodeMode::Arm, endian).unwrap();
    assert_row(&row, &bytes, status, text);
}

fn storage(word: u32, endian: Endian) -> [u8; 4] {
    match endian {
        Endian::Little => word.to_le_bytes(),
        Endian::Big => word.to_be_bytes(),
    }
}

fn thumb_storage<const N: usize>(words: [u16; N], endian: Endian) -> Vec<u8> {
    words
        .into_iter()
        .flat_map(|word| match endian {
            Endian::Little => word.to_le_bytes(),
            Endian::Big => word.to_be_bytes(),
        })
        .collect()
}

fn code_editor(
    bytes: &[u8],
    mode: DecodeMode,
    endian: Endian,
    revision: Option<ArmRevision>,
) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false);
    for command in [
        Command::SetRaw(true),
        Command::SetRawBase(ADDRESS),
        Command::SetDecodeMode(Some(mode)),
        Command::SetEndian(Some(endian)),
        Command::SetArmRevision(revision),
        Command::SetMode(ViewMode::Code),
    ] {
        editor.dispatch(command).unwrap();
    }
    editor
}

fn assert_row(row: &DecodedInstruction, bytes: &[u8], status: DecodeStatus, text: Option<&str>) {
    assert_eq!(row.status, status, "{bytes:02x?} {row:?}");
    assert_eq!(row.bytes(), bytes);
    assert!(row.direct_branch.is_none() && row.address_operand.is_none());
    if status == DecodeStatus::InvalidEncoding {
        assert!(row.text.starts_with("db "), "{row:?}");
    }
    if status == DecodeStatus::Decoded
        && let Some(text) = text
    {
        assert_eq!(row.text, text, "{bytes:02x?}");
    }
}
