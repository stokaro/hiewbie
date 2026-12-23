# ARM profile acceptance

The project owner confirmed the [ISA-003 and ISA-004 scope](../compatibility.md)
on 2026-12-16 for [#680](https://github.com/stokaro/hiewbie/issues/680).
The [ARMv6](../arm-revision-coverage.md#armv6-baseline-inventory) and
[Armv8.0-A](../aarch64-decode-coverage.md#armv80-a-baseline-inventory)
inventories supply the family-by-family Decode cases for #217 and #211.
The following checks cover the remaining profile boundaries. No mandatory
case remains open in these two profiles.

## ISA-003

The ARMv6 reference is Arm DDI 0100I, chapters A3–A7. The
[editor regressions](../../crates/hiewbie-core/tests/arm_literal.rs) and
[shared ELF32 inputs](../../tests/fixtures/arm_mode_navigation_conformance.rs)
exercise both instruction states. Offsets and encoded values below are hexadecimal.

| Requirement and regression | Input and expected result | Native | WASM |
| --- | --- | --- | --- |
| Decode and exchange, `thumb_branch_mode_survives_the_end_of_an_elf_mapping_section` | A32 BLX, Thumb B and ADD PC in LE, BE32 and BE8 reach offset 110 outside the mapping section. The first target row is Thumb `movs r0, 0x7`. F6 and Return identify the original source. | Pass | Pass |
| Explicit mode, `arm_and_thumb_overrides_change_the_first_row_in_le_be32_and_be8` | At 104, halfwords 2007 and 46C0. Automatic, A32, Thumb, A32 and automatic yield lengths 2, 4, 2, 4 and 2 immediately. Check stored bytes, next offset and fixed cursor under each order. | Pass | Pass |
| Thumb IT extension, `returning_to_thumb_reference_hits_keeps_scanned_it_state` | Two ITT blocks beyond the lookbehind window branch to 58. Aligned and bytewise F6 recover EQ at 44 and NE at 4C in either instruction order. | Pass | Pass |
| Assembly, same override test | `mov r8, r8` gives `E1A08008` or `46C0` for the state of the row in each order. In ARMv6, `nop` is refused with `RequiresArm` and the version that adds it. The document stays clean at generation zero. | Pass | Pass |
| Search, `an_instruction_search_stays_in_the_regions_of_its_instruction_set` | The bytes of `mov r0, r0` in the Thumb region and those of `movs r0, 7` in the ARM region are no matches. | Pass | Pass |

For [#81](https://github.com/stokaro/hiewbie/issues/81) the
[capability review](../capabilities.md) evaluated the asm-rs ARM module and
LLVM ARM and Thumb targets at source level, and neither was enabled. The
[ARM and Thumb assembler](../arm-text-assembly.md) of
[#1236](https://github.com/stokaro/hiewbie/issues/1236) is original code. It
covers revision limits, PC bias, storage order, Thumb width selection and IT
blocks. The IT checks above concern supported Thumb extensions and do not
assign IT to classic ARMv6.

## ISA-004

A64 is a hiewbie requirement. The architecture references are Arm DDI 0487A.e
C4.1 for the [encoding classes](../aarch64-decode-coverage.md#armv80-a-baseline-inventory)
and [Arm DDI 0487 B2.9.2](https://developer.arm.com/documentation/ddi0487/latest)
for instruction order. The [assembly profile](../aarch64-text-assembly.md)
defines the accepted grammar. The [native tests](../../crates/hiewbie-core/tests/aarch64_decode.rs)
use the same [checks](../../tests/fixtures/aarch64_decode_conformance.rs) as WASM.

| Requirement and regression | Input and expected result | Native | WASM |
| --- | --- | --- | --- |
| Decode, `aarch64_versioned_baseline_and_extension_vectors` | [Baseline fields](../../tests/fixtures/aarch64-baseline-fields.tsv) and [controls](../../tests/fixtures/aarch64-control-fields.tsv) check allocated operands, reserved neighbors, four-byte spans and truncated tails. | Pass | Pass |
| Assembly, `aarch64_assembly_reproduces_independent_llvm_words` | All 2,951 [LLVM MC 23.1.6 vectors](../../tests/fixtures/aarch64-assembly.tsv) at their recorded PCs emit exactly one four-byte word matching the recorded file bytes. | Pass | Pass |
| Mode and PC, `aarch64_assembly_tracks_the_source_pc_in_both_elf_data_orders` | In [ELF64](../../tests/fixtures/aarch64_images.rs) of either data order, `b 140002018` at mapped PCs 140002000 and 140002004 produces `06 00 00 14` and `05 00 00 14`. Raw PCs 140002100 and 140002104 give `C6 FF FF 17` and `C5 FF FF 17`. All instructions stay little-endian. | Pass | Pass |
| Rejection, same PC test | Reject `b 0`, `b 140002001`, `adrp x0, @missing` and `movk w0, #1, lsl #20` at all eight positions. Preserve bytes, cursor, generation and clean state. | Pass | Pass |

Later revision fixtures cover specific forms. Full SVE, SVE2 and SME
coverage remains separate from the Armv8.0-A baseline.

## Reproduction

Tested revision `776ccd209fb7d2d7f9ec06058df52704f9b321e4` on native
macOS arm64 and in Node v24.22.3 using the
[WebAssembly replay procedure](../fuzzing.md). The native and WASM replays
each passed 695,440 deterministic cases, including 687,188 in the decoder
target. The counts include other architectures. The focused integration
suites passed 32 tests. This run covers the portable core. Platform archive
and browser interface qualification have separate checks.

```sh
cargo test --locked -p hiewbie-core --test aarch64_decode --test arm_literal
cargo run --locked --package hiewbie-fuzz-replay --bin replay
CARGO_TARGET_DIR=target cargo build --locked --release --manifest-path fuzz/wasm/Cargo.toml --target wasm32-unknown-unknown
cargo run --locked --package hiewbie-fuzz-replay --bin replay -- --write-corpus target/arm-replay-corpus
node fuzz/check-wasm.mjs target/wasm32-unknown-unknown/release/hiewbie_fuzz_wasm.wasm target/arm-replay-corpus
```
