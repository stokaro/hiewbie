# Side panels for Hex and Decode

[#1146](https://github.com/stokaro/hiewbie/issues/1146) proposes using spare
columns for information about the current byte or instruction. The
[interactive mockups](../../experiments/wide-inspector-1146/index.html)
show a stacked inspector and separate columns using the same inputs.
Open the HTML file locally to change the view, terminal dimensions and layout.
The [delivery record](#delivery) follows the original study. It records
the owner's choices, the working controls and the checks on the two editors.

## What other tools do

| Tool | Documented behavior | Implication for hiewbie |
| --- | --- | --- |
| ImHex | The Data Inspector interprets the current bytes in multiple representations. Individual rows can be hidden, and the documentation cautions that a valid interpretation can still be wrong for the file. [Data Inspector](https://docs.werwolv.net/imhex/views/data-inspector) | Label raw values as interpretations. Start with a few integer widths and byte orders so a terminal pane stays easy to scan. |
| 010 Editor | The Inspector reads values at the cursor. Binary Templates provide a structured interpretation of recognized files. [Inspector](https://www.sweetscape.com/010editor/manual/Inspector.htm) · [Binary Templates](https://www.sweetscape.com/010editor/manual/IntroTemplates.htm) | Keep one cursor. Prefer a verified structured field for a recognized header and show the actual bytes and file range beside its meaning. |
| Ghidra | A memory-reference hover can show a Listing at the destination. The existing Xrefs display and a search for additional references are separate actions. [Code Browser help](https://github.com/NationalSecurityAgency/ghidra/blob/master/Ghidra/Features/Base/src/main/help/help/topics/CodeBrowserPlugin/CodeBrowser.htm) | Borrow the destination preview. Make it available by keyboard and keep incoming-reference scans behind the existing explicit command. |
| Far Manager | A separate Quick View follows the item selected in the active panel and can be toggled. [Far Manager help, Quick View](https://github.com/FarGroup/FarManager/blob/master/far/FarEng.hlf.m4) | Keep the editor as the active pane while context follows it. A hide action should leave navigation and selection in place. |

These are documentation observations. The mockups use hiewbie fixtures and
its own terminology.

The [follow-up evaluation](inspector-follow-ups.md) covers a transient pin,
file overview, more readings, and resident HXE views.

## Data available today

| Information | Existing path | Work for the first pane |
| --- | --- | --- |
| Byte, nearby values and selected range | The shared document reads logical bytes. Calculator typed reads already distinguish signedness, width, byte order, file offsets and mapped addresses. [Typed reads](../commands.md#calculator) | Take a small checked read at the cursor. Put the interpreted values beside the bytes. Show unavailable values at EOF when only some bytes fit. |
| Known header fields | Format readers expose [field identifiers and ranges](../../crates/hiewbie-core/src/formats.rs) for the structured header workflow. [#957](https://github.com/stokaro/hiewbie/issues/957) | Add a bounded lookup by physical file offset against the current parsed revision. Start with PE entry-point fields. The field width comes from the reader. |
| Selected instruction and checked destination | Code rows carry the instruction, branch, operand and explicit failure information. Existing follow commands resolve branches, memory operands and pointer slots using the active address map. [Code rows](../../crates/hiewbie-core/src/analysis.rs) · [Navigation implementation](../../crates/hiewbie-core/src/command.rs) | Share the read-only portion of target resolution with Follow. Compute a small preview without dispatching a jump or adding a return position. Preserve the distinction between an executable target and a data address. |
| Stable file context | [File identification and summary](../../crates/hiewbie-core/src/summary.rs) are already used by the CLI and the native and browser frontends under #994. | Reuse selected summary fields by document revision. Keep format parsing and identification out of cursor-motion handling. |
| Incoming references, strings and block statistics | These analyses can read outside the viewport. The editor already has explicit commands and cancellation. [Reference search](../commands.md#reference-search) | Keep them out of the default live pane. A later explicit action can reuse the existing work and its progress. |
| Extension views | HXE ABI 2 already presents bounded resident views in both frontends. The terminal switches between a focusable page and a side-by-side presentation at 96 columns. [Integrated plugin workflows](../adr/0013-integrated-plugin-workflows.md) | Reuse the frontend's viewport conventions. Define the built-in context first. Review structured contribution points after an example establishes what is missing. |

The [native layout](../commands.md#hex-viewport-movement) needs 142 cells for
32-byte short-address rows and 151 for long addresses. The renderer restores a
configured fixed row width when the pane grows. Decode gives its full x86
opcode column from 100 cells. The [browser renderer](../../web/README.md)
already fits widths independently and caps the workspace at 240 rendered
columns. Its header and file-list panels use the same format and summary data.

## Two layouts

| Terminal | Stacked inspector | Separate columns |
| --- | --- | --- |
| 80 × 25 | The entire terminal belongs to the editor. | The entire terminal belongs to the editor. |
| 132 × 28 | The cursor or destination appears first and file context appears below. The fixture retains 16 Hex bytes per row. The Decode editor keeps at least 100 cells. | Only the active context fits beside the editor. The file summary uses the existing command. |
| 220 × 36 | One pane starts just after the editor. The fixture keeps its 32-byte Hex rows and long addresses. | The live pane stays beside the editor and an independent file summary appears to its right. The long-address layout fits within 219 cells. |
| 132 × 12 | Show three lines of the active context to leave room for the editor. | Show the same compact context and leave the second pane closed. |

The stacked arrangement fits more terminals, keeps focus and reading distance
predictable, and lets the bottom group fall away in short windows. The
separate arrangement makes file context easier to keep in view on an
ultrawide display. It uses more width and adds a second place to look. In both
cases the first pane starts at the editor edge, even if the terminal extends
much farther right.

## Evidence from the current terminal

On Linux x86-64, build `5970b52` ran in a PTY at 80×25, 132×28, 220×36,
132×12, back to 80×25 and again to 220×36. The unchanged editor kept the
selected positions through those resizes. The mockups use its data and the
following independent fixture expectations:

| Input and view | Expected at the selected position |
| --- | --- |
| [Generated PE32+ fixture](../../scripts/pty_smoke.py), Hex at file offset `0xA8` | The four bytes `00 10 00 00` are `AddressOfEntryPoint`. The RVA `0x1000` maps to VA `0x140001000` and file offset `0x200` in `.text`. |
| Same fixture, Decode at file offset `0x200` | `EB 04` resolves to file offset `0x206` and VA `0x140001006`. The destination begins with byte `C3`, which decodes as `ret`. The source instruction stays selected. |
| Raw 64-byte file at `0x0` | Prefix `FF FE 00 80 41 42 43 00` gives unsigned/signed 16-bit values `65279`/`-257` in little-endian and `65534`/`-2` in big-endian. |
| Same prefix at `0x100000010` in a sparse file | The physical address stays above 4 GiB after narrow/wide and tall/short resizes. The byte prefix is unchanged, and the cursor does not move to its 32-bit suffix. |

The native PTY establishes current resize behavior. The proposed panels are
mockups. Chromium 156.0.8078.79 exercised all 32 combinations of input, layout
and terminal size in the mockup. The check compared panel counts and expected
values, verified that the editor and panels did not overflow horizontally, and
kept the selected row visible. That check covered the mockup only.

## Original recommendation

1. Use one optional stacked pane. The existing presentation is the default
   for both modes. Once enabled, the pane appears only when the configured Hex
   row and the Decode opcode and navigation columns still fit. Keep visibility
   stable across cursor moves and let the existing Help or command index
   expose the control once its name and binding are reviewed.
2. In Hex, support typed integers for the first bounded group of bytes and
   checked PE field context at the cursor. In Decode, preview a backed direct
   branch without changing the source cursor. For an unmapped target, report
   the target address and the mapping failure. Preserve the existing
   navigation command as the explicit action that actually follows it.
3. Keep the read budget small. A starting budget is 8 bytes for integer
   interpretations and up to 64 bytes or four decoded rows for a destination.
   Key the context on document revision, selected byte, effective mapping
   and mode. Drop old results on a file change, edit or newer request. Read
   existing parsed facts for file context instead of scanning the file when
   the cursor moves.
4. Exercise native and browser layouts with the same model. Assert the active
   digit, cursor, selection, pending edits and navigation history across
   show/hide, resize and mode change. Cover truncated headers, a target in
   zero-fill, raw EOF, long addresses and a sparse file above 4 GiB. Measure
   bounded read counts on cursor movement independently of viewport width.

After review, split implementation into the shared bounded model, native
layout and keyboard integration, then matching browser behavior. Keep the
second column, pinned results, automatic incoming references, whole-block
statistics and new HXE ABI work for separate decisions informed by the first
pane. The existing resident-view feature remains available for more elaborate
extension-driven inspection.

## Delivery

On December 28, 2026 the owner chose the single stack in
[WIDE-06](../ux-deviations.md#wide-06), [WIDE-07](../ux-deviations.md#wide-07)
and [WIDE-08](../ux-deviations.md#wide-08). The [controls](../commands.md#inspector)
apply to UI-004, UI-005, UI-008, UI-011, TERM-011 and TEST-011.
The comparison baseline is the recorded HIEW 8.63 Windows
[Hex viewport](../reference/hiew-8.63.md#hex-viewport) and
[x86 Decode viewport](../reference/hiew-8.63.md#x86-decode-viewport).
This adds a capability. No new run of the original program was needed.

| Work | Implementation and reproducible checks |
| --- | --- |
| [Shared readings #1714](https://github.com/stokaro/hiewbie/issues/1714) | [Inspector and counting source](../../crates/hiewbie-core/src/command/inspector.rs). Run `cargo test --locked -p hiewbie-core --lib inspector`. The source supplies at most three bytes per read. Count the bytes separately from normal viewport work at 128 consecutive offsets above 4 GiB. Check premature EOF, incomplete values, undo and unbacked destinations. |
| [Native #1715](https://github.com/stokaro/hiewbie/issues/1715) | [Cell tests](../../crates/hiewbie/src/terminal/wide_layout_tests.rs) and [PTY replay](../../scripts/pty_smoke.py), function `wide_hex_rows`. Run `cargo test --locked -p hiewbie --bin hiewbie wide_layout`. The tests cover the classic profile, a completed mark, a pending high digit, PE32+ entry-point bytes at A8h through ABh, long offsets and numbered navigation. |
| [Browser #1716](https://github.com/stokaro/hiewbie/issues/1716) | [Worker session tests](../../crates/hiewbie-web/src/session.rs) and [Chromium replay](../../scripts/web_smoke.mjs). Run `cargo test --locked -p hiewbie-web --lib inspector`. The packaged replay opens the View menu, measures the panel against the last byte cell and resizes through 2240, 900 and 2240 CSS pixels. |

The frame owns the entire reading. Hiding or changing mode replaces it.
There is no background job to cancel and no second worker response to
associate with a cursor. When a resize is pending, the browser hides a
reading too wide or tall for the current viewport. A resident extension
suppresses the panel even when the editor has focus. Both frontends keep
the ordinary row width and pointer targets.

The Hex reading takes up to eight logical bytes and uses only the current
parsed PE header. Decode uses the displayed row and the same checked
destination as Follow. It spends at most 48 bytes including any Thumb
halfword check. The initial delivery showed up to three instructions.
The follow-up in [WIDE-08](../ux-deviations.md#wide-08) uses the available
space and stops at the first detected block boundary. Shared tests cover
calls, jumps, x86 and AArch64 control flow, and height and byte limits.
The preview
does not replace the numbered viewport. Native Hex overlays an incomplete
digit for display. Browser editing already stages that digit. The native
Decode preview waits for the full byte before interpreting a changed branch.

### Browser observations

Chrome 159 on macOS arm64 ran a local development WASM build. The generated
sample starts with `E8 03 00 00 00 90 90 C3 B8 2A 00 00 00 C3`. At 2240×900
the editor measured 232 columns, at 900×900 it measured 100. The Inspector
hid and returned at the original cursor. With the high digit A staged it
read A8 through a hide/show cycle. The low digit completed the edit.
Discard restored E8. Decode showed the call target at 08h, the MOV, RET
and next NOP. The 1 key visited 08h and Backspace returned to 00h.
Text hid the panel and Hex restored it.

For a sparse file, put the same bytes at offset 100000000h, pad the last
32 KiB with NOPs and go to that offset in Hex. At 232 columns send Down
17 times per group, alternating on, off, on, off. Time each key to the
first animation frame observing a new worker frame. The first samples
were 13.6, 11.9, 20.0 and 11.9 ms. The medians of the next 16 were
15.5, 13.1, 13.4 and 11.9 ms. The final offset was 100000880h. These
are observations under concurrent build load. The automated bounds on
read volume are independent of timing and host load.

[Pinning and overview #1717](https://github.com/stokaro/hiewbie/issues/1717)
and [additional readings and HXE views #1718](https://github.com/stokaro/hiewbie/issues/1718)
remain separate. The original delivery had no saved preference. The owner
subsequently approved the native default and
[`layout.inspector`](../settings.md#inspector) in [WIDE-09](../ux-deviations.md#wide-09).
