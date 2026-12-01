use super::*;

#[test]
fn aarch64_unknown_unsupported_and_truncated_encodings_preserve_raw_bytes() {
    for (bytes, status, reason) in [
        (
            &[0x20, 0x00, 0x22, 0x65][..],
            DecodeStatus::Unsupported,
            "encoding class",
        ), // reserved byte-width predicated FMLA
        (
            &[0x00, 0x80, 0x00, 0x65],
            DecodeStatus::Unsupported,
            "encoding class",
        ), // reserved byte-width predicated FADD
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
