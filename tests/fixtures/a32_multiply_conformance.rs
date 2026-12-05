//! A32 multiply controls assembled with LLVM MC and checked against Arm tables.

use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{
    ArmRevision, DecodeMode, DecodeStatus, DecodedInstruction, decode_one,
};
use hiewbie_core::{Command, Document, Editor, MemorySource, ViewMode};

const ARM: DecodeMode = DecodeMode::Arm;
const ADDRESS: VirtualAddress = VirtualAddress::new(0x1000);
const CONDITIONS: [&str; 15] = [
    "eq", "ne", "hs", "lo", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt", "gt", "le", "",
];
const GENERAL: [&str; 16] = [
    "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "sb", "r10", "fp", "ip", "sp", "lr", "pc",
];
const MEDIA: [&str; 16] = [
    "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "sp", "lr",
    "pc",
];

pub fn check() -> usize {
    let mut cases = 0;
    for line in include_str!("a32-multiply.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
    {
        let fields: Vec<_> = line.split('\t').collect();
        let [input, mnemonic, operands, layout, profile, alias] = fields.as_slice() else {
            panic!("invalid multiply fixture: {line}");
        };
        let word = u32::from_str_radix(input, 16).unwrap().swap_bytes();
        let expected = format!("{mnemonic} {operands}");
        let is_short = layout.ends_with("short");
        let is_long = layout.ends_with("long");
        let is_media = layout.starts_with("media-");
        let registers = if is_media { MEDIA } else { GENERAL };
        for endian in [Endian::Little, Endian::Big] {
            let bytes = storage(word, endian);
            for cut in 1..4 {
                let row = decode_one(&bytes[..cut], ADDRESS, ARM, endian).unwrap();
                assert_row(&row, &bytes[..cut], None, DecodeStatus::Truncated);
                cases += 1;
            }
            for revision in [ArmRevision::V6, ArmRevision::V6T2] {
                let mut editor =
                    Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false);
                for command in [
                    Command::SetRaw(true),
                    Command::SetRawBase(ADDRESS),
                    Command::SetDecodeMode(Some(ARM)),
                    Command::SetEndian(Some(endian)),
                    Command::SetArmRevision(Some(revision)),
                    Command::SetMode(ViewMode::Code),
                ] {
                    editor.dispatch(command).unwrap();
                }
                let rows = editor.code_rows(1).unwrap();
                if *profile == "v6t2" && revision == ArmRevision::V6 {
                    assert_row(
                        &rows[0].instruction,
                        &bytes,
                        None,
                        DecodeStatus::Unsupported,
                    );
                } else {
                    assert_row(
                        &rows[0].instruction,
                        &bytes,
                        Some(&expected),
                        DecodeStatus::Decoded,
                    );
                }
                cases += 1;
            }
            for (condition, suffix) in CONDITIONS.into_iter().enumerate() {
                let word = (word & 0x0fff_ffff) | (condition as u32) << 28;
                let bytes = storage(word, endian);
                let row = decode_one(&bytes, ADDRESS, ARM, endian).unwrap();
                let text = format!("{mnemonic}{suffix} {operands}");
                assert_row(&row, &bytes, Some(&text), DecodeStatus::Decoded);
                cases += 1;
            }

            for shift in [0, 8, 12, 16] {
                if is_media && is_short && shift == 12 {
                    continue;
                }
                for register in 0..=15 {
                    let mutated = (word & !(15 << shift)) | register << shift;
                    let bytes = storage(mutated, endian);
                    let row = decode_one(&bytes, ADDRESS, ARM, endian).unwrap();
                    let first = registers[(mutated & 15) as usize];
                    let second = registers[((mutated >> 8) & 15) as usize];
                    let extra = registers[((mutated >> 12) & 15) as usize];
                    let destination = registers[((mutated >> 16) & 15) as usize];
                    let has_alias = !is_short && shift == 12 && register == 15 && *alias != "-";
                    let invalid = (!has_alias && register == 15)
                        || (!is_media && is_short && shift == 12 && register != 0)
                        || (is_long && extra == destination);
                    if invalid {
                        assert_row(&row, &bytes, None, DecodeStatus::InvalidEncoding);
                    } else {
                        let text = if has_alias {
                            format!("{alias} {destination}, {first}, {second}")
                        } else if is_short {
                            format!("{mnemonic} {destination}, {first}, {second}")
                        } else if is_long {
                            format!("{mnemonic} {extra}, {destination}, {first}, {second}")
                        } else {
                            format!("{mnemonic} {destination}, {first}, {second}, {extra}")
                        };
                        assert_row(&row, &bytes, Some(&text), DecodeStatus::Decoded);
                    }
                    cases += 1;
                }
            }
        }
    }

    for endian in [Endian::Little, Endian::Big] {
        for word in [0xe052_4593, 0xe072_4593] {
            let bytes = storage(word, endian);
            let row = decode_one(&bytes, ADDRESS, ARM, endian).unwrap();
            assert_row(&row, &bytes, None, DecodeStatus::InvalidEncoding);
            cases += 1;
        }
        for (word, text) in [
            (0xe102_1091, "swp r1, r1, [r2]"),
            (0xe193_3f9f, "ldrex r3, [r3]"),
            (0xe1a0_0000, "mov r0, r0"),
        ] {
            let bytes = storage(word, endian);
            let row = decode_one(&bytes, ADDRESS, ARM, endian).unwrap();
            assert_row(&row, &bytes, Some(text), DecodeStatus::Decoded);
            cases += 1;
        }
    }
    cases
}

fn storage(word: u32, endian: Endian) -> [u8; 4] {
    match endian {
        Endian::Little => word.to_le_bytes(),
        Endian::Big => word.to_be_bytes(),
    }
}

fn assert_row(row: &DecodedInstruction, bytes: &[u8], text: Option<&str>, status: DecodeStatus) {
    assert_eq!(row.status, status, "{bytes:02x?} {row:?}");
    assert_eq!(row.bytes(), bytes);
    assert_eq!(row.direct_branch, None);
    assert_eq!(row.address_operand, None);
    if let Some(text) = text {
        assert_eq!(row.text, text, "{bytes:02x?}");
    }
}
