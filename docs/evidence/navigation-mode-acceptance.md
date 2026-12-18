# Mode, visit and return acceptance

[Issue #669](https://github.com/stokaro/hiewbie/issues/669) covers UI-004
and KEY-004 (H01, H07, H11, H15 and H18). The checks below use generated
bytes. The test and editor sources are [9437a18a](https://github.com/stokaro/hiewbie/commit/9437a18a390983f7128caa842fcdf0aefafd6b7c).
Offsets are hexadecimal. Each row describes the asserted result.

| Boundary | Fixture and check | Result |
| --- | --- | --- |
| First visit and reopen | `startup_modes` and `file_history` in [the PTY suite](../../scripts/pty_smoke.py), [visit tests](../../crates/hiewbie/src/terminal/file_history/tests.rs) and CLI option tests | Short binary, CRLF and PE inputs open in Text by default. The last legacy /O controls mode and position on explicit argument activation. History resumes the visit. A replaced file cannot inherit a stale return. |
| Text, Hex and Decode | [Terminal tests](../../crates/hiewbie/src/terminal/tests.rs) for mixed delimiters, wrapped tabs, mode picker, Hex startup and Decode entry | Three rotations of CRLF, CR and LF on 79 lines retain the first delimiter rule. On 40-byte CRLF lines, 241 opens at 230 in Text and restores the binary byte and first row. F4 cancellation preserves position. Enter at byte 31 in repeated CD 21 keeps that byte with top 31 at 80×25 or zero at 100×35. Hex startup at 16F keeps top zero and 170 starts a new page. Text, Hex and Decode End tests cover the last page. |
| Centered reference | `mixed_mapped_navigation` on identical PE32+ files with two JumpTable settings | The first Decode hit at VA 140001000 keeps the Hex row ending in 40000140 through an immediate Text visit and Enter. Next hit ends in 1040 with top ending in 0180. Explicit Goto, moving away and back, and canceling F4 in Decode restore normal placement with top ending in 01E0. |
| Nested returns | `mapped_nested_returns_keep_reference_cycle_bookmarks_and_next_byte_hit` in [core navigation tests](../../crates/hiewbie-core/src/navigation_tests.rs) | Mapped Goto and byte Search reach 206. Both references (200 and 218) remain available after following two jumps and visiting the PE header at 80. Backspace restores 20C, 206 and 218, the two reference viewports and the Hex search position. Repeat reaches 220. The decoder, slots, generation and bytes survive. |
| Independent state | The same PTY replay and `history_restores_mapped_slice_viewport_search_and_independent_slots` | Search resumes at the second match after a Goto. Hex and Decode slot 1 retain different bytes. History restores the selected universal member, view, slots and search. Changed identity or member invalidates unrelated returns. File lifecycle commands protect staged bytes and an unfinished digit. |
| Slot capacity | `all_three_bookmark_tables_keep_their_own_numbers_and_views` | Each view keeps eight positions and tops, ignores a ninth store, leaves the seven other slots numbered after deleting slot 4, then fills the hole. |
| Browser selection | [Session regression](../../crates/hiewbie-web/src/session.rs) and [packaged Chromium replay](../../scripts/web_smoke.mjs) | [#762](https://github.com/stokaro/hiewbie/issues/762) reproduced with Hex slot 1 at byte 2 and a request to delete empty slot 2 from byte 7. Both survive. Deleting a filled slot still visits and removes just that slot. Decode retains its own slot 1 at byte 4. The worker also checks Text, invalid slots, unchanged input and generation. |

## Evidence and scope

The original observations come from the registered Windows runs for
[visits](hiew-8.63-windows-file-visits.json),
[Decode placement](hiew-8.63-windows-decode-context.json),
[Hex after a reference](hiew-8.63-windows-hex-reference-placement.json),
[return order](hiew-8.63-windows-navigation-history.json) and
[mixed navigation](hiew-8.63-windows-mixed-navigation.json).
The browser selector, sidecar transfer and explicit member selection are
hiewbie extensions. No additional HIEW key or placement difference surfaced
in these cases. Physical key delivery in Windows Terminal is
[recorded separately](terminal-acceptance.md#physical-keys-in-windows-terminal);
caret appearance remains with [#667](https://github.com/stokaro/hiewbie/issues/667).

On macOS, the eight PTY cases passed (`startup_modes`, `file_history`,
`navigation_return`, `reference_navigation_return`,
`executable_navigation_return`, `jump_table_navigation`,
`mixed_mapped_navigation` and `screen_bookmarks`). The browser package built
with `python3 scripts/build_web.py` passed the full Chromium smoke run
(198 PASS messages). Run `cargo xtask check` for the workspace regressions.
These results cover implementation behavior. Release qualification is
tracked separately in [#98](https://github.com/stokaro/hiewbie/issues/98).
