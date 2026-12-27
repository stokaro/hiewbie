use super::X86ReferenceOperands::Branches;
use super::x86::X86Branch;
use super::*;

const MAPPED: X86ReferenceOperands = X86ReferenceOperands::Mapped {
    slot_bytes_available: 8,
    target_is_marked_data: false,
};

fn scan_references(
    bytes: &[u8],
    limit: usize,
    address: VirtualAddress,
    profile: InstructionProfile,
    target: VirtualAddress,
    operands: X86ReferenceOperands,
    bytewise: bool,
) -> (usize, Option<crate::references::InstructionReference>) {
    super::scan_references(
        bytes,
        limit,
        (address, target),
        profile,
        operands,
        (bytewise, &mut crate::references::PointerProbeBudget::new()),
        |_, _, branch| Ok(matches!(branch, X86Branch::Direct(address, _) if address == target)),
    )
    .unwrap()
}

fn decode(bytes: &[u8], mode: DecodeMode, address: u64) -> DecodedInstruction {
    decode_one(bytes, VirtualAddress::new(address), mode, Endian::Little).unwrap()
}

fn branch(bytes: &[u8], mode: DecodeMode, address: u64, expected: u64, next_mode: DecodeMode) {
    let decoded = decode(bytes, mode, address);
    assert_eq!(decoded.status, DecodeStatus::Decoded, "{}", decoded.text);
    assert_eq!(decoded.bytes(), bytes);
    assert_eq!(
        decoded.direct_branch,
        Some(BranchTarget {
            address: VirtualAddress::new(expected),
            mode: next_mode
        }),
        "{}",
        decoded.text,
    );
    assert!(!decoded.text.contains('$'), "{}", decoded.text);
}

#[test]
fn x86_modes_have_independent_instruction_lengths() {
    let bytes = [0xb8, 0x34, 0x12, 0x78, 0x56];
    let short = decode(&bytes, DecodeMode::X86_16, 0x1000);
    let wide = decode(&bytes, DecodeMode::X86_32, 0x1000);
    assert_eq!(short.length, 3);
    assert_eq!(wide.length, 5);
    assert_eq!(short.bytes(), &bytes[..3]);
    assert!(short.text.contains("ax"));
    assert!(wide.text.contains("eax"));
    let long = decode(&[0x48, 0x89, 0xe5], DecodeMode::X86_64, 0x1000);
    assert_eq!(long.status, DecodeStatus::Decoded);
    assert_eq!(long.length, 3);
    assert!(long.text.contains("rbp"));
}

#[test]
fn x86_avx_is_not_disabled_by_feature_selection() {
    let decoded = decode(&[0xc5, 0xf8, 0x77], DecodeMode::X86_64, 0);
    assert_eq!(decoded.status, DecodeStatus::Decoded);
    assert_eq!(decoded.text, "vzeroupper");
}

#[test]
fn x86_direct_targets_use_actual_instruction_addresses() {
    branch(
        &[0xe8, 0xfb, 0xff, 0xff, 0xff],
        DecodeMode::X86_32,
        0x1000,
        0x1000,
        DecodeMode::X86_32,
    );
    branch(
        &[0x75, 0x0e],
        DecodeMode::X86_64,
        0x1000,
        0x1010,
        DecodeMode::X86_64,
    );
    branch(
        &[0xe2, 0xfe],
        DecodeMode::X86_16,
        0x1000,
        0x1000,
        DecodeMode::X86_16,
    );
}

#[test]
fn x86_16_inventory_matches_portable_and_compatibility_boundaries() {
    let profile = InstructionProfile {
        mode: DecodeMode::X86_16,
        hiew_x86: true,
        cpu: None,
        arm_revision: None,
    };
    for row in include_str!("../../../../tests/fixtures/x86-16-hiew-8.63.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = row.split('\t').collect();
        let [_, offset, family, encoded, _, portable, shown, original] = fields.as_slice() else {
            panic!("malformed fixture row: {row}");
        };
        let bytes: Vec<_> = (0..encoded.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&encoded[index..index + 2], 16).unwrap())
            .collect();
        let address = u64::from_str_radix(offset, 16).unwrap();
        let decoded = decode(&bytes, profile.mode, address);
        assert_eq!(decoded.status, DecodeStatus::Decoded, "{row}");
        assert_eq!(decoded.bytes(), bytes, "{row}");
        assert_eq!(decoded.text, *portable, "{row}");
        assert_eq!(decoded.direct_branch, None, "{row}");
        if bytes.len() > 1 {
            let tail = decode(&bytes[..bytes.len() - 1], profile.mode, address);
            assert_eq!(tail.status, DecodeStatus::Truncated, "{row}");
            assert_eq!(tail.bytes(), &bytes[..bytes.len() - 1], "{row}");
        }

        let compatible = decode_in_profile(
            &bytes,
            VirtualAddress::new(address),
            profile,
            Endian::Little,
        )
        .unwrap();
        assert_eq!(compatible.bytes(), &bytes[..shown.len() / 2], "{row}");
        assert_eq!(compatible.direct_branch, None, "{row}");
        if original.starts_with("#UD") {
            assert_eq!(compatible.status, DecodeStatus::InvalidEncoding, "{row}");
            assert_eq!(compatible.text, *original, "{row}");
        } else {
            let mut expected = decoded;
            if *family == "PCLMULQDQ" {
                // In the HIEW profile the observed selector stays explicit.
                expected.text = "pclmulqdq xmm1,xmm2,0x1".into();
            }
            assert_eq!(compatible, expected, "{row}");
        }
    }
}

#[test]
fn hiew_16_modrm_rejection_keeps_prefixes_and_requires_the_modrm_byte() {
    let profile = InstructionProfile {
        mode: DecodeMode::X86_16,
        hiew_x86: true,
        cpu: None,
        arm_revision: None,
    };
    let decode = |bytes: &[u8]| {
        decode_in_profile(bytes, VirtualAddress::new(0), profile, Endian::Little).unwrap()
    };
    for (bytes, length, expected) in [
        (&[0xc4, 0xc0, 0][..], 1, "#UD(mod)"),
        (&[0xc5, 0xc0, 0xff][..], 1, "#UD(mod)"),
        (&[0x62, 0xc0][..], 1, "#UD(mod)"),
        (&[0x66, 0xc5, 0xf8, 0x77][..], 2, "#UD(mod)"),
        (&[0x67, 0xc5, 0xf8, 0x77][..], 2, "#UD(mod)"),
        (&[0xf3, 0xc5, 0xf8, 0x77][..], 2, "#UD(mod)"),
        (&[0x64, 0xc4, 0xe2, 0x6d, 0x98, 0xcb][..], 2, "#UD(mod)"),
        (&[0xf0, 0xc4, 0xe2, 0x6d, 0x98, 0xcb][..], 2, "#UD(lock)"),
    ] {
        let row = decode(bytes);
        assert_eq!(row.status, DecodeStatus::InvalidEncoding);
        assert_eq!(row.bytes(), &bytes[..length]);
        assert_eq!(row.text, expected);
        assert_eq!(row.address_operand, None);
        assert_eq!(row.direct_branch, None);
    }
    for bytes in [[0xc4, 0], [0xc5, 0], [0x62, 0]] {
        let row = decode(&bytes);
        assert_eq!(row.status, DecodeStatus::Decoded);
        assert_eq!(row.bytes(), bytes);
    }
    let short = decode(&[0xc5]);
    assert_eq!(short.status, DecodeStatus::Truncated);
    assert_eq!(short.bytes(), &[0xc5]);
}

#[test]
fn hiew_lock_rejection_stops_at_the_opcode_and_keeps_real_truncation() {
    let address = VirtualAddress::new(0);
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        let profile = InstructionProfile {
            mode,
            hiew_x86: true,
            cpu: None,
            arm_revision: None,
        };
        let decode = |bytes| decode_in_profile(bytes, address, profile, Endian::Little).unwrap();
        for (bytes, length) in [
            (&[0xf0, 0x91][..], 2),
            (&[0xf0, 0x66, 0x91], 3),
            (&[0xf0, 0x90, 0x90, 0x91], 3),
            (&[0xf0, 0x8b, 0x43, 0x7f], 2),
            (&[0xf0, 0xc7, 0x43, 0x7f, 1, 0, 0, 0], 2),
            (&[0xf0, 0x83, 0xc0, 1], 2),
            (&[0xf0, 0x83, 0xc0], 2),
            (&[0xf0, 0x83, 0x38, 1], 2),
            (&[0xf0, 0xe8], 2),
            (&[0xf0, 0x0f, 0xb1, 0xc8], 3),
            (&[0xf0, 0x0f, 0x38, 0xf0, 0x08], 4),
        ] {
            let row = decode(bytes);
            assert_eq!(
                row.status,
                DecodeStatus::InvalidEncoding,
                "{mode:?} {bytes:02x?}"
            );
            assert_eq!(row.text, "#UD(lock)");
            assert_eq!(row.bytes(), &bytes[..length]);
            assert!(row.direct_branch.is_none());
            assert!(row.address_operand.is_none());
        }
        for bytes in [
            &[0xf0, 1, 0x18][..],
            &[0xf0, 0x83, 0, 1],
            &[0xf0, 0x0f, 0xb1, 8],
        ] {
            let row = decode(bytes);
            assert_eq!(row.status, DecodeStatus::Decoded);
            assert_eq!(row.bytes(), bytes);
        }
        for bytes in [&[0xf0][..], &[0xf0, 0x0f], &[0xf0, 0x83], &[0xf0, 0x83, 0]] {
            assert_eq!(decode(bytes).status, DecodeStatus::Truncated);
        }
        let strict = decode_one(&[0xf0, 0x91], address, mode, Endian::Little).unwrap();
        assert_eq!(strict.status, DecodeStatus::InvalidEncoding);
        assert_eq!(strict.text, "#UD(lock)");
        assert_eq!(strict.bytes(), &[0xf0]);
    }
}

#[test]
fn aligned_x86_references_skip_the_opcode_of_a_rejected_locked_branch() {
    let address = VirtualAddress::new(0);
    let target = VirtualAddress::new(6);
    let profile = InstructionProfile {
        mode: DecodeMode::X86_32,
        hiew_x86: true,
        cpu: None,
        arm_revision: None,
    };
    let bytes = [0xf0, 0xe8, 0, 0, 0, 0, 0x90];
    for (bytewise, expected) in [
        (false, (bytes.len(), None)),
        (
            true,
            (
                2,
                Some(crate::references::InstructionReference {
                    start: 1,
                    len: 5,
                    kind: crate::ReferenceKind::Branch,
                    thumb_it: None,
                }),
            ),
        ),
    ] {
        assert_eq!(
            scan_references(
                &bytes,
                bytes.len(),
                address,
                profile,
                target,
                Branches,
                bytewise
            ),
            expected,
        );
    }
}

#[test]
fn hiew_uses_the_last_lock_or_repeat_prefix_and_omits_hle_spelling() {
    let profile = InstructionProfile {
        mode: DecodeMode::X86_32,
        hiew_x86: true,
        cpu: None,
        arm_revision: None,
    };
    let address = VirtualAddress::new(0);
    for (bytes, length, mnemonic) in [
        (&[0xf0, 0xf2, 0x90, 0x90, 0x91][..], 4, "nop"),
        (&[0xf0, 0xf3, 0x90, 0x90], 3, "pause"),
        (&[0xf2, 0xf0, 0x87, 0x08], 4, "lock xchg"),
        (&[0xf3, 0xf0, 0x83, 0, 1], 5, "lock add"),
    ] {
        let row = decode_in_profile(bytes, address, profile, Endian::Little).unwrap();
        assert_eq!(row.status, DecodeStatus::Decoded);
        assert_eq!(row.bytes(), &bytes[..length]);
        assert!(row.text.starts_with(mnemonic), "{}", row.text);
    }
    let strict = decode_one(
        &[0xf2, 0xf0, 0x87, 8],
        address,
        profile.mode,
        Endian::Little,
    )
    .unwrap();
    assert!(
        strict.text.starts_with("xacquire lock xchg"),
        "{}",
        strict.text
    );
}

#[test]
fn hiew_formats_locked_memory_source_alu_rows_without_valid_metadata() {
    let address = VirtualAddress::new(0);
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        let profile = InstructionProfile {
            mode,
            hiew_x86: true,
            cpu: None,
            arm_revision: None,
        };
        for (pair, mnemonic) in [
            ([0x02, 0x03], "lock add"),
            ([0x0a, 0x0b], "lock or"),
            ([0x12, 0x13], "lock adc"),
            ([0x1a, 0x1b], "lock sbb"),
            ([0x22, 0x23], "lock and"),
            ([0x2a, 0x2b], "lock sub"),
            ([0x32, 0x33], "lock xor"),
        ] {
            for operation in pair {
                let bytes = [0xf0, operation, 0x18];
                let row = decode_in_profile(&bytes, address, profile, Endian::Little).unwrap();
                assert_eq!(row.status, DecodeStatus::InvalidEncoding);
                assert_eq!(row.bytes(), bytes);
                assert!(row.text.starts_with(mnemonic), "{}", row.text);
                assert!(row.address_operand.is_none());
                assert!(row.direct_branch.is_none());
            }
        }
        let short =
            decode_in_profile(&[0xf0, 0x03, 0x45], address, profile, Endian::Little).unwrap();
        assert_eq!(short.status, DecodeStatus::Truncated);
    }

    let mode = DecodeMode::X86_32;
    let profile = InstructionProfile {
        mode,
        hiew_x86: true,
        cpu: None,
        arm_revision: None,
    };
    let bytes = [0xf0, 0x03, 0x1d, 0x10, 0x20, 0x30, 0x40];
    let row = decode_in_profile(&bytes, address, profile, Endian::Little).unwrap();
    assert_eq!(row.bytes(), bytes);
    assert_eq!(row.x86_displacement_bytes, 4);
    assert_eq!(row.address_operand, None);
    assert_eq!(
        decode_one(&bytes, address, mode, Endian::Little)
            .unwrap()
            .status,
        DecodeStatus::Unknown
    );
    let target = VirtualAddress::new(0x4030_2010);
    assert_eq!(
        scan_references(&bytes, 1, address, profile, target, MAPPED, false),
        (bytes.len(), None)
    );
}

#[test]
fn hiew_wide_extension_corpus_preserves_distinct_portable_and_interactive_boundaries() {
    for row in include_str!("../../../../tests/fixtures/x86-32-64-hiew-8.63.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = row.split('\t').collect();
        let [bits, _, offset, _, hex, _, portable, shown, original] = fields.as_slice() else {
            panic!("malformed fixture row: {row}");
        };
        let mode = match *bits {
            "32" => DecodeMode::X86_32,
            "64" => DecodeMode::X86_64,
            _ => panic!("unexpected fixture bitness: {bits}"),
        };
        let bytes: Vec<_> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect();
        let address = u64::from_str_radix(offset, 16).unwrap();
        let decoded = if *portable == "-" {
            None
        } else {
            let decoded = decode(&bytes, mode, address);
            assert_eq!(decoded.status, DecodeStatus::Decoded, "{row}");
            assert_eq!(decoded.bytes(), bytes, "{row}");
            assert_eq!(decoded.text, *portable, "{row}");
            let short = decode(&bytes[..bytes.len() - 1], mode, address);
            assert_eq!(short.status, DecodeStatus::Truncated, "{row}");
            Some(decoded)
        };

        let compatible = decode_in_profile(
            &bytes,
            VirtualAddress::new(address),
            InstructionProfile {
                mode,
                hiew_x86: true,
                cpu: None,
                arm_revision: None,
            },
            Endian::Little,
        )
        .unwrap();
        assert_eq!(compatible.bytes(), &bytes[..shown.len() / 2], "{row}");
        assert_eq!(compatible.direct_branch, None, "{row}");
        if original.starts_with("#UD") {
            assert_eq!(compatible.status, DecodeStatus::InvalidEncoding, "{row}");
            assert_eq!(compatible.text, *original, "{row}");
            assert_eq!(compatible.address_operand, None, "{row}");
        } else {
            assert_eq!(compatible.status, DecodeStatus::Decoded, "{row}");
            if let Some(decoded) = decoded {
                assert_eq!(compatible.address_operand, decoded.address_operand, "{row}");
            }
            assert_eq!(
                compatible.text.split_whitespace().next(),
                original.split_whitespace().next(),
                "{row}"
            );
        }
    }
}

#[test]
fn hiew_wide_rejections_end_before_arguments_and_keep_legacy_neighbors() {
    for mode in [DecodeMode::X86_32, DecodeMode::X86_64] {
        let decode = |bytes: &[u8]| {
            decode_in_profile(
                bytes,
                VirtualAddress::new(0),
                InstructionProfile {
                    mode,
                    hiew_x86: true,
                    cpu: None,
                    arm_revision: None,
                },
                Endian::Little,
            )
            .unwrap()
        };
        for (bytes, length, text) in [
            (&[0xc4, 0xe1, 0x6d, 0xef, 0xcb][..], 4, "#UD(vex.L)"),
            (&[0xc5, 0xed, 0xef, 0x43, 0x7f], 3, "#UD(vex.L)"),
            (&[0xc5, 0xed, 0xfe, 0xcb], 3, "#UD(vex.L)"),
            (&[0xc4, 0xe2, 0x6d, 0, 0x43, 0x7f], 4, "#UD(vex.L)"),
            (&[0xc4, 0xe2, 0x79, 0x58, 0xca], 4, "#UD"),
            (&[0xc4, 0xe2, 0x6b, 0xf5, 0xc8], 4, "#UD"),
            (&[0x8f, 0xe0], 2, "#UD"),
            (&[0x8f, 0xe9, 0x68, 0x82, 0xcb], 2, "#UD"),
            (&[0xf3, 0x0f, 0x38, 0xf6, 0xc8], 4, "#UD"),
            (&[0x0f, 0x01, 0xd6], 3, "#UD"),
            (&[0x0f, 0x01, 0xef], 3, "#UD"),
            (&[0x64, 0xc5, 0xed, 0xef, 0x43, 0x7f], 4, "#UD(vex.L)"),
            (&[0x67, 0xc5, 0xed, 0xef, 0x43, 0x7f], 4, "#UD(vex.L)"),
            (&[0x66, 0xc5, 0xed, 0xef, 0xcb], 3, "#UD()"),
            (&[0xf3, 0xc4, 0xe2, 0x6d, 0, 0xcb], 4, "#UD()"),
            (&[0xf0, 0x8f, 0xc0], 2, "#UD(lock)"),
            (&[0xf0, 0x8f, 0xe8], 2, "#UD(lock)"),
        ] {
            let row = decode(bytes);
            assert_eq!(
                row.status,
                DecodeStatus::InvalidEncoding,
                "{mode:?} {bytes:02x?}"
            );
            assert_eq!(row.bytes(), &bytes[..length]);
            assert_eq!(row.text, text);
        }
        for (bytes, name) in [
            (&[0x8f, 0xc0][..], "pop"),
            (&[0xc5, 0xe9, 0xfe, 0xcb], "vpaddd"),
            (&[0xc4, 0xe2, 0x69, 0, 0xcb], "vpshufb"),
            (&[0x0f, 0x01, 0xd1], "xsetbv"),
        ] {
            let row = decode(bytes);
            assert_eq!(row.text.split_whitespace().next(), Some(name));
            assert_eq!(row.bytes(), bytes);
        }
        let bound = decode(&[0x62, 0x00]);
        if mode == DecodeMode::X86_32 {
            assert_eq!(bound.text, "bound eax,[eax]");
            assert_eq!(bound.bytes(), &[0x62, 0x00]);
        } else {
            assert_eq!(bound.text, "#UD(64)");
            assert_eq!(bound.bytes(), &[0x62]);
            let rex = decode(&[0x48, 0xc4, 0xe2, 0x6d, 0, 0xcb]);
            assert_eq!(rex.text, "#UD()");
            assert_eq!(rex.bytes(), &[0x48, 0xc4, 0xe2, 0x6d]);
        }
        assert_eq!(decode(&[0xc5, 0xed]).status, DecodeStatus::Truncated);
        assert_eq!(decode(&[0x8f]).status, DecodeStatus::Truncated);
    }
}

#[test]
fn hiew_wide_system_memory_prefix_keeps_bytes_and_rip_targets() {
    for mode in [DecodeMode::X86_32, DecodeMode::X86_64] {
        let profile = InstructionProfile {
            mode,
            hiew_x86: true,
            cpu: None,
            arm_revision: None,
        };
        let address = VirtualAddress::new(0x1000);
        for (modrm, name) in [
            (0, "fxsave"),
            (8, "fxrstor"),
            (0x10, "ldmxcsr"),
            (0x18, "stmxcsr"),
        ] {
            let bytes = [0xf3, 0x0f, 0xae, modrm];
            let row = decode_in_profile(&bytes, address, profile, Endian::Little).unwrap();
            assert_eq!(row.status, DecodeStatus::Decoded, "{mode:?} {bytes:02x?}");
            assert_eq!(row.bytes(), bytes);
            assert_eq!(row.text.split_whitespace().next(), Some(name));
        }
        let bytes = [0xf3, 0x0f, 0xae, 5, 0x10, 0, 0, 0];
        let target = VirtualAddress::new(if mode == DecodeMode::X86_32 {
            0x10
        } else {
            0x1018
        });
        let row = decode_in_profile(&bytes, address, profile, Endian::Little).unwrap();
        assert_eq!(row.status, DecodeStatus::Decoded);
        assert_eq!(row.bytes(), bytes);
        assert_eq!(row.address_operand, Some(AddressOperand::Memory(target)));
        assert_eq!(
            scan_references(&bytes, bytes.len(), address, profile, target, MAPPED, false),
            (
                bytes.len(),
                Some(crate::references::InstructionReference {
                    start: 0,
                    len: bytes.len(),
                    kind: if mode == DecodeMode::X86_32 {
                        crate::ReferenceKind::AbsoluteMemory
                    } else {
                        crate::ReferenceKind::PcRelative
                    },
                    thumb_it: None,
                })
            ),
        );
        let rejected = [0xf3, 0x0f, 0xae, 0x25, 0x10, 0, 0, 0];
        let row = decode_in_profile(&rejected, address, profile, Endian::Little).unwrap();
        assert_eq!(row.text, "#UD()");
        assert_eq!(row.status, DecodeStatus::InvalidEncoding);
        assert_eq!(row.bytes(), rejected);
        assert_eq!(row.address_operand, None);
        assert_eq!(
            scan_references(
                &rejected,
                rejected.len(),
                address,
                profile,
                target,
                MAPPED,
                false
            ),
            (rejected.len(), None),
        );
    }
}

#[test]
fn hiew_64_legacy_mode_rejections_stop_at_the_opcode() {
    let profile = InstructionProfile {
        mode: DecodeMode::X86_64,
        hiew_x86: true,
        cpu: None,
        arm_revision: None,
    };
    let address = VirtualAddress::new(0);
    for (bytes, length) in [
        (&[0x06][..], 1),
        (&[0x07][..], 1),
        (&[0x0e][..], 1),
        (&[0x16][..], 1),
        (&[0x17][..], 1),
        (&[0x1e][..], 1),
        (&[0x1f][..], 1),
        (&[0x60][..], 1),
        (&[0x66, 0x60][..], 2),
        (&[0x66, 0x61][..], 2),
        (&[0xd4, 0x0a][..], 1),
        (&[0xce][..], 1),
    ] {
        let row = decode_in_profile(bytes, address, profile, Endian::Little).unwrap();
        assert_eq!(row.status, DecodeStatus::InvalidEncoding, "{bytes:02X?}");
        assert_eq!(row.text, "#UD(64)", "{bytes:02X?}");
        assert_eq!(row.bytes(), &bytes[..length], "{bytes:02X?}");
        assert_eq!(row.direct_branch, None, "{bytes:02X?}");
        assert_eq!(row.address_operand, None, "{bytes:02X?}");
    }

    let bytes = [0x66, 0x60, 0xd4, 0xeb, 0x00, 0x90];
    assert_eq!(
        scan_references(
            &bytes,
            bytes.len(),
            address,
            profile,
            VirtualAddress::new(5),
            Branches,
            false
        ),
        (
            5,
            Some(crate::references::InstructionReference {
                start: 3,
                len: 2,
                kind: crate::ReferenceKind::Branch,
                thumb_it: None,
            })
        ),
    );
}

#[test]
fn x86_decoder_crosses_four_gib_without_underflow() {
    // iced-x86 1.22.0 fixes an upstream debug/overflow-check decoder panic here.
    branch(
        &[0xeb, 0],
        DecodeMode::X86_64,
        0xffff_ffff,
        0x1_0000_0001,
        DecodeMode::X86_64,
    );
    let decoded = decode(&[0x48, 0x89, 0xe5], DecodeMode::X86_64, 0xffff_fffe);
    assert_eq!(decoded.status, DecodeStatus::Decoded);
    assert_eq!(decoded.address.get(), 0xffff_fffe);
}

#[test]
fn indirect_and_far_x86_branches_are_not_invented() {
    let indirect = decode(&[0xff, 0xe0], DecodeMode::X86_64, 0x1000);
    assert_eq!(indirect.status, DecodeStatus::Decoded);
    assert_eq!(indirect.direct_branch, None);
    let far = decode(&[0xea, 0x34, 0x12, 0x78, 0x56], DecodeMode::X86_16, 0x1000);
    assert_eq!(far.status, DecodeStatus::Decoded);
    assert_eq!(far.direct_branch, None);
    assert_eq!(
        far.x86_far_branch,
        Some(X86FarBranch {
            segment: 0x5678,
            offset: 0x1234,
            segment_byte: 3,
        })
    );
    let bytes = [0x9a, 0xef, 0xcd, 0xab, 0x89, 0x78, 0x56];
    let far = decode(&bytes, DecodeMode::X86_32, 0);
    assert_eq!(
        far.x86_far_branch,
        Some(X86FarBranch {
            segment: 0x5678,
            offset: 0x89ab_cdef,
            segment_byte: 5,
        })
    );
    assert!(
        decode(&bytes[..6], DecodeMode::X86_32, 0)
            .x86_far_branch
            .is_none()
    );
    assert!(
        decode(&bytes, DecodeMode::X86_64, 0)
            .x86_far_branch
            .is_none()
    );
}

#[test]
fn unknown_and_truncated_x86_keep_raw_bytes_and_progress() {
    let unknown = decode(&[0x66; 15], DecodeMode::X86_64, 0);
    assert_eq!(unknown.status, DecodeStatus::Unknown);
    assert_eq!(unknown.bytes(), &[0x66]);
    let tail = decode(&[0x0f], DecodeMode::X86_64, 0);
    assert_eq!(tail.status, DecodeStatus::Truncated);
    assert_eq!(tail.bytes(), &[0x0f]);
    let tail = decode(&[0x48, 0xb8, 1, 2, 3], DecodeMode::X86_64, 0);
    assert_eq!(tail.status, DecodeStatus::Truncated);
    assert_eq!((tail.length, tail.text.as_str()), (5, "#TRUNC"));
}

#[test]
fn arm_and_thumb_have_distinct_lengths() {
    let arm = decode(&[0, 0, 0xa0, 0xe1], DecodeMode::Arm, 0);
    assert_eq!(arm.status, DecodeStatus::Decoded);
    assert_eq!(arm.text, "mov r0, r0");
    assert_eq!(arm.length, 4);
    let thumb = decode(&[0, 0xbf], DecodeMode::Thumb, 0);
    assert_eq!(thumb.status, DecodeStatus::Decoded);
    assert_eq!(thumb.text, "nop");
    assert_eq!(thumb.length, 2);
    let wide = decode(&[0, 0xf0, 0, 0xf8], DecodeMode::Thumb, 0);
    assert_eq!(wide.status, DecodeStatus::Decoded);
    assert_eq!(wide.length, 4);
}

#[test]
fn literal_loads_report_the_bytes_they_read() {
    let arm = |word: u32| {
        let bytes = word.to_le_bytes();
        let decoded = decode(&bytes, DecodeMode::Arm, 0x1000);
        literal_load_width(decoded.bytes(), DecodeMode::Arm, Endian::Little)
    };
    assert_eq!(arm(0xE59F_2010), Some(4)); // ldr r2,[pc,#0x10]
    assert_eq!(arm(0xE51F_2004), Some(4)); // ldr r2,[pc,#-4]
    assert_eq!(arm(0xE51F_F004), Some(4)); // ldr pc,[pc,#-4]
    assert_eq!(arm(0x059F_2010), Some(4)); // ldreq
    assert_eq!(arm(0xE5DF_2010), Some(1)); // ldrb
    assert_eq!(arm(0xE1DF_21B0), Some(2)); // ldrh
    assert_eq!(arm(0xE15F_20B4), Some(2)); // ldrh r2,[pc,#-4]
    assert_eq!(arm(0xE1DF_21D0), Some(1)); // ldrsb
    assert_eq!(arm(0xE1DF_21F0), Some(2)); // ldrsh
    assert_eq!(arm(0xE1CF_21D0), Some(8)); // ldrd r2,r3
    assert_eq!(arm(0xE58F_2010), None); // str
    assert_eq!(arm(0xF5DF_F010), None); // pld
    assert_eq!(arm(0xED9F_2504), None); // ldc
    assert_eq!(arm(0xE28F_2010), None); // adr
    assert_eq!(arm(0xE79F_2003), None); // ldr r2,[pc,r3]
    assert_eq!(arm(0xE591_2010), None); // ldr r2,[r1,#0x10]
    assert_eq!(
        literal_load_width(&0xE59F_2010_u32.to_be_bytes(), DecodeMode::Arm, Endian::Big),
        Some(4)
    );

    let thumb = |halves: &[u16]| {
        let bytes: Vec<u8> = halves.iter().flat_map(|half| half.to_le_bytes()).collect();
        let decoded = decode(&bytes, DecodeMode::Thumb, 0x1000);
        literal_load_width(decoded.bytes(), DecodeMode::Thumb, Endian::Little)
    };
    assert_eq!(thumb(&[0x4A04]), Some(4)); // ldr r2,[pc,#0x10]
    assert_eq!(thumb(&[0xA201]), None); // adr
    assert_eq!(thumb(&[0xF8DF, 0x2010]), Some(4)); // ldr.w
    assert_eq!(thumb(&[0xF85F, 0x2010]), Some(4)); // ldr.w, subtracted
    assert_eq!(thumb(&[0xF85F, 0xF010]), Some(4)); // ldr.w pc
    assert_eq!(thumb(&[0xF81F, 0x2010]), Some(1)); // ldrb.w
    assert_eq!(thumb(&[0xF89F, 0xF010]), None); // pld
    assert_eq!(thumb(&[0xF83F, 0x2010]), Some(2)); // ldrh.w
    assert_eq!(thumb(&[0xF91F, 0x2010]), Some(1)); // ldrsb.w
    assert_eq!(thumb(&[0xF9BF, 0x2010]), Some(2)); // ldrsh.w
    assert_eq!(thumb(&[0xE9DF, 0x2304]), Some(8)); // ldrd r2,r3
    assert_eq!(thumb(&[0xF20F, 0x0204]), None); // addw r2,pc
    assert_eq!(thumb(&[0x4800]), Some(4));

    let a64 = |word: u32| {
        let bytes = word.to_le_bytes();
        let decoded = decode(&bytes, DecodeMode::Aarch64, 0x1000);
        literal_load_width(decoded.bytes(), DecodeMode::Aarch64, Endian::Big)
    };
    assert_eq!(a64(0x1800_0080), Some(4)); // ldr w0,0x1010
    assert_eq!(a64(0x5800_0080), Some(8)); // ldr x0,0x1010
    assert_eq!(a64(0x9800_0080), Some(4)); // ldrsw x0,0x1010
    assert_eq!(a64(0x1c00_0080), Some(4)); // ldr s0,0x1010
    assert_eq!(a64(0x5c00_0080), Some(8)); // ldr d0,0x1010
    assert_eq!(a64(0x9c00_0080), None); // ldr q0,0x1010
    assert_eq!(a64(0xd800_0080), None); // prfm
    assert_eq!(a64(0xf940_0400), None); // ldr x0,[x0,#8]
}

#[test]
fn arm_branches_include_pc_bias_and_mode_exchange() {
    branch(
        &[0, 0, 0, 0xea],
        DecodeMode::Arm,
        0x1000,
        0x1008,
        DecodeMode::Arm,
    );
    branch(
        &[0xfe, 0xff, 0xff, 0xeb],
        DecodeMode::Arm,
        0x1000,
        0x1000,
        DecodeMode::Arm,
    );
    branch(
        &[0, 0, 0, 0xfa],
        DecodeMode::Arm,
        0x1000,
        0x1008,
        DecodeMode::Thumb,
    );
    branch(
        &[0, 0, 0, 0xfb],
        DecodeMode::Arm,
        0x1000,
        0x100a,
        DecodeMode::Thumb,
    );
}

#[test]
fn thumb_branches_apply_pc_bias_to_signed_and_unsigned_offsets() {
    branch(
        &[0xfe, 0xe7],
        DecodeMode::Thumb,
        0x1000,
        0x1000,
        DecodeMode::Thumb,
    );
    branch(
        &[0, 0xd0],
        DecodeMode::Thumb,
        0x1000,
        0x1004,
        DecodeMode::Thumb,
    );
    branch(
        &[0, 0xb1],
        DecodeMode::Thumb,
        0x1000,
        0x1004,
        DecodeMode::Thumb,
    );
    branch(
        &[0, 0xf0, 0, 0xf8],
        DecodeMode::Thumb,
        0x1000,
        0x1004,
        DecodeMode::Thumb,
    );
    branch(
        &[0, 0xf0, 0, 0xb8],
        DecodeMode::Thumb,
        0x1000,
        0x1004,
        DecodeMode::Thumb,
    );
    branch(
        &[0, 0xf0, 0, 0x80],
        DecodeMode::Thumb,
        0x1000,
        0x1004,
        DecodeMode::Thumb,
    );
}

#[test]
fn thumb_it_condition_and_mask_are_validated_with_or_without_context() {
    // Arm DDI 0406C.d, IT T1 and ITSTATE. Check both byte orders and both
    // entry points. The slot conditions below come from the original mask.
    let conditions = [
        "eq", "ne", "hs", "lo", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt", "gt", "le", "",
    ];
    let address = VirtualAddress::new(0x1000);
    for (endian, add) in [(Endian::Little, [0x40, 0x1c]), (Endian::Big, [0x1c, 0x40])] {
        for condition in 0_u8..=15 {
            for mask in 1_u8..=15 {
                let word = 0xbf00 | u16::from(condition << 4 | mask);
                let bytes = match endian {
                    Endian::Little => word.to_le_bytes(),
                    Endian::Big => word.to_be_bytes(),
                };
                let expected_status =
                    if condition == 15 || (condition == 14 && mask.count_ones() != 1) {
                        DecodeStatus::InvalidEncoding
                    } else {
                        DecodeStatus::Decoded
                    };
                for revision in [None, Some(ArmRevision::V6), Some(ArmRevision::V6T2)] {
                    let expected_status = if expected_status == DecodeStatus::Decoded
                        && revision == Some(ArmRevision::V6)
                    {
                        DecodeStatus::Unsupported
                    } else {
                        expected_status
                    };
                    let profile = InstructionProfile {
                        mode: DecodeMode::Thumb,
                        cpu: None,
                        arm_revision: revision,
                        hiew_x86: false,
                    };
                    let mut state = Some(ThumbItState::default());
                    let stateful =
                        decode_thumb_with_it(&bytes, address, endian, revision, None, &mut state);
                    let standalone = decode_in_profile(&bytes, address, profile, endian).unwrap();
                    for row in [standalone, stateful] {
                        assert_eq!(
                            row.status, expected_status,
                            "{word:04X} {endian:?} {revision:?}"
                        );
                        assert_eq!(row.bytes(), bytes, "{word:04X}");
                        assert_eq!(row.direct_branch, None);
                        assert_eq!(row.address_operand, None);
                        if expected_status == DecodeStatus::InvalidEncoding {
                            assert_eq!(row.text, "#UD ; invalid Thumb IT condition or mask");
                        }
                    }
                    if expected_status != DecodeStatus::Decoded {
                        assert_eq!(state, None);
                        continue;
                    }
                    let count = 4 - mask.trailing_zeros();
                    for slot in 0..count {
                        let index = if slot == 0 {
                            condition
                        } else {
                            (condition & !1) | ((mask >> (4 - slot)) & 1)
                        };
                        let row = decode_thumb_with_it(
                            &add,
                            VirtualAddress::new(address.get() + 2 + 2 * u64::from(slot)),
                            endian,
                            revision,
                            None,
                            &mut state,
                        );
                        let mnemonic = row.text.split_whitespace().next().unwrap();
                        assert_eq!(
                            mnemonic,
                            format!("add{}", conditions[usize::from(index)]),
                            "{word:04X} slot {slot}"
                        );
                        assert_eq!(row.bytes(), add);
                    }
                    assert_eq!(state, Some(ThumbItState::default()), "{word:04X}");
                }
            }
        }
    }
}

#[test]
fn thumb_blx_aligns_pc_before_exchanging_mode() {
    branch(
        &[0, 0xf0, 0, 0xe8],
        DecodeMode::Thumb,
        0x1002,
        0x1004,
        DecodeMode::Arm,
    );
}

#[test]
fn arm32_pc_wrapping_is_separate_from_64_bit_file_positions() {
    branch(
        &[0, 0, 0, 0xea],
        DecodeMode::Arm,
        0xffff_fffc,
        4,
        DecodeMode::Arm,
    );
    branch(
        &[0, 0xe0],
        DecodeMode::Thumb,
        0xffff_fffe,
        2,
        DecodeMode::Thumb,
    );
    branch(
        &[0, 0xf0, 0, 0xe8],
        DecodeMode::Thumb,
        0xffff_fffc,
        0,
        DecodeMode::Arm,
    );
    let crossing_blx = decode(&[0, 0xf0, 0, 0xe8], DecodeMode::Thumb, 0xffff_fffe);
    assert_eq!(crossing_blx.status, DecodeStatus::Unsupported);
    assert_eq!(crossing_blx.bytes(), &[0, 0xf0, 0, 0xe8]);
    assert_eq!(crossing_blx.direct_branch, None);
    branch(
        &[0x1f, 0xff, 0x2f, 0xe1],
        DecodeMode::Arm,
        0xffff_fffc,
        4,
        DecodeMode::Arm,
    );
    branch(
        &[0x78, 0x47],
        DecodeMode::Thumb,
        0xffff_fffc,
        0,
        DecodeMode::Arm,
    );
    let high = decode(&[0, 0, 0, 0xea], DecodeMode::Arm, 0x1_0000_0000);
    assert_eq!(high.status, DecodeStatus::Decoded);
    assert_eq!(high.direct_branch, None);
    assert!(high.text.contains("out of range"));
}

#[test]
fn strict_arm_mode_rejects_upstream_permissive_panic_fixture() {
    // Independently generated word 0x4120ffd2 asks for a paired r15/r16 operand.
    // yaxpeax-arm's permissive setting panics constructing r16. Reject the
    // register pair before delegating to the backend.
    let decoded = decode(&[0xd2, 0xff, 0x20, 0x41], DecodeMode::Arm, 0);
    assert_eq!(decoded.status, DecodeStatus::InvalidEncoding);
    assert_eq!(decoded.bytes(), &[0xd2, 0xff, 0x20, 0x41]);
    assert!(decoded.direct_branch.is_none());
    assert_eq!(decoded.address_operand, None);
}

#[test]
fn armv6_baseline_decodes_independently_assembled_arm_and_thumb_forms() {
    // LLVM MC 23.1.6, armv6-none-eabi with .arch armv6.
    for (mode, bytes, expected) in [
        (DecodeMode::Arm, &[0x31, 0x0f, 0xbf, 0xe6][..], "rev r0, r1"),
        (
            DecodeMode::Arm,
            &[0x73, 0x20, 0xaf, 0xe6][..],
            "sxtb r2, r3",
        ),
        (
            DecodeMode::Arm,
            &[0x96, 0x47, 0x45, 0xe0][..],
            "umaal r4, r5, r6, r7",
        ),
        (DecodeMode::Thumb, &[0x08, 0xba][..], "rev r0, r1"),
        (DecodeMode::Thumb, &[0x1a, 0xb2][..], "sxth r2, r3"),
        (DecodeMode::Thumb, &[0x70, 0x47][..], "bx lr"),
    ] {
        let row = decode(bytes, mode, 0x200);
        assert_eq!(row.status, DecodeStatus::Decoded);
        assert_eq!(row.bytes(), bytes);
        assert_eq!(row.text, expected);
    }
}

#[test]
fn arm_revision_profiles_distinguish_integer_and_later_instruction_forms() {
    // LLVM MC 23.1.6 using armv6, armv6t2 and armv7a triples. Verify both
    // byte orders, complete consumed spans and the absence of rejected targets.
    for (mode, raw, expected, v6, v6t2) in [
        (
            DecodeMode::Arm,
            &[0x31, 0x0f, 0xbf, 0xe6][..],
            "rev",
            true,
            true,
        ),
        (
            DecodeMode::Arm,
            &[0x96, 0x47, 0x45, 0xe0],
            "umaal",
            true,
            true,
        ),
        (
            DecodeMode::Arm,
            &[0x9f, 0x0f, 0x91, 0xe1],
            "ldrex",
            true,
            true,
        ),
        (
            DecodeMode::Arm,
            &[0x00, 0x00, 0xa0, 0xe1],
            "mov",
            true,
            true,
        ),
        (
            DecodeMode::Arm,
            &[0x34, 0x02, 0x01, 0xe3],
            "movw",
            false,
            true,
        ),
        (
            DecodeMode::Arm,
            &[0x34, 0x02, 0x41, 0xe3],
            "movt",
            false,
            true,
        ),
        (
            DecodeMode::Arm,
            &[0x5f, 0xf0, 0x7f, 0xf5],
            "dmb",
            false,
            false,
        ),
        (DecodeMode::Thumb, &[0x08, 0xba], "rev", true, true),
        (DecodeMode::Thumb, &[0x88, 0x56], "ldrsb", true, true),
        (
            DecodeMode::Thumb,
            &[0x00, 0xf0, 0x00, 0xf8],
            "bl",
            true,
            true,
        ),
        (
            DecodeMode::Thumb,
            &[0x00, 0xf0, 0x00, 0xe8],
            "blx",
            true,
            true,
        ),
        (
            DecodeMode::Thumb,
            &[0x00, 0xf0, 0x00, 0xb8],
            "b.w",
            false,
            true,
        ),
        (
            DecodeMode::Thumb,
            &[0x41, 0xf2, 0x34, 0x20],
            "mov",
            false,
            true,
        ),
        (
            DecodeMode::Thumb,
            &[0xd0, 0xe8, 0x01, 0xf0],
            "tbb",
            false,
            true,
        ),
        // Thumb-2 BL with cleared expansion bits is beyond the Thumb-1 range.
        (
            DecodeMode::Thumb,
            &[0x00, 0xf0, 0x00, 0xd0],
            "bl",
            false,
            true,
        ),
        (DecodeMode::Thumb, &[0x18, 0xbf], "it", false, true),
        (
            DecodeMode::Thumb,
            &[0xbf, 0xf3, 0x5f, 0x8f],
            "dmb",
            false,
            false,
        ),
    ] {
        for (arm_revision, accepted) in [(ArmRevision::V6, v6), (ArmRevision::V6T2, v6t2)] {
            for endian in [Endian::Little, Endian::Big] {
                let mut bytes = raw.to_vec();
                if endian == Endian::Big {
                    for unit in bytes.chunks_exact_mut(mode.alignment()) {
                        unit.reverse();
                    }
                }
                let row = decode_in_profile(
                    &bytes,
                    VirtualAddress::new(0x200),
                    InstructionProfile {
                        mode,
                        hiew_x86: false,
                        cpu: None,
                        arm_revision: Some(arm_revision),
                    },
                    endian,
                )
                .unwrap();
                let length =
                    if mode == DecodeMode::Thumb && arm_revision == ArmRevision::V6 && !accepted {
                        2
                    } else {
                        bytes.len()
                    };
                assert_eq!(
                    row.bytes(),
                    &bytes[..length],
                    "{arm_revision} {expected} {row:?}"
                );
                if accepted {
                    assert_eq!(
                        row.status,
                        DecodeStatus::Decoded,
                        "{arm_revision} {expected} {row:?}"
                    );
                    assert!(
                        row.text.starts_with(expected),
                        "{arm_revision} {expected} {row:?}"
                    );
                } else {
                    assert_eq!(
                        row.status,
                        DecodeStatus::Unsupported,
                        "{arm_revision} {expected} {row:?}"
                    );
                    assert!(
                        row.text.contains("requires ARM") || row.text.contains("Thumb BL"),
                        "{row:?}"
                    );
                    assert_eq!(row.direct_branch, None);
                }
            }
        }
    }
}

#[test]
fn a32_named_hints_preserve_conditions_and_storage_order() {
    // LLVM MC 23.1.6, armv8a-none-eabi, independently expected encodings.
    for (word, want) in [
        (0xe320_f000u32, "nop"),
        (0x1320_f000, "nopne"),
        (0xe320_f001, "yield"),
        (0xe320_f002, "wfe"),
        (0xe320_f003, "wfi"),
        (0xe320_f004, "sev"),
        (0xe320_f005, "sevl"),
    ] {
        for (bytes, order) in [
            (word.to_le_bytes(), Endian::Little),
            (word.to_be_bytes(), Endian::Big),
        ] {
            let row = decode_one(&bytes, VirtualAddress::new(0), DecodeMode::Arm, order).unwrap();
            assert_eq!(row.status, DecodeStatus::Decoded);
            assert_eq!(row.text, want);
            assert_eq!(row.bytes(), bytes);
            assert_eq!(row.direct_branch, None);
        }
    }
    for other in [0xf320_f000u32, 0xe320_f006] {
        let row = decode_one(
            &other.to_le_bytes(),
            VirtualAddress::new(0),
            DecodeMode::Arm,
            Endian::Little,
        )
        .unwrap();
        assert_ne!(row.text, "nop");
    }
}

#[test]
fn armv6_media_preserves_conditions_rotates_and_encoding_boundaries() {
    // LLVM MC 23.1.6, armv6-none-eabi with .arch armv6.
    for (word, expected) in [
        (0x16bf_2fb3_u32, "rev16ne r2, r3"),
        (0xe6ff_4fb5, "revsh r4, r5"),
        (0xe68f_6477, "sxtb16 r6, r7, ror 0x8"),
        (0xe689_887a, "sxtab16 r8, r9, r10, ror 0x10"),
        (0xe6bf_0c71, "sxth r0, r1, ror 0x18"),
        (0xe6b3_2074, "sxtah r2, r3, r4"),
        (0xe6cf_4075, "uxtb16 r4, r5"),
        (0xe6c7_6078, "uxtab16 r6, r7, r8"),
        (0xe6ef_0071, "uxtb r0, r1"),
        (0xe6e3_2074, "uxtab r2, r3, r4"),
        (0xe6ff_0071, "uxth r0, r1"),
        (0xe6f3_2074, "uxtah r2, r3, r4"),
    ] {
        let bytes = word.to_le_bytes();
        let decoded = decode(&bytes, DecodeMode::Arm, 0);
        assert_eq!(decoded.status, DecodeStatus::Decoded, "{word:08x}");
        assert_eq!(decoded.text, expected);
        assert_eq!(decoded.bytes(), &bytes);
        assert_eq!(
            decode(&bytes[..3], DecodeMode::Arm, 0).status,
            DecodeStatus::Truncated
        );
    }

    for word in [0xe6bf_ff31_u32, 0xe6af_207f] {
        let bytes = word.to_le_bytes();
        let decoded = decode(&bytes, DecodeMode::Arm, 0);
        assert_eq!(decoded.status, DecodeStatus::InvalidEncoding);
        assert_eq!(decoded.bytes(), &bytes);
        assert!(decoded.direct_branch.is_none());
    }
}

#[test]
fn armv6_a32_media_and_system_match_the_assembled_fixture() {
    let fixture = include_str!("../../../../tests/fixtures/armv6-a32.tsv");
    let address = VirtualAddress::new(0x200);
    for line in fixture.lines().filter(|line| !line.starts_with('#')) {
        let [hex, source, expected] = line.split('\t').collect::<Vec<_>>().try_into().unwrap();
        assert_eq!(hex.len(), 8);
        let mut bytes = std::array::from_fn::<_, 4, _>(|index| {
            u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).unwrap()
        });
        for endian in [Endian::Little, Endian::Big] {
            if endian == Endian::Big {
                bytes.reverse();
            }
            for arm_revision in [None, Some(ArmRevision::V6), Some(ArmRevision::V6T2)] {
                let profile = InstructionProfile {
                    mode: DecodeMode::Arm,
                    hiew_x86: false,
                    cpu: None,
                    arm_revision,
                };
                let row = decode_in_profile(&bytes, address, profile, endian).unwrap();
                assert_eq!(
                    row.status,
                    DecodeStatus::Decoded,
                    "{source}, {arm_revision:?}, {endian:?}: {}",
                    row.text
                );
                assert_eq!(row.text, expected, "{source}, {hex}");
                assert_eq!(row.bytes(), bytes);
                assert!(row.direct_branch.is_none());
            }
        }
    }
}

#[test]
fn armv6_a32_media_and_system_reject_invalid_operands() {
    for word in [
        0xe6a7_f011_u32, // SSAT destination is PC.
        0xe681_0fbf,     // SEL source is PC.
        0xe611_0f1f,     // SADD16 source is PC.
        0xe740_0211,     // SMLALD destinations are equal.
        0xe750_f2d1,     // SMMLS has no PC accumulator alias.
        0xf100_0040,     // CPS flags without an interrupt effect.
        0xf10c_0000,     // CPS interrupt effect with no selected flags.
        0xf10c_0083,     // CPS mode without the mode-change bit.
        0xf7d0_f00f,     // PLD index is PC.
    ] {
        let bytes = word.to_le_bytes();
        let row = decode(&bytes, DecodeMode::Arm, 0);
        assert_eq!(row.status, DecodeStatus::InvalidEncoding, "{word:08x}");
        assert_eq!(row.bytes(), bytes);
        assert!(row.direct_branch.is_none());
    }
    for word in [
        0xf102_0016_u32, // Optional Monitor mode.
        0xf102_001a,     // Optional Hyp mode.
    ] {
        let bytes = word.to_le_bytes();
        assert_eq!(
            decode(&bytes, DecodeMode::Arm, 0).status,
            DecodeStatus::Decoded
        );
        for arm_revision in [ArmRevision::V6, ArmRevision::V6T2] {
            let profile = InstructionProfile {
                mode: DecodeMode::Arm,
                hiew_x86: false,
                cpu: None,
                arm_revision: Some(arm_revision),
            };
            let row =
                decode_in_profile(&bytes, VirtualAddress::new(0), profile, Endian::Little).unwrap();
            assert_eq!(row.status, DecodeStatus::Unsupported);
            assert_eq!(row.bytes(), bytes);
        }
    }
}

#[test]
fn armv6_a32_later_preloads_and_unconditional_media_remain_distinct() {
    // PLDW and PLI were assembled for armv7a-none-eabi with +mp. The
    // third word uses SADD16's low bits in the unconditional space.
    for word in [0xf590_f000_u32, 0xf4d0_f000, 0xf611_0f12] {
        let bytes = word.to_le_bytes();
        for arm_revision in [ArmRevision::V6, ArmRevision::V6T2] {
            let profile = InstructionProfile {
                mode: DecodeMode::Arm,
                hiew_x86: false,
                cpu: None,
                arm_revision: Some(arm_revision),
            };
            let row =
                decode_in_profile(&bytes, VirtualAddress::new(0), profile, Endian::Little).unwrap();
            assert_ne!(row.status, DecodeStatus::Decoded, "{word:08x} {}", row.text);
            assert_eq!(row.bytes(), bytes);
        }
    }
}

#[test]
fn aarch64_scalar_and_direct_branches_use_current_pc() {
    let nop = decode(&[0x1f, 0x20, 3, 0xd5], DecodeMode::Aarch64, 0);
    assert_eq!(nop.text, "nop");
    assert_eq!(nop.status, DecodeStatus::Decoded);
    branch(
        &[1, 0, 0, 0x14],
        DecodeMode::Aarch64,
        0x1000,
        0x1004,
        DecodeMode::Aarch64,
    );
    branch(
        &[0xff, 0xff, 0xff, 0x97],
        DecodeMode::Aarch64,
        0x1000,
        0x0ffc,
        DecodeMode::Aarch64,
    );
    branch(
        &[0x20, 0, 0, 0x54],
        DecodeMode::Aarch64,
        0x1000,
        0x1004,
        DecodeMode::Aarch64,
    );
    branch(
        &[0x20, 0, 0, 0xb4],
        DecodeMode::Aarch64,
        0x1000,
        0x1004,
        DecodeMode::Aarch64,
    );
    branch(
        &[0x20, 0, 0, 0x36],
        DecodeMode::Aarch64,
        0x1000,
        0x1004,
        DecodeMode::Aarch64,
    );
    let ret = decode(&[0xc0, 3, 0x5f, 0xd6], DecodeMode::Aarch64, 0x1000);
    assert_eq!(ret.text, "ret");
    assert_eq!(ret.direct_branch, None);
}

#[test]
fn aarch64_branch_address_overflow_does_not_wrap_to_file_bytes() {
    let high = decode(&[1, 0, 0, 0x14], DecodeMode::Aarch64, u64::MAX - 3);
    let low = decode(&[0xff, 0xff, 0xff, 0x17], DecodeMode::Aarch64, 0);
    for decoded in [high, low] {
        assert_eq!(decoded.status, DecodeStatus::Decoded);
        assert_eq!(decoded.direct_branch, None);
        assert!(decoded.text.contains("out of range"));
    }
}

#[test]
fn unsupported_instruction_endianness_is_visible() {
    for mode in [
        DecodeMode::X86_16,
        DecodeMode::X86_32,
        DecodeMode::X86_64,
        DecodeMode::Aarch64,
    ] {
        let decoded = decode_one(&[0, 0, 0, 0], VirtualAddress::new(0), mode, Endian::Big).unwrap();
        assert_eq!(decoded.status, DecodeStatus::Unsupported);
        assert_eq!(decoded.length, mode.alignment());
        assert!(decoded.direct_branch.is_none());
        assert!(decoded.text.contains("unsupported"));
    }
}

#[test]
fn arm_and_thumb_big_endian_decode_preserve_stored_bytes_and_pc_semantics() {
    for (mode, bytes, pc, target) in [
        (DecodeMode::Arm, &[0xea, 0, 0, 0][..], 0xffff_fffc, 4),
        (DecodeMode::Thumb, &[0xe0, 0][..], 0xffff_fffe, 2),
    ] {
        let row = decode_one(bytes, VirtualAddress::new(pc), mode, Endian::Big).unwrap();
        assert_eq!(row.status, DecodeStatus::Decoded);
        assert_eq!(row.bytes(), bytes);
        assert_eq!(row.direct_branch.unwrap().address.get(), target);
    }

    // LLD armelfb stores Thumb-32 halfwords in instruction order.
    let wide = [0xf0, 0x4f, 0x01, 0x80];
    let row = decode_one(
        &wide,
        VirtualAddress::new(0),
        DecodeMode::Thumb,
        Endian::Big,
    )
    .unwrap();
    assert_eq!(row.text, "mov.w r1, 0x80");
    assert_eq!(row.bytes(), &wide);
    for (mode, stored) in [
        (DecodeMode::Arm, &[0x11, 0x22, 0x33][..]),
        (DecodeMode::Thumb, &wide[..3]),
    ] {
        let row = decode_one(stored, VirtualAddress::new(0), mode, Endian::Big).unwrap();
        assert_eq!(row.status, DecodeStatus::Truncated);
        assert_eq!(row.bytes(), stored);
    }
}

#[test]
fn instruction_input_and_output_budgets_are_independent() {
    let decoded = decode(&[0x90; 4096], DecodeMode::X86_64, 0);
    assert_eq!(decoded.bytes(), &[0x90]);
    let mut text = TextBuffer::new();
    for _ in 0..300 {
        text.append("é");
    }
    let text = text.finish();
    assert!(text.len() <= MAX_INSTRUCTION_TEXT_BYTES);
    assert!(text.ends_with("..."));
}

#[test]
fn mode_names_round_trip_without_implying_assembly() {
    for mode in [
        DecodeMode::X86_16,
        DecodeMode::X86_32,
        DecodeMode::X86_64,
        DecodeMode::Arm,
        DecodeMode::Thumb,
        DecodeMode::Aarch64,
    ] {
        assert_eq!(mode.to_string().parse(), Ok(mode));
        assert!(!mode.backend().is_empty());
    }
    assert_eq!("arm64".parse(), Ok(DecodeMode::Aarch64));
    assert!("mips".parse::<DecodeMode>().is_err());
}

#[test]
fn bounded_generated_corpus_preserves_progress_and_never_panics() {
    // A deterministic, reproducible malformed-input probe, not exhaustive ISA
    // coverage. Every architecture sees the same generated bytes and EOF tails.
    let modes = [
        DecodeMode::X86_16,
        DecodeMode::X86_32,
        DecodeMode::X86_64,
        DecodeMode::Arm,
        DecodeMode::Thumb,
        DecodeMode::Aarch64,
    ];
    let mut state = 0x600d_5eed_u64;
    for _ in 0..65_536 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let bytes = (state as u32).to_le_bytes();
        for mode in modes {
            assert!(decode_one(&[], VirtualAddress::new(0), mode, Endian::Little).is_none());
            for length in 1..=bytes.len() {
                let decoded = decode(&bytes[..length], mode, 0x1000);
                assert!(decoded.length > 0 && decoded.length <= length);
                assert_eq!(decoded.bytes(), &bytes[..decoded.length]);
                assert!(decoded.text.len() <= MAX_INSTRUCTION_TEXT_BYTES);
            }
        }
    }
}

#[test]
fn hiew_group_opcode_rows_keep_the_observed_modrm_boundary() {
    for row in include_str!("../../../../tests/fixtures/x86-groups-hiew-8.63.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = row.split('\t').collect();
        let [bits, _, offset, encoding, shown, expected] = fields.as_slice() else {
            panic!("malformed fixture row: {row}");
        };
        let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
        let mut bytes = [0x90; 16];
        for (index, value) in bytes.iter_mut().take(encoding.len() / 2).enumerate() {
            *value = u8::from_str_radix(&encoding[index * 2..index * 2 + 2], 16).unwrap();
        }
        let address = VirtualAddress::new(u64::from_str_radix(offset, 16).unwrap());
        let profile = InstructionProfile {
            mode,
            hiew_x86: true,
            cpu: None,
            arm_revision: None,
        };
        let decoded = decode_in_profile(&bytes, address, profile, Endian::Little).unwrap();
        assert_eq!(decoded.bytes(), &bytes[..shown.len() / 2], "{row}");
        if expected.starts_with("#UD") {
            assert_eq!(decoded.status, DecodeStatus::InvalidEncoding, "{row}");
            assert_eq!(decoded.text, *expected, "{row}");
            assert!(decoded.address_operand.is_none(), "{row}");
            assert!(decoded.direct_branch.is_none(), "{row}");
            assert!(!decoded.indirect_branch, "{row}");
        } else {
            assert_eq!(decoded.status, DecodeStatus::Decoded, "{row}");
        }
    }
}

/// Rows of the opcode sweep that hiewbie shows otherwise on purpose. HIEW
/// 8.63 applies the operand-size prefix to a near branch in 64-bit code, which
/// Intel processors ignore, and widens MOVSXD without REX.W and the port
/// registers with it (X86-SDM-3).
fn differs_from_hiew_on_purpose(long: bool, input: &[u8]) -> bool {
    long && matches!(
        input,
        [0x63, ..]
            | [0x66, 0x63 | 0xe8 | 0xe9, ..]
            | [0x66, 0x0f, 0x80..=0x8f, ..]
            | [0x48, 0xe5 | 0xe7 | 0xed | 0xef, ..]
    )
}

#[test]
fn hiew_opcode_sweep_keeps_the_observed_boundaries_and_names() {
    let mut different = Vec::new();
    let mut rows = 0;
    for row in include_str!("../../../../tests/fixtures/x86-opcodes-hiew-8.63.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = row.split('\t').collect();
        let [bits, address, encoding, shown, expected] = fields.as_slice() else {
            panic!("malformed fixture row: {row}");
        };
        let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
        let mut bytes = [0x90; 16];
        for (index, value) in bytes.iter_mut().take(encoding.len() / 2).enumerate() {
            *value = u8::from_str_radix(&encoding[index * 2..index * 2 + 2], 16).unwrap();
        }
        let address = VirtualAddress::new(u64::from_str_radix(address, 16).unwrap());
        let profile = InstructionProfile {
            mode,
            hiew_x86: true,
            cpu: None,
            arm_revision: None,
        };
        let decoded = decode_in_profile(&bytes, address, profile, Endian::Little).unwrap();
        let span: String = decoded
            .bytes()
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect();
        let text = decoded.mask_text(mode, false, None);
        let text = text.split(" ; -^").next().unwrap_or_default();
        rows += 1;
        let same = span == *shown && text == *expected;
        if same == differs_from_hiew_on_purpose(mode == DecodeMode::X86_64, &bytes) {
            different.push(format!("{row}: {span} {text}"));
        }
    }
    assert_eq!(rows, 7639);
    assert!(different.is_empty(), "{}\n{different:#?}", different.len());
}

/// X86-SDM-3: the rows of hiewbie itself for each group that differs from HIEW.
#[test]
fn sixty_four_bit_rows_that_differ_from_hiew_have_these_texts() {
    let profile = InstructionProfile {
        mode: DecodeMode::X86_64,
        hiew_x86: true,
        cpu: None,
        arm_revision: None,
    };
    for (bytes, length, text) in [
        (&[0x63, 0xc1][..], 2, "movsxd eax,ecx"),
        (&[0x63, 0x51, 0x10], 3, "movsxd edx,[rcx][010]"),
        (&[0x66, 0x63, 0xc1], 3, "movsxd ax,cx"),
        (&[0x48, 0x63, 0xc1], 3, "movsxd rax,ecx"),
        (&[0x48, 0xed], 2, "in eax,dx"),
        (&[0x48, 0xef], 2, "out dx,eax"),
        (&[0x48, 0xe5, 0xc1], 3, "in eax,0C1"),
        (&[0x48, 0xe7, 0xc1], 3, "out 0C1,eax"),
        (&[0x66, 0xe8, 0xc1, 0x11, 0x22, 0x33], 6, "call"),
        (&[0x66, 0xe9, 0xc1, 0x11, 0x22, 0x33], 6, "jmp"),
        (&[0x66, 0x0f, 0x84, 0xc1, 0x11, 0x22, 0x33], 7, "jz"),
        (&[0x66, 0x0f, 0x8f, 0xc1, 0x11, 0x22, 0x33], 7, "jg"),
    ] {
        let mut padded = bytes.to_vec();
        padded.resize(16, 0x90);
        let row =
            decode_in_profile(&padded, VirtualAddress::new(0), profile, Endian::Little).unwrap();
        assert_eq!(row.bytes(), &bytes[..length], "{text}");
        let shown = row.mask_text(DecodeMode::X86_64, false, None);
        let shown = shown.split(" ;").next().unwrap();
        if let Some(target) = row.direct_branch {
            assert_eq!(target.address.get(), 0x3322_11c1 + length as u64, "{shown}");
            assert_eq!(shown.split(' ').next(), Some(text));
        } else {
            assert_eq!(shown, text);
        }
    }
}

/// #1453: the search for references continues where the next row of Decode
/// starts.
#[test]
fn aligned_references_continue_behind_an_undefined_opcode() {
    let start = VirtualAddress::new(0);
    let find = |bytes: &[u8], mode, target| {
        let profile = InstructionProfile {
            mode,
            hiew_x86: true,
            cpu: None,
            arm_revision: None,
        };
        let target = VirtualAddress::new(target);
        scan_references(bytes, bytes.len(), start, profile, target, MAPPED, false)
            .1
            .map(|hit| (hit.start, hit.len))
    };
    let mut call = [0x90; 16];
    call[..7].copy_from_slice(&[0x0f, 0x04, 0xe8, 3, 0, 0, 0]);
    let mut shift = [0x90; 14];
    shift[..8].copy_from_slice(&[0x0f, 0xb2, 0xc1, 0xe8, 2, 0, 0, 0]);
    for (mode, length) in [
        (DecodeMode::X86_16, 3),
        (DecodeMode::X86_32, 5),
        (DecodeMode::X86_64, 5),
    ] {
        assert_eq!(find(&call, mode, 5 + length), Some((2, length as usize)));
        // `C1 E8 02` is a shift, and no call starts inside it.
        assert_eq!(find(&shift, mode, 3 + length + 2), None);
    }
    let mut vex = [0x90; 16];
    vex[..8].copy_from_slice(&[0xc5, 0xf8, 0x04, 0xe8, 3, 0, 0, 0]);
    assert_eq!(find(&vex, DecodeMode::X86_64, 0xb), Some((3, 5)));
}

/// #1406: the listing without the HIEW profile has shorter rows and the same
/// marks.
#[test]
fn the_portable_decoder_gives_an_undefined_opcode_the_mark_of_code() {
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        for (bytes, mark) in [
            (&[0x0f, 0x0a][..], "#UD"),
            (&[0xff, 0xff], "#UD"),
            (&[0xf0, 0x90], "#UD(lock)"),
            (&[0xf0, 0x0f, 0x04], "#UD(lock)"),
            (&[0x8d, 0xc1], "#UD(mod)"),
            (&[0x8e, 0xc8], "#UD(reg)"),
        ] {
            let mut padded = bytes.to_vec();
            padded.resize(16, 0x90);
            let address = VirtualAddress::new(0);
            let profile = InstructionProfile {
                mode,
                hiew_x86: true,
                cpu: None,
                arm_revision: None,
            };
            let code = decode_in_profile(&padded, address, profile, Endian::Little).unwrap();
            let portable = decode_one(&padded, address, mode, Endian::Little).unwrap();
            for row in [&code, &portable] {
                assert_eq!(row.text, mark, "{mode} {bytes:x?}");
                assert_eq!(row.status, DecodeStatus::InvalidEncoding);
            }
            assert_eq!(portable.length, 1, "{mode} {bytes:x?}");
        }
    }
}

#[test]
fn hiew_fp_predicate_keeps_the_rip_relative_reference() {
    let bytes = [0xc5, 0xe8, 0xc2, 0x0d, 0x04, 0, 0, 0, 0xff];
    let start = VirtualAddress::new(0x1000);
    let target = VirtualAddress::new(0x100d);
    let profile = InstructionProfile {
        mode: DecodeMode::X86_64,
        hiew_x86: true,
        cpu: None,
        arm_revision: None,
    };
    let row = decode_in_profile(&bytes, start, profile, Endian::Little).unwrap();
    assert_eq!(row.status, DecodeStatus::Decoded);
    assert_eq!(row.bytes(), bytes);
    assert_eq!(row.x86_immediate_bytes, 1);
    assert!(row.text.starts_with("vcmptrue_usps "));
    assert_eq!(row.address_operand, Some(AddressOperand::Memory(target)));
    let (_, hit) = scan_references(&bytes, bytes.len(), start, profile, target, MAPPED, false);
    let hit = hit.unwrap();
    assert_eq!(hit.start, 0);
    assert_eq!(hit.len, bytes.len());
    assert_eq!(hit.kind, crate::ReferenceKind::PcRelative);
}

#[test]
fn hiew_system_group_rejection_leaves_displacement_available_to_aligned_references() {
    let bytes = [0x0f, 0xae, 0x70, 0xeb, 0x01, 0x90, 0xc3];
    let start = VirtualAddress::new(0x1000);
    let target = VirtualAddress::new(0x1006);
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        let profile = InstructionProfile {
            mode,
            hiew_x86: true,
            cpu: None,
            arm_revision: None,
        };
        let row = decode_in_profile(&bytes, start, profile, Endian::Little).unwrap();
        assert_eq!(row.status, DecodeStatus::InvalidEncoding);
        assert_eq!(row.bytes(), &bytes[..3]);
        assert!(row.address_operand.is_none());

        let (_, hit) = scan_references(&bytes, bytes.len(), start, profile, target, MAPPED, false);
        let hit = hit.unwrap();
        assert_eq!(hit.start, 3);
        assert_eq!(hit.len, 2);
        assert_eq!(hit.kind, crate::ReferenceKind::Branch);

        let truncated = [0x0f, 0xae, 0x68];
        let row = decode_in_profile(&truncated, start, profile, Endian::Little).unwrap();
        assert_eq!(row.status, DecodeStatus::Truncated);
        assert_eq!(row.bytes(), truncated);
    }
}

#[test]
fn hiew_3dnow_reserved_selectors_keep_operands_and_reference_boundaries() {
    let bytes = [0x0f, 0x0f, 0xca, 0xeb, 0x03, 0xc0, 0xeb, 0x00, 0xc3];
    let start = VirtualAddress::new(0x1000);
    let target = VirtualAddress::new(0x1008);
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        let profile = InstructionProfile {
            mode,
            hiew_x86: true,
            cpu: None,
            arm_revision: None,
        };
        let row = decode_in_profile(&bytes, start, profile, Endian::Little).unwrap();
        assert_eq!(row.status, DecodeStatus::InvalidEncoding);
        assert_eq!(row.bytes(), &bytes[..4]);
        assert_eq!(row.text, "#3D mm1,mm2");
        assert!(row.direct_branch.is_none());
        assert!(row.address_operand.is_none());

        let locked = [0xf0, 0x0f, 0x0f, 0xca, 0x9e];
        let row = decode_in_profile(&locked, start, profile, Endian::Little).unwrap();
        assert_eq!(row.bytes(), &locked[..3]);
        assert_eq!(row.text, "#UD(lock)");

        for (bytewise, expected) in [(false, 6), (true, 3)] {
            let (_, hit) = scan_references(
                &bytes,
                bytes.len(),
                start,
                profile,
                target,
                MAPPED,
                bytewise,
            );
            let hit = hit.unwrap();
            assert_eq!(hit.start, expected);
            assert_eq!(hit.len, 2);
            assert_eq!(hit.kind, crate::ReferenceKind::Branch);
        }

        let incomplete = decode_in_profile(&bytes[..3], start, profile, Endian::Little).unwrap();
        assert_eq!(incomplete.status, DecodeStatus::Truncated);
        assert_eq!(incomplete.bytes(), &bytes[..3]);

        let portable = decode_one(&bytes, start, mode, Endian::Little).unwrap();
        assert_eq!(portable.status, DecodeStatus::InvalidEncoding);
        assert_eq!(portable.bytes(), &bytes[..1]);
    }
}

#[test]
fn x87_wait_keeps_the_complete_reference_span_in_the_hiew_profile() {
    let profile = InstructionProfile {
        mode: DecodeMode::X86_64,
        hiew_x86: true,
        cpu: None,
        arm_revision: None,
    };
    let address = VirtualAddress::new(0x1000);
    let target = VirtualAddress::new(0x1007);
    let bytes = [0x9b, 0xd9, 0x3d, 0, 0, 0, 0];
    let decoded = decode_in_profile(&bytes, address, profile, Endian::Little).unwrap();
    assert_eq!(decoded.status, DecodeStatus::Decoded);
    assert_eq!(decoded.bytes(), &bytes);
    assert!(decoded.text.starts_with("fstcw "), "{}", decoded.text);
    assert_eq!(
        decoded.address_operand,
        Some(AddressOperand::Memory(target))
    );

    for length in 1..bytes.len() {
        let incomplete =
            decode_in_profile(&bytes[..length], address, profile, Endian::Little).unwrap();
        assert_eq!(incomplete.status, DecodeStatus::Decoded);
        assert_eq!(incomplete.bytes(), &[0x9b]);
        assert_eq!(incomplete.text, "fwait");
    }

    let portable = InstructionProfile {
        hiew_x86: false,
        ..profile
    };
    let standalone = decode_in_profile(&bytes, address, portable, Endian::Little).unwrap();
    assert_eq!(standalone.bytes(), &[0x9b]);
    assert_eq!(standalone.text, "fwait");
    for (profile, start) in [(profile, 0), (portable, 1)] {
        let (next, found) =
            scan_references(&bytes, bytes.len(), address, profile, target, MAPPED, false);
        assert_eq!(next, bytes.len());
        let hit = found.unwrap();
        assert_eq!((hit.start, hit.len), (start, bytes.len() - start));
    }
}

#[test]
fn x87_rejection_leaves_displacement_bytes_for_aligned_reference_scan() {
    let profile = InstructionProfile {
        mode: DecodeMode::X86_32,
        hiew_x86: true,
        cpu: None,
        arm_revision: None,
    };
    let address = VirtualAddress::new(0x1000);
    let target = VirtualAddress::new(0x1009);
    let mut bytes = [0xd9, 0x8d, 0xe8, 0x02, 0, 0, 0, 0x90, 0x90, 0xc3];
    let rejected = decode_in_profile(&bytes, address, profile, Endian::Little).unwrap();
    assert_eq!(rejected.status, DecodeStatus::InvalidEncoding);
    assert_eq!(rejected.bytes(), &bytes[..2]);
    assert_eq!(rejected.text, "#UD");
    assert!(rejected.address_operand.is_none());
    assert!(rejected.direct_branch.is_none());

    let (next, found) =
        scan_references(&bytes, bytes.len(), address, profile, target, MAPPED, false);
    assert_eq!(next, 7);
    let hit = found.unwrap();
    assert_eq!((hit.start, hit.len), (2, 5));

    bytes[1] = 0x85; // The adjacent FLD selector consumes the full displacement.
    let decoded = decode_in_profile(&bytes, address, profile, Endian::Little).unwrap();
    assert_eq!(decoded.status, DecodeStatus::Decoded);
    assert_eq!(decoded.bytes(), &bytes[..6]);
    let shortened = decode_in_profile(&bytes[..5], address, profile, Endian::Little).unwrap();
    assert_eq!(shortened.status, DecodeStatus::Truncated);
    assert_eq!(shortened.bytes(), &bytes[..5]);
    let (next, found) =
        scan_references(&bytes, bytes.len(), address, profile, target, MAPPED, false);
    assert_eq!(next, bytes.len());
    assert!(found.is_none());
}

#[test]
fn aligned_reference_scan_uses_the_group_rejection_boundary() {
    let profile = InstructionProfile {
        mode: DecodeMode::X86_32,
        hiew_x86: true,
        cpu: None,
        arm_revision: None,
    };
    let bytes = [0xfe, 0xf3, 0xeb, 0x02, 0x90, 0x90, 0xc3];
    let address = VirtualAddress::new(0);
    let target = VirtualAddress::new(6);
    let (next, found) = scan_references(
        &bytes,
        bytes.len(),
        address,
        profile,
        target,
        Branches,
        false,
    );
    assert_eq!(next, 4);
    let hit = found.unwrap();
    assert_eq!((hit.start, hit.len), (2, 2));
}

#[test]
fn hiew_group_nine_keeps_branch_and_rip_relative_reference_positions() {
    let address = VirtualAddress::new(0x1000);
    let profile = InstructionProfile {
        mode: DecodeMode::X86_64,
        hiew_x86: true,
        cpu: None,
        arm_revision: None,
    };
    let branch = [0x0f, 0xc7, 0xeb, 0x02, 0x90, 0x90, 0xc3];
    let target = VirtualAddress::new(0x1006);
    let (next, found) = scan_references(
        &branch,
        branch.len(),
        address,
        profile,
        target,
        MAPPED,
        false,
    );
    assert_eq!(next, 4);
    let hit = found.unwrap();
    assert_eq!(
        (hit.start, hit.len, hit.kind),
        (2, 2, crate::ReferenceKind::Branch)
    );

    let memory = [0xf3, 0x66, 0x0f, 0xc7, 0x3d, 0x20, 0, 0, 0];
    let target = VirtualAddress::new(0x1029);
    let decoded = decode_in_profile(&memory, address, profile, Endian::Little).unwrap();
    assert_eq!(decoded.status, DecodeStatus::Decoded);
    assert_eq!(decoded.bytes(), memory);
    assert_eq!(
        decoded.address_operand,
        Some(AddressOperand::Memory(target))
    );
    let (next, found) = scan_references(
        &memory,
        memory.len(),
        address,
        profile,
        target,
        MAPPED,
        false,
    );
    assert_eq!(next, memory.len());
    let hit = found.unwrap();
    assert_eq!(
        (hit.start, hit.len, hit.kind),
        (0, memory.len(), crate::ReferenceKind::PcRelative)
    );

    let fs = [0xf3, 0x66, 0x64, 0x0f, 0xc7, 0x3d, 0x20, 0, 0, 0];
    let target = VirtualAddress::new(0x102a);
    let decoded = decode_in_profile(&fs, address, profile, Endian::Little).unwrap();
    assert_eq!(decoded.status, DecodeStatus::Decoded);
    assert_eq!(decoded.bytes(), fs);
    assert_eq!(decoded.address_operand, None);
    assert_eq!(
        scan_references(&fs, fs.len(), address, profile, target, MAPPED, false),
        (fs.len(), None)
    );
}

#[test]
fn mapped_hiew_avx_store_keeps_the_rip_relative_reference() {
    let bytes = [0xc4, 0xe2, 0x65, 0x2f, 0x15, 0x17, 0, 0, 0];
    let profile = InstructionProfile {
        mode: DecodeMode::X86_64,
        hiew_x86: true,
        cpu: None,
        arm_revision: None,
    };
    let (next, found) = scan_references(
        &bytes,
        bytes.len(),
        VirtualAddress::new(0x1000),
        profile,
        VirtualAddress::new(0x1020),
        MAPPED,
        false,
    );
    assert_eq!(next, bytes.len());
    let hit = found.unwrap();
    assert_eq!(
        (hit.start, hit.len, hit.kind),
        (0, bytes.len(), crate::ReferenceKind::PcRelative)
    );
}

#[test]
fn aligned_reference_scan_uses_the_sha_rejection_boundary_in_each_x86_mode() {
    let address = VirtualAddress::new(0);
    let target = VirtualAddress::new(7);
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        let profile = InstructionProfile {
            mode,
            hiew_x86: true,
            cpu: None,
            arm_revision: None,
        };
        for opcode in [[0x0f, 0x38, 0xc9], [0x0f, 0x3a, 0xcc]] {
            let bytes = [opcode[0], opcode[1], opcode[2], 0xeb, 2, 0x90, 0x90, 0xc3];
            let (next, found) = scan_references(
                &bytes,
                bytes.len(),
                address,
                profile,
                target,
                Branches,
                false,
            );
            let hit = found.unwrap();
            assert_eq!(next, 5);
            assert_eq!((hit.start, hit.len), (3, 2));

            let portable = InstructionProfile {
                hiew_x86: false,
                ..profile
            };
            let (_, found) = scan_references(
                &bytes,
                bytes.len(),
                address,
                portable,
                target,
                Branches,
                false,
            );
            assert!(found.is_none());
        }
    }
}

#[test]
fn aligned_reference_scan_uses_the_extension_rejection_boundary() {
    let profile = InstructionProfile {
        mode: DecodeMode::X86_32,
        hiew_x86: true,
        cpu: None,
        arm_revision: None,
    };
    for bytes in [
        // HIEW stops before the rejected AVX2 ModR/M byte.
        [0xc4, 0xe2, 0x75, 0x36, 0xeb, 0x02, 0x90, 0x90, 0xc3],
        // HIEW consumes CLWB's ModR/M and leaves the displacement.
        [0x66, 0x0f, 0xae, 0xb0, 0xeb, 0x02, 0x90, 0x90, 0xc3],
    ] {
        let address = VirtualAddress::new(0);
        let target = VirtualAddress::new(8);
        let decoded = decode_in_profile(&bytes, address, profile, Endian::Little).unwrap();
        assert_eq!(decoded.status, DecodeStatus::InvalidEncoding);
        assert_eq!(decoded.bytes(), &bytes[..4]);
        assert_eq!(decoded.direct_branch, None);
        assert_eq!(decoded.address_operand, None);

        let (next, found) =
            scan_references(&bytes, bytes.len(), address, profile, target, MAPPED, false);
        assert_eq!(next, 6);
        let hit = found.unwrap();
        assert_eq!((hit.start, hit.len), (4, 2));
        let (_, portable) = scan_references(
            &bytes,
            bytes.len(),
            address,
            InstructionProfile {
                hiew_x86: false,
                ..profile
            },
            target,
            MAPPED,
            false,
        );
        assert!(portable.is_none());
    }
}

#[test]
fn cpu_catalog_x87_register_fields_and_reserved_profiles() {
    // All nine reserved ranges in 253669-087 section 24.18.9.
    for (escape, base, entry, mnemonic, comment) in [
        (0xdc, 0xd0, "X87-COM", "fcom", "Intel reserved alias"),
        (0xdc, 0xd8, "X87-COMP", "fcomp", "Intel reserved alias"),
        (0xdd, 0xc8, "X87-XCH", "fxch", "Intel reserved alias"),
        (0xde, 0xd0, "X87-COMP", "fcomp", "Intel reserved alias"),
        (0xdf, 0xd0, "X87-STP", "fstp", "Intel reserved alias"),
        (0xdf, 0xc8, "X87-XCH", "fxch", "Intel reserved alias"),
        (0xdf, 0xd8, "X87-STP", "fstp", "Intel reserved alias"),
        (0xd9, 0xd8, "X87-NCE", "fstpnce", "no stack underflow"),
        (0xdf, 0xc0, "X87-FREE", "ffreep", "Intel free + pop"),
    ] {
        for i in 0..8 {
            let bytes = [escape, base + i, 0xeb, 0x00, 0xc3];
            for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
                for hiew_x86 in [false, true] {
                    let profile = InstructionProfile {
                        mode,
                        hiew_x86,
                        cpu: None,
                        arm_revision: None,
                    };
                    let address = VirtualAddress::new(0x1000);
                    let baseline =
                        decode_in_profile(&bytes, address, profile, Endian::Little).unwrap();
                    assert!(baseline.cpu_note.is_none());
                    assert_eq!(baseline.bytes(), &bytes[..2]);
                    for cpu in [
                        CpuProfile::IntelX87,
                        CpuProfile::Intel90672,
                        CpuProfile::AmdX87,
                        CpuProfile::AMD_PICKER,
                        "amd-830f10".parse().unwrap(),
                        CpuProfile::X86Strict,
                    ] {
                        let profile = InstructionProfile {
                            cpu: Some(cpu),
                            ..profile
                        };
                        let row =
                            decode_in_profile(&bytes, address, profile, Endian::Little).unwrap();
                        let amd = matches!(cpu, CpuProfile::AmdX87 | CpuProfile::Amd(_));
                        assert_eq!(row.bytes(), baseline.bytes());
                        assert_eq!(row.length, 2);
                        assert_eq!(row.address, address);
                        assert!(row.direct_branch.is_none() && row.address_operand.is_none());
                        assert!(row.x86_far_branch.is_none() && !row.indirect_branch);
                        let note = row.cpu_note.unwrap();
                        assert_eq!(note.entry, if amd { "AMD-X87" } else { entry });
                        if amd {
                            // 24594 Table A-15 marks all 72 cells reserved.
                            assert_eq!(row.status, DecodeStatus::Unknown);
                            assert_eq!(row.text, format!("db 0x{escape:02x}, 0x{:02x}", base + i));
                            assert_eq!(note.comment, "AMD reserved x87");
                        } else if cpu == CpuProfile::IntelX87 {
                            assert_eq!(row.status, DecodeStatus::Decoded);
                            assert_eq!(row.text, format!("{mnemonic} st({i})"));
                            assert_eq!(note.comment, comment);
                        } else {
                            assert_eq!(row.status, DecodeStatus::Unknown);
                            assert_eq!(row.text, format!("db 0x{escape:02x}, 0x{:02x}", base + i));
                            assert_eq!(note.comment, "reserved x87");
                        }
                        let (next, hit) = scan_references(
                            &bytes,
                            bytes.len(),
                            address,
                            profile,
                            VirtualAddress::new(0x1004),
                            MAPPED,
                            false,
                        );
                        let hit = hit.unwrap();
                        assert_eq!((next, hit.start, hit.len), (4, 2, 2));
                    }
                }
            }
        }
    }
}

#[test]
fn cpu_catalog_preserves_recovery_and_never_matches_an_immediate_suffix() {
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        for hiew_x86 in [false, true] {
            let profile = InstructionProfile {
                mode,
                hiew_x86,
                cpu: None,
                arm_revision: None,
            };
            let address = VirtualAddress::new(0);
            for selected in [
                CpuProfile::IntelX87,
                CpuProfile::AmdX87,
                CpuProfile::AMD_PICKER,
            ] {
                let cpu = InstructionProfile {
                    cpu: Some(selected),
                    ..profile
                };
                for bytes in [
                    &[0xdf][..],
                    &[0x66, 0xdf],
                    &[0xd9, 0xd7],
                    &[0xd9, 0xe0],
                    &[0xdd, 0xc7],
                    &[0xdf, 0xe0],
                    &[0xd8, 0xd0],
                    &[0xd9, 0xc9],
                    &[0xdd, 0xdf],
                    &[0xf0, 0xdf, 0xc1],
                    &[0xc2, 0xdf, 0xc1],
                    &[0xd0, 0xc8],
                ] {
                    let plain = decode_in_profile(bytes, address, profile, Endian::Little).unwrap();
                    let qualified = decode_in_profile(bytes, address, cpu, Endian::Little).unwrap();
                    assert_eq!(qualified, plain, "{mode} {bytes:x?}");
                }
                let prefixed = [0x66, 0xdf, 0xc1, 0x90];
                let row = decode_in_profile(&prefixed, address, cpu, Endian::Little).unwrap();
                assert_eq!(row.bytes(), &prefixed[..3]);
                assert_eq!(row.status, DecodeStatus::Unknown);
                assert_eq!(row.cpu_note.unwrap().comment, "unverified prefix");
                assert!(row.direct_branch.is_none() && row.address_operand.is_none());
                // 48 is a REX prefix only in long mode, otherwise a separate DEC.
                let rex = [0x48, 0xdf, 0xc3];
                let row = decode_in_profile(&rex, address, cpu, Endian::Little).unwrap();
                if mode == DecodeMode::X86_64 {
                    assert_eq!(row.bytes(), &rex);
                    assert_eq!(row.status, DecodeStatus::Unknown);
                    assert_eq!(row.cpu_note.unwrap().comment, "unverified prefix");
                } else {
                    assert_eq!(row.bytes(), &rex[..1]);
                    assert!(row.cpu_note.is_none());
                }
                let big = decode_in_profile(&prefixed, address, cpu, Endian::Big).unwrap();
                assert_eq!(big.status, DecodeStatus::Unsupported);
                assert_eq!(big.bytes(), &[0x66]);
                assert!(big.cpu_note.is_none());
            }
        }
    }
}

#[test]
fn cpu_catalog_amd_1049_marks_register_fcmov_only_for_listed_signatures() {
    let address = VirtualAddress::new(0x2000);
    let affected = ["amd-800f11", "amd-800f12", "amd-800f82", "amd-f17-m08-s2"];
    // Rome-B0 is documented as unaffected. The others are not in 55449.
    let unaffected = [
        "amd-830f10",
        "amd-800f10",
        "amd-800f13",
        "amd-800f81",
        "amd-810f12",
        "amd-a00f12",
        "amd-x87",
        "intel-x87",
        "intel-90672",
        "x86-strict",
    ];
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        for hiew_x86 in [false, true] {
            let profile = InstructionProfile {
                mode,
                hiew_x86,
                cpu: None,
                arm_revision: None,
            };
            let mut cases: Vec<(Vec<u8>, bool)> = Vec::new();
            for escape in [0xda_u8, 0xdb] {
                for modrm in 0xc0_u8..=0xdf {
                    cases.push((vec![escape, modrm, 0xeb, 0x00], true));
                }
                // Neighbors: FUCOMPP, FCOMI and FUCOMI, FNCLEX, memory forms.
                for modrm in [0xe0_u8, 0xe9, 0xe8, 0xf0, 0xbf, 0x01] {
                    cases.push((vec![escape, modrm, 0xeb, 0x00, 0x00, 0x00], false));
                }
                // A prefixed register form, a short final byte and a data immediate.
                cases.push((vec![0x66, escape, 0xc1, 0x90], false));
                cases.push((vec![escape], false));
                cases.push((vec![0xb8, escape, 0xc1, 0x90, 0x90], false));
            }
            for (bytes, applies) in cases {
                let plain = decode_in_profile(&bytes, address, profile, Endian::Little).unwrap();
                for (names, expected) in [(&affected[..], applies), (&unaffected[..], false)] {
                    for name in names {
                        let cpu: CpuProfile = name.parse().unwrap();
                        let mut row = decode_in_profile(
                            &bytes,
                            address,
                            InstructionProfile {
                                cpu: Some(cpu),
                                ..profile
                            },
                            Endian::Little,
                        )
                        .unwrap();
                        let note = row.cpu_note.take();
                        assert_eq!(
                            note,
                            expected.then_some(CpuNote {
                                entry: "AMD-1049",
                                comment: "FCOMI/FCMOV risk",
                            }),
                            "{mode} {name} {bytes:x?}"
                        );
                        if note.is_some() || plain.cpu_note.is_none() {
                            // The note never changes the row or its boundary.
                            assert_eq!(row, plain, "{mode} {name} {bytes:x?}");
                        }
                    }
                }
                if applies {
                    assert_eq!(plain.length, 2);
                    assert!(plain.text.starts_with("fcmov"), "{}", plain.text);
                }
            }
        }
    }
}

#[test]
fn cpu_catalog_adl001_needs_a_complete_environment_store_and_16_bit_context() {
    let address = VirtualAddress::new(0x100);
    for mode in [DecodeMode::X86_16, DecodeMode::X86_32, DecodeMode::X86_64] {
        for hiew_x86 in [false, true] {
            let profile = InstructionProfile {
                mode,
                hiew_x86,
                cpu: None,
                arm_revision: None,
            };
            for (bytes, applies) in [
                (&[0xd9, 0x30][..], true),
                (&[0xdd, 0x30], true),
                (&[0x9b, 0xd9, 0x30], hiew_x86),
                (&[0x9b, 0xdd, 0x30], hiew_x86),
                (&[0x66, 0xdd, 0x76, 0x10], true),
                (&[0x67, 0xdd, 0x34, 0x8b], true),
                (&[0x67, 0xdd, 0x34], false),
                (&[0x67, 0xd9, 0x35, 0x78, 0x56, 0x34], false),
                (&[0x2e, 0xd9, 0x36, 0x34, 0x12], true),
                (&[0xd9, 0x36, 0x34], false),
                (&[0xdd], false),
                (&[0xd9, 0x38], false),
                (&[0xdd, 0x20], false),
                (&[0xd9, 0xf0], false),
                (&[0xc2, 0xdd, 0x30], false),
                (&[0x9b, 0xd9], false),
                (&[0xf3, 0xd9, 0x30], false),
            ] {
                let plain = decode_in_profile(bytes, address, profile, Endian::Little).unwrap();
                for cpu in [
                    CpuProfile::Intel90672,
                    CpuProfile::IntelX87,
                    CpuProfile::X86Strict,
                ] {
                    let mut row = decode_in_profile(
                        bytes,
                        address,
                        InstructionProfile {
                            cpu: Some(cpu),
                            ..profile
                        },
                        Endian::Little,
                    )
                    .unwrap();
                    let expected =
                        (applies && mode == DecodeMode::X86_16 && cpu == CpuProfile::Intel90672)
                            .then_some(CpuNote {
                                entry: "ADL001",
                                comment: "real/v86 FDP risk",
                            });
                    assert_eq!(row.cpu_note.take(), expected, "{mode} {cpu} {bytes:x?}");
                    assert_eq!(row, plain);
                }
            }
        }
    }
}

fn arm_profile(
    mode: DecodeMode,
    cpu: &str,
    arm_revision: Option<ArmRevision>,
) -> InstructionProfile {
    InstructionProfile {
        mode,
        hiew_x86: false,
        cpu: Some(cpu.parse().unwrap()),
        arm_revision,
    }
}

/// A note may only add a comment; every other field stays the backend's.
fn without_note(mut row: DecodedInstruction) -> DecodedInstruction {
    row.cpu_note = None;
    row
}

#[test]
fn cpu_catalog_a9_751480_marks_conditional_ldrex_in_both_word_orders() {
    let address = VirtualAddress::new(0x8000);
    let affected = [
        "cortex-a9-r0p0",
        "cortex-a9-r1p2",
        "cortex-a9-r2p0",
        "cortex-a9-r2p1",
    ];
    let unaffected = ["cortex-a9-r3p0", "cortex-a9-r4p1"];
    let cases: [(u32, bool); 9] = [
        (0x0191_0f9f, true),  // ldrexeq r0, [r1]
        (0xc19c_cf9f, true),  // ldrexgt r12, [r12]
        (0xe191_0f9f, false), // unconditional
        (0x11d1_0f9f, false), // ldrexbne: 751480 names LDREX only
        (0x01f1_0f9f, false), // ldrexheq
        (0x01b1_0f9f, false), // ldrexdeq
        (0x0181_0f92, false), // strexeq
        (0x0191_0f9e, false), // reserved low bits
        (0x0320_f001, false), // yieldeq
    ];
    for endian in [Endian::Little, Endian::Big] {
        for (word, ldrex_cc) in cases {
            let bytes = match endian {
                Endian::Little => word.to_le_bytes(),
                Endian::Big => word.to_be_bytes(),
            };
            let plain = decode_in_profile(
                &bytes,
                address,
                InstructionProfile {
                    mode: DecodeMode::Arm,
                    hiew_x86: false,
                    cpu: None,
                    arm_revision: None,
                },
                endian,
            )
            .unwrap();
            for cpu in affected.iter().chain(&unaffected) {
                let row = decode_in_profile(
                    &bytes,
                    address,
                    arm_profile(DecodeMode::Arm, cpu, None),
                    endian,
                )
                .unwrap();
                let noted = ldrex_cc && affected.contains(cpu);
                assert_eq!(
                    row.cpu_note.map(|note| note.entry),
                    noted.then_some("A9-751480"),
                    "{word:08X} {endian:?} {cpu}"
                );
                if noted {
                    assert!(row.display_text().ends_with(" ; LDREXcc monitor risk"));
                }
                assert_eq!(without_note(row), plain, "{word:08X} {cpu}");
            }
        }
    }
    // A short final word keeps its raw bytes and gets no note.
    let short = decode_in_profile(
        &[0x9f, 0x0f, 0x91],
        address,
        arm_profile(DecodeMode::Arm, "cortex-a9-r2p0", None),
        Endian::Little,
    )
    .unwrap();
    assert_eq!(short.status, DecodeStatus::Truncated);
    assert_eq!(short.bytes(), &[0x9f, 0x0f, 0x91]);
    assert!(short.cpu_note.is_none());
}

#[test]
fn cpu_catalog_a9_751480_needs_a_known_thumb_it_condition() {
    let address = VirtualAddress::new(0x9000);
    let halfwords = |values: &[u16], endian: Endian| -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| match endian {
                Endian::Little => value.to_le_bytes(),
                Endian::Big => value.to_be_bytes(),
            })
            .collect()
    };
    for endian in [Endian::Little, Endian::Big] {
        let ldrex = halfwords(&[0xe851, 0x0f00], endian);
        for (it, expected) in [
            (0xbf08_u16, Some("ldrexeq r0, [r1]")), // IT EQ
            (0xbf18, Some("ldrexne r0, [r1]")),     // IT NE
            (0xbfe8, None),                         // IT AL is unconditional
        ] {
            for (cpu, affected) in [("cortex-a9-r2p0", true), ("cortex-a9-r3p0", false)] {
                let profile: CpuProfile = cpu.parse().unwrap();
                let mut state = Some(ThumbItState::default());
                let block = decode_thumb_with_it(
                    &halfwords(&[it], endian),
                    address,
                    endian,
                    None,
                    Some(profile),
                    &mut state,
                );
                assert_eq!(block.status, DecodeStatus::Decoded);
                assert!(block.cpu_note.is_none());
                let row = decode_thumb_with_it(
                    &ldrex,
                    VirtualAddress::new(address.get() + 2),
                    endian,
                    None,
                    Some(profile),
                    &mut state,
                );
                assert_eq!(row.bytes(), ldrex, "{it:04X} {endian:?}");
                if let Some(text) = expected {
                    assert_eq!(row.text, text);
                }
                let noted = affected && expected.is_some();
                assert_eq!(
                    row.cpu_note.map(|note| note.entry),
                    noted.then_some("A9-751480"),
                    "{it:04X} {endian:?} {cpu}"
                );
                // The block has ended, so the next LDREX is unconditional.
                let after = decode_thumb_with_it(
                    &ldrex,
                    VirtualAddress::new(address.get() + 6),
                    endian,
                    None,
                    Some(profile),
                    &mut state,
                );
                assert_eq!(after.text, "ldrex r0, [r1]");
                assert!(after.cpu_note.is_none());
            }
        }
        // Without IT context the row is not known to be conditional.
        let profile = arm_profile(DecodeMode::Thumb, "cortex-a9-r2p0", None);
        let standalone = decode_in_profile(&ldrex, address, profile, endian).unwrap();
        assert_eq!(standalone.text, "ldrex r0, [r1]");
        assert!(standalone.cpu_note.is_none());
        let mut unknown = None;
        let row = decode_thumb_with_it(&ldrex, address, endian, None, profile.cpu, &mut unknown);
        assert!(row.cpu_note.is_none());
        // A detached second halfword and a truncated wide instruction
        // keep their own width and raw bytes.
        let detached = decode_in_profile(&ldrex[2..], address, profile, endian).unwrap();
        assert_eq!(detached.length, 2);
        assert!(detached.cpu_note.is_none());
        let truncated = decode_in_profile(&ldrex[..2], address, profile, endian).unwrap();
        assert_eq!(truncated.status, DecodeStatus::Truncated);
        assert_eq!(truncated.bytes(), &ldrex[..2]);
        assert!(truncated.cpu_note.is_none());
    }
}

#[test]
fn armv6t2_executes_allocated_a32_and_thumb_hints_as_nop() {
    let address = VirtualAddress::new(0x1000);
    // YIELD, WFE, WFI, SEV and DBG #1, A32 then Thumb.
    let a32 = [
        0xe320_f001_u32,
        0xe320_f002,
        0xe320_f003,
        0xe320_f004,
        0xe320_f0f1,
    ];
    let thumb = [0xbf10_u16, 0xbf20, 0xbf30, 0xbf40];
    for endian in [Endian::Little, Endian::Big] {
        for word in a32 {
            let bytes = match endian {
                Endian::Little => word.to_le_bytes(),
                Endian::Big => word.to_be_bytes(),
            };
            let decode = |revision| {
                decode_in_profile(
                    &bytes,
                    address,
                    InstructionProfile {
                        mode: DecodeMode::Arm,
                        hiew_x86: false,
                        cpu: None,
                        arm_revision: revision,
                    },
                    endian,
                )
                .unwrap()
            };
            assert_eq!(decode(Some(ArmRevision::V6T2)).text, "nop", "{word:08X}");
            assert_ne!(decode(None).text, "nop", "{word:08X}");
            // ARMv6 has no hints here. The word is an MSR that writes no field.
            let value = word & 0xff;
            assert_eq!(
                decode(Some(ArmRevision::V6)).text,
                format!("msr cpsr, 0x{value:x}")
            );
        }
        let conditional = match endian {
            Endian::Little => 0x0320_f001_u32.to_le_bytes(),
            Endian::Big => 0x0320_f001_u32.to_be_bytes(),
        };
        let row = decode_in_profile(
            &conditional,
            address,
            InstructionProfile {
                mode: DecodeMode::Arm,
                hiew_x86: false,
                cpu: None,
                arm_revision: Some(ArmRevision::V6T2),
            },
            endian,
        )
        .unwrap();
        assert_eq!(row.text, "nopeq");
        for halfword in thumb {
            let bytes = match endian {
                Endian::Little => halfword.to_le_bytes(),
                Endian::Big => halfword.to_be_bytes(),
            };
            let row = decode_in_profile(
                &bytes,
                address,
                InstructionProfile {
                    mode: DecodeMode::Thumb,
                    hiew_x86: false,
                    cpu: None,
                    arm_revision: Some(ArmRevision::V6T2),
                },
                endian,
            )
            .unwrap();
            assert_eq!(row.text, "nop", "{halfword:04X}");
        }
    }
}

#[test]
fn cpu_catalog_a64_hint_notes_follow_the_core_extensions() {
    let address = VirtualAddress::new(0x4_0000);
    let pauth = [7_u32, 8, 10, 12, 14, 24, 25, 26, 27, 28, 29, 30, 31];
    let bti = [32_u32, 34, 36, 38];
    for imm in 0_u32..=127 {
        let word = 0xd503_201f | (imm << 5);
        let bytes = word.to_le_bytes();
        let plain = decode_in_profile(
            &bytes,
            address,
            InstructionProfile {
                mode: DecodeMode::Aarch64,
                hiew_x86: false,
                cpu: None,
                arm_revision: None,
            },
            Endian::Little,
        )
        .unwrap();
        for cpu in ["cortex-a53-r0p0", "cortex-a53-r0p4", "cortex-a53-r1p0"] {
            let row = decode_in_profile(
                &bytes,
                address,
                arm_profile(DecodeMode::Aarch64, cpu, None),
                Endian::Little,
            )
            .unwrap();
            let expected = if pauth.contains(&imm) {
                Some(("A64-PAUTH-HINT", "NOP without PAuth"))
            } else if bti.contains(&imm) {
                Some(("A64-BTI-HINT", "NOP without BTI"))
            } else {
                None
            };
            assert_eq!(
                row.cpu_note.map(|note| (note.entry, note.comment)),
                expected,
                "hint #{imm} {cpu}"
            );
            assert_eq!(without_note(row), plain, "hint #{imm}");
        }
        // The Cortex-A710 implements PAuth and BTI; only TSB CSYNC is noted.
        for cpu in ["cortex-a710-r0p0", "cortex-a710-r1p0", "cortex-a710-r2p0"] {
            let row = decode_in_profile(
                &bytes,
                address,
                arm_profile(DecodeMode::Aarch64, cpu, None),
                Endian::Little,
            )
            .unwrap();
            assert_eq!(
                row.cpu_note.map(|note| note.entry),
                (imm == 18).then_some("A710-2054223"),
                "hint #{imm} {cpu}"
            );
        }
        for cpu in ["cortex-a710-r2p1", "cortex-a710-r0p1", "cortex-a9-r2p0"] {
            let row = decode_in_profile(
                &bytes,
                address,
                arm_profile(DecodeMode::Aarch64, cpu, None),
                Endian::Little,
            )
            .unwrap();
            assert!(row.cpu_note.is_none(), "hint #{imm} {cpu}");
        }
    }
    let tsb = decode_in_profile(
        &0xd503_225f_u32.to_le_bytes(),
        address,
        arm_profile(DecodeMode::Aarch64, "cortex-a710-r2p0", None),
        Endian::Little,
    )
    .unwrap();
    assert_eq!(tsb.display_text(), "tsb csync ; TSB trace risk");
    let paciasp = decode_in_profile(
        &0xd503_233f_u32.to_le_bytes(),
        address,
        arm_profile(DecodeMode::Aarch64, "cortex-a53-r0p4", None),
        Endian::Little,
    )
    .unwrap();
    assert_eq!(paciasp.display_text(), "paciasp ; NOP without PAuth");
}

#[test]
fn cpu_catalog_a53_843419_marks_adrp_in_the_last_two_page_words() {
    // ADRP x1, ADRP x16 with an immediate, and ADR x0 as a neighbor.
    let words = [
        (0x9000_0001_u32, true),
        (0xb000_0010, true),
        (0x1000_0000, false),
    ];
    for page in [0_u64, 0x1000, 0x1_4000_1000, 0xffff_ffff_ffff_e000] {
        for offset in (0xfe0_u64..0x1000).step_by(4) {
            let address = VirtualAddress::new(page + offset);
            for (word, adrp) in words {
                let bytes = word.to_le_bytes();
                let plain = decode_in_profile(
                    &bytes,
                    address,
                    InstructionProfile {
                        mode: DecodeMode::Aarch64,
                        hiew_x86: false,
                        cpu: None,
                        arm_revision: None,
                    },
                    Endian::Little,
                )
                .unwrap();
                for (cpu, affected) in [
                    ("cortex-a53-r0p0", true),
                    ("cortex-a53-r0p3", true),
                    ("cortex-a53-r0p4", true),
                    ("cortex-a53-r1p0", false),
                    ("cortex-a710-r2p0", false),
                ] {
                    let row = decode_in_profile(
                        &bytes,
                        address,
                        arm_profile(DecodeMode::Aarch64, cpu, None),
                        Endian::Little,
                    )
                    .unwrap();
                    let noted = adrp && affected && matches!(offset, 0xff8 | 0xffc);
                    assert_eq!(
                        row.cpu_note.map(|note| note.entry),
                        noted.then_some("A53-843419"),
                        "{word:08X} at {:X} {cpu}",
                        address.get()
                    );
                    // The PC-relative operand is the backend's, unchanged.
                    assert_eq!(without_note(row), plain);
                }
            }
        }
    }
    // A short final word is truncated and carries no note.
    let short = decode_in_profile(
        &[0x01, 0x00, 0x00],
        VirtualAddress::new(0xff8),
        arm_profile(DecodeMode::Aarch64, "cortex-a53-r0p4", None),
        Endian::Little,
    )
    .unwrap();
    assert_eq!(short.status, DecodeStatus::Truncated);
    assert!(short.cpu_note.is_none());
}

/// Every row that is not an instruction starts with the mark of its status, or
/// a listing shows the same fact in two forms.
#[test]
fn every_rejected_arm_row_starts_with_its_mark() {
    let address = VirtualAddress::new(0x1000);
    for (mode, bytes, text) in [
        (
            DecodeMode::Thumb,
            &[0xf1, 0xbf][..],
            "#UD ; invalid Thumb IT condition or mask",
        ),
        (
            DecodeMode::Thumb,
            &[0x35, 0xfb, 0xb5, 0xa1],
            "#UD ; unallocated Thumb multiply or divide encoding",
        ),
        (
            DecodeMode::Arm,
            &[0x40, 0x00, 0x00, 0x01],
            "#UD ; invalid ARM CRC condition",
        ),
        (
            DecodeMode::Aarch64,
            &[0x00, 0x04, 0x00, 0x59],
            "#UD ; unallocated AArch64 MOPS operand size",
        ),
        (
            DecodeMode::Aarch64,
            &[0x00, 0x00, 0x80, 0xf3],
            "#UD ; reserved PAuth_LR operand field",
        ),
    ] {
        let row = decode_one(bytes, address, mode, Endian::Little).unwrap();
        assert_eq!(row.text, text);
    }

    let mut word = 0x1234_5678_u32;
    let mut rejected = [0_usize; 3];
    for _ in 0..200_000 {
        // Marsaglia's xorshift32 reaches every word except zero.
        word ^= word << 13;
        word ^= word >> 17;
        word ^= word << 5;
        for (mode, rejected) in [DecodeMode::Arm, DecodeMode::Thumb, DecodeMode::Aarch64]
            .into_iter()
            .zip(&mut rejected)
        {
            let row = decode_one(&word.to_le_bytes(), address, mode, Endian::Little).unwrap();
            if row.status == DecodeStatus::InvalidEncoding {
                *rejected += 1;
            }
            if let Some(mark) = row.status.mark() {
                assert!(
                    row.text == mark || row.text.starts_with(&format!("{mark} ; ")),
                    "{word:08X} {mode:?} {:?} {}",
                    row.status,
                    row.text
                );
            }
        }
    }
    assert!(rejected.iter().all(|&count| count > 1_000), "{rejected:?}");
}

/// Before ARMv6 a transfer that changes its base register cannot take the same
/// register for the offset (Arm DDI 0406C.d, `LDR (register, ARM)`).
#[test]
fn a_changed_base_register_is_no_offset_register_before_armv6() {
    for (word, changes) in [
        (0xe691_0001_u32, true), // ldr r0,[r1],r1
        (0xe7b1_0001, true),     // ldr r0,[r1,r1]!
        (0xe681_0001, true),     // str r0,[r1],r1
        (0xe6d1_0001, true),     // ldrb r0,[r1],r1
        (0xe1b1_00b1, true),     // ldrh r0,[r1,r1]!
        (0xe091_00d1, true),     // ldrsb r0,[r1],r1
        (0xe791_0001, false),    // ldr r0,[r1,r1]
        (0xe191_00b1, false),    // ldrh r0,[r1,r1]
        (0xe691_0002, false),    // ldr r0,[r1],r2
        (0xe1f1_00b1, false),    // ldrh r0,[r1,#1]!
    ] {
        for revision in ArmRevision::ALL.map(Some).into_iter().chain([None]) {
            let row = decode_in_profile(
                &word.to_le_bytes(),
                VirtualAddress::new(0),
                InstructionProfile {
                    mode: DecodeMode::Arm,
                    hiew_x86: false,
                    cpu: None,
                    arm_revision: revision,
                },
                Endian::Little,
            )
            .unwrap();
            let refused = changes && ArmRevision::lacks(revision, ArmRevision::V6);
            assert_eq!(
                row.status == DecodeStatus::InvalidEncoding,
                refused,
                "{word:08x} {revision:?}: {}",
                row.text
            );
        }
    }
}

#[test]
fn a_thumb_it_block_marks_every_forbidden_instruction() {
    let address = VirtualAddress::new(0x1000);
    for forbidden in [
        &[0x50, 0xb6][..],         // setend
        &[0x10, 0xb6],             // setpan
        &[0xc0, 0xfa, 0x80, 0xf0], // crc32b
        &[0xd1, 0xe7],             // b
        &[0xdf, 0xe8, 0x00, 0xf0], // tbb
    ] {
        let mut state = Some(ThumbItState::default());
        for (bytes, last) in [(&[0x04, 0xbf][..], false), (forbidden, true)] {
            let row = decode_thumb_with_it(bytes, address, Endian::Little, None, None, &mut state);
            if last {
                assert_eq!(row.status, DecodeStatus::InvalidEncoding, "{}", row.text);
                assert!(row.text.starts_with("#UD ; "), "{}", row.text);
            }
        }
    }
}
