//! Shared native and WASM checks for the A32/T32 Advanced SIMD matrix.

use hiewbie_core::formats::{Endian, VirtualAddress};
use hiewbie_core::instructions::{ArmRevision, DecodeMode, DecodeStatus, decode_one};
use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, ReferenceKind, ReferenceListProgress,
    ViewMode,
};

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

pub fn check_miscellaneous() -> usize {
    check_matrix(include_str!("arm-neon-misc.tsv"))
        + check_thumb_it(
            // ite eq; vrev64eq.8 q8,q9; vmovnne.i32 d0,q9; movs r0,#9.
            [
                0x0c, 0xbf, 0xf0, 0xff, 0x62, 0x00, 0xb6, 0xff, 0x22, 0x02, 9, 0x20,
            ],
            "vrev64eq.8 q8, q9",
            "vmovnne.i32 d0, q9",
        )
        + check_forbidden_it_forms()
}

pub fn check_immediates() -> usize {
    check_matrix(include_str!("arm-neon-immediates.tsv"))
        + check_thumb_it(
            // ite eq; vshreq.s64 q8,q9,#64; vcvtne.u16.f16 q8,q9,#16; movs r0,#9.
            [
                0x0c, 0xbf, 0xc0, 0xef, 0xf2, 0x00, 0xf0, 0xff, 0x72, 0x0d, 9, 0x20,
            ],
            "vshreq.s64 q8, q9, #64",
            "vcvtne.u16.f16 q8, q9, #16",
        )
}

pub fn check_mixed_and_permute() -> usize {
    check_matrix(include_str!("arm-neon-mixed-and-permute.tsv"))
        + check_thumb_it(
            [
                0x0c, 0xbf, 0xd8, 0xff, 0xae, 0x01, 0xe8, 0xef, 0xee, 0x02, 9, 0x20,
            ],
            "vaddweq.u16 q8, q12, d30",
            "vmlalne.s32 q8, d24, d14[1]",
        )
        + check_thumb_it(
            [
                0x0c, 0xbf, 0xf8, 0xef, 0xee, 0x08, 0xfe, 0xff, 0x6e, 0x0c, 9, 0x20,
            ],
            "vexteq.64 q8, q12, q15, #1",
            "vdupne.16 q8, d30[3]",
        )
}

pub fn check_register_transfers() -> usize {
    let source = [0xf0, 0xcb, 0x6f, 0x1e]; // vmovne.8 d31[7], r12
    let row = decode_one(
        &source,
        VirtualAddress::new(0),
        DecodeMode::Arm,
        Endian::Little,
    )
    .unwrap();
    assert_eq!(row.status, DecodeStatus::Decoded);
    assert_eq!(row.bytes(), source);
    assert_eq!(row.text, "vmovne.8 d31[7], r12");

    1 + check_matrix(include_str!("arm-neon-register-transfers.tsv"))
        + check_thumb_it(
            // ite eq; vmoveq.8 d31[7],r12; vdupne.16 d31,r12; movs r0,#9.
            [
                0x0c, 0xbf, 0x6f, 0xee, 0xf0, 0xcb, 0x8f, 0xee, 0xb0, 0xcb, 9, 0x20,
            ],
            "vmoveq.8 d31[7], r12",
            "vdupne.16 d31, r12",
        )
        + check_register_transfer_reference_boundary()
}

fn check_register_transfer_reference_boundary() -> usize {
    let source = [0x6f, 0xee, 0xf0, 0xcb, 0x00, 0xe0, 0x00, 0xbf, 0x09, 0x20];
    for endian in [Endian::Little, Endian::Big] {
        let mut bytes = source;
        if endian == Endian::Big {
            let (halfwords, _) = bytes.as_chunks_mut::<2>();
            for halfword in halfwords {
                halfword.reverse();
            }
        }
        let mut editor = code_editor(&bytes, DecodeMode::Thumb, endian);
        let target = FileOffset::new(8);
        let branch = FileOffset::new(4);
        editor.dispatch(Command::Goto(target)).unwrap();
        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: Some(false),
            })
            .unwrap();
        let progress = (0..bytes.len())
            .map(|_| editor.step_reference_list(1).unwrap())
            .find(|progress| *progress != ReferenceListProgress::Scanning);
        assert_eq!(progress, Some(ReferenceListProgress::Complete));
        let hits = editor.reference_list().unwrap().hits();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, ReferenceKind::Branch);
        assert_eq!(hits[0].source.offset, branch);
        assert_eq!(hits[0].bytes(), &bytes[4..6]);
        editor.dispatch(Command::FollowReferenceHit(0)).unwrap();
        assert_eq!(editor.cursor(), branch);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), target);
    }
    2
}

fn check_forbidden_it_forms() -> usize {
    let mut cases = 0;
    for instruction in [
        [0xb0, 0xff, 0x02, 0x03], // aese.8 q0, q1
        [0x00, 0xee, 0x10, 0x09], // vmov.f16 s0, r0
        [0xba, 0xff, 0x42, 0x04], // vrintn.f32 q0, q1
        [0xbb, 0xff, 0x42, 0x00], // vcvta.s32.f32 q0, q1
        [0x02, 0xff, 0x44, 0x0c], // sha256h.32 q0, q1, q2
        [0x02, 0xff, 0x54, 0x0f], // vmaxnm.f32 q0, q1, q2
        [0xe8, 0xef, 0xae, 0x0e], // vmull.p64 q8, d24, d30
        [0xd8, 0xef, 0xee, 0x09], // vmul.f16 d16, d24, d6[3]
        [0xd8, 0xff, 0xee, 0x0e], // vqrdmlah.s16 q8, q12, d6[3]
        [0x58, 0xff, 0xfe, 0x0b], // vqrdmlah.s16 q8, q12, q15
        [0x58, 0xef, 0xee, 0x0d], // vadd.f16 q8, q12, q15
        [0xf5, 0xff, 0x2e, 0x07], // vabs.f16 d16, d30
        [0xf7, 0xff, 0x2e, 0x07], // vcvt.s16.f16 d16, d30
    ] {
        for endian in [Endian::Little, Endian::Big] {
            let mut bytes = vec![0x0c, 0xbf]; // ITE EQ, with a second slot after the rejected row.
            bytes.extend_from_slice(&instruction);
            bytes.extend_from_slice(&[9, 0x20]);
            if endian == Endian::Big {
                let (halfwords, _) = bytes.as_chunks_mut::<2>();
                for halfword in halfwords {
                    halfword.reverse();
                }
            }
            let mut editor = code_editor(&bytes, DecodeMode::Thumb, endian);
            let rows = editor.code_rows(3).unwrap();
            assert_eq!(rows.len(), 3);
            let rejected = &rows[1].instruction;
            assert_eq!(rejected.status, DecodeStatus::InvalidEncoding);
            assert_eq!(rejected.bytes(), &bytes[2..6]);
            assert!(rejected.text.contains("not permitted in a Thumb IT block"));
            assert!(rows[1].branch_target().is_none());
            assert_eq!(rows[2].offset.get(), 6);
            assert_eq!(rows[2].instruction.text, "movs r0, 0x9");
            assert!(rows[2].thumb_it_unknown);
            cases += 1;
        }
    }
    cases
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
                        let first = first_version(text);
                        for revision in [
                            ArmRevision::V6,
                            ArmRevision::V6T2,
                            ArmRevision::V7,
                            ArmRevision::V8,
                        ] {
                            let mut editor = code_editor(&stored, mode, endian);
                            editor
                                .dispatch(Command::SetArmRevision(Some(revision)))
                                .unwrap();
                            let rows = editor.code_rows(1).unwrap();
                            let legacy_thumb =
                                mode == DecodeMode::Thumb && revision == ArmRevision::V6;
                            let (length, status, reason) = if legacy_thumb {
                                let first = u16::from_le_bytes([bytes[0], bytes[1]]);
                                let status = if first & 0xf801 == 0xe801 {
                                    DecodeStatus::InvalidEncoding
                                } else {
                                    DecodeStatus::Unsupported
                                };
                                (2, status, "Thumb")
                            } else if text.starts_with("vmov.f16") && revision != ArmRevision::V8 {
                                // Before Armv8-A the number names a generic
                                // coprocessor, and Thumb does not move SP to it.
                                if mode == DecodeMode::Thumb && text.contains("sp") {
                                    (4, DecodeStatus::InvalidEncoding, "invalid coprocessor")
                                } else {
                                    (4, DecodeStatus::Decoded, " p9, ")
                                }
                            } else if revision.includes(first) {
                                (4, DecodeStatus::Decoded, text)
                            } else {
                                (4, DecodeStatus::Unsupported, first.title())
                            };
                            assert_eq!(rows[0].instruction.status, status, "{row}");
                            assert_eq!(rows[0].instruction.bytes(), &stored[..length], "{row}");
                            assert_eq!(rows[0].branch_number, None, "{row}");
                            assert!(rows[0].instruction.text.contains(reason), "{row}");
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
            let (halfwords, _) = bytes.as_chunks_mut::<2>();
            for halfword in halfwords {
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

/// The version of the extension that has an instruction: VFPv2, Advanced SIMD
/// with VFPv4, or Armv8-A.
fn first_version(text: &str) -> ArmRevision {
    let (mnemonic, operands) = text.split_once(' ').unwrap_or((text, ""));
    let upper = (16..32).any(|number| {
        operands
            .split(|separator: char| !separator.is_ascii_alphanumeric())
            .any(|operand| operand == format!("d{number}"))
    });
    let name = mnemonic.split('.').next().unwrap_or(mnemonic);
    // `vcvt.f16.f32` and `vcvt.f32.f16` belong to the VFPv3 half-precision
    // extension. Every other use of the format came with Armv8-A.
    if mnemonic.contains(".f16") && !mnemonic.contains(".f32")
        || mnemonic.contains(".bf16")
        || operands.contains("mvfr2")
        || ["aes", "sha", "vrint", "vqrdmla", "vqrdmls"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
        || matches!(
            name,
            "vmaxnm" | "vminnm" | "vcvta" | "vcvtn" | "vcvtp" | "vcvtm"
        )
        || mnemonic.starts_with("vmull.p64")
    {
        return ArmRevision::V8;
    }
    let core = ["r", "sb", "sl", "fp", "ip", "sp", "lr", "apsr"];
    let transfer = name.starts_with("vmrs")
        || name.starts_with("vmsr")
        || name.starts_with("vmov")
            && (mnemonic == name || mnemonic.ends_with(".32"))
            && !upper
            && operands.split(", ").any(|operand| {
                core.iter().any(|register| operand.starts_with(register)) && operand != "s"
            });
    if transfer {
        ArmRevision::V5TE
    } else {
        ArmRevision::V7
    }
}
