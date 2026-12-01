//! Run the same portable decoder checks in native Cargo tests and WASM replay.

use hiewbie_core::{
    formats::{Endian, VirtualAddress},
    instructions::{BranchTarget, DecodeMode, DecodeStatus, DecodedInstruction, decode_one},
};

fn decode(bytes: &[u8], mode: DecodeMode, address: u64) -> DecodedInstruction {
    decode_one(bytes, VirtualAddress::new(address), mode, Endian::Little).unwrap()
}

pub fn check_portable_corpus() -> usize {
    let mut cases = 0;
    for corpus in [
        include_str!("x86-decode-8.63.tsv"),
        include_str!("x86-16-hiew-8.63.tsv"),
        include_str!("x86-32-64-hiew-8.63.tsv"),
    ] {
        for row in corpus
            .lines()
            .filter(|row| !row.is_empty() && !row.starts_with('#'))
        {
            let fields: Vec<_> = row.split('\t').collect();
            let (bits, offset, hex, expected) = match fields.as_slice() {
                [bits, offset, _, hex, expected, _] => (*bits, *offset, *hex, *expected),
                [_, offset, _, hex, _, expected, _, _] => ("16", *offset, *hex, *expected),
                [bits, _, offset, _, hex, _, expected, _, _] => (*bits, *offset, *hex, *expected),
                _ => panic!("malformed fixture row: {row}"),
            };
            // HIEW-only boundary probes have no portable mnemonic oracle.
            if expected == "-" {
                continue;
            }
            let mode = format!("x86-{bits}").parse::<DecodeMode>().unwrap();
            let address = u64::from_str_radix(offset, 16).unwrap();
            let bytes: Vec<_> = (0..hex.len())
                .step_by(2)
                .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap())
                .collect();
            let decoded = decode(&bytes, mode, address);
            assert_eq!(decoded.status, DecodeStatus::Decoded, "{row}");
            assert_eq!(decoded.bytes(), bytes, "{row}");
            assert_eq!(decoded.text, expected, "{row}");
            assert_eq!(decoded.direct_branch, None, "{row}");
            cases += 1;

            if bytes.len() > 1 {
                let tail = decode(&bytes[..bytes.len() - 1], mode, address);
                assert_eq!(tail.status, DecodeStatus::Truncated, "{row}");
                assert_eq!(tail.bytes(), &bytes[..1], "{row}");
                assert_eq!(tail.direct_branch, None, "{row}");
                cases += 1;
            }
        }
    }
    cases
}

pub fn check_legacy_mode_diagnostics() -> usize {
    let legacy_cases = [
        (&[0x06][..], "push es"),
        (&[0x07][..], "pop es"),
        (&[0x0e][..], "push cs"),
        (&[0x16][..], "push ss"),
        (&[0x17][..], "pop ss"),
        (&[0x1e][..], "push ds"),
        (&[0x1f][..], "pop ds"),
        (&[0x60][..], "pusha"),
        (&[0x66, 0x60][..], "pushad"),
        (&[0x66, 0x61][..], "popad"),
        (&[0xd4, 0x0a][..], "aam 0xa"),
        (&[0xce][..], "into"),
    ];
    for (bytes, mnemonic) in legacy_cases {
        let legacy = decode(bytes, DecodeMode::X86_16, 0);
        assert_eq!(legacy.status, DecodeStatus::Decoded);
        assert_eq!(legacy.text, mnemonic);
        let long = decode(bytes, DecodeMode::X86_64, 0);
        assert_eq!(long.status, DecodeStatus::InvalidForMode, "{bytes:02X?}");
        assert_eq!(long.bytes(), &bytes[..1]);
        assert_eq!(long.direct_branch, None);
    }
    let other_cases = [
        &[0x62, 0, 0, 0, 0, 0][..],
        &[0xc4, 0][..],
        &[0xc5, 0][..],
        &[0xf0, 0x60][..],
        &[0x48, 0x60][..],
        &[0xd4][..],
        &[0x66, 0xd5][..],
    ];
    for bytes in other_cases {
        let row = decode(bytes, DecodeMode::X86_64, 0);
        assert_ne!(row.status, DecodeStatus::InvalidForMode, "{bytes:02X?}");
        assert_eq!(row.bytes(), &bytes[..1], "{bytes:02X?}");
    }
    let valid = decode(&[0x0f, 0xa1], DecodeMode::X86_64, 0);
    assert_eq!(valid.status, DecodeStatus::Decoded);
    assert_eq!(valid.text, "pop fs");
    for (bytes, mnemonic) in [
        (&[0xc6, 0xf8, 0x11][..], "xabort"),
        (&[0xc7, 0xf8, 0, 0, 0, 0][..], "xbegin"),
    ] {
        let row = decode(bytes, DecodeMode::X86_64, 0);
        assert_eq!(row.status, DecodeStatus::Decoded);
        assert_eq!(row.bytes(), bytes);
        assert!(row.text.starts_with(mnemonic), "{}", row.text);
    }
    legacy_cases.len() * 2 + other_cases.len() + 3
}

pub fn check_branch_widths() -> usize {
    use DecodeMode::{X86_16, X86_32, X86_64};

    // The address is the instruction start. Relative jumps add their
    // displacement to the next IP at the architectural operand width.
    let cases = [
        (&[0xeb, 0][..], X86_16, 0xffff, 1),
        (&[0xeb, 0][..], X86_32, 0xffff_ffff, 1),
        (&[0xeb, 0][..], X86_64, u64::MAX - 1, 0),
        (&[0x66, 0xe9, 0, 0, 0, 0][..], X86_16, 0xfffc, 0x10002),
        (&[0x66, 0xe9, 0, 0][..], X86_32, 0x1_fffe, 2),
        (&[0x66, 0xe9, 0, 0, 0, 0][..], X86_64, u64::MAX - 4, 1),
    ];
    for (bytes, mode, start, destination) in cases {
        let row = decode(bytes, mode, start);
        assert_eq!(row.status, DecodeStatus::Decoded, "{bytes:02X?} in {mode}");
        assert_eq!(row.bytes(), bytes, "{bytes:02X?} in {mode}");
        assert_eq!(row.address, VirtualAddress::new(start));
        assert_eq!(
            row.direct_branch,
            Some(BranchTarget {
                address: VirtualAddress::new(destination),
                mode
            }),
            "{bytes:02X?} in {mode}",
        );
    }
    cases.len()
}
