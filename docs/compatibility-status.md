# Compatibility implementation ledger

This ledger retains every requirement ID from [compatibility.md](compatibility.md).
It covers native byte editing, executable analysis and selected symbol tables. Full
HIEW parity remains the goal. **Implemented**
means the stated initial behavior exists with the linked regression evidence;
**Partial** means only the recorded subset exists; **Planned** means no application
implementation is claimed. Actual platform results belong to the identified
commit's CI runs. No row is promoted to cross-platform **Verified** by configuration
alone. A [versioned Hiew 8.63 comparison][Reference] and selected Windows runtime
[observations][Observation] are recorded; neither establishes full runtime parity.

Current fixtures are generated in the linked tests: byte vectors, PE/ELF/Mach-O/TE
images, instruction encodings, temporary files, Unicode paths, sparse sources,
and PTY input. Workspace tests, native builds, real PTY scenarios, PTY-harness
regressions and integrated `wasm32-unknown-unknown` core compilation provide
separate evidence. The implementation PR and CI record actual commands, test
totals and available native-host results for each identified commit.

The [build strategy][Build] retains six native CI targets. The
[RISC-V qualifier] and [FreeBSD qualifier] exercise their extracted native
tarballs under RISC-V, x64, and ARM64 emulation.
The packaged [browser editor][Web editor] has a [Chromium replay][Web test]
with local import, shared commands, and an exact patched download. Full release
packaging remains open. M0-M2 remain partial; M3-M6
and the parent epic remain open.

The [capability catalog][Capabilities] reports compiled implementation scope
separately from the [per-artifact evidence contract][Runtime]. ISA-005–ISA-008
below are completed **tracked/evaluated roadmap outcomes**, as specified by
their requirement rows; their optional decoders and assemblers remain
unavailable. [Fuzzing][Fuzz] adds deterministic native/WASM corpus replay and
separate bounded coverage-guided campaigns, not a format-conformance claim.

## UI

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| UI-001 | Implemented | [A], [T], [P], [Observation]: Text/Hex/Code share the document and cursor; the observed original preserves position across Enter cycling. |
| UI-002 | Partial | [T], [P], [Commands], [Reference], [Observation]: separate F4 choice/Enter cycle, edit restores, Shift+F7 and Code/header/profile bindings. Visible function slots fill the bar above 80 columns. [Function bar replay] exercises a resized bar and dispatch from the rendered Hem slot. The macOS bar and Help use the `C-n` shortcut caption for Hem. Cmd+Up and Cmd+Down reach Ctrl+Home and Ctrl+End in the macOS document view and edit states. The full modifier and command matrix remains unverified. |
| UI-003 | Partial | [T], [ACLI], [Hex observation]: Raw/PE Hex title and access states, VA/file-offset display, and changed-byte colors have paired Windows evidence. [Base observations] cover signed title addresses and the switch to displaced physical row labels. With Base cleared, the Text title can show mapped PE addresses. Decoder profile, overrides, and full state coverage remain open. |
| UI-004 | Partial | [A], [T]: the cursor survives all three views. Branch return restores position and interpretation. Screen bookmarks restore mode-specific viewport state [Bookmark observation]. [Hex](reference/hiew-8.63.md#hex-viewport) and [Text](reference/hiew-8.63.md#text-is-a-line-oriented-view-with-encoding-and-layout-settings) support the observed Ctrl+Left/Right and Ctrl+Page Up/Down viewport shifts. Text paging and Ctrl+End have regressions for short and long rows, wrap mode, and EOF. A paired Windows replay matches all Text body rows and offsets in 30 navigation frames on three mixed-delimiter files. Backward movement beyond a read window honors UTF-8 and UTF-16 grapheme widths, clipped tabs, CRLF, and terminal resizing. Hex paging, F5 centering, end boundaries, and edit viewport restoration have paired reference coverage. Text F5 placement uses a bounded half-page of context and retains the original viewport for Backspace. A paired Windows replay covers exact byte and viewport restoration after switching through Text, bounded line alignment in wrapped and unwrapped views, and using the visible row as the search origin. The [paired x86 Decode replay](reference/hiew-8.63.md#x86-decode-viewport) covers the last page, Page Down, centered Goto/Search/Other, byte selection inside an instruction, and Backspace viewport restoration. Eight paired Hex-to-Decode transitions cover the first-page boundary, including the same byte at two terminal sizes. Registered Windows and native regressions cover the five-column backward tab rule at 80 and 100 columns and the F5 context change at a wrapped tab boundary. Broader per-view cases are open. |
| UI-005 | Partial | [T], [Observation]: view/edit/search/recovery and mode/header/profile dialogs resolve their own commands; the two-field search dialog has its own help and contextual bindings; block tracking, active-mark cancellation, scoped search, Write block, Calculator, and the file lists have tests. Hex and Decode double-click use the shared block mark with [P] coverage. [Integer tests] and [Integer replay] cover contextual Hex bit and typed value editing. The idle Windows editor handles modifier transitions. Paired captures and other overlay details remain open. |
| UI-006 | Partial | [T], [Commands], [Hex observation]: the native document bars, executable index, and document Help use the same bindings as physical F-keys in Text, Hex, and Code view and edit states. Tests check Wrap and Unwrap labels, block and read-only availability, and argument navigation. Help uses the observed blank bar and wide slots. History and the argument list have their own bars. Windows and enhanced terminals that report standalone modifiers drive a temporary bar. Mode, line feed, Calculator, encoding, assembler, integer, and export dialogs share local function bindings with their bars. Files, History, Search, Strings, and the PE summary and section table derive Help rows from the effective function bindings. The PE summary exposes Alt+F9 through Help and shows when TLS navigation is unavailable. Patch review Help opens export and preserves a separate destination and overwrite dialog. [P] runs Files reload and the Files/History transitions using ordinary keys. The Windows x64 ConPTY prompt replay covers Search direction and Area through Help and rejects an unmarked Block search. Fill derives its assembler action and unsupported-profile feedback from the same table as its function bar. The Text table pickers and Code assembler resolve their existing Help rows against their active function bindings and run eligible actions with Space. The CodePg replay enters the staged code page through Help, hides the caret behind nested Help, and restores its exact position on return. Bit and numeric Help run the active Not, Undo, and Update bindings. Unit, native PTY, and Windows x64 ConPTY tests verify exact bytes and staging before save. The Windows VT trace also shows the CodePg caret hidden in Help and restored to its prior cell. Paired reference coverage and remaining dialog bindings are pending. |
| UI-007 | Implemented | [T], [P]: all currently implemented operations are keyboard-accessible. Native mouse clicks and wheel navigation in Text, Hex, and Decode are supplementary. Files, History, arguments, the mode chooser, and Base support mouse selection and activation. Contextual Help supports pointer navigation and dismissal. Other dialogs and block gestures remain open in [#132](https://github.com/stokaro/hiewbie/issues/132). |
| UI-008 | Partial | [T], [P], [Hex observation], [Decode observation], [Dialog observation], [Text observation], [Help observation], [Calculator observation]: Paired Windows evidence covers Hex, raw/PE Decode, selected dialogs, single-byte Text, Help geometry, Calculator, and file lists. [Files replay] and [Files cells] cover POSIX file modes on Unix, with a separate Windows cell baseline. The [paired viewport comparison](reference/hiew-8.63.md#x86-decode-viewport) checks compact and wide Windows, macOS, and Linux content against the Windows reference. Select mode and Search frame coordinates have odd- and even-height cell regressions. The registered Unicode CodePg field and empty-history notice matched Windows console cells and attributes at 80×25 and 100×30. The [Text layout observations](reference/hiew-8.63.md#text-is-a-line-oriented-view-with-encoding-and-layout-settings) cover the 1 KiB threshold for the initial wrapping choice. Backed PE section padding has cell and Goto regressions. A delayed native F9 replacement replay checks that only the command bar changes while the write is pending. Windows x64 console, macOS ARM64 PTY, and Linux x64 PTY replays each match the Text scrollbar glyphs, body glyphs, and offsets in all 137 saved Windows reference frames at two terminal sizes. Additional Decode syntax, Search footer, PE overview geometry and section spacing, and graphical caret appearance remain open. |
| UI-009 | Partial | [T], [Observation]: blue/cyan default aligns with the observed palette; marked bytes use bright yellow on magenta, as in the paired Windows frames. Search focus, modal alerts, and Help use state-specific colors. The Decode memory and numeric colors accept original-style INI settings. Complete palette and accessible theme coverage remain open. |
| UI-010 | Partial | [T], [Commands]: Ctrl alternatives, keyboard header/profile dialogs, and the modifier-layer menu cover intercepted chords. The searchable native catalog runs shared command IDs with validated arguments. Cell tests compare 15 native view controls through both the catalog and their function keys. The PTY replay opens mode selection and Search through the catalog and returns from Search Help. Screen export Help offers the same format switch as F2, including after partial path entry. Ctrl+T toggles insertion in native input fields without Insert. Read block uses Ctrl+B for block placement independently. The extension catalog can open its manifest path from Help. Help in block import, block export, and Save Copy As restores the active field or review on dismissal and consumes paste while open. DOS, NE, and NetWare header Help runs the same checked navigation as physical keys. The raw base field returns to the selected decoder row. Context-specific actions outside the shared catalog still need fallback coverage. |
| UI-011 | Partial | [T], [ST], [Input], [Commands], [Reference], [Observation]: visible deviations and unavailable commands are explicit; the observed runtime now covers primary views and dialogs, while the remaining matrix stays open. |
| UI-012 | Partial | [T], [P], [Help observation], [Commands]: Contextual Help preserves modal state. Tests verify the PE checksum preview is unchanged on Help dismissal and the read-only ELF logical view retains its scroll position. Catalog history and Help preserve the filter or argument draft, and recalling an argument requires a separate submission. Offset and integer choosers retain their selection when Help closes. Block transfers, length changes, and macro management retain their pending operation or selected step when Help closes. Search Help lists both screen export chords. F1 then Slash opens the executable schema catalog, and Tab opens the modifier layers. The opt-in key report shows negotiated mode and decoded events. Complete original command lists and the diagnostic transport matrix remain open. |
| UI-013 | Implemented | [F], [D], [A], [T]: bounded viewport, metadata reads and per-row decoding; no eager whole-file disassembly or indexing. |
| UI-014 | Implemented | [CLI], [P]: ordinary editing has no network/service dependency. |
| UI-015 | Partial | [P], [Input]: mode tests verify setup diagnostics and cleanup after a failed command or a Rust panic with an active caret. Unix PTY and Windows x64 ConPTY cover render and save failures, terminal cleanup, and a subsequent shell command. macOS also covers input errors and EOF. Windows x64 covers session input errors, normal exit, startup macro failure, and delivered Ctrl+C/Ctrl+Break. Native Windows ARM64 also passes the attached lifecycle regression. Terminal application verification remains open. |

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
The [H24 Windows observation](reference/hiew-8.63.md#h24-screen-export)
records the original padded single-byte body with CRLF. [P] verifies the native
default byte format in Text, Hex, and Decode, plus explicit full-frame UTF-8,
resizing, modal capture, and overwrite confirmation. The generated Text Search
overlay matched all 1,863 reference bytes at 80×25. [P] also covers a pending
Hex nibble and staged byte through export, path history, cancellation,
read-only refusal, and source alias refusal with exact bytes and timestamps.
The same replay checks Unicode paths, caret edits, explicit replace
confirmation, and rejection of pasted terminal controls. The native command
catalog produces the same dirty Hex frame as Alt+P, including a pending digit. [Web test] verifies a local
screen download and Help fallback. The [older screen replay][Screen replay]
records the former UTF-8 default. The Windows ConPTY replay compares the
OEM clipboard payload against the file export of the same frozen frame.
It also checks Unicode full-frame copy and exact subsequent Hex save.
Other Windows OEM settings remain unmeasured.

## KEY

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| KEY-001 | Implemented | [C], [A], [SN], [Commands]: Stable IDs include source-byte restores, block selection/export, profiles, mappings, branches and separate symbol-target/record navigation. |
| KEY-002 | Partial | [A], [T], [ACLI], [Web test]: Native and browser command catalogs and headless replay validate named requests against one versioned schema. Native PTY covers argument rejection, named editing, exact persistence, and reference search continuation from the catalog. Cell tests compare reference and assembly availability in the catalog and Help with dispatch, including unsupported profiles and missing continuations. Browser replay covers supported fixed-length edits. Native macro recording and replay use the same schema. Browser and native playback accept the same scripts within their supported command sets. Fallback coverage for frontend-only actions remains open. |
| KEY-003 | Implemented | [C], [A], [T], [ACLI], [PE Goto tests], [PE Goto replay]: hexadecimal, decimal t, relative, dotted VA/RVA, and explicit PE section-relative offsets. Windows PE32/PE32+ evidence covers short RVAs, full VAs, and truncated PE32+ values. [Base observations] and candidate tests cover unsigned Goto in the displaced domain and ordinary dotted and relative Goto with Base active. Tests reject ambiguous, overflowed, unmapped, and unbacked targets without moving. |
| KEY-004 | Partial | [A], [T], [Navigation return tests], [Navigation return replay], [JumpTable replay]: bounded Backspace cycle through Goto and branch origins, Search hits, and executable targets restores view, interpretation, and viewport. [Registered history observation] and core regressions cover position coalescing, wrap, and mixed Search and Goto order. The original target viewport can be recovered after switching back to Hex from a reference search. Decode preserves the observed reference-hit cycle. Returns preserve search continuation and the independent [Bookmark observation] slots. Native tests and PTY replay cover newer jumps before reopening Strings. Native PercentBar clicks use the same return path and have [P] coverage. JumpTable configures the Code destination and return keys. Cursor offset choosers use the same return history and have generated Windows reference evidence. Registered Windows and native regressions cover opening offsets without a synthetic return and keeping the current Base and Global display on Backspace. Native PTY tests cover ELF entry and symbol returns and Mach-O member invalidation. Exact PercentBar offset mapping and wider paired measurements remain open. |
| KEY-005 | Partial | [C], [T], [P], [Reference], [Observation]: Hex and Decode support saving either digit of an existing byte. The macOS PTY verifies exact persistence and incremental terminal output for both digits in both modes. Decode edit Tab opens assembly with the selected instruction and supports an undoable replacement. Hex and Decode advance after successful F3 restore. The registered replay and native regressions cover non-hex characters retaining a partial byte, the active digit on Decode row movement and restore, and the caret on closing the assembler. An injected source-read failure retains the high digit and supports retrying the second digit. Paired replays cover Hex EOF append, prior-byte restore, and retaining the current high digit on Backspace. A paired Windows replay keeps the editor visible through F9, with exact saves of either nibble in Hex and Decode. F9 preserves EOF and the following edit uses the newly saved source bytes. F4–F6 and Alt+F3/Alt+F4 invoke the documented Hex edit commands. H05 observed F9 leaving edit and distinct view Esc/F10 modification-time behavior. Native PTY and persistence regressions cover both exit choices. Confirmed truncation remains reversible until F9 in hiewbie. Exact original integer-dialog and additional buffer behavior remain open. |
| KEY-006 | Partial | [C], [T], [P], [Commands], [Files observation], [Files replay], [Reference observations]: F3/F9, file navigation, and [`/O` startup modes][Argument startup replay]. Registered Windows replays confirm the last Text page, the History alternate-path field on native Ctrl+Enter, bulk marks and clear, and assigned drive selection. The [file lifecycle replay] covers reread, reload, edit refusal, and Leave. The [stored Files paths replay] covers the root chooser and directory slots, with native Windows x64 coverage of assigned drives and all four slots in the [file picker tests], and [History input replay] for alternate paths, failed-open recovery, and native file information. Rendered History tests preserve shifted Hex rows, Text presentation, and a still-valid EOF position across file switches. Native PTY and paired Windows replays cover the numeric Hex viewport and reapplication of `/O` through argument shortcuts and Ctrl+F9, including the current path. The registered replay and native regressions cover last-option precedence across repeated legacy `/O` flags. Registered Windows comparisons match default Text startup at byte zero on text, raw bytes and PE32+, plus explicit `/Oh=0` in Hex. Plain arguments reopen at Text offset zero through both the menu and shortcuts, including the current file. History and reopening arguments with native startup options preserve saved positions. Tests cover a duplicate argument with a failed startup and a successful retry. F4 mode and search area, F2 export, Shift+F7, headers, and Hex/Decode x86 reference keys have tests. [Assembly replay] covers contextual F2 and F9. A [registered Files replay](reference/hiew-8.63.md#file-listing) verifies the sort keys, direction changes, and filesystem order. Native tests cover escaped filename labels and byte-preserving Linux selection. The alternate path field replaces its prefill on the first typed character. A missing path raises a compact alert while the active file, original visit and retry draft remain intact. Broader reference scenarios remain open. |
| KEY-007 | Implemented | [T], [P]: Esc cancels search/dialog, discards edits, then exits view. Paste in Help, the modifier menu, and the license panel preserves the pending Hex digit. The Unix PTY checks the restored caret cell. The Windows ConPTY prompt replay checks the exact saved byte after the editor resumes. |
| KEY-008 | Partial | [C], [T], [P]: native recording keeps accepted semantic commands and typed arguments, including completed byte edits and address prompts. Byte searches and some specialized edit operations still need a portable command. |

## EDIT

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| EDIT-001 | Implemented | [C], [N]: persisted source, logical piece layout, and sparse overwrite entries are authoritative. |
| EDIT-002 | Implemented | [C], [N], [P]: pending changes do not write until explicit save. |
| EDIT-003 | Implemented | [C], [N], [P]: discard restores original bytes and does not rewrite mtime. |
| EDIT-004 | Implemented | [C], [N], [T]: successful save rebases and clears transaction/history. |
| EDIT-005 | Partial | [C], [A], [T]: bounded overwrite/restore command undo/redo refreshes Code and remains distinct from source-byte restoration. [Patch preview] and [Assembly replay] verify one undo boundary per textual patch. [Structural tests] cover reversible insert/delete/truncate with shifted overwrites. General block transactions remain open. |
| EDIT-006 | Partial | [C], [T], [Block export], [Block observation]: overwrite, raw and XLT block export, [Text block export replay] for explicit UTF-8 conversion, and [Structural replay] for insert/delete/truncate. [Block transfer tests] and [Block transfer replay] cover copy and move. [Block fill observation] and [Block fill replay] cover repeating patterns and staged save. [Block import tests] cover native raw file ranges and spooled 16 MiB insertion. Cross-file block history and printed dumps remain open. |
| EDIT-007 | Implemented | [Block transfer observation], [Block transfer tests], [Block transfer replay]: overlapping copy and move use starting bytes, explicit original coordinates, checked placement, atomic undo, and shared snapshot backing for copied or moved imported bytes. |
| EDIT-008 | Partial | [C], [N], [Fuzz]: ranges and limits validated before mutation; bounded command fuzzing checks rejected operations and retained history against an independent byte model. Later edit operations remain pending. |
| EDIT-009 | Partial | [C], [N], [Storage]: atomic logical edits and documented replacement commit point. |
| EDIT-010 | Implemented | [T], [Structural replay]: explicit Hex insert/overwrite state, visible before entry, via Insert or Ctrl+B. |
| EDIT-011 | Implemented | [C], [F], [A], [SN], [T]: generation changes invalidate search, metadata, symbols, decoding and direct targets after overwrites, structural edits, source-byte restores, undo/redo, discard and save. Structural changes also clear shift-sensitive positions. |
| EDIT-012 | Implemented | [N], [P]: saved logical bytes preserve untouched ranges, including copy boundaries. |
| EDIT-013 | Implemented | [A], [SN], [N], [ST], [P]: header-field and symbol-record navigation lead to ordinary byte edits; no format repair or checksum rewrite is invoked. |
| EDIT-014 | Implemented | [PE checksum repair], [Structures CLI], [T]: deliberate PE32/PE32+ checksum preview, cancellable bounded steps on a native worker, exact field bytes, read-only inspection, stale rejection and atomic apply with undo. The [sparse PE fixture] checks a full file scan beyond 4 GiB against an independent checksum. |
| EDIT-015 | Partial | [C], [T], [P]: read-only mode blocks source edits and saves. Raw export rejects the source as a destination. Extension paths remain open. |
| EDIT-016 | Partial | [N], [Storage]: Identity and metadata conflict detection, including staging and saving imported pieces. The final-check/rename race is documented. |
| EDIT-017 | Partial | [N], [T], [P], [Storage]: Precommit errors and canceled save staging retain edits. Save Copy As publishes exact logical bytes to a new path when the original file object still matches its fingerprint. F9 records edit ranges before complete staging and records the full logical bytes before metadata application. Process stops after the early checkpoint, during full staging, and at metadata, replacement, and reopen boundaries exercise recovery. A real Unix PTY scenario stops F9 during staging and verifies restart diagnostics, exact CLI recovery, corruption refusal, and reopening without repeating the insertion. The early record requires a verified original when unchanged ranges are needed. Edits only in memory before checkpoint publication and power-loss qualification remain open. |
| EDIT-018 | Partial | [N], [Storage]: The terminal identifies links and read-only files before editing and offers Save Copy As. Sparse sources use hole-preserving staging where the destination probe succeeds, including NTFS. A failed capability probe requires approval for a dense copy. Replacement checks Unix owners and preserves permitted groups, verifies visible xattrs and access ACLs on Linux and macOS, and handles FreeBSD user xattrs and both access ACL brands. On Windows it verifies ownership and integrity labels and preserves bounded named data streams and the DACL. A native NTFS test verifies recovery and exact retry after the original refuses delete sharing. FreeBSD refuses replacement for visible system xattrs beyond the active ACL. The native exit paths distinguish preserving the opening mtime from keeping the saved mtime. The RestoreMtime INI setting controls Escape restoration, which requires the same verified file revision. The native capabilities report describes host metadata checks. Hidden FreeBSD system xattrs, Windows audit SACLs, and durability gaps remain. |
| EDIT-019 | Implemented | [N]: Unix executable permission test; special metadata is outside this save strategy. |
| EDIT-020 | Implemented | [Patch format], [Patch core tests], [Patch native tests], [Patch UI tests], [Patch verifier], [Patch replay]: bounded original/current range review and deterministic JSONL export for overwrite, insert/delete/truncate, fill, copy and move; source/range/target SHA-256 preconditions, generation checks, cancellation, independent reconstruction and separate source save. Native UI implemented; browser presentation remains separate. |
| EDIT-021 | Implemented | [Storage], [F], [Structural tests]: structural transactions operate on raw byte ranges without applying relocations or rewriting stored headers, checksums, or addresses. |
| EDIT-022 | Implemented | [T], [CLI], [D], [P]: Native Text renders CP437, CP866, UTF-8, UTF-16LE/BE, or a user-supplied XLT display map without changing the document. F8 chooser tests cover the reference frame, bar colors, table order, Next, Help, mouse focus, resize, and byte preservation. F4 CodePg tests cover a staged numeric legacy conversion, invalid input, code-unit alignment and source offsets. F9 chart tests cover all 256 CP437 cells, frame geometry, color preview, Help, and table paging. UTF-16 also has BOM, surrogate, malformed-byte, alignment, and page-boundary tests. Code retains undecodable raw bytes. The [registered XLT replay](reference/hiew-8.63.md#preserve-contextual-and-version-specific-scope) checks independent output, input, and case maps with two generated tables. A native Windows console test uses the same generated XLT under CP437 and CP866 and verifies both output glyphs. Native Ctrl+E stages encoding-aware character edits with exact-byte undo, redo, save, and discard coverage. [Text entry replay] verifies UTF-8 resizing and explicit persistence. The edit grid shows raw byte offsets. Text search, Strings, and explicit UTF-8 block export inherit the selected source profile. The native raw block export replay preserves malformed UTF-8 and UTF-16, NULs, and incomplete trailing bytes, including from a read-only Text view. Native tests exercise raw edits and exact-width Unicode cell offsets with no encoding-induced mutation. |

## ADDR

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| ADDR-001 | Implemented | [F], [A]: distinct FileOffset, VirtualAddress, Rva and SliceOffset types with explicit translations. |
| ADDR-002 | Implemented | [C], [N], [F], [A], [D], [Fuzz]: checked u64 file/mapping arithmetic, offsets beyond 4 GiB, decoder PC-width semantics and an independent u128 address oracle. |
| ADDR-003 | Partial | [A], [T], [ACLI]: File offsets, mapped VAs, and raw decoder bases are visible. [Base replay] covers eight native presets and resolved anchor recall. [Base observations] record compact panel geometry, visit-local reset, and physical display coordinates for PE with Base active. Alt+F1 display is shared between Hex, Decode, and the Text title, and returns and bookmarks restore it. Paired Windows Base panel glyphs and attributes match at 80×25 in raw and PE32+ views. Wider renderings and annotation domains remain open. |
| ADDR-004 | Implemented | [F], [A], [T]: unmapped, zero-fill and ambiguous virtual destinations fail explicitly without moving the cursor. |
| ADDR-005 | Implemented | [F], [Mach-O], [TE], [Records]: current readers check complete extents, overflow and truncated tables; overlapping mappings remain inspectable but translation reports ambiguity; structure targets validate full spans. |
| ADDR-006 | Implemented | [F], [Mach-O], [Structure commands], [Structures CLI], [P]: selected fat member maps through validated provenance to global offsets. Header, structure and range paging retain the selected member. Sparse fat64 members beyond 4 GiB retain checked backing spans after structural edits, and stale selections are rejected. Nested fat containers remain unsupported. |
| ADDR-007 | Implemented | [A], [T], [ACLI]: explicit raw base, x86 bitness, architecture and instruction-endian overrides; unsupported decoding orders remain visible. |
| ADDR-008 | Implemented | [A], [T], [ACLI]: effective overrides are shown separately from parsed machine metadata; changing fat slice clears the prior raw base. |

## IO

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| IO-001 | Implemented | [C], [N], [T]: bounded reads; sparse-file access beyond 4 GiB. |
| IO-002 | Partial | [C], [F], [S], [D], [A], [Analysis], [Symbols], [Fuzz]: independent viewport, image/symbol reader, decoder, edit/history and search budgets; [Strings tests] measure capped reads, result pages, and previews; fuzz adapters measure actual reads and progress; symbols are lazy. Background analysis remains future work. |
| IO-003 | Implemented | [N], [F], [A], [T]: real Unix sparse file, synthetic 1 TiB source and bounded code reads beyond 4 GiB. |
| IO-004 | Implemented | [N], [Storage]: seek/read strategy and truncation checks; no unsafe file mapping. |
| IO-005 | Implemented | [C]: bidirectional KMP with cross-chunk matches and bounded steps. |
| IO-006 | Partial | [C], [T], [Analysis], [Storage]: Search, [string collection][Strings replay], output staging, block copy and move validation, and PE checksum preview provide progress and cancellation. Scoped workers stage saves, recovery copies, block imports, block exports and patch exports. The terminal handles resize and acknowledges cancellation while file I/O is pending. Workers also sync the early checkpoint and finalize native output. Patch export reports cumulative byte work across its hash and replacement passes, including totals wider than 64 bits. A stalled-checkpoint regression covers immediate cancellation feedback, an unchanged source, preserved undo and redo, and cleanup after worker exit. Final checks remain cancellable until the worker claims publication. Tests cancel immediately before rename and verify original identity, cleanup and exact retry. A separate phase reports when the destination is published and verification is pending. Save, import, and export checks run on scoped workers. Native byte and reference searches and string collection scan on workers, with cancellation before publishing a hit. Block fill, copy, and move validate on workers and publish one logical edit after buffered input is handled. ELF and LX logical-byte decoding use the same worker loop. Ordinary format and viewport reads remain synchronous. |
| IO-007 | Partial | [Storage], [Analysis]: explicit read, table, row, text and history budgets; reproducible latency/RSS benchmarks pending. |

## ISA

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| ISA-001 | Partial | [D], [A], [ACLI]: iced-x86 1.22.0 decodes 16/32/64-bit modes with automatic raw x86-32, manual overrides, and a native Decode viewport [Decode observation]. [Assembly]: portable x86 text core is available. Dialog, preview and patch integration remain open. |
| ISA-002 | Partial | [D], [x86 Decode coverage]: 58 portable corpus rows, 31 additional 16-bit rows, and 181 additional 32/64-bit rows cover scalar, system, x87, and vector instructions with iced-x86 1.22.0. Interactive Decode reproduces the observed legacy, VEX, XOP, and EVEX boundaries. Another 464 licensed Windows rows verify ModR/M group boundaries and LOCK priority across x86-16/32/64, with a matching aligned F6 regression. Another 234 licensed Windows rows verify scalar immediate cells and annotations in the three x86 views. A further 514 rows verify AVX operands, VEX and system boundaries, and neighboring legacy forms. The F6 regression covers VEX opcode and CLWB ModR/M rejection boundaries. A further 2,022 licensed Windows x87 rows cover register selectors, representative memory operands, and WAIT boundaries in 16/32/64-bit views. Another 990 licensed Windows rows cover every 3DNow! selector in all three modes, memory and prefix boundaries, and the full-width reserved-selector diagnostic. Aligned F6 skips the entire rejected row. Another 672 licensed Windows rows cover the 0F 01 and 0F AE register selectors, displaced memory operands, and selected prefixes in all three modes. An aligned F6 regression verifies the first unconsumed byte after a rejected system row. The SSE and AVX predicate corpus covers all named compare predicates, reserved high bits, and PCLMUL selector spelling with a RIP-relative F6 regression. The AVX lane-control corpus checks 477 paired Windows rows across x86-16/32/64, including VEX rejection boundaries and VEXTRACTF128 width-bit handling. The AVX move and conversion corpus checks another 735 licensed Windows rows, with native memory-operand styling and aligned F6 coverage for rejected moves and register mask extraction. The arithmetic and AES corpus checks another 1,176 licensed Windows rows for VEX prefix boundaries, packed integer display spellings, and aligned F6. The SSE and VEX lane operand corpus checks 786 licensed Windows rows for insert, extract, blend, prefix diagnostics, and aligned F6 through the older PEXTRW encoding. The FMA3 corpus covers all 60 mnemonics and the observed rejection boundary for invalid VEX mandatory prefixes and six adjacent opcode selectors, with an aligned F6 regression. Native and WASM replay verify byte spans and diagnostics. Native tests and Node WASM replay check the same portable corpus, legacy-only diagnostics, and architectural branch widths. [Assembly]: baseline VEX AVX text assembly for 32/64-bit is available. The SHA corpus checks 396 Windows reference rows for all seven Intel SHA opcodes and adjacent selectors. Portable Decode accepts the complete unprefixed SHA forms. The transaction corpus checks 120 Windows reference rows and portable XBEGIN abort targets across x86 modes. A complete extension inventory remains open. Another 336 licensed Windows rows cover SSE4.2 string-compare operands and invalid prefix boundaries. A further 537 rows cover BMI1 and BMI2, TZCNT, LZCNT, POPCNT, and their rejected prefix boundaries. Another 618 licensed Windows rows cover MMX, SSE2, and AVX packed shifts, their rejection boundaries, and displayed operands. An aligned F6 regression covers the first unconsumed byte after a rejected YMM shift. Another 777 licensed Windows rows cover the Group 9 selector matrix, prefix order, and operands. Aligned F6 verifies the Group 9 rejection span and checked RIP-relative references. |
| ISA-003 | Partial | [D], [A], [Analysis]: separate ARM/Thumb modes, ARMv6 known-answer fixtures, and direct mode exchange. Thumb IT follows 16- and 32-bit instruction boundaries across viewports with bounded recovery and an explicit unknown-context notice. The condition and every nonzero mask are checked at aligned and detached starts in both storage orders. PC writes are limited to the final IT slot, and CPS and SETEND are rejected in every slot. ARM and Thumb support BE32 storage and infer little-endian instruction storage in linked ARM ELF32 BE8 images. Checked ARM ELF32 mapping symbols select per-row ARM, Thumb or data and bound Thumb IT recovery. Relocatable ELF32 function symbols and Mach-O Thumb definitions keep their instruction state with their physical section targets. A checked Thumb symbol can seed IT context and Return restores the prior mode. LLVM-generated fixtures cover named A32 hints and 77 A32 media, system, and preload encodings in both storage orders. Explicit [ARMv6 and ARMv6T2 integer profiles](arm-revision-coverage.md) distinguish representative revision boundaries and retain raw rejected bytes. Native and WASM replay cover Thumb-2 bit fields, unsigned difference and accumulate, shifts, and SRS in both storage orders. Decode and aligned reference scans retain the full width of unknown Thumb-2 rows. The system fixture distinguishes ARMv6 CP15 synchronization, ARMv6T2 no-op hints, and later exclusive forms in A32, T32, and both storage orders. A Thumb-2 multiply and divide selector corpus checks invalid operands, exchange and rounding variants, full row width, and ARMv6T2 revision boundaries. The Thumb-2 register corpus checks shift, extend, parallel arithmetic, reversal, and other register encodings. Unrestricted A32 and T32 render Armv8-A CRC variants and the qualified profiles retain their bytes with a revision diagnostic. A full 16-bit special-register selector corpus verifies ADD, CMP, MOV, and BX/BLX in all three profiles, with static BX PC branch and reference coverage. Unrestricted Decode covers the same-length three-register Advanced SIMD class in A32 and T32, including FP16, SHA and rounding multiply. The selector matrix checks both byte orders, revision rejection and Thumb IT. A32 and T32 Advanced SIMD structure loads and stores cover whole registers, lane transfers, replicated loads, and writeback. The miscellaneous two-register class covers shuffles, narrowing and widening, conversions, and AES and SHA. The immediate matrix covers encoded integer masks and FP32 constants, same- and mixed-width shifts, and FP16/FP32 fixed-point conversions. Mixed-width arithmetic and lane multiplication cover signed, unsigned, saturated, polynomial, and FP16 operations. Extract, table lookup, and lane duplicate forms have independent operand and register-boundary fixtures. Thumb reports an invalid row for NEON encodings forbidden in an IT block. Whole-ISA validation remains open. |
| ISA-004 | Partial | [D], [A], [ACLI]: [AArch64 Decode coverage]: checked branches and PC-relative operands, A64 instruction order separate from data order, plus versioned scalar, BTI, Armv8.3 PAuth, selected Armv9.5 PAuth_LR and SVE/SVE2/SME forms. The baseline operand fixture checks logical immediates, move-wide instructions, register extensions, SIMD register offsets, scalar fixed-point fields, and reserved neighbors. System tests cover all HINT selectors, timed waits, DSB nXS and selected PSTATE writes. BC.cond tests cover every condition, checked address limits and F6, while DRPS requires runtime debug state. Apple clang arm64e output and generated Mach-O validate authenticated calls and returns. Signing-site addresses use checked subtraction and remain separate from runtime return targets. The SVE fixture includes 151 predicated integer and floating-point examples across all supported element widths. A separate fixture qualifies 116 contiguous single-vector scalar-address memory encodings, including widening loads, narrowing stores, and fault and cache variants. A further 160 encodings cover SVE multi-vector contiguous structures, SVE broadcasts and quadword replication, and F64MM octoword replication. Another 170 encodings cover SVE1 gather, first-fault gather, and scatter with 32-bit and 64-bit vector address lanes. Another 122 encodings cover prefetch, whole-register transfers, and SVE2 vector-base non-temporal loads and stores. A further 238 encodings cover SVE indexed floating-point, integer, complex and widening multiply, plus dot products and BF16 forms. The SME fixture adds 216 outer product, tile transfer, zeroing, and streaming-length encodings across SME and selected SME2/2.1 forms. The ordered-memory corpus covers 536 LSE, LSE128, and RCpc encodings and neighboring boundaries, including register pairs, writeback, and SIMD operands. The Advanced SIMD structure corpus checks 1,134 vector-list, lane, and replicate forms plus 48 reserved boundaries. An SVE and SVE2 predicate corpus checks 391 encodings for logic, aliases, initialization, counts, and scalar ranges, plus seven fixed-bit rejection cases. The SVE permutation corpus checks 268 encodings and 14 neighboring boundaries across SVE, F64MM, SVE2, and SVE2.2. The SVE2 bitwise and narrowing corpus checks 252 encodings and 12 unallocated fields, including every XAR rotation and all BitPerm widths. The SVE2 integer corpus checks 2,383 encodings and 283 reserved controls for 87 widening, narrowing, accumulate, carry, and immediate shift mnemonics. The scalar system and range-prefetch corpus checks 372 encodings across full-width MRS/MSR operands, named system registers, PSTATE and optional RPRFM. The Arm memory-tagging corpus checks 70 MTE and MTE2 arithmetic and transfer encodings, including SP/XZR distinctions and pair writeback. The cryptographic corpus checks 285 Advanced SIMD, SVE crypto, SVE_AES2, and CRC32 encodings and 36 neighboring controls. Native and Node WASM tests use the same known-answer corpora. A 470-row scalar register corpus qualifies CSSC, CPA, logical shift boundaries and scalar operand text. A 480-row scalar floating-point corpus covers FCMP and FCMPE reserved bits and ignored Rm fields, BFCVT, FRINT32/64 precision limits, and mixed-width FPRCVT. A 108-row LSUI pair corpus covers X and Q data registers, signed displacement and writeback limits, non-temporal transfers, and constrained register overlaps. A 167-row LSUI atomic corpus covers compare-and-swap, atomic updates, store aliases, exclusive registers, reserved fields, and adjacent LSE and THE encodings. A 1,053-row Advanced SIMD arrangement corpus checks same-length and miscellaneous scalar and vector operands, BF16 narrowing, FRINT32X and FRINT64X, and FAMINMAX. A 504-row Advanced SIMD immediate corpus checks modified-immediate selectors, FP16/FP64 FMOV, and signed and unsigned widening shifts. [AArch64 Assembly] covers selected little-endian instruction families. Wider ISA coverage remains open. |
| ISA-005 | Implemented | [Capabilities], [Capability tests]: separate evaluated MIPS32/64 roadmap, decoder/assembly/license/target constraints and minimal future experiments. Both production decoders and assemblers remain explicitly unavailable. |
| ISA-006 | Implemented | [Capabilities], [Capability tests]: separate evaluated PowerPC32/64 roadmap with endian, ABI, reference and format-mapping decisions. Production support is deferred and unavailable. |
| ISA-007 | Implemented | [Capabilities], [Capability tests]: separate evaluated RISC-V32/64 roadmap and independent text-assembly decisions. Inspected-ISA support remains unavailable and is distinct from the required RISC-V host target. |
| ISA-008 | Implemented | [Capabilities], [Capability tests]: finite additional eBPF and format-candidate list, explicit deferred decisions and bounded registration/lookup contract; no implicit upstream-architecture support. |
| ISA-009 | Implemented | [D], [T], [ACLI]: mode/bitness, instruction byte order, instruction lengths and backend version are reported. A64 instruction byte order stays independent of image data byte order. |
| ISA-010 | Implemented | [D], [T], [ACLI]: Decoded, Data, Unknown, InvalidForMode, InvalidEncoding, Truncated, and Unsupported preserve raw bytes and guarantee progress for nonempty input. InvalidForMode identifies recognized legacy-only opcodes in long mode. InvalidEncoding records measured opcode and prefix rejections in the interactive profile. [LOCK observations](x86-decode-coverage.md#lock-prefixes) cover opcode spans, truncated operands, and legacy display spellings without reference targets. |
| ISA-011 | Implemented | [A], [T], [ACLI]: unknown machines, malformed metadata and unsupported instruction order preserve raw viewing and byte editing. |
| ISA-012 | Partial | [D], [A], [T], [P], [Decode operand observation]: Decode labels follow direct branches, mapped x86 data operands, and near indirect x86 targets whose complete pointer and destination have checked file mappings. [DOS] verifies immediate and CS-relative indirect far targets against relocation records and file backing. NE Decode also follows immediate far CALL and JMP with a unique, complete non-additive internal fixup into backed 16-bit code. It restores the origin viewport and revalidates changes to loader metadata. The command catalog opens pointer slots separately in Hex. Near indirect branches work in x86-32 and x86-64 raw mode with an explicit flat virtual base. x86 ELF tests cover on-demand REL, RELA, RELR, and ordinary fixed-address pointer slots, runtime bindings, overlapping writes, and edits to dynamic records. PE32 and PE32+ tests distinguish ordinary, bound, and delay IAT slots from local code pointers and cover metadata changes and undo. Tests distinguish the pointer slot and destination and restore the Decode viewport. x86 Mach-O follows checked classic pointer rebases and supported unauthenticated chained rebases after a lazy metadata read. Bindings, incomplete or conflicting records, and partial slots remain unresolved. Tests cover edited pointers and relocation records, distinct slots with the same code target, and viewport return. Return supports ARM/Thumb mode exchange and Hex to Decode. Aligned A32 and Thumb forms of BX PC resolve statically. Direct and literal Thumb destinations check the complete encoded width against backing, mapping boundaries, and the 32-bit address limit. AArch64 branch follow checks the four-byte destination across raw, ELF64 and Mach-O files, including alignment, overlap and partial zero-fill. A32/Thumb-2 literal loads into PC have separate slot and destination navigation for raw profiles and linked ARM ELF32. Dynamic cases check R_ARM_RELATIVE and RELR on follow, including both instruction states and ELF data orders, BE8, edit and undo. Tests cover overlap, zero-fill, unaligned state and loader-dependent pointers. ARM/Thumb stack, computed, exception, and table branches report unavailable runtime state. Other segmented and loader-resolved destinations remain open. |
| ISA-013 | Partial | [A], [T], [Analysis], [Symbols], [Reference observations]: raw x86 near branches and selected mapped memory and literal operands, including Mach-O import slots, are searchable in bounded steps. A32, Thumb, and AArch64 direct branches and selected PC-relative operands use the same scan. Mixed ARM ELF tests cover automatic mode changes, marked data, and bounded continuation. Thumb Decode queries match relocated state-bearing pointers only for complete, file-backed target instructions and retain the original record and word. Hex searches keep exact numeric addresses. PE/TE full-width base relocations and linked ELF RELATIVE and RELR sections yield exact Hex source bytes and physical record provenance. On-demand ELF PT_DYNAMIC RELATIVE/RELR and Mach-O classic and supported chained rebases preserve the file slot and loader record. Authenticated local arm64e chained rebases match checked preferred file targets and preserve the encoded fixup bytes in the Hex result. ELF loader writes suppress reference candidates that overlap even a single byte, including non-pointer writes and writes that cross file backing. Unknown write widths and unreadable tables report incomplete coverage while proven independent results remain available. Mach-O pointer rebases cannot publish a destination when a dyld bind or indirect import symbol claims the same bytes. Tests cover sectionless ELF, sparse fat Mach-O, dyld metadata reloaded across member switches, explicit addends, cancel/restart, repeat and return, incomplete metadata, and conflicting binds. NE matches near branches by segment-table ordinal and 16-bit offset, and finds checked internal far branches and their distinct physical relocation slots. Bounded result pages report reference kind and exact source bytes in the native editor, browser, and replay output. Raw pointer candidates are opt-in. Explicit-base x86-32 and x86-64 slot references use complete spans and preserve Cmd/1b hit and return state. Code and data hits with distinct starts survive overlap and page boundaries, including branches that start within an earlier relocation hit. The browser uses the shared F6 search and Ctrl+F6 continuation in Hex and Decode. Terminal, browser, and JSON report shared candidate-start assumptions. Runtime loader symbol resolution and control-flow analysis remain open. |
| ISA-014 | Implemented | [A], [T]: current logical bytes drive re-decoding after edits and undo. Generation and profile changes invalidate active, ready, and repeat reference state and result pages, including when a previous profile is restored. Profile changes and resynchronization clear saved viewport labels. Explicit architecture, revision, instruction byte order, and raw mapping changes invalidate branch, operand, and F6 return positions in both history paths. Goto and byte search retain their own origins. The reference-list query position stays available under the new interpretation. |
| ISA-015 | Implemented | [A], [T], [Commands]: Code-view / resynchronizes at the selected byte; instruction navigation retraces known boundaries or uses a bounded byte/alignment fallback. |

## ASM

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| ASM-001 | Partial | [Assembly] and [AArch64 Assembly] supply bounded x86 and A64 input through F2/Enter in Decode edit. Further instruction families and syntax remain open. |
| ASM-002 | Partial | [Assembly] and [AArch64 Assembly]: mode, instruction order and checked mapped or raw address drive encoding. Additional ISA and profile coverage remains open. |
| ASM-003 | Partial | [Patch preview] and [Commands]: Ctrl+P reviews actual bytes, ISA, address, and range. The HIEW default applies a fitting encoding immediately. Browser integration remains open. |
| ASM-004 | Implemented | [Patch preview] and [Assembly UI] reject larger candidates until the user explicitly widens the contiguous file-backed span. Rejected actions preserve bytes and undo state. |
| ASM-005 | Partial | [Patch preview] and [Assembly UI]: explicit x86 or aligned A64 NOP padding and Alt+F2 without a marked block. [Block fill observation] covers the separate marked-block dialog and nested assembler entry. Full original nested assembler controls remain open. |
| ASM-006 | Partial | [Assembly] and [AArch64 Assembly]: syntax, range and missing names preserve bytes, cursor, generation and undo/redo in the core adapter. [Assembly UI] exercises the nested alert and cancellation. Broader grammar and original diagnostics remain open. |
| ASM-007 | Partial | [Assembly] and [AArch64 Assembly]: published mode, syntax, labels and implemented families. Complete HIEW grammar and wider extension support remain open. |
| ASM-008 | Partial | [Assembly] and [AArch64 Assembly]: range, address, mode, symbol and byte-order regressions plus independent A64 words. [Assembly replay] exercises the interactive routes on Unix PTY. Full platform qualification remains open. |

## FMT

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| FMT-001 | Implemented | [A], [T], [ACLI], [Structures CLI]: raw viewing and editing retain the observed HIEW default for headerless COM fixtures. Explicit DOS COM maps stored bytes at 0100h with checked segment bounds, entry, region and near branch navigation. The [registered Windows observation](evidence/hiew-8.63-windows-com.json) covers default mode and Base. |
| FMT-002 | Partial | [DOS], [DOS replay], [Structures CLI]: bounded MZ/ZM header and relocation records, checked segment addressing and initial-CS x86-16 entry/near navigation, overlay jumps, PE/NE/LE/LX dispatch with a reserved DOS recovery budget, and raw fallback. The [paired MZ panel](evidence/hiew-8.63-windows-dos-mz.json) covers the standard DOS summary and Hex jumps. F11/F12 browse contiguous overlay headers without moving the document cursor. F4/F5/F10 use the selected image's checked positions. Padding and malformed headers stop the chain and retain raw access. Structured header editing remains open. |
| FMT-003 | Partial | [F], [S], [SN], [SCLI], [P]: PE32/PE32+ headers, mappings, ordinary and delay name/ordinal imports, bound DLL and forwarder records, COFF symbols and export aliases with checked provenance; [PE directories], [PE replay]: resource trees, base relocations, certificates, debug descriptors with external RSDS/NB10 references, TLS metadata and F11 first callback, AMD64/AArch64 runtime functions, and a versioned Load Configuration prefix with bounded SafeSEH and CFG table records. Full PDB loading, COFF auxiliary payloads, other exception layouts, later Load Configuration fields, and original directory UI parity remain open. The [RT_STRING list](format-records.md#pe32-and-pe32) and shared structure records cover checked PE string IDs, language IDs, and UTF-16 spans. [Paired Windows list and filter evidence](evidence/hiew-8.63-windows-pe-resource-strings.json) covers the 80×25 and 100×35 windows, with UTF-16 wildcard and cancellation coverage for [#164](https://github.com/stokaro/hiewbie/issues/164). |
| FMT-004 | Partial | [F], [S], [Symbols], [ELF records], [ELF parser], [ELF navigation], [ELF CLI], [ELF replay]: ELF32/64 extended counts/indices, program/section records, section-backed symbols, REL/RELA scalar relocations and RELR in both byte orders. Raw relocation, symbol-record and affected-byte targets are distinct; ET_REL and mapped images use their own address domains. Invalid optional section geometry and names expose raw descriptor records without discarding independent program mappings or loader-backed symbols. [Compressed ELF tests] cover bounded zlib/zstd/GNU decoding, logical metadata and relocation reads, cancellation, raw provenance and stale generations. [ELF loader] and [Symbol CLI] cover sectionless symbols, dependency order, version details and checked relocation slots from PT_DYNAMIC ([#63](https://github.com/stokaro/hiewbie/issues/63)). Runtime binding and unqualified relocations remain unresolved. |
| FMT-005 | Partial | [Mach-O], [Records], [S], [Symbols], [Structures CLI]: every bounded load command has raw bytes/status; sections/flags, LC_MAIN/LC_UNIXTHREAD for baseline ISAs, SG_HIGHVM, object/scattered/pair relocations and references in both byte orders. Export tries, classic binding/rebasing, indirect symbols, and selected plain/authenticated chained fixups retain loader provenance and checked file targets. Threaded binding, compressed chained name pools and other pointer formats remain raw. No relocation application. |
| FMT-006 | Implemented | [F], [A], [T], [ACLI]: fat32/fat64 descriptors, explicit selection and global mapping; deterministic first-slice default independent of host, selected thin members only. |
| FMT-007 | Partial | [NE], [NE replay], [Structures CLI]: NE header and segments, segment:offset navigation, and file-backed entry and near branches. Conventional Win16 and OS/2 entry bundles, resident/nonresident names, module references, resource records, and bounded stored-segment relocation tables and chains. Iterated Win16 and OS/2 segments have a bounded read-only logical view, with exact expanded fixup sites and separate packed provenance. Native NE has the two-column F8 summary, nested F6 segment table, F2 flags, F7 imported modules, F8 DOS stub header, and F9 named exports with checked Decode navigation. [LE/LX records](format-records.md#linear-executables-le-and-lx) cover object and page mappings, checked entry bundles, names, imports, resources, and bounded fixup tables and chains. A bad page descriptor remains inspectable and leaves other checked pages available. LE range pages and the unused LX kind 4 remain raw. Iterated LE pages have a bounded read-only view for checked explicit maps and physical slots, with separate packed file spans. Packed LX pages have a bounded EXEPACK:1 and EXEPACK:2 logical view with separate raw provenance and checked source and target navigation for internal fixup chains. Checked cross-page LE/LX resource and fixup ranges preserve per-page stored, packed, and zero-fill provenance in the native and CLI views. Native LE/LX have the F8 summary, F2 Flags, nested F6 object table, F7 imported modules, F8 OldHdr with checked DOS stub navigation, and F9 Export with sort, filter, checked targets, and exact entry-record navigation. Original EntDDB leaves the summary unchanged on measured linker-produced VxDs. The Win16 ASCII A0 self-loader table preserves exact pointer slots. The native F10 SelfLd panel follows checked chained targets for Start, ReLoad and Exit, with paired Windows evidence. Compact early NE headers retain checked entry, module, and segment navigation. Short layouts without an alignment field use 512-byte sectors. Six documented Win16 floating-point OS fixup subtypes expose checked source records and have runtime-supplied destinations. Other LE packed variants, unmeasured early NE layouts, other OS fixups, private loader algorithms, and remaining original dialog surfaces remain open. |
| FMT-008 | Implemented | [TE], [Records], [Structure commands], [Structures UI], [Structures CLI], [Structures replay]: one 40-byte TE/TE64 header with explicit machine-based widths, stripped-prefix translation, entry/sections, bounded relocation/debug records, raw fallback and exact patch/save/reopen. Unknown types/machines stay explicit. TE naming is specification-based; original HIEW TE dialog parity is not claimed. |
| FMT-009 | Partial | [NetWare], [NetWare replay], [NetWare records](format-records.md#netwarex86-nlm-lan-and-dsk): version 4 x86 NLM/LAN/DSK header and payload bounds, checked procedures, autoload dependencies, public/debug symbols, external reference records and fixup sites, and supported local fixup destinations. Symbols and structure records retain raw access and checked file targets. Native header, flags, and autoload panels follow the registered Windows reference. Checked optional version, copyright, extended and vendor records expose their file spans. The native summary displays the product version within the measured C2h prefix. Full values and source spans stay available through the field and structure views. Packed or other variants, shared loader data, and structured header edits remain open. |
| FMT-010 | Partial | [Capabilities]: finite evaluated WASM-module and ar-member candidates with generated experiment plans and explicit unavailable entries. The extension loader and added format readers remain unimplemented. |
| FMT-011 | Partial | [Analysis], [TE], [Records]: TE/TE64, initial [DOS] MZ, [NE] and [NetWare] NLM/LAN/DSK inspection are available. [LE/LX](format-records.md#linear-executables-le-and-lx) have checked header and page mappings. Loader behavior and remaining legacy metadata stay required. |
| FMT-012 | Implemented | [A], [T], [ACLI]: failed/unsupported detection retains raw access and a diagnostic; --headers fails clearly while --dump remains available. Malformed Mach-O symbol tables, relocations, thread states, and process entry declarations retain checked mappings and independent records. |
| FMT-013 | Implemented | [F], [S], [T], [ST], [Structure commands], [Structures UI], [ELF navigation], [Compressed ELF tests]: ../crates/hiewbie-core/src/compressed_section_tests.rs
[ELF CLI]: interpreted fields, symbols and format records retain exact backing ranges; metadata/source and checked target navigation are separate. |
| FMT-014 | Partial | [F], [A], [Mach-O], [TE], [Records], [ELF parser], [ELF navigation]: zero-fill, overlays and disk padding never acquire invented bytes; SG_HIGHVM prefixes, TE backing semantics, [DOS] overlay boundaries and ELF NOBITS/compressed/TLS distinctions have known-answer tests. The [image range map](format-records.md#inspecting-file-and-virtual-ranges) exposes checked physical spans and declared zero-fill in the terminal and headless output. PE tail rows distinguish certificate, file-only debug and COFF metadata from unclaimed overlay bytes and stored padding. A damaged file metadata extent leaves checked spans and raw unclassified bytes visible in native and headless range views. ELF and Mach-O distinguish checked out-of-map file data from the unclaimed tail and identify incomplete inventories. Further format-specific classification and non-file-backed metadata remain open. |
| FMT-015 | Implemented | [F], [S], [ACLI], [SCLI], [Records], [Fuzz]: current readers bound reads, parsed tables, counts, names, fields, records, notes and retained text, including combined fat-member/container metadata. Generated symbol/TE/relocation/thread seeds, sparse sources, malformed counts and coverage-guided adapters exercise budget and raw-fallback invariants. |
| FMT-016 | Implemented | [A], [T], [README]: navigating and editing backing bytes is explicitly separate from executable rebuilding; no structural rebuild action exists yet. [Records] documents stale metadata selection and checks section, symbol, and range offsets across logical edits and native saves. |
| FMT-017 | Implemented | [N], [PE checksum repair], [Structures CLI]: raw saves preserve untouched certificate and code-signature bytes. The pending-patch review uses persisted PE and Mach-O metadata to describe potential signature impact. Validity and signing remain outside repair. |
| FMT-018 | Implemented | [F], [D], [A], [ACLI], [P]: executable/instruction fixtures are generated or independently written; no proprietary binary samples are required. |

## SEARCH

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| SEARCH-001 | Partial | [C], [T], [P], [Web test], [Reference]: Exact bytes, Hex nibble masks, UTF-8 with ASCII case folding, and user XLT input and case maps in native Text. Core tests compare bounded forward and backward masks with independent sliding windows. Native and browser replays cover the shared Hex syntax and exact offsets. CP437 and CP866 case comparison, UTF-16LE/BE with F6 alignment, and source-byte field round trips have native regressions. [Registered Windows search replay](reference/hiew-8.63.md#registered-windows-search-replay) confirms Alt+? with a whole-byte wildcard in both fields and across Tab. Native regressions and the [wildcard field replay](evidence/native-search-wildcard-fields.cast) preserve that wildcard through character conversion and case-aware repeat. History retains the pattern, and a literal question mark remains distinct. The [registered Windows replay](reference/hiew-8.63.md#registered-windows-search-replay) confirms the F7 panel and appending encoded bytes to the native Hex query. A registered Windows replay and native PTY confirm that a final Hex digit `4` previews and searches for `40`. Nine paired Windows frames confirm Hex byte spacing and caret movement past separator cells. The Unicode OEM Search prompt matched glyphs, colors, and caret coordinates in 25 paired Windows frames at three sizes. Native regressions cover the single field, case and alignment controls, and byte-query history. Exact encoding-list behavior and the remaining cross-mode search comparisons are open. |
| SEARCH-002 | Partial | [C], [T], [P], [Reference]: forward/backward, repeat from the last hit, explicit resets and cancellation; F4 selects whole file or a completed block. [Block observation] records the first original hit. Tests cover retained profile and block scope plus UTF-16 words split across chunks in both directions. [Search controls replay] covers Alt+F7 direction reversal and Ctrl+F7 Other without replacing the saved pattern continuation. The paired registered Windows replay and native regressions cover Other crossing a mark, GoLast retaining its pattern hit, forward navigation to EOF from a nonzero byte, forward `None` from zero or blank EOF, backward `None`, centering Hex hits already visible or outside the current page at 80×25 and 100×35, and restoring the original viewport after centering at the same Hex byte. The zero-miss regression preserves the viewport, captured pattern, and navigation history. Native tests preserve accepted query history after cancellation. A paired Windows replay and native regressions cover XLT F7 prefill under a different single-byte table and exact matching from Hex. Explicit history recall still checks the recorded table. Shift+F7 retains the recorded case map. The sparse PTY checks cancellation and history after both exact and masked scans. The [registered Windows search replay](reference/hiew-8.63.md#registered-windows-search-replay) confirms continuation across Goto and a miss, direction-aware Other, and the unmarked Block alert. Completed forward/backward misses display the inclusive file or block boundary while preserving viewport and cursor. An immediate exhausted repeat from the last hit at EOF keeps the ordinary title. Native cell and PTY regressions cover the alert and dismissal. Registered Hex and Text forward repeat skip overlapping hits, while Hex backward repeat allows them. The native regression checks both directions, a direction change, exact and masked Hex patterns, and Text. Both endpoint keys restart repeat in its active direction. Hiewbie retains block scope in both directions after a reset. F7 restores compatible completed hits and misses in the accepted field. First entry replaces the prefill, and cancellation preserves the prior query and continuation. The Unicode OEM regression repeats an Even query and verifies exact comparison at an Odd offset while preserving the previous query and position on cancellation. |
| SEARCH-003 | Partial | [Strings tests], [Strings UI], [Strings replay]: bounded ASCII/CP437/CP866/UTF-8/UTF-16 collection, scoped exact spans, wildcard filtering, goto and return, and shared instruction reference search. [Encoded strings replay] verifies inherited Text alignment and exact file navigation. [Strings tests] cover XLT display mapping and Windows-code-page glyph conversion. Original screen geometry, Store, and broader reference integration remain open. |
| SEARCH-004 | Planned | No implementation or test evidence yet; the full specification entry remains required. |

The [held Shift replay][Held Shift replay] exercises repeat search when Shift
arrives independently from the function key or accompanies an extended
function number without a separate modifier event. [T] checks the matched byte range
in Text, Hex, and Decode cells. The [encoded search replay][Encoded search replay]
covers an odd-aligned UTF-16LE query, switching fields, repeating, and saving a
single marker byte at the repeated hit. The [registered Windows replay](reference/hiew-8.63.md#registered-windows-search-replay) confirms the blue-on-gray Text match and viewport placement. The [native Text replay](evidence/native-search-placement.cast) checks both placements and unchanged bytes. Candidate cell tests verify both in-view and centered offscreen matches. Other modes and exact style lifetime still require paired measurements.

## META

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| META-001 | Partial | [A], [T], [Bookmark observation], [Bookmark replay]: in-memory screen bookmarks are separate from navigation return. Persistent annotations, color ranges, and bookmark storage remain open. |
| META-002 | Planned | No implementation or test evidence yet; the full specification entry remains required. |
| META-003 | Planned | No implementation or test evidence yet; the full specification entry remains required. |

## CALC

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| CALC-001 | Implemented | [Calculator contract], [Calculator tests], [A], [T], [Calculator observation], [Calculator replay]: wrapping and checked 64-bit expressions with a documented precedence/base/operator corpus, bounded cursor reads and precise errors; regression coverage preserves pending bytes, undo/redo, cursor and search state. The title identifies checked evaluation. Broader original-runtime differential capture remains in [#24](https://github.com/stokaro/hiewbie/issues/24); independent corpus results are not new reference observations. |
| CALC-002 | Implemented | [Calculator contract], [Commands], [Calculator tests], [T], [Calculator replay]: tag case and b/w/d/q identify signedness and 8/16/32/64-bit width. Explicit per-read :le/:be suffixes select byte order; bare tags preserve legacy LE. All widths, sign extension, mixed orders, unaligned/EOF reads and invalid qualifiers have generated tests. |

## CRYPT

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| CRYPT-001 | Planned | No implementation or test evidence yet; the full specification entry remains required. |
| CRYPT-002 | Planned | No implementation or test evidence yet; the full specification entry remains required. |
| CRYPT-003 | Planned | No implementation or test evidence yet; the full specification entry remains required. |

## MACRO

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| MACRO-001 | Partial | [Commands], [P]: native record, inspect, rename, reorder or delete steps, save/load, clear, startup playback, and browser playback use portable JSON. The native PTY checks a renamed and reordered recording through save, load, and exact-byte replay. The observed HIEW signature gets a format-specific rejection. Legacy playback and unsupported recorded actions remain open. |
| MACRO-002 | Partial | [C], [ACLI], [P]: schema and sampled-source checks run before playback. Completed edits stay in the ordinary transaction and require an explicit save. Native PTY and browser playback verify committed or downloaded bytes after an explicit save action. Complete target/context preconditions and the platform matrix remain open. |

## TERM

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| TERM-001 | Partial | [Build]: six native CI jobs run shared fixtures. The [RISC-V qualifier] and [FreeBSD qualifier] run the packaged editor in Ubuntu 24.04 RISC-V and FreeBSD 14.5 x64 and ARM64 under QEMU. Inspect the source commit's CI evidence for results. The full required host/runtime matrix remains incomplete. |
| TERM-002 | Partial | [Input], [P]: The macOS Kitty probe confirmed standalone modifier edges. macOS PTY covers Cmd+Up and Cmd+Down on legacy VT. iTerm2 3.7.9 activates the optional hiewbie profile for the foreground editor and restores the previous profile on exit. A default-profile trial with the Codex Kitty flags did not deliver Cmd arrows. The user confirmed Cmd-arrow navigation after approving a temporary mapping in a separate iTerm2 session. Broader physical keyboard and Terminal.app coverage remains open. |
| TERM-003 | Partial | [P], [T]: Unix PTY exercises Code, headers, branch navigation, and editing. A Windows Server Core console replay injects native modifier records and checks the bar and license. Windows Terminal physical input coverage is pending. |
| TERM-004 | Implemented | [Input]: Linux ARM64 replay through tmux and loopback OpenSSH used only the keys delivered to the terminal. F1, Tab, and Enter run Shift+F1 from the menu and Escape closes both layers. Inner and outer termios, fixture bytes, and modification time match before and after the session. |
| TERM-005 | Partial | [Input], [P]: Kitty keyboard negotiation and restoration on Unix plus the legacy Help fallback. Native PTY covers complete, flags-only, and missing negotiation replies under the same bounded startup behavior. The terminal application and multiplexer matrix remains open. |
| TERM-006 | Partial | [T], [P]: Ordinary F-keys, modified editor commands, and a legacy PTY scenario for the modifier menu. The Windows console reader handles standalone modifier records. A user confirmed physical modifier keys on Windows. The full terminal, Option/Alt, and modified-key matrix remains pending. |
| TERM-007 | Implemented | [Input], [README]: Fn/media-key conflicts and Ctrl fallbacks documented; no settings changed. |
| TERM-008 | Partial | [T], [P], [Input], [Commands]: The editor Help menu exposes modified F-key commands and license information through ordinary keys. Space runs enabled document Help rows through the same dispatch as physical function keys. Unit tests compare Goto and Insert, check unavailable rows and repeat, and verify the source bytes and generation. The legacy PTY runs Goto from a document Help row and from the key-layer menu. The [Help row replay] shows the direct route. [Function bar replay] opens the same extensions catalog with the Hem slot at 127 columns and Ctrl+N at 80 columns. Coverage for context-specific actions outside the catalog remains open. |
| TERM-009 | Implemented | [T], [P], [Web test]: recognized paste is bounded field data in supported prompts. Control bytes, invalid field data, and oversized input do not modify the field or dispatch commands. Windows clipboard shortcuts read only for the active prompt. Native Code assembly, nested fill assembly, and Hex or CP437 fill-pattern input use the same control-data boundary. [P] checks that a pasted instruction edits only the fill draft until explicitly submitted. Native copy, block import and export, and patch paths have bounded paste and per-field history. PTY replays assert that pasted commands cannot submit confirmations and that recalling a field does not write output. CodePg, the strings filter, manifest paths, and Dword/Qword values use the same boundary and per-field histories. [T] and [P] verify recall without confirmation and rejection of pasted terminal controls in these fields. [Windows prompt replay] covers explicit clipboard reads in the same four dialogs, with exact saved bytes and recovery of the primary console. Macro load, save, and rename use the same field editor with separate success-only histories. [T] verifies nested Help, caret, and pending Hex state. [P] checks successful-path recall and the refusal to replace an existing recording. Windows x64 ConPTY also sends raw bracketed paste through the input pipe with mouse capture active. The Search field accepts valid text and rejects Enter, F10, and input larger than the transport cap without changing the draft. The full native prompt and terminal application matrices remain open. |
| TERM-010 | Partial | [T], [CLI], [ACLI], [N]: native/Unicode paths and escaping of metadata, decoder text and errors; Native UTF-8, UTF-16 and numeric legacy output preserve byte spans. Full width corpus and host conversion parity pending. |
| TERM-011 | Implemented | [T], [P]: tiny/narrow/large cells and real PTY resize. |
| TERM-012 | Partial | [P], [PH], [Input]: raw/alternate/paste/cursor cleanup and native caret output covered in Unix PTY. Configured shape reset, caret visibility, and nibble/field coordinates have [Cursor replay] evidence. Unix PTY verifies mouse acquisition and opt-out, job-control suspension and redraw, and cleanup on SIGHUP, SIGINT, and SIGTERM. Windows x64 ConPTY verifies inherited input and output flags, primary screen and cursor restoration on exit, error, and delivered control events, including sequential sessions with inherited VT output disabled. The bracketed-paste replay verifies that mouse and VT input coexist and restores the exact inherited flags. Windows ARM64 ConPTY verifies the same prompt and lifecycle fixtures. Linux x64 xterm 379 verifies inherited visible and hidden bar restoration in both terminal replies and rendered pixels. It also verifies seven inherited DEC mode states after exit, including an alternate mouse protocol replaced temporarily. [P] replays inherited mode restoration at suspend, resume, and SIGTERM. Other emulator appearance checks remain open. |
| TERM-013 | Implemented | [Input], [P], [CLI]: Opt-in `--key-report` reports protocol, decoded events, original Win32 shortcut records, exact Unix shortcut bytes, and VT shortcut bytes reconstructed from Windows console packets. ConPTY verifies Alt+F3 and Alt+P byte reports and redaction of plain typing and paste. PTY coverage includes Kitty edges and repeat, fragmented CSI-u, bare and adjacent Esc, and legacy fallback. Ordinary typing, paste, and Kitty associated text are omitted. |

## DEV

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| DEV-001 | Planned | No implementation or test evidence yet; the full specification entry remains required. |
| DEV-002 | Planned | No implementation or test evidence yet; the full specification entry remains required. |
| DEV-003 | Planned | No implementation or test evidence yet; the full specification entry remains required. |
| DEV-004 | Implemented | [N], [P]: ordinary file access needs no device adapter or device privileges. |
| DEV-005 | Planned | No implementation or test evidence yet; the full specification entry remains required. |
| DEV-006 | Implemented | [Capabilities], [Capability tests], [Runtime]: native text/JSON capability output exposes unavailable devices, portable extensions and HEM adapter; all host targets retain baseline, pending evidence and blocker metadata. |

## EXT

The [executable Wasm probe](adr/0008-wasm-plugin-runtime.md) exercises two guest languages
through a native interpreter and Chromium worker. It verifies revision-bound
proposals, discovery errors, cancellation, and bounded access above 4 GiB.
The experiment qualifies the approach for #154. EXT coverage still depends on
the shipped editor, command discovery, and full extension points.

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| EXT-001 | Partial | [Extensions]: bounded navigation and transformations with bundled and local manifests. Annotation, view, and format hooks remain open. |
| EXT-002 | Partial | [Extensions]: atomic block overwrite, read-only enforcement, undo, redo, and bounded reads use the shared core. Future extension points need further coverage. |
| EXT-003 | Partial | [Extensions]: version 1 manifest grammar, validation, lifetime and limits are documented. The portable interface for remaining extension points is open. |
| EXT-004 | Partial | [Extensions]: native F11/Ctrl+N and browser Hem access, local registration, keyboard and mouse selection, and contextual errors. Original HEM dialog geometry and native ABI integration remain unobserved. |
| EXT-005 | Partial | The [author specification](https://www.hiew.ru/hem.html) describes native DLL initialization and the gateway. The [HEM probe] uses independent Windows DLLs, without verifying the original gateway ABI. |
| EXT-006 | Implemented | [Extensions], [HEM probe]: the portable capability and Windows HEM DLL capability have independent status and a host/ABI matrix. |
| EXT-007 | Verified | [Extensions], [HEM probe]: documented defer decision with x64 native and x86 WOW64 loader evidence. The ARM64 matrix row is an architecture constraint, with runtime still unverified. |
| EXT-008 | Implemented | [Extensions], [P], [Web test]: terminal and browser load portable manifests and stage shared changes while explicitly reporting that HEM DLL loading is unavailable. |

## TEST

| Requirement | Status | Evidence and remaining difference |
| --- | --- | --- |
| TEST-001 | Implemented | [P], [Recording], [Observation]: generated scenarios replay mode choice, source-byte restore, entry/VA goto, Code branch/return, byte edit and save through a real PTY; selected original behavior is recorded, while automated differential replay remains pending. |
| TEST-002 | Implemented | [N], [P]: discard checks expected bytes and mtime on generated ordinary files. |
| TEST-003 | Implemented | [N], [P]: exact persisted byte changes; reopen via file reads. |
| TEST-004 | Implemented | [Patch preview] and [Assembly UI] exercise invalid and oversized encodings with exact unchanged bytes, dirty state, or undo history checks. |
| TEST-005 | Partial | [Assembly] and [AArch64 Assembly]: x86 near and short branches and A64 PC-relative operands encode at multiple actual addresses. [Patch preview] verifies exact relative replacements and one undo boundary in the core. [Assembly replay] covers save and reopen. Broader ISA checks remain open. |
| TEST-006 | Partial | [F], [D], [A], [ACLI]: host-independent x86 PE, ARM64 Mach-O and ELF fixtures are shared by six native CI jobs. The [RISC-V qualifier] exercises x86 Code on Ubuntu RISC-V. The [FreeBSD qualifier] runs the portable format/ISA and native persistence fixtures and exercises x86 and AArch64 Decode on both FreeBSD guests. The full host/runtime matrix remains incomplete. |
| TEST-007 | Partial | [N], [C], [F], [A], [T]: real Unix sparse file, synthetic 1 TiB format source and large-offset code windows. The [RISC-V qualifier] navigates a sparse file beyond 4 GiB in the terminal. The focused Unix save regression checks 16 MiB insertion and deletion, a shifted overwrite, undo/redo, discard, and exact sparse replacement beyond 4 GiB. The full interactive resource benchmark remains pending. |
| TEST-008 | Partial | [C], [T]: chunk-boundary literal matches in both directions, cancellation, and [native PTY search replay][Search replay]; latency benchmark pending. |
| TEST-009 | Partial | [C], [T], [Block export], [Block replay]: overlapping overwrites and history, reversed marks, fixed range search, export cancellation, exact raw output and append. The translated export test covers bounded chunks, pending edits, and preservation of existing bytes outside the destination range. [Structural tests] and [Structural replay] cover EOF, shifted patches, provenance and exact structural saves. The native PTY checks F3 and Backspace on pending and saved insertions against the Windows reference observation. [Block transfer tests] cover overlapping transfers, no-op history, checked ranges, and source faults. [Block fill replay] and core tests cover canceled checks, faults, history, and exact save. [Block import tests] cover exact 16 MiB undo/redo/save, alias rejection, conflicts, and late cancellation. |
| TEST-010 | Implemented | [F], [D], [A], [ACLI], [Fuzz]: generated malformed/truncated formats, arithmetic overflow, overlaps, zero-fill and unmapped VAs; native/WASM corpus replay and separately budgeted coverage-guided CI. No exhaustive or complete-conformance claim. |
| TEST-011 | Partial | [P], [T], [Cursor replay], [Dialog observation]: F-keys, Ctrl, paste, resize, cleanup, and native cursor focus subset. [Modifier coverage](adr/0002-terminal-input.md#modifier-input-and-fallback) includes a legacy PTY and a Windows console replay. Unix PTY exercises external job control, termination, and resizing during file replacement. Windows x64 ConPTY covers Search resizing and Ctrl+C/Ctrl+Break while Search is open. The [detached ConPTY host] also runs the native prompt and screen-copy scenarios and the render, input, and replacement fault regression from redirected Windows streams. The Windows application and minimum-runtime matrix remains pending. |
| TEST-012 | Implemented | [A], [T], [ACLI]: malformed formats, unknown machines and unavailable decoding retain raw inspection/editing; explicit profile override can decode raw bytes. |
| TEST-013 | Partial | [N], [T], [Storage]: Child-process termination verifies recovery and corruption rejection around replacement, and injected I/O failures exercise exact retries across commit boundaries. Generated ACL fixtures cover Linux POSIX entries, ordered macOS ACEs, inherited staging permissions, and late ACL conflicts. The FreeBSD guest includes UFS fixtures for user xattrs, both ACL brands, and ownership refusal. NTFS fixtures cover named streams, DACL and inheritance, integrity-label refusal, sharing violations, and late conflicts. Power-loss qualification remains open. |
| TEST-014 | Partial | [Web test]: Chromium launches the packaged site with dependency notices and tests local import, Text/Hex/Decode, branch return, search, editing, and exact download, including reads beyond 4 GiB. The [RISC-V qualifier] and [FreeBSD qualifier] run the inspected executables from their tarballs, verify exact edits and cleanup, and verify the archives including locked notices. The remaining artifacts still need release qualification. |

[RISC-V qualifier]: build-and-release.md#linux-risc-v-release-candidate
[FreeBSD qualifier]: build-and-release.md#freebsd-release-candidates
[JumpTable replay]: evidence/native-jump-table.cast
[Registered history observation]: evidence/hiew-8.63-windows-navigation-history.json
[Navigation return tests]: ../crates/hiewbie-core/src/navigation_tests.rs
[Navigation return replay]: evidence/native-navigation-return.cast

## Evidence index

The [integer tests][Integer tests] and [native replay][Integer replay] cover
checked field widths, byte orders, source-read failure, one-step undo/redo,
and exact saved bytes for the `EDIT-005`, `EDIT-008`, and `EDIT-009` subsets.
For `UI-005`, `UI-010`, and `KEY-002`, the [native tests][T] compare catalog
availability and numeric writes with the function keys and editor dispatch.
The generated [PTY scenario][P] cancels a named bit editor and completes
the pending Hex byte before saving.
General block/device behavior and paired original-runtime evidence remain open.

[C]: ../crates/hiewbie-core/src/tests.rs
[Integer tests]: ../crates/hiewbie-core/src/command/integer_edit.rs
[Integer replay]: evidence/integer-edit.cast
[Help row replay]: evidence/document-help-goto.cast
[Function bar replay]: evidence/native-function-bar.cast
[F]: ../crates/hiewbie-core/src/formats/tests.rs
[ELF records]: elf-structures.md
[ELF parser]: ../crates/hiewbie-core/src/formats/elf_structure_tests.rs
[ELF navigation]: ../crates/hiewbie-core/src/elf_structure_navigation_tests.rs
[ELF CLI]: ../crates/hiewbie/tests/elf_structures_cli.rs
[ELF loader]: ../crates/hiewbie-core/src/symbols/elf_dynamic_tests.rs
[Symbol CLI]: ../crates/hiewbie/tests/symbol_cli.rs
[ELF replay]: evidence/elf-structures.cast
[Mach-O]: ../crates/hiewbie-core/src/formats/macho_tests.rs
[TE]: ../crates/hiewbie-core/src/formats/te_tests.rs
[Records]: format-records.md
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
[Encoded strings replay]: evidence/native-encoded-strings.cast
[Text block export replay]: evidence/native-text-block-export.cast
[Base replay]: evidence/native-display-base.cast
[Base observations]: reference/hiew-8.63.md#display-base
[PE Goto tests]: ../crates/hiewbie-core/src/pe_navigation_tests.rs
[PE Goto replay]: evidence/native-pe-goto.cast
[Recording]: evidence/executable-analysis.cast
[PE header replay]: evidence/executable-analysis.cast
[Storage]: adr/0001-document-storage.md
[Input]: adr/0002-terminal-input.md
[Observation]: evidence/hiew-8.63-windows-observation.json
[Build]: adr/0003-build-targets.md
[Runtime]: build-and-release.md
[Capabilities]: capabilities.md
[Capability tests]: ../crates/hiewbie-core/src/capabilities_tests.rs
[Fuzz]: fuzzing.md
[Assembly]: x86-text-assembly.md
[AArch64 Assembly]: aarch64-text-assembly.md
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
[HEM probe]: ../experiments/hem-loader/README.md

[PE checksum repair]: commands.md#pe-checksum-repair
[sparse PE fixture]: ../crates/hiewbie/tests/pe_checksum.rs
