# HIEW compatibility and acceptance specification

This document defines the intended behavior. The [compatibility ledger](compatibility-status.md)
records implementation status and differences for every requirement.
The [test report](evidence/requirement-replay.md) names the revision,
fixture and check for each row. [Release acceptance](build-and-release.md#10-delivery-phases-and-release-gates)
also requires package and publication evidence.
Project name, repository name, and executable name are **hiewbie**.

## 1. Purpose and evidence

Build a native Rust terminal editor for macOS, Windows, Linux, and FreeBSD.
Achieve full HIEW 8.63 feature parity while preserving familiar commands and
workflows, and extend those workflows with additional capabilities. HIEW 8.63
is the permanent parity baseline. Later release parity is best effort:
documented differences are acceptable, and an original later runtime is not
an acceptance gate. Capabilities explicitly required below remain mandatory.
Compatibility includes navigation, interpretation, and resulting bytes as
well as presentation. macOS requirements cover both Apple Silicon and Intel.

Evidence categories used below:

- **Official**: the original author's HIEW feature page or HEM documentation.
- **Community**: the Hiew Documentation Project linked by the official website.
- **Bundled**: the author's documentation supplied with a named local reference
  version; this is documented behavior, not a runtime observation.
- **Proposed**: a hiewbie requirement or improvement, not a claim about HIEW.
- **Verify**: baseline behavior requiring a recorded comparison with a lawful
  HIEW 8.63 reference copy. Later-version differences use the evidence and
  design boundaries in the [post-8.63 inventory](post-8.63-inventory.md).

The researched official page identifies console HIEW VIII as 8.89F/8.90C.
Hiewix is a separate WinAPI presentation; it does not define hiewbie's UI technology.
Record the exact reference version, terminal, fixture, and observation date for
available comparisons. Later-version implementation does not require an original
runtime comparison.
The compatibility ledger must identify evidence and intentional differences per requirement.
Do not infer original behavior from another clone's implementation.

The [8.63 reference audit][S12] adds a versioned bundled-documentation baseline,
25 differential scenarios, and a later Windows runtime observation of the primary
views and selected workflows. Its earlier Wine startup attempt remains recorded
as an environment-specific failure. Use this baseline as evidence for the
recorded scenarios. The official feature-page snapshot and other versioned
evidence inform later best effort additions without expanding the 8.63 parity
baseline.

### 1.1 Official feature inventory

The official page advertises text, hex, and disassembler views; x86-64 assembly
and disassembly including AVX; ARMv6 disassembly; executable-format navigation;
branch navigation; instruction-pattern search; block operations; multi-file
search and replacement; macros; Unicode; a 64-bit calculator and transform
interpreter; physical/logical devices; and HEM extensions.
Its format list includes NE, LE, LX, PE/PE32+, little-endian ELF/ELF64 and
Mach-O, TE/TE64, and NetWare modules. Some listed features postdate 8.63;
the requirements below identify which capabilities remain mandatory, while
additional later workflows are tracked separately. Sources: [S1], [S3].
ARM64, broader endianness, and additional instruction sets are hiewbie additions.

## 2. Compatibility contract

- **UI-001**: Provide Text, Hex, and Code modes with a shared document and cursor.
- **UI-002**: Use a HIEW-style keymap and compact function-key bar by default.
- **UI-003**: Keep current address, bitness, architecture, mode, and dirty state visible.
- **UI-004**: Preserve useful position and navigation state across mode switches.
  A file opened without startup options starts in Text at offset zero.
  Entering Text uses the start of the physical line when it is within the
  backward scan limit. Keep the exact entry byte for an immediate return to
  Hex or Decode. Text scrolling, Goto, and successful Search establish a new
  position for the return.
  For numeric Hex startup, keep the first page when it contains the selected
  byte. Otherwise start on the selected byte's row. The last legacy `/O`
  option in the launch supplies the effective mode and position, and
  explicit argument opens reapply them.
  For x86 Decode, End on startup and Ctrl+End show the last page. Page Down
  in the last viewport selects the start of its final instruction and retains
  the viewport. Goto and byte-search results place the selected byte around
  the middle row without changing its physical offset. Centered x86
  navigation resolves preceding rows from a full viewport of maximum-width
  instructions, including compact padding within that bounded context.
  Up within the page selects the previous displayed row. At the top of
  an x86 Decode page, retrace an available forward step or use the same
  bounded context to reveal one preceding row. Preserve the observed
  change of alignment when that row spans the old top byte.
  In native Decode edit, Up and Down scroll by one instruction at the
  screen edges, keeping the active digit and the edit transaction
  ([DEC-40](ux-deviations.md#dec-40)). Reuse known row starts only while
  the bytes and decoder still match. Bound backward decoding independently
  of file size. During native F3 edit, Page Up and Page Down follow the
  view destinations and keep the active digit and unsaved bytes. Preserve
  the Hex column and allow returning from a one-byte final page
  ([HEX-01](ux-deviations.md#hex-01)). In Decode, use instruction boundaries
  from the edited bytes ([DEC-41](ux-deviations.md#dec-41)).
  Following a numbered code target in the HIEW x86 profile starts the
  viewport at the destination. Branch return restores the originating
  viewport and selected byte.
  When switching from Hex to Decode, keep the first Decode page if it contains
  the selected byte. Otherwise decode from the selected byte.
  Switching to Hex immediately after an x86 Decode reference hit centers the
  selected byte using the Hex page geometry. A visit to Text keeps that
  placement until the next navigation action. Cursor movement, Goto, and
  canceling the mode chooser clear it.
- **UI-005**: Resolve commands by state: viewing, editing, selection, or active dialog.
- **UI-006**: Show the effective bindings for the current state and modifiers.
- **UI-007**: Support keyboard-only operation; mouse operation is supplementary.
- **UI-008**: Match the HIEW 8.63 screen at first glance when the terminal
  dimensions, terminal settings, and application state match. Include border
  types, padding, shadows, field positions, and native caret in the comparison.
  Preserve the dense 80x25 layout. Above 80 columns, distribute the visible
  function-key slots over the full terminal width ([BAR-01](ux-deviations.md#bar-01)).
  Hex can use 32 bytes per row when the complete address, bytes and
  characters fit. Preserve the 16-byte limit with `--hiew-layout` or a
  saved profile. Keep the current byte and any pending digit on resize
  or a session layout change ([WIDE-01](ux-deviations.md#wide-01),
  [WIDE-02](ux-deviations.md#wide-02)).
  The optional [Inspector](commands.md#inspector) gets spare cells only.
  Keep the document stride, selection, pending digit, jump keys and return
  positions intact ([WIDE-06](ux-deviations.md#wide-06),
  [WIDE-07](ux-deviations.md#wide-07), [WIDE-08](ux-deviations.md#wide-08)).
  Above 100 columns, center native Help frames at 88 columns in the wide
  layout, or wider when a row needs the room. The classic layout keeps
  HIEW's six-column side insets ([WIDE-03](ux-deviations.md#wide-03),
  [WIDE-05](ux-deviations.md#wide-05)).
  In translation table Help, show all six Text commands together when at least
  14 terminal rows are available ([WIDE-04](ux-deviations.md#wide-04)).
  Keep the selected row visible across both width and height changes.
  On return from native Hex edit, highlight both digits of the selected
  byte together. Never expose the terminal's block cursor over either
  digit while waiting for the view to be drawn.
  Verify resize behavior separately.
  Display native filesystem attributes with the host's conventions, including
  HIEW's DOS attribute cells on Windows and POSIX file modes on Unix.
  Wide Files adds [type marks](ux-deviations.md#file-02) beside host filenames.
  Wide Decode fits [long labels](ux-deviations.md#dec-42) above the corresponding
  instruction with the same address. Wide native and browser Decode display
  [readable Rust symbols](ux-deviations.md#dec-43) in the listing.
  At more than 100 columns, Decode shows [verified executable headers](ux-deviations.md#dec-44)
  as data with one row per field for Mach-O, ELF, and PE.
  For a plugin screen with a versioned later original recording, match the
  later visible UI where it supersedes the older baseline. Keep the two
  references and their unobserved details separate in the evidence record.
  Keep the editor visible during an F9 save to the original path. If the
  save takes longer, show progress and cancellation status in the command bar.
  Later original HIEW recordings may supplement a named workflow's visual
  acceptance when their version is recorded; they do not replace the 8.63
  runtime oracle.
- **UI-009**: Offer original-style colors plus accessible alternatives without workflow changes.
- **UI-010**: Keep every command reachable when the terminal cannot transmit its usual chord.
- **UI-011**: Record visible deviations explicitly; never silently redefine a familiar command.
  As an additive Text feature, the encoding picker can inspect a file prefix
  or a marked physical range. Auto preserves Unicode precedence and admits
  only the legacy profiles qualified in [ADR 0010](adr/0010-bounded-encoding-detection.md).
- **UI-012**: Provide contextual help, a command index, and key-event diagnostics.
- **UI-013**: Opening a file must not wait for whole-file disassembly or reference indexing.
- **UI-014**: Work offline; ordinary inspection and editing must not require a service.
- **UI-015**: Restore terminal state after normal exit, errors, and recoverable failures.
- **UI-016**: Store versioned local preferences and per-document session state separately. Define profile and CLI precedence, validation fallback, and bounded atomic persistence.
  The profile's [Hex row width](settings.md#hex-row-width) follows the
  same rules and applies to subsequent documents in that session.

### 2.1 Initial binding inventory

This is a condensed documented baseline, not a complete keymap. Sources: [S2], [S12].
The implemented subset is documented in [commands.md](commands.md). Remaining
bindings stay planned. Validate contextual details before declaring HIEW parity.

| Context | Keys | Action |
|---|---|---|
| View | Enter | Cycle Text / Hex / Code |
| View | F4 | Select view mode; exact original interaction requires observation |
| Hex / Code view | F3 | Begin editing |
| Edit | F9 / Esc | Save / discard |
| Hex / Code edit | F3 / Backspace | Restore the original current / previous byte |
| Hex edit | Tab | Switch hex/character input |
| Code edit | Tab / Enter / F2 | Edit the current instruction in the assembler |
| Hex edit | F4 / F5 / F6 | Edit byte, word, or dword bits |
| Hex edit | Alt+F3 / Alt+F4 | Enter a dword or qword value |
| Bit edit | F2 / F3 / F9 / Backspace | Invert current, restore current, apply, restore previous |
| View | F5 | Goto |
| Hex / Code view | Ctrl+F5 | Set the display base, including the current-position form |
| Hex view | F6 | Find data reference |
| Code view | F6 / Ctrl+F6 | References / next reference |
| Code view | Alt+F9 | Toggle instruction-aligned and byte-by-byte reference scanning |
| Text view | F6 / Ctrl+F6 | Select line endings / toggle tab expansion |
| View | F7 / Ctrl+Enter / Shift+F7 | Search / repeat / repeat |
| Search | F2 / F4 / F5 / F6 / F7 | Direction / block scope / last hit / Unicode alignment / instruction input |
| Search | F8 / F9 / Alt+S / Alt+Shift+S | Stopped position / bytes at the cursor / 16 bytes / 48 bytes (hiewbie extension) |
| Hex / Code view | F8 | Executable headers |
| Text view | F8 / Alt+F8 | Select translation table |
| Hex / Code view or edit | Alt+F8 | Select translation table. Editing lists single-byte tables |
| PE header | F5 / F6 / F7 / F9 | Entry / sections / imports / exports |
| Code | Default labels 1–9, A–Z / 0 | Follow target / return or cycle reference hits in the configured JumpTable order |
| View | Backspace | Return after goto/find/reference navigation |
| View | + / - | Save the screen in the first free slot / restore the active slot |
| View / edit | Alt+S | Save a recovery copy to a new path (hiewbie extension) |
| View | Alt+1…8 / Alt+Minus / Alt+0 | Restore a numbered slot / remove the active slot / clear all views' bookmarks |
| Code | Ctrl+F1 / Shift+F1 | Bitness / architecture |
| Code | / | Resynchronize decoding |
| Hex / Code view | * / [ / ] | Start, finish, or clear a block / go to its first or last byte |
| Hex / Code view | Ctrl+* or Ctrl+K / Alt+* | Select the whole file / adjust a fixed block boundary |
| Blocks | Insert | Insert/overwrite |
| Blocks | F2 / Ctrl+F2 | Export/import |
| Blocks | Alt+F2 | Pattern fill |
| Code, no block | Alt+F2 | NOP instruction |
| Blocks | Shift+F2/F5/F6 | Delete/copy/move |
| Hex / Decode view | F12 / Shift+F12 / ; | Names / name / comment |
| Hex view | Alt+M / Alt+N | Set color mark / next mark |
| View | Ctrl+F10 | Save analysis and session state |
| View | Alt+= | Calculator |
| View | Ctrl+. / Ctrl+- | Record/manage macros |
| View | F11 | Extensions |
| View | F9 / Tab | Open / next file |
| View | Esc / F10 | Quit with the opening / current modification time |

- **KEY-001**: Commands have stable identifiers, independent of physical key events.
- **KEY-002**: Menus, shortcuts, macros, and automation invoke the same command handlers.
- **KEY-003**: Preserve Goto syntax, including the hexadecimal default,
  decimal suffix t, relative +/-, and dotted addresses. PE supports dotted VAs
  and RVAs plus explicit section-relative expressions with two dots.
  Reject ambiguous or overflowing expressions.
- **KEY-004**: Preserve per-view navigation/bookmark behavior after recording
  its details. Remain within the active file and selected image when returning
  across successful Goto, search, reference, and executable target transitions. Keep
  the numbered screen slots, byte search continuation, and Code reference cycle
  available independently.
  Restore the active interpretation, transient screen slots, and accepted byte
  search when returning through History to an unchanged file. In a universal
  Mach-O, numbered slots restore their recorded member in each view.
  Center x86 Decode reference hits with the available instruction context. Restore
  their saved first visible rows when cycling through the hits.
- **KEY-005**: Verify edit-state F2 assembly, F3 byte restore, F10 truncation,
  exit/timestamp behavior, and modifier variants against the selected reference.
  The 8.63 help documents F3 restoring the current byte and Backspace the
  previous byte; neither means arbitrary last-command undo. Nibble and buffer
  boundaries and exact cursor movement require observation. Preserve the active
  digit and draft when a source read fails during a byte edit. H05 observed edit
  F9 returning to view and distinguishes the modification times left by view
  Esc and F10.
- **KEY-006**: Add recorded scenarios for every contextual collision, especially F2/F3/F9.
- **KEY-007**: Treat Esc as cancellation of the active operation before application exit.
- **KEY-008**: Macro recording stores meaningful commands and arguments, not terminal timing.

## 3. Document, editing, and persistence

All requirements in this section are proposed engineering contracts.

- **EDIT-001**: Raw bytes are authoritative; interpretations must not rewrite them implicitly.
- **EDIT-002**: Pending edits live in an overlay/transaction until an explicit save command.
- **EDIT-003**: Cancelling an edit transaction restores its starting state.
- **EDIT-004**: Distinguish pending transactions from previously saved changes.
  In the browser, F9 rebases the document onto a worker-owned in-memory source,
  returns to view without downloading, and retains a visible modified-session
  reminder until the original is reloaded or the session is closed. Downloading
  the current session is a separate command.
- **EDIT-005**: Provide undo/redo, with defined boundaries for byte, block, and assembly edits.
- **EDIT-006**: Implement overwrite, insert, delete, copy, move, fill, import, and export.
  In native Hex and Decode edit, F8 applies one accepted XOR pattern at the
  cursor. The exact pattern span must fit the file, and each application stages
  one overwrite independent of the block mark. Ctrl+F8 edits the pattern.
- **EDIT-007**: Define overlapping copy/move behavior and cover it with independent fixtures.
- **EDIT-008**: Reject out-of-range operations before any document or filesystem mutation.
- **EDIT-009**: Make logical edit transactions atomic; define persistence guarantees per storage backend.
  The [native pre-save journal](adr/0017-pending-edit-spill.md#pre-save-journal)
  binds pending regular-file changes to the opened revision. Recovery
  requires explicit acceptance, restores one undoable edit and leaves
  the original unchanged until a separate save. A damaged or mismatched
  draft cannot enter the document.
  A browser save commits only after the complete checked logical byte stream has
  been materialized. Cancellation or failure leaves the prior source and open
  transaction intact. Browser persistence never mutates the selected `File`;
  the user explicitly downloads a separate copy when required.
- **EDIT-010**: Make insert/overwrite state visible; never infer it from clipboard length.
- **EDIT-011**: Refresh affected disassembly, search results, and parsed structures after edits.
- **EDIT-012**: Save preserves untouched bytes exactly, including unknown fields and overlays.
- **EDIT-013**: Do not silently recalculate headers, relocations, or checksums during byte edits.
- **EDIT-014**: Expose deliberate format-aware repairs separately with a preview of changed bytes.
- **EDIT-015**: Read-only mode forbids persistence to the opened source through
  every command and extension path. Explicit exports use a separate destination
  subject to its own write capabilities.
- **EDIT-016**: Detect replacement/truncation of the backing file and avoid stale writes.
- **EDIT-017**: Failed saves retain recovery information and report the error plus any written/uncertain ranges; reconcile partial persistence before retrying.
- **EDIT-018**: Save semantics must cover permissions, symlinks, metadata, and partial I/O.
- **EDIT-019**: Preserve the executable bit on ordinary executable-file saves.
- **EDIT-020**: Display patch ranges and support exporting a reproducible patch description.
- **EDIT-021**: Define file-size-changing edits independently from executable relocation.
- **EDIT-022**: Treat malformed encodings as bytes; rendering must not destroy original data.
  In native Hex with Unicode OEM aligned, start F3 at the
  [selected physical byte](ux-deviations.md#h25-01). Follow each nibble in
  file order. Show a [missing high byte](ux-deviations.md#h25-03) as two
  zero digits. Padding has no selection target. Overwriting the last byte
  preserves file length. In the aligned Unicode OEM character column, treat
  a complete pair as one cell for movement, overwrite, restore and undo.
  At a partial word, overwrite only the existing low byte. Entering a new
  character at the next blank cell explicitly appends a word at the chosen
  alignment. In [Utf-8](ux-deviations.md#h25-02) keep one
  cell per byte across row and viewport boundaries. In
  [EDITMODE](ux-deviations.md#h03-01), confirming an XLT immediately
  changes the display and the translation of subsequent input. Preserve
  staged bytes and the pending nibble. Esc in the chooser cancels the
  selection. Esc in the editor discards the transaction.

## 4. Addressing and large files

- **ADDR-001**: Use distinct types for file offsets, RVAs, VAs, and container/slice offsets.
- **ADDR-002**: Use checked arithmetic and 64-bit file positions throughout the core.
- **ADDR-003**: Display the address domain and preserve it in history and annotations.
- **ADDR-004**: Reject unmapped VAs explicitly; do not fabricate file offsets for zero-fill data.
- **ADDR-005**: Validate mapping ranges, overflow, overlaps, and truncated tables.
- **ADDR-006**: Resolve fat Mach-O addresses within the selected slice before global translation.
- **ADDR-007**: Allow explicit base-address, bitness, endian, and architecture overrides for raw data.
- **ADDR-008**: Keep an address override visible and separate from parsed metadata.
- **IO-001**: Opening and browsing must not require an allocation proportional to file size.
- **IO-002**: Bound viewport, parser, decoder, search, and background-analysis memory separately.
- **IO-003**: Support files beyond 4 GiB and offsets crossing 32-bit boundaries.
- **IO-004**: File access may use paging or mappings; document concurrent-truncation handling.
- **IO-005**: Searches operate incrementally and find matches crossing chunk boundaries.
- **IO-006**: Long operations provide progress and cancellation without blocking input.
- **IO-007**: Prefer measured performance budgets over an unqualified "unlimited size" claim.

## 5. Instruction-set capabilities

Host CPU and inspected CPU are independent. Every release must publish its capability table.
A decoder being available does not establish assembly, symbols, or reference-analysis support.
The table describes the full goal. The [status ledger](compatibility-status.md)
records implemented decoding and remaining assembly/ISA work separately; the
table does not imply that a selected backend implements every extension.

| ID | Inspected ISA | Decode goal | Text assembly goal | Basis |
|---|---|---|---|---|
| ISA-001 | x86 16/32/64 | Required | Required | HIEW workflow baseline |
| ISA-002 | x86 extensions, including AVX | Required; versioned coverage | Required; versioned coverage | Official baseline [S1] |
| ISA-003 | ARMv6/ARM/Thumb | Required; explicit modes | Improvement, [ARMv4T to ARMv8](arm-text-assembly.md) | ARMv6 decode baseline [S1] |
| ISA-004 | AArch64/ARM64 | First-class requirement | First-class requirement | macOS improvement |
| ISA-005 | MIPS 32/64 | MIPS I to V, MIPS32 and MIPS64 up to Release 6, MIPS16e and microMIPS with an [optional plugin](../plugins/mips/README.md) | Evaluate independently | #965 |
| ISA-006 | PowerPC 32/64 | 601 to 750, G4, 970 and Power ISA 2.07 to 3.1 with an [optional plugin](../plugins/ppc/README.md) | Evaluate independently | #966 |
| ISA-007 | RISC-V 32/64 | RV32GC and RV64GC with an [optional plugin](../plugins/riscv/README.md) | Evaluate independently | #967 |
| ISA-008 | Additional backend architectures | Explicit roadmap entries; LoongArch LA64 and LA32, SPARC V8, V8+ and V9, ESA/390 and z/Architecture, eBPF, DEC Alpha, SuperH, EFI Byte Code, IA-64, the 68000, 6502, Z80, 8080 and 8051 families, the HuC6280, the Microchip PIC, the RCA 1802, CHIP-8, the TMS9900 and TMS9995, the 6809 and 6309, the 65C816, the SPC700, the SM83, the ARM7TDMI of the Game Boy Advance, the PDP-11 and K1801, the MSP430 and MSP430X, AVR, and the Xtensa processors of the ESP8266, ESP32, ESP32-S2 and ESP32-S3 with optional plugins ([`loongarch`](../plugins/loongarch/README.md), [`sparc`](../plugins/sparc/README.md), [`s390`](../plugins/s390/README.md), [`ebpf`](../plugins/ebpf/README.md), [`alpha`](../plugins/alpha/README.md), [`superh`](../plugins/superh/README.md), [`ebc`](../plugins/ebc/README.md), [`ia64`](../plugins/ia64/README.md), [`mos6502`](../plugins/mos6502/README.md), [`gameboy`](../plugins/gameboy/README.md), [`z80`](../plugins/z80/README.md), [`pic`](../plugins/pic/README.md), [`mcs51`](../plugins/mcs51/README.md), [`chip8`](../plugins/chip8/README.md), [`cosmac`](../plugins/cosmac/README.md), [`tms9900`](../plugins/tms9900/README.md), [`m6809`](../plugins/m6809/README.md), [`gba`](../plugins/gba/README.md), [`huc6280`](../plugins/huc6280/README.md), [`w65816`](../plugins/w65816/README.md), [`pdp11`](../plugins/pdp11/README.md), [`msp430`](../plugins/msp430/README.md), [`m68k`](../plugins/m68k/README.md), [`avr`](../plugins/avr/README.md), [`xtensa`](../plugins/xtensa/README.md)) | No implied support | #968, #969, #970, #971, #972, #973, #974, #914, #977, #981, #873, #982, #990, #983, #992, #979, #978, #991, #985, #986, #836, #989 |

For [#680](https://github.com/stokaro/hiewbie/issues/680) the project owner
confirmed these acceptance boundaries on 2026-12-16.

- **ISA-003** requires the [ARMv6 A32 and classic Thumb Decode inventory](arm-revision-coverage.md#armv6-baseline-inventory),
  automatic and explicit instruction states, exchange and instruction boundaries
  in LE, BE32 and BE8. Preserve IT context on supported Thumb extensions.
  [Architecture versions](arm-revision-coverage.md) from ARMv4T to ARMv8 select
  what the two instruction sets decode.
  [A32 and Thumb text assembly](arm-text-assembly.md) is a separate improvement.
- **ISA-004** requires the [Armv8.0-A A64 Decode inventory](aarch64-decode-coverage.md#armv80-a-baseline-inventory)
  and the [published A64 text assembly profile](aarch64-text-assembly.md),
  including address-dependent encodings and little-endian instructions under
  either ELF data order. Later features have individual coverage. Complete
  SVE, SVE2 and SME support remains outside this baseline.

- **ISA-009**: Report architecture, instruction width, mode, endianness, and backend version.
- **ISA-010**: Report decoded, explicitly unsupported, or undecodable/unknown results; do not label unknown extensions definitively invalid without backend evidence.
  For HIEW x86 LOCK rows, preserve the observed byte boundary for Decode and
  aligned reference search. Display spellings for invalid encodings carry no
  branch or operand reference metadata.
  An optional [CPU profile](cpu-encodings.md) qualifies complete x86 rows
  with source-backed comments. Reserved forms without a qualified interpretation
  keep their full row as unknown and carry no branch or reference metadata.
  The HIEW profile also shares the observed x87 WAIT and rejected-selector
  boundaries between Decode and aligned reference search.
  AVX vector-zeroing and MXCSR rejection rows use the same observed
  opcode and ModR/M boundaries in Decode and aligned reference search.
  AVX broadcast and masked memory rejection rows stop at the opcode
  for the observed field and operand errors in both Decode and aligned
  reference search.
  Thumb-2 modified immediate, shifted register, and single-item transfer rows
  share their allocation and register checks between Decode and aligned
  reference search. Rejected rows keep all four bytes.
  A32 load/store rows rejected by architectural operand checks keep all four
  bytes in both Decode and aligned reference search.
  A32 multiple loads distinguish the ARMv6 and ARMv6T2 listed-base writeback
  encodings from their rejection in unrestricted Decode. PC loads still
  require runtime state, including exception returns.
  A32 data-processing rows with invalid fixed fields or register-shifted PC
  operands also keep all four bytes and supply no control-flow metadata.
  A32 integer multiply checks fixed fields, register operands, and distinct
  long-result destinations. Rejected words keep their four stored bytes.
  A32 bit-field and wide-move instructions check ranges and PC operands.
  Rejected words keep their four stored bytes and supply no static target.
  A32 register branch exchange checks fixed fields and rejects PC in
  `BLX` and `BXJ`. T32 `BXJ` distinguishes the ARMv6T2 and Armv8-A SP
  operand rules and shares the normal Thumb IT and reference checks.
  A32 and T32 status-register transfers, including ARMv7VE banked registers,
  keep all four bytes on operand or fixed-field rejection. They supply no
  static target.
  Undefined CP15 memory, data-processing, and secondary-register transfer
  encodings retain their four bytes and supply no static target.
  Primary Thumb-2 CP14 and CP15 register transfers accept the Armv8-A SP
  operand in unrestricted Decode. Earlier ARMv6T2 operand rejection keeps
  the four stored bytes and supplies no static target.
  In classic ARMv6 Thumb, unmatched link prefixes and detached suffixes
  preserve one stored halfword. Valid paired calls retain all four bytes.
  An A32 or Thumb instruction spanning the top of the 32-bit address space
  keeps its stored bytes with a diagnostic and supplies no branch or operand
  metadata.
  An x86 instruction crossing the top of the selected flat 32- or 64-bit
  address space keeps its stored bytes and supplies no typed targets.
  An A64 source word crossing the top of the 64-bit address space keeps its
  four stored bytes and supplies no target. Raw bytes without a representable
  address remain visible as data at their file offsets.
  A64 Advanced SIMD copy width checks preserve the four bytes of rejected
  encodings and keep Decode and aligned reference sources on word boundaries.
- **ISA-011**: Preserve raw-byte editing when decoding is unavailable.
- **ISA-012**: Support branch-following and return history without executing inspected code.
  In mapped images, check the source, complete pointer slot, and destination
  in both directions before changing navigation state.
- **ISA-013**: Reference analysis must identify its scope and incompleteness.
  Report candidate starts, decoder profile, and reference classes.
  For ARM and AArch64 ELF, report the source profiles and mapping-symbol bounds
  relevant to the chosen scope. Aligned and byte-by-byte scans exclude marked data as an
  instruction source while retaining backed relocation candidates. If automatic
  ARM or AArch64 ELF mapping symbols are damaged or unavailable because of inspection
  limits, report incomplete coverage and consider instructions only in verified
  code ranges. A stripped ELF still uses the default profile.
  With an explicit raw base, check instruction and heuristic pointer sources
  only inside the representable 64-bit address range.
  In mapped images, require each byte of a reference source to have a contiguous,
  unambiguous file-to-virtual mapping in both directions. Allow continuation across
  adjacent mappings that satisfy this condition within the scan's scope.
  For A32, Thumb, and AArch64 direct branches, apply the same destination
  span checks as branch navigation. Literal loads into PC and statically
  addressed x86 near call/jump slots require the whole stored pointer.
  An A32 or Thumb pointer slot must also fit within the 32-bit address space.
  Keep instruction and relocation hits with distinct source offsets even when
  their byte ranges overlap.
- **ISA-014**: Re-decode edited spans and invalidate dependent branch/reference information.
- **ISA-015**: Resynchronize at a user-selected offset in mixed code/data.
- **ASM-001**: Accept textual instructions; a programmatic encoder API alone is insufficient.
- **ASM-002**: Assemble using the selected ISA, mode, endian setting, and actual target address.
- **ASM-003**: Preview resulting bytes and affected span before committing a patch transaction.
- **ASM-004**: Let a longer instruction overwrite the bytes after the current one, and ask first unless the profile turns the question off. Let the last instruction add the bytes that the file does not have, as HIEW 8.63 does, and move no other byte. Reject a patch that ends after its mapped span, and one that a device cannot take.
- **ASM-005**: NOP padding must be explicit and architecture-appropriate.
- **ASM-006**: Syntax errors, unresolved symbols, and range failures leave all bytes unchanged.
- **ASM-007**: Define supported syntax, number notation, labels, and instruction-set coverage.
- **ASM-008**: Test relative branches at different addresses and mode/endian boundaries.

## 6. File-format capabilities

For each format, track detection, structure browsing, address translation, symbols,
imports/exports, editing, and malformed-input handling separately.
The table describes the full goal. The [status ledger](compatibility-status.md)
records the initial bounded PE/ELF/Mach-O readers and remaining format work;
each capability requires independent fixtures and acceptance evidence.

| ID | Format family | Planned scope | Evidence |
|---|---|---|---|
| FMT-001 | Raw bytes / COM-style images | Always available; explicit interpretation overrides | Proposed foundation |
| FMT-002 | DOS MZ | Legacy headers and navigation; verify reference details | Verification goal |
| FMT-003 | PE32 / PE32+ | Headers, sections, directories, imports, exports, relocations, resources | Official family [S1] |
| FMT-004 | ELF32 / ELF64 | Headers, segments, sections, symbols, relocations, dynamic tables | LE official; BE improvement |
| FMT-005 | Mach-O 32/64 | Load commands, segments, sections, symbols, imports, entry information | LE official; expanded coverage proposed |
| FMT-006 | Universal/fat Mach-O | Slice selection with correct nested address mappings | macOS requirement |
| FMT-007 | NE / LE / LX | Explicit legacy parity work, with separate capability entries | Official [S1] |
| FMT-008 | TE / TE64 | Explicit firmware-format parity work | Official [S1] |
| FMT-009 | NetWare NLM / DSK / LAN | Explicit legacy parity work | Official [S1] |
| FMT-010 | Other formats | Extension-driven expansion; no automatic parity claim | Proposed |

The [NES cartridge workflow](nes-cartridges.md) is a bounded additive
implementation under FMT-010, in a plugin that the user loads. F8 opens the
cartridge header and F5 Entry
preserves the current mode. Enter in Hex decodes the selected byte in the
ordinary editor, as recorded in [NES-01](ux-deviations.md#nes-01).
This does not change the HIEW 8.63 format matrix
or imply that arbitrary mapper and game-specific resources are supported. Its
2A03 decoder covers official NMOS opcodes through qualified CPU-to-PRG
mappings in the ordinary Code view and on the command line. A CPU profile adds
the [stable undocumented opcodes](cpu-encodings.md#ricoh-2a03-and-2a07-undocumented-opcodes).
Unstable opcodes, runtime bank state, and code/data inference remain outside
this scope.

- **FMT-011**: Do not drop legacy rows because an initial parser library does not support them.
- **FMT-012**: Detection failure must retain raw viewing and display the parser's limitation.
- **FMT-013**: Parsed header fields link to their exact backing byte ranges.
- **FMT-014**: Recognize zero-fill, overlays, and non-file-backed ranges without invented bytes.
- **FMT-015**: Bounds-check every table, count, string, and allocation against resource budgets.
- **FMT-016**: Editing a field is distinct from rebuilding a structurally valid executable.
- **FMT-017**: Changing signed binaries must not silently invoke signing or external repair tools.
- **FMT-018**: Prefer self-built redistributable fixtures; record provenance for imported samples.

## 7. Search, annotations, and advanced parity

- **SEARCH-001**: Support text, byte/wildcard, and instruction searches with explicit encodings.
  Preserve the documented character-field case-insensitive versus hex-field
  exact policy, with an explicit encoding/case mapping; retain the full query
  for repeat. When the user switches XLT tables, keep the selected hit
  ([H07-06](ux-deviations.md#h07-06)) and the stored query's comparison
  ([H07-07](ux-deviations.md#h07-07)).
  In Hex, mark the first matching byte in both columns
  ([H06 and H09](reference/hiew-8.63.md#supplemental-windows-demo-search-replay)).
  In Text with Unicode OEM selected, use a single `Unic:` field,
  case control on Tab and Up/Down, and absolute alignment on F6.
  The [browser character controls](evidence/browser-core-parity-acceptance.md#character-case-and-utf-16-alignment)
  cover CP437 and CP866 case pairs and both UTF-16 byte orders. Arbitrary
  Unicode folding is a separate capability [S12].
  In Decode, F7 Asm accepts [H19 instruction masks](evidence/code-assembly-search-acceptance.md#decode-instruction-masks).
  Enter runs a mask directly. Ctrl+Enter forces assembly. Every item in
  a slash sequence matches one complete Decode row. Repeat a forward
  mask from the next row after the start of the hit, allowing overlap.
  Keep the selected direction for [backward masks](ux-deviations.md#h19-01).
  Retain the actual byte length of each match across repeat, direction
  changes and completed blocks. Skip undecodable bytes and preserve the
  original file.
  Semantic instruction search respects checked mapped data boundaries. Exact
  byte search can include those ranges.
  Semantic scans skip unmapped and ambiguous intervals in both directions
  without reading their bytes.
  An unmapped origin can use a checked executable address as the assembly
  template while retaining the physical scan origin and scope.
- **SEARCH-002**: Support forward/backward, whole-file/selection, repeat, and cancellation.
  The block scope includes both selected endpoint bytes and accepts matches
  that fit entirely inside the range. F4 can select Block before a mark
  exists. Submitting that search reports that the block is unmarked.
  The Russian manual describes continuation independently of cursor movement.
  In the registered 8.63 replay, F5 preserves the last hit as the repeat
  origin, while Ctrl+Home and Ctrl+End restart repeat from the edge in its
  saved direction. A confirmed F7 query starts its own scan. After Ctrl+End
  in Text, a new backward query starts from the end of the file, and a new
  forward query starts from the first visible row. An explicitly scoped
  request remains bounded by its captured block after a reset [S12].
  The owner approved this rule for a forward repeat after Ctrl+Home or
  Ctrl+End ([H07-03](ux-deviations.md#h07-03)).
  In both the terminal and browser, Esc in the Search prompt preserves
  the accepted pattern and selected hit. The title and repeat keep the
  direction and area chosen before Esc ([FK-42](ux-deviations.md#fk-42),
  [FK-54](ux-deviations.md#fk-54)). A Block repeat keeps its saved
  bounds while the mark is cleared or still moving. Completing a different
  mark restarts repeat at its directional boundary
  ([H07-04](ux-deviations.md#h07-04)). File searches remain unrestricted.
  Esc during a running byte or mask scan saves its request, direction,
  scope and original start for repeat ([H07-05](ux-deviations.md#h07-05)).
  The cursor, last accepted hit, F7 prefill and history stay unchanged.
  The place where Esc stopped the scan is kept separately. F8 in Search
  returns to it until the bytes, the search area or the decode profile
  change or another pattern scan starts ([FK-59](ux-deviations.md#fk-59)).
  Canceling a repeat retries from the same point. An internal discard,
  failed scan or canceled instruction search preserves the previous request.
  The native miss alert shows the scanned boundary and retains the original
  viewport. Dismissing it restores the ordinary title and cursor position.
  Other scans independently of the retained pattern and its block bounds.
  Forward exhaustion from a nonzero byte moves to the file end. After a
  forward miss from zero or the blank EOF position, `None` shows logical EOF
  in the title. Backward exhaustion reports `None` at the original position.
  Dismissing either notice consumes the key and retains the viewport and
  saved pattern.
- **SEARCH-003**: Support strings browsing and navigation from results.
  Collect the default ASCII and absolute even/odd UTF-16LE masks in physical
  offset order and preserve the original Type cycle. Preserve the active Text
  profile for configured encodings and detected Unicode. Retain physical file spans
  through alignment, display conversion, filtering, and navigation.
- **SEARCH-004**: Support reviewed multi-file search and replacement [S1].
  Native file search reviews the argument list, visit history, or a filename
  mask before scanning. The results preserve exact raw file ranges and return
  to the original visit. Batch replacement has its own preview and validated
  per-file persistence requirements.
- **META-001**: Persist names, comments, bookmarks, and colored ranges separately from file bytes.
  Preserve the documented eight screen-state bookmarks per mode, separately
  from navigation return history. Preserve occupied slots when all eight are full
  and retain numbering after deletion [S12], [Windows bookmark observations].
  Keep disk snapshots opt-in so regular argument switching preserves its
  transient bookmark behavior. See [annotation commands and state](annotations.md).
- **META-002**: Version sidecar data and bind it to an identifiable document revision.
  Require explicit reconciliation for a mismatched native revision.
- **META-003**: Support verified HIEW name/map interchange. The native Names panel imports and exports HIEW 8.63 binary Names, CP437 NAMET, and PE COFF public symbols. It also imports and exports checked GNU ld and LLD `/LLDMAP` PE symbols. See [the verified grammar and format inventory](annotations.md#hiew-names-text-transfer).
  The Borland ILINK32 5.00 x86 PE32 route verifies logical segment ranges and lets the user choose among public names at one address.
  The archived DeDe 3.11 and installed DeDe 3.50.02 IDA MAP routes check the first x86 PE32 code section and preserve handler names and marked references as separate annotation kinds.
- **CALC-001**: Provide checked 64-bit expressions, bases, bit operations, and data reads.
  Preserve the observed 8.63 wrapping arithmetic in the default Calculator.
  Expose checked overflow handling separately.
- **CALC-002**: Make signedness, width, and endianness explicit in new capabilities.
- **CRYPT-001**: Track the HIEW transform-interpreter workflow as parity work [S1].
- **CRYPT-002**: Interpret transform instructions; never execute inspected bytes as host code.
- **CRYPT-003**: Bound transform execution and allow cancellation without partial persistence.
- **MACRO-001**: Support record, replay, save/load, and management of command sequences.
- **MACRO-002**: Replay must use the same validation and transaction rules as interactive commands.

## 8. Native terminal behavior, especially macOS

- **TERM-001**: Run natively on each supported build target; no Wine requirement.
- **TERM-002**: Test macOS Terminal.app, iTerm2, and a Kitty-protocol terminal.
- **TERM-003**: Test Windows Terminal/ConPTY and Linux terminal/PTY operation.
- **TERM-004**: Exercise SSH and tmux without dependence on local OS key-state polling.
- **TERM-005**: Negotiate enhanced keyboard protocols; retain a documented legacy fallback [S11].
- **TERM-006**: Handle Option/Alt, Esc prefixes, modified function keys, and missing Insert.
- **TERM-007**: Document Fn/media-key and OS-shortcut conflicts without changing system settings.
- **TERM-008**: Provide alternative chords and command-menu access to intercepted bindings.
- **TERM-009**: Distinguish pasted data from command input through bracketed-paste handling.
- **TERM-010**: Handle Unicode widths, combining characters, invalid bytes, and non-ASCII paths.
- **TERM-011**: Resize safely, including very small terminal dimensions.
- **TERM-012**: Restore cursor, alternate screen, raw mode, and negotiated input modes.
- **TERM-013**: Provide a reproducible key-diagnostic report for terminal-specific bugs.

## 9. Devices and extensions: explicit platform gaps

- **DEV-001**: Physical/logical device browsing and editing remain tracked HIEW parity goals [S1].
- **DEV-002**: Implement device access through platform-specific I/O adapters, not regular-file assumptions.
- **DEV-003**: Record alignment, seeking, permissions, sharing, flush, and failure semantics per OS.
- **DEV-004**: Never require device privileges for ordinary file inspection.
- **DEV-005**: Device writes need explicit target selection and read-only/write capability reporting.
- **DEV-006**: Mark unavailable platform operations visibly; do not silently omit their roadmap entries.
- **EXT-001**: Provide hiewbie's own cross-platform plugin API for commands, analysis, annotations, views, formats, and transformations.
- **EXT-002**: Extensions share document bounds, transactions, and read-only enforcement.
- **EXT-003**: Version the extension API and describe lifecycle, errors, and compatibility.
- **EXT-004**: Preserve an F11-style extension discovery workflow. The native
  catalog visually separates selectable extensions from informational details.
- **EXT-005**: Original HEM files are Windows DLLs with a HIEW gateway [S3].
  On portable hosts, F11 labels exact artifacts with a qualified replay as
  **Qualified**. Other validated artifacts remain runnable as **Best effort**
  under the same bounded policy, with no parity or support claim. Headless
  `--run-hem` follows the same rule; qualification never grants extra runtime
  authority. Invalid files and unavailable backends still show a reason.
  Where a versioned later HIEW recording shows a newer module screen, use its
  observed UI and workflow for that scenario, and keep the HIEW 8.63
  functional comparison distinct. Do not infer unseen actions from a recording.
  Preserve module-provided menu width and choice navigation, including the
  [Kiewtai 8.69 parser workflow](evidence/hem/kiewtai-public-ui.md) and the
  [Hashes 8.83 result view](evidence/hem/hashes-public-ui.md). Treat the
  complete SDK 0.50 file mask as accepting later TE executables, following
  the versioned [HIEW 8.81 rule](evidence/hem/all-executable-mask-881.md),
  without widening partial masks or bypassing mode and block requirements.
  Keep the [licensed HIEW 8.63 HEM Message appearance and answer choices](evidence/hem/pe-entry-message-ui-863.md)
  distinct from later versioned module views.
- **EXT-006**: Specify and track HEM source/API compatibility and Windows DLL binary compatibility independently.
- **EXT-007**: Investigate a Windows HEM adapter with explicit loader and gateway ABI evidence, platform constraints, and a recorded implementation decision.
- **EXT-008**: An unavailable adapter must not block native hiewbie extensions.

[ADR 0013](adr/0013-integrated-plugin-workflows.md) defines the additive
version 3 command and resident-view contract. The implemented profile accepts
one ABI 1 analysis command with all manifest arguments, or ABI 2 commands,
immutable context snapshots, subscribed updates and one nonmodal host-rendered
resident view. Native and browser frontends keep that view usable beside the
ordinary editor. The #503 inventory binds every example to its command or view,
supported frontend surfaces, README, behavioral scenario and native recording
set; the platform evidence remains scoped to the checks named by that acceptance
record.

### Extension roadmap

The Windows binary compatibility goal is to run existing HEM modules without
recompilation through a compatible host. Each supported module architecture
and ABI combination needs its own qualification.

The source compatibility goal is a HEM-compatible API for rebuilding modules
on macOS, Linux, and FreeBSD. Preserve the module-facing HEM calls, data
contracts, and behavior where possible. Platform-specific code may need
adaptation. Rebuilt modules use the target platform's native binary format.

hiewbie's own plugin API and discovery workflow are tracked in
[#82](https://github.com/stokaro/hiewbie/issues/82) and
[#83](https://github.com/stokaro/hiewbie/issues/83). The investigation in
[#84](https://github.com/stokaro/hiewbie/issues/84) deferred the Windows adapter
and recorded its constraints. The later [portable-runtime research](adr/0011-portable-hem-runtime.md)
executes two original modules on native and browser hosts and accepts a narrow
restricted-interpreter direction under
[#159](https://github.com/stokaro/hiewbie/issues/159). The restricted
production runtime was delivered by [#516](https://github.com/stokaro/hiewbie/issues/516);
remaining frontend transaction and UI integration is owned by
[#517](https://github.com/stokaro/hiewbie/issues/517). Its optional
browser package runs the exact PeEntryPointHere and XorBlock modules in a
separate worker and stages their edits for review and Undo/Redo; a browser package built without `--legacy-hem` still excludes original HEM loading. The separate
`hiewbie-hem-portable` crate loads, registers, and invokes the generated PE32
fixture through the selected hiewbie-owned retrowin32 fork on macOS arm64.
It reaches the common checked packet translator shared with the native Windows
helper. The runtime offers every validated PE32 x86 HEM under one generic,
bounded admission policy. Thirty-seven exact public artifacts separately carry
SHA-256-bound qualification records: PeEntryPointHere 1.05, XorBlock 1.00,
SubBlock 1.00, AddBlock 1.00, FileWalker 1.12, mbytes2csrc 1.00, CheckSumAdjust 1.33,
LibView 1.01, ElTorito 1.00, nineteen dosprog modules,
including BASE64 1.00, KBD_CYR 0.001a and CURSOR 0.001a, Kiewtai 0.5, the SDK
Sample1 1.20/Sample2 1.01 pair,
Merces CopyAs 2.00 plus Hashes 2.00, the SVD CopyAs 1.00, Hashes 1.02,
and Keyhelp 1.02 rebuilds, and the Taviso hiewkey 0.1 author release.
A matching file name grants nothing. A matching digest reports **Qualified**;
another validated artifact reports **Best effort** without a parity or support
claim in F11 and headless use. Both receive the same checked HEM bridge, safe
compiler-runtime shims, resource ceilings, and host-authority denials.
Thirty-four corpus variants pass end to end on macOS arm64 and under Rosetta 2
with x86-64 binaries. The [catalog replay](evidence/hem/macos-catalog.md)
covers arithmetic masks, ZIP, JPEG, COFF library and El Torito navigation, a
reviewed PE checksum adjustment, and C array and Base64 clipboard output.
PeEntryPointHere and XorBlock match
licensed HIEW 8.63 on the same generated input. GOTO, BLOCK and BL_MD5 match
direct licensed-HIEW replays; the [MBYTES2 live clipboard replay](evidence/hem/mbytes2-live-clipboard.md)
matches HIEW's exact Byte-to-C text on the same generated block. The
[KBD_CYR console-hook replay](evidence/hem/kbd-cyr-portable.md) matches
the native helper's `66` to `A0` key transformation, with licensed HIEW 8.63
showing the corresponding saved byte in Hex edit mode. The
[CURSOR screen-hook replay](evidence/hem/cursor-portable.md) matches the native
helper's three changed attribute spans, with licensed HIEW 8.63 independently
showing the recolored cursor row. Kiewtai and
the SDK provider scenario match native-helper records that independently match
licensed HIEW 8.63. The generated fixture exercises additional deterministic
compiler-runtime services without gaining a distinct production authority set.
Its Menu uses
the SDK callback field for all 24 lines, so the shared Rust gateway suspends its
packet translation, invokes the line callback in guest x86, and resumes with the
returned guest string. Ambient file, network, process, device, console, GUI,
dynamic-dependency, and unknown shim operations stop with a stable diagnostic
before dispatch. The
fork rejects malformed external PE section, import, and relocation layouts
before mapping, and resolves its known fibers API-set alias internally without
opening another file. Such a failed guest call retires its module
instance without attempting another guest entry or unload call; a successor
starts from clean machine and gateway state. Document reads and writes share a
cumulative 256 MiB requested-byte ceiling, and an over-limit request stops
before it reaches the exchange. A 64 MiB lifetime budget charges every byte
touched by x86 string instructions across all guest threads, so `REP` loops
cannot hide unbounded work inside one decoded instruction. Guest heap
exhaustion and invalid frees return
Win32 failure values without panicking, and failed reallocation preserves the
source block. Gateway callbacks have their own count ceiling and depth one;
excess or recursive entries stop before packet decoding. Guest line callbacks
have an independent count ceiling and depth one, and their entry addresses must
belong to a registered module image. Reads
or metadata probes outside the selected module are denied as unqualified
dynamic dependencies. Initialization, each command execution, and teardown
have independent scheduler ceilings with phase-specific diagnostics;
initialization shares its ceiling across DLL loading and `Hem_Load`. The
default restricted policy still denies every HEM
service before service-specific pointers are followed. The
`hiewbie-hem-portable-host` child speaks the same owned request/reply protocol
as the native helper; process regressions cover XorBlock load, one prompt,
reads, writes, return, and unload, plus Sample1 loading and calling Sample2 as
a HEM-to-HEM peer in the same guest. A headless editor run produced the
expected 16-byte XorBlock proposal through that process. The macOS, GNU/Linux,
and FreeBSD packages carry a same-target helper next to the editor, and ordinary
F11 and `--run-hem` startup select it without an environment override. Their
minimum-runtime guests check the helper architecture and typed child protocol;
macOS arm64 and x86-64 binaries under Rosetta 2 have passing public-module
workflows; native Intel Mac hardware remains untested. The child
provides a hard failure and user-cancellation boundary. On native Unix
frontends, registration is polled in bounded steps behind a visible
stage-and-time dialog; Escape stops and waits for the child before returning to
the catalog. The [child](../crates/hiewbie-hem-portable/src/bin/hiewbie-hem-portable-host.rs)
enforces a cumulative active-execution budget and a separate deadline for
each gateway reply. The [parent](../crates/hiewbie/src/hem_run.rs) limits
loading to 20 seconds and unloading to five. The
[CLI](../crates/hiewbie/src/hem_output.rs) also limits how long the module
may stay silent (`--hem-timeout`, 120 seconds by default). The parent has
no cumulative execution deadline for an interactive entry.
The generated fixture qualifies two sequential dialogs in one portable child
invocation and one nested HiewGate entry from a registered guest callback.
The child rejects a third gateway depth and a second nested callback.
After an engine-pin change CI replays
[70 profiles covering 37 artifacts](evidence/hem/portable-qualified-traces.json)
and compares deterministic reached-operation traces. Trace drift calls
for review of the qualification evidence. Safe operations remain available
in a user run.

For legacy file prompts, an entered existing regular file may be copied into
one invocation read-only and a missing entered path may be granted as a bounded
create-only output. Each file is limited to 4 MiB. The child sees only the
copied bytes, and the editor publishes a complete output after success without
overwriting an existing or concurrently created path. Enumeration, directories,
oversized files and other host paths remain unavailable. A module may generate
up to eight 4 MiB private sibling files under simple ASCII names, or append a
simple extension to the exact open-document name. The editor checks each
returned path and publishes only after successful execution, without replacing
an existing file.
Qualification claims remain limited to the recorded workflows; other
platform/module combinations, the
browser worker, and deeper callback patterns remain open. The
[compatibility ledger](compatibility-status.md#ext) tracks the manifest support
already available and the remaining work.

## 10. Dependency candidates and licensing

Ratatui/Crossterm are selected for the native frontend. The initial analysis uses
independent bounded format readers, iced-x86, and yaxpeax-arm/yaxpeax-arch.
Exact selected versions and license review are recorded in
[dependencies.md](dependencies.md); [ADR 0004](adr/0004-analysis-backends.md)
records their acceptance limits. Other engines below remain candidates.

- Ratatui/Crossterm: MIT terminal components; assess input coverage and terminal restoration [S4].
- iced-x86: selected MIT x86 decoder; its CodeAssembler API is not a text parser and is not enabled [S5].
- yaxpeax-arm/yaxpeax-arch: selected 0BSD ARM/Thumb/AArch64 decoding; strict mode and extension limits are documented in ADR 0004.
- Capstone: multi-architecture decoder; preserve its distributed licence notices [S6].
- Goblin: MIT format-parser candidate; supplement missing formats and test malformed inputs [S7].
- object: MIT/Apache-2.0 candidate; upstream describes a trusted-input security model [S8].
- LLVM MC: textual assembly candidate; evaluate footprint, build matrix, and Apache/LLVM notices [S9].
- Keystone: GPLv2 with a FOSS exception listing MIT; examine conditions before selecting it [S10].
- Keep hiewbie-authored code MIT and preserve third-party licences and provenance.
- A dependency's architecture list is not evidence of hiewbie capability or release support.

## 11. Acceptance and completion evidence

Each requirement needs a ledger entry: status, evidence, fixture, test, and remaining difference.
Use Planned / Partial / Implemented / Verified / Intentional difference with explicit explanations.
A skipped platform test is not a successful test.

| Test ID | Required result |
|---|---|
| TEST-001 | Replay open, mode change, goto, branch, return, edit, save through a real PTY. |
| TEST-002 | Cancel editing; original bytes and modification time remain unchanged absent external writers; access time follows filesystem semantics. |
| TEST-003 | Save one-byte change; exactly one byte differs; reopen confirms it. |
| TEST-004 | Invalid/oversized assembly changes neither bytes nor dirty state. |
| TEST-005 | Relative patches encode correctly at distinct target addresses. |
| TEST-006 | All hosts inspect identical x86 PE, ARM64 Mach-O, and ELF fixtures identically. |
| TEST-007 | Navigate and edit a sparse file beyond 4 GiB without whole-file allocation. |
| TEST-008 | Search finds chunk-boundary matches and cancels responsively. |
| TEST-009 | Exercise overlapping blocks, EOF insertion/deletion, and transaction undo. |
| TEST-010 | Test malformed/truncated formats, arithmetic overflow, and unmapped VAs. |
| TEST-011 | Replay function-key/modifier/paste/resize cases and verify terminal cleanup. |
| TEST-012 | Verify raw fallback when format or ISA interpretation is unavailable. |
| TEST-013 | Exercise save failures and externally modified files without silent data loss. |
| TEST-014 | Launch each packaged artifact and perform an edit; include third-party notices. |

Use golden byte fixtures, parser/decoder corpus tests, fuzzing, and terminal scenario recordings.
Measure startup, viewport movement, memory, and cancellation on a documented reference machine.
Add a screenshot or terminal recording for workflow changes and document the before/after behavior.
No milestone may claim full HIEW 8.63 parity while required legacy or
contextual entries are untracked.

## Sources

- [S1] HIEW author: https://www.hiew.ru/
- [S2] Community Hiew Documentation Project, linked by S1: https://taviso.github.io/hiewdocs/index.htm
- [S3] HEM author documentation: https://www.hiew.ru/hem.html
- [S4] https://github.com/ratatui/ratatui and https://github.com/crossterm-rs/crossterm
- [S5] https://github.com/icedland/iced and https://docs.rs/iced-x86/latest/iced_x86/code_asm/index.html
- [S6] https://www.capstone-engine.org/ and https://www.capstone-engine.org/download
- [S7] https://github.com/m4b/goblin
- [S8] https://github.com/gimli-rs/object#security
- [S9] https://llvm.org/docs/CommandGuide/llvm-mc.html and https://llvm.org/docs/DeveloperPolicy.html
- [S10] https://github.com/keystone-engine/keystone and https://github.com/keystone-engine/keystone/blob/master/EXCEPTIONS-CLIENT
- [S11] https://sw.kovidgoyal.net/kitty/keyboard-protocol/

[S12]: reference/hiew-8.63.md

[Windows bookmark observations]: evidence/hiew-8.63-windows-bookmarks.json
