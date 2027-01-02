# Compatibility implementation ledger

This ledger retains every requirement ID from [compatibility.md](compatibility.md).
It covers native byte editing, executable analysis and selected symbol tables. The [HIEW 8.63 report](evidence/requirement-replay.md)
identifies the workflows that define this baseline. Later releases are
tracked as best effort additions that may intentionally differ where only
announcement-level evidence exists. **Implemented**
means the stated initial behavior exists with the linked regression evidence;
**Partial** means only the recorded subset exists; **Planned** means no application
implementation is claimed. Actual platform results belong to the identified
commit's CI runs. No row is promoted to cross-platform **Verified** by configuration
alone. A [versioned Hiew 8.63 comparison][Reference] and selected Windows runtime
[observations][Observation] are recorded; neither establishes full runtime parity.
Later `$`, calculator, paste, reference, file path and [opt-in display settings](settings.md#later-ini-settings)
work is tracked in the
[post-8.63 inventory](post-8.63-inventory.md) without promoting any broad row.

## Implementation coverage

| Implemented | Verified | Partial | Planned | Implemented or Verified |
| --- | --- | --- | --- | --- |
| 156 | 1 | 0 | 0 | **157/157 (100%)** |

The [per-requirement replay](evidence/requirement-replay.md) pairs each
of the 157 requirements, 49 UX scenarios and 25 reference workflows
with an input and a named local check at a recorded revision. It links
the scenarios to the reference inventory, including the limits of each
comparison.
The [owner index](evidence/requirement-owners.md) links the implementation,
regression and release stories, including all 25 follow-ups from
[#664](https://github.com/stokaro/hiewbie/issues/664).

The [screen review](evidence/requirement-owners.md#contextual-commands-and-screen-review)
accounts for UI-005, UI-008 and UI-011. The [package report](evidence/main-candidate.md)
covers TERM-001, TEST-006 and TEST-014 for [`8026a710`](https://github.com/stokaro/hiewbie/commit/8026a7105601316471c00008841a01293283a4ad).
The [release](https://github.com/stokaro/hiewbie/releases/tag/v0.1.0) passed a separate
[download and verification](evidence/main-candidate.md#published-files).
The 157 rows measure implementation coverage. A passing sample does
not establish identical behavior on every input or host.

Current fixtures are generated in the linked tests: byte vectors, PE/ELF/Mach-O/TE
images, instruction encodings, temporary files, Unicode paths, sparse sources,
and PTY input. Workspace tests, native builds, real PTY scenarios, PTY-harness
regressions and integrated `wasm32-unknown-unknown` core compilation provide
separate evidence. The implementation PR and CI record actual commands, test
totals and available native-host results for each identified commit.

The [build strategy][Build] retains six native CI targets. The
[RISC-V qualifier] and [FreeBSD qualifier] exercise their extracted
tarballs in QEMU. FreeBSD x64 uses KVM, while Linux RISC-V and FreeBSD
ARM64 use CPU emulation.
The packaged [browser editor][Web editor] has a [Chromium replay][Web test]
with local import, shared commands, and an exact patched download. The
[release gate](https://github.com/stokaro/hiewbie/issues/98) requires
verification of both the candidate and the downloaded published assets.

The [capability catalog][Capabilities] reports compiled implementation scope
separately from the [per-artifact evidence contract][Runtime]. ISA-005–ISA-008
below are completed **tracked/evaluated roadmap outcomes**, as specified by
their requirement rows; their optional decoders and assemblers remain
unavailable. [Fuzzing][Fuzz] adds deterministic native/WASM corpus replay and
separate bounded coverage-guided campaigns, not a format-conformance claim.

The [#210 acceptance trace](evidence/code-assembly-search-acceptance.md) closes
its finite Code viewport, x86/AArch64 assembly, reversible patch, and semantic
instruction-search criteria. See the UI, ASM, SEARCH and ISA rows below for
additional dialogs, grammar, instruction extensions and the limits of each.

The [#223–#231 browser acceptance trace](evidence/browser-core-parity-acceptance.md)
closes its finite Text/search/Calculator, executable-inspection, multi-file,
contextual-prompt, and Hex-nibble workflow criteria. The UI, SEARCH, EDIT and
FMT rows cover later dialog, XLT, structural edit and format work.
[Browser version tests](evidence/browser-version-qualification.md) qualify a
specific archive and pair of browsers.

The [browser workbench][Web editor] adds desktop application and context menus
to the shared action handlers (UI-005, UI-007, UI-010, KEY-002). Menu opening
preserves the current byte, completed block, and edit transaction; targeted
execution uses an acknowledged, frame-checked pointer command. The F1–F12 bar
shows all twelve slots and its visibility does not gate shortcuts (UI-006).
The [packaged Chromium replay][Web test] records desktop keyboard, right-click,
menu-state, and exact-byte regressions. Browser Escape exits clean editing and
requires confirmation before discarding pending edits, after respecting active
menus, dialogs and operations (KEY-007). Touch long-press has an implementation
but no mobile qualification. These additions do not promote the broader
compatibility or release requirements below.

## UI

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| UI-001 | Implemented | [A], [T], [P], [Observation]: Text/Hex/Code share the document and cursor; the observed original preserves position across Enter cycling. |
| UI-002 | Implemented | [T], [P], [Commands], [Reference], [Observation]: separate F4 choice/Enter cycle, edit restores, Shift+F7 and Code/header/profile bindings. Visible function slots fill the bar above 80 columns. [Function bar replay] exercises a resized bar and dispatch from the rendered Hem slot. The macOS bar and Help use the `C-n` shortcut caption for Hem. Cmd+Up and Cmd+Down reach Ctrl+Home and Ctrl+End in the macOS document view and edit states. The [function-key sweep](evidence/hiew-8.63-windows-function-key-sweep.json) pairs all 48 function-key chords (F1 to F12 alone and with Shift, Ctrl or Alt) and the held Shift, Ctrl and Alt bars with their unavailable slots against HIEW 8.63 in Text, Hex and Decode view and edit, Hex and Decode with a block, Search, Goto, Files and History at 80×25 and 100×35. Text edit is a hiewbie addition with no HIEW state to pair. The labels, Search title, repeat without a query, Global availability, shadows and `jc` it found are fixed. The repeated sweep and the [paired dialog captures](evidence/hiew-8.63-windows-paired-dialogs.json) add the held Ctrl+Alt, Ctrl+Shift and Alt+Shift pairs in every state, 72h in 16-bit Decode, which matches, and Search after Esc. The browser bar names the Decode scan step that Alt+F9 selects next, `1byte` or `Comand`, and Shift+F7 without a query opens Search, as in HIEW ([Web test]). The candidate side was repeated on `5bf9f907`: 653 of 864 chords have the same effect at 80×25 and 652 at 100×35. Shift+F7 after a canceled area, the Search history rows and the block rows of the held Ctrl+Alt panel follow HIEW ([FK-54](ux-deviations.md#fk-54) to [FK-56](ux-deviations.md#fk-56)). The held Ctrl+Alt panel in Files and History, held Ctrl+Shift and Alt+Shift there, slot 1 of the held Ctrl layer in Search, the macro list footer and its Help window, and the held layer after ReRead and ReLoad follow HIEW too ([FK-30](ux-deviations.md#fk-30), [FK-35](ux-deviations.md#fk-35), [FK-37](ux-deviations.md#fk-37), [FK-47](ux-deviations.md#fk-47), [FK-48](ux-deviations.md#fk-48), [FK-58](ux-deviations.md#fk-58)); the bit editor Help keeps hiewbie's eight rows ([FK-57](ux-deviations.md#fk-57)). Ctrl+0 to Ctrl+8 macro replay starts at the cursor, as in HIEW ([MAC-05](ux-deviations.md#mac-05)). Each [FK entry](ux-deviations.md#fk-function-key-sweep) that the owner chose to follow HIEW names its regression ([#920](https://github.com/stokaro/hiewbie/issues/920)); the other differences of the rerun are approved hiewbie behavior, such as the [FK-01](ux-deviations.md#fk-01) notices and [REF-01](ux-deviations.md#ref-01). [698d2c45 · held-layer footers](evidence/terminal-acceptance.md#contextual-key-checks-for-665) passed on macOS arm64. Physical keys in Terminal.app 488.9 and iTerm2 3.7.10 were [recorded on macOS 27.2.1](evidence/terminal-acceptance.md#physical-keys-on-macos). Physical keys in Windows Terminal 1.25 were [recorded on Windows 10 21H2](evidence/terminal-acceptance.md#physical-keys-in-windows-terminal). |
| UI-003 | Implemented | [T], [ACLI], [Hex observation]: Raw/PE Hex title and access states, VA/file-offset display, and changed-byte colors have paired Windows evidence. [Base observations] cover signed title addresses and the switch to displaced physical row labels. With Base cleared, the Text title can show mapped PE addresses. [Paired LE/LX observations](evidence/hiew-8.63-windows-linear-headers.json) cover checked Hex and Decode titles after Entry, ObjTbl, and named export jumps. Decode switches from 16-bit to 32-bit at the LE or LX signature in the measured x86 images. The [compact Decode viewport](commands.md#resize-the-decode-opcode-column) keeps the complete cursor address, architecture, selected byte, and mnemonic at 23×5 in the generated regression and macOS PTY replay. Choosing a universal Mach-O member in Decode anchors its first row at that member, with native coverage at 23×5, 80×25, and 100×35. The [address presentation tests](evidence/base-address-domains.md) at `71d0ba9a` passed at 80×25 and 100×35 on raw, PE32, PE32+ and universal Mach-O data, including decoder overrides and physical offsets above 4 GiB. The Decode cancellation PTY restores the entry byte and viewport after clean and dirty edits. |
| UI-004 | Implemented | [A], [T]: the cursor survives all three views. In native Decode edit, [DEC-40](ux-deviations.md#dec-40) covers single-row scrolling across both edges. Native Page Up and Page Down keep the edit open in [Hex](ux-deviations.md#hex-01) and follow edited instructions in [Decode](ux-deviations.md#dec-41). The [terminal tests](../crates/hiewbie/src/terminal/tests.rs) check digit selection, discard and bounded reads. Branch return restores position and interpretation. Screen bookmarks restore mode-specific viewport state [Bookmark observation]. [Hex](reference/hiew-8.63.md#hex-viewport) and [Text](reference/hiew-8.63.md#text-is-a-line-oriented-view-with-encoding-and-layout-settings) support the observed Ctrl+Left/Right and Ctrl+Page Up/Down viewport shifts. Text paging and Ctrl+End have regressions for short and long rows, wrap mode, and EOF. A paired Windows replay matches all Text body rows and offsets in 30 navigation frames on three mixed-delimiter files. Backward movement beyond a read window honors UTF-8 and UTF-16 grapheme widths, clipped tabs, CRLF, and terminal resizing. Hex paging, F5 centering, end boundaries, and edit viewport restoration have paired reference coverage. Text F5 placement uses a bounded half-page of context and retains the original viewport for Backspace. A paired Windows replay covers exact byte and viewport restoration after switching through Text, bounded line alignment in wrapped and unwrapped views, and using the visible row as the search origin. [Up across the first Decode row](reference/hiew-8.63.md#scrolling-up-in-x86-decode) uses the displayed page height for x86 context. The [paired x86 Decode replay](reference/hiew-8.63.md#x86-decode-viewport) covers the last page, Page Down, centered Goto/Search/Other, byte selection inside an instruction, and Backspace viewport restoration. Paired Windows Decode replays also cover first-row placement for numbered x86 branches and restoration of the previous row and selected byte. Eight paired Hex-to-Decode transitions cover the first-page boundary, including the same byte at two terminal sizes. Registered Windows and native regressions cover the five-column backward tab rule at 80 and 100 columns and the F5 context change at a wrapped tab boundary. [Mode switches, page boundaries and centered reference placement](evidence/navigation-mode-acceptance.md) passed on `9437a18a` with generated PE and raw inputs, core tests, PTY replay and packaged Chromium. |
| UI-005 | Implemented | [Contextual commands](#ui-005-contextual-commands) |
| UI-006 | Implemented | [T], [Commands], [Hex observation]: the native document bars, executable index, and document Help use the same bindings as physical F-keys in Text, Hex, and Code view and edit states. Tests check Wrap and Unwrap labels, block and read-only availability, and argument navigation. Help uses the observed blank bar and wide slots. History and the argument list have their own bars. Windows and enhanced terminals that report standalone modifiers drive a temporary bar. The [paired Windows modifier replay](evidence/hiew-8.63-windows-document-modifiers.json) checks Ctrl, Shift, Alt, Ctrl+Alt, the Ctrl+Shift and Alt+Shift view layers, and Shift+F7 across Text, Hex, and Decode at two sizes. Mode, line feed, Calculator, encoding, assembler, integer, and export dialogs share local function bindings with their bars. Files, History, Search, Strings, and the PE summary and section table derive Help rows from the effective function bindings. The PE summary exposes Alt+F9 through Help and shows when TLS navigation is unavailable. Patch review Help opens export and preserves a separate destination and overwrite dialog. [P] runs Files reload and the Files/History transitions using ordinary keys. The Windows x64 ConPTY prompt replay covers Search direction and Area through Help and rejects an unmarked Block search. Fill derives its assembler action and unsupported-profile feedback from the same table as its function bar. The Text table pickers and Code assembler resolve their existing Help rows against their active function bindings and run eligible actions with Space. The CodePg replay enters the staged code page through Help, hides the caret behind nested Help, and restores its exact position on return. Bit and numeric Help run the active Not, Undo, and Update bindings. Unit, native PTY, and Windows x64 ConPTY tests verify exact bytes and staging before save. The Windows VT trace also shows the CodePg caret hidden in Help and restored to its prior cell. The [Windows numeric observation](reference/hiew-8.63.md#bit-and-fixed-width-integer-entry) covers the bit and integer outcomes at two sizes. The [numeric prompt replay](evidence/hiew-8.63-windows-numeric-prompts.json) checks that Goto, Insert, and structural confirmation keep the document commands inactive. The generated [native dialog inventory](reference/native-dialog-functions.md) checks the rendered function bar, Help rows, and availability in every inventoried dialog state, and the [document function inventory](reference/native-document-functions.md) checks every modifier layer in the 21 Text, Hex, and Code states against direct key presses; see the notes below the table. |
| UI-007 | Implemented | [T], [P], [Web test], [Windows prompt replay], [Mouse command model], [Mouse observation]: all currently implemented operations are keyboard-accessible. Native mouse clicks and wheel navigation in Text, Hex, and Decode are supplementary. Exact rendered targets cover bytes, instruction rows, scrollbars, Files, History, arguments, mode, Base, Strings, Help, input and numeric close controls, and the function bar. Completed drags select inclusive Hex and Decode blocks; Ctrl+drag shifts Hex and Text through existing commands. Matching press/release, resize, modal, and edit-state checks retire ambiguous gestures. The Windows native-console replay injects click, wheel, middle-button, and drag records and verifies exact saved bytes. The browser adapter uses checked frame targets for click, drag, wheel, middle-button return, and Hex input-column selection. [Strings mouse tests] and [Strings mouse replay] retain their deeper list and Type coverage. The licensed HIEW 8.63 runtime observation covers exact Hex and Decode hits, Text's inert reference click, wheel and scrollbar navigation, middle-button return, block transitions, Ctrl-drag, mode/Help/Files ownership, and the capture toggle. Hiewbie-specific Text clicks, direct block drag, Decode instruction-text block targets, and safe Ctrl-drag initiation are explicit. The [offset picker pointer replay](evidence/hiew-8.63-windows-offset-pointer.json) covers PE32 and PE32+ selection, activation, dismissal, and return in OffTbl, GoCurs, and Jump. |
| UI-008 | Implemented | [Screen comparisons](#ui-008-screen-comparisons) |
| UI-009 | Implemented | [Settings profiles](settings.md) offer Classic, High Contrast, Monochrome, and [Forest](ux-deviations.md#pal-01). Palette tests measure the semantic role pairs and verify glyphs and emphasis. Native PTY tests compare marked, dirty, read-only, diagnostic, and exact saved-byte behavior across palettes. The Chromium replay checks palette selection, persistence, and unchanged cursor and bytes. |
| UI-010 | Implemented | [T], [Commands]: Ctrl alternatives, keyboard header/profile dialogs, and the modifier-layer menu cover intercepted chords. The searchable native catalog runs shared command IDs with validated arguments. Cell tests compare 15 native view controls through both the catalog and their function keys. The PTY replay opens mode selection and Search through the catalog and returns from Search Help. Screen export Help offers the same format switch as F2, including after partial path entry. Ctrl+T toggles insertion in native input fields without Insert. Text and Hex edit accept Ctrl+B in place of Insert, with the same transaction and Help entry. Read block uses Ctrl+B for block placement independently. The extension catalog can open its manifest path from Help. Help in block import, block export, and Save Copy As restores the active field or review on dismissal and consumes paste while open. DOS, NE, and NetWare header Help runs the same checked navigation as physical keys. The raw base field returns to the selected decoder row. The [route inventory](reference/command-routes.md) separates shared editor operations from presentation and host actions. Every captured dialog function table with bindings must expose Ctrl+G or a tested chooser, modifier or recovery alternative. |
| UI-011 | Implemented | [Visible differences](#ui-011-visible-differences) |
| UI-012 | Implemented | [T], [P], [Help observation], [Commands]: Contextual Help preserves modal state. Tests verify the PE checksum preview is unchanged on Help dismissal and the read-only ELF logical view retains its scroll position. Catalog history and Help preserve the filter or argument draft, and recalling an argument requires a separate submission. Offset and integer choosers retain their selection when Help closes. Block transfers, length changes, and macro management retain their pending operation or selected step when Help closes. Search Help lists both screen export chords. F1 then Slash opens the executable schema catalog, and Tab opens the modifier layers. The opt-in key report shows negotiated mode and decoded events. The [contextual Help audit](reference/hiew-8.63.md#contextual-help-audit) gives every label of the historical Help lists a disposition and an owner. The [key report](adr/0002-terminal-input.md#terminal-key-report) identifies rejected VT shortcuts without their content, separately from paste. The [dialog inventory](reference/native-dialog-functions.md) checks return through Help, preserving rendered cells, caret, selection, generation and bytes. The PE resource list reveals F9 Filter on its first action as observed in [#379](https://github.com/stokaro/hiewbie/issues/379). Physical modifier and caret observations remain separate in [#665](https://github.com/stokaro/hiewbie/issues/665) and [#667](https://github.com/stokaro/hiewbie/issues/667). |
| UI-013 | Implemented | [F], [D], [A], [T]: bounded viewport, metadata reads and per-row decoding; no eager whole-file disassembly or indexing. |
| UI-014 | Implemented | [CLI], [P]: ordinary editing has no network/service dependency. Only an extension can send a request, and only after the user allows it. |
| UI-015 | Implemented | [P], [Input]: mode tests verify setup diagnostics and cleanup after a failed command or a Rust panic with an active caret. Unix PTY and Windows x64 ConPTY cover render and save failures, terminal cleanup, and a subsequent shell command. macOS also covers input errors and EOF. Windows x64 covers session input errors, normal exit, startup macro failure, and delivered Ctrl+C/Ctrl+Break. Native Windows ARM64 also passes the attached lifecycle regression. Terminal.app, iTerm2, Kitty and Windows Terminal restore the screen, the modes and the shell in the [terminal acceptance record]. |
| UI-016 | Implemented | [Settings profiles](settings.md), native CLI tests, PTY replay, and the Windows ConPTY settings scenario cover versioned preferences, HIEW INI migration, isolated state, key collision handling, CLI precedence, safe fallback, and KbdFlush. Ctrl+F10 and clean shutdown publish state separately from F9. The [one-way SAV importer](settings.md#import-hiew-863-session-history) covers HIEW 8.63 format 4. Synthetic regressions check recency, view modes, coordinates, path remapping and preservation of the source and existing destination files. |

For `UI-006` and `UI-012`, the generated [native dialog inventory](reference/native-dialog-functions.md)
checks effective function-key bindings and availability from rendered frames
and links each covered state to the reference scenario and owning issues.
Where a state accepts Ctrl+G, the same test opens Help and requires a row for
every labeled footer function with matching availability. That check added
Ctrl+G to the encoding chooser and the name field, and a Help row for LE/LX
EntDDB. Help runs a selected row by passing its key event to the same dialog
handler. In the document view, a second table test covers Text, Hex, and Code
in view, edit, and read-only states, with and without a block. It runs each of
the 503 available non-Help bindings from the Ctrl+/ layer menu, including
modified F1, and follows matching Help rows. The screen, action, cursor,
selection, generation, bytes and edit state must match a direct key press.
The test also enters 467 commands and their arguments through the ID catalog.
A refusal keeps the catalog open for correction. Binary overwrite F3 also
moves one byte on this input. For 32 editor cases the test compares macro
playback and `--replay-commands`, including selection and rejection reasons.
The [document function inventory](reference/native-document-functions.md#enter-escape-and-backspace)
also records Enter, Escape, and Backspace in the same 21 states. A test checks
the contract rows: Enter cycles the view mode and opens the Code edit
assembler, Escape quits from view, discards an edit, and first cancels a mark
in progress, and Backspace returns after Goto and restores the previous edited
byte.
The paired Windows observations establish original behavior where recorded.
[OffTbl Help](evidence/hiew-8.63-windows-offset-help.json) verifies the F1
label, return to the same selection, and the exact physical offset followed
on Backspace. Ctrl+G reaches the same Help from OffTbl, GoCurs, and Jump.
The [executable review PTY cases][P] check the local Help and command
ownership in a PE checksum review and an ELF logical section. The checksum
is published only after Enter stages it and F9 saves. Modified navigation
leaves the read-only ELF viewport unchanged.
Generated save-panel tests verify that confirmations and write progress
keep the document function keys inactive, and that F9 and Ctrl+S use the
same device-recovery action without changing pending edit state.
See [#374](https://github.com/stokaro/hiewbie/issues/374).
For `UI-006`, `UI-012`, and `TERM-008/009`, the [native prompt replay][P]
checks device selection from Files Help, the exact returned path and caret,
and equivalent validation through F3 and Ctrl+G followed by Space. The
unit tests also check read-only unavailability and keep review adoption
behind an explicit Enter after closing Help. The fixtures need no actual
device. See [#375](https://github.com/stokaro/hiewbie/issues/375).
The same requirements cover the Strings Store path. The unit and
[native prompt replay][P] check exact caret recovery, plain Enter submission,
and the separate overwrite confirmation. The native PTY also verifies
successful output bytes and that failed paths stay out of history.
See [#376](https://github.com/stokaro/hiewbie/issues/376) and the
[registered HIEW observation](reference/hiew-8.63.md#h22-mixed-string-lists).
Display Base shares the preset list and input bindings between the footer,
Help and dispatch. Its native tests cover plain and Ctrl layers, restoring
the draft and caret, and equivalent anchoring through Help and direct keys.
See [#377](https://github.com/stokaro/hiewbie/issues/377) and the
[registered Base footer replay](evidence/hiew-8.63-windows-base-footer.json).
The [paired Base Help replay](evidence/hiew-8.63-windows-base-caret.json)
checks the list and draft caret across Help and cancellation for a raw file
and mapped PE32+ at 80×25 and 100×35. Both editors preserve the original
viewport and file. Hiewbie also accepts F1 and Ctrl+G while editing the preset.
Write block exposes Files from the native path field through F9 and Help.
The native PTY checks exact draft and caret restoration on Escape, path
selection without a write, and preservation of destination bytes outside
the explicitly confirmed range. See [#378](https://github.com/stokaro/hiewbie/issues/378)
and the [paired Windows replay](evidence/hiew-8.63-windows-block-output-picker.json).
Write block also exports UTF-16LE through the OEM code page from the first
selected byte. The block export tests verify CP437, CP866, and refusal of
invalid or unmappable input after staging. See [#380](https://github.com/stokaro/hiewbie/issues/380)
and the [registered OEM replay](evidence/hiew-8.63-windows-block-oem-export.json).
ELF, Mach-O, and TE header and metadata panels share their F-key bindings
with contextual Help and accept Ctrl+G on legacy transports. Terminal tests
compare the available commands, checked entry offsets, and document bytes.
The [native PTY replay][P] runs TE Entry through Help, saves the exact byte,
and verifies that dismissing Help keeps the selected relocation.
See [#367](https://github.com/stokaro/hiewbie/issues/367).
For `UI-005`, `UI-006`, and `TERM-008`, the ordinary and delay-load PE DLL
pickers show their own Help binding. The native regression checks F1 and
Ctrl+G, exact picker restoration, filter application, and unchanged cursor,
navigation history, and source bytes. The [paired Windows replay](evidence/hiew-8.63-windows-pe-dll-picker-help.json)
covers both PE classes at 80×25 and 100×35.
The PE resource string mask uses the native input cursor shape only while
the field owns focus. Its regression checks that Help and history relinquish
the shape, then restore the field without changing its draft or source bytes.

For `UI-003`, `UI-011`, `TEST-002`, and `TEST-003`, the
[paired Windows access-token replay](evidence/hiew-8.63-windows-access-tokens.json)
compares FRO, FRI, FWO, and FUO, including the read-only edit refusal and
writable save and reopen. Both editors preserve the original bytes during
editing, then publish the same single-byte change on F9. The macOS PTY also
checks title tokens, the exact saved bytes after reopen, and read-only refusal.

For `UI-004`, `UI-008`, and `EDIT-017`, the [native viewport replay][P]
checks a tab beyond the Text read window and a pending Hex digit at a row
boundary. The Apple Silicon macOS and Linux x64 PTY cases verify the exact
Text rows, offset, and PercentBar, and verify that a replaced source leaves
the Hex caret and edits available for discard.

For the browser subsets of `UI-008` and `TEST-014`, the [packaged Chromium
replay][Web test] checks viewport row identity, the unchanged address cell,
and keyboard focus through Hex edits and undo/redo. It also checks the
selected offset and exact patched download after resizing, and HIEW's open
alerts of a damaged PE, one at a time, with the parser's message on the status
row after the last ([open alerts in the browser](ux-deviations.md#open-alerts-in-the-browser)).

For `UI-012`, the [paired Windows Search overwrite replay](evidence/hiew-8.63-windows-search-overwrite.json)
checks default editing in both fields, the mirrored query, the exact caret
after returning from F1, and byte offsets `08h` and `19h`. The reference run
showed a missing Help companion notice. Hiewbie also replays contextual Help
with [native PTY input][P].

For `UI-006`, `UI-012`, and `TERM-008/009`, the [modal command replay](evidence/hiew-8.63-windows-modal-help.json)
compares Base and previous block selection with licensed HIEW on Windows.
Hiewbie's Base and Read block Help send Space through the existing function
handlers. The native PTY verifies that pasted controls leave both Help
panels in place and that I opens the same File information panel as F2.
The [shared Help replay](evidence/legacy-modal-help-acceptance.json) verifies
Ctrl+G in Calculator, Save Copy As, Read block, and CodePg on macOS PTY or
Windows ConPTY. The context advertises Help when it can run it. The tests
keep Goto on Ctrl+G in the document view, and cover draft preservation,
paste rejection, and explicit acceptance after leaving Help.
Chromium on the recorded source revision also verifies Calculator and Search
paste handling, including invalid data and oversized Search input.
The [native file-set and replacement replays][P] use F1, arrows, and Space
to change the search and replacement encodings, toggle diagnostics, open
replacement review, and exclude a target file. They verify that paste into
Help cannot alter the drafts and that dismissing Help over the final
confirmation cannot publish changes. The accepted plan writes the exact
included bytes and leaves excluded files untouched.
The [Windows x64 file-set replay](evidence/windows-file-set-help-conpty.json)
uses real console key records and the Windows clipboard in raw ConPTY on
Server Core build 20348. It checks Ctrl+V and Shift+Insert in the active
query, mask, and replacement fields. It verifies that closing Help over the
final confirmation leaves both files intact, then checks the exact saved
and recovery bytes, excluded-file timestamp, and restored console state.
The [Fill block paste replay](evidence/fill-paste-acceptance.json) uses the
Windows clipboard in the paired pattern fields and nested assembler. It
checks atomic rejection, unchanged draft and caret, and exact saved bytes
after separate assembly, fill, and save commands. The packaged Chromium
replay rejects control, oversized, and invalid Hex input in the Fill block
form and verifies the exact 16 MiB download after explicit submission.
The [native symbol mask tests](../crates/hiewbie/src/terminal/tests.rs) compare
the effective Filter command with its Help row for both PE import fields and
the PE, NE, LE, and LX export lists. Field Help and History restore the same
draft and caret. Control bytes, oversized data, and non-ASCII paste preserve
the draft, selection, and source. The [native PTY replay][P] exercises the
PE fields with terminal paste. The [resource-string mask](commands.md#analysis-contexts)
has its own UTF-16 matching rules and paired Windows evidence.
The resource-string list also offers Filter through F1 or Ctrl+G followed by
Space. The native regression compares the resulting mask, selected resource,
and cancellation with F9, and verifies that mask history suppresses Help
and leaves the draft unchanged after paste. See [#379](https://github.com/stokaro/hiewbie/issues/379).
The [paired Windows symbol mask replay](evidence/hiew-8.63-windows-symbol-mask-help.json)
matches initial and edited caret positions in the three PE fields. The
observed HIEW installation reported an unavailable Help file. Hiewbie opened
field Help and restored the draft after nested Help and clipboard input.
The [Windows Names replay](evidence/hiew-8.63-windows-names-help.json) checks
F1 and Space in Names and in the import review. It rejects a multiline clipboard
path; at its candidate commit the path field also had Help, which HIEW's path
prompt now replaces ([#942](https://github.com/stokaro/hiewbie/issues/942)).
The licensed reference reported a missing Help file in Names and imported the
same generated record with F12 at zero offset shift. Both kept the inspected
file and NAMET input unchanged. The native PTY also verifies the F12 import
report, F10 and F11, Merge and Replace of a linker map, and explicit sidecar
save.
The [Windows Crypt replay](evidence/hiew-8.63-windows-crypt-help.json) verifies
contextual F9 Store and Export labels, Shift+Insert in the program and export
fields, and preservation of both drafts through Help. F1, arrows, and Space
open Preview and Export without changing the source. The macOS PTY also
checks exact Store, Apply, and read-only export results.
The [GoErr comparison](evidence/hiew-8.63-windows-crypt-goerr.json) checks F6
and Help on the actual source line after a runtime error. The Windows replay
covers a blank and a comment before that instruction. Tests also cover syntax
errors, invalidation after editing, and retained pending document edits. The
observed HIEW command marked the failing instruction on reopening CryBlk, and
F6 left the separately selected previous line in place. HIEW's CryBlk F7
published a completed block directly. Hiewbie still uses Preview, Apply, and
Save.

The native Files panel has separate [Windows observations][Files observation]
and a [PTY replay][Files replay] of the startup and F9 workflow. For issue
[#33](https://github.com/stokaro/hiewbie/issues/33), [Files cells] and a
[macOS PTY replay][Files continuation] cover the hiewbie continuation command,
using generated directories with files beyond the 16,384-entry batch limit.
Original large-directory behavior remains unobserved. A
[registered Windows replay](reference/hiew-8.63.md#file-listing) matched the
ordered file rows for 12 filename masks. The native regression also checks
wildcard width and path preservation for Unicode names. The
[history observations][History observation] and [history replay][History replay]
cover visiting, switching, and reopening files.
The [alternate path replay](evidence/history-alternate-acceptance.json)
checks that the History footer, physical keys, and runnable Help agree on
the selected path action. Windows ConPTY and macOS PTY both verify that
the draft survives a missing-file error and Escape retains the active file.
Both transports also verify that F1 and Ctrl+G preserve the path and caret
through field Help, and that paste under Help leaves the draft unchanged.
The [H24 Windows observation](reference/hiew-8.63.md#h24-screen-export)
records the original padded single-byte body with CRLF. [P] verifies the native
default byte format in Text, Hex, and Decode, plus explicit full-frame UTF-8,
resizing, modal capture, and overwrite confirmation. The generated Text Search
overlay matched all 1,863 reference bytes at 80×25. [P] also covers a pending
Hex nibble and staged byte through export, path history, cancellation,
read-only refusal, and source alias refusal with exact bytes and timestamps.
The same replay checks Unicode paths, caret edits, explicit replace
confirmation, and rejection of pasted terminal controls. The native command
catalog produces the same dirty Hex frame as Alt+P, including a pending digit.
The checked publication failure preserves the two destination files, path
history, marked range, edit caret, and source. The [browser screen replay](evidence/browser-screen-frame.json)
verifies the exact displayed frame through a racing worker resize, a one-byte
export for a combined Big5 Text cell, and independent patched downloads.
The [older screen replay][Screen replay]
records the former UTF-8 default. The Windows ConPTY replay compares the
OEM clipboard payload against the file export of the same frozen frame.
The [paired console-code-page replay](evidence/hiew-8.63-windows-screen-export-code-pages.json)
confirms exact Text, Hex, and Decode exports, guarded overwrite, and the OEM
clipboard payload in both editors with console and system OEM pages
independently set to CP437 or CP866. It also records the original's
system-dependent glyphs and hiewbie's fixed default CP437 display.
It also checks Unicode full-frame copy and exact subsequent Hex save.
Other Windows OEM settings remain unmeasured. On macOS, Linux and FreeBSD, `*` copies
both formats as Unicode text. The `clipboard` PTY scenario checks the text that the
clipboard programs of the desktop get, and `screen_export` the OSC 52 sequence that a
terminal gets in an SSH session.

### UI-005 contextual commands

#### Dialog and edit state

The [review at `0f484e99`](evidence/requirement-owners.md#contextual-commands-and-screen-review)
combines the state-dependent dispatch tests with the paired modifier
and window comparisons below.

The [terminal tests][T] and [Windows observations][Observation] cover command
selection in view, edit, Search, recovery, mode, header and profile dialogs.
The two-field search dialog has its own help and contextual
bindings.
Block tracking, active-mark cancellation, scoped search, Write block,
Calculator, and the file lists have tests.
Native Hex and Decode double-click use the shared block mark with [P] coverage.
In browser Hex, [Chromium replay][Web test] verifies that F3, double-click, and the
context menu open editing and retain an immediate digit.
A stale context edit cannot apply its queued digit or save to another transaction.
[Integer tests] and [Integer replay] cover contextual Hex bit and typed value editing.

#### Modifier layers and function keys

The idle Windows editor handles modifier transitions.
The [paired H12 replay](evidence/hiew-8.63-windows-block-modifiers.json) checks
Ctrl+Multiply and Alt+Multiply against the reference at two geometries, including
live, fixed, and reversed marks.
The [function-key sweep](evidence/hiew-8.63-windows-function-key-sweep.json) also
pairs the window each function key opens in every state, by frame position and size,
and the Shift, Ctrl and Alt layers inside Search, Goto, Files and History.
[`dialog_shadows_keep_the_document_glyphs`](../crates/hiewbie/src/terminal/tests.rs)
covers the shadow it measured.
Each FK entry that the owner chose to follow HIEW names its regression
([#920](https://github.com/stokaro/hiewbie/issues/920)).
The [Windows x64 package](https://github.com/stokaro/hiewbie/actions/runs/50609652396)
from `102f9a02` ran in raw ConPTY on the 32-line CRLF fixture.
All 1,728 chords preserved the input. Matching effects rose to 656/864 at
80×25 and 655/864 at 100×35. At each size 196 chords added a refusal notice
and 116/126 footer layers agreed. The
[sweep tests](../scripts/test_normalize_function_key_sweep.py) require all
states, keys, layers and the individual decisions for the remaining effects.
[698d2c45 · modifier release and modal focus](evidence/terminal-acceptance.md#contextual-key-checks-for-665) passed on macOS
arm64.
Physical keys in Terminal.app 488.9 and iTerm2 3.7.10 were [recorded on macOS 27.2.1](evidence/terminal-acceptance.md#physical-keys-on-macos).
Physical keys in Windows Terminal 1.25 were [recorded on Windows 10 21H2](evidence/terminal-acceptance.md#physical-keys-in-windows-terminal).

#### Crypt and XOR

The Crypt window and the XOR string frame follow HIEW at 80×25 and 100×35 (FK-24 and
FK-25 in the [UX decision register](ux-deviations.md#fk-function-key-sweep),
[`crypt_window_matches_hiew_geometry`](../crates/hiewbie/src/terminal/tests.rs) and
`xor_string_window_matches_hiew_geometry`).
In the Crypt window F11 `Trace` runs one instruction on the registers without touching
the file, and Plus and Minus move the start line, as the [HIEW replay](evidence/hiew-8.63-windows-crypt-trace.json) measured.
[`crypt_trace_tests.rs`](../crates/hiewbie/src/terminal/crypt_trace_tests.rs) checks
the footer, the arrow, the registers and the `Division by 0` alert at 80×25 and 100×35
([#937](https://github.com/stokaro/hiewbie/issues/937)).
Enter checks each line with HIEW's `Illegal instruction` alert, Insert adds an empty
line at once, and the bar keeps the layer of the last key.
Comment and blank lines
with an instruction-number gutter are an approved improvement
([CRY-01](ux-deviations.md#cry-01)).
The [browser adapter](../crates/hiewbie-web/src/session/crypt.rs) calls the same
Trace and start-line commands and rejects a stale ticket or an active preview.

#### Prompts and contextual Help

The [browser prompt replay](evidence/browser-core-parity-acceptance.md#help-in-an-active-dialog)
checks the active shortcuts in Goto, Calculator and Search. F1 uses the
modal controls, including case, alignment and the last valid hit. Escape
restores the draft and the appropriate set of keys.

The name, Insert and print prompts and the Truncate and Delete block questions now
follow HIEW (FK-13, FK-14, FK-26 to FK-28).
[`fk_prompt_tests.rs`](../crates/hiewbie/src/terminal/fk_prompt_tests.rs) checks their
cells at 80×25 and 100×35.
The integer bit and value panels follow HIEW's untitled one-line windows (FK-22,
FK-23).
[`fk_integer_tests.rs`](../crates/hiewbie/src/terminal/fk_integer_tests.rs)
checks their cells, caret and footers at 80×25 and 100×35.
Help in Search, Hex edit and Files uses HIEW's frame heights (FK-38).
[`fk_help_tests.rs`](../crates/hiewbie/src/terminal/fk_help_tests.rs) checks them at
80×25 and 100×35.
The [paired dialog captures](evidence/hiew-8.63-windows-paired-dialogs.json) measure
Search typing and pattern history, the integer bit and value panels, the table chooser
and byte chart, the license panel, the macro slot list and Tab in History at 80×25 and
100×35.
The bit and value panels put their cells and caret where HIEW does, and the byte chart
and History follow HIEW after [#930](https://github.com/stokaro/hiewbie/pull/930).

#### Search and pattern history

Search follows HIEW for Hex typing, pattern history, a canceled direction and the
ASCII preview ([FK-42](ux-deviations.md#fk-42) to [FK-44](ux-deviations.md#fk-44),
[FK-51](ux-deviations.md#fk-51)).
The owner approved hiewbie's one-digit Backspace in
the Hex field ([FK-50](ux-deviations.md#fk-50)).

#### Ctrl+F3 replacement

Ctrl+F3 opens HIEW's Search window with a replacement part at the measured position,
caret and footer ([FK-10](ux-deviations.md#fk-10),
[`replace_window_tests.rs`](../crates/hiewbie/src/terminal/replace_window_tests.rs)).
Its second Enter asks Y, N or A at each match in HIEW's `Replace` window, overwrites
in place and writes once when the run ends, and F9 Review opens hiewbie's review
([FK-52](ux-deviations.md#fk-52),
[`replace_run_tests.rs`](../crates/hiewbie/src/terminal/replace_run_tests.rs)).
The [paired Windows replay](reference/hiew-8.63.md#replacement-write-times)
and [native PTY](../scripts/pty_smoke.py) check file bytes and modification
times at the end of the run and after both Esc and F10 exits.
When pending replacements exceed 1 MiB, the editor moves them to a private
file and saves the document once at the end of the run. The
[spill tests](../crates/hiewbie/src/terminal/replace_spill_tests.rs)
cover the final bytes, cancellation, write failures and one-step Undo
and Redo of the pending run across moves to disk
([#1010](https://github.com/stokaro/hiewbie/issues/1010),
[ADR 0017](adr/0017-pending-edit-spill.md)).

For [#1076](https://github.com/stokaro/hiewbie/issues/1076), native regular
files keep structural commands available when pending overwrites are on disk.
The [byte model](../crates/hiewbie-core/src/document/spill_tests/mapping.rs)
checks logical extents through Undo and Redo. [Command tests](../crates/hiewbie-core/src/document/spill_tests/commands.rs)
cover Crypt, block fill and snapshot import. [Native save tests](../crates/hiewbie/src/file/spill.rs)
check reviewed HEM writes over 1 MiB, failed saves and exact bytes on reopen.
The [interruption test](../crates/hiewbie/src/file/recovery/tests.rs) kills
a process during save and checks the recovered copy and untouched original.

For [#1079](https://github.com/stokaro/hiewbie/issues/1079), EDIT-009 and
EDIT-017 retain a failed transaction when both copies of a pending record
are damaged. [Core tests](../crates/hiewbie-core/src/document/spill_tests/salvage.rs)
verify which logical windows need baseline bytes. [Terminal tests](../crates/hiewbie/src/terminal/salvage_tests.rs)
check the reviewed output, cancellation, a changed revision and the full
contents of a separate copy. [SPILL-01](ux-deviations.md#spill-01) tracks
the additional confirmation separately from H05's ordinary F9 path.

For [#1080](https://github.com/stokaro/hiewbie/issues/1080), EDIT-002,
EDIT-009 and EDIT-017 share the native [pre-save journal](adr/0017-pending-edit-spill.md#pre-save-journal).
[Process tests](../crates/hiewbie/src/file/recovery/pending/tests.rs)
kill a writer before F9 with pending edits in memory, on disk and after
structural changes. [Terminal tests](../crates/hiewbie/src/terminal/pending_tests.rs)
and the [PTY replay](../scripts/pty_smoke.py) cover explicit recovery,
discard, opt-out and exact saved bytes. The PTY sends N and Y followed
by F9 before the question appears and checks the original file and
the entire draft. A separate process kill checks a Unicode OEM append
after a partial word. On a return through History, Backspace retracts
that append, Undo and Redo reverse the retraction and F9 changes just
the last original byte. Hidden questions also refuse a decision after a
resize. [SPILL-02](ux-deviations.md#spill-02)
tracks the added offer. The historical H05 observations remain unchanged.

#### F12 Names

F12 Names follows the [measured HIEW list](reference/hiew-8.63.md#h22-names-list) at
80×25 and 100×35 for the frame, `+;` title, rows, typed-letter search, footer availability
and F2 to Shift+F12 (FK-39,
[`names_list_takes_the_hiew_frame_title_rows_and_footer`](../crates/hiewbie/src/terminal/names_list_tests.rs)).
Bookmark persistence, reconciliation and reattachment stay on the Ctrl layer as
additions the owner approved on 2026-12-19 ([H22-11 and H22-12](ux-deviations.md#h22-11)).
F10 Load, F11 Store, F12 Import and Shift+F12 Export open HIEW's path prompt.
The [measurements](reference/hiew-8.63.md#h22-names-list) and
[`names_file_tests.rs`](../crates/hiewbie/src/terminal/names_file_tests.rs)
cover loading, storing, import reports and overwrite confirmation. The list
follows the observed F8 save question, case-insensitive sorting, F6 shift
from the selected entry (including decimal distances with `t`), and Page Up
and Page Down ([#942](https://github.com/stokaro/hiewbie/issues/942)).
The owner approved linker map handling, checked address arithmetic, color
swatches and the Ctrl+F2 filter, scrolling reports, the sibling `.names`
import prompt and the unsaved annotations question
([H22-13 to H22-18](ux-deviations.md#h22-13)).
F6, F10 and F12 preserve names and comments in BSS and zero-filled tails.
The [round trips](../crates/hiewbie-core/src/annotations/name_transfer.rs)
and [cell regressions](../crates/hiewbie/src/terminal/names_list_tests.rs)
cover the virtual label and the refusal to navigate without a file offset
([H22-14](ux-deviations.md#h22-14)).

#### Header windows and open alerts

F8 on a file without an executable header opens HIEW's MZ window over the first 40h
bytes, and F3 there HIEW's DOS header list ([FK-19](ux-deviations.md#fk-19),
[`fk_19_raw_mz_window_matches_hiew_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/structure_tests.rs),
[`fk_19_raw_mz_edit_opens_hiews_dos_list_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/pe_edit_tests.rs)).
F3 in the ELF, Mach-O, NE, LE, LX, NetWare and DOS windows opens HIEW's header list of
that format with its rows, name lists and editors
([evidence](evidence/hiew-8.63-windows-header-lists.json),
[`header_list_tests.rs`](../crates/hiewbie/src/terminal/header_list_tests.rs)).
The pages of extension format views take the same list, with the summary on the status
row ([EXT-01](ux-deviations.md#ext-01), approved on 2026-12-19,
[`format_view_pages_take_hiews_header_list_at_80x25_and_100x35`](../crates/hiewbie/src/terminal/extensions_tests.rs)).
A TE, PE, ELF, MZ, Mach-O (thin or universal), NE, LE, LX or NetWare file whose header
fails its checks keeps its window over the stored bytes, with `??` for missing bytes,
failing values in red and the parser's message on the status row
([HDR-05](ux-deviations.md#hdr-05),
[`te_header_tests.rs`](../crates/hiewbie/src/terminal/te_header_tests.rs),
[`pe_inspection_tests.rs`](../crates/hiewbie/src/terminal/pe_inspection_tests.rs),
[`elf_inspection_tests.rs`](../crates/hiewbie/src/terminal/elf_inspection_tests.rs),
[`mz_inspection_tests.rs`](../crates/hiewbie/src/terminal/mz_inspection_tests.rs),
[`macho_inspection_tests.rs`](../crates/hiewbie/src/terminal/macho_inspection_tests.rs),
[`ne_inspection_tests.rs`](../crates/hiewbie/src/terminal/ne_inspection_tests.rs),
[`linear_inspection_tests.rs`](../crates/hiewbie/src/terminal/linear_inspection_tests.rs),
[`netware_inspection_tests.rs`](../crates/hiewbie/src/terminal/netware_inspection_tests.rs)),
and no field of such a reading reaches an editor or a save
([`tolerant_header_tests.rs`](../crates/hiewbie/src/terminal/tolerant_header_tests.rs)).
A PE, NE, LE or LX keeps its window behind a valid DOS stub too, OldHdr opens HIEW's
stub panel with the parse message on the status row, and the PE window has HIEW's
Overlay row above the `Decoder` row.
Opening a damaged PE, ELF, NE or Mach-O shows HIEW's alerts under HIEW's measured
conditions, one after another with HIEW's progress windows, again after ReLoad and not
after ReRead, with the parser's message on the status row after the last
([HDR-06](ux-deviations.md#hdr-06) to [HDR-23](ux-deviations.md#hdr-23),
[`open_alert_tests.rs`](../crates/hiewbie/src/terminal/open_alert_tests.rs)).
The browser queues the same alerts through the core rules and shows the parser's
message after the last dialog closes ([browser alert behavior](ux-deviations.md#open-alerts-in-the-browser),
[`session/open_alert_tests.rs`](../crates/hiewbie-web/src/session/open_alert_tests.rs)).
A universal file with no readable member opens its member table alone, and a Java
class file, which shares the magic, HIEW's MZ window
([MACHO-03](ux-deviations.md#macho-03),
[`a_universal_file_with_no_member_to_read_opens_its_member_table`](../crates/hiewbie/src/terminal/macho_inspection_tests.rs)).
Enter on a damaged universal member shows HIEW's alert over the table, and a member
hiewbie reads shows none ([MACHO-04](ux-deviations.md#macho-04) to
[MACHO-07](ux-deviations.md#macho-07)).
With `--dos-com`, F8 opens hiewbie's COM window in the frame and key bar of HIEW's MZ
window, and the NES cartridge window keeps the PE window's frame.
The owner approved
both on 2026-12-19 ([COM-01](ux-deviations.md#com-01),
[NES-02](ux-deviations.md#nes-02),
[`com_window_tests.rs`](../crates/hiewbie/src/terminal/com_window_tests.rs)).

### UI-008 screen comparisons

#### Return from Hex edit

At [`8026a710`](https://github.com/stokaro/hiewbie/commit/8026a7105601316471c00008841a01293283a4ad), Esc and F9 restored the selection
on both digits before the terminal restored the block cursor shape.
The [reference and replay](evidence/terminal-acceptance.md#return-from-hex-edit)
start with `6F 01 41 42` and 124 copies of `21`. Two cancellations
preserved the file and its timestamp. The two saves changed its first
bytes to `52 01` and `52 41` in order. The
[`inherited_cursor` test](https://github.com/stokaro/hiewbie/blob/8026a7105601316471c00008841a01293283a4ad/scripts/pty_smoke.py)
checks command order even within one PTY read. The
[package checks](evidence/main-candidate.md#additional-tests-of-downloaded-packages)
also cover reentry, the 16-byte layout and wide rows.

#### Scrolling up from the first x86 row

The [reference runs](reference/hiew-8.63.md#scrolling-up-in-x86-decode)
compare the first two addresses after Ctrl+End and repeated Up.
The [Windows ZIP](evidence/main-candidate.md#scrolling-up-in-decode)
matched 778 shifts on two PE32+ inputs and 498 shifts on generated
raw files. Repeated byte patterns can admit different instruction
boundaries. The controls include shifts where HIEW itself realigned.

#### Wide Hex rows

The [Windows comparison](reference/hiew-8.63.md#hex-viewport) and
[row sketches](ux-deviations.md#wide-01) cover 80×25 and 160×35.
The [width checks](evidence/binary-table-editing.md#wide-hex-rows) compare
the two address fields and edit carets in 14 Windows layouts and check
Unicode OEM and UTF-8 across the new row boundary on macOS.
The [shared geometry](../crates/hiewbie-core/src/hex_layout.rs) fits
the complete character column. [Native cell checks](../crates/hiewbie/src/terminal/wide_layout_tests.rs)
exercise raw bytes, PE32+, offsets above 4 GiB, Text and Decode through
300 columns. The [profile and command-line options](settings.md#hex-row-width)
follow UI-016. The Unix PTY and [Windows ConPTY](../scripts/windows_wide_layout_replay.ps1)
replays switch layouts during editing and compare the saved bytes.
The [row-end checks](evidence/binary-table-editing.md#end-in-hex-view-and-edit)
cover full and partial rows, byte-shifted origins and the last representable
offset. In a short byte row, End in edit selects EOF. In view it selects
the last backed byte.

#### Optional Inspector

The [delivery checks](evidence/wide-inspector-1146.md#delivery) cover the
[Inspector](commands.md#inspector) in Hex and Decode. The current native
default and full-height divider are recorded in [WIDE-09](ux-deviations.md#wide-09).
The frontend uses the measured document width and preserves the classic layout.

The [native Files tests](../crates/hiewbie/src/terminal/file_picker/tests.rs)
cover [file type marks](ux-deviations.md#file-02) and the original path
behind a trimmed row. The [Decode name tests](../crates/hiewbie/src/terminal/code_names_tests.rs)
cover [long labels](ux-deviations.md#dec-42) above their instruction and
[Rust symbol demangling](ux-deviations.md#dec-43).

#### Help width and the encoding catalog

The published v0.1.0 uses the [HIEW 8.63 frame width](reference/hiew-8.63.md#translation-table-help-on-wide-consoles).
After that release, [WIDE-03](ux-deviations.md#wide-03) limits the frame
to 88 columns in the wide layout. Above 100 columns and from 14 rows,
[WIDE-04](ux-deviations.md#wide-04) shows F2 Native and F7 Detect on
the first page of Text table Help. [WIDE-05](ux-deviations.md#wide-05)
extends the width limit to every Help window and
[ENC-01](ux-deviations.md#enc-01) gives the native encoding catalog the
colors of the F8 chooser. The [cell tests](../crates/hiewbie/src/terminal/fk_help_tests.rs)
check the border, shadow, selection and close mark through resizes.
The [PTY replay](../scripts/pty_smoke.py) checks UI-012 and UI-016 with
the default layout, a saved preference and both command-line overrides.
It opens the native catalog through the selected Help command and
checks the file bytes and modification time after cancellation.

The [catalog regressions](../crates/hiewbie/src/terminal/native_encoding_tests.rs)
cover UI-007, UI-012 and EDIT-022. A paste updates the available choices
before the next action. Refitting the list invalidates old mouse targets.
A filter with no matches cannot star a hidden entry. Short windows retain
the selection above the preview. The extended list and native catalog show
their own commands in F1.

The [post-8.63 reference and path checks](post-8.63-inventory.md#named-data-references-and-native-file-paths)
extend coverage of ISA-013, KEY-004, KEY-006 and TERM-010. The provider
record separates Windows disk access from optional WSL testing.

#### Resize with a dialog open

The [resize and palette test](../crates/hiewbie/src/terminal/dialog_resize_tests.rs)
replays every [native dialog context](reference/native-dialog-functions.md),
including Help, Files, History and the filtered and empty native catalog.
It compares cells and visible caret positions
after each resize with a fresh terminal, then checks the original 80×25 screen
and document state. The [test procedure](development-workflow.md#native-dialog-resize)
separates this buffer check for UI-008, UI-009, TERM-011 and TEST-011 from
real terminal and Windows reference observations.

#### Browser open alerts

The [packaged Chromium replay][Web test] checks the filename, progress text,
alert order, dismissal and final status on a generated damaged PE. The
[session tests](../crates/hiewbie-web/src/session/open_alert_tests.rs) cover
the other alert families in [HDR-08 through HDR-23](ux-deviations.md#open-alerts-in-the-browser).

#### Browser Crypt draft

The [packaged Chromium replay][Web test] checks the start arrow, the
instruction numbers across comments and blank lines, and the RAX and RBX
values after F11 Trace and a LOOP. It also checks Plus and Minus with
focus in the program field and on the stepping controls.

#### Frames, file lists and text

The [screen review at `0f484e99`](evidence/requirement-owners.md#contextual-commands-and-screen-review)
links the native regressions to the measured frames and the limits
of each caret observation.

On a settled native Hex search, both digits and the character of the
selected byte have the [observed color](reference/hiew-8.63.md#search-fields-direction-and-continuation).
The [H09 regression](evidence/requirement-replay.md#reference-scenario-regression-sample)
checks the selected cells, the full stored match and the next two hits.
It also checks an exact match across rows. The
[cross-mode results](evidence/search-cross-mode.md) distinguish Text
and Decode and record which transitions the observations cover.

[T], [P], [Hex observation], [Decode observation], [Dialog observation], [Text observation], [Help observation] and [Calculator observation] provide paired Windows evidence that
covers Hex, raw/PE Decode, selected dialogs, single-byte Text, Help geometry,
Calculator, and file lists.
[Files replay] and [Files cells] cover POSIX file modes on Unix, with a separate
Windows cell baseline.
The [Files name limit](reference/hiew-8.63.md#file-listing)
and [row tests](../crates/hiewbie/src/terminal/file_picker/tests.rs)
cover Windows and Unix at five widths. A cut file or directory name replaces
the size separator with `►` and keeps the full path for Enter.
The [paired viewport comparison](reference/hiew-8.63.md#x86-decode-viewport) checks
compact and wide Windows, macOS, and Linux content against the Windows reference.
Select mode and Search frame coordinates have odd- and even-height cell regressions.
The registered Unicode CodePg field and empty-history notice matched Windows console
cells and attributes at 80×25 and 100×30.
The [Text layout observations](reference/hiew-8.63.md#text-is-a-line-oriented-view-with-encoding-and-layout-settings)
cover the 1 KiB threshold for the initial wrapping choice.
Backed PE section padding has cell and Goto regressions.
A delayed native F9 replacement replay checks that only the command bar changes while
the write is pending.
Windows x64 console, macOS ARM64 PTY, and Linux x64 PTY replays each match the Text
scrollbar glyphs, body glyphs, and offsets in all 137 saved Windows reference frames
at two terminal sizes.

#### Decode labels and column widths

Registered Windows x86-32 observations, native cell tests, and PTY and Windows ConPTY
replays cover Ctrl+Left and Ctrl+Right opcode-column changes, wraparound from zero to
15 bytes, and the full-width edit caret.
Mapped PE32/PE32+ Decode import labels and the Alt+F11 numeric view have native
regressions, with linked PE32+ reference observation.
Mapped NE immediate far ordinal operands have checked module labels, Alt+F5 table load
and display, and optional INI autoload.
[Decode observation] covers the registered Windows toggle.
[Up after Ctrl+End](reference/hiew-8.63.md#scrolling-up-in-x86-decode)
has native cell and PTY coverage for the first visible instruction and
the rows that follow it. The generated PE32+ case checks the two leading
addresses on each step from a zero-filled tail into one-byte instructions.

#### Search, Decode and PE frames

The [Screen differences] capture compared HIEW 8.63 with the Windows x64 build of
candidate `edad774c` on generated raw and PE inputs at 80×25 and 100×35, with fixture
bytes and times unchanged.
It matched the two-field Search border, padding, shadow, caret and caption colors, the
Decode rows and percent scrollbar under Search, the PE32
and PE32+ summaries, Import and Export caption state and ObjTbl spacing.
Cell regressions are
`search_dims_the_document_under_its_shadow_and_grays_inactive_captions`,
`code_scrollbar_fills_from_the_top_like_hex`,
`pe_summary_matches_hiew_rows_and_aligned_overlay_start`, and
`pe_summary_grays_import_and_export_without_their_directories`.
The [F7 and F9 follow-up](reference/hiew-8.63.md#pe-summary-keys) covers
ordinary, bound and delayed imports, isolated address tables, holes,
ordinals and missing sizes. Sixty HIEW runs cover 46 different PE files.
The [terminal regression](../crates/hiewbie/src/terminal/structure_tests.rs)
checks both keys on all 46 files at both sizes. Separate
[core tests](../crates/hiewbie-core/src/symbol_navigation_tests.rs) cover
deferred reads, cancellation, pending edits, undo and discard.
Palette tests cover
inactive captions in accessible themes.

#### Names, colors and strings

Hex names and comments at the cursor, the Alt+M palette and the Strings frame and
bottom status follow the measured HIEW cells at 80×25 and 100×35 (H22-02, H22-04,
H22-07).
`h22_hex_prints_the_name_and_comment_over_the_rows_as_hiew_does`,
`h22_alt_m_opens_the_measured_hiew_palette` and
`h22_strings_list_takes_the_hiew_frame_and_bottom_status_and_keeps_the_summary` check
them.

#### Held keys and decoder selection

A #889 capture with separate Shift press and release records matched the held-Shift
captions and colors in Hex, Decode and Text at 80×25 and the PE summary rows for
machines 1C4h, AA64h and 200h.
`held_shift_layers_match_hiew` and
`summary_names_machines_like_hiew` keep them.
The owner approved Shift+F3 in edit (SHIFT-01), the missing machine alert and the
Thumb and AArch64 decoders for those machines (H21-09 to H21-11, with IA-64 decoding
by the [`ia64` plugin](../plugins/ia64/README.md)), and declined the Shift+F1 decoder
list.
Shift+F1 in Decode now switches between x86 and ARM at the same width,
as HIEW does (SHIFT-02, `shift_f1_toggles_x86_and_arm_in_decode_like_hiew`).
Later the same day the owner kept the Thumb row length on 64-bit images (SHIFT-03) and
declined the `ARM` title of a 1C0h image, which now reads `a32` as in HIEW (H21-16).
A
Windows replay matched those title cells.
Ctrl+F1 in Decode now visits each x86 or ARM width once and returns to the automatic
width as HIEW does.
Six paired Windows replays matched the title cells of every frame
(`ctrl_f1_visits_each_width_and_returns_to_automatic_like_hiew`).
The owner approved Thumb decoding of a 1C2h image, which HIEW decodes as ARM (H21-17).

#### ARM and Thumb rows

Native ARM and Thumb Decode rows now use HIEW's layout, punctuation, numbers and
colors (`arm_and_thumb_rows_take_hiew_spelling_and_colors`).
121 of 178 captured rows
match.
The owner approved the decoder differences in ARM-01, ARM-02 and ARM-04 to ARM-06 as
improvements, and chose HIEW's resolved PC-relative operands for ARM-03.
ARM and Thumb PC-relative operands now show their address and loaded value as HIEW
does, in view and Decode edit, with Alt+F11 Naked, the `naked_operands` profile field
and `--naked-operands` for the encoded form.
`arm_pc_relative_operands_name_the_address_and_the_loaded_value_like_hiew` and its
Thumb counterpart compare the HIEW rows at 80×25 and 100×35.
Rows that lead to one branch target or one data address share a label key, a target
reached by two keys shows `*`, and an ARM literal load of an address has a second key
for it, as HIEW does on x86 and ARM at 100×35
(`repeated_addresses_reuse_one_label_key_like_hiew`).
Decode shows the names of the user, extensions and PE exports in rows and operands,
comments at the end of their rows, and keys for x86 immediates and pointer slots, as
[measured in HIEW](reference/hiew-8.63.md#names-comments-and-keys-in-decode)
(`code_names_tests.rs`). The owner approved the keys and addresses that show more than
HIEW does ([DEC-17](ux-deviations.md#dec-17)); [DEC-35](ux-deviations.md#dec-35) and
[DEC-36](ux-deviations.md#dec-36) are pending.
The owner approved the Naked keys, edit offsets and the second loader-checked `LDR PC`
key as improvements (ARM-07, ARM-08, ARM-09).
Thumb rows at the file or a section start, the entry point and a followed branch
target no longer show `IT?` (`thumb_rows_start_outside_an_it_block_at_known_starts`).
Goto, byte-search hits and Ctrl+End in ARM and Thumb Decode take HIEW's row at 80×24
to 80×30 and 100×35 (`arm_and_thumb_goto_put_the_target_on_hiews_row`).

#### PE editing and DOS stubs

The [PE editing capture](reference/hiew-8.63.md#pe-header-and-section-editing) covers
summary F2 Flags and F3 Edit and ObjTbl F2 to F8, F11 and F12 at 80×25 and 100×35.
Native cells and staged bytes are kept by the tests in `pe_edit_tests.rs`, and the
owner approved the staged save path, header expansion, question wording and Escape at
the Enter question as H21-12 to H21-15.
ObjTbl drops `Offset out` after F8 Delete as HIEW does at 80×25 and 100×35
(`objtbl_drops_offset_out_after_delete_like_hiew`).
The [PE DOS stub capture](reference/hiew-8.63.md#pe-dos-stub) matched the Hex view,
the summary and the OldHdr panel cells of 25 stubs at 80×25, including stubs that DOS
could not load, and the panel at 100×35 (`old_header_reads_any_pe_stub_like_hiew`).
Mapped PE32 branch targets take HIEW's nine digits after the dot
(`pe32_decode_writes_mapped_branch_targets_with_nine_digits_like_hiew`).
OldHdr F3 opens HIEW's 15-row DOS header list with the PE list's cells, value editor,
alert and size calculation at 80×25 and 100×35
([#958](https://github.com/stokaro/hiewbie/issues/958),
`dos_stub_list_matches_hiew_cells_at_80x25_and_100x35`,
`dos_size_rows_calculate_both_words_from_the_file_length`).

#### Legacy titles and raw files

NE, LE and LX Decode titles, the resident name on an NE entry row and the empty bottom
row after F5 Entry match HIEW (`dos_ne_le_and_lx_titles_and_entry_match_hiew`).
The owner approved the other Decode differences found in
[#1014](https://github.com/stokaro/hiewbie/issues/1014)
([ARM-10](ux-deviations.md#arm-10) to [LX-01](ux-deviations.md#lx-01)).
The `hiew-8.63` profile opens a raw file in ARM by HIEW's measured rule
([RAW-01](ux-deviations.md#raw-01),
`hiew_arm_detection_matches_every_measured_probe`).

#### Visible caret

The caret drawn by Windows Terminal, conhost, Terminal.app, iTerm2 and xterm matches
HIEW's cells ([caret evidence](evidence/terminal-acceptance.md#help-and-blinking-in-a-macos-virtual-machine)).
A native Linux desktop is an accepted limit.

### UI-011 visible differences

#### Opening a damaged file in the browser

The browser shows the same alerts as the terminal in a dialog over the
first view. After the last alert closes, the status row shows the core
parser's diagnostic when one is available. The [browser contract](ux-deviations.md#open-alerts-in-the-browser)
describes the interaction and the shared limits ([#1074](https://github.com/stokaro/hiewbie/issues/1074)).

#### Crypt controls in the browser

The [Crypt panel](crypt.md#browser-workflow) exposes the [FK-24](ux-deviations.md#fk-24)
commands as buttons as well as keys. The gutter and start arrow use the
approved [CRY-01](ux-deviations.md#cry-01) instruction numbering. The
terminal and browser share the register order and instruction selection.

#### Search, Goto and focus

The [terminal tests][T], [ST], [Input], [Commands], [Reference] and [Observation]
record visible deviations and unavailable commands.
The [decision review at `0f484e99`](evidence/requirement-owners.md#contextual-commands-and-screen-review)
also covers color marks, Auto encoding and the F11 outcome.
The [Screen differences] capture at candidate `edad774c` records the visible
differences at that revision in Search, Decode, the PE summary and Goto.
Inactive captions use HIEW's gray instead of a separate darker shade.
The console caret matched HIEW's cells in Hex, Hex and Decode edit, Search and Goto
before, during and after Help.
`caret_returns_to_its_cell_after_help_in_edit_search_and_goto` keeps it.
Search F3 Case and F10 Files, and Help from Goto, are approved as H01-01 to H01-03 in
the [UX decision register](ux-deviations.md#h01-search-and-goto-keys).

#### Header and annotation decisions

The owner decided the H21 and H22 entries on 2026-12-18 in
[#667](https://github.com/stokaro/hiewbie/issues/667).
Twelve keep hiewbie's behavior,
H22-02 and H22-04 now follow HIEW, and H22-07 is an approved hybrid.

#### F11 catalog

The owner decided the F11 catalog entries on 2026-12-18.
F11-01 and F11-02 are an approved hybrid in HIEW's window, F11-03 to F11-05 follow HIEW's F5 Hidden, F6 Info,
F9 Unload and F10 Load with F2 Path and F4 Rescan as accepted additions, and F11-06 no
longer reproduces ([F11 decisions](ux-deviations.md#f11-catalog-comparisons)).
F11 Hem and the twelve-slot bar of the catalog now follow HIEW.
The owner approved F11-07 to F11-11 on 2026-12-19 as improvements.
F6 Info loads a module for registration after the same grant as a run, shows HIEW's rows with the
preferred base, the last load address and the HEM SDK memory counters of the last run,
shows a Hem2Hem-only module as a peer instead of a load error, and names every
registered kind bit inside the frame, scrolling a box taller than the screen.
The owner also refined the consent wording and requested separate
discovery, metadata, residency and result rows, `Emulator load address:` in the
portable runtime and a `DEP:` row with the runtime's real policy.
The portable runtime maps modules at their preferred bases within the configured guest
address space, with demand-zero guest memory
([#1041](https://github.com/stokaro/hiewbie/issues/1041)).

#### Format windows and editing

The differences from [#889](https://github.com/stokaro/hiewbie/issues/889) are closed
or approved. [#1037](https://github.com/stokaro/hiewbie/issues/1037) and
[#1066](https://github.com/stokaro/hiewbie/pull/1066) cover the windows, Help and edit
restrictions for damaged headers.
The owner decided the held-Shift and PE machine differences from #889 on 2026-12-18
([register](ux-deviations.md#pe-machines-and-the-held-shift-layer)).
The owner
approved the [PE editing differences](ux-deviations.md#pe-header-and-section-editing)
on the same day.
The PE DOS stub panel grays a jump past the end of the file, which HIEW follows to the
end ([H21-18](ux-deviations.md#h21-18), approved by the owner as an improvement), and
its F3 Edit stages the DOS header list where HIEW writes it at once
([H21-20](ux-deviations.md#h21-20), approved by the owner on 2026-12-19).

#### Host cursor evidence

The caret shape is recorded in Windows Terminal, conhost, Terminal.app and iTerm2, and
in xterm under Xvfb as emulated-desktop evidence.
A native Linux desktop stays unmeasured, a limit the owner accepted on 2026-12-19.

## KEY

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| KEY-001 | Implemented | [C], [A], [SN], [Commands]: Stable IDs include source-byte restores, block selection/export, profiles, mappings, branches and separate symbol-target/record navigation. |
| KEY-002 | Implemented | [A], [T], [ACLI], [Web test], [browser file-set acceptance](evidence/browser-file-set-parity-acceptance.md): native and browser command catalogs and headless replay validate named requests against one versioned schema. Native PTY covers argument rejection, named editing, exact persistence, and reference search continuation from the catalog. Cell tests compare reference and assembly availability in the catalog and Help with dispatch, including unsupported profiles and missing continuations. Packaged browser replay reaches ordinary and selected-file search, reviewed replacement, character write, different-byte search, portable extensions, session save/download, and explicit raw-device/HEM diagnostics through menus, documented chords, or Commands. Native macro recording and replay use the same schema. Browser and native playback accept the same scripts within their supported command sets. The [command routes](reference/command-routes.md) list every command, with the operations of the frontends. Browser view, block, macro and download actions share availability between menus and Advanced commands. The native recording regression compares undo after writing and restoring a byte with both playback and headless execution. |
| KEY-003 | Implemented | [C], [A], [T], [ACLI], [PE Goto tests], [PE Goto replay]: hexadecimal, decimal t, relative, dotted VA/RVA, and explicit PE section-relative offsets. [Windows PE32 and PE32+ observations](evidence/hiew-8.63-windows-pe-goto-alignment.json) distinguish mapped RVAs, full VAs, and the explicit hiewbie section-relative route. Unmapped short RVAs preserve the selected address and viewport. Earlier observations cover truncated PE32+ values. [Base observations] and candidate tests cover unsigned Goto in the displaced domain and ordinary dotted and relative Goto with Base active. Tests reject ambiguous, overflowed, unmapped, and unbacked targets without moving. |
| KEY-004 | Implemented | [A], [T], [Navigation return tests], [Navigation return replay], [JumpTable replay]: bounded Backspace cycle through Goto and branch origins, Search hits, and executable targets restores view, interpretation, and viewport. [Registered history observation] and core regressions cover position coalescing, wrap, and mixed Search and Goto order. The original target viewport can be recovered after switching back to Hex from a reference search. Decode preserves the observed reference-hit cycle. Returns preserve search continuation and the independent [Bookmark observation] slots. Native tests and PTY replay cover newer jumps before reopening Strings. Native PercentBar clicks use the same return path and have [P] coverage. JumpTable configures the Code destination and return keys. Cursor offset choosers use the same return history and have generated Windows reference evidence. Registered Windows and native regressions cover opening offsets without a synthetic return and keeping the current Base and Global display on Backspace. Native PTY tests cover ELF entry and symbol returns and Mach-O member invalidation. Revision-bound bookmark snapshots and Names navigation have [native regressions](annotations.md). [The paired Windows PercentBar replay](evidence/hiew-8.63-windows-percentbar.json) matches all 252 offsets and first content rows across Text and Hex at 80×25 and 100×35, including empty, short, and long files. [Nested returns, file visits and independent bookmark slots, including browser deletion](evidence/navigation-mode-acceptance.md) passed on `9437a18a` with generated PE and raw inputs, core tests, PTY replay and packaged Chromium. |
| KEY-005 | Implemented | [C], [T], [P], [Reference], [Observation]: Hex and Decode support saving either digit of an existing byte. The macOS PTY verifies exact persistence and incremental terminal output for both digits in both modes. Decode edit Tab opens assembly with the selected instruction and supports an undoable replacement. Hex and Decode advance after successful F3 restore. The registered replay and native regressions cover non-hex characters retaining a partial byte, the active digit on Decode row movement and restore, and the caret on closing the assembler. An injected source-read failure retains the high digit and supports retrying the second digit. Paired replays cover Hex EOF append, prior-byte restore, and retaining the current high digit on Backspace. A paired Windows replay keeps the editor visible through F9, with exact saves of either nibble in Hex and Decode. F9 preserves EOF and the following edit uses the newly saved source bytes. F4–F6 and Alt+F3/Alt+F4 invoke the documented Hex edit commands. H05 observed F9 leaving edit and distinct view Esc/F10 modification-time behavior. Native PTY and persistence regressions cover both exit choices. Confirmed truncation remains reversible until F9 in hiewbie. The [integer and restore replay](evidence/integer-edit-boundaries.md) records intermediate fields, digit positions and the Decode EOF row. Both modes exercise adjacent reads, short rows, Undo/Redo, truncation, a second save and read-only reopen. Physical key delivery and full console presentation remain separate checks. |
| KEY-006 | Implemented | [C], [T], [P], [Commands], [Files observation], [Files replay], [Reference observations]: F3/F9, file navigation, and [`/O` startup modes][Argument startup replay]. Registered Windows replays confirm the last Text page, the History alternate-path field on native Ctrl+Enter, bulk marks and clear, and assigned drive selection. The [file lifecycle replay] covers reread, reload, edit refusal, and Leave. The [stored Files paths replay] covers the root chooser and directory slots, with native Windows x64 coverage of assigned drives and all four slots in the [file picker tests], and [History input replay] for alternate paths, failed-open recovery, and native file information. Rendered History tests preserve shifted Hex rows, Text presentation, and a still-valid EOF position across file switches. Native PTY and paired Windows replays cover the numeric Hex viewport and reapplication of `/O` through argument shortcuts and Ctrl+F9, including the current path. The registered replay and native regressions cover last-option precedence across repeated legacy `/O` flags. Registered Windows comparisons match default Text startup at byte zero on text, raw bytes and PE32+, plus explicit `/Oh=0` in Hex. Plain arguments reopen at Text offset zero through both the menu and shortcuts, including the current file. History and reopening arguments with native startup options preserve saved positions. Tests cover a duplicate argument with a failed startup and a successful retry. F4 mode and search area, F2 export, Shift+F7, headers, and Hex/Decode x86 reference keys have tests. [Assembly replay] covers contextual F2 and F9. A [registered Files replay](reference/hiew-8.63.md#file-listing) verifies the sort keys, direction changes, and filesystem order. Native tests cover escaped filename labels and byte-preserving Linux selection. The alternate path field replaces its prefill on the first typed character. A missing History path raises a compact alert while the active file, original visit and any retry draft remain intact. The [paired Files and History lifecycle replay](evidence/hiew-8.63-windows-files-lifecycle.json) covers a vanished list entry, a replaced visit, path slots across restart, and checked source replacement during Hex edit. Native PTY tests cover exact stored-path scope and retry after a Files refusal. The historical replay records the original's two-second timestamp rounding and the former DST mismatch. The [current Windows clock replay](evidence/windows-files-local-timestamps.json) verifies the corrected local display across four zones, including Lord Howe's half-hour change, at 80×25 and 100×35. The [contract binding results](reference/native-contract-bindings.md) run each row of the initial binding inventory in a matching native state, including edit, block, Search, bit edit, and PE header contexts, and fail when a contract key does nothing there. The [function-key sweep](evidence/hiew-8.63-windows-function-key-sweep.json) pairs F2, F3 and F9 with every other function-key chord in view, edit, block, Search, Goto, Files and History states at 80×25 and 100×35. Files now shows HIEW's Ctrl and Alt layers and runs `Store`, `recal0` to `recal3` at the first row, `StaOn`, `Home`, `Drive` and `SizeKb` as measured, with the end of a long directory caption. History shows `MrkAll`, `DelAll` and `UnMark` and keeps only the current file and its mark on `DelAll` ([FK-30](ux-deviations.md#fk-30), [FK-31](ux-deviations.md#fk-31), [FK-33](ux-deviations.md#fk-33), [FK-35](ux-deviations.md#fk-35)). Cell regressions cover both layers at 80×25 and 100×35, and a kitty-keyboard PTY replay holds each modifier on macOS. On Unix and macOS `Drive` lists the mounted filesystems read-only. The [paired dialog captures](evidence/hiew-8.63-windows-paired-dialogs.json) show that F2, F3 and F9 in the bit editor and F3 and F9 in the table chooser act as in HIEW. Each collision recorded as an [FK entry](ux-deviations.md#fk-function-key-sweep) either follows HIEW with a named regression or is a difference the owner approved ([#920](https://github.com/stokaro/hiewbie/issues/920)). [698d2c45 · F2, F3, and F9 dispatch](evidence/terminal-acceptance.md#contextual-key-checks-for-665) passed on macOS arm64. Physical keys in Terminal.app 488.9 and iTerm2 3.7.10 were [recorded on macOS 27.2.1](evidence/terminal-acceptance.md#physical-keys-on-macos). Physical keys in Windows Terminal 1.25 were [recorded on Windows 10 21H2](evidence/terminal-acceptance.md#physical-keys-in-windows-terminal). |
| KEY-007 | Implemented | [T], [P]: Esc cancels search/dialog, discards edits, then exits view. Paste in Help, the modifier menu, and the license panel preserves the pending Hex digit. The Unix PTY checks the restored caret cell. The Windows ConPTY prompt replay checks the exact saved byte after the editor resumes. The [export overlay replay](evidence/windows-screen-publication-recovery.json) verifies destination drafts, carets, and the overwrite review across modified Escape in Windows ConPTY and native macOS PTY. Plain Escape restores the pending edit without publishing. The [ordinary key inventory](reference/native-dialog-ordinary-keys.md) replays 170 dialog states and fails when Escape does nothing, exits the editor, or changes bytes. Device write recovery is the recorded exception: it waits for a retry or Q. The [document inventory](reference/native-document-functions.md#enter-escape-and-backspace) checks that Escape clears a mark in progress before it quits. |
| KEY-008 | Implemented | [C], [T], [P], [Web test]: native recording keeps accepted semantic commands and typed arguments, including completed byte edits, address prompts, block work, and accepted instruction encodings with their reviewed span and padding choice. It records no key timing, screen coordinate, placeholder, save effect, or recursive macro call. Search plans, checksum reviews, and file-import snapshots invalidate the recording with an operation-specific diagnostic instead of serializing terminal or external-file state. |

## EDIT

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| EDIT-001 | Implemented | [C], [N]: persisted source, logical piece layout, and sparse overwrite entries are authoritative. |
| EDIT-002 | Implemented | [C], [N], [P]: pending changes do not write until explicit save. |
| EDIT-003 | Implemented | [C], [N], [P]: discard restores original bytes and does not rewrite mtime. [Esc after Hex editing](#return-from-hex-edit). |
| EDIT-004 | Implemented | [C], [N], [T], [Web test]: successful save rebases and clears transaction/history. Browser F9 materializes the exact logical bytes into a worker-owned Blob source, returns to view without downloading, visibly retains a modified-session marker, and lets later edits build on the saved bytes; the separate Download copy action leaves the selected `File` unchanged. [F9 after Hex editing](#return-from-hex-edit). |
| EDIT-005 | Implemented | [C], [A], [T], [Windows prompt replay], [Web test]: bounded overwrite/restore command undo/redo refreshes Code and remains distinct from source-byte restoration. [Patch preview] and [Assembly replay] verify one undo boundary per textual patch. [Structural confirmation observation] records Insert, DelBlk, and Trunc in Hex and Decode at both measured console sizes, including zero, middle, EOF, pending, cancel, confirm, and read-only outcomes. [Structural tests], [P], and the native Windows replay cover the corresponding staged transactions, discard, Undo/Redo, save, and exact reopened bytes. Packaged Chromium stages insert/delete and a checked block transfer, then verifies one-step Undo/Redo and exact output. A test runs every registered command at the start, the middle, the last byte and the end of three documents, in each view, with and without an open edit: an accepted edit is exactly one Undo and Redo step, and a rejected command keeps the bytes and the history. [Fuzz] checks sequences of inserts, deletions, fills, transfers, XOR patterns, integer writes and extension edits against an independent byte model. |
| EDIT-006 | Implemented | [C], [T], [Block export], [Block observation], [Web test]: overwrite, raw and XLT block export, [Text block export replay] for explicit UTF-8 conversion, and [Structural replay] for insert/delete/truncate. [Block transfer tests] and [Block transfer replay] cover copy and move; Chromium exposes explicit insert/overwrite transfer placement through bounded worker checks. [Block fill observation] and [Block fill replay] cover repeating patterns and staged save. The [Hex and Decode XOR reference](reference/hiew-8.63.md#xor-a-pattern-in-hex-and-decode-edit) records F8/Ctrl+F8, exact overwrite, pending undo, and pattern retention across file visits. [Block import tests] cover native raw file ranges and spooled 16 MiB insertion. [Printed block observation] records Hex and Decode dumps. [P] verifies Shift+F4 Hex printing and importing a fixed mark from the previous file. [Block import tests] reject a replaced captured source before publication. [Output rows at 17c3c269](evidence/block-output-rows.md) cover exact binary Utf-8 bytes and the generated PairedXLT candidate. [Registered display and output checks](evidence/block-output-rows.md#registered-comparison-with-pairedxlt) resolve both H13 questions at offsets zero and one. |
| EDIT-007 | Implemented | [Block transfer observation], [Block transfer tests], [Block transfer replay]: overlapping copy and move use starting bytes, explicit original coordinates, checked placement, atomic undo, and shared snapshot backing for copied or moved imported bytes. |
| EDIT-008 | Implemented | [C], [N], [Fuzz], [Block export]: ranges and limits validated before mutation; bounded command fuzzing checks rejected operations and retained history against independent byte models for overwrites and for commands that change the length or work on a block, with offsets and lengths beyond 32 and 64 bits. The test of every registered command also covers such ranges. An export whose source range or output offset does not fit creates no file and leaves an existing one alone. [Structured header editing] validates field identity, exact span, width, byte order, stored value, and document generation before a DOS or NetWare mutation. |
| EDIT-009 | Implemented | [C], [N], [Storage], [Web test]: atomic logical edits and documented replacement commit point. Browser F9 promotes a completely materialized logical copy before rebasing the core session; cancellation or generation failure retains the prior source and transaction. Browser structural copy and portable-patch downloads remain separate from the selected input and publish only after complete bounded generation checks. The [backend matrix](evidence/save-recovery-boundaries.md) defines the commit points. Packaged Chromium at `f98e78b3` retained the prior six-byte source and dirty edit across Esc, quota failure and short Blob or File construction. The two explicit downloads matched. |
| EDIT-010 | Implemented | [T], [Structural replay], [Web test]: explicit Hex insert/overwrite state, visible before entry, via Insert or Ctrl+B. The browser position line reports OVR/INS and Insert uses the same shared command. |
| EDIT-011 | Implemented | [C], [F], [A], [SN], [T]: generation changes invalidate search, metadata, symbols, decoding and direct targets after overwrites, structural edits, source-byte restores, undo/redo, discard and save. Structural changes also clear shift-sensitive positions. [Structured header editing] rejects stale parsed rows before mutation and refreshes the image after confirmation. |
| EDIT-012 | Implemented | [N], [P], [Structured header editing]: saved logical bytes preserve untouched ranges, including copy boundaries. DOS root/overlay and NetWare fixed/optional field oracles compare every unrelated byte. |
| EDIT-013 | Implemented | [A], [SN], [N], [ST], [P], [Structured header editing]: header-field and symbol-record navigation lead to ordinary byte edits; no format repair, loader application, checksum rewrite, or executable rebuild is invoked. |
| EDIT-014 | Implemented | [PE checksum repair], [Universal signature review], [Structures CLI], [T], [Web test]: deliberate PE32/PE32+ checksum preview, cancellable bounded steps on native and browser workers, exact field bytes, read-only inspection, stale rejection and atomic apply with undo. The packaged browser opens the review from Header or the command catalog, preserves nested Help, warns for certificate data, cancels cleanly, and stages and undoes one exact update. The [sparse PE fixture] checks a full file scan beyond 4 GiB against an independent checksum. Native universal Mach-O review assesses the persisted directory and every affected member independently of the selected slice, pages all outcomes at 80x25, and leaves the transaction unchanged. The [PE header list and ObjTbl](reference/hiew-8.63.md#pe-header-and-section-editing) change only the fields shown in their working copy. F3 on Checksum and the header expansion offered by F4 are explicit actions, and F9 stages the result as one transaction that Hex edit shows before the save; `pe_edit_tests.rs` in the core and terminal check the exact bytes, undo and redo. |
| EDIT-015 | Implemented | [C], [T], [P]: a read-only session edits and saves nothing through any registered command (`no_command_edits_or_saves_a_read_only_document`) or any function or contract key, with or without a marked block (`no_key_edits_or_saves_in_a_read_only_session`); the same steps do edit a writable document. Replace in files skips every file (`honors_hit_file_and_read_only_exclusions`). An edit or resize that an extension proposes is discarded, and a saved decision for the extension does not change that (`a_saved_decision_survives_restart_and_unload_until_f6_forgets_it`); `--read-only` refuses `--extension-copy`. Exports write to other files. Each of them refuses the open document by its path, a hard link, a symbolic link and, where the filesystem ignores case, another spelling (`no_export_reaches_the_open_document_through_any_of_its_names` in `crates/hiewbie/tests/read_only.rs`). |
| EDIT-016 | Implemented | [N], [Storage]: Source identity and metadata checks include imported pieces. Linux and macOS verify atomic exchange and roll back substitutions when supported. Otherwise, and on FreeBSD UFS and Windows NTFS, F9 reserves the displaced entry and publishes or restores by hard link without overwriting an occupied path. The path can briefly be absent. See the [storage limits](adr/0001-document-storage.md#initial-policy-and-limits) and native capability report. [`file::save_faults::fallback`](https://github.com/stokaro/hiewbie/blob/ffbabefe5facd93870a4fccfb18c1dd74a657ca2/crates/hiewbie/src/file/save_faults.rs) checks late writes, truncation, moves, replacement, competing entries, retry and failed verification. The [reservation tests](../crates/hiewbie/src/file/recovery/tests/reservation.rs) stop the save before and after its link: recovery moves the reserved original back to an empty path and never replaces another file, Clear after the link removes the stage name and reservation, and a changed reservation refuses both. Opening the empty path from the command line, Files or History offers the original back ([H05-03](ux-deviations.md#h05-03)). The [History](../crates/hiewbie/src/terminal/file_history/restore_tests.rs) and [Files](../crates/hiewbie/src/terminal/file_picker/restore_tests.rs) tests assert the entries and bytes before and after Y and Esc, the four refusals and a file that takes the path after the offer. The [lifecycle fault replay][Lifecycle faults] stops a real F9 on the fallback before its link and takes the offer from all three on macOS arm64 and Linux x86_64. On Windows the fallback removes reserved names with POSIX delete semantics, so build 17763 frees the reservation directory while the original is still open; [`native::tests`](../crates/hiewbie-windows-metadata/src/native/tests.rs) cover it on that build, and the candidate replay saves through it. Power-loss coverage remains in TEST-013. |
| EDIT-017 | Implemented | [N], [T], [P], [Storage]: Precommit errors and canceled save staging retain edits. A small fixed-length edit of a file from 32 MiB is [written in place](adr/0001-document-storage.md#in-place-saves-of-large-files) after a synced record of the old and new bytes; [stops at the write and the sync](../crates/hiewbie/src/file/recovery/in_place/tests.rs) can be taken back or completed in a copy. Save Copy As publishes exact logical bytes to a new path when the original file object still matches its fingerprint. F9 records edit ranges before complete staging and records the full logical bytes before metadata application. Process stops after the early checkpoint, during full staging, and at metadata, replacement, and reopen boundaries exercise recovery. A real Unix PTY scenario stops F9 during staging and verifies restart diagnostics, exact CLI recovery, corruption refusal, and reopening without repeating the insertion. The early record requires a verified original when unchanged ranges are needed; an in-place write that restores the mtime refuses it. The documented recovery boundary is checkpoint publication: stops before the checkpoint sync and before its publication leave no record and allow an exact retry. A complete stage recovers when the original path is missing or a directory. The [restart qualification][Restart] cuts power to Linux ext4, XFS and Btrfs VMs at nine save boundaries, at four fallback publication boundaries with the exchange disabled, and again after recovery. It verifies the durable source, record state, recovered bytes, Clear recovery, and Save Copy As output. Directory syncs after record removal, Clear recovery, and copy publication fix a restored record, a returned cleared record, and a lost copy. The `8b502cb1` local runs passed all 13 cases on each filesystem. FreeBSD 14.5 VMs, where every save takes the fallback, passed all ten boundaries on UFS and on ZFS in the [`d6e00e66`](https://github.com/stokaro/hiewbie/actions/runs/50264884768) and [`1e96dee9`](https://github.com/stokaro/hiewbie/actions/runs/50274451491) workflow runs. At those revisions a cut in the fallback publication left the reservation, and after the link a second name for the saved file, after Clear. Recovery now offers to move a reserved original back to its empty path, on open from the command line, Files or History, or with `--recovery`, and Clear after the link removes those names. The `2ab14ccc` workflow runs of #903 passed all 13 [Linux](https://github.com/stokaro/hiewbie/actions/runs/50289928603) cases on each filesystem and all ten [FreeBSD](https://github.com/stokaro/hiewbie/actions/runs/50289928440) cases on UFS and ZFS with no reservation or stage name left. Recovery records name files by device and inode number. When a FreeBSD boot renumbered the UFS disk in local runs, recovery reported SourceChanged for an unchanged original or failed. A record's identities are now compared on the record's current volume ([#908](https://github.com/stokaro/hiewbie/issues/908)); the [volume tests](../crates/hiewbie/src/file/recovery/tests/volume.rs) cover every record state, Clear and the next F9, and the drivers record a renumbered disk instead of stopping the case. In the [`6d10e9d0` FreeBSD run](https://github.com/stokaro/hiewbie/actions/runs/50292115867) the UFS disk, mounted through its `ufsid` label after the first cut, went from device 66 to 67 and passed all ten boundaries with the same results as without renumbering; on the code before #908 a local run of the same setup reported CheckpointSourceChanged and could not open the stage. Volatile device-cache loss, other filesystems and mount options, and a fallback forced by the filesystem itself are not measured. The [second interruption replay](evidence/save-recovery-boundaries.md#two-interruptions) at `f98e78b3` preserved both copies of `or!!iginal` and the correct source in all three record states. APFS and NTFS had no guest to cut power to. On 2026-12-19 the owner accepted these unmeasured cases as a [documented limit](adr/0001-document-storage.md#accepted-limit) of this requirement ([#901](https://github.com/stokaro/hiewbie/issues/901)). |
| EDIT-018 | Implemented | [N], [Storage]: The terminal identifies symbolic links and read-only files before editing and offers Save Copy As. A file with several hard links is written in place and keeps all its names. Sparse sources use hole-preserving staging where the destination probe succeeds, including NTFS. A failed capability probe requires approval for a dense copy. Replacement checks Unix owners and preserves permitted groups, verifies visible xattrs and access ACLs on Linux and macOS, and handles FreeBSD user xattrs and both access ACL brands. On Windows it verifies ownership and integrity labels and preserves bounded named data streams and the DACL. With SeSecurityPrivilege it copies explicit, inherited, and protected audit SACL entries to the stage, verifies them before rename, and refuses a source audit change during staging. The Windows x64 and ARM64 CI jobs require the privilege, so these tests cannot skip there. A token without the privilege keeps only the audit entries the replacement inherits from its directory. A native NTFS test verifies recovery and exact retry after the original refuses delete sharing. FreeBSD refuses replacement for visible system xattrs beyond the active ACL. The FreeBSD guest shows that an unprivileged save cannot list a hidden system attribute and the replacement loses it. The native exit paths distinguish preserving the opening mtime from keeping the saved mtime. The RestoreMtime INI setting controls Escape restoration, which requires the same verified file revision. The native capabilities report describes host metadata checks. The [metadata controls](adr/0001-document-storage.md#hidden-metadata-and-separate-output) at `2f2bb5a9` compare separate output and replacement. At `d3fe10ab` the [terminal regression](../crates/hiewbie/src/terminal/tests.rs) checks both warnings, cancel, exact Alt+S output, stale revisions and explicit Y before replacing an unverifiable source. The [FreeBSD guest](../build/freebsd/run_guest.py) exercises the UFS choices. [H05-01](ux-deviations.md#h05-01) and [H05-02](ux-deviations.md#h05-02) record the accepted publication and confirmation policies. Restart limits remain in [#678](https://github.com/stokaro/hiewbie/issues/678). |
| EDIT-019 | Implemented | [N]: Unix executable permission test; special metadata is outside this save strategy. |
| EDIT-020 | Implemented | [Patch format], [Patch core tests], [Patch native tests], [Patch UI tests], [Patch verifier], [Patch replay], [Web test]: bounded original/current range review and deterministic JSONL export for overwrite, insert/delete/truncate, fill, copy and move; source/range/target SHA-256 preconditions, generation checks, cancellation, independent reconstruction and separate source save. Native and browser presentations share `PatchPlan` and `PatchEncoder`; packaged Chromium exports `.hbp` and independently reconstructs exact structural bytes. |
| EDIT-021 | Implemented | [Storage], [F], [Structural tests]: structural transactions operate on raw byte ranges without applying relocations or rewriting stored headers, checksums, or addresses. |
| EDIT-022 | Implemented | [T], [CLI], [D], [P]: Native Text renders CP437, CP866, UTF-8, UTF-16LE/BE, or a user-supplied XLT display map without changing the document. F8 chooser tests cover the reference frame, bar colors, table order, Next, Help, mouse focus, resize, and byte preservation. F4 CodePg tests cover a staged numeric legacy conversion, invalid input, code-unit alignment and source offsets. As in HIEW 8.63, CodePg is unavailable on an XLT table and Help opens HIEW's six-row frame at 80×25 and 100×35 ([#920](https://github.com/stokaro/hiewbie/issues/920)). F9 chart tests cover all 256 CP437 cells, frame geometry, color preview, Help, and table paging. UTF-16 also has BOM, surrogate, malformed-byte, alignment, and page-boundary tests. Code retains undecodable raw bytes. The [registered XLT replay](reference/hiew-8.63.md#preserve-contextual-and-version-specific-scope) checks independent output, input, and case maps with two generated tables. A native Windows console test uses the same generated XLT under CP437 and CP866 and verifies both output glyphs. Native Ctrl+E stages encoding-aware character edits with exact-byte undo, redo, save, and discard coverage. [Text entry replay] verifies UTF-8 resizing and explicit persistence. The edit grid shows raw byte offsets. Text search, Strings, and explicit UTF-8 block export inherit the selected source profile. The native raw block export replay preserves malformed UTF-8 and UTF-16, NULs, and incomplete trailing bytes, including from a read-only Text view. Native tests exercise raw edits and exact-width Unicode cell offsets with no encoding-induced mutation. |

Native Hex and Decode route Alt+F8 through the contextual key resolver.
[Terminal tests][T] verify fixed UTF-8 byte cells across rows and shifted
viewports, Unicode OEM word digits at even and odd offsets, and independent
XLT display and input mappings. The [native PTY replay][P] checks cancellation
and an exact mapped-byte save without changing the open source beforehand.
These checks cover the table workflow within `UI-006`, `EDIT-022`, and
`TERM-010`. The other encoding, navigation, and file-session rows of
[#213](https://github.com/stokaro/hiewbie/issues/213) remain in scope.
For `EDIT-022` and `TERM-010`, the [paired Windows CodePg replay](evidence/hiew-8.63-windows-unicode-codepg-aliases.json)
matches all measured ANSI and OEM aliases, explicit conversion pages, and
invalid-page rejection across system pairs 437/1252 and 866/1251.
The [third pair](evidence/text-width-corpus.md#central-european-windows-replay)
adds 852/1250 with the same checks. The native
Unicode search test finds the same physical UTF-16 bytes under both aliases.

The [paired malformed Text replay](evidence/hiew-8.63-windows-malformed-text-edit.json)
matches both search offsets, exact Hex saves, and discard checks. Native
Windows cells and macOS PTY also verify independent raw digit selection in
hiewbie's Text editing extension, including rejection of an encoded
overwrite at malformed source bytes. This covers the measured transitions
for `EDIT-022`, `KEY-005`, and `TERM-010`.

The [binary table comparison](evidence/binary-table-editing.md) extends
the [original replay](evidence/hiew-8.63-windows-binary-tables.json).
These native Hex decisions are implemented and approved for `UI-006`,
`KEY-005`, `EDIT-022` and `TERM-010`. The earlier blank digits before
an unpaired byte have been corrected. The [native regressions](../crates/hiewbie/src/terminal/binary_table_tests.rs)
check the cells, caret, mouse targets and transaction. The
[PTY scenario](../scripts/pty_smoke.py) `hex_translation_tables` checks
cancellation, file length, exact contents and reopening.

The [Unicode OEM character checks](evidence/binary-table-editing.md#unicode-oem-character-input)
cover Tab, arrows, End, F3, Backspace and one-step undo. The numeric
column keeps the physical nibble. A complete character occupies a pair.
An unpaired final byte remains one byte on overwrite. The
[spill regression](../crates/hiewbie-core/src/document/spill_tests/mapping.rs)
restores both halves after their source offsets have become nonconsecutive.

| Approved difference | HIEW 8.63 | Required hiewbie result |
| --- | --- | --- |
| [H25-01](ux-deviations.md#h25-01) · Unicode OEM editing | F3 at `41 00` starts on the left of `0041`. Typing `52` and saving writes `41 52`. | Caret columns 15 → 16 → 13 follow the physical nibbles. Save `52 00`. |
| [H25-03](ux-deviations.md#h25-03) · Incomplete word | Editing `0046` with `5A` appends a byte. | Show `0046`, replace `46` with `5A`, keep 21 bytes. |
| [H25-02](ux-deviations.md#h25-02) · Utf-8 | The sample loses `Ж` and `€`. | Render single-cell scalars at their lead bytes. Keep continuation cells across rows. |
| [H03-01](ux-deviations.md#h03-01) · XLT inside EDITMODE | The chooser stays open with Win32 keys, ConPTY Enter, macro playback and mouse selection. | Enter immediately shows `xyCD`. Tab, `q`, F9 writes `BBCD`. |

For `UI-004` and `UI-007`, the native PercentBar regression checks empty,
short, and long files at 80×25 and 100×35. It verifies proportional targets,
page arrows, endpoints, and return offsets without changing source bytes.
The [paired Windows replay](evidence/hiew-8.63-windows-percentbar.json) also
checks the first rendered content row.
`position_bar_moves_right_or_becomes_a_percentage_like_the_reference` checks
HIEW's `Bar` setting in Text, Hex and Decode, and
`goto_percentage_places_the_row_like_the_reference` the first row after `50%`
in Goto. Both use [measured rows](reference/hiew-8.63.md#hex-viewport).
For `KEY-004`, the [mapped PE replay](evidence/hiew-8.63-windows-mixed-navigation.json)
covers centered Decode reference hits, viewport restoration through their
cycle, Hex search continuation, and valid and invalid JumpTable settings.
The Mach-O PTY verifies that selecting another member clears stale returns
while preserving the physical byte query. The [paired file-visit replay](evidence/hiew-8.63-windows-file-visits.json)
matches all six measured Tab, repeat, and bookmark frames. Native tests cover
selecting a History entry, fresh argument opens, and rejecting stale visit
state after a same-path replacement. The [paired Hex placement replay](evidence/hiew-8.63-windows-hex-reference-placement.json)
matches the first Hex row and selected address in all eight measured mode
transitions after Decode references. The macOS PTY also exercises each of
the placement and cancellation rules with valid and invalid JumpTables.
The [paired Decode context replay](evidence/hiew-8.63-windows-decode-context.json)
verifies first-row placement for the earlier header and long padding cases.
It matches the selected address, first row, and selected row for 56 Goto
frames across both terminal sizes, and the twelve Decode-reference and Hex
frames at 80×25. Native regressions assert those late reference placements
and check that the Goto result follows the rendered page height.

### Native Text and Hex follow-up (#213)

The [current native qualification](evidence/native-text-hex-current-qualification.json)
records all five workflow groups on macOS and the paired Windows long-line
comparison. The [local reference replay](evidence/hiew-8.63-windows-local-reference-replay.json)
checks the active editing caret, exact saved bytes, mode and truncate
cancellation, and the Escape and F10 timestamp policies. All 212 Windows
long-line frames match the title offset, first two body
rows, and complete PercentBar track. The Windows reference captures 76 exact
fill transitions on long and CR/LF rows at four console sizes. Rust and
macOS PTY regressions cover the measured thresholds and navigation across the
backward read limit. Both editors preserve source bytes and timestamps.
The [paired H25 Text delimiter replay](evidence/hiew-8.63-windows-text-delimiters.json)
covers navigation from both halves of a CRLF, including the final LF at EOF.
The first visible row and physical viewport offset match in 46 checkpoints
across two console sizes.
The [paired H15 argument-list replay](evidence/hiew-8.63-windows-argument-list.json)
checks that F1 leaves the list cells intact, Enter opens the selected file, and
Escape retains the highlight for the next argument while leaving the active
file open. Both editors preserve the three fixtures and their modification times.
The `--only-native-text-hex` replay passed 22 Apple Silicon macOS PTY cases
across the five workflow groups on revision `4600a6f9`. The backward-tab
replay also verified all 112 visible body rows with both wrap settings at
80×25 and 100×35, along with exact offsets and scrollbar tracks. On an empty file,
all 40 PercentBar clicks and return actions left the Text or Hex frame
unchanged at 80×25 and 100×35. Across 12 masked Hex and UTF-16LE Text
searches on files of 64 and 512 MiB, the longest cancellation was under 64 ms
against the one-second budget. Each canceled search preserved the previous
result, exact repeat offset, source bytes, and timestamp. These measurements
predate [H07-05](ux-deviations.md#h07-05). The [current benchmark](evidence/large-file-resource-budgets.md)
checks cancellation of the retry separately from resubmitting the short pattern.
The [Windows clock replay](evidence/windows-files-local-timestamps.json)
repeated 72 timestamp checks on the same revision, covering both sides of
seasonal transitions in four zones at 80×25 and 100×35. The displayed times,
source bytes, and source modification times matched the expected values.
The full packaged [Chromium replay][Web test] passed on `4600a6f9`. The
browser replay and shared deterministic corpus exercise byte search in the
portable frontend and core.

| Acceptance | Generated replay and evidence |
|---|---|
| Viewport and edit boundaries | [Text delimiter and backward tab observations](reference/hiew-8.63.md#text-is-a-line-oriented-view-with-encoding-and-layout-settings) and the [native replay][P] cover wrap, resize, exact rows and offsets, the PercentBar, and a pending Hex digit across a row, Help, source restore, and a refused save. |
| Encoded Text | [Windows OEM and ANSI aliases](evidence/hiew-8.63-windows-unicode-codepg-aliases.json), [malformed edits](evidence/hiew-8.63-windows-malformed-text-edit.json), and [filename handling](evidence/hiew-8.63-windows-filename-masks.json) pair with the [native replay][P] for exact raw export, edit cancellation, combining and wide glyphs, and backward movement across the read window. The [column and path replay](evidence/text-width-corpus.md) adds packaged Chromium and a Windows 852/1250 candidate. |
| Mixed navigation | [Mapped PE](evidence/hiew-8.63-windows-mixed-navigation.json), [Decode context](evidence/hiew-8.63-windows-decode-context.json), [PE address forms](evidence/hiew-8.63-windows-pe-goto-alignment.json), [file visits](evidence/hiew-8.63-windows-file-visits.json), and [PercentBar](evidence/hiew-8.63-windows-percentbar.json) show exact position, independent bookmarks, Goto and search return. The [native replay][P] also changes a universal Mach-O member and checks which returns and search state survive a file switch. A generated mapped Mach-O regression compares the restored Decode viewport and address and recalls separate Hex and Decode slots. Hiewbie diagnoses an invalid JumpTable and uses the default labels. |
| Files and History | The [historical paired lifecycle replay](evidence/hiew-8.63-windows-files-lifecycle.json) covers missing and replacement paths and an external path replacement with a pending edit. The [current Windows clock replay](evidence/windows-files-local-timestamps.json) verifies 72 local timestamp displays across four zones, both sides of daylight transitions, and preserved source bytes and modification times. The [native replay][P] covers directory continuation, stored paths, and cancel/retry. Hiewbie preserves native filename spelling and keeps the prior document available after a Files refusal. |
| Byte and encoded search | [Search spans and cancellation](evidence/hiew-8.63-windows-search-spans.json), [repeat origins and canceled drafts](evidence/hiew-8.63-windows-search-origin.json), [Text search navigation](evidence/hiew-8.63-windows-search-text-scroll.json), and [worst-case cancellation measurements](evidence/native-repetitive-search-cancellation.json) cover direction, overlap, scope, chunk boundaries, and retained continuation. Esc in a Search draft applies the chosen direction and area. [Esc during a byte scan](ux-deviations.md#h07-05) retains the interrupted request for repeat. Native tests retain exact Hex input after a failed encoding conversion. |

### Native encoding engine (#169)

The [native support matrix](encoding-support.md) and runtime
`--encodings --json` report the complete offline catalog, strict encoding,
and separate search/edit/export capabilities. All explicit P0 families now
have native mappings. UTF-32 and BOM negotiation use the same byte-span engine
as exact SBCS, distinct CJK variants, and stateful decoding. F8 → F2, browser
Text/Strings, settings, and configurable XLT target pages consume that registry.

Evidence: [core streaming and seek corpus](../crates/hiewbie-core/tests/native_encoding.rs),
[consumer regressions](../crates/hiewbie-core/tests/native_encoding_consumers.rs),
[native UI regressions](../crates/hiewbie/src/terminal/native_encoding_tests.rs),
[encoded search](../crates/hiewbie-core/src/search/encoded.rs), and the shared
native/WASM [fuzz handler](../fuzz/replay/src/native_encoding.rs). The mapping
generator validates pinned source checksums, UCM precision, strict inverses,
distinct mappings, and independent CPython differences.

The [portable known-answer corpus](../tests/fixtures/native_encoding_golden.rs)
uses fixed expected bytes and source spans for all selectable profiles. It runs
each profile through shared Search, Strings, UTF-8 range export, editing, and
Undo, and checks that inspection leaves the document generation unchanged.
Native integration tests and the WebAssembly replay share that corpus. The
FreeBSD qualifiers also run the encoding consumer suite inside each guest.

| Completed integration issue | Encoding evidence and remaining scope |
| --- | --- |
| [#31 Text and XLT](https://github.com/stokaro/hiewbie/issues/31) | [Text encoding commands](commands.md#native-encoding-catalog) document the native picker, byte-preserving view changes, and XLT target selection. [Native UI tests](../crates/hiewbie/src/terminal/native_encoding_tests.rs) select each profile and verify the effective decoder and unchanged document state. |
| [#50 Encoded search](https://github.com/stokaro/hiewbie/issues/50) | [Native query tests](../crates/hiewbie-core/src/search/encoded.rs) cover strict encoding and source boundaries. The [stateful matcher](../crates/hiewbie-core/src/search/stateful.rs) adds ISO-2022-JP matching. Native insensitive matching is ASCII-only, and multibyte legacy queries use exact case. |
| [#51 Strings](https://github.com/stokaro/hiewbie/issues/51) | [Consumer tests](../crates/hiewbie-core/tests/native_encoding_consumers.rs) verify exact hit spans and checkpoint reuse. Catalog-wide evidence covers the shared collection engine. Frontend navigation has its own replay. |
| [#43 Translated block export](https://github.com/stokaro/hiewbie/issues/43) | [Consumer tests](../crates/hiewbie-core/tests/native_encoding_consumers.rs) cover strict UTF-8 export from checked source ranges, including split-scalar rejection, BOM preservation, and ISO-2022-JP shifts. The core corpus exercises all native profiles. |
| [#97 Notices and provenance](https://github.com/stokaro/hiewbie/issues/97) | The [generated matrix](encoding-support.md) names the mapping sources, and the [distribution notices](../THIRD_PARTY_NOTICES.md) record their revisions and licenses. The [packaging gate](build-and-release.md) checks the notices for each target artifact. |

This extends UI-014, EDIT-022, IO-002/003/005/006, SEARCH-001/003, and TERM-010.
The [#169 acceptance record](adr/0009-native-encodings.md#detection-scope-and-qualification)
identifies the native and WebAssembly corpus results and the CPU, allocation,
and size baselines. Terminal and release qualification have their own gates.
The qualified Auto detector and advisory range
inspection are described in [ADR 0010](adr/0010-bounded-encoding-detection.md).
For [#289](https://github.com/stokaro/hiewbie/issues/289),
the shared consumer regression moves between Search, Strings, UTF-8 export,
and Text on one document. Packaged Chromium exercises cancel and retry for
cold Shift JIS search and selected ISO-2022-JP Strings. The [checkpoint
measurements](encoding-benchmarks.md#shared-decoder-checkpoint-navigation)
record cold and warm sequential and permuted navigation on native macOS and
in Chrome WebAssembly. The [core regressions](../crates/hiewbie-core/tests/native_encoding.rs)
verify that warm revisits reuse only the selected codec's state. Switching
between explicit and BOM-aware profiles, changing the BOM, undoing or redoing
the change, and replacing the source resolve byte order against the current
document. A cold seek resumes with bounded progress or leaves the raw view
available after cancellation.

Case-insensitive native search is explicitly ASCII-only. CJK queries use exact
case. ISO-2022-JP Text queries find equivalent decoded text across legal
designations and report the exact original span for selection, highlighting,
and repetition. The [core regressions](../crates/hiewbie-core/src/search/stateful.rs)
cover both JIS designations, Roman and Katakana characters, split chunks, and
bounded reads beyond 4 GiB. The [Chromium replay][Web test] checks highlighting,
repeat, and backward search in a marked range. The [native PTY replay][P]
checks the displayed byte offsets and unchanged source bytes for forward and
backward repeats.

The checked ISO-2022-JP form previews the full physical splice and stages one
ordinary undoable edit. Core tests cover incomplete boundaries, state preservation,
and bounded context reads above 4 GiB. The macOS PTY checks exact saved bytes
for replacement, insertion, and deletion. It also cancels cold preparation
above 4 GiB and then reviews a patch with a nearby designation at its full
physical offset. Chromium exercises the same three edits in the packaged
WASM build, rejects a split designation, and verifies the exported bytes.
Both replays check cancellation and Undo/Redo for replacement.
The catalog edit flag covers this checked patch workflow. Direct Text character
entry remains available for stateless profiles.

Browser Text character editing uses the shared edit transaction and validates the
source character boundary before writing. The [Chromium replay][Web test] checks
exact UTF-8 bytes after a length-changing overwrite and an insertion at EOF.
The [browser session tests](../crates/hiewbie-web/src/session.rs) cover CP437
encoding failures, canceled or stale targets, and UTF-16LE edits with Auto.
Host compilation, unit tests, PTY replay, WASM execution, and original HIEW
runtime evidence remain distinct.

## ADDR

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| ADDR-001 | Implemented | [F], [A]: distinct FileOffset, VirtualAddress, Rva and SliceOffset types with explicit translations. |
| ADDR-002 | Implemented | [C], [N], [F], [A], [D], [Fuzz]: checked u64 file/mapping arithmetic, offsets beyond 4 GiB, decoder PC-width semantics and an independent u128 address oracle. |
| ADDR-003 | Implemented | [A], [T], [ACLI]: File offsets, mapped VAs, and raw decoder bases are visible. [Base replay] covers eight native presets and resolved anchor recall. [Base observations] record compact panel geometry, visit-local reset, and physical display coordinates for PE with Base active. Alt+F1 display is shared between Hex, Decode, and the Text title, and returns and bookmarks restore it. Paired Windows Base panel glyphs and attributes match at 80×25 in raw and PE32+ views. Names and comments preserve independent file, VA, and slice domains in the [annotation sidecar](annotations.md). The [H16/H17 replay](evidence/base-address-domains.md) matched 6,480 panel cells at 80×25 and 100×35 with separate keystrokes. At `71d0ba9a`, the Base and address tests passed with exact caret restoration and the second Mach-O member at file 280h, member 80h and VA 200000080h. |
| ADDR-004 | Implemented | [F], [A], [T]: unmapped, zero-fill and ambiguous virtual destinations fail explicitly without moving the cursor. The range map also rejects DOS minimum allocation and NetWare uninitialized data as physical targets. |
| ADDR-005 | Implemented | [F], [Mach-O], [TE], [Records]: current readers check complete extents, overflow and truncated tables; overlapping mappings remain inspectable but translation reports ambiguity; structure targets validate full spans. The terminal and headless range map expose checked DOS, NE, LE/LX, NetWare, and TE storage claims and distinguish packed storage, padding, overlap, and unclaimed tail. An incomplete inventory keeps known spans available for raw export. |
| ADDR-006 | Implemented | [F], [Mach-O], [Structure commands], [Structures CLI], [P]: selected fat member maps through validated provenance to global offsets. Header, structure and range paging retain the selected member. Sparse fat64 members beyond 4 GiB retain checked backing spans after structural edits, and stale selections are rejected. Nested fat containers remain unsupported. |
| ADDR-007 | Implemented | [A], [T], [ACLI]: explicit raw base, x86 bitness, architecture and instruction-endian overrides; unsupported decoding orders remain visible. |
| ADDR-008 | Implemented | [A], [T], [ACLI]: effective overrides are shown separately from parsed machine metadata; changing fat slice clears the prior raw base. |

## IO

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| IO-001 | Implemented | [C], [N], [T]: bounded reads; sparse-file access beyond 4 GiB. |
| IO-002 | Implemented | [C], [F], [S], [D], [A], [Analysis], [Symbols], [Fuzz]: independent viewport, image/symbol reader, decoder, edit/history and search budgets; [Strings tests] measure capped reads, result pages, and previews; fuzz adapters measure actual reads and progress; symbols are lazy. Native initial executable inspection and on-demand import/export/symbol inspection run on scoped workers with private results, revision and interpretation validation, buffered input, and late-cancellation suppression. [Large-file budgets] at `0324c523` passed equal parser, Decode and reference-step reads on generated 64 MiB and 8 GiB sources and the native fast RSS gate. |
| IO-003 | Implemented | [N], [F], [A], [T]: real Unix sparse file, synthetic 1 TiB source and bounded code reads beyond 4 GiB. |
| IO-004 | Implemented | [N], [Storage]: seek/read strategy and truncation checks; no unsafe file mapping. |
| IO-005 | Implemented | [C]: bidirectional KMP with cross-chunk matches and bounded steps. |
| IO-006 | Implemented | [C], [T], [Analysis], [Storage]: Search, [string collection][Strings replay], output staging, block copy and move validation, and PE checksum preview provide progress and cancellation. Scoped workers stage saves, recovery copies, block imports, block exports and patch exports. The terminal handles resize and acknowledges cancellation while file I/O is pending. Workers also sync the early checkpoint and finalize native output. Patch export reports cumulative byte work across its hash and replacement passes, including totals wider than 64 bits. A stalled-checkpoint regression covers immediate cancellation feedback, an unchanged source, preserved undo and redo, and cleanup after worker exit. Final checks remain cancellable until the worker claims publication. Tests cancel immediately before rename and verify original identity, cleanup and exact retry. A separate phase reports when the destination is published and verification is pending. Save, import, and export checks run on scoped workers. Strings Store stages all matching rows before checked publication. Native byte and reference searches and string collection scan on workers, with cancellation before publishing a hit. Block fill, copy, and move validate on workers and publish one logical edit after buffered input is handled. ELF and LX logical-byte decoding use the same worker loop. Native initial executable and on-demand symbol inspection also run on event-aware workers; the [compressed ELF cancellation replay][ELF metadata cancellation replay] cancels both kinds in their window, repeats them, and checks headless output and unchanged bytes. Ordinary viewport reads remain synchronous, with one frame per event. A viewport regression on a 16 GiB source bounds each Hex and Text event to two reads in one 64 KiB window. Each Decode event makes at most one instruction-sized read per byte of a 15-byte-per-row lookbehind plus the visible rows, independent of file size. A failed viewport read shows the error, and the next read recovers. The native [slow-read fault case][Lifecycle faults] delays every read of the viewed file on macOS and Linux and applies five queued keys in order with one read per key. A slow save releases staging one buffer at a time; its frames report monotonic progress, and Escape after partial staging keeps the bytes, recovery state, and pending edit for an exact retry. Save progress stays monotonic and bounded through checkpoint and staging phases, and a document change after complete staging refuses publication. [Large-file budgets] at `0324c523` passed real Decode paging and resize at EOF. Delayed reference reads preserved queued input and Undo/Redo after cancellation. Edits, profile changes and file switches discarded unpublished hits. |
| IO-007 | Implemented | [Storage], [Analysis], [Large-file budgets]: explicit read, table, row, text and history limits plus reproducible fast and scheduled native gates. The retained JSON binds source commit and binary digest to machine, OS, filesystem, free space, source-read counters, latency, peak descendant RSS, cancellation, 16 MiB copy/move, sparse allocation, save, and exact reopen. No result is generalized beyond its recorded environment. |

## ISA

[CPU encoding catalog v4](cpu-encodings.md) adds opt-in x86-16/32/64 notes
under ISA-010. Generated cases cover nine reserved register ranges, the
conditional ADL001 store diagnostic, unknown recovery and F6 boundaries.
AMD profiles read all 72 cells as reserved, as AMD's opcode map does, and
add the conditional AMD-1049 FCMOV note for three Family 17h signatures.
Arm core profiles add notes for A64 PAuth and BTI hints on the Armv8.0-A
Cortex-A53, Cortex-A53 erratum 843419 at ADRP page offsets, Cortex-A710
erratum 2054223 on TSB CSYNC and Cortex-A9 erratum 751480 on conditional
LDREX, under ISA-003, ISA-004 and ISA-010. The NES plugin has a profile for
the stable undocumented opcodes of the 2A03 and 2A07.
These notes describe particular encodings and processors. The versioned
inventories below define the required Decode and assembly coverage.

The [ARM profile acceptance report](evidence/arm-profile-acceptance.md)
records the owner decision for #680, the ARMv6 and Armv8.0-A Decode inventories,
and the A64 assembly results. Optional revision families retain separate
dispositions. A32 and Thumb have an [assembler](arm-text-assembly.md) that
follows the selected version.

The [#211 x86 inventory](x86-decode-coverage.md) has no remaining mandatory
Decode-baseline case. The [H20 matrix](evidence/x86-8.63-family-matrix.md)
compares text input in all three modes. The [accepted differences](ux-deviations.md#h20-x86-assembly)
for [#681](https://github.com/stokaro/hiewbie/issues/681) keep F4 ordering
by length and bytes and the 67h prefix for an explicit 32-bit address in
16-bit VEX input.

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| ISA-001 | Implemented | [D], [A], [ACLI]: iced-x86 1.23.0 decodes 16/32/64-bit modes with automatic raw x86-32, manual overrides, and a native Decode viewport [Decode observation]. [Assembly] supplies bounded x86 input, preview, and patching in native and browser Decode edit ([acceptance trace](evidence/code-assembly-search-acceptance.md)). The [H20 matrix](evidence/x86-8.63-family-matrix.md) checks aliases, literal order, syntax and exact bytes with the [accepted H20 decisions](ux-deviations.md#h20-x86-assembly). HIEW decodes PE images with machine 200h, IA-64, as x86-64. hiewbie decodes their own code with the optional [`ia64` plugin](../plugins/ia64/README.md), see ISA-008. |
| ISA-002 | Implemented | [x86 extensions](#isa-002-x86-extensions) |
| ISA-003 | Implemented | [D], [A], [Analysis]: separate ARM/Thumb modes, ARMv6 known-answer fixtures, and direct mode exchange. Classic Thumb call prefixes and suffixes preserve the following independent halfword in Decode and aligned F6. Valid paired calls retain their four-byte span and checked ARM or Thumb target. A32 and Thumb source rows that cross the 32-bit address limit preserve their bytes with a diagnostic. Tests distinguish a crossing Thumb-2 or classic BL from a two-byte Thumb branch ending at the limit, including exact positive and negative F6 results. Thumb IT follows 16- and 32-bit instruction boundaries across viewports with bounded recovery and an explicit unknown-context notice. The condition and every nonzero mask are checked at aligned and detached starts in both storage orders. PC writes are limited to the final IT slot, and CPS and SETEND are rejected in every slot. ARM and Thumb support BE32 storage and infer little-endian instruction storage in linked ARM ELF32 BE8 images. Checked ARM ELF32 mapping symbols select per-row ARM, Thumb or data and bound Thumb IT recovery. A checked branch carries its target mode into executable bytes outside the symbol section. Linked LE, BE32, and BE8 tests verify Follow, the exact F6 source, and Return. Relocatable ELF32 function symbols and Mach-O Thumb definitions keep their instruction state with their physical section targets. A checked Thumb symbol can seed IT context and Return restores the prior mode. LLVM-generated fixtures cover named A32 hints and 83 A32 media, system, and preload encodings in both storage orders, including SRS mode fields and conditional BXJ. Nine [architecture versions](arm-revision-coverage.md) from ARMv4T to ARMv8 select what A32 and Thumb decode, name the version that a rejected instruction requires, and retain its raw bytes. A version table and 507 floating-point and system words with LLVM text run in both storage orders natively and in WASM. Native and WASM replay cover Thumb-2 bit fields, unsigned difference and accumulate, shifts, and SRS in both storage orders. Modified immediates have checked selectors and revision-aware operands, with all 4,096 immediate encodings covered in both orders. Shifted register forms check PC and SP roles, PKH fixed bits, IT context and aligned F6 in both instruction byte orders. Wide Thumb single transfers validate operand and addressing restrictions, distinguish PLD, PLDW, PLI and reserved hints, and retain the sign on a zero offset. Decode and aligned reference scans retain the full width of unknown Thumb-2 rows. The system fixture distinguishes ARMv6 CP15 synchronization, ARMv6T2 no-op hints, and later exclusive forms in A32, T32, and both storage orders. A Thumb-2 multiply and divide selector corpus checks invalid operands, exchange and rounding variants, full row width, and ARMv6T2 revision boundaries. The Thumb-2 register corpus checks shift, extend, parallel arithmetic, reversal, and other register encodings. Thumb-2 plain immediate fixtures cover reserved fields, revision-specific SP operands, and checked ADR results in Decode and F6. ARMv8 and unrestricted A32 and T32 render Armv8-A CRC variants and the other versions retain their bytes with a diagnostic. A full 16-bit special-register selector corpus verifies ADD, CMP, MOV, and BX/BLX in all three profiles, with static BX PC branch and reference coverage. Unrestricted Decode covers the same-length three-register Advanced SIMD class in A32 and T32, including FP16, SHA and rounding multiply. The selector matrix checks both byte orders, revision rejection and Thumb IT. A32 and T32 Advanced SIMD structure loads and stores cover whole registers, lane transfers, replicated loads, and writeback. The miscellaneous two-register class covers shuffles, narrowing and widening, conversions, and AES and SHA. The immediate matrix covers encoded integer masks and FP32 constants, same- and mixed-width shifts, and FP16/FP32 fixed-point conversions. Mixed-width arithmetic and lane multiplication cover signed, unsigned, saturated, polynomial, and FP16 operations. Extract, table lookup, and lane duplicate forms have independent operand and register-boundary fixtures. Thumb reports an invalid row for NEON encodings forbidden in an IT block. A32 and T32 literal byte, halfword, signed, and dual-register loads retain their exact PC-relative memory operands and reject invalid register pairs. A32 word and byte transfers check PC operand roles and writeback conflicts while preserving rejected instruction bytes in both storage orders. A32 halfword, signed, and dual-register transfers also check fixed offset fields, data pairs, and register overlaps. Unprivileged extra transfers recognize their ARMv6T2 version boundary. A32 and both Thumb UDF widths have known-answer fixtures for revision limits, IT conditions, and aligned F6 boundaries. A32 and T32 exception-return fixtures check RFE fixed fields and base registers, the ARMv6T2 SUBS alias, and final-slot IT restrictions. A32 and T32 SIMD and VFP core-register transfers cover typed lane moves, register pairs, broadcasts, and selected control registers. A32 data-processing immediate, immediate-shift, and register-shifted forms validate fixed fields and PC operands across the 16 classic ALU operations. A32 ADR and flag-setting ADD/SUB use distinct spellings. [A32 bit fields and wide moves](arm-revision-coverage.md#a32-bit-fields-and-wide-moves) verify all bit-field ranges, the ARMv6T2 boundary, and full-width rejection of PC operands. The linked ELF32 corpus checks F6 after both rejected forms, editing, and Undo. [Generic coprocessor encodings](arm-revision-coverage.md#system-instruction-revision-boundaries) cover A32 and ARMv6T2 register and memory forms, CP14/CP15 transfers, and full-width rejection. Both storage orders verify the exact F6 source for a PC-relative LDC and its removal after an invalid edit. The [classic Thumb allocation replay](arm-revision-coverage.md#armv6-baseline-inventory) checks all standalone halfwords in both byte orders. A32 swap and word-exclusive validation preserves all four bytes on rejected operands. Linked ELF32 LE, BE32, and BE8 exercise classic Thumb ADD PC, PC, its exact F6 source, Return, and reference invalidation on a revision change. A32 register branch exchange checks the twelve fixed bits and PC operands across all conditions, with checked BX PC and complete invalid spans. Thumb-2 BXJ distinguishes the ARMv6T2 and Armv8-A SP rules. A32 and T32 PSR validation preserves rejected words, checks mask and SP restrictions, and verifies all 4,096 A32 MSR immediate encodings for either PSR in both storage orders. T32 system rows retain their IT conditions. Unrestricted banked MRS/MSR decode distinguishes the full selector in A32 and T32. Native and WASM replay cover all allocated and unallocated banks, register restrictions, raw spans, the ARMv6 profile boundaries, and aligned F6. A32 multiply validation covers scalar, long, halfword, and DSP operand roles and the ARMv6T2 MLS boundary. A linked LE/BE32/BE8 replay covers raw rejected words, mixed code and data, checked F6, edit, and Undo. [A32 media and Thumb-2 scalar replay](arm-revision-coverage.md#a32-media-and-thumb-2-scalar-arithmetic) checks packing and parallel selectors, fixed fields, the ARMv6T2 RBIT boundary, and IT recovery. Invalid encodings retain their original instruction width. [A32 and T32 SRS replay](arm-revision-coverage.md#return-state-stores-and-jazelle-branch-exchange) covers all encoded stack destinations, fixed fields, writeback, truncation, and Thumb IT. [CPS, BKPT, and wide Thumb hints](arm-revision-coverage.md#system-instruction-revision-boundaries) include the complete CPS field matrix, both storage orders, raw diagnostic spans, adjacent branches, and IT conditions. A32 PLDW and PLI decode in unrestricted mode and keep all four bytes when rejected by a qualified profile. The portable replay checks signed literal PLI addresses and the LE, BE32, and BE8 F6 results before and after a profile change. A32 and T32 exclusive and acquire/release transfers validate fixed fields, register roles, and revision limits before rendering. Shared and Chromium regressions verify four-byte rejection and Thumb IT across both storage orders. Thumb-2 LDRD and STRD check data pairs, writeback and revision-dependent SP roles, preserve the encoded sign of zero, and retain four-byte rejected rows. The linked literal-load replay checks exact F6 bytes in LE, BE32, and BE8 after an edit, Undo, and a revision change. [A32 multiple transfers](arm-revision-coverage.md#multiple-transfers-and-narrow-system-instructions) preserve increment-before mnemonics and enforce listed-base writeback by revision, including exception return. A32 and T32 SMC and HVC preserve their immediate fields and qualified profile boundaries. Tests cover reserved fields, Thumb IT restrictions, and linked ELF32 reference recovery and Undo in LE, BE32, and BE8. [ARMv6 operand evidence](arm-revision-coverage.md#armv6-baseline-inventory) covers CP15 operation limits, signed zero, and linked ELF32 reference checks in LE, BE32, and BE8. Thumb CP14 and CP15 register transfers distinguish the unrestricted Armv8-A SP operand from ARMv6T2 rejection, including IT state and the exact F6 source of a neighboring branch. [Native and WASM replay at `776ccd20`](evidence/arm-profile-acceptance.md#isa-003) passed the ARM ELF32 mode transitions. The [ARM and Thumb assembler](arm-text-assembly.md) takes the text of Decode in both byte orders and follows the selected version and the IT block. |
| ISA-004 | Implemented | [D], [A], [ACLI]: [AArch64 Decode coverage]: checked branches and PC-relative operands, A64 instruction order separate from data order, plus versioned scalar, BTI, Armv8.3 PAuth, selected Armv9.5 PAuth_LR and SVE/SVE2/SME forms. The baseline operand fixture checks logical immediates, move-wide instructions, register extensions, SIMD register offsets, scalar fixed-point fields, and reserved neighbors. A full register-offset selector matrix covers integer and SIMD&FP scale and extension fields, including explicitly encoded byte shifts. Prefetch tests cover SLC hints, the immediate IR alias, numeric operands, and the neighboring RPRFM allocation. System tests cover all HINT selectors, timed waits, DSB nXS, all 1,024 PSTATE and flag selectors against Arm DDI0602 2025-03, and 120 MRRS and MSRR cases for 128-bit register transfers. The paired system instruction corpus checks 120 named TLBIP selectors, generic SYSP, reserved register selectors, truncation, and F6 boundaries. A corpus of 881 words covers the fixed bits of the register, structure and copy classes and the vector products, and a comparison of all values of bits 31 to 10 found no other word. A corpus of 945 words covers 118 SVE mnemonics with regular operands, and one of 1,153 words covers 110 mnemonics of the multi-vector SME2 instructions. BC.cond tests cover every condition, checked address limits and F6, while DRPS requires runtime debug state. Apple clang arm64e output and generated Mach-O validate authenticated calls and returns. Signing-site addresses use checked subtraction and remain separate from runtime return targets. The SVE fixture includes 151 predicated integer and floating-point examples across all supported element widths. The SVE control fixture covers 452 move-prefix and vector-length encodings and 28 reserved selectors, with exact text and truncation checks. A data movement fixture checks all INDEX forms, scalar and indexed broadcasts, predicated copies, insertions, and element extracts against 1,848 LLVM encodings and 12 reserved selectors. The count fixture checks scalar and vector element-count and predicate-count arithmetic across 1,552 LLVM encodings and 165 reserved selectors. A logical and address fixture covers unpredicated masks, register logic, and vector address generation in 1,036 allocated encodings and 88 unallocated controls. A separate fixture qualifies 116 contiguous single-vector scalar-address memory encodings, including widening loads, narrowing stores, and fault and cache variants. A further 160 encodings cover SVE multi-vector contiguous structures, SVE broadcasts and quadword replication, and F64MM octoword replication. Another 170 encodings cover SVE1 gather, first-fault gather, and scatter with 32-bit and 64-bit vector address lanes. Another 122 encodings cover prefetch, whole-register transfers, and SVE2 vector-base non-temporal loads and stores. A further 238 encodings cover SVE indexed floating-point, integer, complex and widening multiply, plus dot products and BF16 forms. The SME fixture adds 216 outer product, tile transfer, zeroing, and streaming-length encodings across SME and selected SME2/2.1 forms. The ZT0 fixture checks lookup and transfer operands across SME2, SME2.1, and SME_LUTv2 in 213 encodings plus 19 reserved controls. The FEAT_LUT vector-table and SVE2 match and histogram fixture adds 256 LLVM-assembled rows and 17 reserved controls. The ordered-memory corpus covers 536 LSE, LSE128, and RCpc encodings and neighboring boundaries, including register pairs, writeback, and SIMD operands. The Advanced SIMD structure corpus checks 1,134 vector-list, lane, and replicate forms plus 48 reserved boundaries. An SVE and SVE2 predicate corpus checks 391 encodings for logic, aliases, initialization, counts, and scalar ranges, plus seven fixed-bit rejection cases. The SVE permutation corpus checks 268 encodings and 14 neighboring boundaries across SVE, F64MM, SVE2, and SVE2.2. The SVE2 bitwise and narrowing corpus checks 252 encodings and 12 unallocated fields, including every XAR rotation and all BitPerm widths. The SVE2 integer corpus checks 2,383 encodings and 283 reserved controls for 87 widening, narrowing, accumulate, carry, and immediate shift mnemonics. The scalar system and range-prefetch corpus checks 372 encodings across full-width MRS/MSR operands, named system registers, PSTATE and optional RPRFM. The Arm memory-tagging corpus checks 70 MTE and MTE2 arithmetic and transfer encodings, including SP/XZR distinctions and pair writeback. The cryptographic corpus checks 285 Advanced SIMD, SVE crypto, SVE_AES2, and CRC32 encodings and 36 neighboring controls. Native and Node WASM tests use the same known-answer corpora. A 470-row scalar register corpus qualifies CSSC, CPA, logical shift boundaries and scalar operand text. A 480-row scalar floating-point corpus covers FCMP and FCMPE reserved bits and ignored Rm fields, BFCVT, FRINT32/64 precision limits, and mixed-width FPRCVT. A 108-row LSUI pair corpus covers X and Q data registers, signed displacement and writeback limits, non-temporal transfers, and constrained register overlaps. A 167-row LSUI atomic corpus covers compare-and-swap, atomic updates, store aliases, exclusive registers, reserved fields, and adjacent LSE and THE encodings. A 1,053-row Advanced SIMD arrangement corpus checks same-length and miscellaneous scalar and vector operands, BF16 narrowing, FRINT32X and FRINT64X, and FAMINMAX. A 504-row Advanced SIMD immediate corpus checks modified-immediate selectors, FP16/FP64 FMOV, and signed and unsigned widening shifts. [AArch64 Assembly] covers selected little-endian instruction families. Advanced SIMD indexed dot and widening multiply fixtures check lane and register fields, reserved arrangements, and truncated words. SVE comparison and reduction fixtures check wide versus same-size vector operands, both immediate signedness rules, FP comparisons, and scalar and quadword reductions. A 1,212-row SVE floating-point corpus checks register and immediate arithmetic, rounding, mixed-width conversions, merging and zeroing predicates, and reserved fields. The A64 exception and UDF fixtures distinguish known trap encodings, reserved neighbors, and truncated words. Predicated and unpredicated SVE bitwise shifts cover immediate counts, same-width and wide vector counts, and reserved neighbors. A64 source words that cross the 64-bit address limit keep their raw bytes and no typed targets. All 237 Arm DDI0602 2025-03 SYS aliases preserve their encoded register fields and supply no static references. A64 MOPS decodes all 120 pinned copy and set variants and preserves reserved words and constrained register operands. All 36 FEAT_FP8 conversion forms in the pinned Arm reference retain exact Advanced SIMD arrangements and SVE2/SME2 register groups, with reserved selectors and aligned and bytewise F6 covered in shared tests. SVE and Advanced SIMD matrix multiply fixtures cover F32MM, F64MM, I8MM, and BF16 operands and neighboring selectors. A 255-row SVE vector arithmetic fixture covers integer and polynomial multiply, dot products, complex integer arithmetic, and BF16 widening accumulate and subtract forms, with reserved selectors and aligned and bytewise F6 checks. Another 755 rows cover SVE immediate arithmetic, complex addition, and FP16/FP8 vector dot and widening multiply, including 116 reserved selectors and the same reference checks. Automatic AArch64 ELF applies checked $x/$d code and data ranges. PMUv3 and GICv3 transfers cover 138 named selectors, access directions, and native and WASM replay. The [Armv8.0-A baseline inventory](aarch64-decode-coverage.md#armv80-a-baseline-inventory) maps the required classes to fixtures and optional extensions. The Advanced SIMD copy matrix checks scalar and vector lanes and reserved widths, with exact Follow and F6 boundaries. [Native and WASM replay at `776ccd20`](evidence/arm-profile-acceptance.md#isa-004) passed the A64 Decode and LLVM assembly fixtures. |
| ISA-005 | Implemented | [Capabilities], [Capability tests]: separate evaluated MIPS32/64 roadmap, decoder/assembly/license/target constraints and minimal future experiments. The optional [`mips` plugin](../plugins/mips/README.md) decodes MIPS I to V, MIPS32 and MIPS64 up to Release 6, MIPS16e and microMIPS in ELF and PE files, in both byte orders, natively, in the browser and on the command line. Branches, entry points and function symbols switch between the instruction modes. Its packed module matches GNU objdump 2.44 in about 10,600 known-answer vectors. The built-in backends have no MIPS decoder, and there is no text assembly. |
| ISA-006 | Implemented | [Capabilities], [Capability tests]: separate evaluated PowerPC32/64 roadmap with endian, ABI, reference and format-mapping decisions. The optional [`ppc` plugin](../plugins/ppc/README.md) decodes the 601 to 750, the G4, the 970 and Power ISA 2.07, 3.0 and 3.1 in ELF, PE and Mach-O files, in both byte orders, natively, in the browser and on the command line. Its packed module matches GNU objdump 2.44 in about 14,000 known-answer vectors. Entry in Code follows a function descriptor of the first 64-bit ABI to the code, a symbol opens it in Hex, and symbol details name the local entry points of the second. `LC_UNIXTHREAD` gives the entry of PowerPC Mach-O files. The built-in backends have no PowerPC decoder, and there is no text assembly. |
| ISA-007 | Implemented | [Capabilities], [Capability tests]: separate evaluated RISC-V32/64 roadmap and independent text-assembly decisions. The optional [`riscv` plugin](../plugins/riscv/README.md) decodes RV32GC and RV64GC in ELF, PE, TE and detected raw files, natively, in the browser and on the command line. Its packed module matches GNU objdump 2.44 in about 2,650 known-answer vectors. The built-in backends have no RISC-V decoder, and there is no text assembly. The RISC-V host target is separate. |
| ISA-008 | Implemented | [Capabilities], [Capability tests]: finite additional format-candidate list, explicit deferred decisions and bounded registration/lookup contract; no implicit upstream-architecture support. The optional [`loongarch` plugin](../plugins/loongarch/README.md) decodes LA64 and LA32 in ELF, PE and TE files, natively, in the browser and on the command line. Its packed module matches GNU objdump 2.44 in about 2,000 known-answer vectors. The optional [`sparc` plugin](../plugins/sparc/README.md) decodes V8, V8+ and V9 in ELF and Mach-O files, with delay slots that respect the annul bit. Its packed module matches GNU objdump 2.44 in about 4,500 vectors. `LC_UNIXTHREAD` gives the entry of SPARC Mach-O files. The optional [`s390` plugin](../plugins/s390/README.md) decodes ESA/390 and z/Architecture in ELF files, with a profile for each processor from the z900 to the z17. Its packed module matches GNU objdump 2.44 in about 10,000 vectors, and GNU as gives the first processor of each instruction. The optional [`ebpf` plugin](../plugins/ebpf/README.md) decodes versions 1 to 4 of eBPF in both byte orders and follows the jumps and calls inside a section of an object file. Its packed module matches llvm-objdump 19.1.7 in about 2,100 vectors. The optional [`alpha` plugin](../plugins/alpha/README.md) decodes DEC Alpha in ELF and PE files, with a profile for each set of processor extensions. Its packed module matches GNU objdump 2.44 in about 1,700 vectors. The optional [`superh` plugin](../plugins/superh/README.md) decodes SuperH code from the SH-1 to the SH-4A in ELF and PE files, with the processor from the header. Its packed module matches GNU objdump 2.44 in about 2,800 vectors. The optional [`ebc` plugin](../plugins/ebc/README.md) decodes EFI Byte Code in PE and TE images. GNU objdump has no such decoder; its packed module matches about 1,300 vectors from the tests of the disassembler Spore and from the encoding tables of the UEFI Specification. The optional [`ia64` plugin](../plugins/ia64/README.md) decodes IA-64 in ELF, PE and TE files, with a row for each slot of a bundle, its unit, predicate and stop. Its packed module matches GNU objdump 2.40 in about 4,100 rows of bundles with every template. The optional [`mos6502` plugin](../plugins/mos6502/README.md) decodes the NMOS 6502 and the 65C02 in raw files, with a profile for each processor. Its packed module matches `da65` of cc65 2.19 in about 3,000 vectors. The optional [`gameboy` plugin](../plugins/gameboy/README.md) decodes the SM83 of the Game Boy in cartridges and raw files. Its packed module matches GNU objdump 2.38 in about 600 vectors with every opcode. The optional [`z80` plugin](../plugins/z80/README.md) decodes the Z80, the 8080 and the 8085 in raw files, with profiles for the undocumented instructions. Its packed module matches GNU objdump 2.44 and `unidasm` of MAME in about 8,900 vectors. The optional [`mcs51` plugin](../plugins/mcs51/README.md) decodes the 8051 and the 8052 in raw files. Its packed module matches the disassembler of MAME 0.264, which uCsim 0.6.4 confirms, in about 2,000 vectors. The optional [`chip8` plugin](../plugins/chip8/README.md) decodes CHIP-8, SUPER-CHIP 1.1 and XO-CHIP in raw files, and its packed module matches the decompiler of Octo in about 1,000 vectors. The optional [`cosmac` plugin](../plugins/cosmac/README.md) decodes the RCA CDP1802 and the CDP1804 to CDP1806 in raw files, and its packed module matches `unidasm` of MAME 0.276 in about 1,500 vectors. The optional [`tms9900`](../plugins/tms9900/README.md) and [`m6809`](../plugins/m6809/README.md) plugins decode the TMS9900 and TMS9995 and the 6809 and 6309 in raw files, and their packed modules match the same tool in about 2,700 and 8,200 vectors. The optional [`gba` plugin](../plugins/gba/README.md) decodes A32 and Thumb of ARMv4T in Game Boy Advance cartridges, multiboot images and raw files. Its packed module matches GNU objdump 2.42 in about 1,500 vectors with every instruction, and knows the same ones as the built-in ARMv4T version. The optional [`w65816` plugin](../plugins/w65816/README.md) decodes the 65C816 and the SPC700 in raw files. Profiles have the widths of immediate operands, and `REP` and `SEP` change them in a straight run of code. Its packed module matches `da65` of cc65 and the assembler WLA DX in about 3,300 vectors with every opcode. The optional [`pic` plugin](../plugins/pic/README.md) decodes the baseline, mid-range and enhanced mid-range PIC16 and the PIC18 in raw files, with word addresses. Its packed module matches `gpdasm` of gputils 1.4.0, with the rules of the data sheets that the generator lists, in about 1,700 vectors, and the decoder compiled for the host matches it for every word of each profile. The optional [`msp430` plugin](../plugins/msp430/README.md) decodes the MSP430 and the MSP430X in ELF and raw files, with 20-bit addresses and the extension words in the second profile. Its packed module matches GNU objdump 2.40.50, with the rules that the generator lists, in about 5,900 vectors that MSPDebug 0.22 checks. The optional [`huc6280` plugin](../plugins/huc6280/README.md) decodes the HuC6280 of the PC Engine in raw files, with a 65C02 profile and a data key for each end of a block transfer. Its packed module matches `da65` of cc65 2.19 and the debugger of MAME 0.264 in about 600 vectors with every opcode. The optional [`m68k` plugin](../plugins/m68k/README.md) decodes the 68000 and 68008, 68010, 68020 and 68030 with their FPU and MMU instructions, 68040 and CPU32, in ELF, Mach-O and raw files. Its packed module matches about 17,200 vectors of GNU objdump 2.42, which GNU as, Capstone 5.0.7 and the 68000 disassembler of MAME check; where objdump is wrong, the vectors follow the reference manual. ColdFire is not covered, and there is no text assembly. The optional [`pdp11` plugin](../plugins/pdp11/README.md) decodes the PDP-11 and the K1801VM1 and VM2 in raw files, with octal or hexadecimal numbers and profiles for the DEC instruction sets and for the K1801VM1, VM1G and VM2. Its packed module matches GNU objdump 2.42 and SIMH 3.8.1 in about 4,000 vectors. No tool checks the HALT mode instructions of the K1801. The optional [`avr` plugin](../plugins/avr/README.md) decodes the classic AVR instructions in raw Flash images and ELF files and assembles one instruction at a time ([assembler point](adr/0015-extension-contribution-points.md#assembler), #836), with the ATmega328P as its default profile. Its packed module matches GNU objdump and GNU as 2.26 for AVR in about 570 decoding vectors and 280 assembled instructions, and refuses 70 sources. For ELF files the plugin has no vector table, vector map or F5 Entry. The optional [`xtensa` plugin](../plugins/xtensa/README.md) decodes the Xtensa processors of the ESP8266, ESP32, ESP32-S2 and ESP32-S3 in ESP application images, ELF and raw files, with the options of each chip in its profile. Its packed module matches GNU objdump 2.45 of Espressif's toolchain in about 10,800 vectors, and Capstone 6.0.0a11 agrees on the instructions that it knows. The decoder compiled for the host matches objdump for 65,536 more words of each chip and for each instruction of the table with each of its bits changed but the first four, which give the length. |
| ISA-009 | Implemented | [D], [T], [ACLI]: mode/bitness, instruction byte order, instruction lengths and backend version are reported. A64 instruction byte order stays independent of image data byte order. |
| ISA-010 | Implemented | [D], [T], [ACLI]: Decoded, Data, Unknown, InvalidForMode, InvalidEncoding, Truncated, and Unsupported preserve raw bytes and guarantee progress for nonempty input. InvalidForMode identifies recognized legacy-only opcodes in long mode. InvalidEncoding records measured opcode and prefix rejections in the interactive profile. [LOCK observations](x86-decode-coverage.md#lock-prefixes) cover opcode spans, truncated operands, and legacy display spellings without reference targets. |
| ISA-011 | Implemented | [A], [T], [ACLI]: unknown machines, malformed metadata and unsupported instruction order preserve raw viewing and byte editing. |
| ISA-012 | Implemented | [D], [A], [T], [P], [Decode operand observation]: Decode labels follow direct branches, including the architectural Thumb PC read in narrow `MOV PC, PC`, mapped x86 data operands, and near indirect x86 targets whose source, complete pointer, and destination have checked file mappings in both directions. ELF tests cover virtual and physical aliases, zero-fill overlap, and unchanged cursor and history on failure. [DOS] verifies far immediate and CS-relative near and far pointer targets against relocation records and file backing. Both near offset widths retain the active segment and support slot navigation, destination follow, and viewport return. NE Decode follows immediate and absolute CS-relative indirect far CALL and JMP with a unique, complete non-additive internal fixup into backed 16-bit code. Near CS-relative slots use unchanged offsets or one exact same-segment offset fixup. The complete CS-relative slot is independently navigable in Hex. It restores the origin viewport and revalidates changes to loader metadata. The command catalog opens pointer slots separately in Hex. Near indirect branches work in x86-32 and x86-64 raw mode with an explicit flat virtual base. Decode and F6 check the complete encoded source span against the flat address limit while preserving wrapped next-IP targets for complete instructions. x86 ELF tests cover on-demand REL, RELA, RELR, and ordinary fixed-address pointer slots, runtime bindings, overlapping writes, and edits to dynamic records. PE32 and PE32+ tests distinguish ordinary, bound, and delay IAT slots from local code pointers and cover metadata changes and undo. Tests distinguish the pointer slot and destination and restore the Decode viewport. x86 Mach-O follows checked classic pointer rebases and supported unauthenticated chained rebases after a lazy metadata read. Bindings, incomplete or conflicting records, and partial slots remain unresolved. Tests cover edited pointers and relocation records, distinct slots with the same code target, and viewport return. Return supports ARM/Thumb mode exchange and Hex to Decode. Aligned A32 and Thumb forms of BX PC resolve statically. Direct and literal Thumb destinations check the complete encoded width against backing, mapping boundaries, and the 32-bit address limit. AArch64 branch follow checks the four-byte destination across raw, ELF64 and Mach-O files, including alignment, overlap and partial zero-fill. A32/Thumb-2 literal loads into PC have separate slot and destination navigation for raw profiles and linked ARM ELF32. The complete slot fits within the 32-bit address space. Numbered ARM and Thumb data operands open checked target bytes in Hex in both raw and mapped views. Dynamic cases check R_ARM_RELATIVE and RELR on follow, including both instruction states and ELF data orders, BE8, edit and undo. Tests cover overlap, zero-fill, unaligned state and loader-dependent pointers. ARM PE32 and TE32 literal branches use a unique HIGHLOW relocation or a checked fixed PE pointer. x86 PE and TE validate full-width or unchanged slots and permit a checked x86-32 HIGHLOW on the encoded absolute slot address. The complete mapped Thumb instruction and source write ranges are checked, and PE import slots remain separate. ARM/Thumb stack, computed, exception, and table branches report unavailable runtime state. LE/LX x86-32 follows absolute indirect calls and jumps with a checked local full-width slot fixup into backed code. A separate displacement fixup can supply the slot address. Opening the slot shows the original bytes. A checked self-relative fixup supplies the destination for an exact trailing rel32 operand. Matching cross-page records require contiguous file and virtual backing. Destinations requiring live segment registers or unresolved loader values are unavailable. Direct and statically addressed indirect x86 branches reject a destination marked as Mach-O inline data. The pointer slot remains separately available in Hex. AArch64 ELF branch labels and follow reject marked-data and unverified destinations. A32 ALU writes to PC follow when the encoded operation has a checked static destination, with revision-specific alignment and explicit unresolved diagnostics. [Raw row observation]: in a raw file, a direct x86 branch outside the file shows X, takes no jump key, and displays HIEW's 32-bit destination arithmetic. [Static navigation at `50029506`](evidence/static-reference-acceptance.md#isa-012) passed the ELF Follow, segmented slots and PTY Return checks. |
| ISA-013 | Implemented | [PE/ELF acceptance], [A], [T], [Analysis], [Symbols], [Reference observations]: raw x86 near branches and selected mapped memory and literal operands, including Mach-O import slots, are searchable in bounded steps. Checked Mach-O LC_DATA_IN_CODE spans suppress instruction hits in both scan modes and retain verified ranges when other entries fail. A32, Thumb, and AArch64 direct branches and selected PC-relative operands use the same scan. Thumb PC-relative PLD and PLI expose their encoded address with revision-aware hint behavior. The AArch64 scan includes the register and immediate FEAT_CMPBR forms and rejects their reserved conditions. AArch64 literal PRFM exposes its exact PC-relative memory address and source bytes for all 32 hint values. A32 and T32 literal byte, halfword, signed, and dual-register loads report PC-relative data addresses. Aligned A32 immediate word and byte stores using PC as the base report their exact memory addresses and source bytes. Aligned immediate A32 halfword and dual-register stores also report PC-relative data uses and preserve original source bytes in both storage orders. Shared tests follow exact LDRD source bytes and return to the query origin in both instruction byte orders. Mixed ARM ELF tests cover automatic mode changes, marked data, and bounded continuation. The Code return key restores proven Thumb IT conditions while cycling through aligned F6 hits. Bytewise scans do not establish IT state. Editing or undoing retires the saved states. Thumb Decode queries match relocated state-bearing pointers only for complete, file-backed target instructions and retain the original record and word. Hex searches keep exact numeric addresses. PE/TE full-width base relocations and linked ELF RELATIVE and RELR sections yield exact Hex source bytes and physical record provenance. On-demand ELF PT_DYNAMIC RELATIVE/RELR and Mach-O classic and supported chained rebases preserve the file slot and loader record. Authenticated local arm64e chained rebases match checked preferred file targets and preserve the encoded fixup bytes in the Hex result. ELF loader writes suppress reference candidates that overlap even a single byte, including non-pointer writes and writes that cross file backing. Unknown write widths and unreadable tables report incomplete coverage while proven independent results remain available. Mach-O pointer rebases cannot publish a destination when a dyld bind or indirect import symbol claims the same bytes. Tests cover sectionless ELF, sparse fat Mach-O, dyld metadata reloaded across member switches, explicit addends, cancel/restart, repeat and return, incomplete metadata, and conflicting binds. DOS MZ scans the current 16-bit code segment for near branches, far immediates, and absolute CS-relative near and far indirect calls and jumps. It checks stable near offsets and relocated far selectors. A query to either the backed pointer slot or the resolved destination finds the referring instruction. Explicit DOS COM scans its backed program bytes and finds absolute CS-relative near destinations and complete near and far slots. NE matches near branches by segment-table ordinal and 16-bit offset, and finds checked far immediate branches and CS-relative near and far pointer operands. Internal far pointers and same-segment offset fixups preserve distinct relocation source records. Shared tests cover instruction, slot, and destination navigation and revalidation on edit and undo. Bounded result pages report reference kind and exact source bytes in the native editor, browser, and replay output. Raw pointer candidates are opt-in. Raw scans bound instruction and pointer sources by the representable 64-bit address range. Explicit-base x86-32 and x86-64 slot references use complete spans and preserve the Alt+F9 scan step, hit and return state. Code and data hits with distinct starts survive overlap and page boundaries, including branches that start within an earlier relocation hit. The browser uses the shared F6 search and Ctrl+F6 continuation in Hex and Decode. Both the native terminal and browser report loader preparation bytes before showing the advancing scan offset. Cell and browser session tests verify visible progress and cancellation. The [native PTY recording](evidence/reference-metadata-progress.cast) captures the F6 counter and cancellation at 80×25. Terminal, browser, and JSON report shared candidate-start assumptions. Mixed ARM/Thumb ELF queries show the applicable profiles and symbol bounds for the chosen range, with data-only scopes distinguished from code sources. Regressions cover both strides, selections inside an existing marked range, and explicit profile overrides. Damaged and oversized ARM ELF mapping tables report incomplete coverage, suppress instructions outside verified spans, and preserve independent backed relocations. Native and browser replays distinguish the failure from a complete scan with an explicit profile. ELF fixtures cover contiguous x86 and AArch64 candidates across adjacent mappings, rejected physical and virtual aliases, and Thumb IT continuity. A32, Thumb, and AArch64 branches share Decode's complete destination checks. Mapped x86 near call/jump slots and ARM/Thumb literal branches require whole backed pointers. Raw ARM and Thumb use the same checked 32-bit literal slot span for F6 and Decode navigation. Searches by resolved code destination use the same static pointer checks as branch follow. ELF F6 and list scans now share one budgeted DT_REL, DT_RELA, DT_JMPREL, and DT_RELR preparation phase. Partial reads can be canceled and restarted, and checked data slots and the per-image branch index are published together after relocation conflict checks. Each step probes at most 256 indirect candidates and preserves code and data hit order across yields. The adjacent ordinary PC-relative operands remain searchable. Mach-O preparation yields while reading load commands, classic dyld streams, stored or chained pointer words, indirect symbol indices, nlist records, and symbol names. It limits record work and clears unfinished state on cancellation. A malformed chained segment discards its partial pointers, and unreadable indirect symbols reject the affected inventory. PE and TE base writes are compared in the RVA domain to suppress conflicting pointer hits. A damaged TE relocation table retains independent image mappings and debug records. A checked Thumb code query preserves the state-bearing bytes and relocation record. PE IAT slots are excluded from preferred-pointer references. F6 and reference-list preparation share a resumable read of the ordinary and delayed import tables, including legacy PE32 delay imports. Partial slot inventories are discarded on cancellation. LE/LX F6 shares the checked slot and destination logic with Follow. Complete local 32-bit offset and self-relative fixups and stored chain links keep separate Hex source bytes and record provenance. A matching cross-page pair yields one hit with the origin record. Disagreeing pairs and partial writes suppress affected instruction hits. Version 4 NetWare F6 finds unchanged near branches and checked host code-base fixups from code or initialized data. Loader writes suppress affected branch targets in both Follow and F6. Runtime loader symbol resolution and whole-program inference are outside the static scan. Mach-O x86 scans exclude branch hits to verified inline data and retain checked PC-relative data and pointer-slot hits. Tests cover a linked image, a relocatable object, an annotation edit and undo. Both AArch64 ELF scan strides exclude $d data as instructions, retain independent relocations, and report incomplete mapping coverage. [A32 literal preload](arm-revision-coverage.md#a32-preload) has checked PC-relative Decode and F6 results with LE, BE32, and BE8 replay, a virtual-only destination, and exact stored source bytes. The Mach-O chained rebase scan retains checked local slots when a neighboring bind has an unreadable name. The encoded bind still participates in conflict checks. ARM64 format 14 uses the selected segment to check preferred reference targets, including authenticated slots, and rejects aliasing across a segment boundary. Legacy ARM64e threaded bind streams provide independently checked local rebases to the same budgeted search, including selected fat64 members above 4 GiB. [Static navigation at `50029506`](evidence/static-reference-acceptance.md#isa-013) passed the six-profile selection, Mach-O member changes and terminal cancellation checks. |
| ISA-014 | Implemented | [A], [T]: current logical bytes drive re-decoding after edits and undo. Generation and profile changes invalidate active, ready, and repeat reference state and result pages, including when a previous profile is restored. Profile changes and resynchronization clear saved viewport labels. Explicit architecture, revision, instruction byte order, and raw mapping changes invalidate branch, operand, and F6 return positions in both history paths. Goto and byte search retain their own origins. The reference-list query position stays available under the new interpretation. |
| ISA-015 | Implemented | [A], [T], [P], [Web test], [Commands]: Code-view / resynchronizes at the selected byte. Up retraces known boundaries and uses [bounded forward decoding](reference/hiew-8.63.md#scrolling-up-in-x86-decode) when it needs another x86 viewport row. The byte or alignment fallback remains available outside that case. |

### NVIDIA SASS in Decode

For ISA-009 through ISA-014 the optional [SASS HXE](../plugins/sass/README.md)
adds a manually selected `sm_90` subset beyond HIEW 8.63. Its 16-byte rows
use normal Decode navigation in the terminal and browser. For an ELF image,
the host checks the header, marker and current section before sending bytes.
An edit invalidates cached instructions and targets. Unknown slots remain
visible as bytes. The [evidence](evidence/sm90-listing.md) covers generated
objects only. Other GPU profiles, general relocation resolution and assembly
remain outside this decoder.

### ISA-002 x86 extensions

The [frozen inventory](x86-decode-coverage.md) covers the families and
modes required by [#211](https://github.com/stokaro/hiewbie/issues/211).
The [family matrix](evidence/x86-8.63-family-matrix.md) for
[#681](https://github.com/stokaro/hiewbie/issues/681) records Decode and
interactive assembly separately, including rejected forms. The baseline
leaves newer extensions outside the specified families unqualified.

#### Decode fixtures and edited bytes

The [instruction tests][D] and [x86 Decode coverage] report cover 58 portable
corpus rows, 31 additional 16-bit rows and 181 additional 32/64-bit rows.
They exercise scalar, system, x87 and vector instructions with iced-x86
1.23.0. Interactive Decode reproduces the observed legacy, VEX, XOP and
EVEX boundaries.

Native and WASM replay verify byte spans and diagnostics. Native tests and Node
WASM replay check the same portable corpus, legacy-only diagnostics, and
architectural branch widths. Shared native and WASM conformance covers x86 row
and target invalidation after edits, Undo, changes to raw base and bitness, and
explicit resynchronization.

The [Raw row observation] includes 165 Windows rows of whole 80×25 raw-file
screens. They check returns, F1, undecodable VEX rows, ENTER comments, and
memory sizes in every operand. The same screen checks apply to the group
corpus.

#### Scalar operands and legacy selectors

464 licensed Windows rows verify ModR/M group boundaries and LOCK priority
across x86-16/32/64, with a matching aligned F6 regression. The scalar shift
and rotate corpus checks 504 additional rows across all three modes, including
the SAL selector, memory sizes, and explicit segment names. 623 licensed rows
verify the segment that a prefix gives to a memory operand. 234 licensed
Windows rows verify scalar immediate cells and annotations in the three x86
views.

2,022 licensed Windows x87 rows cover register selectors, representative memory
operands, and WAIT boundaries in 16/32/64-bit views. 990 licensed Windows rows
cover every 3DNow! selector in all three modes, memory and prefix boundaries,
and the full-width reserved-selector diagnostic. Aligned F6 skips the entire
rejected row.

The HIEW prefetch and long NOP matrix checks a single r/m operand, register and
LOCK rejection boundaries, and aligned F6 navigation.

#### System instructions and register transfers

672 licensed Windows rows cover the 0F 01 and 0F AE register selectors,
displaced memory operands, and selected prefixes in all three modes. An aligned
F6 regression verifies the first unconsumed byte after a rejected system row.
The transaction corpus checks 120 Windows reference rows and portable XBEGIN
abort targets across x86 modes.

777 licensed Windows rows cover the Group 9 selector matrix, prefix order, and
operands. Aligned F6 verifies the Group 9 rejection span and checked
RIP-relative references.

The special-register transfer corpus checks 441 licensed Windows rows for
control, debug, and historical test registers, including exact LOCK and
reserved-opcode boundaries. Shared Decode and F6 checks preserve the next
instruction in all three modes. The translation invalidation corpus checks 198
Windows Decode rows for INVEPT, INVVPID, and INVPCID, including the prefix and
exact recovery boundaries used by aligned F6.

#### Shared opcodes and prefix checks

The SHA corpus checks 396 Windows reference rows for all seven Intel SHA
opcodes and adjacent selectors. Portable Decode accepts the complete unprefixed
SHA forms. 336 licensed Windows rows cover SSE4.2 string-compare operands and
invalid prefix boundaries.

537 rows cover BMI1 and BMI2, TZCNT, LZCNT, POPCNT, and their rejected prefix
boundaries. 519 Windows rows qualify XOP and POP boundaries, ADCX/ADOX and
neighboring encodings, FSGSBASE and PKU, and their REX and legacy-prefix
controls. The 230-row CRC32 and MOVBE corpus covers shared-opcode rejection
boundaries, memory operands, and long-mode MOVBE display, with a portable
RIP-relative and aligned F6 control.

381 licensed Windows rows cover the shared SSE4a and VMX opcodes, including
prefix precedence, EXTRQ operands, and immediate cells. Shared tests check
portable INSERTQ, RIP-relative VMREAD, and the EXTRQ boundary in aligned and
bytewise F6.

#### Vector predicates, lanes and arithmetic

The SSE and AVX predicate corpus covers all named compare predicates, reserved
high bits, and PCLMUL selector spelling with a RIP-relative F6 regression. The
AVX lane-control corpus checks 477 paired Windows rows across x86-16/32/64,
including VEX rejection boundaries and VEXTRACTF128 width-bit handling. The AVX
move and conversion corpus checks another 735 licensed Windows rows, with
native memory-operand styling and aligned F6 coverage for rejected moves and
register mask extraction.

The arithmetic and AES corpus checks another 1,176 licensed Windows rows for
VEX prefix boundaries, packed integer display spellings, and aligned F6. The
SSE and VEX lane operand corpus checks 786 licensed Windows rows for insert,
extract, blend, prefix diagnostics, and aligned F6 through the older PEXTRW
encoding. The FMA3 corpus covers all 60 mnemonics and the observed rejection
boundary for invalid VEX mandatory prefixes and six adjacent opcode selectors,
with an aligned F6 regression.

#### Packed shifts and SSE controls

618 licensed Windows rows cover MMX, SSE2, and AVX packed shifts, their
rejection boundaries, and displayed operands. An aligned F6 regression covers
the first unconsumed byte after a rejected YMM shift.

963 Windows rows cover the legacy SSSE3 packed and SSE4.1 immediate selectors,
prefix rejection, and operand display. Aligned F6 verifies the first unconsumed
byte after a rejected ROUNDPS in all three modes. 1,296 licensed Windows rows
cover the legacy SSE4.1 register map, PCMPGTQ, AES-NI and PCLMULQDQ, with
shared tests for prefix boundaries, MOVNTDQA operands, and aligned F6.

#### VEX boundaries and AVX memory operations

514 rows verify AVX operands, VEX and system boundaries, and neighboring legacy
forms. The F6 regression covers VEX opcode and CLWB ModR/M rejection
boundaries.

The 393-row AVX control corpus covers vector zeroing, both MXCSR memory
operations, rejected VEX fields and group selectors, and aligned and bytewise
F6. The 489-row AVX memory corpus covers broadcast and masked transfers, VEX
field priority, and exact aligned F6 boundaries and RIP-relative data
references.

#### Interactive assembly in all three modes

[Assembly] supports baseline VEX AVX text input in 32- and 64-bit modes. The
[H20 comparison](evidence/x86-8.63-family-matrix.md) also covers 16-bit VEX
assembly. Decode preserves the legacy C4 and C5 Decode boundaries.

The [macOS ARM64 replay](evidence/requirement-replay.md#isa) at
[`8026a710`](https://github.com/stokaro/hiewbie/commit/8026a7105601316471c00008841a01293283a4ad)
passed the following checks.

- [`decode_avx_arithmetic_rows_match_observed_instruction_cells`](../crates/hiewbie/src/terminal/tests.rs)
  compared the displayed instructions with the
  [Windows 8.63 arithmetic fixture](../tests/fixtures/x86-avx-arithmetic-hiew-8.63.tsv).
- [`h20_x86_family_text_examples`](../crates/hiewbie-core/src/assembly/tests.rs)
  checked emitted bytes by family and mode.
- [`h20_x86_aliases_and_vex_patch_exactly_one_selected_span`](../crates/hiewbie/src/terminal/assembly_tests.rs)
  checked the bytes, cursor and Undo, including the 67h prefix in
  [H20-02](ux-deviations.md#h20-02).

## ASM

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| ASM-001 | Implemented | [Assembly], [ARM Assembly] and [AArch64 Assembly] supply bounded x86, ARM, Thumb and A64 input through F2/Enter in Decode edit. The [H20 matrix](evidence/x86-8.63-family-matrix.md) checks aliases, literal order, syntax and exact bytes with the [accepted H20 decisions](ux-deviations.md#h20-x86-assembly). |
| ASM-002 | Implemented | [Assembly] and [AArch64 Assembly] encode at the actual PC. [Review cases] passed in all three x86 modes and both A64 ELF data orders. Tested at `98737ece`. |
| ASM-003 | Implemented | [Patch preview] and [Assembly UI] passed immediate Enter and explicit Ctrl+P review of ISA, PC, span and bytes before confirmation. [Review cases] include variant, cancel, widening, replay and Undo. Tested at `98737ece`. |
| ASM-004 | Implemented | [Patch preview] and [Assembly UI] ask before a larger candidate overwrites the bytes after the instruction ([H20-03](ux-deviations.md#h20-03)) and reject one that ends after its mapped span. An instruction that is longer than the rest of the file adds its bytes in one step of Undo, and a device refuses it ([H20-04](ux-deviations.md#h20-04)). Enter on the unchanged text keeps the stored bytes ([H20-06](ux-deviations.md#h20-06)). A refused question or patch preserves bytes and undo state. |
| ASM-005 | Implemented | [Review cases] passed explicit x86 and aligned A64 NOP padding with and without a mark. [Block fill observation] and [Assembly UI] cover Alt+F2 and nested input. Tested at `98737ece`. |
| ASM-006 | Implemented | [Patch preview] passed malformed, ambiguous, unresolved, wrong-mode, width, alignment and range refusals. [Review cases] preserve the mark, cursor, bytes, generation, dirty state and both histories. Tested at `98737ece`. |
| ASM-007 | Implemented | [Assembly], [ARM Assembly] and [AArch64 Assembly]: published mode, syntax, labels and implemented families. x86 accepts grouped HIEW memory operands, default widths for memory NOP and near indirect branches, x86-16/32/64 FMA3 and VEX.128 AES and carry-less multiply, and OEM glyph annotations in comments. Applicable VEX forms expose both prefix lengths and the ignored W bit alternatives. Base-relative ModR/M operands offer longer displacement widths through the encoding chooser, including for VEX forms. A mapped PE regression verifies an exact same-span patch, one undo step, and redo. Native and browser Decode edit seed from the same assembly source. VEX input retains the encoded operand roles, predicate immediates, and encoded mask-destination width. Masked-store tests verify unchanged bytes and Undo state when the prefill is confirmed. The Code chooser can preserve a stored length-ignored VEX bit when the unchanged prefill encodes an exact match in the other bits. Text assembly defaults and search keep canonical length bits. Text input accepts the eight SSE and 32 AVX comparison aliases for PS, PD, SS, and SD. Search coverage verifies that a quiet comparison skips its signaling counterpart. AArch64 includes carry, conditional select and compare, bitfield forms, Armv8-A exclusive and ordered transfers, wait/event instructions, sign-extending, unprivileged, and non-temporal transfers, single-register SIMD&FP B/H loads and stores, and address-based prefetch. It also assembles extended ADD/SUB, long and high multiply, shifted logical aliases, unary bit operations, and the documented CRC and CSSC forms. Scalar H/S/D assembly includes fused arithmetic, rounding, comparison, conditional select, precision conversion, and register and immediate FMOV. Integer/FP conversions cover general registers, scalar SIMD&FP, fixed-point scales, and the documented FEAT_FPRCVT forms. Bitwise FMOV includes general registers and the upper D lane. System assembly shares the pinned SYS and TLBIP alias tables with Decode and covers numeric selectors, paired transfers, PSTATE and hints. Atomic assembly covers FEAT_LSE, the three quadword FEAT_LSE128 operations, and FEAT_LSUI unprivileged atomic and exclusive forms. Advanced SIMD covers lane and register transfers, vector bitwise operations, and selected extraction, table-lookup, permutation, and reverse forms. Its integer forms include matching-width arithmetic, comparisons, register shifts, pairwise widening, and reductions across lanes. Widening and narrowing include low and high halves, saturation, polynomial multiply, and immediate shift limits. SIMD structure memory covers full registers, individual lanes, and replicate loads, with exact immediate or register post-index forms. Floating-point Advanced SIMD covers FP16/FP32/FP64 matching-width arithmetic, comparisons, rounding, reductions, selected scalar SIMD forms, and vector FMOV immediates. SIMD conversions cover FP16/FP32/FP64 precision changes, matching-width integer and fixed-point conversion with checked scales, BF16, and the Advanced SIMD FP8 widening and narrowing forms. The integer modified-immediate class includes the MOVI byte masks and shifted MOVI, MVNI, BIC, and ORR. Indexed arithmetic covers the committed integer, FP, BF16, and FP8 families with checked lane/register limits. Crypto assembly covers Advanced SIMD AES, SHA-1/256/512/3, SM3 and SM4, and the SVE AES, AES2, SM4 and polynomial forms. SIMD and SVE matrix operations use checked layouts, and SVE2 bitwise and narrowing forms check destructive operands, rotation counts and element widths. URECPE and URSQRTE use matching 2S or 4S registers. LLVM fixtures check those opcode words. Encoder tests reject register and addressing constraints before any patch. The [H20 syntax comparison](evidence/x86-8.63-family-matrix.md) records the accepted F4 order and address-size override. |
| ASM-008 | Implemented | [Review cases] passed 20 raw and mapped cases against independent Clang bytes in native and Wasm replay. [Patch preview] checks signed limits and adjacent errors. Tested at `98737ece`. |

For ASM-001, [Assembly UI] checks first-character replacement, clearing
the initial instruction with [Del](ux-deviations.md#h20-08), editing after
caret movement and starting the next instruction.

For ASM-001, ASM-008, and FMT-002, DOS MZ Decode assembles in the active
16-bit code segment and elsewhere in the stored program. It checks the
entire overwrite and preserves existing relocation records. Inside the
active CS it checks segment bounds. Elsewhere it checks the full linear
distance of a near branch. The
[DOS assembly tests](../crates/hiewbie-core/src/formats/dos_tests.rs)
cover ordinary instructions, wrapped near branches, replacing relocated
far calls and jumps, explicit padding over a loader word, Undo and Redo.

For the browser subsets of ISA-012 and ISA-013, packaged Chromium uses Ctrl+B to keep checked branch destinations and pointer slots distinct. Shift+F6 supplies explicit scope, stride, and raw-candidate policy, preserves exact source bytes, and restores query and result-list state after navigation.

## FMT

For FMT-004 the [ELF header checks](elf-structures.md#header-and-section-interpretation)
preserve unusual versions and diagnose nonstandard program and section
strides. The [parser matrix](../crates/hiewbie-core/src/formats/tests.rs)
covers both classes and byte orders. Native tests check the
[stored versions](../crates/hiewbie/src/terminal/elf_header_tests.rs),
[alerts and status](../crates/hiewbie/src/terminal/open_alert_tests.rs)
and [reversible repairs](../crates/hiewbie/src/terminal/header_list_tests.rs)
for [#998](https://github.com/stokaro/hiewbie/issues/998) and
[#1071](https://github.com/stokaro/hiewbie/issues/1071).

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| FMT-001 | Implemented | [A], [T], [ACLI], [Structures CLI]: raw viewing and editing retain the observed HIEW default for headerless COM fixtures. Explicit DOS COM maps stored bytes at 0100h with checked segment bounds, entry, region, direct near branches and absolute CS-relative near pointers. A complete far slot is inspectable in Hex. F6 distinguishes slot and destination matches. The [registered Windows observation](evidence/hiew-8.63-windows-com.json) covers default mode and Base. |
| FMT-002 | Implemented | [DOS], [DOS replay], [Structures CLI], [Structured header editing]: bounded MZ/ZM header and relocation records, checked segment addressing and initial-CS x86-16 entry/near navigation, overlay jumps, PE/NE/LE/LX dispatch with a reserved DOS recovery budget, and raw fallback. The [paired MZ panel](evidence/hiew-8.63-windows-dos-mz.json) covers the standard DOS summary and Hex jumps. F11/F12 browse contiguous overlay headers without moving the document cursor. F3 stages exact root or overlay numeric fields as one revision-bound edit; F4/F5/F10 and the overlay target refresh from the changed bytes. Padding, malformed headers, invalid signatures, and truncated overlays retain raw access. Relocation application and runtime segment recovery remain outside scope. [Generated H21 fixtures and native replay at 2a4d4f8c](evidence/legacy-header-workflows.md) passed. MZ and ZM enter at 74h and return to 10h. Root and overlay field saves preserve unrelated bytes. |
| FMT-003 | Implemented | [PE/ELF acceptance], [F], [S], [SN], [SCLI], [P]: PE32/PE32+ headers, [paired PE summary timestamps and section metadata](evidence/hiew-8.63-windows-pe-summary.json), [paired PE summary panel, Overlay row, subsystem names, OldHdr and first-row header jumps](evidence/hiew-8.63-windows-pe-panels.json), mappings, ordinary and delay name/ordinal imports, separate F7/F8 DLL pickers with descriptor-scoped filtering and raw descriptor navigation, [paired F3/F4/F5 import sorting, combined F9/F10 masks, and F11 checked import-slot references](evidence/hiew-8.63-windows-pe-import-sort.json), and [bounded x86 F12 RefAny for local import calls and jumps](evidence/hiew-8.63-windows-pe-refany.json). [PE Imports Enter follows the first checked reference, J opens the slot, and R opens the storage record](evidence/hiew-8.63-windows-pe-import-enter.json). The symbol reader covers bound DLL and forwarder records, COFF symbols and export aliases with checked provenance, F9 export sorting and stored-name or forwarder masks; [PE directories], [PE replay]: typed resource trees, F12 sorting and exact resource Store, base relocations, certificates, debug descriptors with external RSDS/NB10 references, TLS metadata and F11 first callback, AMD64/AArch64 runtime functions, and a versioned Load Configuration prefix with bounded SafeSEH and CFG table records. An overstated directory count retains complete descriptors, independent section mappings and COFF symbols. A damaged section retains its stored Object table row and exact header fields. Its overlapping mappings are withheld while independent sections and entry points remain available. Unknown descriptors that exceed the inspection budget retain an exact raw range. Embedded COFF auxiliary entries have individual raw spans under their primary symbol. Documented layouts expose their stored fields. Unknown layouts retain raw access, and an overrun retains the last owner's checked definition and stored auxiliary spans through the end of the declared table. F10 exposes stored addresses and sizes and follows checked payloads in Hex, including Security file offsets. A size-zero GlobalPtr with a unique file mapping is a checked position without a payload. [H21 GlobalPtr observations](reference/hiew-8.63.md#paired-pe-directory-import-export-and-resource-tables) record both PE classes and the refusal for virtual zero-fill. F9 opens a file-backed forwarder string in Hex and keeps the export table entry separately accessible. Full PDB loading and later metadata workflows are outside this baseline. [#667](https://github.com/stokaro/hiewbie/issues/667) tracks broader presentation differences. [Paired PE table evidence](evidence/hiew-8.63-windows-pe-workflows.json) records historical F10, F7, F9 and F12 differences superseded by the loader and navigation checks. The [RT_STRING list](format-records.md#pe32-and-pe32) and shared structure records cover checked PE string IDs, language IDs, and UTF-16 spans. [Paired Windows list and filter evidence](evidence/hiew-8.63-windows-pe-resource-strings.json) covers the 80×25 and 100×35 windows, with UTF-16 wildcard and cancellation coverage for [#164](https://github.com/stokaro/hiewbie/issues/164). The size-versioned Load Configuration records follow the Windows SDK field layout through `UmaFunctionPointers` and preserve checked storage, long-jump and EH continuation records, and exact raw tails. Malformed export forwarder strings retain the address-table row and leave independently backed symbols available. Malformed ordinary imports retain checked DLL records without pointer targets, and a damaged declared extent leaves the checked descriptor prefix available. Native and WASM replay cover both PE classes and checked record navigation. [PE32/PE32+ section cells, directory refusals, import references, forwarders and resources](evidence/header-navigation-acceptance.md) passed on `94dfa297` with generated images, native tests, PTY replay, portable Wasm and packaged Chromium. |
| FMT-004 | Implemented | [PE/ELF acceptance], [F], [S], [Symbols], [ELF records], [ELF parser], [ELF navigation], [ELF CLI], [ELF replay]: ELF32/64 extended counts/indices, program/section records, section-backed symbols, REL/RELA scalar relocations and RELR in both byte orders. AArch64 ELF64 checks 16 instruction relocation types and their exact four-byte places, including PC-relative branches, scaled low-12 transfers, and GOT page and load relocations. REL uses signed immediate fields and respects the instruction scale, including the unscaled ADRP addend. ELF32 AArch64 ILP32 checks 15 static instruction relocations using P32 type numbers and keeps the ELF32 record and symbol widths. Raw relocation, symbol-record and affected-byte targets are distinct; ET_REL and mapped images use their own address domains. Invalid optional section geometry and names expose raw descriptor records without discarding independent program mappings or loader-backed symbols. [Compressed ELF tests] cover bounded zlib/zstd/GNU decoding, logical metadata and relocation reads, cancellation, raw provenance and stale generations. Native executable and symbol preparation checks cancellation across section names, relocations, symbol records, string tables, and extended section indices; a deliberately paused read proves late cancellation cannot publish. Stale edit, Undo, file, selected-member, or interpretation results are rejected while cursor, selection, pending bytes, and history remain intact. The [compressed ELF cancellation replay][ELF metadata cancellation replay] cancels a first inspection and a symbol inspection that take long enough to show their window, repeats both, checks a compressed file through headless structures and symbols, and preserves bytes and modification time. [ELF loader] and [Symbol CLI] cover sectionless symbols, dependency order, version details and checked relocation slots from PT_DYNAMIC, including the four-byte AArch64 ELF32 GLOB_DAT and JUMP_SLOT forms in either data byte order ([#63](https://github.com/stokaro/hiewbie/issues/63)). Runtime binding and unqualified relocations remain unresolved. Two symbols that claim one ELF import slot keep their source records and have no navigation target. The [paired header replay][Header replay] matches HIEW 8.63 titles, entry destinations, Esc nesting, and opening the section list on the cursor's section. The ELF header has HIEW's F4 PrgTbl, F6 SecTbl with GoLink/GoInfo, F7 Librar and F8 SymTbl, and the replay matches their frames, rows, selection and destinations ([#388](https://github.com/stokaro/hiewbie/issues/388), [#391](https://github.com/stokaro/hiewbie/issues/391)). SymTbl lists every stored `SHT_SYMTAB`/`SHT_DYNSYM` entry. The header window draws HIEW's cells at 80×25 and 100×35, with the tables over it ([ELF header capture](evidence/hiew-8.63-windows-elf-header.json), [#957](https://github.com/stokaro/hiewbie/issues/957)); hiewbie also opens other machines and big-endian files ([ELF-01](ux-deviations.md#elf-01), [ELF-02](ux-deviations.md#elf-02), approved). [ELF32/64 entry and return in both byte orders, record and target offsets](evidence/header-navigation-acceptance.md) passed on `94dfa297` with generated images, native tests, PTY replay, portable Wasm and packaged Chromium. |
| FMT-005 | Implemented | [Mach-O], [Records], [S], [Symbols], [Structures CLI]: every bounded load command has raw bytes/status; LC_DATA_IN_CODE exposes linked and object inline data ranges, exact table entries, malformed records, and selected member offsets; sections/flags, LC_MAIN/LC_UNIXTHREAD for baseline ISAs, SG_HIGHVM, object/scattered/pair relocations and references in both byte orders. LC_DYSYMTAB exposes 32/64-bit module rows, table-of-contents symbol/module links, and external-reference indices and flags in both byte orders while retaining the six raw table spans. Module rows keep checked name, symbol/reference/relocation ranges, init/term fields, and Objective-C metadata. Invalid links remain local diagnostics and preserve independent entries. Inline path and dependency commands, UUID and version commands expose readable details, exact source and payload spans, and checked numeric fields. Generated 32/64-bit and both-endian cases retain raw malformed records. Headless output verifies global offsets in a selected member. Export tries, classic binding/rebasing, indirect symbols, and selected plain/authenticated chained fixups retain loader provenance and checked file targets. Legacy ARM64e threaded bind streams expose separate ordinal-table opcodes and checked format 1 slot records. Symbols can label chained imports from a bounded complete zlib stream while keeping the pool, table records, and slots at their physical offsets. F6 does not inflate the name pool. The pinned Apple loader rejects the zlib marker. Formats 5, 7, and 10 expose checked four-byte-stride firmware and ARM64e chains, including F6 and fat64 record provenance. Cache formats 4, 8, 11, and 13 expose checked stored slots, cache offsets, and applicable level, tag, or authentication fields. Their destinations require an external cache base. Firmware __TEXT,__chain_starts decodes formats 5, 6, and 7 with separate __TEXT-relative file and virtual starts and bounded non-page-based chains. No relocation application. Malformed linked section extents and inconsistent section table counts retain raw metadata and leave validated segment mappings and the entry available. References only resolve section ordinals that remain checked. Malformed Mach-O object sections and section counts retain raw records and independent checked backing. Object mappings with conflicting unavailable ranges are omitted. Opaque chained name pools retain their stored extent, checked import records and bind slots by index, and independent local rebases. Overlong names report a coverage note. ARM64 chained format 14 preserves the encoded segment and offset, exact eight-byte slots, authentication fields, and raw records for virtual-only destinations. Malformed chained imports retain their raw table records and stored bind slots while preserving adjacent valid imports and checked local Follow and F6 targets. The [paired header replay][Header replay] matches HIEW 8.63 titles and `LC_MAIN`/`LC_UNIXTHREAD` destinations, which open in Decode; HIEW ignores `SG_HIGHVM`. The header has HIEW's F2 Flags, F4 GoHdr, F6 SecTbl, F7 SymTbl, F10 LdCmd and F11 SegTbl with the section and segment flag views, and the replay matches the table frames, rows and destinations ([#388](https://github.com/stokaro/hiewbie/issues/388), [#391](https://github.com/stokaro/hiewbie/issues/391)). SymTbl lists every stored `nlist` entry. The header window, F2 Flags and F10 LdCmd draw HIEW's cells at 80×25 and 100×35 ([Mach-O header capture](evidence/hiew-8.63-windows-macho-header.json), [#957](https://github.com/stokaro/hiewbie/issues/957)); hiewbie also opens Mach-O files for other CPUs ([MACHO-01](ux-deviations.md#macho-01), approved). [Mach-O 32/64 entry and return, SG_HIGHVM and member-relative record offsets](evidence/header-navigation-acceptance.md) passed on `94dfa297` with generated images, native tests, PTY replay, portable Wasm and packaged Chromium. |
| FMT-006 | Implemented | [F], [A], [T], [ACLI]: fat32/fat64 descriptors, explicit selection and global mapping. Automatic selection uses the first inspectable thin member in directory order on every host and reports malformed or unsupported members it skips. Mappings stay within the selected member. The raw container directory, gaps, and tail remain navigable in the file domain. In the [paired header replay][Header replay], HIEW 8.63 asks for a member before its first screen, rejects the AArch64 member, and cannot change members afterward; hiewbie changes members from S slices and keeps file-global offsets. |
| FMT-007 | Implemented | [NE], [NE replay], [Structures CLI]: NE header and segments, segment:offset navigation, and file-backed entry and near branches. Conventional Win16 and OS/2 entry bundles, resident/nonresident names, module references, resource records, and bounded stored-segment relocation tables and chains. Iterated Win16 and OS/2 segments have a bounded read-only logical view, with exact expanded fixup sites and separate packed provenance. Native NE has the two-column F8 summary, nested F6 segment table, F2 flags, F7 imported modules, F8 DOS stub header, and F9 named exports with checked Decode navigation. [LE/LX records](format-records.md#linear-executables-le-and-lx) cover object and page mappings, checked entry bundles, names, imports, resources, and bounded fixup tables and chains. A bad page descriptor remains inspectable and leaves other checked pages available. Unavailable final LE/LX page descriptors leave the following object addresses unmapped. Source-undefined LE kinds 4 and 5 and the reserved LX kind 4 retain distinct raw descriptors without invented targets. Iterated LE pages have a bounded read-only view for checked explicit maps and physical slots, with separate packed file spans. Packed LX pages have a bounded EXEPACK:1, EXEPACK:2, and OS/4 SixPack logical view with separate raw provenance and checked source and target navigation for internal fixup chains. Checked cross-page LE/LX resource and fixup ranges preserve per-page stored, packed, and zero-fill provenance in the native and CLI views. Native LE/LX have the F8 summary, F2 Flags, nested F6 object table, F7 imported modules, F8 OldHdr with checked DOS stub navigation, and F9 Export with sort, filter, checked targets, exact entry-record navigation, and named Decode rows for uniquely mapped exports. [Paired LE/LX observations](evidence/hiew-8.63-windows-linear-headers.json) cover export sorting, filter cancellation and clearing, and exact entry-record navigation after refusal. Original EntDDB leaves the summary unchanged on measured linker-produced VxDs. The Win16 ASCII A0 self-loader table preserves exact pointer slots. The native F10 SelfLd panel follows checked chained targets for Start, ReLoad and Exit, with [paired Windows evidence](evidence/hiew-8.63-windows-ne-headers.json). Compact early NE headers retain checked flag sources and independent entry, module, and segment records without reading absent fields from padding or an adjacent segment descriptor. Short layouts without an alignment field use 512-byte sectors. Exact save coverage preserves padding and loader records while common header and segment bytes change. An unreadable module name keeps its raw ordinal record while later imports, their fixups, and qualified Windows resources remain inspectable. Six documented Win16 floating-point OS fixup subtypes expose checked source records and have runtime-supplied destinations. [Generated H21 fixtures and native replay at 2a4d4f8c](evidence/legacy-header-workflows.md) passed. Win16 and OS/2 NE reach 204h, LE and LX reach 1410h. SegRaw and iterated entry now keep both returns. Alternate period entry encodings, unknown OS fixups and private loader algorithms have no qualified mapping. The owner approved the [H21 decisions](ux-deviations.md#h21-header-comparisons) on 2026-12-18 in [#667](https://github.com/stokaro/hiewbie/issues/667), including the 512-byte default for short LINK 3 headers in H21-02. |
| FMT-008 | Implemented | [TE], [Records], [Structure commands], [Structures UI], [Structures CLI], [Structures replay]: one 40-byte TE/TE64 header with explicit machine-based widths, stripped-prefix translation, entry/sections, bounded relocation/debug records, raw fallback and exact patch/save/reopen. Unknown types/machines stay explicit. TE naming is specification-based. The [paired header replay][Header replay] shows that HIEW 8.63 recognizes only i386 TE and reads other machines as DOS MZ fields; titles, entry, section destinations, cursor-section selection, and Esc nesting match where HIEW offers the action. Since [#957](https://github.com/stokaro/hiewbie/issues/957) the TE header window, F6 ObjTbl and its F2 flag view match HIEW's cells at 80×25 and 100×35 ([TE evidence](evidence/hiew-8.63-windows-te-header.json)); hiewbie also opens TE images for other machines ([TE-01](ux-deviations.md#te-01), [TE-02](ux-deviations.md#te-02), approved) and names AA64h `ARM64` there and in the PE summary ([H21-19](ux-deviations.md#h21-19), approved). |
| FMT-009 | Implemented | [NetWare], [NetWare replay], [NetWare records](format-records.md#netwarex86-nlm-lan-and-dsk), [Structured header editing]: version 4 x86 NLM/LAN/DSK header and payload bounds, checked procedures, autoload dependencies, public/debug symbols, external reference records and fixup sites, and supported local fixup destinations. Symbols and structure records retain raw access and checked file targets. Native header, flags, autoload, and exact numeric field editing follow the registered Windows workflow. Checked fixed and present optional values use revision-bound stored spans and refresh the summary and procedure targets. Absent, clipped, truncated, unsupported, and packed fields remain raw. SHARELIB records expose checked embedded headers, shared code and data, code-relative procedures, and independently bounded loader tables. Both full-module and headerless layouts keep exact file positions and leave the host entry mapping intact. Unknown vendor formats and packed payloads remain opaque. [Local file-offset F6 searches](format-records.md#netwarex86-nlm-lan-and-dsk) cover backed host data and both SHARELIB payloads with separate source and loader record spans. [Generated H21 fixtures and native replay at 2a4d4f8c](evidence/legacy-header-workflows.md) passed. NLM, LAN and DSK reach 104h and 110h. Both SHARELIB layouts preserve the host entry at 204h. Unsupported containers retain raw access. The owner approved [H21-07 and H21-08](ux-deviations.md#h21-07) on 2026-12-18 in [#667](https://github.com/stokaro/hiewbie/issues/667). |
| FMT-010 | Implemented | [Capabilities]: finite evaluated WASM-module and ar-member candidates with generated experiment plans and explicit unavailable entries. An installed [extension](commands.md#opening-a-format) can show a format that the editor does not read, as the ZIP example does on F8. [F8 ZIP qualification](evidence/portable-extension-runs.md#formats-and-edits) covers discovery, header offsets, unload, raw fallback and restart. Dedicated WebAssembly container and ar member readers remain deferred. The [NES plugin](../plugins/nes-cartridge/README.md) adds the [cartridge workflow](nes-cartridges.md) with bounded iNES/NES 2.0 sections, qualified NROM/UxROM/CNROM mappings, CHR tiles, explicit background, palette, text, pointer and RLE profiles, mode-preserving RESET navigation, 2A03 disassembly in the ordinary Code view with an opt-in profile for the stable undocumented opcodes, reviewed edits, structured records and an index; without the plugin a cartridge is an ordinary file. It does not claim unstable opcodes, mapper execution, arbitrary game assets, or HIEW 8.63 parity. The [Xtensa plugin](../plugins/xtensa/README.md) shows ESP application images with the load addresses of their segments. Entry goes to the first instruction, and F8 shows the header, the segments and the images of a file. |
| FMT-011 | Implemented | [Analysis], [TE], [Records]: TE/TE64, [DOS] MZ, [NE] and [NetWare] NLM/LAN/DSK inspection are available. [LE/LX](format-records.md#linear-executables-le-and-lx) have checked header and page mappings. [Generated H21 fixtures and native replay at 2a4d4f8c](evidence/legacy-header-workflows.md) passed. The 11 generated variants retain independent capability limits, exact entry and return, unavailable actions and raw fallback, including TE and TE64. Loader execution is outside the data inspection contract. |
| FMT-012 | Implemented | [A], [T], [ACLI]: failed/unsupported detection retains raw access and a diagnostic; --headers fails clearly while --dump remains available. Malformed Mach-O symbol tables, relocations, thread states, and process entry declarations retain checked mappings and independent records. Short, wrong-width, and invalid-extent Mach-O segment commands keep complete stored fields and independent mappings. Connected file or virtual aliases are withheld. Shared replay checks exact raw navigation, entry, edit and Undo, and incomplete F6 results in both widths and byte orders. ELF preserves readable invalid load descriptors and disjoint mappings while suppressing connected overlapping claims. |
| FMT-013 | Implemented | [PE/ELF acceptance], [Universal signature review], [F], [S], [T], [ST], [Structure commands], [Structures UI], [ELF navigation], [Compressed ELF tests], [ELF CLI], [Structures CLI]: fields, symbols, and format records retain exact backing ranges. PE32 and PE32+ retain all ten stored fields for every accepted section, including the eight raw name bytes and the COFF table descriptors. ELF identification, header and table sizes, flags, and extended count markers are browsable in both widths and byte orders. Mach-O thin and universal magic and 64-bit reserved words retain distinct global file spans. Segment names and the two names stored in each section header have distinct 16-byte fields in file order. ELF retains complete fields for every displayed program/section record and for checked PT_LOAD regions after the record limit. Mach-O retains every numeric and raw section field through the structure record limit. Mach-O dynamic symbol tables expose checked whole-table ranges, exact offset/count descriptors, complete module entry spans, and separate exact TOC and external-reference field targets in both widths and byte orders. A rejected entry retains its diagnostic without dropping independent links or raw spans. Mach-O raw payload and signature descriptors expose exact file offsets, sizes or stored hint counts, encryption fields, and note owner bytes. Universal signature review retains each affected member's architecture, global member span, load-command range, blob range, and checked CodeDirectory coverage. Readable fields survive rejected payload ranges. Auxiliary metadata remains bounded, and the universal directory has a separate field allowance. Metadata and target navigation remain separate. |
| FMT-014 | Implemented | [F], [A], [Mach-O], [TE], [Records], [ELF parser], [ELF navigation]: zero-fill, overlays and disk padding never acquire invented bytes; SG_HIGHVM prefixes, TE backing semantics, [DOS] overlay boundaries and ELF NOBITS/compressed/TLS distinctions have known-answer tests. The [image range map](format-records.md#inspecting-file-and-virtual-ranges) exposes checked physical spans and declared zero-fill in the terminal and headless output. PE tail rows distinguish certificate, file-only debug and COFF metadata from unclaimed overlay bytes and stored padding. Checked section COFF relocation and line-number declarations expose raw file spans and retain local diagnostics for damaged descriptors. A damaged section or file metadata extent leaves checked spans and raw unclassified bytes visible in native and headless range views. Tests export the exact surviving bytes from a truncated PE section in both widths. Damaged ELF loads retain in-file raw claims and make the range inventory incomplete. ELF and Mach-O distinguish checked out-of-map file data from the unclaimed tail and identify incomplete inventories. The CLI streams a physical row by its index across all pages. The terminal and CLI share document-revision and image-selection checks across edits, Undo, and universal-member changes. Unknown optional format payloads and nested Mach-O filesets remain intentionally unclassified. [Range acceptance at `3360bcab`](evidence/image-range-acceptance.md) passed 30 shared terminal and CLI expectations, virtual boundary refusals, paging, insert, Undo and member changes. |
| FMT-015 | Implemented | [PE/ELF acceptance], [Universal signature review], [F], [S], [ACLI], [SCLI], [Records], [Fuzz]: current readers bound reads, parsed tables, counts, names, fields, records, notes and retained text, including combined fat-member/container metadata. Generated symbol/TE/relocation/thread and Mach-O dysymtab seeds, sparse sources, malformed counts, truncated and overlapping tables, invalid strings, and coverage-guided adapters exercise budget and raw-fallback invariants. Universal signature fixtures cover fat32, fat64, malformed coverage, unsigned members, structural mapping changes, and a sparse member above 4 GiB without allocating its gap. Long affected-member lists are bounded and paged without dropping outcomes. LC_DYSYMTAB reports semantic entry exhaustion separately from retained raw table rows. A malformed COFF owner retains its raw record and following checked symbols when its count establishes the next boundary. |
| FMT-016 | Implemented | [PE/ELF acceptance], [Universal signature review], [A], [T], [README]: navigating and editing backing bytes is explicitly separate from executable rebuilding; no structural rebuild action exists yet. [Records] documents stale metadata selection and checks section, symbol, and range offsets across logical edits and native saves. Universal signature assessment reparses the persisted universal directory and remains independent of the selected member. It preserves the transaction across open/close, edit, Undo, Redo, and save/reopen. LC_DYSYMTAB navigation tests keep raw records and checked destinations distinct, reject an unavailable destination without changing cursor or history, and invalidate semantic rows after edit, Undo, and universal-member switch. |
| FMT-017 | Implemented | [N], [PE checksum repair], [Universal signature review], [Universal signature replay], [Structures CLI]: raw saves preserve untouched certificate and code-signature bytes. The pending-patch review uses persisted PE and Mach-O metadata to classify edits against every affected universal member's checked CodeDirectory coverage, signature command, signature blob, unsigned state, unavailable coverage, and member mapping. The generated PTY replay saves and reopens an exact covered-byte edit without modifying unrelated signature bytes. Validity and signing remain outside repair. |
| FMT-018 | Implemented | [F], [D], [A], [ACLI], [P]: executable/instruction fixtures are generated or independently written; no proprietary binary samples are required. |

For FMT-002, FMT-003, and ISA-013, [Instruction relocations](commands.md#instruction-relocations)
lists checked DOS MZ and PE loader writes overlapping the current Decode
instruction. An entry opens the file bytes of its relocation record.
DOS MZ supports the full 16-bit count, including record navigation beyond
the first 4,096 formatted rows. The [DOS tests](../crates/hiewbie-core/src/formats/dos_tests.rs)
cover a 12,997-record edit, the 65,535-record limit and overlay headers.
[PE base relocation tests](../crates/hiewbie-core/src/formats/pe_directory_tests.rs)
check late HIGHADJ pairs and lookup after exception records fill the eager
list. Shift+F8 reaches HIGHLOW and DIR64 entries past row 4,096.
[DOS](../crates/hiewbie-core/src/formats/dos_tests.rs) and
[PE](../crates/hiewbie-core/src/analysis_tests.rs) tests cover overlap,
record navigation, and return to the original instruction.
[Native cell tests](../crates/hiewbie/src/terminal/tests.rs) and
[browser tests](../crates/hiewbie-web/src/session.rs) cover relocated digits
in Hex and Decode for UI-009 and ISA-013. The Classic colors follow the
[HIEW 8.63 observations](reference/hiew-8.63.md#relocated-digits-in-hex-and-decode).

For FMT-012, `hiewbie --identify` describes any file with the
[rules of `file` 5.48](adr/0018-file-type-rules.md), also when no executable
reader accepts it. HIEW 8.63 has no such command. The
[golden answers](../crates/hiewbie-core/tests/identify.rs) come from that program,
and the [command tests](../crates/hiewbie/tests/identify_cli.rs) cover the text and
JSON output. An executable also gets the facts that the format readers know; the
[stored answers](../crates/hiewbie/tests/identify/facts.txt) cover DOS, NE, LE, LX,
NetWare, PE32, PE32+, TE, ELF and Mach-O files, two of them cut off. The editor,
the Files window and the browser show the same rows ([FILE-01](ux-deviations.md#file-01)).

[Archive members](commands.md#archives) are an addition too. The
[archive tests](../crates/hiewbie/src/archive_tests.rs) compare each member with the file
that went into the archive, for ZIP, 7z, TAR.GZ and gzip, and cover nesting,
passwords, damage and an unknown method. The
[list tests](../crates/hiewbie/src/terminal/file_picker/shelf_tests.rs) fix the
rows at 80×25 and 100×35. The FreeBSD qualification runs the archive tests and opens a
member of a ZIP file in the 14.5 guest. The browser opens the bytes of an archive, because
ArcForge does not build for it ([ADR 0019](adr/0019-archive-members.md)).

For the browser subsets of FMT-003, FMT-015, and FMT-016, PE `RT_STRING` rows retain the ID, language, and validity status together with the exact raw length-word record and optional UTF-16 value span. Empty or malformed values do not expose a fabricated value target; both navigation routes validate the analysis token and document generation before opening bytes.

For the browser subsets of FMT-004, FMT-007, FMT-012 through FMT-015, and
ADDR-004, packaged Chromium uses the shared bounded decoders for ELF32/ELF64
zlib, zstd, and GNU `ZLIB` sections in both byte orders and for iterated NE/LE
and packed or mixed LX ranges. Logical source and destination coordinates stay
separate from raw file offsets. Stored, packed, and zero-filled range parts
retain independent provenance, and only physically backed parts expose a raw
target. Cancellation, stale generations, unsupported page kinds, corrupt or
truncated input, and output-budget rejection preserve raw inspection and source
bytes without publishing partial logical output.

## SEARCH

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| SEARCH-001 | Implemented | [C], [T], [P], [Web test], [Reference]: Exact bytes, Hex nibble masks, UTF-8 with ASCII case folding, and user XLT input and case maps in native Text. Core tests compare bounded forward and backward masks with independent sliding windows. Native and browser replays cover the shared Hex syntax and exact offsets. CP437 and CP866 case comparison, UTF-16LE/BE with F6 alignment at even, odd or both offsets, UTF-16 queries from Hex and Decode, and source-byte field round trips have native regressions. [Registered Windows search replay](reference/hiew-8.63.md#registered-windows-search-replay) confirms Alt+? with a whole-byte wildcard in both fields and across Tab. Native regressions and the [wildcard field replay](evidence/native-search-wildcard-fields.cast) preserve that wildcard through character conversion and case-aware repeat. History retains the pattern, and a literal question mark remains distinct. The [registered Windows replay](reference/hiew-8.63.md#registered-windows-search-replay) confirms the F7 panel and appending encoded bytes to the native Hex query. A registered Windows replay and native PTY confirm that a final Hex digit `4` previews and searches for `40`. Nine paired Windows frames confirm Hex byte spacing and caret movement past separator cells. The Unicode OEM Search prompt matched glyphs, colors, and caret coordinates in 25 paired Windows frames at three sizes. Native regressions cover the single field, case and alignment controls, and byte-query history. An active x86 instruction search preserves the selected branch opcode and displacement width as it moves between candidate addresses. Headless regression covers a raw gap between executable PE sections and a near match inside short-branch range. Semantic ByCmd and ByByte skip annotated Mach-O inline data and linked AArch64 ELF `$d` bytes. Native and WASM cases cover both directions and bounded ELF preparation and cancellation. The packaged browser and macOS PTY replay cover the same Hex search action. Search can start outside the executable mapping while using a checked template address. Native regressions preserve branch encoding choice, direction and scope. [Paired Windows H19 evidence](reference/hiew-8.63.md#registered-windows-search-replay) compares an unmapped ELF byte with the executable instruction match. The [cross-mode replay](evidence/search-cross-mode.md) checks both MOV encodings, picker position, Hex prefill and Unicode OEM case and alignment. The browser now honors the marked range for instruction searches. [Decode masks](evidence/code-assembly-search-acceptance.md#decode-instruction-masks) match H19 mnemonic and operand spelling across variable-width slash sequences. |
| SEARCH-002 | Implemented | [C], [T], [P], [Reference]: forward/backward, repeat from the last hit, explicit resets and cancellation; F4 selects whole file or a completed block. [Block observation] records the first original hit. Tests cover retained profile and block scope plus UTF-16 words split across chunks in both directions. [Search controls replay] covers Alt+F7 direction reversal and Ctrl+F7 Other without replacing the saved pattern continuation. The paired registered Windows replay and native regressions cover Other crossing a mark, GoLast retaining its pattern hit, forward navigation to EOF from a nonzero byte, forward `None` from zero or blank EOF, backward `None`, centering Hex hits already visible or outside the current page at 80×25 and 100×35, and restoring the original viewport after centering at the same Hex byte. The zero-miss regression preserves the viewport, captured pattern, and navigation history. Native tests preserve accepted query history after cancellation. A paired Windows replay and native regressions cover XLT F7 prefill under a different single-byte table and exact matching from Hex. Explicit history recall still checks the recorded table. The [controlled XLT switch](evidence/binary-table-editing.md#text-search-across-a-table-change) verifies the approved selected offset and original case map on Shift+F7. The sparse PTY checks cancellation and history after both exact and masked scans. The [registered Windows search replay](reference/hiew-8.63.md#registered-windows-search-replay) confirms continuation across Goto and a miss, direction-aware Other, and the unmarked Block alert. Completed forward/backward misses display the inclusive file or block boundary while preserving viewport and cursor. An immediate exhausted repeat from the last hit at EOF keeps the ordinary title. Native cell and PTY regressions cover the alert and dismissal. Registered Hex and Text forward repeat skip overlapping hits, while Hex backward repeat allows them. The native regression checks both directions, a direction change, exact and masked Hex patterns, and Text. Both endpoint keys restart repeat in its active direction. Hiewbie retains block scope in both directions after a reset. F7 restores compatible completed hits and misses in the accepted field. First entry replaces the prefill. Esc in the prompt preserves the accepted pattern. A [new fixed block](ux-deviations.md#h07-04) redirects a scoped repeat. After [Esc during a byte scan](ux-deviations.md#h07-05), repeat uses the interrupted request. The Unicode OEM regression repeats an Even query and verifies exact comparison at an Odd offset while preserving the previous query and position on cancellation. The [packaged Chromium replay][Web test] exercises Other through the Navigate menu, catalog, and Ctrl+F7, with scoped repeat preserved, backward search, return, EOF and cancellation. The [H07 decisions](ux-deviations.md#h07-search-continuation) for [#671](https://github.com/stokaro/hiewbie/issues/671) keep the selected Text match address when F7 is canceled. FK-42 supersedes H07-01: as in HIEW, a canceled Search keeps its direction and area for the title and the next Search, and its direction for the repeat. The [paired replay](evidence/search-cross-mode.md) checks the next hit in all three modes. |
| SEARCH-003 | Implemented | [Strings tests], [Strings UI], [Strings replay], [Web test]: bounded ASCII/CP437/CP866/UTF-8/UTF-16 collection, scoped exact spans, wildcard filtering, goto and return, and shared instruction reference search. The browser exposes File, Selection, and Image scopes, both character policies, a 512-row page cap, ticketed bounded steps, cancellation, stale-result rejection, exact 64-bit spans, and separate byte-span and reference actions. Packaged Chromium verifies collection, checked reference navigation, one-key restoration of the selected list context, cancellation, and unchanged source bytes. [Encoded strings replay] verifies inherited Text alignment and exact file navigation. [Strings tests] cover XLT display mapping and Windows-code-page glyph conversion. [Strings mouse tests] and [Strings mouse replay] cover native result navigation, staged Type choices, and modal cancellation through the same key handlers. The [paired H22 replay](evidence/hiew-8.63-windows-strings.json) verifies the native mixed ASCII and aligned UTF-16LE masks, F6 cycle, exact source spans, cancellation and Store bytes. Chromium verifies the same combined mode and physical offsets. The [H22 boundary replay](evidence/strings-boundaries.md) covers hit 520 at 10000h in both frontends, the successful Store default and the exact boundary bytes. The owner accepted the selected filtered row on return and a single trailing marker for a terminated run in [#672](https://github.com/stokaro/hiewbie/issues/672). In [#667](https://github.com/stokaro/hiewbie/issues/667) the owner approved the Store history and failed-path behavior (H22-09, H22-10) and a hybrid list in the [decision register](ux-deviations.md#h22-strings): HIEW's frame and bottom status with hiewbie's summary row (H22-07, `h22_strings_list_takes_the_hiew_frame_and_bottom_status_and_keeps_the_summary`). |
| SEARCH-004 | Implemented | [Native file-set search](#native-file-set-search) reviews paths and options, reports per-file failures, and opens revision-checked hits in a read-only visit. Core-engine comparison and PTY regressions cover search, errors, cancel, and edit preservation. [Reviewed replacement](#native-reviewed-replacement) provides native per-file publication, recovery copies, and Ctrl+F3. The [browser file-set acceptance](evidence/browser-file-set-parity-acceptance.md) uses isolated workers and the same bounded matcher, revalidates generation and exact source bytes before navigation or editing, returns to the original pending transaction, applies each reviewed file as one undoable batch, rejects duplicate tickets, exports separate exact copies, and leaves selected `File` objects unchanged. The original HIEW has no browser workflow; generated fixtures and shared native semantics are the explicit oracle. |

### Browser Hex selection and repeat

For SEARCH-001 and SEARCH-002, the [worker tests](../crates/hiewbie-web/src/session.rs)
check the two Hex columns and the retained match length, including a
four-byte hit at offset 15. The [browser replay][Web test] checks F7,
Shift+F7, reversal and the transition to Text and back against the
[H07 and H09 examples](evidence/browser-core-parity-acceptance.md#hex-search-and-repeat).
The [F7 cancellation cases](evidence/browser-core-parity-acceptance.md#search-direction-and-area)
cover H07, H08 and H19. Native and browser prompts share the FK-42 and
FK-54 rules for direction and area. Stopping a byte scan leaves the
completed query in the form. Repeat retries the interrupted request.
The [H07 navigation replay](evidence/browser-core-parity-acceptance.md#search-after-boundary-navigation)
checks repeat after F5, Ctrl+Home and Ctrl+End and both directions of
a fresh Text search on the last page.
The [Text scroll replay](evidence/browser-core-parity-acceptance.md#text-scrolling-after-a-hit)
checks the displayed first row and selected offset after each move.
The [F3 and F6 replay](evidence/browser-core-parity-acceptance.md#character-case-and-utf-16-alignment)
checks DOS case pairs, both UTF-16 alignments and switching encodings.
The [GoLast replay](evidence/browser-core-parity-acceptance.md#go-to-the-last-pattern-hit)
checks F5 before a hit, after Other and after changing bytes.

### Native file-set search

Open Search with F7 and use F10 to switch to Find in files. The command index
also exposes `search.files`. Enter reviews the concrete path list and settings
before a second Enter starts scanning. F8 switches between paths or hits and
diagnostics. Left and Right scroll across long paths. Enter on a hit opens a read-only visit at its raw offset. Escape
returns to the same results and then to the original document and pending edit.
Search reads the selected files' persisted bytes.

Argument and history paths are sorted and deduplicated by native file identity.
The directory mask matches the basename using exact case, `*` and `?`.
Hidden entries and recursion are opt-in. The directory walk skips links and
junctions. The scan has a 1,024-file limit, an 8,192-entry review limit, and a
32-level recursion limit. It uses one active document and a bounded I/O budget
charged at the search engine's step size. The results retain up to 16,384 hits
and 16 MiB of matched bytes. Cancellation and budget exhaustion retain the
results gathered so far and display their actual status.

Hex masks, UTF-8, and even-aligned UTF-16LE/BE use the ordinary search engine.
UTF text offers exact and ASCII-insensitive comparison. Instruction search
recompiles for each file and uses the first encoding of each slash-separated
instruction. It supports the x86, ARM, Thumb and AArch64 assembly profiles,
inferred or explicitly selected, and ByCmd and ByByte stepping. Unsupported
profiles, malformed queries, or a source changed after review produce per-file
diagnostics. The browser counterpart reviews explicit open sessions rather
than paths, uses the same matcher in isolated workers, and records the original
browser session for return. The original application has no browser multi-file
screen, so this adapter behavior is verified against generated bytes and the
shared engine.

```sh
cargo test --locked -p hiewbie --lib file::multi_search
cargo build --locked -p hiewbie
python3 scripts/pty_smoke.py --binary target/debug/hiewbie --only-multi-file-search
```

### Native reviewed replacement

Ctrl+F3 opens HIEW's Search window with a replacement part. F9 Review in its
replacement part scans the current file and opens the review with the
replacement bytes from that window. F9 after a complete Find in files scan opens the same
replacement workflow for the file set, where the replacement is entered as Hex
or UTF-8 and an empty replacement removes the matches. The review shows the
exact ranges and original bytes, allows exclusions per hit and per file, and
requires F9 followed by Enter to apply. Read-only and excluded files remain
visible with their status.

A registered HIEW 8.63 session on Windows opened Replace with Ctrl+F3 in
Hex, Decode and Text. Its window has separate ASCII and Hex fields for
finding and replacing, and Escape returned to the file; the
[replace window observation](reference/hiew-8.63.md#replace-window) has the
measured cells. The second Enter asks at each match as in HIEW, overwrites
in place and writes once when the run ends
([FK-52](ux-deviations.md#fk-52)). The hiewbie PTY verifies the same entry and
cancellation through a file-bound preview, followed by a separate per-file
publication.

The lowest-offset hit wins when ranges overlap. The remaining selected ranges
apply in descending file-offset order. Each file has at most 256 eligible
ranges. Replacement input is limited to 4,096 bytes. A scan that reached a
limit or had errors needs a fresh complete review before replacement.

Each applicable file gets a private sibling recovery copy named
`.<filename>.hiewbie-replace-backup` before publication. An existing recovery
copy stops a fresh plan for that file. Retain the copy as long as recovery
is needed. The ordinary save path validates metadata and source identity,
stages separately, and publishes one file at a time. This gives per-file
outcomes and no batch rollback. The backup contains the original data bytes.
Interactive saves and their recovery records continue to govern metadata.
Existing annotation sidecars for other modified files may require explicit
reconciliation after reopening.

Escape stops before the next file and can cancel the current staging work up
to its publication boundary. A failed or uncertain publication pauses the
batch. The outcome view distinguishes not started, unchanged, failed, applied,
and published with a verification warning. An in-session retry rechecks the
original file stamp and skips published files. It reuses the recovery copy of
the canceled or failed attempt only if that copy still holds the original
bytes. Use the existing `--recovery FILE` workflow if a save retains its
recovery record.

```sh
cargo test --locked -p hiewbie --lib file::replacement
cargo build --locked -p hiewbie
python3 scripts/pty_smoke.py --binary target/debug/hiewbie --only-replacement
```

The [native strings acceptance][Strings UI] covers the #51 workflow.
[Core fixtures][Strings tests] check split and malformed encodings, exact
source spans, bounded pages, and generation checks after edits or image
changes. Native regressions preserve the mark and navigation origin on
cancellation and invalidate the old page after a Text encoding change.
The [PTY scenario][P] exercises filter, goto, viewport return, and reopening
Files before switching to a new document. Reference and data actions share
the checked address and navigation paths.

The [held Shift replay][Held Shift replay] exercises repeat search when Shift
arrives independently from the function key or accompanies an extended
function number without a separate modifier event.
The [Hex result check](reference/hiew-8.63.md#supplemental-windows-demo-search-replay)
in [T] compares the first byte in both columns with a normal selection
at 80×25 and 100×35. Exact and wildcard matches retain their full lengths.
Text marks the matching glyphs and ordinary Decode marks the matching
instruction bytes. The [encoded search replay][Encoded search replay]
covers an odd-aligned UTF-16LE query, switching fields, repeating, and saving a
single marker byte at the repeated hit. The [registered Windows replay](reference/hiew-8.63.md#registered-windows-search-replay)
confirms the blue-on-gray Text match and viewport placement. The
[native Text replay](evidence/native-search-placement.cast) checks both
placements and unchanged bytes. Candidate cell tests verify both in-view
and centered offscreen matches. The original Hex observations cover the
settled result. They do not establish the lifetime of the highlight after
further navigation or the colors of an ordinary Decode result.

## META

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| META-001 | Implemented | [A], [T], [Bookmark observation], [Bookmark replay]: in-memory screen bookmarks are separate from navigation return. The [annotation sidecar](annotations.md) persists names, comments, and color ranges without writing source bytes or timestamps. Per-file bookmark snapshots are opt-in. The generated native PTY scenario covers keys, reopen, navigation, and stale reconciliation. The browser lists, edits, navigates, and transfers the same annotations and opt-in bookmark slots through a local sidecar. [Paired Names and color measurements](evidence/annotation-interchange.md) cover field focus, return and removal. The owner decided the [H22 command differences](ux-deviations.md#h22-annotation-controls) on 2026-12-18 in #667: Hex prints the name and comment over the rows and Alt+M opens HIEW's palette and applies all 256 attributes; one without a color name saves as sidecar version 4, and files with only the named colors keep version 2 or 3 (`annotations::sidecar::tests`). Names now follows HIEW's list (FK-39); the bookmark opt-in, reconciliation and reattachment moved to Ctrl+F3 to Ctrl+F5, additions the owner approved on 2026-12-19 as H22-11 and H22-12. |
| META-002 | Implemented | [Annotation sidecar](annotations.md): native file ID, length and SHA-256; bounded UTF-8 metadata; explicit reconciliation. A file on its sidecar's volume is compared by file ID on that volume, so a restart that renumbers the disk keeps it current ([ADR 0016](adr/0016-annotation-sidecar-identity.md)). Core and native tests cover upgrade, rename/replacement/truncation, renumbered volumes, stale mappings, structural rebasing and simultaneous sessions. Browser sidecar transfer uses exact content verification and supports rebinding to native identity. |
| META-003 | Implemented | [Names transfer](annotations.md#hiew-names-text-transfer) covers HIEW 8.63 binary Names and CP437 NAMET with reference evidence, plus checked PE COFF, GNU ld, LLD `/LLDMAP`, Borland ILINK32, and DeDe IDA MAP routes. [Independent producers and readers](evidence/annotation-interchange.md#persistence-and-transfer) cover both supported directions. Other binary Names versions are outside the 8.63 scope. |

Independent readers verified GNU and LLD PE export coordinates and Borland
ILINK32 5.00 public-symbol exports. The archived DeDe 3.11 ASCII dialect has a
checked x86 PE32 import and export path for handler names and marked references.
The installed DeDe 3.50.02 exporter reproduced the CODE and entry fields on an
empty PE32 control and emitted 145 populated rows from a public GPL-2.0 PE32
fixture. Native Names retained every backed address, both annotation kinds at
the shared address, and exact NAMET and DeDe MAP bytes. An independent Windows
reader also verified four handler and reference rows from a populated hiewbie
export.
Native Names recovered exact PE32 and PE32+ symbol addresses from original
Microsoft LINK maps. Registered HIEW 8.63 and LoadMapEx 1.00 recovered exact
PE32 names from Microsoft LINK, LLD COFF `/MAP`, and GNU reports. The module is
not registered for PE32+. Its LLD `/LLDMAP` route produced a false success with
an empty NAMET; the ILINK32 routes blocked or lost names and aliases; and the
original populated DeDe route kept 67 of 145 rows, including all 14 handlers
but only 38 of 73 methods and 15 of 58 controls. It lost the control that shared
an address with a handler. These reference limitations do not constrain
hiewbie's checked readers.
[LLD reader](https://github.com/stokaro/hiewbie/issues/337) · [Borland readers](https://github.com/stokaro/hiewbie/issues/338) · [DeDe reference replay](https://github.com/stokaro/hiewbie/issues/335) · [LoadMapEx matrix](evidence/loadmapex-336/hiew-8.63-observations.json)

## CALC

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| CALC-001 | Implemented | [Calculator contract], [Calculator tests], [A], [T], [Calculator observation], [Calculator replay]: wrapping and checked 64-bit expressions with a documented precedence/base/operator corpus, bounded cursor reads and precise errors; regression coverage preserves pending bytes, undo/redo, cursor and search state. The title identifies checked evaluation. Broader original-runtime differential capture remains in [#24](https://github.com/stokaro/hiewbie/issues/24); independent corpus results are not new reference observations. |
| CALC-002 | Implemented | [Calculator contract], [Commands], [Calculator tests], [T], [Calculator replay]: tag case and b/w/d/q identify signedness and 8/16/32/64-bit width. Explicit per-read :le/:be suffixes select byte order; bare tags preserve legacy LE. All widths, sign extension, mixed orders, unaligned/EOF reads and invalid qualifiers have generated tests. |

## CRYPT

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| CRYPT-001 | Implemented | [Crypt programs](crypt.md) and [H14](reference/hiew-8.63.md#h14-crypt-programs) specify the 8.63 instruction inventory and observed CryBlk/Crypt/CrySet workflows. Native PTY tests cover the context keys, draft, load/store, byte results, and read-only export. |
| CRYPT-002 | Implemented | The portable register/immediate interpreter handles the complete documented opcode inventory with exact vectors in `transform/tests.rs`. `fuzz/replay/src/crypt.rs` exercises the parser, execution bounds, and a generated round trip. |
| CRYPT-003 | Implemented | The shared editor validates the revision and stages one undoable overwrite after explicit Apply. Tests cover instruction and range limits, divide-by-zero, cancellation, stale previews, unchanged pending edits, undo/redo, and save/reopen. |

## MACRO

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| MACRO-001 | Implemented | [Commands], [C], [P], [Web test], [Reference]: native recording into HIEW's nine Ctrl+Minus slots, inspect, rename, reorder or delete steps, store/load with each slot's delay, Loop and FailSr, unload, startup playback, headless replay, and browser playback use bounded portable JSON. [`macro_store_and_load_round_trip_the_slot_columns`](../crates/hiewbie/src/terminal/macros_tests.rs) loads files written before the slots with no delay, Loop or FailSr. The [macro Help replay](evidence/macro-help-acceptance.json) checks available commands, boundary refusals, and exact recorded steps. The native PTY checks a renamed and reordered recording through save, load, startup, headless replay, and exact-byte persistence; Windows x64 ConPTY records an instruction patch and replays the same file headlessly. Malformed, oversized, unknown-version, frontend-only, and browser-unsupported steps fail during preflight. H24 establishes only a partial legacy `HiewMacro` layout, so that signature receives a format-specific rejection rather than an unsupported compatibility claim. |
| MACRO-002 | Implemented | [C], [ACLI], [P], [Web test]: schema, command capability, read-only, file length, sampled source, and allowlisted initial-context checks run before mutation. The initial context preserves selected image, raw or DOS interpretation, raw base, architecture and ARM revision overrides, instruction endian, display base, file-offset presentation, mode, and position; transient decoder state is rejected at record start. Completed edits stay in the ordinary transaction and require an explicit save. Failure or Escape cancels bounded background work while retaining earlier commands under normal undo/discard rules. Native, headless, Windows ConPTY, and browser regressions apply the same semantic recording without silently changing the source. Interactive slot playback starts at the cursor in the current mode without these checks, as in HIEW; `--macro` and `--replay-commands` keep the recorded start unless `--replay-offset` or `--replay-mode` replaces it ([MAC-05](ux-deviations.md#mac-05), [`a_playback_starts_where_its_policy_says_and_keeps_the_recording`](../crates/hiewbie-core/src/command/script.rs)). |

## TERM

[Kitty's native application replay](evidence/kitty-native-terminal-modes.json)
checks TERM-002, TERM-005/006, and TERM-010–013 on Apple Silicon. The actual
window renders a wide, combining filename, restores a Search draft after
23×8 and 120×35 resize, and verifies command delivery and diagnostic
redaction. Kitty reports the same inherited cursor, screen, and input modes
before launch, during suspension, and after exit. The replay also checks a
refused screen export, exact saved bytes, and a usable shell after exit.

The [Kitty publication recovery replay](evidence/kitty-screen-publication-recovery.json)
extends UI-015, TERM-012, and H24 with a destination identity change after
the overwrite prompt. It preserves both output files and their timestamps,
the pending digit, viewport, marked range, and successful export history.
The replay compares the cursor, primary screen, tty, and input modes after
quitting and after the key report. It also checks suspend and resume under
nondefault settings.

The [Windows publication recovery replay](evidence/windows-screen-publication-recovery.json)
checks UI-015, TERM-012, TEST-011, and H24 through raw ConPTY. A handle on
the generated destination prevents replacement after confirmation. The
editor removes the temporary file, restores the path and edit states, and
retries the same captured frame after the handle closes. Both console sizes
preserve the block endpoints and restore the primary screen and Win32 input
mode on exit.

The [Linux transport replay](evidence/linux-ssh-tmux-transport.json) checks
TERM-004/006/008/010/011/012/013 on x64 and ARM64 through tmux, SSH, and SSH
into tmux. It verifies legacy Help, Shift+F7, Alt+P, bare Escape, and the
Ctrl+B Insert fallback. The extended replay opens a wide, combining filename,
keeps the Search draft across 23×8 and 120×35 resize, and keeps a pending Hex
digit through a refused export to the open source. It checks diagnostic
redaction, exact saved bytes, and return to the inner and outer shells with
their previous tty settings, including a nondefault inner discipline.

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| TERM-001 | Implemented | [Target execution on all ten targets and the universal macOS package](#term-001-target-execution) |
| TERM-002 | Implemented | [Input], [P]: The macOS Kitty probe confirmed standalone modifier edges. The [Kitty application replay](adr/0002-terminal-input.md#kitty-application-replay) verifies generated keyboard events, dialog resize, exact saved bytes, and terminal restoration on native Apple Silicon. macOS PTY covers Cmd+Up and Cmd+Down on legacy VT. iTerm2 3.7.9 activates the optional hiewbie profile for the foreground editor and restores the previous profile on exit. A default-profile trial with the Codex Kitty flags did not deliver Cmd arrows. The user confirmed Cmd-arrow navigation after approving a temporary mapping in a separate iTerm2 session. Terminal.app, iTerm2 and Kitty pass the same replay in their own windows; the [terminal acceptance record] has the versions and the keys that arrive. The keys come from the system or the application, not from a physical keyboard. |
| TERM-003 | Implemented | [P], [T]: Unix PTY exercises Code, headers, branch navigation, and editing. A Windows Server Core console replay injects native modifier records and checks the bar and license. Windows Terminal on x64 and ARM64 runs 46 scenarios in a window, and Kitty on Linux x64 and ARM64 its replay, as the [terminal acceptance record] lists. |
| TERM-004 | Implemented | [Input], [Linux transport replay](evidence/linux-ssh-tmux-transport.json): x64 and ARM64 use only delivered terminal keys across tmux, loopback SSH, and SSH into tmux. F1, Tab, and Enter invoke Shift+F1 from Help. The opt-in diagnostic reports legacy VT and the active transport. |
| TERM-005 | Implemented | [Input], [P]: Kitty keyboard negotiation and restoration on Unix plus the legacy Help fallback. Native PTY covers complete, flags-only, and missing negotiation replies under the same bounded startup behavior. The [terminal acceptance record] covers the applications, and the [Linux transport replay](evidence/linux-ssh-tmux-transport.json) tmux and SSH. |
| TERM-006 | Implemented | [T], [P]: Ordinary F-keys, modified editor commands, and a legacy PTY scenario for the modifier menu. The [native PTY replay](../scripts/pty_smoke.py) distinguishes encoded Alt+Esc and Shift+Esc from plain Esc in editor dialogs and checks the Goto draft and caret. The Windows console reader handles standalone modifier records. The [Windows ConPTY block replay](evidence/hiew-8.63-windows-block-modifiers.json) checks modified Multiply through VT and native records plus the Ctrl+K fallback. A user confirmed physical modifier keys on Windows. The [terminal acceptance record] lists the modified keys that each application delivers and the way without those that it does not. |
| TERM-007 | Implemented | [Input], [README]: Fn/media-key conflicts and Ctrl fallbacks documented; no settings changed. |
| TERM-008 | Implemented | [T], [P], [Input], [Commands]: F1 or Ctrl+/ opens editor Help with access to modified F-key commands and license information. The [paired Windows ConPTY replay](evidence/hiew-8.63-windows-document-modifiers.json) checks Ctrl+/ in Hex and separates Alt+Escape from plain Escape in Goto. Space runs enabled document Help rows through the same dispatch as physical function keys. Unit tests compare Goto and Insert, check unavailable rows and repeat, and verify the source bytes and generation. The legacy PTY runs Goto from a document Help row and from the key-layer menu. The [Help row replay] shows the direct route. [Function bar replay] opens the same extensions catalog with the Hem slot at 127 columns and Ctrl+N at 80 columns. Ctrl+G opens the same Help as F1 in address and length prompts, numeric header fields, truncation and block deletion confirmations, reviewed block transfers, and Files and its filename-mask field. The [Files Help replay](evidence/files-filter-help-acceptance.json) opens Filter from Files Help with Space and keeps the available command bar in sync with mask History. The [legacy modal Help replay](evidence/legacy-modal-help-acceptance.json) covers History, Search and its assembler, and Strings, including Filter and Store. The [legacy header Help replay](evidence/legacy-header-help-acceptance.json) covers NE, LE/LX, and NetWare flags and module lists, plus the checked NE self-loader jumps. The [PE metadata Help replay](evidence/pe-metadata-help-acceptance.json) compares F6 and its Help action and verifies that the COFF auxiliary panel restores its selection and follows the exact stored record. Macro list and step Help use Ctrl+G, arrow selection, and Space for the same commands as the list's function keys and the step letters. Closing Help preserves the active step or field. Every inventoried dialog with a function bar reaches each labeled function through Ctrl+G Help and Space, the document view reaches every function through F1, Tab, and Enter, modifier chords outside the function bar run from the command catalog (F1, then `/`), and Text and Hex edit accept Ctrl+B for Insert. The [native dialog inventory](reference/native-dialog-functions.md) and the [document function inventory](reference/native-document-functions.md) fail when a route is missing or reaches a different screen, action, or byte state; the native PTY and Windows ConPTY replays cover each kind of route with legacy input. |
| TERM-009 | Implemented | [T], [P], [Web test]: recognized paste is bounded field data in supported prompts. Control bytes, invalid field data, and oversized input do not modify the field or dispatch commands. Windows clipboard shortcuts read only for the active prompt and for Hex edit, where [paste writes bytes](commands.md#prompt-editing-and-history) in one Undo step. Native Code assembly, nested fill assembly, and Hex or CP437 fill-pattern input use the same control-data boundary. [P] checks that a pasted instruction edits only the fill draft until explicitly submitted. Native copy, block import and export, and patch paths have bounded paste and per-field history. PTY replays assert that pasted commands cannot submit confirmations and that recalling a field does not write output. CodePg, the strings filter, manifest paths, and Dword/Qword values use the same boundary and per-field histories. [T] and [P] verify recall without confirmation and rejection of pasted terminal controls in these fields. [Windows prompt replay] covers explicit clipboard reads in the same four dialogs, with exact saved bytes and recovery of the primary console. Macro load, save, and rename use the same field editor with separate success-only histories. [T] verifies nested Help, caret, and pending Hex state. [P] checks successful-path recall and the refusal to replace an existing recording. Windows x64 ConPTY also sends raw bracketed paste through the input pipe with mouse capture active. The Search field accepts valid text and rejects Enter, F10, and input larger than the transport cap without changing the draft. A [paired H10 replay](evidence/hiew-8.63-windows-prompt-history.json) verifies Calculator and filename-mask history selection and cancellation. The native PTY also rejects control input in both fields, non-ASCII Calculator paste, and oversized filename masks without losing the draft, caret, result, or applied filter. The [Files Help replay](evidence/files-filter-help-acceptance.json) covers a masked draft behind contextual Help and confirms that no command or paste changes the file list. The [paired assembly and block prompt replay](evidence/hiew-8.63-windows-assembly-block-prompts.json) verifies trimming, Shift+Insert, and the original clipboard and history differences. Windows x64 ConPTY rejects pasted control input in the assembler and the Read and Write block path fields. The replay checks unpublished drafts, exact export bytes, and an import at the cursor with an active mark. The macOS PTY verifies that both drafts remain usable and source bytes stay unchanged after rejected paste. The [paired fill prompt replay](evidence/hiew-8.63-windows-fill-prompts.json) covers empty and populated pattern history, prefill, nested assembler history, trimming, Shift+Insert, and the Ctrl+V difference. The macOS PTY verifies rejected paste and exact bytes before and after F9. The [native document paste replay](evidence/native-document-paste-acceptance.json) verifies the pending high digit, caret, and exact bytes before and after explicit F9 in macOS PTY Hex and Decode and Windows x64 ConPTY Hex. The [prompt paste replay](evidence/prompt-paste-boundaries.json) covers native raw base clipboard and bracketed paste, plus browser structural edit, instruction search, file-set Find and Replace, block import, and Strings. It also covers Crypt program and range paste and browser fixed-width integer paste. It checks draft preservation on rejection, automatic Crypt value length, and exact results after explicit acceptance. The [macro prompt replay](evidence/macro-help-acceptance.json) verifies rejected and accepted bracketed paste in load, save, and rename on macOS, with a Windows Ctrl+V save path and separate Enter confirmation. A generated paste matrix covers all 44 prompt states in the native dialog inventory. Each state receives terminal controls, a line feed, a carriage return, a C1 control, and 1 MiB of text through terminal paste and through explicit clipboard activation, plus an unavailable clipboard. The test checks the field row, caret column, dialog, document generation, and bytes after each attempt. Message-box rejections must return to the same field after Esc. Integer bits has no paste route; Ctrl+V there reaches ordinary dispatch without effect. Both terminal transports deliver paste through the same entry point, so the PTY and ConPTY cases above cover the transport side. A paste typed while a background preparation runs is replayed after the keys typed before it, within a bounded queue ([#1031](https://github.com/stokaro/hiewbie/issues/1031), [`paste_typed_ahead_of_a_preparation_reaches_the_prompt_its_keys_open`](../crates/hiewbie/src/terminal/tests.rs) and the macOS PTY macro load step). Terminal.app, iTerm2, Kitty and Windows Terminal paste into their own windows ([terminal acceptance record]). |
| TERM-010 | Implemented | [T], [CLI], [ACLI], [N]: native/Unicode paths and escaping of metadata, decoder text and errors; Native UTF-8, UTF-16 and numeric legacy output preserve byte spans. At `0825f47a` the [Text width corpus](evidence/text-width-corpus.md) passed native and browser `h25_` tests for accented text, wide glyphs, tabs, fixed blocks, resize and reopen. Windows x64 `d40d374e` and the alias regression at `e2e42efb` agree on both 852/1250 conversions. The [paired Windows comparison](evidence/hiew-8.63-windows-unicode-codepg-852.json) for [#674](https://github.com/stokaro/hiewbie/issues/674) matches 8.63 on all 15 samples, including both aliases and invalid input. |
| TERM-011 | Implemented | [T], [P], [Web test], [Windows prompt replay]: tiny/narrow/large cells and real PTY resize. [Decode navigation tests](../crates/hiewbie/src/terminal/decode_navigation_tests.rs) cover the [opcode column](commands.md#resize-the-decode-opcode-column), mapped Mach-O x86-64 LEA and JMP shortcuts, zero-fill rejection, return and mouse selection across widths (ISA-012, KEY-004, [#657](https://github.com/stokaro/hiewbie/issues/657)). Mouse presses and drags are invalidated across resize. Browser clicks and drags validate the rendered hit layout and survive cursor-only repaints. Browser context targets validate the exact rendered frame. Native Windows mouse records use checked targets. |
| TERM-012 | Implemented | [P], [PH], [Input]: raw/alternate/paste/cursor cleanup and native caret output covered in Unix PTY. Configured shape reset, caret visibility, and nibble/field coordinates have [Cursor replay] evidence. Unix PTY verifies mouse acquisition and opt-out, job-control suspension and redraw, and cleanup on SIGHUP, SIGINT, and SIGTERM. Windows x64 ConPTY verifies inherited input and output flags, primary screen and cursor restoration on exit, error, and delivered control events, including sequential sessions with inherited VT output disabled. The bracketed-paste replay verifies that mouse and VT input coexist and restores the exact inherited flags. The [Quick Edit replay](evidence/terminal-acceptance.md#windows-quick-edit-and-far-3) checks unrelated input flags during capture, mouse opt-out, return to Far 3 and restoration after a console loan on Windows x64. Windows ARM64 ConPTY verifies the same prompt and lifecycle fixtures. [Windows x64 minimum] additionally verifies the selected build 17763 baseline, where ConPTY consumes bracketed framing before the application, through every remaining prompt scenario and three real resizes. Linux x64 xterm 379 verifies inherited visible and hidden bar restoration in both terminal replies and rendered pixels. It also verifies seven inherited DEC mode states after exit, including an alternate mouse protocol replaced temporarily. [P] replays inherited mode restoration at suspend, resume, and SIGTERM. The [Kitty suspend replay](evidence/kitty-native-suspend-resume.json) verifies the primary screen and nondefault terminal discipline during suspension and after exit, plus the same pending digit and filename draft after resize and resume. Kitty and iTerm2 report the same cursor shape, visibility and modes before the start, during suspension and after the exit, from their default and from other states. Terminal.app reports none, so its replay checks the screen, the tty settings and the next command ([terminal acceptance record]). [Cursor restoration after Hex editing](#return-from-hex-edit). |
| TERM-013 | Implemented | [Input], [P], [CLI]: Opt-in `--key-report` reports protocol, decoded events, original Win32 shortcut records, exact Unix shortcut bytes, and VT shortcut bytes reconstructed from Windows console packets. ConPTY verifies Alt+F3 and Alt+P byte reports and redaction of plain typing and paste. PTY coverage includes Kitty edges and repeat, fragmented CSI-u, bare and adjacent Esc, and legacy fallback. Ordinary typing, paste, Kitty associated text, and non-ASCII Option/Alt characters are omitted. The [Option and Alt privacy replay](evidence/native-key-report-text-privacy.json) verifies the text and byte redaction and checks mode restoration in Kitty. |

### TERM-001 target execution

The [Build] matrix has six native jobs that run shared fixtures. The
[main candidate at `8026a710`](evidence/main-candidate.md#execution-by-artifact)
passed the [release candidate workflow] for all ten targets and both
slices of the universal macOS archive. Each packaged terminal executable
ran under its target OS without Wine.

The [runtime classes](build-and-release.md#5-compilation-and-runtime-validation)
distinguish the Windows VMs at builds 17763 and 26200, the signed macOS
packages on macOS 15 VMs, and the Linux and FreeBSD x64 guests under
KVM. The owner accepted three limits on December 19, 2026 until hardware
is available. The [RISC-V qualifier] and the ARM64 [FreeBSD qualifier]
use emulation only. Linux ARM64 tests its 5.15 kernel floor under QEMU
TCG and repeats the same archive on a hosted Ubuntu 22.04 ARM64 VM
with a newer kernel. Both signed packages also passed
[ARM64 checks on a physical Mac](evidence/main-candidate.md#additional-tests-of-downloaded-packages).
The Intel runs and the macOS 15 minimum used VMs.

The [Windows x64 minimum] report is an earlier raw ConPTY replay on
build 17763. The earlier candidate ran 49 common scenarios and 21 shared
launches on that build. The current gate also requires `asm-mask.bin`. [Candidate run 50378645827] at `f47dfe24` in
[#925](https://github.com/stokaro/hiewbie/pull/925) used TCG for Linux
and FreeBSD x64. The main run above supersedes that result.

## DEV

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| DEV-001 | Implemented | Linux, macOS, Windows, and FreeBSD native adapters use the shared Files device prompt. Generated device replays below verify selection, inspection, and deliberate editing on each OS. |
| DEV-002 | Implemented | The editor retains the native handle and uses an in-place storage adapter on Linux, macOS, Windows, and FreeBSD. The shared fault suite covers canceled, incomplete, and uncertain writes. [Storage architecture](architecture.md), [device faults](../crates/hiewbie-core/src/device/tests.rs). |
| DEV-003 | Implemented | The four adapters document geometry, alignment, checked offsets, permissions, sharing, flush, and failure semantics. The FreeBSD adapter explicitly reports advisory writes. [Storage architecture](architecture.md), [Capabilities]. |
| DEV-004 | Implemented | [N], [P]: ordinary file access needs no device adapter or device privileges. |
| DEV-005 | Implemented | The prompt requires an explicit path and shows geometry and access before adoption. Device replays verify that opening with write access, confirming F9, and reopening the edited device are separate actions. |
| DEV-006 | Implemented | [Capabilities], [Capability tests], [Runtime], [browser file-set acceptance](evidence/browser-file-set-parity-acceptance.md): native text/JSON output and the packaged browser capability panel expose unavailable devices, portable extensions, and the HEM adapter. Browser-local picker/download equivalents remain usable while raw-device and Windows HEM routes produce explicit diagnostics. All host targets retain baseline, pending evidence, and blocker metadata. |

| Device replay | Environment and revision | Observed result |
| --- | --- | --- |
| [Linux loop image](../scripts/linux_device_fixture.py) | GitHub x64 Linux runner at `334cf253`. [Native Linux job](https://github.com/stokaro/hiewbie/actions/runs/47917781669/job/146972649481) | Competing writer denied, cross-sector overwrite exact, Files device selection, canceled write retained, confirmed one-byte patch preserved the other bytes, and read-only reopen displayed the patch. Independently replayed in Ubuntu 24.04 x64 under QEMU full-system emulation with editor and Rust fixture from `7c75e4a3` and screen replay from `12771344`. |
| [macOS disposable disk](../scripts/macos_device_fixture.py) | Native Intel macOS 15.7.9 and Apple Silicon macOS 15.8.2 at `93c062f9a3c09312f00aac5c61bf811687c72c52`. [Native device reports](https://github.com/stokaro/hiewbie/actions/runs/47914241805) | Raw and block nodes read and reopened, competing access denied, canceled write left the backing image intact, confirmed exact patch, and ejected the generated disk. |
| [Windows disposable disks and volumes](../scripts/windows_device_fixture.ps1) | Native Windows Server 2022 build 20348 x64 and Windows build 26200 ARM64, both under ConPTY at `945b0c1a61237229b1eea9505c5b22358dfba6dc`. [x64 report](https://github.com/stokaro/hiewbie/actions/runs/47926374922/job/147003059436), [ARM64 report](https://github.com/stokaro/hiewbie/actions/runs/47926374922/job/147003059596) | Each report passed all 41 scenarios. The offline physical disk retained its exact payload on cancel and changed only the intended byte on confirmation. The busy FAT32 volume rejected write access. The locked volume flushed and reopened the exact edit, with the ordinary control file intact. The jobs exposed the artifact-validator gap addressed by [#357](https://github.com/stokaro/hiewbie/issues/357). |
| [FreeBSD qualifier] | FreeBSD 14.5 x64 and ARM64 under QEMU full-system emulation at `8f54253fdd2ec4ffd98b01d3e0ec139569b6a7c2`. | Generated GEOM memory disk selected in Files, advisory access shown, canceled write left the backing image intact, and confirmed patch flushed and reopened. Both release-baseline scenario sets passed. |

## EXT

The native and browser catalogs accept schema 4 single-file HXE
artifacts. Operations and key maps select host behavior. Plugins use ABI 1
for ordinary workflows or ABI 2 for resident views. The
[portable extension runs](evidence/portable-extension-runs.md) identify
the files and environments for 25 examples, including permission checks,
commands, formats and edit review. The [Wasm probe](adr/0008-wasm-plugin-runtime.md)
records the earlier research for #154. The current [extension roadmap](compatibility.md#extension-roadmap)
tracks HEM source compatibility and original DLL backends separately.

For native portable HEM execution, one versioned resource policy now covers
each raw module, aggregate raw input, primary-plus-peer count, guest
allocation budget, and guest address space. Version 1 settings can raise or
lower the default 16 MiB/file, 64 MiB/aggregate, nine-module, 64 MiB budget,
and 1 GiB address-space values within documented implementation ranges, with
exact SHA-256 overrides. Guest memory is zero-filled on demand and grows past
the budget only to hold modules at their preferred bases. F11, `--run-hem`, the
child's bounded reader, and runtime construction use the same snapshot and
report actionable failures. A dedicated redistributable fixture crosses both
former input ceilings, while the [sizing record](evidence/hem/portable-resource-sizing-macos-arm64.json)
keeps raw, mapped, configured, actual guest, process-RSS, and document size
distinct, and the qualification job checks the peak RSS of grown and 1 GiB
guests. The browser
does not claim enforcement until #517 supplies that path.

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| EXT-001 | Implemented | [Extensions]: bounded navigation and transformations with bundled operations and local binary HXE artifacts. [Wasm analysis]: native and browser F11 run the same read-only WebAssembly analysis modules, list their findings, and underline and label them in the views until the document changes, in a color that the module can choose (`f3_shows_the_colors_that_the_extension_chose`). The marks belong to the extension: user annotations keep priority and stay when the marks go. F4 keeps the findings as names and comments that show their extension, go into the sidecar, and never replace an entry of the user or of another extension (`comments_of_an_extension_stay_apart_from_the_users`, `names_of_an_extension_do_not_replace_a_name_of_the_user`, `the_nm_example_names_the_places_of_its_list`). A module can also build its own view: rows of text, each optionally tied to an analyzed range; the [mz-header example][Example plugins] lists DOS and PE header fields that go to their bytes. Parts of a row can have one of five styles, such as a heading or a warning, and the frontend chooses the color (`styled_rows_scroll_with_their_colors_and_the_selected_row_keeps_its_own`). A row can name a command from a short list (show in a view, mark a block, list references) that runs once on its range after the view closes. A row without a range can open a part of the editor, such as the file history, the search, the macros or the calculator (`a_row_without_a_place_runs_a_plain_command`, `browser_passes_a_plain_row_command_to_the_page_once`). An HXE with embedded `kind=key-map` changes the characters that keys type in Text and in the character column of Hex, one map at a time (`a_key_map_changes_typed_text_until_it_is_turned_off_or_unloaded`, `browser_types_through_the_key_map_that_is_on`); the [example key maps] have Russian and Ukrainian letters and box drawing characters. A module can also take printable keys and Enter in its view and answer with new rows, as the example does to fold its sections. With `input=document` a module reads any part of the open file, beyond 4 GiB too and with pending edits; the ZIP example lists an archive from its directory (`the_zip_example_lists_entries_past_4_gib_and_pages`). [Edit extensions]: a module with `capability=edit` proposes bytes that apply only after consent, in the native editor and the browser; once, allow/deny for the session, or saved until forgotten, per module artifact. `--run-extension` runs a module without a terminal and prints its report as text or JSON; it writes an edited copy only when a saved decision allows that module (`an_edit_leaves_the_process_only_with_a_saved_decision`). With `storage=private` a module keeps up to 64 KiB between runs, in the state directory or in browser storage, until the user removes it (`private_data_returns_in_the_next_session_until_f6_removes_it`, `browser_passes_private_data_to_the_page_and_back`). With `output=text` or `output=bytes` a module derives up to 16 MiB from its input, and the user saves it to a new file or a browser download, or adds it to the end of a file (`derived_output_goes_to_a_new_file_the_user_names`, `appending_replaces_the_file_with_a_complete_copy`, `derived_output_is_written_only_to_the_named_new_file`). With `argument=` lines a module asks for up to four checked values before a run, in a form or as command-line options (`an_extension_asks_for_its_values_and_remembers_them`, `browser_asks_for_the_values_an_extension_needs`, `values_come_from_the_command_line_or_the_manifest`); one of them can be a choice from a list (`a_choice_changes_with_the_arrows_and_takes_no_text`, `browser_offers_the_listed_values_of_a_choice`). F1 shows the help text of the manifest (`f1_starts_with_what_the_extension_says_about_itself`). A value can be a file of up to 1 MiB that the user names; the module gets its content and no path (`an_extension_gets_the_content_of_the_file_the_user_names`, `browser_keeps_the_file_the_user_chose_for_an_extension`). With `run=long` an analysis can take 10 minutes and shows its progress; Escape cancels it (`a_long_run_says_how_far_it_is_and_has_larger_limits`, `browser_shows_what_a_long_run_says`; the PTY and Chromium scenarios cancel a run over 4 GiB). A module can call a service of another loaded module, matched by name and version; the service gets only the request, and both share one budget and one cancellation (`services_match_by_name_and_version`, `a_service_runs_in_slices_on_the_limits_of_its_caller`, `an_extension_calls_the_service_of_another_one_while_it_is_loaded`, `browser_runs_an_extension_with_the_service_of_another_one`). With `reads=names` a module gets a copy of the names and comments on its input, with their virtual addresses (`an_extension_gets_names_with_offsets_in_its_input_and_addresses`, `names_come_from_the_sidecar_of_this_revision`, `browser_gives_the_names_to_a_module_that_reads_them`). With `reads=image` it gets the file's name, the view, and the mapped ranges and sections of an executable with their addresses (`an_extension_gets_the_file_the_view_and_the_places_of_an_image`, `an_extension_gets_file_offsets_for_the_sections_of_a_universal_member`, `browser_tells_a_module_about_the_sections_and_the_file_name`). Parts of a row can go to ranges of their own, and with `reads=view` a module fits its view to the window and draws it again after a resize (`the_parts_of_a_row_are_selected_with_the_keys_and_the_mouse`, `a_view_that_asks_for_its_size_fills_the_dialog_after_a_resize`, `browser_fits_a_map_into_the_page_and_opens_its_parts`). With `format=` lines F8 opens a module for files that it names by their bytes and in which the editor finds no executable header (`the_header_command_opens_the_extension_that_names_the_format`, `browser_offers_the_extension_that_names_the_format`). With `http=` lines a module sends HTTP requests to servers that its manifest names. Each one needs a decision of the user for that module and server: once, for the session, or saved until forgotten; on the command line a saved decision or `--extension-allow` (`a_request_waits_for_a_decision_of_the_user`, `a_request_needs_a_decision_about_its_server`, `a_request_goes_only_to_a_server_of_the_manifest`, and the PTY and Chromium scenarios with a local server). With `program=` lines a native module runs commands that its manifest names. The decision is for the module, the command and the program file, so a changed program asks again, and the program ends with the run (`nothing_runs_without_a_decision_about_this_program`, `a_program_ends_with_its_run`, `a_program_waits_for_a_decision_of_the_user`, `a_program_needs_a_decision_too`, `browser_refuses_a_program_and_the_module_goes_on`, and the PTY scenario). With `link=` and `writes=modified-time` a row opens a page in the web browser or sets the modification time of the open file, after a question each time and without a saved decision (`a_row_offers_only_what_the_manifest_declares`, `a_link_is_shown_before_a_browser_gets_it`, `a_row_changes_the_file_time_only_after_a_question`, `a_new_file_time_is_the_one_that_leaving_restores`, `browser_gives_the_page_a_link_and_keeps_the_results`, and the PTY and Chromium scenarios). [Portable extension workflows](evidence/portable-extension-runs.md#interface-and-lifetime) cover ABI 2 resident updates and protected actions within the documented limits. |
| EXT-002 | Implemented | [Extensions]: atomic block overwrite, read-only enforcement, undo, redo, and bounded reads use the shared core. [Wasm analysis] modules receive a bounded copy of logical bytes, or read the open document in pieces of at most 64 KiB that the instruction budget bounds. A change of the document ends the reads of a run (`a_document_module_reads_pending_bytes_of_one_revision`). Within a run it reads the bytes that it has replaced, if their number stays the same (`a_document_module_reads_the_bytes_it_has_replaced`). One module can show a field, mark it, lead to its bytes and correct them (`one_module_shows_marks_visits_and_corrects_a_field`). An [edit proposal][Edit extensions] is bound to the revision it read and stages one undoable edit. With `capability=resize` it can replace up to 256 ranges with more or fewer bytes as one command, and the review says that what follows moves (`a_confirmed_resize_replaces_ranges_as_one_undoable_command`, `browser_resizes_the_document_after_consent`); read-only, stale and rejected proposals change no bytes, dirty state or history. A canceled, failed, timed-out or late analysis keeps the marked block, cursor, mode and bytes, and the next run succeeds. An accepted row command runs exactly once; a canceled one does not run, and a changed document, a range outside the file, or an unsuitable view refuses it before anything moves (`row_commands_are_checked_before_anything_moves`). [Stale proposal regression](evidence/portable-extension-runs.md#formats-and-edits) checks retained redo and a subsequent accepted edit. |
| EXT-003 | Implemented | [Extensions]: schema 4 single-file HXE metadata grammar, validation, lifetime and limits are documented. [Wasm analysis]: the embedded plugin declarations, the edit and resize capabilities, private data, names, the sections and addresses of the open file, derived output, long runs, services, requests, programs, links, the file time, arguments, format signatures, plugin ABIs 1 and 2, guest feature list, report grammar, and resource limits are documented. [Fuzz] checks manifests, key maps, reports and host calls against independent models and runs arbitrary modules. The packaged editor runs the same module files in the FreeBSD and Ubuntu release guests ([build contract](build-and-release.md)). [Extension coverage] compares the interface with what HEM modules need. The [host acceptance record](evidence/extension-host-acceptance.md) has the evidence for each criterion of #82 and what it leaves out. |
| EXT-004 | Implemented | [Extensions]: native F11/Ctrl+N and browser Hem access, local registration, keyboard and mouse selection, and contextual errors. [Wasm analysis]: native and browser runs are cancelable and show a findings list and the module's view; a long run can show rows before it is done, and they stay when the user or a limit stops it (`a_stopped_analysis_keeps_what_it_showed`, `browser_keeps_what_a_stopped_analysis_showed`); the native view scrolls sideways and Tab switches between the view and the findings. In both frontends an extension can follow the cursor: it runs again after each move, marks its findings in a layer of its own, and leaves nothing behind when it is stopped, unloaded or fails (`an_extension_follows_the_cursor_until_it_is_stopped_or_unloaded`, `browser_extension_follows_the_cursor_until_stopped`). Both frontends pass keys to a module that accepts them; a canceled or failed answer keeps the rows (`a_failed_or_canceled_view_event_keeps_the_rows_and_stops_the_keys`, `browser_stops_the_keys_after_a_canceled_or_late_view_event`). A module can name function keys with a label, a description and a disabled state, which the bar and the help show (`the_function_keys_of_a_view_are_in_the_bar_and_in_the_help`, `browser_runs_the_function_keys_of_a_view`). Such a key can ask for a value over the view before the module gets it (`a_function_key_asks_for_a_value_over_the_view`, `browser_passes_a_value_with_a_function_key`). The browser selects one `.hxe`; native and browser loaders parse, hash and load the same complete artifact bytes. Native F11 loads the [extension directory][Installed extensions], lists manifests that failed, and supports F5 rescan and F8 unload. The native catalog places its informational footer below a divider and outside the keyboard and mouse targets (`the_extension_catalog_footer_stays_outside_the_selectable_list`). The [paired F11 comparison](evidence/extension-discovery.md) records 80×25 and 100×35 observations. The `1a55457a` discovery replay checks all three catalog routes, selection and return. Existing visual differences remain under #667. |
| EXT-005 | Implemented | [Original HEM workflows](#ext-005-original-hem-workflows) |
| EXT-006 | Implemented | The capability report distinguishes portable manifests from Windows HEM DLL support. The roadmap tracks HEM source/API compatibility separately. Modules [built from source](../examples/hem-modules/README.md) run through F11 and `--run-hem`. [Extensions], [HEM probe] |
| EXT-007 | Verified | The investigation recorded a defer decision with x64 native and x86 WOW64 loader evidence. [ADR 0011](adr/0011-portable-hem-runtime.md) accepts the narrow portable-runtime direction, ships one identity-independent restricted policy plus a separate exact-artifact qualification registry and same-target helpers in qualified Unix packages, retains explicit untested per-module matrix rows, and assigns the remaining production follow-ups. [ADR 0012](adr/0012-windows-hem-helper.md) records the implementation decision for Windows x64, a 32-bit helper process and gateway. The optional browser worker has two packaged Chrome scenarios under #517; broader browser and per-module platform qualification remain open. |
| EXT-008 | Implemented | [Extensions], [P], [Web test], [browser file-set acceptance](evidence/browser-file-set-parity-acceptance.md): terminal and browser load portable manifests and stage shared changes. Packaged Chromium exercises portable extensions before and after the capability panel; an archive with the opt-in HEM worker reports limited original-HEM support, while an archive without it reports unavailable. |

### EXT-003 and EXT-004 native plugin SDK

The [Native SDK ABI 1](../examples/native-plugin/README.md) runs a
same-target library from a Native SDK row in F11. The editor displays the
library path and digest before authorizing one run with the user's OS rights.
The worker receives a read-only document snapshot and returns a text report.
The [PTY replay](../scripts/replay_native_plugin_f11.py) passed on Linux
x86-64 and macOS ARM64, including denial, ABI mismatch, and recovery after
a worker crash. [F11-12](ux-deviations.md#f11-12) records the approved
native catalog workflow.
The snapshot unit test verifies that host reads include pending edits. The
remaining SDK services and platform qualification are tracked in [#253](https://github.com/stokaro/hiewbie/issues/253).

### EXT-006 HEM modules built from source

[`hem.h`](../crates/hiewbie-native-plugin/include/hem.h) has the calls of HEM SDK 0.54 for a module that is built for
the system of the editor. [`rebuilt_hem.rs`](../crates/hiewbie-native-plugin/tests/rebuilt_hem.rs) makes every call
from C and compares the layouts. [`rebuilt_hem_cli.rs`](../crates/hiewbie/tests/rebuilt_hem_cli.rs) runs the two
[examples](../examples/hem-modules/README.md) and a module that ends its process, and the PTY scenario
`rebuilt_hem_modules` runs one through F11 with a refusal, an approval, the review and a save. The workflow
[HEM source rebuild](../.github/workflows/hem-source-rebuild.yml) repeats the command-line runs on Windows, macOS and
Linux for x86-64 and ARM64, and builds the unchanged source of XorBlock 1.00 there.

### EXT-005 original HEM workflows

[F11 evidence](evidence/extension-discovery.md) at `1a55457a` checks the
helper-absent case and artifact admission. The
[corpus report](hem-corpus-results.md) includes the CURSOR fix at `5e01a543`.

The [author specification](https://www.hiew.ru/hem.html) describes native DLL
initialization and the gateway. The
[portable HEM research](../experiments/hem-loader/README.md) separately executes
generated packed ABI fixtures and unchanged PeEntryPointHere and XorBlock DLLs
through a recorded gateway subset on native interpreters and Chromium workers.
The original research decision retains a complete service matrix, the dynamic
XorBlock Win32 import matrix, one asynchronous prompt per original-module
invocation with accept/cancel/abort/timeout outcomes, and an in-guest callback
ABI fixture.

#### Windows helper and desktop

Production loading ships on Windows x64 and ARM64. A 32-bit helper process hosts
the DLL for F11 and `--run-hem` ([ADR 0012](adr/0012-windows-hem-helper.md),
`hem_cli`, `hem_tests`). The x64 records were compared with licensed HIEW 8.63
([evidence](evidence/hem/windows-helper-reference.json)). Native ARM64 CI runs
the generated fixture through F11, CLI, and the packaged editor.
`--capabilities` reports the backend as limited only when the corresponding
helper is present.

The
[packaged Windows ARM64 replay at `84373d01`](https://github.com/stokaro/hiewbie/actions/runs/49938749785/job/153940669871)
runs the unchanged XorBlock and PeEntryPointHere modules through the extracted
ARM64 editor's CLI and F11 in a GitHub-hosted Windows ARM64 VM. It checks
consent, denial, cancellation, reviewed bytes that match the licensed HIEW 8.63
result on the same input, separate saves after Undo and Redo, a helper failure
with a clean successor, and helper teardown.

The
[packaged ARM64 protocol](adr/0012-windows-hem-helper.md#packaged-windows-arm64-replay)
also passed at `8026a710`. The
[candidate record](evidence/main-candidate.md#notices-and-archive-integrity)
distinguishes the producer archive from the repacked ZIP and compares the two
executables. Neither run tested an interactive Windows desktop.

The [desktop ledger](evidence/hem/windows-qualification/README.md) contains
18 reports, 36 scenarios and 393 checks. All passed on Windows 10 IoT Enterprise
LTSC 2021, 21H2 build 19044.7943, on x64 at `eec8ebf5` and `4b54accb`.
[#574](https://github.com/stokaro/hiewbie/issues/574) covers
[EntropyAnalyzer](evidence/hem/windows-qualification/entropy-analyzer/README.md)
and [PInvoker](evidence/hem/windows-qualification/pinvoke-viewer/README.md) at
`eec8ebf5`. Those two reports record three scenarios in a non-elevated session.
The archived results apply to the modules, hosts and builds they identify.

#### Portable runtime and qualification

The isolated `hiewbie-hem-portable` crate pins the hiewbie-owned retrowin32
fork. Its child host keeps guest state outside the editor process and speaks the
same owned request/reply protocol as the Windows helper. The macOS, GNU/Linux,
and FreeBSD packages carry a same-target host, and normal F11 and `--run-hem`
startup select it. Their release guests verify the helper architecture,
capability status, and child protocol with an unqualified generated module.

Each
[Windows interpreter test job](adr/0011-portable-hem-runtime.md#host-matrix)
also builds the generated 32-bit ABI fixture and runs its attach, `Hem_Load`,
retained entry, HEM unload, `DLL_PROCESS_DETACH`, typed gateway, callback, and
clean-successor scenarios through the portable runtime.

Portable admission is identity independent. Every validated PE32 x86 HEM image
gets the same restricted HEM gateway, safe Win32 shim union, resource ceilings,
and host-authority denials. Thirty-seven exact public artifacts separately carry
qualification evidence and appear as **Qualified** in F11. Other validated
images are offered as **Best effort** in native Unix F11 and headless
`--run-hem` under the same restricted policy. F11 requires artifact-specific
consent. Invalid images and missing helpers remain unavailable.

CI replays
[70 profiles covering 37 artifacts](evidence/hem/portable-qualified-traces.json)
when the interpreter pin changes. It compares deterministic reached-operation
traces. New safe calls create evidence drift for review. An exact Kiewtai run
can select an unrecorded GIF parser, proving that qualification evidence does
not block a safe user scenario.

Generated unqualified probes verify that safe reads and proposed edits work
while ambient file, network, process, device, console, GUI, unknown-shim, and
dynamic-dependency authority fails visibly without changing the document.

The current logical document may be copied into one portable invocation under
its exact `GetData` path as a bounded private snapshot. A read-only editor
grants only reads, while direct writes and truncation in an editable run return
as one revision-bound proposal for review and undo without changing the host
path. Explicit text-dialog paths may carry bounded read-only input or
create-only output copies. A module may also create up to eight 4 MiB private
sibling files under simple names or the open-document name plus a safe suffix.
The parent checks every destination before publication. The child never opens
the host filesystem, and publication is complete and no-clobber after success.

The generated production fixture supplies every generated Menu line through a
bounded host-to-guest `_cdecl` callback while the shared Rust gateway is
suspended. Its first line reenters the same HiewGate once, and one
portable-child invocation shows two sequential host-owned dialogs through both
the headless adapter and native F11 without changing the document. A third
gateway depth and a second nested guest callback are rejected.

Before PE mapping, the portable child bounds path count, each image read,
aggregate raw image bytes, and then repeats the limits at the runtime boundary.
It gives initialization, each entry, and teardown a 120-second cumulative
active-execution budget and gives each typed gateway reply a separate 600-second
deadline. Expiry reports a stable diagnostic, ends only the child, and permits a
clean successor. Runtime regressions retire failed instances across
guest-memory, host-authority, gateway-I/O, gateway-call, reentry, scheduler,
interpreter, teardown, and malformed-loader failures, then prove a clean
successor.

#### Original module comparisons

[#609](https://github.com/stokaro/hiewbie/issues/609#issuecomment-7775629971)
qualified the macOS corpus. Thirty-four public-corpus variants pass end to end
on macOS arm64 and with x86-64 binaries under Rosetta 2 on Apple silicon,
including a real HEM-to-HEM provider call in one guest and the packed PE-Hints
workflow. Physical Intel Mac hardware, Linux, and FreeBSD per-module rows remain
untested. Direct or chained licensed-HIEW evidence covers every passing workflow
except PE-Tail's document-snapshot scenario, which remains independent-model
evidence until paired HIEW replay.

- The [MBYTES2 live clipboard replay](evidence/hem/mbytes2-live-clipboard.md)
  matches exact Byte-to-C text on the same generated block while HIEW is
  running.
- The [SVD CopyAs 1.00 paired replay](evidence/hem/svd-copyas-hiew-863.json)
  matches the marked-block C-byte clipboard text and six visible menu prefixes
  on the same generated input, with unchanged source bytes.
- The [SVD Hashes 1.02 paired replay](evidence/hem/svd-hashes-hiew-863.json)
  matches all four full-file and marked-block digests on the same public
  artifact and generated inputs, with unchanged source bytes.
- The [KBD_CYR console-hook replay](evidence/hem/kbd-cyr-portable.md) matches
  the native helper's `66` to `A0` key transformation, while the licensed HIEW
  8.63 Hex-edit run separately confirms the saved `A0` byte.
- The [CURSOR screen-hook replay](evidence/hem/cursor-portable.md) matches the
  native helper's three exact cursor-row attribute spans, with the licensed HIEW
  8.63 frame as independent visible evidence.
- The [SVD Keyhelp 1.02 paired replay](evidence/hem/svd-keyhelp-hiew-863.json)
  and
  [Taviso hiewkey 0.1 paired replay](evidence/hem/taviso-hiewkey-hiew-863.json)
  each select Ctrl+Backspace in licensed HIEW 8.63 and open file history on the
  same generated input. The portable guest returns the matching key record
  through the bounded owned protocol and leaves document bytes unchanged.
- The PE-SPLIT qualified replay matches all six files from the licensed HIEW
  8.63 run on the same generated input and leaves the source unchanged.
- The PE-WIN9X replay changes only the two expected PE32 version bytes and
  matches the licensed HIEW result on the same generated input.
- The PE_TAIL offset-704 dialog identifies the first section tail with the same
  text recorded from licensed HIEW 8.63 and the native helper. Its separate
  document-snapshot scenario is still unpaired.
- The [PE_TIME portable replay](evidence/hem/pe-time-portable-hiew-863.md)
  matches the HIEW/helper dialogs and the
  [paired HIEW 8.63 file-time oracle](evidence/hem/pe-time-mtime-hiew-863.json).
  The unchanged generated input receives its PE link time as its modification
  time. Canceled and read-only portable runs leave it unchanged.
- The [PE_RWE paired replay](evidence/hem/pe-rwe-hiew-863.json) confirms exactly
  four changed PE section characteristic bytes and the confirmation and success
  dialogs. The portable editor returns a reviewed copy while HIEW writes the
  original file directly.
- The [PE_TAILS paired replay](evidence/hem/pe-tails-hiew-863.json) confirms
  seven changed virtual-size bytes across four sections and the confirmation and
  success dialogs on the same generated input.
- The [PE_HINTS paired replay](evidence/hem/pe-hints-portable.md) confirms the
  two dialogs and verifies the import-hint indices from each host's export
  table. Native Windows and the portable emulator write different index values.
- LOCATE passes its generated-input saved-offset and comment checks.
- The [PE_OVL portable qualification](evidence/hem/pe-ovl-portable.md) compares
  Goto, Save, and Strip with the
  [paired HIEW 8.63 record](evidence/hem/pe-ovl-hiew-863.json) on the same
  generated input. The portable backend stages Strip for review instead of
  changing the source immediately.
- The [PE_ASLR paired replay](evidence/hem/pe-aslr-portable.md) confirms the
  COFF Relocations Stripped flag change at file offset `96`, both dialogs, and
  clean teardown on accepted, canceled, and read-only paths.
- PE-Hints reaches bounded `LoadLibraryExA`, isolated file locking, and a
  zero-size allocation probe during unpacking. GUI `MessageBoxA` and every
  unapproved Win32 service remain denied.

#### Browser and terminal coverage

The opt-in browser package has a dedicated restricted HEM
worker. Its packaged Chrome replay checks the exact PeEntryPointHere 1.05 and
XorBlock 1.00 artifacts against generated inputs, reviewed Undo/Redo edits,
and unchanged source files. A valid artifact outside those browser replays may
run as best effort under the same policy; a changed DOS-stub byte in the
PeEntryPointHere module exercises that path. The standard package excludes the
original HEM worker. F11 and the capability report distinguish a missing worker
from missing cross-origin isolation. The compiled `int3-to-nop.hxe` example
stages reviewed edits in both cases and after a worker load failure on the
same document. A generated module exercises a nested callback and two
editor-owned prompts in one browser invocation. The parent retires a stalled
worker after its active deadline and pauses that deadline during questions
and reviews. The [frontend qualification](evidence/hem/frontend-qualification-517.md)
records the tested platforms, artifact sizes, timings, memory and gateway traffic.

Native Unix F11 uses the same qualification distinction as the headless and
browser routes: a validated artifact with an unknown digest is selectable as
**Best effort** after its SHA-256-bound consent, under the same restricted
policy. A qualified digest changes the evidence label, not the available
authority. Invalid files and unavailable helpers remain unavailable.

The EXT-005 portable terminal evidence also covers nonblocking registration:
`portable_loading_is_visible_and_escape_stops_the_helper`
checks the visible stage, elapsed-time dialog, Escape, unchanged document and
return to F11, while
`canceling_a_loading_session_stops_the_child_without_waiting_for_it` checks the
process boundary itself. Native Windows keeps lending the console during load.

### Portable HXE examples

The #503 integration contributes commands from all 24 non-service examples;
#603 packages all 25 as schema 4 `.hxe` artifacts. `base64-decoder` is a service exercised by
`base64-text`. Both frontends place every contributed command in the shared
index and recompute
applicability at dispatch and reuse the existing argument, result, output,
edit-review and cancellation paths. The current argument coverage includes no
arguments, choices, numeric bounds, and a bounded file. Native installed
commands are discovered without opening F11, and their top-level forms and
results close to the editor instead of exposing the legacy catalog (#549).
The browser additionally exposes declared `main` and `context` placements in
its Tools and byte/instruction menus. A unique unreserved shortcut dispatches
the same command, while built-ins, explicit aliases, and duplicate-suggestion
diagnostics keep shortcut ownership explicit (`command-menu`).
ABI 2 then adds invocation and
context imports, subscribed replacement updates, and one nonmodal resident
view owned by the host. `byte-map` and `entropy-map` fill that view from its
current geometry; `same-bytes` follows cursor and revision changes until the
view is closed. Wide native terminals and browsers keep the editor and view
beside each other, while a narrow native terminal switches focusable pages.
Rows support keyboard and pointer selection, Enter and double-click navigation,
and printable guest actions. Plain Escape keeps its close action when it first
cancels an unfocused resident redraw (#538), while Ctrl+C cancels the redraw
without closing the view. The focused regressions include
`installed_version_three_command_runs_without_opening_f11_and_unload_removes_it`,
`version_three_command_uses_the_browser_command_index_contract`, the native
resident-map, entropy-map, and same-bytes scenarios, and their corresponding
browser tests. The [current inventory](../examples/plugins/inventory.json)
covers 30 examples. Each has one HXE module, a README, a deterministic
scenario and a [native recording set](plugin-demos.md). The
[inventory check](../scripts/check_plugin_examples.py) verifies the artifact
names, metadata, recording identities and file digests.
[ADR 0013](adr/0013-integrated-plugin-workflows.md) is Accepted.
The [ten-target execution record](evidence/hxe-785.json) covers the original
25 examples. It predates `banked-map`, `chip8-decoder`, `header-fields`,
`opcode-table` and `tile-pixels`. The [F11 comparison](evidence/extension-discovery.md)
separates the catalog from original module execution. The [release report](evidence/main-candidate.md)
is from `8026a710` and covers the 29 examples of that commit, all but `opcode-table`.

## TEST

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| TEST-001 | Implemented | [P], [Recording], [Observation]. The PTY runs mode choice, source-byte restore, entry/VA Goto, Code branch/return, byte edit and save. The [shared P0 replay](evidence/shared-p0.md) checks native, headless and packaged browser outcomes for KEY-002 and TEST-011. The [paired function keys](evidence/hiew-8.63-windows-function-key-sweep.json) compare selected HIEW 8.63 and hiewbie behavior on Windows. |
| TEST-002 | Implemented | [N], [P]: discard checks expected bytes and mtime on generated ordinary files. |
| TEST-003 | Implemented | [N], [P]: exact persisted byte changes; reopen via file reads. |
| TEST-004 | Implemented | [Patch preview] and [Assembly UI] exercise invalid and oversized encodings with exact unchanged bytes, dirty state, or undo history checks. |
| TEST-005 | Implemented | [Review cases] passed exact branches at four PCs per profile, including reviewed spans and Undo/Redo. [Assembly replay] and [Windows prompt replay] cover save and reopen. Tested at `98737ece`. |
| TEST-006 | Implemented | [Identical host inputs on each target and both universal slices](#test-006-identical-host-inputs) |
| TEST-007 | Implemented | [N], [C], [F], [A], [T], [Large-file budgets]: real Unix sparse files, synthetic 1 TiB format sources, and large-offset code windows. The [RISC-V qualifier] navigates a sparse file beyond 4 GiB in the terminal. Focused Unix regressions cover 16 MiB insertion/deletion and shifted overwrite with exact sparse replacement. The fast and scheduled native resource tiers add measured Goto and viewport latency, bounded RSS, 16 MiB copy/move across 4 GiB, Undo/Redo, save, exact reopen, and physical-allocation limits. |
| TEST-008 | Implemented | [C], [T], [Large-file budgets]: chunk-boundary literal matches in both directions, bounded source work, published progress, responsive cancellation, and [native PTY search replay][Search replay]. Fast and scheduled fixtures enforce search-progress and one-second Escape budgets. [Retained native measurements](evidence/native-repetitive-search-cancellation.json) cover 4,096-byte masked Hex and UTF-16LE Text searches on 64 and 512 MiB repetitive inputs, plus restored view and unchanged source bytes. Current trials time the interrupted query and its retry separately. They repeat the short query after resubmitting its F7 prefill. |
| TEST-009 | Implemented | [C], [T], [Block export], [Block replay], [Windows prompt replay], [Web test]: overlapping overwrites and history, reversed marks, fixed range search, export cancellation, exact raw output and append. The translated export test covers bounded chunks, pending edits, and preservation of existing bytes outside the destination range. [Structural tests] and [Structural replay] cover EOF, shifted patches, provenance and exact structural saves. The native PTY checks F3 and Backspace on pending and saved insertions against the Windows reference observation. [Block transfer tests] cover overlapping transfers, no-op history, checked ranges, and source faults. Packaged Chromium checks insertion, deletion, explicit block-copy placement, Undo/Redo, exact length-changing download, unchanged input, and independent `.hbp` reconstruction. [Block fill replay] and core tests cover canceled checks, faults, history, and exact save. [Block import tests] cover exact 16 MiB undo/redo/save, alias rejection, conflicts, and late cancellation. [Block export] streams a 16 MiB repeating fill through Undo/Redo, cancelable raw export, and exact save. Native Windows covers structural delete plus overlapping Decode copy and no-op move. [P] covers the broader Decode transfer matrix, previous-file import, and successful sparse transfers crossing 4 GiB. The [operation matrix at 17c3c269](evidence/block-output-rows.md) links the independent byte model, EOF, no-op and failure tests, both successful sparse reopens, native XOR outside a reversed mark, and packaged Chromium downloads. |
| TEST-010 | Implemented | [F], [D], [A], [ACLI], [Fuzz]: generated malformed/truncated formats, arithmetic overflow, overlaps, zero-fill and unmapped VAs; native/WASM corpus replay and separately budgeted coverage-guided CI. No exhaustive or complete-conformance claim. |
| TEST-011 | Implemented | [P], [T], [Cursor replay], [Dialog observation]: F-keys, Ctrl, paste, resize, cleanup, and native cursor focus. `pty_smoke::legacy_function_key_layers` sends all 48 plain, Shift, Alt and Ctrl function-key sequences of a legacy VT through a Unix PTY, checks each decoded key and its bytes in the key report, and checks the restored terminal modes. The Windows [function-key sweep](evidence/hiew-8.63-windows-function-key-sweep.json) presses the same 48 chords as Win32 key records in a raw ConPTY in eighteen editor states at 80×25 and 100×35, one editor process per chord. [Modifier coverage](adr/0002-terminal-input.md#modifier-input-and-fallback) includes a legacy PTY and a Windows console replay. Unix PTY exercises external job control, termination, and resizing during file replacement. Windows x64 ConPTY covers Search resizing and Ctrl+C/Ctrl+Break while Search is open. The [detached ConPTY host] also runs the native prompt and screen-copy scenarios and the render, input, and replacement fault regression from redirected Windows streams. [Windows x64 minimum] records a native build 17763 run with 33 passed scenarios, no skipped result, and three consumed resize requests. Terminal.app, iTerm2, Kitty and Windows Terminal run their replays in windows ([terminal acceptance record]). [698d2c45 · enhanced PTY, pending bytes, and shell restoration](evidence/terminal-acceptance.md#contextual-key-checks-for-665) passed on macOS arm64. Physical keys in Terminal.app 488.9 and iTerm2 3.7.10 were [recorded on macOS 27.2.1](evidence/terminal-acceptance.md#physical-keys-on-macos). Physical keys in Windows Terminal 1.25 were [recorded on Windows 10 21H2](evidence/terminal-acceptance.md#physical-keys-in-windows-terminal). Every Windows replay fails if a key press waits for the shell after exit, and in Windows Terminal cmd.exe reads the key typed after F10 ([input after exit](evidence/terminal-acceptance.md#input-after-exit-in-windows-terminal)). |
| TEST-012 | Implemented | [A], [T], [ACLI]: malformed formats, unknown machines and unavailable decoding retain raw inspection/editing; explicit profile override can decode raw bytes. |
| TEST-013 | Implemented | [N], [T], [Storage]: Child-process termination verifies recovery and corruption rejection around replacement, and injected I/O failures exercise exact retries across commit boundaries. An interposed libc `read` delay exercises the synchronous viewport on macOS and Linux hosts. Generated ACL fixtures cover Linux POSIX entries, ordered macOS ACEs, inherited staging permissions, and late ACL conflicts. The FreeBSD guest includes UFS fixtures for user xattrs, both ACL brands, and ownership refusal. NTFS fixtures cover named streams, DACL and inheritance, integrity-label refusal, sharing violations, and late conflicts. [Linux ext4, XFS and Btrfs VMs and FreeBSD UFS and ZFS VMs][Restart] lose power at each save boundary, at the fallback publication boundaries, and after recovery; volatile device-cache loss and other filesystems and mount options are not measured. The [fault matrix](evidence/save-recovery-boundaries.md) includes the `16e573c5` ext4 workflow results, the `8b502cb1` local ext4, XFS and Btrfs results, the `d6e00e66` and `1e96dee9` FreeBSD UFS and ZFS workflow results, the `2ab14ccc` Linux and FreeBSD workflow results for the fallback cleanup, the `6d10e9d0` FreeBSD UFS results with a renumbered disk, and the `f98e78b3` simulated device and two-interruption tests. APFS and NTFS had no guest. On 2026-12-19 the owner accepted these unmeasured cases as a [documented limit](adr/0001-document-storage.md#accepted-limit) of this requirement ([#901](https://github.com/stokaro/hiewbie/issues/901)). See [EDIT-018](adr/0001-document-storage.md#hidden-metadata-and-separate-output) for hidden metadata. |
| TEST-014 | Implemented | [Packaged editor checks for all eleven candidate archives](#test-014-packaged-editor-checks) |

### TEST-006 identical host inputs

[F], [D], [A] and [ACLI] check interpretation of executable images.
[#1089](https://github.com/stokaro/hiewbie/issues/1089) added the
[same generated files](build-and-release.md#identical-images-on-every-host)
to package qualification. At `8026a710` all
[16 results](evidence/main-candidate.md#identical-inputs) passed for
x86 PE32, ARM64 Mach-O and x86-64 ELF. These results include both
universal slices and the additional Linux ARM64, Windows ZIP and
browser runs. The [RISC-V qualifier] and [FreeBSD qualifier] also run
their Decode checks. [TERM-001](#term-001-target-execution) identifies
the VM and emulation limits.

### TEST-014 packaged editor checks

The [main candidate](evidence/main-candidate.md) at `8026a710` passed
`verify-release` in CI and again after download. A fresh copy of the
[published release](evidence/main-candidate.md#published-files) produced
the same verification report. All eleven packages
passed [launch, edit and reopen](evidence/main-candidate.md#open-edit-save-and-reopen)
and [notice checks](evidence/main-candidate.md#notices-and-archive-integrity).
These include the final Windows ZIPs and both macOS universal slices.
The [RISC-V qualifier] and [FreeBSD qualifier] exercise the inspected
executables from their archives. [Candidate run 50378645827] is the
earlier branch result.

The [Web test], [browser acceptance](evidence/browser-core-parity-acceptance.md)
and [browser version qualification](evidence/browser-version-qualification.md)
exercise the same ZIP in current Chrome and Chrome 120.0.6099.109 on
Linux x64. They cover startup, modes, Goto, branch and return, keyboard
alternatives, focus, paste, resize, exact downloads and reopen, unchanged
inputs and static-only requests. The browser also exercises isolated
file workers, file-set search and reviewed replacement, Text profiles,
encoded and masked searches, Calculator and PE, ELF and Mach-O files,
including universal images. Tests cover immediate nibble edits without
viewport remounting, structural edits, checked block transfers, exact
logical-copy streaming and independent portable-patch verification.

[#98](https://github.com/stokaro/hiewbie/issues/98) records the separate
[verification of the downloaded release](evidence/main-candidate.md#published-files).

[RISC-V qualifier]: build-and-release.md#linux-risc-v-release-candidate
[FreeBSD qualifier]: build-and-release.md#freebsd-release-candidates
[JumpTable replay]: evidence/native-jump-table.cast
[Registered history observation]: evidence/hiew-8.63-windows-navigation-history.json
[Navigation return tests]: ../crates/hiewbie-core/src/navigation_tests.rs
[Navigation return replay]: evidence/native-navigation-return.cast
[Printed block observation]: reference/hiew-8.63.md#printed-blocks-and-previous-file-imports
[Structural confirmation observation]: reference/hiew-8.63.md#structural-edit-confirmations

## Evidence index

The [integer tests][Integer tests] and [native replay][Integer replay] cover
checked field widths, byte orders, source-read failure, one-step undo/redo,
and exact saved bytes for the `EDIT-005`, `EDIT-008`, and `EDIT-009` subsets.
For `UI-005`, `UI-010`, and `KEY-002`, the [native tests][T] compare catalog
availability and numeric writes with the function keys and editor dispatch.
The generated [PTY scenario][P] cancels a named bit editor and completes
the pending Hex byte before saving.
This integer replay covers ordinary files. See the [block transfer
tests][Block transfer tests] and the [device replays](#dev) for separate
coverage. It does not establish a paired original-runtime comparison.

For `ASM-004`, `ASM-005`, `EDIT-008`, and `EDIT-009`, the [Chromium replay][Web test]
checks that reviewing an encoding leaves the edit clean, a longer encoding
asks before it overwrites the next bytes, and padding is explicit. It confirms one undoable x86
overwrite and an aligned AArch64 branch and NOP, then checks the exact downloaded
bytes and the unchanged source file. The browser session tests reject a reviewed
patch after the cursor moves. The [assembly span paste replay](evidence/prompt-paste-boundaries.json)
also checks the `TERM-009` boundary for a reviewed span. Invalid clipboard data
preserves the draft, selection, and existing preview. A pasted valid span
requires Review before Apply can stage bytes.

For `ASM-001`, `ASM-002`, `ASM-006`, and `ASM-008`, the [CLI tests][ACLI]
exercise read-only encoding with `--assemble`. They compare AArch64 branch,
literal and page-relative output across checked raw and mapped addresses,
including ELF files of both data byte orders. The [AArch64 Assembly] corpus
compares carry, conditional, and bitfield forms with independent LLVM words.
The [native PTY replay][P] and [Chromium replay][Web test] check the same
conditional-select alias and cancel the preview before applying a different word.

For `KEY-005`, `KEY-006`, `ASM-003` through `ASM-005`, and `EDIT-009`,
the [Windows prompt replay] sends native key records to an x64 MSVC build in
80×25 ConPTY on Windows Server Core LTSC 2022. Generated x86-32 and AArch64
inputs cover contextual F2 and Enter, canceled alternative review, explicit
span widening and padding, Alt+F2 NOP fill, Undo and Redo, and exact F9
persistence. The x86 replay verifies the assembler seed after ReLoad,
read-only refusal, and discarding a staged patch with unchanged source bytes
and timestamp. The harness also verifies restoration of the primary screen
and inherited input mode.

For `KEY-008` and `MACRO-002`, the [native PTY replay][P] records the
accepted x86 encoding at a mapped address, including Undo and Redo, and checks
exact headless playback and explicit persistence. The [Windows prompt replay]
records a short x86 overwrite in the terminal and checks exact headless bytes
after discarding the original transaction. The [CLI replay][ACLI]
checks a recorded AArch64 branch and NOP, and rejects a changed byte in the
reviewed span outside the initial sample. Chromium replays a reviewed x86
overwrite, checks exact download and one-step undo, and rejects changed bytes.

For `SEARCH-002`, the [native PTY replay][P] verifies new Text searches
after Ctrl+End. A backward query includes the last page, a forward query
starts at the visible origin, and repeat is independent of Goto. The same
replay verifies exact repeat offsets and first visible rows after scrolling,
boundary resets, and a repeat in the direction of a canceled draft. The
[paired Windows replay](evidence/hiew-8.63-windows-search-text-scroll.json)
checks vertical motion from the displayed first row and centering after a
backward query from the last page or a backward repeat.

For `SEARCH-001/002`, the [paired Windows span replay](evidence/hiew-8.63-windows-search-spans.json)
checks exact overlap, wildcard spans crossing 64 KiB boundaries, both clipped
block endpoints, Unicode OEM alignment, and Escape during an active scan.
Hiewbie follows the registered editor on
[replacing the mark](ux-deviations.md#h07-04) and
[stopping a backward scan](ux-deviations.md#h07-05). Native PTY tests
check 1FFFFh inside the replacement block, a subsequent miss at 20002h,
and repetition of interrupted exact and masked scans on a sparse file.
Terminal unit tests preserve the exact Hex query when UTF-8 conversion
would be invalid.

The [H19 mask replay](evidence/code-assembly-search-acceptance.md#decode-instruction-masks)
covers #79, #210 and #1142. Decode matches the full instruction spelling,
including a return separator and branch target marker. The core records the
actual source span even when the next match has a different length. The
[reference controls](reference/hiew-8.63.md#decode-mask-input) distinguish
Ctrl+Enter from plain Enter and Decode from Hex on the same input.
Repeat permits overlapping sequences and stops quietly at the final row.
[H19-01](ux-deviations.md#h19-01) records the approved direction rule.
From 08h the backward mask selects 07h then 03h. The forward control
selects 09h then 0Dh in both editors.

For `SEARCH-001` and `SEARCH-002`, the [native instruction-search replay][P]
assembles an x86-32 slash sequence, checks three hits with different stored
branch displacements, cancels an active scan, and repeats the prior accepted
search. It verifies that history recall assembles the source at the current
address, excludes the canceled scan, and preserves the generated file's bytes
and modification time. This run covers the Unix PTY path for `UX-CODE-02`.
The [Windows ConPTY prompt suite](../scripts/windows_prompt_smoke.ps1) checks
the same x86-32 fixture at 80×25, including Escape during a running scan,
history recall, and reverse continuation through Alt+F7 and Shift+F7. Terminal
regressions recover the selected near and short x86 forms when reopening Search
or recalling history at an address outside short-branch range. They verify the
recomputed near displacement, the short displacement placeholder, and identical
search targets before and after recall. The Windows suite also reopens and
recalls the near query after moving to its farthest hit.
The [Chromium replay][Web test] finds the same x86-32 sequence, repeats through
Shift+F7, cancels a different instruction scan, and resumes the accepted query
with the Search dialog's repeat button. Both controls use the core's saved
query and continuation position.
The headless instruction-search CLI uses the same bounded matcher and reports
the physical offset and exact length of each match. Its regressions cover
forward and backward repeat, byte stepping, half-open ranges, a sequence
crossing a read step, and an AArch64 branch in both ELF data byte orders.

[C]: ../crates/hiewbie-core/src/tests.rs
[Integer tests]: ../crates/hiewbie-core/src/command/integer_edit.rs
[Integer replay]: evidence/integer-edit.cast
[Help row replay]: evidence/document-help-goto.cast
[Function bar replay]: evidence/native-function-bar.cast
[F]: ../crates/hiewbie-core/src/formats/tests.rs
[ELF records]: elf-structures.md
[ELF parser]: ../crates/hiewbie-core/src/formats/elf_structure_tests.rs
[ELF navigation]: ../crates/hiewbie-core/src/elf_structure_navigation_tests.rs
[Compressed ELF tests]: ../crates/hiewbie-core/src/compressed_section_tests.rs
[ELF CLI]: ../crates/hiewbie/tests/elf_structures_cli.rs
[ELF loader]: ../crates/hiewbie-core/src/symbols/elf_dynamic_tests.rs
[Symbol CLI]: ../crates/hiewbie/tests/symbol_cli.rs
[ELF replay]: evidence/elf-structures.cast
[Mach-O]: ../crates/hiewbie-core/src/formats/macho_tests.rs
[TE]: ../crates/hiewbie-core/src/formats/te_tests.rs
[Header replay]: evidence/hiew-8.63-windows-header-workflows.json
[Records]: format-records.md
[PE/ELF acceptance]: evidence/pe-elf-loader-acceptance.md
[PE directories]: format-records.md#pe32-and-pe32
[PE replay]: evidence/pe-directories.cast
[Structure commands]: ../crates/hiewbie-core/src/structure_navigation_tests.rs
[Structures UI]: ../crates/hiewbie/src/terminal/structure_tests.rs
[Structures CLI]: ../crates/hiewbie/tests/structures_cli.rs
[DOS]: ../crates/hiewbie-core/src/formats/dos_tests.rs
[DOS replay]: evidence/native-dos.cast
[NE]: ../crates/hiewbie-core/src/formats/ne_tests.rs
[NE replay]: evidence/native-ne.cast
[NetWare]: ../crates/hiewbie-core/src/formats/netware_tests.rs
[NetWare replay]: evidence/native-netware.cast
[Structures replay]: evidence/format-structures.cast
[D]: ../crates/hiewbie-core/src/instructions/tests.rs
[A]: ../crates/hiewbie-core/src/analysis_tests.rs
[S]: ../crates/hiewbie-core/src/symbols
[SN]: ../crates/hiewbie-core/src/symbol_navigation_tests.rs
[ST]: ../crates/hiewbie/src/terminal/symbol_tests.rs
[SCLI]: ../crates/hiewbie/tests/symbol_cli.rs
[N]: ../crates/hiewbie/tests/persistence.rs
[T]: ../crates/hiewbie/src/terminal/tests.rs
[CLI]: ../crates/hiewbie/tests/cli.rs
[ACLI]: ../crates/hiewbie/tests/analysis_cli.rs
[P]: ../scripts/pty_smoke.py
[Lifecycle faults]: ../scripts/pty_lifecycle_faults.py
[Windows prompt replay]: ../scripts/windows_prompt_smoke.ps1
[detached ConPTY host]: ../scripts/run_conpty.ps1
[Web editor]: ../web/README.md
[Web test]: ../scripts/web_smoke.mjs
[PH]: ../scripts/test_pty_smoke.py
[Block observation]: evidence/hiew-8.63-windows-blocks.json
[Block export]: ../crates/hiewbie/tests/block_export.rs
[Block replay]: evidence/block-workflow.cast
[Block fill observation]: evidence/hiew-8.63-windows-block-fill.json
[Block fill replay]: evidence/block-fill.cast
[Structural replay]: evidence/structural-edits.cast
[Structural tests]: ../crates/hiewbie-core/src/document/structural_tests.rs
[Calculator observation]: evidence/hiew-8.63-windows-calculator.json
[Calculator replay]: evidence/calculator.cast
[Calculator tests]: ../crates/hiewbie-core/src/calculator_tests.rs
[Calculator contract]: calculator.md
[Cursor replay]: evidence/native-cursor.cast
[Screen replay]: evidence/native-screen.cast
[Dialog observation]: evidence/hiew-8.63-windows-dialogs.json
[Screen differences]: evidence/hiew-8.63-windows-screen-differences.json
[Hex observation]: evidence/hiew-8.63-windows-hex.json
[Help observation]: evidence/hiew-8.63-windows-help.json
[Files observation]: evidence/hiew-8.63-windows-files.json
[Files replay]: evidence/files.cast
[Argument startup replay]: evidence/native-argument-startup.cast
[File lifecycle replay]: evidence/native-file-lifecycle.cast
[Stored Files paths replay]: evidence/native-files-paths.cast
[History input replay]: evidence/native-history-info.cast
[File picker tests]: ../crates/hiewbie/src/terminal/file_picker/tests.rs
[Files cells]: ../crates/hiewbie/src/terminal/file_picker/tests.rs
[Files continuation]: evidence/files-continuation.cast
[History observation]: evidence/hiew-8.63-windows-history.json
[History replay]: evidence/file-history.cast
[Bookmark observation]: evidence/hiew-8.63-windows-bookmarks.json
[Bookmark replay]: evidence/bookmarks.cast
[Decode observation]: evidence/hiew-8.63-windows-decode.json
[Decode operand observation]: evidence/hiew-8.63-windows-x86-operands.json
[x86 Decode coverage]: x86-decode-coverage.md
[Raw row observation]: evidence/hiew-8.63-windows-x86-raw-rows.json
[Reference observations]: evidence/hiew-8.63-windows-references.json
[Decode replay]: evidence/decode.cast
[Text observation]: evidence/hiew-8.63-windows-text.json
[Search replay]: evidence/search-repeat.cast
[Held Shift replay]: evidence/held-shift-search.cast
[Encoded search replay]: evidence/native-encoded-search.cast
[Search controls replay]: evidence/native-search-controls.cast
[Text entry replay]: evidence/text-character-edit.cast
[Strings tests]: ../crates/hiewbie-core/src/strings_tests.rs
[Strings UI]: ../crates/hiewbie/src/terminal/strings_tests.rs
[Strings replay]: evidence/native-strings.cast
[Strings mouse tests]: ../crates/hiewbie/src/terminal/strings_mouse_tests.rs
[Strings mouse replay]: evidence/native-strings-mouse.cast
[Mouse command model]: reference/hiew-8.63.md#mouse-command-model
[Mouse observation]: evidence/hiew-8.63-windows-mouse.json
[Encoded strings replay]: evidence/native-encoded-strings.cast
[Text block export replay]: evidence/native-text-block-export.cast
[Base replay]: evidence/native-display-base.cast
[Base observations]: reference/hiew-8.63.md#display-base
[PE Goto tests]: ../crates/hiewbie-core/src/pe_navigation_tests.rs
[PE Goto replay]: evidence/native-pe-goto.cast
[Recording]: evidence/executable-analysis.cast
[PE header replay]: evidence/executable-analysis.cast
[ELF metadata cancellation replay]: evidence/elf-metadata-cancel.cast
[Storage]: adr/0001-document-storage.md
[Restart]: adr/0001-document-storage.md#restart-qualification
[Large-file budgets]: evidence/large-file-resource-budgets.md
[Input]: adr/0002-terminal-input.md
[terminal acceptance record]: evidence/terminal-acceptance.md
[Observation]: evidence/hiew-8.63-windows-observation.json
[Build]: adr/0003-build-targets.md
[Windows x64 minimum]: evidence/windows-x64-conpty-1809.json
[release candidate workflow]: build-and-release.md#release-candidates
[Candidate run 50378645827]: https://github.com/stokaro/hiewbie/actions/runs/50378645827
[Runtime]: build-and-release.md
[Capabilities]: capabilities.md
[Capability tests]: ../crates/hiewbie-core/src/capabilities_tests.rs
[Fuzz]: fuzzing.md
[Review cases]: evidence/assembly-review-acceptance.md
[Assembly]: x86-text-assembly.md
[AArch64 Assembly]: aarch64-text-assembly.md
[ARM Assembly]: arm-text-assembly.md
[Patch preview]: ../crates/hiewbie-core/src/command/assembly_patch_tests.rs
[Assembly UI]: ../crates/hiewbie/src/terminal/assembly_tests.rs
[Assembly replay]: evidence/native-assembly.cast
[AArch64 Decode coverage]: aarch64-decode-coverage.md
[Analysis]: adr/0004-analysis-backends.md
[Symbols]: adr/0005-symbol-navigation.md
[Commands]: commands.md
[README]: ../README.md
[Reference]: reference/hiew-8.63.md
[Patch format]: patch-format.md
[Patch core tests]: ../crates/hiewbie-core/src/patch/tests.rs
[Patch native tests]: ../crates/hiewbie/tests/patch_export.rs
[Patch UI tests]: ../crates/hiewbie/src/terminal/patches_tests.rs
[Patch verifier]: ../scripts/test_patch_verify.py
[Patch replay]: evidence/native-patches.cast
[Universal signature review]: evidence/universal-macho-signature-review.json
[Universal signature replay]: evidence/native-universal-signature.cast

- [Core unit/command/search tests][C]
- [Generated format/mapping fixtures][F], [decoder fixtures and bounded corpora][D], and [shared analysis/navigation regressions][A]
- [Symbol reader fixtures][S], [generation/navigation commands][SN], [symbol dialogs][ST], [symbol CLI][SCLI], and [symbol PTY recording](evidence/symbol-navigation.cast)
- [Native persistence and sparse-file tests][N] and [adapter fault tests](../crates/hiewbie/src/file.rs)
- [Key/rendering tests][T], [built CLI tests][CLI], and [executable-analysis CLI tests][ACLI]
- [Real Unix PTY scenarios][P], [PTY-harness regressions][PH], [initial editor recording](evidence/native-editor.cast), and [PE analysis recording][Recording]
- [Storage guarantees and limits][Storage], [input behavior][Input], [build strategies][Build]
- [Selected readers/decoders, limits and remaining analysis decisions][Analysis]
- [Versioned original-documentation audit and open differential scenarios][Reference]
[Block transfer tests]: ../crates/hiewbie-core/src/document/transfer_tests.rs
[Block import tests]: ../crates/hiewbie/tests/block_import.rs
[Block transfer observation]: evidence/hiew-8.63-windows-block-transfer.json
[Block transfer replay]: evidence/native-block-transfer.cast

[Extensions]: adr/0007-extension-boundary.md
[Wasm analysis]: adr/0008-wasm-plugin-runtime.md#production-analysis-abi
[Installed extensions]: commands.md#installed-extensions
[Edit extensions]: commands.md#edit-extensions
[Example plugins]: ../examples/plugins/README.md
[example key maps]: ../examples/key-maps/README.md
[Extension coverage]: extension-coverage.md
[HEM probe]: ../experiments/hem-loader/README.md

[PE checksum repair]: commands.md#pe-checksum-repair
[sparse PE fixture]: ../crates/hiewbie/tests/pe_checksum.rs
