# Legacy header workflows

[Candidate `2a4d4f8c`](https://github.com/stokaro/hiewbie/commit/2a4d4f8c441efa95c9d3240fff3cf7ac14eaa683) ·
[H21](../reference/hiew-8.63.md#differential-scenario-inventory) ·
[format records](../format-records.md#dos-mz) · [#686](https://github.com/stokaro/hiewbie/issues/686)

## Generated input and results

The [native replay](../../crates/hiewbie/src/terminal/legacy_workflow_tests.rs)
checked 11 signatures or target variants in Hex and Decode at 80×25 and 100×35.
All 44 visits started at file offset 10h. F8 opened the detected image, the child
opened and Esc restored the document through its parent where applicable. In the
DOS field view Esc returned directly. F8 then F5 selected the entry below.
Backspace restored byte 10h, mode, decoding context and viewport. The checks
also compare bytes and dirty state. All offsets in the table are hexadecimal.

Each capability reported **Limited** with a nonempty limitation. For each cut
in the last column, F8 reported unavailable executable metadata and F5 stayed
in the panel without recording a jump. Esc returned to byte 3 and Right reached
byte 4. The cut is a byte count in decimal. The combined images use a truncated
DOS prefix here. [Parser tests](../../crates/hiewbie-core/src/formats)
also exercise damaged inner records with usable outer mappings.

| Format and generated input | Capability | Child | F5 file byte | Cut |
| --- | --- | --- | --- | --- |
| [MZ](../../tests/fixtures/dos_images.rs) `mz()` | format.mz | H Fields | 74 | 24 |
| [ZM](../../tests/fixtures/dos_images.rs) same image with signature reversed | format.mz | H Fields | 74 | 24 |
| [Win16 NE](../../tests/fixtures/ne_images.rs) `with_resources(false)` | format.ne | F6 SegTbl | 204 | 24 |
| [OS/2 NE](../../tests/fixtures/ne_images.rs) `with_resources(true)` | format.ne | F6 SegTbl | 204 | 24 |
| [LE](../../tests/fixtures/linear_images.rs) `with_tables(false)` | format.le | F6 objects | 1410 | 24 |
| [LX](../../tests/fixtures/linear_images.rs) `with_tables(true)` | format.lx | F6 objects | 1410 | 24 |
| [NLM](../../tests/fixtures/netware_images.rs) `with_loader(0)` | format.netware.nlm | F7 Librar | 104 | 129 |
| [LAN](../../tests/fixtures/netware_images.rs) `with_loader(1)` | format.netware.lan | F7 Librar | 104 | 129 |
| [DSK](../../tests/fixtures/netware_images.rs) `with_loader(2)` | format.netware.dsk | F7 Librar | 104 | 129 |
| [TE](../../tests/fixtures/te_images.rs) `te32()` | format.te | F6 sections | F18 | 39 |
| [TE64](../../tests/fixtures/te_images.rs) `te64()` | format.te | F6 sections | F18 | 39 |

## Header commands and interpretation limits

The [native structure tests](../../crates/hiewbie/src/terminal/structure_tests.rs)
and [PTY scenarios](../../scripts/pty_smoke.py) exercise the following paths.
The linked Windows observations identify their own inputs and candidate
revisions. File inspection never executes the module or asks a loader to fill
in missing memory.

- **[DOS](hiew-8.63-windows-dos-mz.json).** Image starts at 40, CS:IP
  0003:0004 reaches 74, and the relocation at 1C+4 points to 7C+2. T keeps
  those positions distinct. F2 reaches the overlay at 140. F6 and F10 follow
  the new signature and selected header. F11/F12 browse contiguous headers
  without moving the document. [F3 editing](hiew-8.63-windows-header-editing.json)
  covers the root and overlay, cancel, one revision, Undo/Redo and exact save;
  since #957 F3 opens [HIEW's list](hiew-8.63-windows-header-lists.json) and
  the reviewed prompt is F3 in the H field list.
  Runtime segments and applying relocations are outside data inspection.
- **[NE](hiew-8.63-windows-ne-headers.json).** The summary, F2 flags,
  F6 segments, F7 module references, F8 DOS stub and F9 sorted and filtered
  exports have paired runs. F4 and Ctrl+F2 reach 80 and C0 and now return
  in reverse order. An iterated Hex entry at 326 returns to stored byte 320.
  D exposes expanded data read-only. The [NE tests](../../crates/hiewbie-core/src/formats/ne_tests.rs)
  check fixed and movable bundles, both name tables, malformed imports with a
  surviving ordinal and the different Win16 and OS/2 resource domains.
  Local fixups have checked destinations. Imports and six Win16 OS fixups keep
  their source records without inventing runtime addresses. F10 SelfLd opens
  for ASCII A0. Reload, Start and Exit follow checked callbacks. Numeric A0,
  unsupported versions, unresolved slots and ambiguous chains gain no callback.
  F3 opens HIEW's NE header list ([#957](hiew-8.63-windows-header-lists.json));
  structured segment editing remains unavailable.
- **[LE and LX](hiew-8.63-windows-linear-headers.json).** The summary,
  flags, object list, imports, OldHdr/NewHdr and export list have paired
  evidence. R follows the record even when Enter cannot follow the target.
  The [linear tests](../../crates/hiewbie-core/src/formats/linear_tests.rs)
  distinguish stored bytes, implicit zero tails and logical ranges spanning
  pages. D provides read-only LE iterated and LX EXEPACK:1, EXEPACK:2 and
  SixPack views. Unresolved ordinal forwarders remain external. LE kind 4
  has no qualified range layout, LX kind 4 is reserved and LE kind 5 lacks
  a qualified payload. Only the raw descriptors are inspectable there.
- **[NetWare v4](hiew-8.63-windows-netware-headers.json).** Paired NLM,
  LAN and DSK summary, flags and autoload checks matched 10,558 cells and
  17 address pairs. Optional version rows and F3 have separate checks.
  For each type Enter on TESTLIB/DEMO returns to the summary. Unload, Exit,
  Custom, Code and Data reach 118, 110, 142, 100 and 130 and unwind in reverse.
  In both `with_shared` layouts the host entry stays at 204. T reaches the
  shared exit at 420 with an embedded header and 320 without it. Backspace
  from the host entry restores that exit, then the origin. [Loader tests](../../crates/hiewbie-core/src/formats/netware_tests.rs)
  isolate invalid extents, unsupported stamps and overlapping payloads.
  Unknown vendor payloads and private decompression remain opaque.

## Reference boundary

A separate 80×25 Windows x64 console comparison used registered 8.63 and
[the earlier candidate](https://github.com/stokaro/hiewbie/commit/d40d374e9dfbf1a2c0382d68f7940b23c9168406).
With Hex at zero, F8 then F5 on `netware(0)` showed the v4 panel and relative
entry 4 in both. With only the version word at 18h changed to 84h or 5,
HIEW showed EXE header controls and reached EOF at 160h, just as on a damaged
signature. A 129-byte prefix still showed NetWare fields in HIEW and reached
EOF at 81h. Hiewbie kept the raw metadata panel in all four controls.
These markers test classification and supply no evidence of payload expansion.
On `with_os_fixups()`, both editors retained the NE panel and entry 0001:0004
with the last OS type at 24Eh set to 6 or 7. This establishes entry survival
only. Type 7 has no demonstrated runtime destination. Input bytes and modification
times were unchanged.

[The early layout contract](https://github.com/stokaro/hiewbie/issues/214)
requires absent fields to stay separate from adjacent records. LINK 1–4 with
bundled entries are covered at the [documented boundaries](../format-records.md#ne).
There is no qualified alternative period entry encoding, additional OS fixup
semantics, private self-loader algorithm or vendor payload layout in that
baseline. The [linear page contract](../format-records.md#linear-executables-le-and-lx)
and [NetWare contract](https://github.com/stokaro/hiewbie/issues/70) likewise
require explicit unsupported records and checked file positions.

These are implementation results for FMT-002, FMT-007, FMT-009 and FMT-011.
They do not certify every screen. On 2026-12-18 in
[#667](https://github.com/stokaro/hiewbie/issues/667) the owner approved the
measured navigation and display differences as
[H21-01 to H21-08](../ux-deviations.md#h21-header-comparisons), keeping
hiewbie's behavior. No release qualification is inferred.

## Reproduction

On native Apple Silicon macOS the following focused tests passed (140 tests).
The workspace check passed 2,805 tests with seven ignored and 695,472
deterministic replay cases.

```sh
cargo test --locked -p hiewbie --bin hiewbie -- structures:: header_reference:: symbols::
cargo xtask check
```

The macOS PTY replay passed DOS navigation, far targets and slots, NE navigation
and ordinal names, NetWare navigation, legacy header edits and contextual Help.
The last two use [generated edit](../../tests/fixtures/legacy_header_edits.rs)
and [Help](../../tests/fixtures/legacy_header_help.rs) inputs at both sizes.
The new SegRaw and Exit returns failed on the parent. Seven Rust regressions
also reproduced the missing return, including PE, Mach-O and COFF.
