# Post-8.63 compatibility inventory

HIEW 8.63 is hiewbie's permanent compatibility baseline. Later licensed
observations and public recordings are versioned parity targets for the
specific behavior they show. When a later observation supersedes an older UI
detail, use the later behavior for that screen while retaining the 8.63
functional evidence as a separate record. Where the source leaves behavior
unspecified, hiewbie defines a consistent UX without claiming original parity.
This inventory does not change the 8.63 acceptance state. The entries belong to
[#187](https://github.com/stokaro/hiewbie/issues/187) and
the parent [#183](https://github.com/stokaro/hiewbie/issues/183).

| Source and version | Implemented behavior | Evidence and design boundary |
| --- | --- | --- |
| [8.73](https://eugenys.blogspot.com/2021/04/873-30.html), [8.76](https://eugenys.blogspot.com/2022/04/876.html) | Viewing `$` copies the current displayed address; Code uses the current instruction address. The copied text has no leading whitespace. | Core raw, mapped, positive/negative Base and high-64-bit tests; native clipboard success/failure tests. A negative Base label is copied as shown; Goto's minus sign remains relative. |
| [8.89](https://eugenys.blogspot.com/2026/04/889.html) | Assembly `$` resolves to the current instruction address for each assembly operation. | Core x86 encoding tests at two addresses. The address is resolved per operation, including AArch64 assembly. |
| [8.89F/8.90C](https://eugenys.blogspot.com/2026/09/889f890c.html) | Goto `$` uses the last valid 64-bit Calculator result through checked raw/Base navigation. | Core, native and browser tests cover no result, invalid result, cursor and return state. The Calculator result is an unsigned hexadecimal address, with the current Base applied. |
| [8.83](https://eugenys.blogspot.com/2024/10/883.html) | `#b`, `#w`, `#d`, `#q` read big-endian signed values through the existing typed-read evaluator. The explicit `@*:le` and `@*:be` forms remain available. | Core tests cover widths, signs, EOF and invalid tags. The announcement establishes byte order; signedness and rejection of uppercase or order-suffixed `#` forms are hiewbie choices. |
| [8.82](https://eugenys.blogspot.com/2024/07/882.html), [8.83](https://eugenys.blogspot.com/2024/10/883.html) | Complete numeric clipboard values lose a leading `0x`/`0X` in native value and numeric prompts and browser Goto/value entry. Dotted Goto input retains its dot. | Native field and Goto paste regressions. Other text fields retain their bytes. The browser applies the same normalization only to numeric fields. |
| [8.87](https://eugenys.blogspot.com/2025/06/887.html) | Strings F5 opens an empty Goto prompt for any checked address and leaves the list available on Backspace. Esc returns to the list; invalid input preserves the prompt and cursor. | Native and browser regressions cover successful navigation, failure and return. The empty field avoids treating a raw string offset as a mapped or Base-adjusted address; Enter on the list already follows the selection. The announcement names Goto but does not specify the flow; this is hiewbie's chosen UX. |
| [8.73](https://eugenys.blogspot.com/2021/04/873-30.html), [8.74](https://eugenys.blogspot.com/2021/07/874.html), [8.87](https://eugenys.blogspot.com/2025/06/887.html) | Hex F6 Refer, Code F6 Refer and Shift+F10 GoCurs use the existing checked reference and pointer-navigation paths. The 8.87 announcement explicitly adds Hex Refer for arbitrary files. | The completed [#75](https://github.com/stokaro/hiewbie/issues/75) supplies bounded raw-file reference scans. The 8.73/8.74 announcements do not establish an exact menu layout here, so no later menu or key equivalence is claimed. Hex Shift+F11 remains the 8.63 Jump binding, also available through Commands as `navigate.offset-relative`. The [#185 binding plan](https://github.com/stokaro/hiewbie/issues/185#issuecomment-7737053683) keeps Jump reachable when an opt-in later width switch is added. |
| [8.69](https://eugenys.blogspot.com/2020/03/869.html) | F8, Alt+F5 `ImBase` edits the image base of a PE32+ or PE32 header through the existing header list. | [#190](https://github.com/stokaro/hiewbie/issues/190): native tests cover a high 64-bit base, a certificate table, a stored checksum, cancel, undo, redo, a read-only file, a truncated header and a value past 64 bits. The replay saves and reopens the file. The announcement names only the keys and PE32+. The same key for PE32 and changing the header field without relocations are hiewbie decisions ([HDR-24](ux-deviations.md#hdr-24)). |
| [8.75](https://eugenys.blogspot.com/2021/12/875.html) | F8, Alt+F4 `Except` lists AMD64 and AArch64 runtime functions, or the SafeSEH handlers of an x86 image, from the shared format records. | [#189](https://github.com/stokaro/hiewbie/issues/189): core and native tests cover the three layouts, an unknown unwind version, an unmapped record, an overlapping entry, navigation, return and stale rows. The announcement gives the keys and the table's name. The columns and the F5/F6 keys are hiewbie choices ([HDR-25](ux-deviations.md#hdr-25)). |
| [8.90B](https://eugenys.blogspot.com/2026/07/890b.html) | F8, F7, F6 `Raw` shows the stored ordinary and delay import tables. The earlier hiewbie command `All` moves to Alt+F6. | [#189](https://github.com/stokaro/hiewbie/issues/189): core and native tests cover PE32 and PE32+, both delay address forms, bound-only imports, damaged tables, the row limit, navigation and return to the same row and masks. The announcement says "almost raw import tables" and shows no screen. The layout is a hiewbie choice ([HDR-26](ux-deviations.md#hdr-26)). The parallel 8.89D entry lists only the memory leak fix. |
| [8.69 Kiewtai recording](evidence/hem/kiewtai-public-ui.md) | The HEM `Select Parser` menu uses the module's requested width, a cyan surface, a dark selected row, and a viewport that leaves the status and function-key rows visible. | The pinned public EXE and JPEG recordings establish these visible UI details. A [public CopyAs image](evidence/hem/copyas-public-ui.md) corroborates the shared menu palette and shadow without showing a HIEW version. The licensed 8.63 HEM runs separately establish gateway and output behavior. Neither source establishes full F11 catalog or Names-panel cell parity. |
| [8.83 Hashes recording](evidence/hem/hashes-public-ui.md) | Hashes 2.00 shows four values in a cyan result dialog with a dark selected row and `F5 Copy` / `F6 CpyAll` keys; its marked block remains highlighted behind the dialog. | The pinned public recording establishes this screen's visible behavior. The [portable corpus replay](evidence/hem/corpus-results/macos-arm64.json) passes the pinned `merces-hashes` module for block and whole-file hashes; separate [UI evidence](evidence/hem/hashes-public-ui.md) records F5/F6 clipboard checks. The recording does not provide exact input bytes or clipboard evidence, so no 8.63-versus-8.83 difference is claimed without a paired observation. |

## Reference and navigation comparison

| Scenario | Current behavior and automated evidence | Later-version boundary |
| --- | --- | --- |
| Raw file, Hex F6 Refer | The shared query searches backed code references with a stated decode profile and scan stride; the result list can also include opted-in heuristic raw pointers. `raw_reference_search_follows_instructions_and_preserves_return_history`, `raw_pointer_candidates_are_opt_in_and_respect_the_search_stride`, and `x86_references_switch_hex_to_decode_and_share_the_search_dialog` cover the scan, mode change and return. | The 8.87 announcement says Refer is available in Hex for any file. It does not specify that every byte in an arbitrary file has a resolvable reference. Hiewbie reports incomplete or absent analysis instead of inventing a target. |
| Raw Base and incomplete pointers | `based_raw_indirect_slot_references_keep_both_scan_strides_and_return_state` covers x86-32 and x86-64 slots, both scan strides and return. `based_raw_indirect_references_require_the_full_slot_to_fit` rejects partial slots. | This is a checked interpretation of raw bytes, not a claim that the later Refer menu displays the same rows. |
| Shift+F10 GoCurs | `follow_cursor_offsets_restores_mode_and_uses_unsigned_byte_order`, `absolute_pe_offsets_choose_backed_va_or_rva_without_file_fallback`, `cursor_offset_choices_reject_short_reads_and_modal_conflicts`, and `offset_dialogs_match_reference_dimensions_and_follow_checked_targets` cover candidate widths, destinations, invalid reads and cancel. | Unsupported or unbacked addresses fail without a fabricated target. Hex Shift+F11 remains Jump by default; #185 owns the later width switch and its explicit opt-in binding. |

## Implementation and qualification

The initial code implementation is commit
[`eb44ddf9b9e93b92e987e901371268f6321cf3d5`](https://github.com/stokaro/hiewbie/commit/eb44ddf9b9e93b92e987e901371268f6321cf3d5)
and the Strings Goto prompt correction is commit
[`c199447c84d97ec72cd7d55f376c9e81598b653c`](https://github.com/stokaro/hiewbie/commit/c199447c84d97ec72cd7d55f376c9e81598b653c)
in [PR #663](https://github.com/stokaro/hiewbie/pull/663), merged as
[`03b9c8777c6d169336410684aa560c18f148958c`](https://github.com/stokaro/hiewbie/commit/03b9c8777c6d169336410684aa560c18f148958c).
Focused regressions include
`copied_addresses_keep_mapped_and_based_forms_without_leading_space`,
`code_address_copy_uses_the_rendered_instruction_start`,
`grouped_high_address_copies_and_goto_remain_exact`,
`calculator_goto_uses_existing_address_domains_without_failed_jumps`,
`dollar_in_assembly_is_the_current_instruction_address`,
`later_big_endian_aliases_reuse_signed_typed_reads`,
`goto_uses_only_a_valid_calculator_result_and_keeps_navigation_return`,
`address_copy_uses_the_mapped_label_and_exposes_clipboard_failure`,
`goto_paste_normalizes_only_hex_prefix_and_keeps_dotted_addresses`,
`strings_f5_goto_keeps_the_list_for_return_and_rejects_bad_addresses`, and
`strings_f5_requires_an_explicit_target_and_respects_display_base`.

On the initial code commit, `CARGO_INCREMENTAL=0 cargo xtask check` passed on native
macOS ARM64, including format, Clippy, 2,692 workspace tests and deterministic
fuzz replay. The native macOS PTY Strings F5 replay passed, including return
and unchanged source bytes. `python3 scripts/build_web.py` produced an archive
labeled with the same commit, and the full Chromium web smoke run passed 196
scenarios, including F5 Goto and address copy. The `c199447c` correction also
passed its native unit and PTY replay; a Chromium archive labeled with that
commit passed all 196 smoke scenarios, including the empty Strings Goto field.
On PR head `4281ca9157ca3371a51a117440c48b12ee4e06f3`, whose tree was
merged unchanged, exact-head CI passed eight of nine repository workflows,
including native macOS x64/ARM64, Linux x64/ARM64, Windows ARM64, browser,
FreeBSD x64/ARM64 guest qualification, and RISC-V. Rust's Windows x64 job failed
only at the unchanged HEM best-effort probe in `hem_cli.rs:461`; the same
failure occurred on [base main](https://github.com/stokaro/hiewbie/actions/runs/49503072361).
The [exact-head Rust run](https://github.com/stokaro/hiewbie/actions/runs/49538157718)
and [PR evidence](https://github.com/stokaro/hiewbie/pull/663) retain the full
job results. The local native and browser results above are distinct from CI.
HIEW 8.63 remains the permanent baseline; matching a later original runtime
is not an acceptance gate. Neither #1 nor #98 is closed by this work.
