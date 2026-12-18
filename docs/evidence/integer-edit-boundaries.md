# Integer fields, source restore and end of file

KEY-005, UX-EDIT-01/03–06, H02–H05. This is a behavioral comparison for
[#670](https://github.com/stokaro/hiewbie/issues/670). All files are generated.
Positions are zero-based (column, row). All byte values below are hexadecimal.

## Windows observations

Registered HIEW 8.63 and the [earlier Windows x64 build](https://github.com/stokaro/hiewbie/actions/runs/49783983044)
at `d40d374e` ran in Windows Server 2022 ConPTY with keyboard flushing off.
These are injected console events. The results describe logical focus and
cursor cells. Physical chords in Windows Terminal are
[recorded separately](terminal-acceptance.md#physical-keys-in-windows-terminal).
Cursor visibility and the rest of the panel chrome remain with
[#667](https://github.com/stokaro/hiewbie/issues/667).

Start Hex at offset zero on 64 bytes increasing from 40 through 7F. Press
F3 and the indicated key. The active field stays in the panel until Esc or
acceptance. The two right columns give the initial cursor positions.

| Key | Initial logical value | 80×25 | 100×35 |
| --- | --- | --- | --- |
| F4 | 40, bit 7 | 44,12 | 54,17 |
| F5 | 4140, bit 15 | 35,12 | 45,17 |
| F6 | 43424140, bit 31 | 17,12 | 27,17 |
| Alt+F3 | 43424140 | 42,12 | 52,17 |
| Alt+F4 | 4746454443424140 | 45,12 | 55,17 |

- A bit field starts at its high bit. F2 toggles and moves right. F3
  restores the selected bit and moves right. F2 then F3 leaves C0, C140
  or C3424140, two digits from the start. The earlier build restored
  the first bit instead. One space separates groups of eight. At the final
  bit the cursor stays put. Backspace restores the bit to the left and
  selects it. A typed 2 leaves the field unchanged.
- The value fields begin at column 34 or 29 at 80×25. Typing 1, 2, Left,
  3, Backspace, End and G shows 1, 12, 12, 13, 1, 1 and 1. The earlier
  build inserted the 3, leaving 132, and admitted G. Esc cancels.
  Reopen and enter 81 to stage one byte of 81 and three or seven zeroes.
- Enter or F9 returns focus to Hex after the field, including an unchanged
  bit value. For the bit fields the next high digit is at column 16, 19 or
  25 on row one. For the value fields the next byte is at offset four or
  eight. A separate F9 saves the transaction.
- With A typed over the initial 40, the bit and value fields include A0.
  F4, F2, Enter leaves 20 and selects the next low digit. The earlier build
  acted on 40 and left C0. Cancel keeps the independent digit preview.

In Decode, use three bytes of 93. At offset zero, type F in edit mode
then Backspace. The F3 preview and low digit remain. At offset one or two
Backspace keeps F3 at the current byte and restores the preceding byte,
selecting its low digit. F3 as a function key restores the current byte
and advances. At offset two this reaches a blank digit at (13,4). Return
to the high digit with Left and enter 57. The last 93 survives and 57
is appended. The earlier build lost the pending high digit on Backspace
and kept the cursor on the last byte at the end of the file.

## Candidate regression coverage

Tested changes at [`6b3a1a1f`](https://github.com/stokaro/hiewbie/commit/6b3a1a1fbc0d6dbdaca24582ead362bdc31b3492).

- [Rendered field and edit tests](../../crates/hiewbie/src/terminal/edit_boundary_tests.rs)
  check both geometries, modifiers on F2/F3/F9, acceptance and refusal,
  pending inserts, Undo/Redo and the empty EOF row. Single-step tables cover
  both digits at offsets 0, 1, 15, 16, 17, immediately around
  `MAX_READ_BYTES`, and the end of the short final row in both modes.
  The source window is a hiewbie test boundary. No original buffer size
  is inferred. The injected adjacent read failure in
  [hex_source_failure_preserves_the_caret_and_pending_bytes](../../crates/hiewbie/src/terminal/tests.rs)
  checks retry without losing the draft or committing a partial restore.
- [Native PTY replays](../../scripts/pty_smoke.py) include
  `integer_cursor_replay`, `integer_edit`, `named_command_index`,
  `overwrite_nibbles`, `hex_eof_append_and_reedit` and `decode_digit_boundaries`. They distinguish
  accepting a field from saving the file and verify bytes on reopen.
- `truncation_requires_confirmation_and_preserves_a_reversible_transaction`
  covers F10 at offsets 0, 5 and 9 of ten bytes. `structural_confirmation_matrix`
  checks both modes at 80×25 and 100×30, cancels, undoes, redoes, saves
  A5 91, saves a subsequent B6 91 and reopens read-only.
  `structural_restore` checks the saved origin of inserted bytes.
  The existing [save and exit observations](../reference/hiew-8.63.md)
  and `quit_with_saved_timestamp` / `configured_mtime_on_close` distinguish
  the Esc/F10 policy from filesystem precision. Reversible pending
  truncation and explicit transaction Undo remain hiewbie behavior.
