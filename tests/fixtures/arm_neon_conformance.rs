//! Shared native and WASM checks for the A32/T32 Advanced SIMD matrix.

use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{ArmRevision, DecodeMode, DecodeStatus, decode_one};
use hiewbie_core::{Command, Document, Editor, MemorySource, ViewMode};

pub fn check() -> usize {
    check_matrix(include_str!("arm-neon-three-same.tsv"))
        + check_thumb_it(
            // ite eq; vaddeq.i8 d0,d1,d2; vandne q0,q1,q2; movs r0,#9.
            [
                0x0c, 0xbf, 0x01, 0xef, 0x02, 0x08, 0x02, 0xef, 0x54, 0x01, 9, 0x20,
            ],
            "vaddeq.i8 d0, d1, d2",
            "vandne q0, q1, q2",
        )
}

pub fn check_structure_transfers() -> usize {
    check_matrix(include_str!("arm-neon-structures.tsv"))
        + check_thumb_it(
            [
                0x0c, 0xbf, 0xe7, 0xf9, 0xdd, 0x8f, 0x85, 0xf9, 0xd6, 0x85, 9, 0x20,
            ],
            "vld4eq.32 {d24[], d25[], d26[], d27[]}, [r7:128]!",
            "vst2ne.16 {d8[3], d9[3]}, [r5:32], r6",
        )
}

fn check_matrix(corpus: &str) -> usize {
    let address = VirtualAddress::new(0);
    let mut cases = 0;
    for row in corpus.lines() {
        if row.starts_with('#') {
            continue;
        }
        let [arm, thumb, expected]: [&str; 3] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        for (encoding, mode) in [(arm, DecodeMode::Arm), (thumb, DecodeMode::Thumb)] {
            let bytes = u32::from_str_radix(encoding, 16).unwrap().to_be_bytes();
            for endian in [Endian::Little, Endian::Big] {
                let mut stored = bytes;
                if endian == Endian::Big {
                    for unit in stored.chunks_exact_mut(mode.alignment()) {
                        unit.reverse();
                    }
                }
                let decoded = decode_one(&stored, address, mode, endian).unwrap();
                assert_eq!(decoded.bytes(), stored, "{row}, {mode:?} {endian:?}");
                assert_eq!(decoded.direct_branch, None, "{row}");
                assert_eq!(decoded.address_operand, None, "{row}");
                match expected {
                    "-" => assert!(
                        matches!(
                            decoded.status,
                            DecodeStatus::InvalidEncoding | DecodeStatus::Unknown
                        ),
                        "{row}, {mode:?} {endian:?}: {}",
                        decoded.text
                    ),
                    "invalid" => assert_eq!(decoded.status, DecodeStatus::InvalidEncoding, "{row}"),
                    text => {
                        assert_eq!(
                            decoded.status,
                            DecodeStatus::Decoded,
                            "{row}, {mode:?} {endian:?}"
                        );
                        assert_eq!(decoded.text, text, "{row}, {mode:?} {endian:?}");
                        for revision in [ArmRevision::V6, ArmRevision::V6T2] {
                            let mut editor = code_editor(&stored, mode, endian);
                            editor
                                .dispatch(Command::SetArmRevision(Some(revision)))
                                .unwrap();
                            let rows = editor.code_rows(1).unwrap();
                            assert_eq!(
                                rows[0].instruction.status,
                                DecodeStatus::Unsupported,
                                "{row}"
                            );
                            assert_eq!(rows[0].instruction.bytes(), stored, "{row}");
                            assert_eq!(rows[0].branch_number, None, "{row}");
                            assert!(rows[0].instruction.text.contains("integer profile"));
                            cases += 1;
                        }
                        for length in 1..stored.len() {
                            let partial =
                                decode_one(&stored[..length], address, mode, endian).unwrap();
                            assert_eq!(partial.status, DecodeStatus::Truncated, "{row}");
                            assert_eq!(partial.bytes(), &stored[..length], "{row}");
                            cases += 1;
                        }
                    }
                }
                cases += 1;
            }
        }
    }

    cases
}

fn check_thumb_it(bytes: [u8; 12], then: &str, otherwise: &str) -> usize {
    let mut cases = 0;
    for endian in [Endian::Little, Endian::Big] {
        let mut bytes = bytes;
        if endian == Endian::Big {
            for halfword in bytes.chunks_exact_mut(2) {
                halfword.reverse();
            }
        }
        let mut editor = code_editor(&bytes, DecodeMode::Thumb, endian);
        let rows = editor.code_rows(4).unwrap();
        assert_eq!(rows.len(), 4);
        for (row, (offset, text)) in
            rows.iter()
                .skip(1)
                .zip([(2, then), (6, otherwise), (10, "movs r0, 0x9")])
        {
            assert_eq!(row.offset.get(), offset);
            assert_eq!(row.instruction.status, DecodeStatus::Decoded);
            assert_eq!(row.instruction.text, text);
            assert_eq!(row.branch_number, None);
            assert_eq!(row.operand, None);
            assert!(!row.thumb_it_unknown);
            cases += 1;
        }
    }
    cases
}

fn code_editor(bytes: &[u8], mode: DecodeMode, endian: Endian) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false);
    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
    editor.dispatch(Command::SetEndian(Some(endian))).unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
}
