# Address presentation and Base in H16 and H17

[Issue #668](https://github.com/stokaro/hiewbie/issues/668) covers UI-003
and ADDR-003. The native regression revision is
[`71d0ba9a`](https://github.com/stokaro/hiewbie/commit/71d0ba9a7f11f88bd7fc1c2a5ac10cae6ae2ef08).
The Windows comparison below used an earlier candidate and exposed
[#770](https://github.com/stokaro/hiewbie/issues/770).

## Base on Windows

The registered 8.63 reference and the [Windows x64 candidate at
`d40d374e`](https://github.com/stokaro/hiewbie/actions/runs/49783983044)
ran in separate Windows Server Core 2022 ConPTY sessions. The probe sent
Win32 console input, compared cells in memory and retained counts and
coordinates. This does not measure a physical keyboard or cursor blink.

Generate 00h through 7Fh in order for the raw file. For PE32+, generate
`coverage-64.exe` with [pe_workflows.rs](../../tests/fixtures/pe_workflows.rs)
and set the little-endian 64-bit image base at B0h to 140000000h.
Start in Hex at 6h or 240h respectively. Use Ctrl+F5, F1, Esc, Down,
1, 2 and Left. Compare the entire panel on opening, after dismissing
list Help, after moving to the second slot, after each digit and after
Left. The table uses zero-based coordinates and sums all six stages.

| File | Console | Panel | Cells | Glyph differences | DOS attribute differences | Caret after Left |
| --- | --- | --- | ---: | ---: | ---: | --- |
| Raw | 80×25 | 18×12 | 1,296 | 0 | 0 | 36,10 |
| Raw | 100×35 | 18×12 | 1,296 | 0 | 0 | 46,15 |
| PE32+ | 80×25 | 27×12 | 1,944 | 0 | 0 | 31,10 |
| PE32+ | 100×35 | 27×12 | 1,944 | 0 | 0 | 41,15 |

F1 left the reference draft unchanged. Hiewbie also lets the user open
Help from the draft. Dismissing F1 and Ctrl+G restored every cell and
the same interior caret. Esc canceled the draft, then closed the list.
The source bytes and modification time stayed unchanged in every case.
[#667](https://github.com/stokaro/hiewbie/issues/667) tracks broader
Help, presentation and visible caret comparisons.

In an earlier trial with unmatched keyboard settings, sending both digits
in one burst left the candidate one digit short in each configuration.
The discrepancy did not recur with separate keys or with both editors
explicitly using KbdFlush Off for the burst. The counts above use separate
digits. They do not establish equivalence under different input settings.

## Discarding a Decode edit

At 80×25, start the same PE32+ file with `/Oc=240`. In both editors
the title changes from FRO at VA 140001040h to FWO EDITMODE at file
240h when F3 opens the edit. Type 5 and 7. After the second digit the
cursor is at file 241h. Esc discards the change and keeps FWO. In 8.63
the title returns to VA 140001040h and F3 starts at 240h. The earlier
candidate showed VA 140001041h and restarted at 241h. Moving Down in
a clean edit and pressing Esc also left the candidate on the later
instruction. Hex already returned to the starting byte. The files
remained unchanged.

The native fix remembers the entry byte and viewport in both binary modes
and clears this state after a successful save. The two Rust cases for
cancellation and the `decode_cancel_origin` PTY failed before the fix and
passed afterward. The PTY uses an independent PE32+ image starting with
EB 04 at 200h. It checks movement to 201h on overwrite and 202h on Down,
the return to VA 140001000h, the original instruction, bytes and timestamp.

## Repeatable checks

Run `cargo test --locked -p hiewbie --bin hiewbie address_presentation::`
and `cargo xtask check`. The [five focused tests](../../crates/hiewbie/src/terminal/address_presentation_tests.rs)
exercise both console sizes, full panel restoration, clean and dirty
scrolling, the incomplete nibble and committed overlay, and these positions.

| Image | File byte | Mapped title | Decode profile |
| --- | --- | --- | --- |
| PE32 | 200h | 00401000h | Automatic x86-32, forced x86-16, automatic again |
| PE32+ | 200h | 140001000h | Automatic x86-64, forced x86-16, automatic again |
| Universal Mach-O, second member | 280h, member 80h | 200000080h | AArch64, forced x86-16, automatic again |
| Synthetic large raw source | 100000010h | Physical in all three modes | Automatic x86-32, x86-64 and AArch64, including 23×5 |

Alt+F1 in Hex or Decode changes the address domain shared by the Text
title. `display_base_shifts_hex_decode_and_interactive_goto`,
`display_base_preset_cells_and_resolved_anchor_survive_mode_switches` and
`global_switch_temporarily_hides_base_but_goto_retains_it` cover signed
displacements, absolute and current-relative presets, zero and hidden
Base. `navigation_return_keeps_the_current_base_and_address_presentation`
distinguishes Backspace from explicit bookmark recall. The
[PE navigation tests](../../crates/hiewbie-core/src/pe_navigation_tests.rs)
reject zero-fill and overlapping mappings without moving the cursor.
`history_restores_mapped_slice_viewport_search_and_independent_slots` and
the [annotation checks](../annotations.md) cover the selected member,
revision-bound sidecars and independent address domains. A new document
starts with cleared Base presets.

The macOS arm64 [PTY suite](../../scripts/pty_smoke.py) passed
`decode_cancel_origin`, `decode_header_nop`, `display_base_workflow`,
`edit_save`, `screen_bookmarks`, `revision_bound_annotations`,
`read_only`, `x87_cpu_profile`, `arm_revision_profile` and `file_history`.
Together with the [access-token replay](hiew-8.63-windows-access-tokens.json)
these distinguish read-only refusal, a changed draft, discard, FUO after
save and FRO on reopen. Platform and published package acceptance remain
under [#98](https://github.com/stokaro/hiewbie/issues/98).
