# Code, assembly, patch, and instruction-search acceptance

This evidence closes the finite acceptance scope of
[#210](https://github.com/stokaro/hiewbie/issues/210). It does not promote the
broader compatibility rows to complete: exhaustive decoder profiles, the full
HIEW assembly grammar, wider AArch64 extension coverage, and remaining dialog
and release matrices retain their own recorded gaps.

All inspected executable fixtures are generated or source-built. Licensed
HIEW observations are retained only as sanitized behavior and cell evidence;
they are not production fixtures. AArch64 assembly and semantic matching are
hiewbie features, not claims about HIEW 8.63.

Traceability: `UI-003`, `UI-008`, `UI-011`, `ASM-001` through `ASM-008`,
`EDIT-005`, `EDIT-008`, `EDIT-009`, `EDIT-011`, `KEY-005`, `KEY-006`,
`SEARCH-001`, `SEARCH-002`, `TEST-004`, and `TEST-005`.

## Acceptance trace

| Acceptance area | Regression and contract evidence | Closed boundary |
| --- | --- | --- |
| Code viewport and executable dialogs | [Decode commands](../commands.md#resize-the-decode-opcode-column), [reference viewport](../reference/hiew-8.63.md#x86-decode-viewport), native `decode_*`, `code_*`, `universal_slice_picker_updates_the_actual_image_and_file_cursor`, `structure_list_reaches_last_command_and_handles_tiny_screens_and_detail_scroll`, and `native_filename_labels_preserve_undecodable_units_and_escape_controls` regressions in [terminal tests](../../crates/hiewbie/src/terminal/tests.rs) and [structure tests](../../crates/hiewbie/src/terminal/structure_tests.rs), plus [headless analysis](../../crates/hiewbie/tests/analysis_cli.rs) | Raw, mapped, overridden, and universal-member views; title/access/dirty/selection/target states; opcode sizing; PE import and NE ordinal labels; contextual bars and checked structure navigation; EOF, mixed code/data, invalid rows, explicit resynchronization, bounded backward uncertainty, escaped fields, and x86-16/32/64, Thumb, and AArch64 at 23x5, 80x25, and wider/taller sizes |
| x86 text assembly | [Published grammar](../x86-text-assembly.md), independent fixture rows in [`tests/fixtures`](../../tests/fixtures), `textual_forms_encode_independently_known_bytes`, `near_and_short_branches_use_the_actual_address_in_every_mode`, `malformed_and_unsupported_sources_return_specific_errors`, and the AVX/FMA candidate regressions in [core assembly tests](../../crates/hiewbie-core/src/assembly/tests.rs), with mapped/raw adapter tests in [analysis](../../crates/hiewbie-core/src/analysis_tests.rs) and [symbol navigation](../../crates/hiewbie-core/src/symbol_navigation_tests.rs) | Documented number, symbol, width, near/far, branch-size, prefix, alternate-encoding, AVX, and unsupported-form rules in all three x86 modes; independently expected bytes at raw and mapped addresses; range and ambiguity errors leave document and transaction state unchanged; third-party revision and license are explicit |
| AArch64 text assembly | [Published grammar and profile](../aarch64-text-assembly.md), LLVM-derived [assembly fixture](../../tests/fixtures/aarch64-assembly.tsv), all [AArch64 assembly corpus tests](../../crates/hiewbie-core/src/assembly/aarch64_tests.rs), mapped/raw and both-container-endian tests in [analysis](../../crates/hiewbie-core/src/analysis_tests.rs), [headless assembly](../../crates/hiewbie/tests/analysis_cli.rs), and `browser_assembly_uses_the_shared_instruction_span` in the [browser session tests](../../crates/hiewbie-web/src/session.rs) | One checked little-endian A64 word, documented aliases and pseudo-instructions, baseline and named extensions, branch/literal/page-relative addresses, range/alignment/register errors, instruction order independent of ELF data order, and equivalent native, headless, and browser bytes and failure invariants |
| Reversible instruction patching | [Decode assembler workflow](../commands.md#decode-assembler), all [shared patch tests](../../crates/hiewbie-core/src/command/assembly_patch_tests.rs), native [assembler tests](../../crates/hiewbie/src/terminal/assembly_tests.rs), browser `browser_reviews_exact_bytes_before_one_confirmed_overwrite` and related session tests, [Unix PTY replay](../../scripts/pty_smoke.py), and [Windows ConPTY replay](../../scripts/windows_prompt_smoke.ps1) | Seeded F2/Enter/Tab input, alternate preview and cancellation, explicit widening, unchanged short remainder, opt-in x86/A64 NOP fill, one undo boundary, exact undo/redo/discard, stale-review and read-only rejection, exact save/reopen with unrelated bytes preserved, contextual F2/F9 and Alt+F2, and shared headless/browser/macro replay |
| Semantic instruction search | [Search grammar and behavior](../commands.md#search), `instruction_search_*` tests in [core document tests](../../crates/hiewbie-core/src/tests.rs), mapped profile/data-boundary tests in [analysis](../../crates/hiewbie-core/src/analysis_tests.rs), [headless search tests](../../crates/hiewbie/tests/instruction_search_cli.rs), native `search_assembler_*` and highlight/history tests in [terminal tests](../../crates/hiewbie/src/terminal/tests.rs), browser `browser_instruction_search_keeps_slash_sequence_and_relative_semantics`, [Unix PTY replay](../../scripts/pty_smoke.py), and [Windows ConPTY replay](../../scripts/windows_prompt_smoke.ps1) | H19 source grammar, forced assembly, selected encodings, mixed Hex plus Asm, ByCmd/ByByte, exact sequence ranges, relative operands, both directions, inclusive block scope, bounded chunking, gaps/overlaps and mapped data, history/cancel/repeat/no-hit, invalidation after edits/profile/base/member changes, and native/headless/browser behavior for x86-16/32/64 and AArch64; unsupported assembly profiles stay explicit |

## Reference boundary

The independent interface uses the behavior captured in the
[HIEW 8.63 scenario inventory](../reference/hiew-8.63.md#differential-scenario-inventory)
without copying proprietary implementation or text.

| Scenario | Retained observation | Unobserved or intentional difference |
| --- | --- | --- |
| H18 | Checked direct/indirect branch labels, navigation return, import slots, and configured jump keys | Runtime register and loader-resolved destinations stay unavailable; hiewbie keeps target, stored slot, and metadata record as separate provenance |
| H19 | Licensed Search panel, nested assembler, slash source, encoding selection, and command/byte stepping | HIEW searched an unmapped ELF byte in the paired case; hiewbie semantic search intentionally skips unmapped and ambiguous bytes and selects the checked executable instruction. A mixed or explicit Hex query remains byte-exact |
| H20 | Seeded assembler, encoding choice, immediate confirmation, NOP action, Escape cancellation, and saved bytes | Explicit widening and before/after review are additive safety controls. Hiewbie preserves a short replacement's remainder by default and requires an explicit padding choice |
| H21 | Generated PE, ELF, Mach-O, and legacy header/table navigation, including malformed records | Unsupported optional records remain raw and navigable. Structure-specific screens retain documented partial rows outside #210 |
| H25 | Compact, 80-column, wide, tall, EOF, malformed, sparse, and bounded-read cases | PTY and ConPTY evidence establishes terminal cells and behavior, not font rendering or graphical caret shape |

Later paired Code and Fill runs measured field history, trim, and paste.
The [assembly review trace](assembly-review-acceptance.md) records those
comparisons and the remaining differences. Other prompt combinations and
the broader grammar retain their separate acceptance scopes.

## Decode instruction masks

[#1142](https://github.com/stokaro/hiewbie/issues/1142) exposed a missing
part of [#79](https://github.com/stokaro/hiewbie/issues/79) and this
acceptance trace for [#210](https://github.com/stokaro/hiewbie/issues/210).
In the [earlier source](https://github.com/stokaro/hiewbie/commit/0f5e8377571522dd48a00fe924cf964d4ef1af79)
F7 Asm sent every source item to the assembler. A native macOS PTY
reproduced the error at offset zero, as did the x64 Windows build of
the same tree. The [Windows reference](../reference/hiew-8.63.md#decode-mask-input)
records the key delivery controls and independently measured results.

Use the [generated return sequence](../../tests/fixtures/h19-instruction-masks.json)
in x86-16 Decode. It concatenates single-byte NOPs with near and far
returns, two little-endian immediates and IRET. The fixture and operand
arrays are original test data under the project license.

| Key sequence | Expected physical match in hiewbie | Length in bytes |
| --- | --- | --- |
| F7, F7, `*ret*`, Enter | 01h | 1 |
| Shift+F7 | 03h | 3 |
| Shift+F7 | 07h | 1 |
| Shift+F7 | 09h | 3 |
| Shift+F7 | 0Dh | 1 |
| Shift+F7 | 0Fh | 1 |

At 0Fh, another Shift+F7 keeps the hit. F7 opens Search immediately.
From 08h, repeat the test with and without F2 between the two F7 presses.

| Direction | HIEW 8.63, Enter then Shift+F7 | Hiewbie, Enter then Shift+F7 |
| --- | --- | --- |
| Forward | 09h then 0Dh | 09h then 0Dh |
| Backward | 09h then 0Dh | 07h then 03h, [approved H19-01](../ux-deviations.md#h19-01) |

Each mask item consumes a complete Decode row. A sequence can overlap
the preceding match. On `C2 03 00 C3 CB CF 90`, `*ret*/*ret*` returns
offset and length pairs (0, 4), (3, 2) and (4, 2), including under a
one-byte read budget. A run of 36 NOPs or INT3s occupies three rows
of 15, 15 and 6 bytes. A shorter scope clips the final row.

An assembly source still binds the selected encoding at each candidate
address. In particular, hiewbie retains its existing compiled slash
sequences without wildcards. The [command reference](../commands.md#search)
describes the two paths and Ctrl+Enter.

| Layer | Reproducible checks |
| --- | --- |
| [Core](../../crates/hiewbie-core/src/tests/instruction_masks.rs) | One-byte read budgets, operands and numeric width, sets, negation, branch keys, variable-length sequences, ByCmd and ByByte, both directions, block edges, gaps, aliases, data regions, truncated inputs, cancellation, stale settings, x86-16/32/64 and AArch64. ARM and Thumb rows in both byte orders, with IT blocks and 32-bit instructions, are compared with Decode. |
| [Native dialog](../../crates/hiewbie/src/terminal/tests.rs) | The `h19_` tests check immediate submission, prefill, a canceled draft, block scope, a prior Hex draft, the terminal row, both directions, Ctrl+Enter and Ctrl+J, scaled operands, and AArch64 register lists. |
| [Headless](../../crates/hiewbie/tests/instruction_search_cli.rs) | Exact offset and width output in both directions. The original bytes and timestamp survive. |
| [Browser session](../../crates/hiewbie-web/src/session.rs) and [Chromium replay](../../scripts/web_smoke.mjs) | The shared request covers repeat and a canceled scan. The packaged editor checks all six hits and a slash sequence. |
| [Unix PTY](../../scripts/pty_smoke.py) and [Windows consoles](../../scripts/windows_prompt_smoke.ps1) | `instruction_mask_search` and `asm-mask.bin` type the complete mask, read the selected offset from the title, check the silent repeat, reopen the draft, cancel, search backward and check the unchanged file. Both Windows archive profiles require the named scenario. |

### Forward mask observations

The [replay inputs](../../tests/fixtures/h19-forward-masks.json) pair
23 generated byte arrays with 113 searches. The byte arrays and masks
are original test data under the project license. The expected offsets
come from registered HIEW 8.63 on Windows x64, with the key delivery
and file checks described in the [reference notes](../reference/hiew-8.63.md#decode-mask-input).
Start each search from 00h in x86-16 Decode, raw base zero, whole file,
forward, by command. Open F7, F7 and submit the mask with Enter. Press
Shift+F7 for each additional observation.

On December 21, 2026, the reference replay covered all 113 queries at
both 80×25 and 100×35. Each size gave the same 141 offsets, 48 misses
and three stationary repeats at EOF. The probe checked the typed query
before Enter, required a normal exit and compared the full input and its
modification time. In 27 extra launches the reference title did not
appear within ten seconds. These attempts supplied no search result.
Each affected case ran again to completion in a new console. All 226
complete sequences matched the [Unix PTY replay](../../scripts/replay_h19_masks.py)
on [the mask fix](https://github.com/stokaro/hiewbie/pull/1143).

Each `hits` array lists physical byte offsets in decimal. The `end`
field records what happened after the final listed hit.

| Value | Meaning | Check |
| --- | --- | --- |
| `sample` | Recording stopped at a hit. | Compare the prefix. Further hits are possible. |
| `miss` | The next request displayed Target not found. | Require all hits. An empty array requires an initial miss. |
| `last-row` | Shift+F7 left the final row selected without an alert. | Require the last span to reach EOF and no additional match. The terminal test also checks the next F7. |

The [core test](../../crates/hiewbie-core/src/tests/instruction_masks.rs)
`h19_forward_replay_matches_the_observed_windows_offsets` reads one byte
per step. The [CLI replay](../../scripts/replay_h19_masks.py) checks 141
hits, 48 misses and three last-row cases in a supplied executable. It
also verifies the input bytes, size and modification time after each
query. On Unix, `--pty` adds 113 searches at each of 80×25 and 100×35.
Those runs check the visible query, title offsets, missing-target
alerts, reopening the mask after the last row, file contents and
terminal restoration. The [backward control](../ux-deviations.md#h19-01)
and forced assembly have separate tests.

## Finishing revision gates

The finishing pull request records the exact source revision and actual result
for each command. These checks are distinct evidence and are not interchangeable.

| Evidence | Finishing command or workflow |
| --- | --- |
| Repository gate | `cargo +1.90.0 xtask check` |
| Native Unix terminal | `python3 scripts/pty_smoke.py --binary target/debug/hiewbie` |
| Windows x64 terminal | `.github/workflows/rust.yml` Windows ConPTY job invoking `scripts/windows_prompt_smoke.ps1` through `scripts/run_conpty.ps1` |
| Browser | Pack the web editor, then `node scripts/web_smoke.mjs dist/hiewbie-web.zip google-chrome` |
