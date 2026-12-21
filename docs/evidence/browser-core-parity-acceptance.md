# Browser core parity acceptance

This trace fixes the finite acceptance boundary for issues
[#223](https://github.com/stokaro/hiewbie/issues/223),
[#224](https://github.com/stokaro/hiewbie/issues/224),
[#225](https://github.com/stokaro/hiewbie/issues/225),
[#230](https://github.com/stokaro/hiewbie/issues/230), and
[#231](https://github.com/stokaro/hiewbie/issues/231). It does not promote the
separate browser-version, release-matrix, native-XLT, structural-edit, or full
HIEW parity requirements.

```text
local File ──> per-file Worker ──> shared Editor<Document>
     │                │                       │
     │                ├── bounded Text/search/analysis steps
     │                └── generation-bound frames and responses
     │
     └── main-thread session and panel stack ──> reused viewport cells
                                                   │
                                                   └── explicit Blob download
```

## Acceptance matrix

| Issue | Completed boundary | Automated evidence |
| --- | --- | --- |
| #223 | Browser Text resolves Auto, CP437, CP866, UTF-8, UTF-16LE, and UTF-16BE; preserves malformed source spans; applies line-feed, tab, wrap, resize, and unwrapped-horizontal presentation; and searches with the selected encoding, direction, repeat, marked-block scope, exact highlighting, page-boundary overlap, and explicit unrepresentable-query errors. Offset-table navigation supports checked byte/word/dword/qword values, both byte orders, absolute/relative/decode destinations, return, invalid destinations, and offsets above 4 GiB. Calculator supports wrapping/checked signed arithmetic, typed cursor reads, explicit byte order, pending edits, precise errors, nested restoration, and portable keyboard access. | `text::*` and `session::tests::text_profile_search_and_highlight_share_exact_source_spans`; `browser_search_crosses_pages_with_selected_text_and_masked_hex_profiles`; `offset_table_follows_and_returns_above_four_gib_without_narrowing`; `calculator_*`; packaged Chromium Text/search/offset/Calculator scenarios in `scripts/web_smoke.mjs`. |
| #224 | Bounded executable inspection exposes fields, paged records, record and checked-target navigation, and row-preserving return for PE, ELF, thin Mach-O, and universal Mach-O. Auto and explicit x86/ARM/Thumb/AArch64 profiles, ARM revision, instruction byte order, selected universal member, raw fallback, malformed metadata, unavailable targets, later record pages, and a member above 4 GiB remain independent of the host. A snapshot token rejects navigation after document, profile, byte-order, or member state becomes stale. | `session::tests::inspection_pages_records_and_restores_the_selected_navigation_origin`; `inspection_rejects_a_selection_from_an_older_analysis_snapshot`; parser/analysis suites; packaged Chromium PE/ELF/thin/fat/fat64 panels, profile/member selection, record/target return, malformed/raw fallbacks, and high-offset navigation. |
| #225 | Up to 16 local files retain independent workers, identity labels, modes, cursors, viewports, searches, and edits. Duplicate names, equal sizes, Unicode names, canceled or oversized selection, previous/next/list switching, position above 4 GiB, and late inactive-worker frames are isolated. Dirty switch/reload/close require keep, discard, download-first, or cancel; download-first advances only after the link is activated, downloaded bytes are exact, and the original `File` remains unchanged. Reload uses the retained `File`; page refresh intentionally requires reselection. | Packaged Chromium multi-file scenario with duplicate/Unicode identities, cancel/keep/discard/download-first paths, exact downloads, reload/close, 16-file bound, inactive long search, and high-offset state restoration. Worker request IDs and session ownership are exercised throughout the replay. |
| #230 | The browser function bar, contextual Help, and searchable command catalog use the same availability policy and shared command dispatcher. Goto, Search, Calculator, assembler, and catalog prompts preserve exact drafts, options, selection, and focus across nested Help; Escape removes one layer. Rejected requests stay correctable and do not enter history. Paste is bounded data only: controls, oversized input, and field-invalid syntax leave the draft and editor unchanged. Responses are tied to the originating form and session. | `command_catalog::tests::every_shared_command_has_a_browser_policy`; named-command validation and assembly-review session tests; packaged Chromium nested Help/Commands/Goto/Search/Calculator/assembler flows, correction, focus restoration, keyboard alternatives, resize, cancel, and paste rejection scenarios. |
| #231 | Hex overwrite commits either high or low nibble immediately. Arrow keys select the nibble, Tab selects ASCII, Backspace restores an incomplete current byte or the previous complete byte, and position zero is a no-op. Undo, redo, discard, download, reopen, EOF, empty/short files, resize, and files above 4 GiB preserve exact bytes and transaction state. Main-thread rendering reuses existing rows and cells, so edits do not blank or remount the viewport. Display base, mapped/file-offset mode, offset table, bookmarks, Goto/Search/reference return, and per-file session restoration keep 64-bit positions. | `session::tests::hex_digits_commit_either_nibble_without_waiting_for_a_pair`; `hex_backspace_restores_a_pending_high_nibble_or_the_previous_byte`; `hex_nibble_input_is_bounded_for_empty_and_one_byte_documents`; bookmark/offset frame tests; packaged Chromium DOM-identity observer, independent nibble/Backspace/undo/redo/resize/exact-download/reopen, bookmarks, and high-offset session scenarios. |

## Help in an active dialog

The [browser replay](../../scripts/web_smoke.mjs) exercises UI-005,
UI-006 and UI-012 in the extracted ZIP. In
[#1125](https://github.com/stokaro/hiewbie/issues/1125) F1 identified the
editor behind each dialog. During a Hex edit, Goto and Calculator both
offered F3 Undo, F5 Word and F9 Update. Search in Hex offered F4 Mode
and F5 Goto. Those labels described keys that the dialogs did not run.

| Sequence | Checks |
| --- | --- |
| From a Hex edit, select digits in Goto or Calculator, then press F1 | Help names the dialog and omits the editor bindings. Return from Help preserves the value, selection and focus. The Goto case also checks a backward selection and the pending byte. |
| After a Hex hit, open Search, type `FF`, toggle F2 and F4 and press F1 | The bar and Help agree on Direct, Case, Area, GoLast and Odd. Help shows Forward and Block, explains the disabled Case and Odd commands and offers GoLast. Esc restores the draft and bar. A second Esc restores the editor keys. |
| Open Search on the H19 UTF-16 file in both byte orders | F5 needs a prior match. F6 offers Odd at even alignment and Even at odd alignment. Opening and closing Help preserves the options. Submitting the query and repeating still reaches the expected offsets. |

While a dialog owns input, its controls remain accessible by Tab.
The bar under it cannot dispatch commands. The replay closes an open
extension view before using F9 to switch files. It also checks the
Strings F5 shortcut and the labels and availability of registered
extension actions.

## Hex search and repeat

In the [standard browser archive](https://github.com/stokaro/hiewbie/actions/runs/50644126701)
from `dbbe4c80`, Chrome highlighted `41 51 41` and `AQA` for the first
hit of `41 ?? 41` in `!AQA--AAAB--AZA`. A separate worker regression
showed that forward repeat on `41 41` in `AAAABAAACCCAAA` reached 01
after 00. [#1116](https://github.com/stokaro/hiewbie/issues/1116) covers
both differences from the [recorded results](../reference/hiew-8.63.md#registered-windows-search-replay).

The [packaged Chrome replay](../../scripts/web_smoke.mjs) uses F7
and Shift+F7. For H09 the expected offsets are 01, 06 and 0C.
The first byte has two selected digits and one selected character in
Hex. Text shows the whole last match, `AZA`. For H07 the expected
offsets are 00, 02, 05 and 0B. After Alt+F7, the next two are 06 and 05.
Neither sequence edits the file. The [worker tests](../../crates/hiewbie-web/src/session.rs)
also start a backward query on the last byte, check character input and nibble
masks, and verify source offsets, generation and retained match lengths.
These cases cover settled selections. They do not measure how long the
original color persists after navigation.

## Search direction and area

The packaged browser editor at `c7cf5ef3` in
[#1117](https://github.com/stokaro/hiewbie/pull/1117) repeated backward
after Alt+F7 while its title still showed a down arrow and F7 opened
with Backward unchecked. Esc reverted a change of area. After a canceled
instruction scan, F7 offered its pattern while repeat used the preceding
sequence. [#1118](https://github.com/stokaro/hiewbie/issues/1118) covers
these H07, H08 and H19 cases under [FK-42](../ux-deviations.md#fk-42)
and [FK-54](../ux-deviations.md#fk-54).

The [worker tests](../../crates/hiewbie-web/src/session/tests/search.rs) and
[Chrome replay](../../scripts/web_smoke.mjs) use the same two lines as
the [native tests](../../crates/hiewbie/src/terminal/tests.rs).
In `Line 00 abcdefgh\r\nLine 05 ijklmnop\r\n`, mark bytes 2 through 5
inclusive. Search from zero for `ne 0` or Hex `6E 65 20 30`. Both hit
offset 2. Open F7, change the area, replace the draft text and press Esc.
Offsets below are decimal.

| Change before Esc | Expected Shift+F7 result |
| --- | --- |
| File to Block | No hit after 2 in the mark. The cursor stays at 2. |
| Block to File | The next hit is at 20, including after the scoped miss. |
| Forward to Backward at 20 | The previous hit is at 2. |

Closing the form with the same area preserves the saved bounds. The
[worker regressions](../../crates/hiewbie-web/src/session/tests/search.rs)
check that fixing a different mark restarts a Block repeat in that range
and leaves a File repeat unrestricted. Stopping a byte scan retains its
request for repeat without committing a provisional hit to the form.
The browser checks the arrow and area during
F2, F4 and checkbox changes, after nested Help, after dismissal and when
switching files. A separate case cancels an active `int3` scan after two
hits of `jmp 80 / ret`. Reopening Search shows the completed sequence,
and Repeat reaches 39h. These controls do not edit the file.

## Search after boundary navigation

For [#1119](https://github.com/stokaro/hiewbie/issues/1119), the
[registered H07 observations](../reference/hiew-8.63.md#registered-windows-search-replay)
distinguish repeat from a new query. Before the fix, Chrome continued
from the previous hit after both Ctrl+Home and Ctrl+End. In Hex this
gave 06h after 03h. In [Text](hiew-8.63-windows-search-origin.json)
it gave 0Bh after 05h. A new forward search after Text Ctrl+End missed
the first visible match.

| Packaged browser input | Expected offsets in hex |
| --- | --- |
| Hex `A--A--A--A---ABABA`, F7 `41`, three repeats, F5 `2`, repeat | 00, 03, 06, 09, 0D |
| Either boundary command, two forward repeats | 00, 03 in Hex and 00, 05 in Text |
| Text Ctrl+End, new F7 `A` in each direction | 00 forward and 13 backward |
| Backward hit, F5 `0`, repeat | 0F in Hex and 12 in Text |
| Either boundary command, two backward repeats | 11, 0F in Hex and 13, 12 in Text |

Chrome also checks the first and last visible rows in a 200-line file
and starts a forward query from the first of those rows.
Worker tests include a mark from 03h through 06h in Hex, Text and Decode.
They also check five visible rows of a 40-line Text file, an F5 jump to
the same byte, and insertion at EOF. The document bytes stay unchanged.

## Text scrolling after a hit

The [70-line H07 input](hiew-8.63-windows-search-text-scroll.json)
contains `NEEDLE` on lines 6, 35 and 65, counted from zero. The first
match is at 83h. Before [#1120](https://github.com/stokaro/hiewbie/issues/1120),
the browser measured a row from the hit. Down put line 7 at the top
instead of line 1. On the second hit, Up scrolled down to line 34.

The [worker](../../crates/hiewbie-web/src/session/tests/search.rs)
uses the same 23 body rows as the recorded console. The
packaged test reads the height of the actual browser viewport. The
first displayed line depends on that height. The match byte does not.

| Action | Selected match | First line with 23 rows | First line with 24 rows |
| --- | --- | --- | --- |
| F7 `NEEDLE` | 83h | 0 | 0 |
| Down | | 1 | 1 |
| Shift+F7 | 2CAh | 24 | 23 |
| Up | | 23 | 22 |
| Shift+F7 | 525h | 54 | 53 |
| Ctrl+End | | 47 | 46 |
| F7, F2, Enter | 525h | 54 | 53 |
| Page Up | | 31 | 29 |
| Shift+F7 | 2CAh | 24 | 23 |

Another worker test keeps an on-page forward hit on the last visible
row. An explicit F5 jump to that byte restores ordinary motion. These
checks preserve the [H07-02 title decision](../ux-deviations.md#h07-02).

On the CP866 fixture, switching profiles at line 30 puts `Ж` in the
first visible row. F7 keeps that row in place. From offset zero the same
query finds the same byte off screen and brings line 29 into view too.
The earlier package recentered both searches, moving the top from line
30 to line 18 even when the match was already visible in Chrome.

## Character case and UTF-16 alignment

The browser in [#1121](https://github.com/stokaro/hiewbie/pull/1121)
at `40592fdf` opened character search with exact case. Its ASCII option
missed DOS pairs and F6 left UTF-16 searches on even offsets.
[#1122](https://github.com/stokaro/hiewbie/issues/1122) uses the
[registered offsets](search-cross-mode.md#registered-comparison)
and generated byte strings to check the controls. All offsets are hex.

| Text input | Query | Default | Exact case with F3 |
| --- | --- | --- | --- |
| CP437 · `90 2E 2E 82 2E` | `é` | 00 then 03 | 03 |
| CP866 · `86 2E 2E A6 2E` | `ж` | 00 then 03 | 03 |
| UTF-8 · `A--a` | `a` | 00 then 03 | 03 |
| H19 UTF-16, even | `a` | 5A then 64 | 64 |
| H19 UTF-16, odd with F6 | `a` | 5F then 69 | 69 |

The [worker tests](../../crates/hiewbie-web/src/session/tests/search_encoding.rs)
check the quick choices and catalog names for both byte orders. For
big endian, swap each two-byte value at 5A, 5F, 64 and 69 in the
[H19 file](../../tests/fixtures/h19-search.json). Start the even search
at 59 and the odd search at 58. Reversing after the second hit returns
to the first. The [Chrome replay](../../scripts/web_smoke.mjs) switches
to exact case at odd offsets. Change both options, dismiss with Esc and
repeat from zero. The result remains 69. Raw Hex disables both options.
Shift-JIS stays exact with the case control disabled.

On `86 2E D0 96`, a new `Ж` query in CP866 Text reaches 00. A new
character query from Hex or Decode uses UTF-8 and reaches 02. Switching
back to Text and repeating the UTF-8 query still reaches 02. A fresh
CP866 query again reaches 00. The [native tests](../../crates/hiewbie/src/terminal/tests.rs)
compare both shared case maps against the terminal's encoder for all
512 entries. File-set review keeps its explicit ASCII-only case option.

## Go to the last pattern hit

In [#1123](https://github.com/stokaro/hiewbie/issues/1123), F5 left the
browser Search form open at 08. Search for `41 41` in Hex or `AA` in Text
on `!AAA!AAA!`. After the hit at 01, go to 08 and reopen Search. Type
`FF`, toggle F2 and F4 and press F5. The form closes at 01. The title
still shows forward File search. Backspace returns to 08. Click **F5
GoLast** in Search and repeat with Shift+F7. The next hit is at 05.

On `AAAABAAACCCAAA`, search for `41 41 41 42` and use Other. The
[worker tests](../../crates/hiewbie-web/src/session/tests/search.rs)
check Hex, Text and Decode. Other moves from 01 to 04 and hides the
pattern. F5 GoLast in Search restores 01 and the pattern highlight,
matching the [recorded transition](../reference/hiew-8.63.md#registered-windows-search-replay).
The packaged replay also checks the disabled button before any match
and after writing and discarding a byte. Both files keep their original
contents. The [core navigation test](../../crates/hiewbie-core/src/navigation_tests.rs)
checks the return stack and viewport independently.

## Browser routes for metadata, blocks, and Crypt

The menus and the Commands palette remain available when a browser reserves a
function key. The packaged Chromium replay exercises the command outcomes on
the [#304 integration tree](https://github.com/stokaro/hiewbie/pull/304/checks).

| Capability | Browser route and context | Shared evidence |
| --- | --- | --- |
| Names, comments, and color ranges | **Navigate → Names and annotations** or **F12 Names** in Hex and Decode. Use the same dialog to add metadata, navigate, and import or export a revision-bound sidecar. | Packaged Chromium checks an exact sidecar and unchanged input. The [browser and native handoff](https://github.com/stokaro/hiewbie/pull/296) checks V3 and V2 sidecars, replacement refusal, canceled import, and pending edit preservation. |
| Bookmarks | **Navigate → Bookmarks** in a document view. Enable **Include view bookmarks in sidecar** in the annotation workflow to transfer slots. | The [browser and native handoff](https://github.com/stokaro/hiewbie/pull/296) restores a slot at its saved position. |
| Raw block import | **Edit → Import block** or **Ctrl+F2 GetBlk** in Hex or Decode. Pick a local source and review an insert or overwrite range. | The [high-offset Chromium and native replay](https://github.com/stokaro/hiewbie/pull/299) confirms a 16 MiB transfer above 4 GiB, quota refusal, and exact bytes. |
| Pattern fill and raw block export | Mark a range in Hex or Decode view. Use **Edit → Fill selected block** or **Alt+F2 Fill**, and **File → Download raw block** or **F2 PutBlk**. | Packaged Chromium verifies raw and filled downloads independently and leaves the input unchanged. The native editor handles formatted printing and user XLT output. |
| Bounded Crypt | **Edit → Transform selected block** or **Alt+F3** in Hex or Decode view with a completed mark. In edit mode, use **Edit → Transform value at cursor** or **F7** and **Edit → Crypt settings** or **Ctrl+F7**. | The [Chromium and native replays](https://github.com/stokaro/hiewbie/pull/298) verify exact preview/download, limits, cancellation, read-only refusal, and one undoable application. |

Open browser workflows include [character writing](https://github.com/stokaro/hiewbie/issues/316)
and [different-byte search](https://github.com/stokaro/hiewbie/issues/315).
The completed [browser file-set acceptance](browser-file-set-parity-acceptance.md)
records search and reviewed replacement separately from native filesystem
publication.
The scoped Wasm plugin runtime remains tracked in
[#82](https://github.com/stokaro/hiewbie/issues/82).

## Reproducible gates

Run the focused adapter suite and the packaged browser replay with the pinned
toolchain:

```sh
cargo test --locked -p hiewbie-web
python3 scripts/build_web.py
node scripts/web_smoke.mjs dist/hiewbie-web.zip google-chrome
```

Repository-wide formatting, clippy, tests, and generated-file checks remain
mandatory in addition to this focused evidence. The Chromium replay uses only
generated fixtures and local browser `File`/`Blob` objects; it does not depend
on proprietary HIEW material.
