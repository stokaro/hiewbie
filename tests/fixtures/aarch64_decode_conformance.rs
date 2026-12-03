//! Run the same AArch64 known-answer fixtures in native tests and WASM replay.

use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, SearchProgress, ViewMode,
    formats::{Endian, VirtualAddress},
    instructions::{AddressOperand, BranchTarget, DecodeMode, DecodeStatus, decode_one},
};

#[path = "aarch64_images.rs"]
mod aarch64_images;

fn word_bytes(text: &str) -> [u8; 4] {
    u32::from_str_radix(text, 16).unwrap().to_be_bytes()
}

pub fn check_versioned_corpus() -> usize {
    let mut cases = 0;
    for row in include_str!("aarch64-decode.tsv")
        .lines()
        .chain(include_str!("aarch64-baseline-fields.tsv").lines())
        .chain(include_str!("aarch64-memory-constraints.tsv").lines())
        .chain(include_str!("aarch64-register-fields.tsv").lines())
        .chain(include_str!("aarch64-fp-fields.tsv").lines())
        .chain(include_str!("aarch64-advsimd-arrangements.tsv").lines())
        .chain(include_str!("aarch64-advsimd-immediates.tsv").lines())
        .chain(include_str!("aarch64-advsimd-multiply.tsv").lines())
        .chain(include_str!("aarch64-lsui-pairs.tsv").lines())
        .chain(include_str!("aarch64-lsui-atomics.tsv").lines())
        .chain(include_str!("aarch64-system.tsv").lines())
        .chain(include_str!("aarch64-pstate.tsv").lines())
        .chain(include_str!("aarch64-sysreg128.tsv").lines())
        .chain(include_str!("aarch64-sysinstr128.tsv").lines())
        .chain(include_str!("aarch64-control-fields.tsv").lines())
        .chain(include_str!("aarch64-sve-control.tsv").lines())
        .chain(include_str!("aarch64-sve-count.tsv").lines())
        .chain(include_str!("aarch64-sve-logical-address.tsv").lines())
        .chain(include_str!("aarch64-sve-shift.tsv").lines())
        .chain(include_str!("aarch64-sve-data-movement.tsv").lines())
        .chain(include_str!("aarch64-sve-contiguous.tsv").lines())
        .chain(include_str!("aarch64-sve-structure-replicate.tsv").lines())
        .chain(include_str!("aarch64-sve-gather-scatter.tsv").lines())
        .chain(include_str!("aarch64-sve-prefetch-non-temporal.tsv").lines())
        .chain(include_str!("aarch64-sve-indexed.tsv").lines())
        .chain(include_str!("aarch64-sve-predicate.tsv").lines())
        .chain(include_str!("aarch64-sve-predicate-flow.tsv").lines())
        .chain(include_str!("aarch64-sve-compare-reduce.tsv").lines())
        .chain(include_str!("aarch64-sve-float.tsv").lines())
        .chain(include_str!("aarch64-sve-permute.tsv").lines())
        .chain(include_str!("aarch64-sve2-bitwise.tsv").lines())
        .chain(include_str!("aarch64-sve2-widening.tsv").lines())
        .chain(include_str!("aarch64-sme.tsv").lines())
        .chain(include_str!("aarch64-sme-lookup.tsv").lines())
        .chain(include_str!("aarch64-vector-lookup-and-match.tsv").lines())
        .chain(include_str!("aarch64-pauth.tsv").lines())
        .chain(include_str!("aarch64-mte.tsv").lines())
        .chain(include_str!("aarch64-crypto.tsv").lines())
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
            "a64-system"
                | "a64-pstate"
                | "a64-sysreg128"
                | "a64-sysinstr128"
                | "sve-predicated"
                | "sve-control"
                | "sve-count"
                | "sve-logical-address"
                | "sve-shift"
                | "sve-data-movement"
                | "sve-contiguous"
                | "sve-structure-replicate"
                | "sve-gather-scatter"
                | "sve-prefetch-non-temporal"
                | "sve-indexed"
                | "sve-predicate"
                | "sve-permute"
                | "sve2-bitwise"
                | "sve2-widening"
                | "sme-matrix"
                | "sme-lookup"
                | "vector-lookup"
                | "sve-match-histogram"
                | "pauth-boundaries"
                | "a64-mte"
                | "lse"
                | "lse128"
                | "rcpc3"
                | "ordered-neighbor"
                | "advsimd-boundaries"
        ) || family.starts_with("sve-fp-")
            || family.starts_with("a64-crypto-")
            || family.starts_with("a64-baseline-")
            || family.starts_with("a64-register-")
            || family.starts_with("a64-fp-")
            || family.starts_with("a64-advsimd-arrangement-")
            || family.starts_with("a64-advsimd-immediate-")
            || family.starts_with("a64-advsimd-multiply-")
            || family.starts_with("a64-sve-compare-reduce-")
            || family.starts_with("a64-lsui-")
            || family.starts_with("a64-control-")
        {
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
    cases + check_reserved_pstate_selectors() + check_paired_system_reference_boundary()
}

fn check_paired_system_reference_boundary() -> usize {
    // TLBIP, the same selector with an odd Rt, B to offset 0x10, and two NOPs.
    let words = [
        0xd548_8120u32,
        0xd548_8121,
        0x1400_0002,
        0xd503_201f,
        0xd503_201f,
    ];
    let bytes = words.into_iter().flat_map(u32::to_le_bytes).collect();
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::Aarch64)))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let rows = editor.code_rows(3).unwrap();
    for (row, status) in rows
        .iter()
        .zip([DecodeStatus::Decoded, DecodeStatus::InvalidEncoding])
    {
        assert_eq!(row.instruction.status, status);
        assert_eq!(row.instruction.bytes().len(), 4);
        assert!(row.branch_target().is_none());
        assert!(row.operand.is_none());
    }
    assert_eq!(rows[2].offset, FileOffset::new(8));
    editor
        .dispatch(Command::Goto(FileOffset::new(0x10)))
        .unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        editor.step_search(1024).unwrap(),
        Some(SearchProgress::Found(FileOffset::new(8)))
    );
    1
}

fn check_reserved_pstate_selectors() -> usize {
    let mut allocated = [false; 1024];
    for row in include_str!("aarch64-pstate.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let word = u32::from_le_bytes(word_bytes(row.split('\t').nth(1).unwrap()));
        let selector = (((word >> 16) & 7) << 7) | ((word >> 5) & 127);
        assert!(
            !allocated[selector as usize],
            "duplicate selector {word:08x}"
        );
        allocated[selector as usize] = true;
    }
    let mut reserved = 0;
    for (selector, allocated) in (0u32..).zip(allocated) {
        if allocated {
            continue;
        }
        let word = 0xd500_401f | ((selector >> 7) << 16) | ((selector & 127) << 5);
        let bytes = word.to_le_bytes();
        let decoded = decode_one(
            &bytes,
            VirtualAddress::new(0x1000),
            DecodeMode::Aarch64,
            Endian::Little,
        )
        .unwrap();
        assert_eq!(decoded.status, DecodeStatus::InvalidEncoding, "{word:08x}");
        assert_eq!(decoded.bytes(), bytes);
        assert_eq!(decoded.direct_branch, None);
        assert_eq!(decoded.address_operand, None);
        reserved += 1;
    }
    assert_eq!(reserved, 838);
    reserved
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

pub fn check_compare_branch_corpus() -> usize {
    let mode = DecodeMode::Aarch64;
    let pc = VirtualAddress::new(0x1000);
    let mut cases = 0;
    for row in include_str!("aarch64-cmpbr.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let [bytes, target, source, expected]: [&str; 4] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let bytes = word_bytes(bytes);
        let decoded = decode_one(&bytes, pc, mode, Endian::Little).unwrap();
        assert_eq!(decoded.bytes(), bytes, "{source}");
        assert_eq!(decoded.address_operand, None, "{source}");
        if target == "-" {
            assert_eq!(decoded.status, DecodeStatus::InvalidEncoding, "{source}");
            assert_eq!(decoded.direct_branch, None, "{source}");
        } else {
            let address = VirtualAddress::new(u64::from_str_radix(target, 16).unwrap());
            assert_eq!(decoded.status, DecodeStatus::Decoded, "{source}");
            assert_eq!(decoded.text, expected, "{source}");
            assert_eq!(decoded.direct_branch, Some(BranchTarget { address, mode }));
        }
        for length in 1..4 {
            let tail = decode_one(&bytes[..length], pc, mode, Endian::Little).unwrap();
            assert_eq!(tail.bytes(), &bytes[..length], "{source}");
            assert_eq!(tail.status, DecodeStatus::Truncated, "{source}");
            assert_eq!(tail.direct_branch, None, "{source}");
        }
        cases += 4;
    }

    // CBGT W3, #63, #1020 and CBLT WZR, #0, #-1024 keep their
    // decoded operands when the target falls outside the address domain.
    for (bytes, pc) in [
        ([0xe3, 0x9f, 0x1f, 0x75], u64::MAX - 3),
        ([0x1f, 0x20, 0x20, 0x75], 0x3fc),
    ] {
        let decoded = decode_one(&bytes, VirtualAddress::new(pc), mode, Endian::Little).unwrap();
        assert_eq!(decoded.status, DecodeStatus::Decoded);
        assert_eq!(decoded.direct_branch, None);
        assert!(decoded.text.ends_with("<address out of range>"));
        cases += 1;
    }
    cases
}

pub fn check_branch_destination_spans() -> usize {
    use aarch64_images::{ARM64_BASE, ARM64_CODE_OFFSET, arm64_elf};

    // LLVM MC 23.1.6, aarch64-none-elf: b #4, ret.
    let raw = [0x01, 0x00, 0x00, 0x14, 0xc0, 0x03, 0x5f, 0xd6];
    let mut cases = 0;
    for (length, base, expected_problem) in [
        (5, 0, Some("AArch64 code destination")),
        (6, 0, Some("AArch64 code destination")),
        (7, 0, Some("AArch64 code destination")),
        (4, 0, Some("AArch64 code destination")),
        (8, 0, None),
        (8, 1, Some("misaligned")),
        (8, u64::MAX - 7, None),
    ] {
        let mut editor = Editor::new(
            Document::new(MemorySource::new(raw[..length].to_vec())),
            false,
        );
        editor.dispatch(Command::SetRaw(true)).unwrap();
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::Aarch64)))
            .unwrap();
        editor
            .dispatch(Command::SetRawBase(VirtualAddress::new(base)))
            .unwrap();
        check_branch(&mut editor, 0, 4, base + 4, expected_problem);
        cases += 1;
    }

    for big_endian in [false, true] {
        for (file_size, second_region, expected_problem) in [
            (0x1c, None, None),
            (0x19, None, Some("zero-fill")),
            (0x19, Some((0x19, 0x19)), None),
            (0x19, Some((0x19, 0x30)), Some("noncontiguous")),
            (0x1c, Some((0x19, 0x30)), Some("overlapping mappings")),
            (0x1c, Some((0x30, 0x19)), Some("ambiguous")),
        ] {
            let mut elf = arm64_elf(big_endian);
            let mut put64 = |at: usize, value: u64| {
                let bytes = if big_endian {
                    value.to_be_bytes()
                } else {
                    value.to_le_bytes()
                };
                elf[at..at + 8].copy_from_slice(&bytes);
            };
            put64(96, file_size);
            if let Some((va, file)) = second_region {
                // A second PT_LOAD starts after the first byte of the target
                // in one or both coordinate systems.
                if file_size == 0x19 {
                    put64(104, file_size);
                }
                put64(128, ARM64_CODE_OFFSET + file);
                put64(136, ARM64_BASE + va);
                put64(144, ARM64_BASE + va);
                put64(152, 3);
                put64(160, 3);
                put64(168, 1);
                elf[56 + usize::from(big_endian)] = 2;
                elf[120 + 3 * usize::from(big_endian)] = 1; // PT_LOAD
                elf[124 + 3 * usize::from(big_endian)] = 5; // PF_R | PF_X
            }
            let mut editor = Editor::new(Document::new(MemorySource::new(elf)), false);
            // The ELF fixture contains b #8 at image offset 0x10.
            check_branch(
                &mut editor,
                ARM64_CODE_OFFSET + 0x10,
                ARM64_CODE_OFFSET + 0x18,
                ARM64_BASE + 0x18,
                expected_problem,
            );
            cases += 1;
        }
    }
    cases
}

fn check_branch(
    editor: &mut Editor<MemorySource>,
    origin: u64,
    target: u64,
    address: u64,
    expected_problem: Option<&str>,
) {
    let origin = FileOffset::new(origin);
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor.dispatch(Command::Goto(origin)).unwrap();
    let row = &editor.code_rows(1).unwrap()[0];
    assert_eq!(
        row.branch_target(),
        Some(BranchTarget {
            address: VirtualAddress::new(address),
            mode: DecodeMode::Aarch64,
        })
    );
    let result = editor.dispatch(Command::FollowBranch(1));
    if let Some(expected_problem) = expected_problem {
        let error = result.unwrap_err().to_string();
        assert!(error.contains(expected_problem), "{error}");
        assert!(editor.dispatch(Command::ReturnBranch).is_err());
    } else {
        result.unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(target));
        editor.dispatch(Command::ReturnBranch).unwrap();
    }
    assert_eq!(editor.cursor(), origin);
    assert_eq!(editor.mode(), ViewMode::Code);
    assert!(!editor.document().is_dirty());
}
