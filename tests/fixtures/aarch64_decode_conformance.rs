//! Run the same AArch64 known-answer fixtures in native tests and WASM replay.

use hiewbie_core::{
    Command, Document, Editor, FileOffset, MemorySource, SearchProgress, ViewMode,
    assembly::{AssemblyError, assemble},
    formats::{Endian, VirtualAddress},
    instructions::{AddressOperand, BranchTarget, DecodeMode, DecodeStatus, decode_one},
};

use super::aarch64_images;

#[path = "aarch64_elf_mapping_conformance.rs"]
mod elf_mappings;

pub fn check_elf_mapping_symbols() -> usize {
    elf_mappings::check_mapping_symbols()
        + elf_mappings::check_mapping_changes()
        + elf_mappings::check_bounded_preparation()
        + elf_mappings::check_bounded_compressed_preparation()
        + elf_mappings::check_cpu_notes()
}

pub fn check_elf_mapping_instruction_search() -> usize {
    elf_mappings::check_instruction_search_mapping_symbols()
        + elf_mappings::check_bounded_instruction_search_preparation()
}

fn word_bytes(text: &str) -> [u8; 4] {
    u32::from_str_radix(text, 16).unwrap().to_be_bytes()
}

/// Independent single-word encodings assembled with LLVM MC. The first
/// column is the actual PC, and the second is already in file byte order.
pub fn check_assembly_words() -> usize {
    let mut cases = 0;
    for row in include_str!("aarch64-assembly.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let [pc, bytes, source, _]: [&str; 4] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let pc = VirtualAddress::new(u64::from_str_radix(pc, 16).unwrap());
        let words = assemble(source, DecodeMode::Aarch64, Endian::Little, pc, |_| None)
            .unwrap_or_else(|error| panic!("{row}: {error}"));
        assert_eq!(words, [word_bytes(bytes)], "{row}");
        cases += 1;
    }
    cases
}

/// Use the same physical bytes as a mapped instruction and as raw input.
/// At entry and entry + 4, the target is respectively 6 and 5 words ahead.
/// Raw mode adds the 0x100-byte ELF file offset to both source PCs.
pub fn check_assembly_addresses() -> usize {
    use aarch64_images::{ARM64_BASE, ARM64_CODE_OFFSET, arm64_elf};

    let mut cases = 0;
    for big in [false, true] {
        let bytes = arm64_elf(big);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::GotoEntry).unwrap();
        let target = format!("b {:x}", ARM64_BASE + 0x18);
        for (raw, expected) in [
            (false, [[6, 0, 0, 0x14], [5, 0, 0, 0x14]]),
            (true, [[0xc6, 0xff, 0xff, 0x17], [0xc5, 0xff, 0xff, 0x17]]),
        ] {
            if raw {
                editor.dispatch(Command::SetRaw(true)).unwrap();
                editor
                    .dispatch(Command::SetRawBase(VirtualAddress::new(ARM64_BASE)))
                    .unwrap();
                editor
                    .dispatch(Command::SetDecodeMode(Some(DecodeMode::Aarch64)))
                    .unwrap();
            }
            for (index, word) in expected.into_iter().enumerate() {
                let at = ARM64_CODE_OFFSET as usize + index * 4;
                let cursor = FileOffset::new(at as u64);
                editor.dispatch(Command::Goto(cursor)).unwrap();
                assert_eq!(editor.decode_context().endian, Endian::Little);
                assert_eq!(
                    editor.code_rows(1).unwrap()[0].instruction.bytes(),
                    &bytes[at..at + 4]
                );
                assert_eq!(editor.assemble_at_cursor(&target).unwrap(), [word]);
                for bad in [
                    "b 0",
                    "b 140002001",
                    "adrp x0, @missing",
                    "movk w0, #1, lsl #20",
                ] {
                    assert!(editor.assemble_at_cursor(bad).is_err(), "{bad}");
                }
                assert_eq!(editor.cursor(), cursor);
                assert_eq!(editor.document().generation(), 0);
                assert!(!editor.document().is_dirty());
                assert_eq!(
                    editor.code_rows(1).unwrap()[0].instruction.bytes(),
                    &bytes[at..at + 4]
                );
                cases += 1;
            }
        }
    }
    cases
}

pub fn check_advsimd_copy_fields() -> usize {
    let mode = DecodeMode::Aarch64;
    let address = VirtualAddress::new(0);
    let mut cases = 0;
    let mut allocated = 0;
    // DDI 0487B.a C4.1 copy allocations and the instruction-specific imm5 rules.
    // Cross both vector widths and scalar copy with every opcode and immediate.
    for (base, scalar, wide) in [
        (0x0e00_0400u32, false, false),
        (0x4e00_0400, false, true),
        (0x5e00_0400, true, true),
    ] {
        for op in 0..=1 {
            for imm5 in 0..32u32 {
                for imm4 in 0..16 {
                    for (dst, src) in [(3, 31), (31, 17)] {
                        let word = base | op << 29 | imm5 << 16 | imm4 << 11 | src << 5 | dst;
                        let bytes = word.to_le_bytes();
                        let row = decode_one(&bytes, address, mode, Endian::Little).unwrap();
                        let width = imm5.trailing_zeros();
                        let expected = ["b", "h", "s", "d"].get(width as usize).and_then(|kind| {
                            let lane = imm5 >> (width + 1);
                            let element = format!("v{src}.{kind}[{lane}]");
                            let gpr = |register, use_x| {
                                let prefix = if use_x { "x" } else { "w" };
                                if register == 31 {
                                    format!("{prefix}zr")
                                } else {
                                    format!("{prefix}{register}")
                                }
                            };
                            let lanes = (if wide { 16 } else { 8 }) >> width;
                            match (scalar, op, imm4) {
                                (true, 0, 0) => Some(format!("mov {kind}{dst}, {element}")),
                                (false, 0, 0) if lanes >= 2 => {
                                    Some(format!("dup v{dst}.{lanes}{kind}, {element}"))
                                }
                                (false, 0, 1) if lanes >= 2 => Some(format!(
                                    "dup v{dst}.{lanes}{kind}, {}",
                                    gpr(src, width == 3)
                                )),
                                (false, 0, 3) if wide => Some(format!(
                                    "mov v{dst}.{kind}[{lane}], {}",
                                    gpr(src, width == 3)
                                )),
                                (false, 0, 5) if width < if wide { 3 } else { 2 } => {
                                    Some(format!("smov {}, {element}", gpr(dst, wide)))
                                }
                                (false, 0, 7) if wide == (width == 3) => {
                                    let mnemonic = if width >= 2 { "mov" } else { "umov" };
                                    Some(format!("{mnemonic} {}, {element}", gpr(dst, wide)))
                                }
                                (false, 1, _) if wide => Some(format!(
                                    "mov v{dst}.{kind}[{lane}], v{src}.{kind}[{}]",
                                    imm4 >> width
                                )),
                                _ => None,
                            }
                        });
                        assert_eq!(row.bytes(), bytes, "{word:08x}");
                        assert!(row.direct_branch.is_none() && row.address_operand.is_none());
                        if let Some(expected) = expected {
                            assert_eq!(row.status, DecodeStatus::Decoded, "{word:08x}");
                            assert_eq!(row.text, expected, "{word:08x}");
                            allocated += 1;
                        } else {
                            assert_ne!(row.status, DecodeStatus::Decoded, "{word:08x}");
                        }
                        cases += 1;
                    }
                }
            }
        }
    }
    assert_eq!(allocated, 1476);
    cases + check_advsimd_copy_reference_boundary()
}

fn check_advsimd_copy_reference_boundary() -> usize {
    // Reserved one-lane DUP and narrow INS, then their wide controls,
    // B to the final NOP, and a separate NOP between branch and target.
    let words = [
        0x0e08_07e3u32,
        0x0e01_1fe3,
        0x4e08_07e3,
        0x4e01_1fe3,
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
    let rows = editor.code_rows(5).unwrap();
    assert_eq!(rows.len(), 5);
    for (index, row) in rows[..4].iter().enumerate() {
        assert_eq!(row.offset.get(), index as u64 * 4);
        assert_eq!(row.instruction.bytes(), words[index].to_le_bytes());
        assert_eq!(
            row.instruction.status,
            if index < 2 {
                DecodeStatus::InvalidEncoding
            } else {
                DecodeStatus::Decoded
            }
        );
        assert!(row.branch_target().is_none() && row.operand.is_none());
    }
    assert_eq!(rows[2].instruction.text, "dup v3.2d, v31.d[0]");
    assert_eq!(rows[3].instruction.text, "mov v3.b[0], wzr");
    let branch = FileOffset::new(0x10);
    let target = FileOffset::new(0x18);
    assert_eq!(rows[4].offset, branch);
    editor
        .dispatch(Command::FollowBranch(rows[4].branch_number.unwrap()))
        .unwrap();
    assert_eq!(editor.cursor(), target);
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(0));
    editor.dispatch(Command::Goto(target)).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        editor.step_search(1024).unwrap(),
        Some(SearchProgress::Found(branch))
    );
    assert_eq!(
        editor.reference_hit().unwrap().bytes(),
        words[4].to_le_bytes()
    );
    1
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
        .chain(include_str!("aarch64-fixed-fields.tsv").lines())
        .chain(include_str!("aarch64-system.tsv").lines())
        .chain(include_str!("aarch64-pmu-gic.tsv").lines())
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
        .chain(include_str!("aarch64-sve-forms.tsv").lines())
        .chain(include_str!("aarch64-sme-groups.tsv").lines())
        .chain(include_str!("aarch64-fp8-conversions.tsv").lines())
        .chain(include_str!("aarch64-matrix-multiply.tsv").lines())
        .chain(include_str!("aarch64-sve-vector-multiply.tsv").lines())
        .chain(include_str!("aarch64-sve-immediate-arithmetic.tsv").lines())
        .chain(include_str!("aarch64-sve-fp-vector-multiply.tsv").lines())
        .chain(include_str!("aarch64-sve-complex-add.tsv").lines())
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
        if matches!(family, "a64-pmuv3" | "a64-gicv3") {
            let encodings = assemble(
                source,
                DecodeMode::Aarch64,
                Endian::Little,
                VirtualAddress::new(0x1000),
                |_| None,
            )
            .unwrap_or_else(|error| panic!("{source}: {error}"));
            assert_eq!(encodings, [bytes], "{source}");
            cases += 1;
        }
        if matches!(
            family,
            "a64-system"
                | "a64-pmuv3"
                | "a64-gicv3"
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
            || family.starts_with("a64-fp8-")
            || family.starts_with("a64-matrix-")
            || family.starts_with("a64-sve-vector-multiply-")
            || family == "a64-sve-immediate-arithmetic"
            || family == "a64-sve-fp-vector-multiply"
            || family == "a64-sve-complex-add"
            || family.starts_with("a64-advsimd-arrangement-")
            || family.starts_with("a64-advsimd-immediate-")
            || family.starts_with("a64-advsimd-multiply-")
            || family.starts_with("a64-sve-compare-reduce-")
            || family.starts_with("a64-lsui-")
            || family.starts_with("a64-fixed-")
            || family == "a64-vector-product"
            || family == "a64-sve-forms"
            || family == "a64-sme-groups"
            || family == "a64-special-memory"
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
    cases
        + check_reserved_pstate_selectors()
        + check_system_reference_boundary()
        + check_extension_reference_boundary(include_str!("aarch64-pmu-gic.tsv"))
        + check_extension_reference_boundary(concat!(
            include_str!("aarch64-fp8-conversions.tsv"),
            include_str!("aarch64-matrix-multiply.tsv")
        ))
        + check_extension_reference_boundary(include_str!("aarch64-sve-vector-multiply.tsv"))
        + check_extension_reference_boundary(include_str!("aarch64-sve-immediate-arithmetic.tsv"))
        + check_extension_reference_boundary(include_str!("aarch64-sve-fp-vector-multiply.tsv"))
        + check_extension_reference_boundary(include_str!("aarch64-sve-complex-add.tsv"))
}

fn check_extension_reference_boundary(fixture: &str) -> usize {
    let bytes: Vec<u8> = fixture
        .lines()
        .filter(|row| !row.starts_with('#'))
        .flat_map(|row| word_bytes(row.split('\t').nth(1).unwrap()))
        .collect();
    // Leave room for the following branch in each bounded Decode viewport.
    bytes
        .chunks(4 * (hiewbie_core::MAX_CODE_ROWS - 1))
        .map(check_extension_reference_bytes)
        .sum()
}

fn check_extension_reference_bytes(source: &[u8]) -> usize {
    use hiewbie_core::{ReferenceKind, ReferenceListProgress};

    let mut bytes = source.to_vec();
    let branch = FileOffset::new(bytes.len() as u64);
    bytes.extend(
        [0x1400_0002u32, 0xd503_201f, 0xd503_201f]
            .into_iter()
            .flat_map(u32::to_le_bytes),
    );
    for (bytewise, budget) in [(false, 1), (false, 17), (true, 13)] {
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        editor.dispatch(Command::SetRaw(true)).unwrap();
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::Aarch64)))
            .unwrap();
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        let rows = editor.code_rows((branch.get() / 4 + 1) as usize).unwrap();
        assert_eq!(rows.last().unwrap().offset, branch);
        assert!(rows[..rows.len() - 1].iter().all(|row| {
            row.instruction.length == 4 && row.branch_target().is_none() && row.operand.is_none()
        }));
        if bytewise {
            editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
        }
        let target = FileOffset::new(branch.get() + 8);
        editor.dispatch(Command::Goto(target)).unwrap();
        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: None,
            })
            .unwrap();
        for _ in 0..=bytes.len() {
            if editor.step_reference_list(budget).unwrap() == ReferenceListProgress::Complete {
                break;
            }
        }
        let list = editor.reference_list().unwrap();
        assert_eq!(list.progress(), ReferenceListProgress::Complete);
        let [hit] = list.hits() else {
            panic!("expected only the branch after the extension instructions");
        };
        assert_eq!(hit.kind, ReferenceKind::Branch);
        assert_eq!(hit.source.offset, branch);
        assert_eq!(hit.bytes(), 0x1400_0002u32.to_le_bytes());
        assert_eq!(editor.cursor(), target);
    }
    3
}

pub fn check_register_offset_and_prefetch() -> usize {
    let mode = DecodeMode::Aarch64;
    let pc = VirtualAddress::new(0x1000);
    let mut cases = 0;
    // Cross-checked with LLVM objdump 23.1.6 for all 512 words. In each row,
    // size selects the transfer width and opc selects the operation and register.
    let integer_transfers = [
        ["strb w3", "ldrb w3", "ldrsb x3", "ldrsb w3"],
        ["strh w3", "ldrh w3", "ldrsh x3", "ldrsh w3"],
        ["str w3", "ldr w3", "ldrsw x3", ""],
        ["str x3", "ldr x3", "prfm pldl2strm", ""],
    ];
    let simd_transfers = [
        ["str b3", "ldr b3", "str q3", "ldr q3"],
        ["str h3", "ldr h3", "", ""],
        ["str s3", "ldr s3", "", ""],
        ["str d3", "ldr d3", "", ""],
    ];
    for (vector, transfers) in [(0, integer_transfers), (1, simd_transfers)] {
        for (size, operations) in (0u32..).zip(transfers) {
            for (opcode, operation) in (0u32..).zip(operations) {
                for (option, extend) in (0..).zip(["", "", "uxtw", "lsl", "", "", "sxtw", "sxtx"]) {
                    for scaled in 0..2 {
                        let word = 0x3822_0be3u32
                            | (size << 30)
                            | (vector << 26)
                            | (opcode << 22)
                            | (option << 13)
                            | (scaled << 12);
                        let bytes = word.to_le_bytes();
                        let row = decode_one(&bytes, pc, mode, Endian::Little).unwrap();
                        assert_eq!(row.bytes(), bytes);
                        assert_eq!(row.address_operand, None);
                        assert!(row.direct_branch.is_none());
                        if operation.is_empty() || extend.is_empty() {
                            assert_ne!(row.status, DecodeStatus::Decoded, "{word:08x}");
                        } else {
                            let index = if option & 1 == 0 { "w2" } else { "x2" };
                            let shift = if vector == 1 && opcode >= 2 { 4 } else { size };
                            let operand = match (scaled, extend) {
                                (1, _) => format!("[sp, {index}, {extend} #{shift}]"),
                                (_, "lsl") => format!("[sp, {index}]"),
                                _ => format!("[sp, {index}, {extend}]"),
                            };
                            assert_eq!(row.status, DecodeStatus::Decoded, "{word:08x}");
                            assert_eq!(row.text, format!("{operation}, {operand}"), "{word:08x}");
                        }
                        cases += 1;
                    }
                }
            }
        }
    }

    // Arm DDI 0602's operation table is shared by the four addressing forms.
    // The IR alias is limited to the unsigned immediate form. The full numeric
    // hint range remains available in the literal form.
    let named_hints = [
        "pldl1keep",
        "pldl1strm",
        "pldl2keep",
        "pldl2strm",
        "pldl3keep",
        "pldl3strm",
        "pldslckeep",
        "pldslcstrm",
        "plil1keep",
        "plil1strm",
        "plil2keep",
        "plil2strm",
        "plil3keep",
        "plil3strm",
        "plislckeep",
        "plislcstrm",
        "pstl1keep",
        "pstl1strm",
        "pstl2keep",
        "pstl2strm",
        "pstl3keep",
        "pstl3strm",
        "pstslckeep",
        "pstslcstrm",
    ];
    let target = VirtualAddress::new(0x1004);
    for (selector, mnemonic, address) in [
        (0xd800_0020u32, "prfm", "0x1004"),
        (0xf980_07e0, "prfm", "[sp, #0x8]"),
        (0xf880_13e0, "prfum", "[sp, #0x1]"),
        (0xf8a2_4be0, "prfm", "[sp, w2, uxtw]"),
    ] {
        for hint in 0..32 {
            let bytes = (selector | hint).to_le_bytes();
            let row = decode_one(&bytes, pc, mode, Endian::Little).unwrap();
            let name = match (selector, hint) {
                (0xf980_07e0, 24) => "ir".to_owned(),
                (0xf8a2_4be0, 24..=31) => {
                    let operation = match hint & 7 {
                        0 => "pldkeep".to_owned(),
                        1 => "pstkeep".to_owned(),
                        4 => "pldstrm".to_owned(),
                        5 => "pststrm".to_owned(),
                        numeric => format!("#{numeric}"),
                    };
                    assert_eq!(row.text, format!("rprfm {operation}, x2, [sp]"));
                    String::new()
                }
                (_, 0..=23) => named_hints[hint as usize].to_owned(),
                _ => format!("#{hint:#x}"),
            };
            assert_eq!(row.status, DecodeStatus::Decoded);
            assert_eq!(row.bytes(), bytes);
            assert!(row.direct_branch.is_none());
            assert_eq!(
                row.address_operand,
                (selector == 0xd800_0020).then_some(AddressOperand::Memory(target))
            );
            if !name.is_empty() {
                assert_eq!(row.text, format!("{mnemonic} {name}, {address}"));
            }
            if selector == 0xd800_0020 {
                let encodings = assemble(&row.text, mode, Endian::Little, pc, |_| None).unwrap();
                assert_eq!(encodings, [bytes]);
                cases += 1;
            }
            for length in 1..4 {
                let tail = decode_one(&bytes[..length], pc, mode, Endian::Little).unwrap();
                assert_eq!(tail.bytes(), &bytes[..length]);
                assert_eq!(tail.status, DecodeStatus::Truncated);
                cases += 1;
            }
            cases += 1;
        }
    }
    for source in ["prfm #-1, 0x1004", "prfm #32, 0x1004"] {
        assert!(matches!(
            assemble(source, mode, Endian::Little, pc, |_| None),
            Err(AssemblyError::OutOfRange(_))
        ));
        cases += 1;
    }
    assert!(matches!(
        assemble("prfm ir, 0x1004", mode, Endian::Little, pc, |_| None),
        Err(AssemblyError::UnsupportedForm(_))
    ));
    cases + 1 + check_prefetch_references()
}

fn check_prefetch_references() -> usize {
    // All five-bit hints refer to the same file byte. Aligned F6 uses the
    // non-rendering decoder path and must find each original instruction.
    let words: Vec<_> = (0..32)
        .map(|hint| 0xd800_0000u32 | ((64 - hint) << 5) | hint)
        .collect();
    let mut bytes: Vec<_> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    bytes.resize(256, 0);
    bytes.extend_from_slice(&0xd503_201fu32.to_le_bytes());
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    editor.dispatch(Command::SetRaw(true)).unwrap();
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::Aarch64)))
        .unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
        .dispatch(Command::Goto(FileOffset::new(256)))
        .unwrap();
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: Some(false),
        })
        .unwrap();
    let progress = (0..64)
        .map(|_| editor.step_reference_list(64).unwrap())
        .find(|progress| *progress != hiewbie_core::ReferenceListProgress::Scanning);
    assert_eq!(
        progress,
        Some(hiewbie_core::ReferenceListProgress::Complete)
    );
    let hits = editor.reference_list().unwrap().hits();
    assert_eq!(hits.len(), words.len());
    for (index, (hit, word)) in hits.iter().zip(&words).enumerate() {
        assert_eq!(hit.source.offset, FileOffset::new(index as u64 * 4));
        assert_eq!(hit.bytes(), word.to_le_bytes());
        assert_eq!(hit.kind, hiewbie_core::ReferenceKind::PcRelative);
    }
    words.len()
}

fn check_system_reference_boundary() -> usize {
    // TLBIP, odd Rt, DC ZVA, numeric SYS, B to offset 0x18, and two NOPs.
    let words = [
        0xd548_8120u32,
        0xd548_8121,
        0xd50b_7423,
        0xd508_8300,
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
    let rows = editor.code_rows(5).unwrap();
    for (row, status) in rows.iter().zip([
        DecodeStatus::Decoded,
        DecodeStatus::InvalidEncoding,
        DecodeStatus::Decoded,
        DecodeStatus::Decoded,
    ]) {
        assert_eq!(row.instruction.status, status);
        assert_eq!(row.instruction.bytes().len(), 4);
        assert!(row.branch_target().is_none());
        assert!(row.operand.is_none());
    }
    assert_eq!(rows[4].offset, FileOffset::new(0x10));
    editor
        .dispatch(Command::Goto(FileOffset::new(0x18)))
        .unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        editor.step_search(1024).unwrap(),
        Some(SearchProgress::Found(FileOffset::new(0x10)))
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

pub fn check_mops() -> usize {
    let mode = DecodeMode::Aarch64;
    let pc = VirtualAddress::new(0x1000);
    let mut allocated = [false; 128];
    let mut cases = 0;
    for row in include_str!("aarch64-mops.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let (storage, source) = row.split_once('\t').unwrap();
        let bytes = word_bytes(storage);
        let word = u32::from_le_bytes(bytes);
        let selector = (((word >> 26) & 1) << 6) | (((word >> 22) & 3) << 4) | ((word >> 12) & 15);
        assert!(!allocated[selector as usize], "{source}");
        allocated[selector as usize] = true;
        let decoded = decode_one(&bytes, pc, mode, Endian::Little).unwrap();
        assert_eq!(decoded.status, DecodeStatus::Decoded, "{source}");
        assert_eq!(decoded.text, source);
        assert_eq!(decoded.bytes(), bytes);
        assert!(decoded.address_operand.is_none() && decoded.direct_branch.is_none());
        cases += 1;
        for len in 1..4 {
            let tail = decode_one(&bytes[..len], pc, mode, Endian::Little).unwrap();
            assert_eq!(tail.status, DecodeStatus::Truncated);
            assert_eq!(tail.bytes(), &bytes[..len]);
            cases += 1;
        }

        let mnemonic = source.split_once(' ').unwrap().0;
        let copy = mnemonic.starts_with("cpy");
        let register_mask = (31 << 16) | (31 << 5) | 31;
        for (destination, count, input, overlap, r31_copy, r31_set) in [
            (24, 30, 17, false, false, false),
            (31, 2, 1, false, true, true),
            (0, 31, 1, false, true, true),
            (0, 2, 31, false, true, false),
            (0, 0, 1, true, false, false),
            (0, 2, 0, true, false, false),
            (0, 2, 2, true, false, false),
            (31, 31, 31, true, true, true),
        ] {
            let raw = ((word & !register_mask) | (input << 16) | (count << 5) | destination)
                .to_le_bytes();
            let x = |number| {
                if number == 31 {
                    "xzr".to_owned()
                } else {
                    format!("x{number}")
                }
            };
            let (destination, count, input) = (x(destination), x(count), x(input));
            let mut expected = if copy {
                format!("{mnemonic} [{destination}]!, [{input}]!, {count}!")
            } else {
                format!("{mnemonic} [{destination}]!, {count}!, {input}")
            };
            if overlap {
                expected.push_str(" ; constrained-unpredictable register overlap");
            }
            if if copy { r31_copy } else { r31_set } {
                expected.push_str(" ; constrained-unpredictable register 31");
            }
            let decoded = decode_one(&raw, pc, mode, Endian::Little).unwrap();
            assert_eq!(decoded.status, DecodeStatus::Decoded, "{expected}");
            assert_eq!(decoded.text, expected);
            assert_eq!(decoded.bytes(), raw);
            assert!(decoded.address_operand.is_none() && decoded.direct_branch.is_none());
            cases += 1;
        }
    }
    assert_eq!(allocated.iter().filter(|&&valid| valid).count(), 120);
    for (selector, valid) in (0u32..).zip(allocated) {
        for size in 0..4 {
            let word = 0x1901_0440
                | (size << 30)
                | ((selector >> 6) << 26)
                | (((selector >> 4) & 3) << 22)
                | ((selector & 15) << 12);
            let raw = word.to_le_bytes();
            let decoded = decode_one(&raw, pc, mode, Endian::Little).unwrap();
            let expected = if size == 0 && valid {
                DecodeStatus::Decoded
            } else {
                DecodeStatus::InvalidEncoding
            };
            assert_eq!(decoded.status, expected, "{word:08x}");
            assert_eq!(decoded.bytes(), raw);
            assert!(decoded.address_operand.is_none() && decoded.direct_branch.is_none());
            cases += 1;
        }
    }

    // CPYFP, SETP, a reserved SET option, an adjacent LSUI atomic, and B #8.
    let words = [
        0x1901_0440u32,
        0x19c2_0420,
        0x19c2_c420,
        0x1935_07a3,
        0x1400_0002,
        0xd503_201f,
        0xd503_201f,
    ];
    let bytes = words.into_iter().flat_map(u32::to_le_bytes).collect();
    let mut editor = raw_address_editor(bytes, mode, pc);
    editor.dispatch(Command::Goto(FileOffset::new(24))).unwrap();
    editor.dispatch(Command::FindReferences).unwrap();
    assert_eq!(
        editor.step_search(1024).unwrap(),
        Some(SearchProgress::Found(FileOffset::new(16)))
    );
    cases + 1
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

pub fn check_sys_aliases() -> usize {
    let mode = DecodeMode::Aarch64;
    let address = VirtualAddress::new(0x1000);
    let mut cases = 0;
    for row in include_str!("aarch64-sys.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let [bytes, operand, name]: [&str; 3] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let word = u32::from_le_bytes(word_bytes(bytes));
        assert_eq!(word & 31, 31);
        for register in 0..32 {
            let raw = ((word & !31) | register).to_le_bytes();
            let expected = if register == 31 {
                name.to_owned()
            } else if operand == "x" {
                format!("{}x{register}", name.strip_suffix("xzr").unwrap())
            } else {
                assert_eq!(operand, "none");
                let op1 = (word >> 16) & 7;
                let crn = (word >> 12) & 15;
                let crm = (word >> 8) & 15;
                let op2 = (word >> 5) & 7;
                format!("sys #0x{op1:x}, c{crn}, c{crm}, #0x{op2:x}, x{register}")
            };
            let decoded = decode_one(&raw, address, mode, Endian::Little).unwrap();
            assert_eq!(
                decoded.status,
                DecodeStatus::Decoded,
                "{row}, Rt={register}"
            );
            assert_eq!(decoded.text, expected, "{row}, Rt={register}");
            assert_eq!(decoded.bytes(), raw);
            assert!(decoded.direct_branch.is_none());
            assert!(decoded.address_operand.is_none());
            cases += 1;
        }
        let raw = word.to_le_bytes();
        for len in 1..4 {
            let decoded = decode_one(&raw[..len], address, mode, Endian::Little).unwrap();
            assert_eq!(decoded.status, DecodeStatus::Truncated);
            assert_eq!(decoded.bytes(), &raw[..len]);
            cases += 1;
        }
    }
    // Same geometry as known aliases, but different class, unallocated selector,
    // or an operation without an nXS variant in the pinned allocation.
    for (word, expected) in [
        (0xd528_7803u32, "sysl x3, #0x0, c7, c8, #0x0"),
        (0xd508_78a0, "sys #0x0, c7, c8, #0x5, x0"),
        (0xd50e_919f, "sys #0x6, c9, c1, #0x4, xzr"),
    ] {
        let raw = word.to_le_bytes();
        let decoded = decode_one(&raw, address, mode, Endian::Little).unwrap();
        assert_eq!(decoded.status, DecodeStatus::Decoded, "{word:08x}");
        assert_eq!(decoded.text, expected);
        assert_eq!(decoded.bytes(), raw);
        assert!(decoded.direct_branch.is_none());
        assert!(decoded.address_operand.is_none());
        cases += 1;
    }
    assert_eq!(cases, 237 * 35 + 3);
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

pub fn check_address_domain() -> usize {
    use hiewbie_core::{ReferenceKind, ReferenceListProgress};

    let mode = DecodeMode::Aarch64;
    let last_start = u64::MAX - 3;
    let base = VirtualAddress::new(u64::MAX - 15);
    let target = FileOffset::new(8);
    // LLVM MC 23.1.6, aarch64-none-elf: B #-4, LDR X3, #-4,
    // ADR X0, #-6, and NOP. The final three starts cannot hold a word.
    let mut cases = 0;
    for word in [0x17ff_ffffu32, 0x58ff_ffe3, 0x50ff_ffc0, 0xd503_201f] {
        let bytes = word.to_le_bytes();
        for start in last_start - 1..=u64::MAX {
            for len in 1..=bytes.len() {
                let row = decode_one(
                    &bytes[..len],
                    VirtualAddress::new(start),
                    mode,
                    Endian::Little,
                )
                .unwrap();
                let expected = if len < 4 {
                    DecodeStatus::Truncated
                } else if start > last_start {
                    DecodeStatus::Unsupported
                } else {
                    DecodeStatus::Decoded
                };
                assert_eq!(row.status, expected, "{word:08x} at {start:x}, {len} bytes");
                assert_eq!(row.bytes(), &bytes[..len]);
                if expected != DecodeStatus::Decoded {
                    assert!(row.direct_branch.is_none());
                    assert!(row.address_operand.is_none());
                }
                cases += 1;
            }
        }
    }

    let mut bytes = vec![0; 24];
    let branch = 0x17ff_ffffu32.to_le_bytes();
    bytes[12..16].copy_from_slice(&branch);
    let mut editor = raw_address_editor(bytes.clone(), mode, base);
    let source = FileOffset::new(12);
    editor.dispatch(Command::Goto(source)).unwrap();
    let rows = editor.code_viewport(source, 3).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].instruction.bytes(), branch);
    assert_eq!(rows[0].branch_number, Some(1));
    for row in &rows[1..] {
        assert!(!row.mapped);
        assert_eq!(row.mode, None);
        assert_eq!(row.instruction.status, DecodeStatus::Data);
        assert!(
            row.instruction
                .text
                .contains("raw base plus file offset overflows")
        );
        assert_eq!(row.instruction.address.get(), row.offset.get());
        assert_eq!(row.instruction.bytes(), [0; 4]);
        assert!(row.branch_number.is_none());
    }
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), target);
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), source);
    cases += 3;

    // Only the ADR before the boundary can be a reference source. The
    // second ADR is visible as four bytes at an unaligned file position.
    let adr = 0x1000_0020u32.to_le_bytes(); // ADR X0, #4
    let crossing = 0x50ff_ffc0u32.to_le_bytes();
    bytes[4..8].copy_from_slice(&adr);
    bytes[12..14].fill(0);
    bytes[14..18].copy_from_slice(&crossing);
    let mut editor = raw_address_editor(bytes, mode, base);
    let source = FileOffset::new(14);
    editor.dispatch(Command::Goto(source)).unwrap();
    let rows = editor.code_viewport(source, 3).unwrap();
    assert_eq!(rows[0].instruction.status, DecodeStatus::Unsupported);
    assert_eq!(rows[0].instruction.bytes(), crossing);
    assert!(rows[0].operand.is_none());
    assert!(rows[0].branch_number.is_none());
    assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
    assert_eq!(editor.cursor(), source);
    cases += 1;

    for (toggle_alignment, budget) in [(false, 1), (true, 1), (false, 64)] {
        if toggle_alignment {
            editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
        }
        editor.dispatch(Command::Goto(target)).unwrap();
        editor
            .dispatch(Command::OpenReferenceList {
                scope: None,
                raw_pointers: Some(false),
            })
            .unwrap();
        let completion = (0..32)
            .map(|_| editor.step_reference_list(budget).unwrap())
            .find(|progress| *progress != ReferenceListProgress::Scanning);
        assert_eq!(completion, Some(ReferenceListProgress::Complete));
        let hits = editor.reference_list().unwrap().hits();
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].source.offset, FileOffset::new(4));
        assert_eq!(hits[0].kind, ReferenceKind::PcRelative);
        assert_eq!(hits[0].bytes(), adr);
        assert_eq!(editor.cursor(), target);
        cases += 1;
    }
    editor
        .dispatch(Command::SetRawBase(VirtualAddress::new(0)))
        .unwrap();
    assert!(editor.reference_list().is_none());

    // The identical pointer pattern crosses the selected address domain at
    // offset 13, despite all its bytes being present in the raw file.
    let mut bytes = vec![0; 24];
    let needle = (base.get() + target.get()).to_le_bytes();
    bytes[..8].copy_from_slice(&needle);
    bytes[13..21].copy_from_slice(&needle);
    let mut editor = raw_address_editor(bytes, mode, base);
    editor.dispatch(Command::ToggleReferenceAlignment).unwrap();
    editor.dispatch(Command::Goto(target)).unwrap();
    editor
        .dispatch(Command::OpenReferenceList {
            scope: None,
            raw_pointers: Some(true),
        })
        .unwrap();
    let completion = (0..32)
        .map(|_| editor.step_reference_list(64).unwrap())
        .find(|progress| *progress != ReferenceListProgress::Scanning);
    assert_eq!(completion, Some(ReferenceListProgress::Complete));
    let hits = editor.reference_list().unwrap().hits();
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].source.offset, FileOffset::new(0));
    assert_eq!(hits[0].kind, ReferenceKind::RawPointer);
    assert_eq!(hits[0].bytes(), needle);
    assert_eq!(editor.cursor(), target);
    cases + 1
}

fn raw_address_editor(
    bytes: Vec<u8>,
    mode: DecodeMode,
    base: VirtualAddress,
) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
    for command in [
        Command::SetRaw(true),
        Command::SetDecodeMode(Some(mode)),
        Command::SetRawBase(base),
        Command::SetMode(ViewMode::Code),
    ] {
        editor.dispatch(command).unwrap();
    }
    editor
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
