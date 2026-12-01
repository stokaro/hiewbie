//! Run the same AArch64 known-answer fixtures in native tests and WASM replay.

use hiewbie_core::{
    formats::{Endian, VirtualAddress},
    instructions::{AddressOperand, BranchTarget, DecodeMode, DecodeStatus, decode_one},
};

fn word_bytes(text: &str) -> [u8; 4] {
    u32::from_str_radix(text, 16).unwrap().to_be_bytes()
}

pub fn check_versioned_corpus() -> usize {
    let mut cases = 0;
    for row in include_str!("aarch64-decode.tsv")
        .lines()
        .chain(include_str!("aarch64-sve-contiguous.tsv").lines())
        .chain(include_str!("aarch64-sve-structure-replicate.tsv").lines())
        .chain(include_str!("aarch64-sve-gather-scatter.tsv").lines())
        .chain(include_str!("aarch64-sve-prefetch-non-temporal.tsv").lines())
        .chain(include_str!("aarch64-sve-indexed.tsv").lines())
        .chain(include_str!("aarch64-sme.tsv").lines())
        .chain(include_str!("aarch64-pauth.tsv").lines())
        .chain(include_str!("aarch64-ordered-memory.tsv").lines())
        .chain(include_str!("aarch64-advsimd-structures.tsv").lines())
    {
        if row.starts_with('#') {
            continue;
        }
        let [family, bytes, source, expected]: [&str; 4] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let bytes = word_bytes(bytes);
        let decoded = decode_one(
            &bytes,
            VirtualAddress::new(0x1000),
            DecodeMode::Aarch64,
            Endian::Little,
        )
        .unwrap();
        assert_eq!(decoded.bytes(), bytes, "{family}: {source}");
        if expected == "-" {
            assert!(
                matches!(
                    decoded.status,
                    DecodeStatus::Unknown | DecodeStatus::Unsupported
                ),
                "{family}: {source}: {}",
                decoded.text
            );
        } else if expected == "invalid" {
            assert_eq!(decoded.status, DecodeStatus::InvalidEncoding, "{source}");
        } else {
            assert_eq!(decoded.status, DecodeStatus::Decoded, "{family}: {source}");
            assert_eq!(decoded.text, expected, "{family}: {source}");
        }
        cases += 1;
        assert_eq!(decoded.direct_branch, None);
        assert_eq!(decoded.address_operand, None);
        if matches!(
            family,
            "sve-predicated"
                | "sve-contiguous"
                | "sve-structure-replicate"
                | "sve-gather-scatter"
                | "sve-prefetch-non-temporal"
                | "sve-indexed"
                | "sme-matrix"
                | "pauth-boundaries"
                | "lse"
                | "lse128"
                | "rcpc3"
                | "ordered-neighbor"
                | "advsimd-boundaries"
        ) {
            for length in 1..4 {
                let tail = decode_one(
                    &bytes[..length],
                    VirtualAddress::new(0x1000),
                    DecodeMode::Aarch64,
                    Endian::Little,
                )
                .unwrap();
                assert_eq!(tail.status, DecodeStatus::Truncated);
                assert_eq!(tail.bytes(), &bytes[..length]);
                cases += 1;
            }
        }
    }
    cases
}

pub fn check_pc_relative_corpus() -> usize {
    let mut cases = 0;
    for row in include_str!("aarch64-pc-relative.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let [pc, target, kind, bytes, source]: [&str; 5] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let address = VirtualAddress::new(u64::from_str_radix(pc, 16).unwrap());
        let target_address =
            (target != "-").then(|| VirtualAddress::new(u64::from_str_radix(target, 16).unwrap()));
        let bytes = word_bytes(bytes);
        let mode = DecodeMode::Aarch64;
        let decoded = decode_one(&bytes, address, mode, Endian::Little).unwrap();
        assert_eq!(decoded.status, DecodeStatus::Decoded, "{row}");
        assert_eq!(decoded.bytes(), bytes, "{row}");
        assert_eq!(
            decoded.direct_branch,
            target_address
                .filter(|_| kind == "branch")
                .map(|address| BranchTarget { address, mode }),
            "{row}"
        );
        assert_eq!(
            decoded.address_operand,
            target_address.and_then(|address| match kind {
                "address" => Some(AddressOperand::Literal(address)),
                "memory" => Some(AddressOperand::Memory(address)),
                _ => None,
            }),
            "{row}"
        );
        let rendered_address = target_address.map_or_else(
            || "<address out of range>".to_owned(),
            |address| format!("0x{:x}", address.get()),
        );
        assert!(
            decoded
                .text
                .starts_with(source.split_whitespace().next().unwrap())
                && decoded.text.ends_with(&rendered_address),
            "{row}: {}",
            decoded.text
        );
        cases += 1;
    }
    cases
}
