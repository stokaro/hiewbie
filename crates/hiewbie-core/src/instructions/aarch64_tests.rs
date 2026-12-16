use super::*;

#[test]
fn aarch64_system_hints_and_debug_returns_do_not_publish_static_targets() {
    let profile = InstructionProfile {
        mode: DecodeMode::Aarch64,
        hiew_x86: false,
        cpu: None,
        arm_revision: None,
    };
    let address = VirtualAddress::new(0x1000);
    for (word, indirect) in [
        (0xd503_281f_u32, false), // HINT #64, distinct from NOP.
        (0xd503_101e, false),     // WFET X30.
        (0xd503_3a3f, false),     // DSB ISHnXS.
        (0xd500_401f, false),     // CFINV.
        (0xd503_419f, false),     // MSR TCO, #1.
        (0xd6bf_03e0, true),      // DRPS restores the PC from debug state.
    ] {
        let bytes = word.to_le_bytes();
        let row = decode_reference_candidate(&bytes, address, profile, Endian::Little, None);
        assert_eq!(row.status, DecodeStatus::Decoded, "{word:08x}");
        assert_eq!(row.bytes(), bytes);
        assert_eq!(row.direct_branch, None);
        assert_eq!(row.address_operand, None);
        assert_eq!(row.indirect_branch, indirect);
        assert!(row.text.is_empty());
    }
}

#[test]
fn aarch64_reserved_baseline_fields_cannot_produce_reference_hits() {
    let profile = InstructionProfile {
        mode: DecodeMode::Aarch64,
        hiew_x86: false,
        cpu: None,
        arm_revision: None,
    };
    let address = VirtualAddress::new(0x1ffc);
    for (word, status) in [
        (0x1200_7fa3_u32, DecodeStatus::InvalidEncoding), // All-ones logical mask.
        (0x72c0_0543, DecodeStatus::InvalidEncoding),     // MOVK shift 32 with W register.
        (0x0b35_17a3, DecodeStatus::InvalidEncoding),     // ADD extension shift 5.
        (0x3c20_0ba3, DecodeStatus::InvalidEncoding),     // SIMD STR with option 0.
        (0x1e43_7fa3, DecodeStatus::InvalidEncoding),     // UCVTF W width with scale 31.
        (0x2e75_9fa3, DecodeStatus::InvalidEncoding),     // PMUL with non-byte elements.
        (0x5e35_37a3, DecodeStatus::InvalidEncoding),     // Scalar CMGT with B operands.
        (0x4ea1_6ba3, DecodeStatus::Decoded),             // BFCVTN2 from v29.4s to v3.8h.
        (0x6e61_fba3, DecodeStatus::Decoded),             // FRINT64X with two D lanes.
        (0x6ed5_1fa3, DecodeStatus::Decoded),             // FAMIN with eight H lanes.
        (0x0f00_fc03, DecodeStatus::Decoded),             // FMOV FP16 permits o2.
        (0x4f3f_a7a3, DecodeStatus::Decoded),             // SSHLL2 widens S to D.
        (0x0f00_0c03, DecodeStatus::InvalidEncoding),     // MOVI with reserved o2.
        (0x6f00_fc03, DecodeStatus::InvalidEncoding),     // FMOV FP64 with reserved o2.
        (0x4f40_a7a3, DecodeStatus::InvalidEncoding),     // SSHLL2 cannot widen D.
        (0xeb35_53ff, DecodeStatus::Decoded),             // CMP with W-register UXTW.
    ] {
        let bytes = word.to_le_bytes();
        let row = decode_reference_candidate(&bytes, address, profile, Endian::Little, None);
        assert_eq!(row.status, status, "{word:08x}");
        assert_eq!(row.bytes(), bytes);
        assert_eq!(row.direct_branch, None);
        assert_eq!(row.address_operand, None);
        assert!(!row.indirect_branch);
    }
}

#[test]
fn aarch64_memory_has_the_same_status_during_reference_scans() {
    let profile = InstructionProfile {
        mode: DecodeMode::Aarch64,
        hiew_x86: false,
        cpu: None,
        arm_revision: None,
    };
    let address = VirtualAddress::new(0x1ffc);
    for (word, status) in [
        (0xd95f_0bfe_u32, DecodeStatus::Decoded), // LDIAPP with SP writeback
        (0x4d41_87ff, DecodeStatus::Decoded),     // LDAP1 to vector lane 1
        (0x19f3_33fe, DecodeStatus::Decoded),     // LDSETPAL with SP base
        (0xe880_03a3, DecodeStatus::Decoded),     // STTP with post-index writeback
        (0xec40_7fff, DecodeStatus::Decoded),     // LDTNP Q with constrained overlap
        (0x499c_7ffe, DecodeStatus::Decoded),     // CASPT with two consecutive pairs
        (0x1935_07a3, DecodeStatus::Decoded),     // LDTADD with W operands
        (0xc95e_87ff, DecodeStatus::Decoded),     // LDATXR ignores Rs and Rt2
        (0x499c_03fe, DecodeStatus::InvalidEncoding), // unallocated CASPT Rt2
        (0x499d_7ffe, DecodeStatus::InvalidEncoding), // odd CASPT compare register
        (0x1935_27a3, DecodeStatus::InvalidEncoding), // unallocated LSUI atomic operation
        (0x1921_105f, DecodeStatus::InvalidEncoding), // unallocated LSE128 XZR
        (0x5dc0_0800, DecodeStatus::InvalidEncoding), // reserved SIMD size
        (0x6500_8000, DecodeStatus::Decoded),     // BF16 merging arithmetic
        (0x645f_f1df, DecodeStatus::Decoded),     // zeroing FP16 to unsigned 64-bit
        (0x6518_9440, DecodeStatus::InvalidEncoding), // malformed FP immediate
    ] {
        let bytes = word.to_le_bytes();
        let row = decode_reference_candidate(&bytes, address, profile, Endian::Little, None);
        assert_eq!(row.status, status, "{word:08x}");
        assert_eq!(row.bytes(), bytes);
        assert!(row.direct_branch.is_none());
        assert!(row.address_operand.is_none());
        assert!(!row.indirect_branch);
        if status == DecodeStatus::Decoded {
            assert!(row.text.is_empty());
        }
    }
}

#[test]
fn aarch64_undecoded_encodings_preserve_raw_bytes() {
    for (bytes, status, reason) in [
        (
            &[0x20, 0x00, 0x22, 0x65][..],
            DecodeStatus::Unsupported,
            "encoding class",
        ), // reserved byte-width predicated FMLA
        (
            &[0x00, 0x80, 0x03, 0x65],
            DecodeStatus::InvalidEncoding,
            "reserved AArch64 SVE floating-point encoding",
        ), // no BF16 form of FSUBR
        (
            &[0x00, 0x00, 0x54, 0x04],
            DecodeStatus::Unsupported,
            "encoding class",
        ), // reserved halfword-width predicated SDIV
        (
            &[0x00, 0x04, 0x86, 0xc0],
            DecodeStatus::Unsupported,
            "encoding class",
        ), // SME2 four-vector MOVA
        (
            &[0x00, 0x40, 0x20, 0x45],
            DecodeStatus::Unsupported,
            "encoding class",
        ), // reserved SQXTN width
        (
            &[0xff, 0xff, 0xff, 0xff],
            DecodeStatus::Unknown,
            "unknown to backend",
        ),
        (
            &[0xe0, 0xe3, 0x98],
            DecodeStatus::Truncated,
            "truncated instruction",
        ),
    ] {
        let row = decode_one(
            bytes,
            VirtualAddress::new(0),
            DecodeMode::Aarch64,
            Endian::Little,
        )
        .unwrap();
        assert_eq!(row.status, status, "{bytes:02x?}: {}", row.text);
        assert_eq!(row.bytes(), bytes);
        assert!(row.text.contains(reason));
        assert_eq!(row.direct_branch, None);
        assert_eq!(row.address_operand, None);
    }
}
