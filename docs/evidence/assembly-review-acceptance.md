# Assembly review and transaction acceptance

[Issue #682](https://github.com/stokaro/hiewbie/issues/682) covers ASM-002,
ASM-003, ASM-005, ASM-006, ASM-008 and TEST-005. This extends the
[Code acceptance trace](code-assembly-search-acceptance.md) for the published
[x86](../x86-text-assembly.md) and [A64](../aarch64-text-assembly.md) profiles.
The [H20 matrix](x86-8.63-family-matrix.md) records the x86 grammar checks
for [#681](https://github.com/stokaro/hiewbie/issues/681).

## Independent bytes

The [portable fixture](../../tests/fixtures/assembly_review_conformance.rs)
uses a generated ELF with two file offsets, 100h and 104h. In raw mode the
base is 1000h. In mapped mode PT_LOAD starts at 1120h at offset 100h. The
target stays at 1138h. Each x86 mode uses an explicit decoder selection. A64
instructions remain little-endian in either ELF data order.

| Source PC | x86-16, x86-32 and x86-64 `jmps 1138` | A64 `b 1138` |
| --- | --- | --- |
| Raw 1100h | EB 36 | 0E 00 00 14 |
| Raw 1104h | EB 32 | 0D 00 00 14 |
| Mapped 1120h | EB 16 | 06 00 00 14 |
| Mapped 1124h | EB 12 | 05 00 00 14 |

Apple Clang 21.0.0 (clang-2100.4.1.1) produced the expected bytes separately.
Use `clang -cc1as -triple x86_64-unknown-linux-gnu -filetype obj -o sample.o -`
with `.text` and one of `.code16`, `.code32` or `.code64`. At each of
`.org 0`, `.org 4`, `.org 32` and `.org 36`, emit `jmp dest`. Finish with
`.org 0x38` and `dest:`. Repeat with `aarch64-unknown-linux-gnu`, no code
directive and `b dest`. Read two or four bytes at those offsets in the
ELF .text section. The tests use literal answers and require no assembler.

All 20 cases compare the address, file range, original and replacement bytes,
untouched document and generation before applying. They then compare the
entire edited image, cursor, dirty state, one Undo and one Redo. The
[core patch suite](../../crates/hiewbie-core/src/command/assembly_patch_tests.rs)
also checks signed short displacements −128 and +127, A64 displacements
−128 MiB and +128 MiB less four bytes, the first invalid value on either
side and misalignment. Refusals include malformed and ambiguous input,
unresolved names, a register unavailable in the selected mode, a missing
candidate and an empty span. A completed mark and a dirty transaction with
both Undo and Redo pending survive the refusals.

## Interaction evidence

| Path | Observable result |
| --- | --- |
| [Native assembler](../../crates/hiewbie/src/terminal/assembly_tests.rs) | Enter accepts a fitting default immediately. Ctrl+P shows the ISA, PC, length and bytes before confirmation. Escape cancels the preview. Widening and padding require explicit input. With and without a completed mark, the displayed x86 `F8 90` and A64 `04 00 00 14 1F 20 03 D5` affect exactly the reviewed span in one edit. |
| [Nested fields](../../crates/hiewbie/src/terminal/tests.rs) | Alt+F2 without a mark inserts the architecture NOP. A completed mark opens Fill. Search and Fill append an accepted instruction to the parent draft. Esc returns to the correct field. A diagnostic keeps the draft available for correction. |
| [Unix PTY](../../scripts/pty_smoke.py) and [Windows ConPTY](../../scripts/windows_prompt_smoke.ps1) | Exercise encoding selection, review, cancel, Undo/Redo, F9 and exact reopened bytes. The recording contains only the accepted edit. The headless replay leaves its input intact. |
| [CLI](../../crates/hiewbie/tests/analysis_cli.rs) and [packaged browser](../../scripts/web_smoke.mjs) | The CLI checks alternatives, raw base and both A64 ELF data orders. Chromium checks variant review, explicit widening and padding, refusals, Undo/Redo and the patched download. |

For H19, the [licensed Search observations](../reference/hiew-8.63.md)
record F2 bitness, F4 selection, appending `90` and Esc retaining it. For
H20, the [paired Code](hiew-8.63-windows-assembly-block-prompts.json) and
[paired Fill](hiew-8.63-windows-fill-prompts.json) runs cover trimming,
history and paste. Both Fill assemblers append `F8` for `clc`. Hiewbie
retains Code history, supports Ctrl+V and stages a fill until F9. Explicit
review and widening are additional controls. These comparisons establish
the recorded field and byte behavior only. Exact diagnostic wording and
other instruction families have no blanket equivalence claim.

## Reproduction and scope

At `98737ecedbe9c48892228c5ee2eefa28dff65109` the following checks passed.

- On macOS arm64, `cargo test --locked -p hiewbie-core --test assembly_review`,
  the 24 core `assembly_patch` tests and 21 native tests filtered by
  `assembly_tests`, `block_fill_assembles` and `search_assembler`.
- The [shared replay](../../fuzz/replay/src/lib.rs) ran 692,486 cases each
  natively and in WebAssembly on Node v24.22.3, including the 20 cases above.
- The same production sources passed the macOS PTY cases `instruction_patch`,
  `aarch64_instruction_patch`, `tab_assembly`, `search_assembly_workflow`
  and `block_fill` and the packaged Chromium checks.

The [native workflow](../../.github/workflows/rust.yml) runs the portable
test on each native workspace runner. The [release acceptance issue](https://github.com/stokaro/hiewbie/issues/98)
still requires results for every actual artifact and host. A workspace run,
a Node replay and a packaged terminal or browser run establish separate facts.
