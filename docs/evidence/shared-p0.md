# P0 command and file replay

[UX-OPS-04](../../.agents/skills/hiew-ux/references/acceptance-matrix.md)
compares the document results of the 13 P0 cases across the native terminal,
headless editor and packaged browser. It covers KEY-002, TEST-001 and TEST-011.
The [generator](../../scripts/p0_replay.py) describes input bytes, commands,
addresses, transaction state and expected output independently of the editor.
It checks both the P0 IDs in the matrix and the expected routes for each
fixture. The [negative tests](../../scripts/test_p0_replay.py) remove cases
that share an ID, drop individual assertions from a result and change a source.

## What runs where

| Adapter | Input and observable result |
| --- | --- |
| Headless | Ten version 1 recordings run through `--replay-commands`. The report must match the complete byte sequence, length, command count, Hex mode, cursor, generation, edit and dirty flags. A second `one` request with `read_only` must fail. All inputs stay unchanged. |
| [Headless search](../../crates/hiewbie-core/tests/p0_search.rs) | An interactive search interrupts macro recording. The same [two requests](../../tests/fixtures/p0_search.json) run through `Editor` in the core test. Each hit checks continuation, cursor, mode and unchanged document state. |
| [Unix PTY](../../scripts/p0_pty.py) and [Windows ConPTY](../../scripts/windows_p0_replay.ps1) | Startup macros and real F7 and Shift+F7 keys drive the native editor. Check the title, edit state, source bytes and timestamps before F9, then exact disk bytes after F9 and exit. Reopen seven saves and one discard. The read-only launch checks F3 refusal. |
| [Browser](../../scripts/web_smoke.mjs) | Load the same recordings as local files. Use the search dialog and Shift+F7 for both requests. Check the Hex cursor, edit and dirty state and input file. F9 changes the session. Ctrl+S and an explicit download must produce exactly the expected bytes. Check the reload guard before discarding the session and reopening the download. Reopen the original after discard. |

Native `--read-only` forbids an edit. A browser File is immutable, but the
browser can still start a session edit. Only native F9 replaces an input.
The browser reports a session change and offers a copy. Headless replay
has no save side effect. Cursor cells, modifier display, access tokens and
keyboard transport belong to interactive adapters. Original HIEW behavior
comes from the [Windows observations](../reference/hiew-8.63.md#differential-scenario-inventory)
and the [separate decision register](../ux-deviations.md).

## P0 coverage

The last column names direct [PTY scenarios](../../scripts/pty_smoke.py)
and related checks. They exercise the interactive steps that do not appear
in a portable recording. The shared byte comparisons alone cannot establish
a visual match or the behavior of a physical key.

| Case | Shared outcome | Interactive checks |
| --- | --- | --- |
| UX-FRM-01 | `one` changes the first byte to 58h and reopens the saved file. | [`read_only`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L9261), [`edit_save`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L2173) and the P0 native sessions check access tokens and the F3 refusal. |
| UX-FRM-02 | `restore` and `reverse` end in a transaction. Help over `one` returns to the same edit. | [`modifier_help`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L6111), [`legacy_function_key_layers`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L7253) and the [paired function keys](hiew-8.63-windows-function-key-sweep.json) check the bars. |
| UX-FRM-09 | `modes`, `pe32` and `pe64` check the cursor and active view after switches and edits. | [`native_cursor`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L7005), [`prompt_fields`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L7666), [`screen_export_nested_caret`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L8497) and the [terminal records](terminal-acceptance.md#caret-in-windows-terminal-and-conhost) check focus and the caret. |
| UX-NAV-01 | `modes` starts at 225h, cycles the views, selects Code and Hex and moves to 226h. | [`startup_modes`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L1242) and [`mixed_mapped_navigation`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L2028) cover Enter, F4, cancel and the viewport. |
| UX-NAV-02 | `modes` uses relative movement. `section` visits the entry, a VA and a section offset and returns to 212h. | [`navigation_return`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L1750), [`pe_section_goto`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L9766) and [`pe_alignment_goto`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L9801) exercise typed addresses. |
| UX-SRCH-01 | `find` submits an exact byte query. | [`search_overwrite_and_help`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L7837), [`search_masks`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L3269) and [`search_assembly_workflow`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L3464) exercise dialog fields and toggles. |
| UX-SRCH-02 | `find` skips uppercase ASCII and `cp866` skips lowercase CP866 bytes. | [`encoded_text_search`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L3787) and [`stateful_text_search`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L5802) cover character queries. |
| UX-SRCH-03 | `find` repeats from 1 to 9 despite Goto 15. `cp866` repeats from 2 to 8. | [`search_repeat`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L3242) and [`reverse_and_other_search`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L3642) check continuation and direction. |
| UX-EDIT-01 | `restore` restores the first byte, writes the final byte and advances to EOF. | [`overwrite_nibbles`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L6416), [`hex_pending_digit_at_row_boundary`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L6617), [`hex_backspace_pending_digit`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L6600) and [`hex_eof_append_and_reedit`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L6573) cover digit and field state. |
| UX-EDIT-02 | `discard` clears edits at 1 and 34 and reopens the same 48 bytes. | [`discard_resize`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L8798) sends Escape and checks the timestamp. |
| UX-EDIT-03 | `one` and `history` save one and two changed bytes. `history` first undoes and redoes the second write. | [`edit_save`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L2173), [`cancel_staged_save`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L2418) and [`linked_save_copy`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L2639) cover F9 and unsuccessful replacement. |
| UX-BLK-01 | `reverse` extends, reverses and shrinks to bytes 4 through 8. `all` clears the block before filling the whole file. | [`block_workflow`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L3884), [`block_fill`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L4815) and [`mouse_block_marking`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L5459) check endpoints and the selection. |
| UX-FMT-01 | `section` checks mapped history. Both PE variants edit the entry at 3F0h. A pending edit invalidates the mapping, so the new title shows file offset 3F1h. | [`pe_header_commands`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L9352), [`pe_directory_edit`](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/scripts/pty_smoke.py#L9404) and the [summary and table tests](../../crates/hiewbie/src/terminal/structure_tests.rs) check table selection and returns. |

## Measured on 2026-12-20

The new adapters ran against
[62ab6629](https://github.com/stokaro/hiewbie/commit/62ab66290ec6b63534874fa5e55e083a455b0baf)
before integration. On arm64 macOS 27.2.1 the debug CLI passed all ten
headless recordings, the read-only error and 21 PTY sessions. The core
test passed both interactive search requests. Chrome 159.0.8154.108
passed all twelve cases on the standard release-candidate archive built
from the same commit. The x64 executable from the
[Windows build](https://github.com/stokaro/hiewbie/actions/runs/50621952801)
passed the same 21 sessions in a Hyper-V isolated Windows Server Core
20348 console. The run covered 76 scenarios including those sessions and
excluded the optional device fixtures. These runs check adapter behavior.
Release qualification still requires the selected minimum hosts, both
browser reports and the candidate's own commit and archive identities.

## Reproduce

Run the [native checks](../development-workflow.md#native-terminal-regression-checks)
and `cargo test --locked -p hiewbie-core --test p0_search`. The Windows
prompt job passes the generated directory to the isolated console. The
[packaged browser check](browser-version-qualification.md#reproduce-the-replay)
requires `shared-p0` for both Chrome versions. A missing or failed result
prevents release verification.
