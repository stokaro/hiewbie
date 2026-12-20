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
