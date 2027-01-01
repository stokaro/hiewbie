# Post-8.63 compatibility inventory

HIEW 8.63 is hiewbie's permanent compatibility baseline. Later licensed
observations and public recordings are versioned parity targets for the
specific behavior they show. When a later observation supersedes an older UI
detail, use the later behavior for that screen while retaining the 8.63
functional evidence as a separate record. Where the source leaves behavior
unspecified, hiewbie defines a consistent UX without claiming original parity.
This inventory does not change the 8.63 acceptance state. The entries belong to
[#187](https://github.com/stokaro/hiewbie/issues/187) and
the parent [#183](https://github.com/stokaro/hiewbie/issues/183).
The [reference and file checks](#named-data-references-and-native-file-paths)
also cover two items in [#195](https://github.com/stokaro/hiewbie/issues/195).

| Source and version | Implemented behavior | Evidence and design boundary |
| --- | --- | --- |
| [8.73](https://eugenys.blogspot.com/2021/04/873-30.html), [8.76](https://eugenys.blogspot.com/2022/04/876.html) | Viewing `$` copies the current displayed address; Code uses the current instruction address. The copied text has no leading whitespace. | Core raw, mapped, positive/negative Base and high-64-bit tests; native clipboard success/failure tests. A negative Base label is copied as shown; Goto's minus sign remains relative. |
| [8.76](https://eugenys.blogspot.com/2022/04/876.html) | F7, F8 `GoStop` goes to where Esc stopped the last pattern search. | [#184](https://github.com/stokaro/hiewbie/issues/184): core tests cover both directions, file and block areas, unpublished results, repeat, edits, undo, area changes and reopened files. Native tests switch between GoLast, GoStop and Files in all three views. The announcement gives F7, F10 and no rule for later edits. Hiewbie uses F8 because F10 opens file sets ([FK-59](ux-deviations.md#fk-59)). |
| [8.79](https://eugenys.blogspot.com/2023/07/879.html) | Alt+S and Alt+Shift+S in Search, or F9 `Bytes`, take 16 or 48 bytes at the cursor. `search.open-16-bytes` and `search.open-48-bytes` do the same from a view. | Core and native tests check exact bytes, the end of the file, pending edits and that no scan starts. The announcement does not say where the chord works. In the views hiewbie keeps Alt+S for Save Copy As. |
| [8.65](https://eugenys.blogspot.com/2018/07/865-hemsdk-053.html) | Search patterns hold up to 4096 bytes. | The announced limit is 512 bytes. Hiewbie keeps its larger limit. |
| [8.89](https://eugenys.blogspot.com/2026/04/889.html) | Assembly `$` resolves to the current instruction address for each assembly operation. | Core x86 encoding tests at two addresses. The address is resolved per operation, including AArch64 assembly. An instruction search takes the address of each tested instruction ([#1610](https://github.com/stokaro/hiewbie/issues/1610)). |
| [8.70](https://eugenys.blogspot.com/2020/07/870.html) | Assembly `$1` to `$8` are the local addresses of the bookmarks. | [#191](https://github.com/stokaro/hiewbie/issues/191): core tests with known bytes for x86 in three sizes, ARM, Thumb and AArch64, raw bases, mapped PE files, universal files, empty slots, unmapped places and insertions. Native and browser tests assemble at a bookmark. The announcement does not name the view. Hiewbie has bookmarks in each view and takes those of the current one. |
| [8.83](https://eugenys.blogspot.com/2024/10/883.html) | `#b`, `#w`, `#d`, `#q` read big-endian signed values through the existing typed-read evaluator. The explicit `@*:le` and `@*:be` forms remain available. | Core tests cover widths, signs, EOF and invalid tags. The announcement establishes byte order; signedness and rejection of uppercase or order-suffixed `#` forms are hiewbie choices. |
| [8.82](https://eugenys.blogspot.com/2024/07/882.html), [8.83](https://eugenys.blogspot.com/2024/10/883.html) | Complete numeric clipboard values lose a leading `0x`/`0X` in native value and numeric prompts and browser Goto/value entry. Dotted Goto input retains its dot. | Native field and Goto paste regressions. Other text fields retain their bytes. The browser applies the same normalization only to numeric fields. |
| [8.87](https://eugenys.blogspot.com/2025/06/887.html) | Strings F5 opens an empty Goto prompt for any checked address and leaves the list available on Backspace. Esc returns to the list; invalid input preserves the prompt and cursor. | Native and browser regressions cover successful navigation, failure and return. The empty field avoids treating a raw string offset as a mapped or Base-adjusted address; Enter on the list already follows the selection. The announcement names Goto but does not specify the flow; this is hiewbie's chosen UX. |
| [8.73](https://eugenys.blogspot.com/2021/04/873-30.html), [8.74](https://eugenys.blogspot.com/2021/07/874.html), [8.87](https://eugenys.blogspot.com/2025/06/887.html) | Hex F6 Refer, Code F6 Refer and Shift+F10 GoCurs use the existing checked reference and pointer-navigation paths. The 8.87 announcement explicitly adds Hex Refer for arbitrary files. | The completed [#75](https://github.com/stokaro/hiewbie/issues/75) supplies bounded raw-file reference scans. The 8.73/8.74 announcements do not establish an exact menu layout here, so no later menu or key equivalence is claimed. Hex Shift+F11 remains the 8.63 Jump binding, also available through Commands as `navigate.offset-relative`. The [#185 binding plan](https://github.com/stokaro/hiewbie/issues/185#issuecomment-7737053683) keeps Jump reachable when an opt-in later width switch is added. |
| [8.69](https://eugenys.blogspot.com/2020/03/869.html) | F8, Alt+F5 `ImBase` edits the image base of a PE32+ or PE32 header through the existing header list. | [#190](https://github.com/stokaro/hiewbie/issues/190): native tests cover a high 64-bit base, a certificate table, a stored checksum, cancel, undo, redo, a read-only file, a truncated header and a value past 64 bits. The replay saves and reopens the file. The announcement names only the keys and PE32+. The same key for PE32 and changing the header field without relocations are hiewbie decisions ([HDR-24](ux-deviations.md#hdr-24)). |
| [8.75](https://eugenys.blogspot.com/2021/12/875.html) | F8, Alt+F4 `Except` lists AMD64 and AArch64 runtime functions, or the SafeSEH handlers of an x86 image, from the shared format records. | [#189](https://github.com/stokaro/hiewbie/issues/189): core and native tests cover the three layouts, an unknown unwind version, an unmapped record, an overlapping entry, navigation, return and stale rows. The announcement gives the keys and the table's name. The columns and the F5/F6 keys are hiewbie choices ([HDR-25](ux-deviations.md#hdr-25)). |
| [8.90B](https://eugenys.blogspot.com/2026/07/890b.html) | F8, F7, F6 `Raw` shows the stored ordinary and delay import tables. The earlier hiewbie command `All` moves to Alt+F6. | [#189](https://github.com/stokaro/hiewbie/issues/189): core and native tests cover PE32 and PE32+, both delay address forms, bound-only imports, damaged tables, the row limit, navigation and return to the same row and masks. The announcement says "almost raw import tables" and shows no screen. The layout is a hiewbie choice ([HDR-26](ux-deviations.md#hdr-26)). The parallel 8.89D entry lists only the memory leak fix. |
| [8.66](https://eugenys.blogspot.com/2018/11/866.html) | Decode names exported data in memory operands and immediates. OffTbl names the targets of its pointers. | [#188](https://github.com/stokaro/hiewbie/issues/188): core and native tests cover PE32 and PE32+, names of the user, exports with and without a name, ordinary and delay import slots, string tables, short and cut texts, targets without file bytes and files that are not PE. The announcement lists `names`, `export`, `peimport` and `pestring` and shows no screen. The layout, the kinds in the last column, `slot` and `text` are hiewbie choices ([HDR-31](ux-deviations.md#hdr-31), [HDR-32](ux-deviations.md#hdr-32)). |
| [8.68](https://eugenys.blogspot.com/2019/08/868.html), [8.69](https://eugenys.blogspot.com/2020/03/869.html) | F9 `Filter` in the Mach-O and ELF symbol tables takes a name mask. Enter in the Mach-O table goes to the address of the symbol. | [#188](https://github.com/stokaro/hiewbie/issues/188): native tests cover both formats, the selection, an empty result, Esc, an edited name and a table that cannot be read. Enter was there since [#391](https://github.com/stokaro/hiewbie/issues/391). The announcements name neither the key nor the mask rules. Hiewbie uses the field and the rules of its import and export masks ([HDR-27](ux-deviations.md#hdr-27)). |
| [8.69](https://eugenys.blogspot.com/2020/03/869.html) | F5 `Undec` in the PE export list shows decorated C++ names as declarations. | [#188](https://github.com/stokaro/hiewbie/issues/188): the reader is original code with limits on length, output and depth. Its core tests keep the texts that `UnDecorateSymbolName` of Windows gives, and cover changed, cut and hostile names. A name that cannot be read stays as stored. The announcement gives no key and no format ([HDR-30](ux-deviations.md#hdr-30)). |
| [8.68](https://eugenys.blogspot.com/2019/08/868.html) | The sidecar keeps the external `.names` file of F10 Load and F11 Store, and both keys propose it on the next visit. | [#193](https://github.com/stokaro/hiewbie/issues/193): the announcement says that the `.sav` file keeps the path of the `.names` file and nothing else. HIEW 8.63 [does not restore it](reference/hiew-8.63.md#external-names-file-and-savsta). Hiewbie binds the path to the file revision and reads nothing from it by itself. Core, native and terminal tests cover Unicode and foreign paths, a moved folder, a missing file, a replaced document and refused paths ([H22-19](ux-deviations.md#h22-19)). |
| [Hiewix 1.00](https://www.hiew.ru/) | Opening a PE file offers to import `<file>.map` beside it. The profile key `autoload_map` can import without asking or turn it off, as the `hiew-8.63` profile does. | [#193](https://github.com/stokaro/hiewbie/issues/193): the history says "PE .map autoload" without names, order or conflicts. The [rules](annotations.md#linker-map-beside-a-pe-file) are hiewbie's. This is a Hiewix feature and is not counted as HIEW parity. Native and terminal tests cover the question, the three values, the order after a `.names` file, another build, damaged and oversized maps and files that are not PE. |
| [Hiewix 1.30](https://eugenys.blogspot.com/2026/12/hiewix-130.html) | F6 in Search takes typed text as UTF-16 in Hex and Decode, and a UTF-16 search can look at even and odd offsets at once. F11 in Search counts the matches. | [#1786](https://github.com/stokaro/hiewbie/issues/1786), [#1787](https://github.com/stokaro/hiewbie/issues/1787), [#1788](https://github.com/stokaro/hiewbie/issues/1788): core tests compare both alignments with every word of generated text in both directions, with and without case. Native and browser tests cover Hex, Decode and Text. The announcement shows no screen and no key. The keys and labels are hiewbie choices ([H01-09](ux-deviations.md#h01-09), [H01-10](ux-deviations.md#h01-10), [H01-11](ux-deviations.md#h01-11)). The announced counter is on F7, F6. This is a Hiewix feature and is not counted as HIEW parity. |
| [8.89F/8.90C](https://eugenys.blogspot.com/2026/09/889f890c.html) | The DLL and name masks of the import list work in either order. | [#188](https://github.com/stokaro/hiewbie/issues/188): the announcement corrects masks in F8, F7 and does not describe the fault. A native test applies both masks in both orders to equal names of ordinary and delay imports and an ordinal, for PE32 and PE32+, and keeps them through the raw view, an abandoned mask and a cleared one. It found no fault in hiewbie. |
| [8.69 Kiewtai recording](evidence/hem/kiewtai-public-ui.md) | The HEM `Select Parser` menu uses the module's requested width, a cyan surface, a dark selected row, and a viewport that leaves the status and function-key rows visible. | The pinned public EXE and JPEG recordings establish these visible UI details. A [public CopyAs image](evidence/hem/copyas-public-ui.md) corroborates the shared menu palette and shadow without showing a HIEW version. The licensed 8.63 HEM runs separately establish gateway and output behavior. Neither source establishes full F11 catalog or Names-panel cell parity. |
| [8.83 Hashes recording](evidence/hem/hashes-public-ui.md) | Hashes 2.00 shows four values in a cyan result dialog with a dark selected row and `F5 Copy` / `F6 CpyAll` keys; its marked block remains highlighted behind the dialog. | The pinned public recording establishes this screen's visible behavior. The [portable corpus replay](evidence/hem/corpus-results/macos-arm64.json) passes the pinned `merces-hashes` module for block and whole-file hashes; separate [UI evidence](evidence/hem/hashes-public-ui.md) records F5/F6 clipboard checks. The recording does not provide exact input bytes or clipboard evidence, so no 8.63-versus-8.83 difference is claimed without a paired observation. |

## Reference and navigation comparison

| Scenario | Current behavior and automated evidence | Later-version boundary |
| --- | --- | --- |
| Raw file, Hex F6 Refer | The shared query searches backed code references with a stated decode profile and scan stride; the result list can also include opted-in heuristic raw pointers. `raw_reference_search_follows_instructions_and_preserves_return_history`, `raw_pointer_candidates_are_opt_in_and_respect_the_search_stride`, and `x86_references_switch_hex_to_decode_and_share_the_search_dialog` cover the scan, mode change and return. | The 8.87 announcement says Refer is available in Hex for any file. It does not specify that every byte in an arbitrary file has a resolvable reference. Hiewbie reports incomplete or absent analysis instead of inventing a target. |
| Raw Base and incomplete pointers | `based_raw_indirect_slot_references_keep_both_scan_strides_and_return_state` covers x86-32 and x86-64 slots, both scan strides and return. `based_raw_indirect_references_require_the_full_slot_to_fit` rejects partial slots. | This is a checked interpretation of raw bytes, not a claim that the later Refer menu displays the same rows. |
| Shift+F10 GoCurs | `follow_cursor_offsets_restores_mode_and_uses_unsigned_byte_order`, `absolute_pe_offsets_choose_backed_va_or_rva_without_file_fallback`, `cursor_offset_choices_reject_short_reads_and_modal_conflicts`, and `offset_dialogs_match_reference_dimensions_and_follow_checked_targets` cover candidate widths, destinations, invalid reads and cancel. | Unsupported or unbacked addresses fail without a fabricated target. Hex Shift+F11 remains Jump by default; #185 owns the later width switch and its explicit opt-in binding. |

## Named data references and native file paths

The [#1 acceptance record](https://github.com/stokaro/hiewbie/issues/1#issuecomment-7932119288)
and [#98 release record](https://github.com/stokaro/hiewbie/issues/98#issuecomment-7899770645)
precede these post-8.63 checks. The review started on `cb8ce866`.
The [test commit](https://github.com/stokaro/hiewbie/commit/93a74f821f7573adc1ab1446d4e5b8759c8aab35)
contains the generated fixtures, assertions and native terminal replay.
The later release notes identify the regressions. The actions below come from
the [8.63 reference observation](reference/hiew-8.63.md#x86-reference-search)
and the [documented F6 workflow](commands.md#reference-search).
No later HIEW binary was measured here.

### Named data targets

[8.65](https://eugenys.blogspot.com/2018/07/865-hemsdk-053.html) reports
a missing named reference in Data mode. [8.74](https://eugenys.blogspot.com/2021/07/874.html)
reports a problem interrupting a reference scan. For
[#656](https://github.com/stokaro/hiewbie/issues/656) (ISA-013, KEY-004),
start in Hex at the target byte. F6 DatRef looks for instructions addressing
that byte. There is no need to open Names or search for the label as text.

The [generated PE32+ tests](../crates/hiewbie/src/terminal/named_reference_tests.rs)
put three RIP-relative loads in two 64 KiB spans of code.

| Target file offset | Virtual address | F6 and successive Ctrl+F6 hits in Decode |
| --- | --- | --- |
| `20210h` | `140021010h` | `210h`, `10320h`, end of results |
| `20220h` | `140021020h` | `260h`, end of results |

The first sequence holds before naming, after giving both targets the name
`count` with Shift+F12, after renaming the first to `total`, and after
deleting that name. Two presses of 0 revisit the latest two results in
reverse order. Esc during a later step retains the previous hit, viewport,
mode, cursor and navigation order. Ctrl+F6 can still reach the second hit.
A new F6 at the neighbor replaces that continuation. In Hex edit the staged
byte and pending digit survive F6 and can still be discarded.

### File names and provider boundaries

[8.69](https://eugenys.blogspot.com/2020/03/869.html) mentions dot-prefixed
entries, [8.86](https://eugenys.blogspot.com/2025/04/886-hemsdk-054.html)
Unicode filenames, [8.87](https://eugenys.blogspot.com/2025/06/887.html)
literal names such as `aux.c`, and [8.88](https://eugenys.blogspot.com/2025/08/888-88.html)
WSL files. For [#658](https://github.com/stokaro/hiewbie/issues/658)
(TERM-010, KEY-006), the [file tests](../crates/hiewbie/src/terminal/file_picker/path_tests.rs)
use the OS name through argument parsing, Files and History. They check
identity, length, contents, read-only state, and independent positions after
reopening the files. A separate [PTY replay](../scripts/pty_smoke.py)
launches the editor with a supplementary character in the path. It visits
both files through F9 and Tab and checks that the original timestamps survive.

| Fixture | Expected behavior |
| --- | --- |
| `資料-🦀` with `同-😀.bin` and `同-😁.bin` | Distinct names and positions even when a display might replace both characters. |
| Dot-prefixed file and directory | F2 reveals hidden entries. Unix uses the leading dot. Windows uses the Hidden attribute. |
| Two names with a single invalid UTF-8 byte | Linux and FreeBSD exercise distinct directory entries that have the same lossy string. The tested macOS volume rejected creating such entries. |
| Literal `aux.c` | On Windows use the verbatim disk namespace. Verify a regular file handle and an enumerated file entry before testing startup and navigation. No device selection. |
| Selected directory disappears | Opening the missing path fails while the active file, staged change, pending digit and on-disk contents remain intact. |

The focused tests ran on [macOS 27.3](https://support.apple.com/en-us/100100)
ARM64, a [Debian 13](https://www.debian.org/releases/trixie/) x64 Linux
container and a [Windows Server 2022](https://learn.microsoft.com/en-us/lifecycle/products/windows-server-2022)
x64 Hyper-V container. These runs exercise ordinary file systems.
The Windows container had no WSL file provider. **WSL access remains
unmeasured.** The missing-directory test simulates loss of access locally.

The [dialog follow-up](https://github.com/stokaro/hiewbie/commit/4d47c7e4d52c7e8caf83e8321f24cf628d6ffec4)
also covers three cases in [#195](https://github.com/stokaro/hiewbie/issues/195).
It uses generated data and the native terminal renderer on the same hosts.

- [8.78](https://eugenys.blogspot.com/2023/01/878.html) mentions a fastkey
  on an empty file list without naming the key. Exercise printable input,
  sorting, visibility, navigation and Enter on a root listing after a mask
  hides every file and after refresh removes its last match. The document
  stays open at 04h and clearing the mask restores a selectable row.
  Subdirectories retain their parent entry.
- [Hiewix 1.10](https://www.hiew.ru/#hiewix) mentions missing drives.
  This is a separate Hiewix comparison. Both Files bindings, Alt+F1 and
  Alt+F2, route to Drive. The [chooser tests](../crates/hiewbie/src/terminal/file_picker/roots.rs)
  use all 26 drive bits, resize through 24, 80 and 31 columns, keep the
  last letter and its caption visible and select it by mouse and Enter.
  No physical drives or drive mappings are required.
- [8.81](https://eugenys.blogspot.com/2024/03/881.html) mentions a long HEM
  Info line. In hiewbie a long path containing wide characters lost text
  at 80 columns. F11 → F6 now wraps complete graphemes by cell width.
  [Info tests](../crates/hiewbie/src/terminal/hem_tests.rs) cover all
  three 48-byte About fields from a generated registration, widths 32,
  80 and 335, scrolling, return and reopening on the same row. The macOS
  PTY also checked a generated HXE path with 34 double-width characters.
  No module code ran for these Info fixtures. Browser behavior and the
  original cause in Hiew are outside this comparison.

To run the same Windows editor test against a real WSL share, set
`HIEWBIE_TEST_WSL_ROOT` to an existing writable temporary directory under
`\\wsl.localhost\<distribution>\` or `\\wsl$\<distribution>\` in the
Windows test process. Run
`cargo test --locked -p hiewbie --bin hiewbie native_paths_survive_startup_files_and_history -- --nocapture`.
Only the explicit WSL success message confirms that the provider was exercised.
The test creates its own temporary subdirectory there.

## Hex rows, block shift and ruler

[#185](https://github.com/stokaro/hiewbie/issues/185) covers four later
releases. The default keys and rows stay those of 8.63. The actions are in
Commands for everyone, and [`later_keys`](settings.md#later-keys) puts them on
the later keys.

| Public source | What the source says | Implemented scope |
| --- | --- | --- |
| [8.79](https://eugenys.blogspot.com/2023/07/879.html) | Shift+Up and Shift+Down shift the marked block back and forward in Hex. | Only the mark moves, by one displayed row. A shift across either end of the file is refused whole. The cursor moves with the block when it is inside. No byte, undo entry or save state changes. The source does not give the step or the rule at the file ends. |
| [8.81](https://eugenys.blogspot.com/2024/03/881.html) | Shift+Ctrl+Alt shows a scale from 1. In a comment the author adds that the difference appears after a move to the right. | The Text ruler counts from the left edge of the screen instead of the start of the lines. |
| [8.88](https://eugenys.blogspot.com/2025/08/888-88.html) | A new INI option `HexLineWidth`. | Fixed rows of 1 to 64 bytes. The source does not list the accepted values, the default, or what happens in a window that is too narrow. |
| [8.89](https://eugenys.blogspot.com/2026/04/889.html) | `/` moves the current position to the row start and back. Shift+F11 switches the adaptive and the fixed width. | `/` keeps the byte and its screen row and restores the former rows. Shift+F11 replaces Jump, which stays in Commands. |

No later HIEW build was run. The step, the ranges and the narrow window rule are
hiewbie's. The unit tests in `hex_rows_tests.rs` cover every width from 1 to 64,
long addresses, resize, empty and one-byte files, both file ends, Unicode words
and both sets of keys. `unicode_mouse_position_follows_fixed_and_aligned_rows`
keeps the Unicode mouse correction of 8.89 as a named case.

## Random bytes and XOR in blocks

[#192](https://github.com/stokaro/hiewbie/issues/192) covers two later releases. No later HIEW
build was run, and the keys are those of hiewbie.

| Public source | What the source says | Implemented scope |
| --- | --- | --- |
| [8.71](https://eugenys.blogspot.com/2020/12/871.html) | A block can be filled with random bytes. | [F5 in the fill window](commands.md#blocks) and the command `block.fill-random`, natively and in the browser. A seed gives the bytes, so Undo, Redo, a recovered draft and a macro repeat them. |
| [8.80](https://eugenys.blogspot.com/2023/11/880.html) | XOR for Get and Put of a block, without details. | F8 in Read block and Write block of the native editor. Get changes the pending edit and Put the output file. Neither changes a length, pads or repeats the shorter side, or uses a table. |

The tests take the expected bytes from the inputs and not from the editor. They cover both directions,
a second pass that restores the bytes, ranges that end at and past the end of the file,
an output that does not exist, and a document that changes while the import is prepared.

## Mixed INI files and display settings

[#655](https://github.com/stokaro/hiewbie/issues/655) and
[#186](https://github.com/stokaro/hiewbie/issues/186) extend UI-016 and
TERM-010. The release acceptance and backlog gate above apply here as well.
The baseline was reviewed on `cb8ce866`. The [settings contract](settings.md#later-ini-settings)
keeps the 98 names in the supplied 8.63 inventory separate from later names.

| Public source | Implemented scope |
| --- | --- |
| [8.71](https://eugenys.blogspot.com/2020/12/871.html) | The author names `ColorCodeComment` and a correction involving LEAVE and PUSHAD. Check the comment attached to either instruction and inline comments on the following rows. |
| [8.73](https://eugenys.blogspot.com/2021/04/873-30.html) | Import `SaveEditUndo` on request. The author says only that it saves changed bytes, so [F3 on saved edits](commands.md#undo-of-saved-edits) follows the rules of hiewbie. |
| [8.81](https://eugenys.blogspot.com/2024/03/881.html) | Import `tabSize` on request. `Tab` still decides whether expansion is active. |
| [8.88](https://eugenys.blogspot.com/2025/08/888-88.html) | Import `HexLineWidth` on request as the [fixed Hex row width](#hex-rows-block-shift-and-ruler). |

These announcements establish names and versions. The allowed ranges,
defaults, duplicate handling, reverse navigation and persistence rules
for those later versions remain unverified. The native profile behavior is
specified and tested independently.

### Palette decision and overlap order

The [Hiewix history](https://www.hiew.ru/) lists a shared palette and Hex
byte coloring in 1.20. Hiewbie already has portable Classic, High Contrast
and Monochrome themes and a 256-attribute Alt+M mark picker. Keep those
controls. Do not infer a compatible Hiewix palette file format or automatic
rules for coloring byte values from a feature announcement. Neither was
adopted. This choice adds no platform-specific service or encoding registry.

* In Hex and Decode, a visible search hit and the viewing cursor precede a
  marked block. A marked block precedes staged changes. Edit mode shows the
  actual caret and suppresses viewing highlights. Hex highlights the first
  byte of a hit. Ordinary Decode highlights the range.
* Text colors the visible units of a hit before a marked block. The viewport
  origin stays a byte offset. There is no separate byte caret in Text view.
* In all three views a user color replaces the ordinary body color before
  any extension mark. The extension adds an underline when visible. Decode
  comment colors affect only their semantic spans. A notice supersedes the
  annotation line. Names and semicolons distinguish annotations from operands.
  The address, block count, edit caret and accessible title indicators remain
  available independently of the selected colors.

### Regressions and host scope

[CLI migration](../crates/hiewbie/tests/settings_cli.rs) exercises mixed
case, inactive and duplicate keys, invalid input, private values, built-in
profiles, per-field overrides, reload and unchanged INI files.
[Text](../crates/hiewbie/src/terminal/later_settings_tests.rs) checks
single-byte, UTF-8, UTF-16 and UTF-32 tabs, selection, mouse, horizontal
scroll, wrapping, resize and bounded reverse reads. The existing 8.63
tests retain the five-column backward scan.
[Annotation tests](../crates/hiewbie/src/terminal/annotation_view_tests.rs)
check comments on instructions without operands, PUSH and RET immediates,
unchanged adjacent rows, overlap order, staged bytes and discard.
The read-only [PTY replay](../scripts/pty_smoke.py) uses a generated
80-column fixture. After Down the origin is `49h` by default, `4Dh` with
a four-cell INI stop and `4Ch` with the five-cell CLI override. Up returns
to the starting row. A separate Decode fixture checks the emitted attribute.

The [implementation](https://github.com/stokaro/hiewbie/commit/9294a51efc0d9be6b2a6cb5f1cea2351a5bbf009)
passed 46 focused tests on each of the [three supported host versions](#file-names-and-provider-boundaries)
above. The macOS run used Apple silicon. The Debian and Windows Server
runs used x86-64 containers, with Hyper-V isolation on Windows. The seven
CLI cases also passed on macOS and Debian. The full terminal replay
passed on macOS. These results cover hiewbie only.

## Console input and file history

[Issue #654](https://github.com/stokaro/hiewbie/issues/654) covers the
[8.68](https://eugenys.blogspot.com/2019/08/868.html) Quick Edit note and
the [8.73](https://eugenys.blogspot.com/2021/04/873-30.html) Far 3 report.
With editor mouse handling enabled, the previous capture mode discarded
the inherited Insert and automatic window positioning flags. The
[Windows input fix](https://github.com/stokaro/hiewbie/commit/b4799ada3e57791c6eb2f781deeca432544b3c5e)
preserves those flags, temporarily disables Quick Edit during capture
and restores the parent's modes on return. No global setting changes.

The [Windows qualification record](evidence/terminal-acceptance.md#windows-quick-edit-and-far-3)
distinguishes attached-console, ConPTY and Far 3 results. Console input
records exercise drag selection, cancellation and keyboard input. The
replay checks the parent screen, cursor, input queue and both modes. The
failure tests cover activation, rendering and handoff. The host was
Windows Server 2022 x64. No physical drag, historical Windows 10 legacy
console or browser terminal behavior is inferred.

### Unicode mouse targeting and repeated dialogs

Part of [#195](https://github.com/stokaro/hiewbie/issues/195). The
[terminal regressions](https://github.com/stokaro/hiewbie/commit/ef264994b2c2bc4e1650252edc5ee63b5de3db9b)
use generated data. All 78 selected binary table, native encoding and file
history tests passed on macOS 27.3 ARM64, Debian 13 x64 in a Linux container
and Windows Server 2022 x64 in a Hyper-V container. The Windows test binary
was cross-compiled with cargo-xwin and run inside Windows with the two
repository HXE examples needed by the file history tests.

- [8.89](https://eugenys.blogspot.com/2026/04/889.html) reports a Unicode
  mouse positioning fix in Hex. With even and odd word alignment, resize
  80 → 142 → 141 → 335 columns and click each digit of the final complete
  word in the second row, the separator and its glyph. The caret tracks the
  selected physical nibble in the displayed byte order. The separator does
  nothing and the glyph selects the low byte. Esc leaves no changes. This
  retains [H25-01](ux-deviations.md#h25-01) and covers simulated mouse
  events, without claiming physical pointer or later HIEW runtime evidence.
- [8.90B](https://eugenys.blogspot.com/2026/07/890b.html) mentions memory
  leaks without identifying the affected operation. For the workload in
  #195, two laps through 65 files force eviction from the 64-visit history
  on every step of the second lap. Check the exact history order, current
  file, offset, clean state and unchanged encoding after filtering F8 → F2
  and canceling F1 and the picker on every visit. In a separate native
  [PTY replay](../scripts/pty_smoke.py), only the editor inherits a limit of
  32 open descriptors. Forty Ctrl+F12 switches between two files and eight
  nested catalog sessions would exceed that limit if each switch leaked a
  descriptor. The replay passed on macOS and Linux and preserved both
  timestamps. This bounds the tested history and descriptor behavior. It
  does not measure total heap usage, Windows handle counts or a browser.

## Dispositions of the robustness cases

[#195](https://github.com/stokaro/hiewbie/issues/195) lists fixes from later
announcements. A fault that was fixed in Hiew says nothing about hiewbie, so each
case is a question for generated files. The sections above cover file names, the
empty file list, drives, long HEM Info, the mouse and repeated dialogs. This
table has the rest. The announcements are short, and none of them comes with a
file.

| Case | Result in hiewbie |
| --- | --- |
| [8.67](https://eugenys.blogspot.com/2019/02/867.html): some ELF files lacked the names from `DT_STRTAB` | Covered. A file without section headers gives the same names as one with them: `sectionless_and_sectionful_loader_records_agree_in_both_classes_and_orders` in [the loader tests](../crates/hiewbie-core/src/symbols/elf_dynamic_tests.rs). |
| 8.67: garbage export names in Decode, and no way out of an export with an invalid address | Fixed here. One damaged row used to hide the whole export list ([#1188](https://github.com/stokaro/hiewbie/issues/1188)). A name that cannot be read is blank in the list and gives no label in Decode, and Enter on an address without bytes stays in the list with a reason: `an_export_without_file_bytes_has_the_address_of_hiew` in [the list tests](../crates/hiewbie/src/terminal/pe_lists_tests.rs), `one_damaged_export_keeps_the_other_rows` and `an_export_name_that_cannot_be_read_leaves_a_blank_row_and_no_code_label` in [the PE tests](../crates/hiewbie-core/src/symbols/pe_tests.rs). |
| [8.69](https://eugenys.blogspot.com/2020/03/869.html): an ELF entry point of zero | New test. The segments load and the entry reads as unavailable: `a_zero_elf_entry_is_no_entry_and_keeps_the_segments` in [the format tests](../crates/hiewbie-core/src/formats/tests.rs). HIEW 8.63 ignores F5 there. |
| 8.69: a crash in the DLL list with long names | New test with a DLL name of 6,000 characters: `a_dll_name_longer_than_the_screen_is_cut_in_both_windows` in [the list tests](../crates/hiewbie/src/terminal/pe_lists_tests.rs). |
| [8.70](https://eugenys.blogspot.com/2020/07/870.html): the LX DDB in a 16-bit entry bundle | New test: `a_16_bit_entry_bundle_locates_the_same_export_as_a_32_bit_one` in [the linear tests](../crates/hiewbie-core/src/formats/linear_tests.rs). |
| 8.70: a spare `[ebp]` in group 83h and a spare prefix 66h for the FPU. [8.75](https://eugenys.blogspot.com/2021/12/875.html): PUSH and POP of FS and GS | New test of the default encodings: `default_encodings_have_no_spare_prefix_or_base_register` in [the assembler tests](../crates/hiewbie-core/src/assembly/tests.rs). |
| 8.70: a crash on a file with only a Mach-O signature | New test for every signature the reader knows. The file opens as raw bytes: `a_file_with_only_a_signature_opens_as_raw_bytes` in [the format tests](../crates/hiewbie-core/src/formats/tests.rs). HIEW 8.63 exits on it. |
| [8.65](https://eugenys.blogspot.com/2018/07/865-hemsdk-053.html): ARM MOVW and MOVT | Covered by the [instruction tests](../crates/hiewbie-core/src/instructions/tests.rs) and [#72](https://github.com/stokaro/hiewbie/issues/72). |
| [8.74](https://eugenys.blogspot.com/2021/07/874.html): a wrong last character in NE export labels | Covered. The names have a length byte, and the test compares them whole: `ne_export_inventory_keeps_ordinals_names_residency_and_targets` in [the NE tests](../crates/hiewbie-core/src/formats/ne_tests.rs). |
| 8.74: 32-bit data in GoCurs for every file type | Covered by the row Shift+F10 GoCurs above. |
| 8.75: lost import names in some PE files | Fixed here. Names come from the address table when the lookup table of an unbound DLL does not map, as in HIEW 8.63, and one bad name no longer hides the others: `an_unmapped_lookup_table_falls_back_to_the_unbound_address_table` and `an_import_name_that_cannot_be_read_keeps_the_other_slots` in [the PE tests](../crates/hiewbie-core/src/symbols/pe_tests.rs). |
| [8.76](https://eugenys.blogspot.com/2022/04/876.html): a crash on a rare export name | Covered by the cases of 8.67 and by the deterministic [parser replay](fuzzing.md). Names without an end, outside the file and longer than 4,096 bytes are in the tests. |
| [8.77](https://eugenys.blogspot.com/2022/09/877.html): three-byte UTF-8 | Covered with four-byte characters: `h25_utf8_glyphs_keep_a_cell_for_each_byte_of_the_paired_input` in [the Hex table tests](../crates/hiewbie/src/terminal/binary_table_tests.rs). |
| [8.83](https://eugenys.blogspot.com/2024/10/883.html): a crooked dump for double-byte code pages | New test. Hex rows are the same for four double-byte pages and for raw bytes: `hex_rows_keep_a_cell_for_each_byte_of_a_double_byte_code_page` in [the encoding tests](../crates/hiewbie/src/terminal/native_encoding_tests.rs). |
| [8.81](https://eugenys.blogspot.com/2024/03/881.html): search for `*xxxx`. [8.82](https://eugenys.blogspot.com/2024/07/882.html): an instruction pattern skips rows with comments | New test. The announcement of 8.81 does not name the field. The leading star is tested in the instruction pattern, where it stands for any text: `a_leading_star_and_commented_rows_do_not_hide_an_instruction` in [the mask tests](../crates/hiewbie-core/src/tests/instruction_masks.rs). |
| [8.87](https://eugenys.blogspot.com/2025/06/887.html): the size of the undo buffer | Covered: `history_payload_limit_retains_the_previous_transaction` and `history_record_limit_does_not_destroy_undo_or_redo` in [the document tests](../crates/hiewbie-core/src/tests.rs). |
| [8.89](https://eugenys.blogspot.com/2026/04/889.html): a wrong size of some flash drives | Hiewbie asks the system for the length in bytes and does not compute it from the geometry. No flash drive was measured. |
| 8.89: a wrong Windows version in Info | Does not apply. No hiewbie window shows the version of the system. |
| [Hiewix 1.21](https://www.hiew.ru/#hiewix): AltGr | Covered by the [console input tests](../crates/hiewbie-windows-input/src/tests.rs). |
| Hiewix 1.21: Alt+? in the search field | Covered on the terminal event level by `hex_search_marks_only_the_selected_byte_but_repeats_the_entire_match` in [the terminal tests](../crates/hiewbie/src/terminal/tests.rs). |
| Hiewix 1.21: garbage in the printed Code block | Covered: `a_printed_block_has_the_rows_of_decode` in [the print tests](../crates/hiewbie/src/terminal/print_tests.rs). |
| Hiewix 1.21: some technical strings in a wrong encoding | The history does not say which strings. Export and import names show each byte that is not UTF-8 as `\x` and two hex digits ([file text](commands.md#file-text)), and the Strings list has its own [encoding tests](../crates/hiewbie-core/src/strings_tests.rs). |
| Hiewix 1.21: double extensions in a `.pal` file | Does not apply. Hiewbie has no palette rules for file extensions. |
| [Hiewix 1.30](https://eugenys.blogspot.com/2026/12/hiewix-130.html): garbage in the search and replace history | The announcement does not describe the fault. History keeps the typed values of accepted queries, and `search_history_only_remembers_accepted_queries` and `hex_wildcards_survive_search_history_and_repeat` in [the terminal tests](../crates/hiewbie/src/terminal/tests.rs) compare them. |
| Hiewix 1.30: one input box for Search | Not adopted. The two linked fields of HIEW 8.63 stay. |
| Hiewix 1.30: a replacement of another length | Covered by F9 `Review` in [Ctrl+F3](commands.md#search) and by [`--batch`](commands.md#one-operation-on-several-files). The run with Y, N and A overwrites in place, as HIEW 8.63 does. |
| Hiewix 1.30: resource strings in the resource menu | Not adopted. The list stays on F8, Alt+F6, as in HIEW 8.63. |

Alt+B of [8.67](https://eugenys.blogspot.com/2019/02/867.html) switches the
[sound of alerts](commands.md#sound-of-alerts)
([#653](https://github.com/stokaro/hiewbie/issues/653)), and Alt+F9 of
[8.74](https://eugenys.blogspot.com/2021/07/874.html) switches the use of the start
options in [Files](commands.md#file-browser)
([#652](https://github.com/stokaro/hiewbie/issues/652)). The announcements give only the
keys and their subjects, so the events, the scope, the state at the start and the lifetime
are choices of hiewbie ([H01-08](ux-deviations.md#h01-08),
[FK-60](ux-deviations.md#fk-60)). The Win9x fixes of 8.78 and 8.90C are out of scope
because those systems have no vendor support.

## Later HEM metadata and InterHiewix

[#194](https://github.com/stokaro/hiewbie/issues/194) compares the changes of the HEM SDK and
three names of Hiewix with what hiewbie has.

| Public source | Result in hiewbie |
| --- | --- |
| [SDK 0.53](https://eugenys.blogspot.com/2018/07/865-hemsdk-053.html): `HEM_FLAG_TE64` | Covered. The native and the portable host take the kind of file from one [definition](../crates/hiewbie-hem/src/abi.rs), and the format reader decides what a TE64 file is. |
| [8.81](https://eugenys.blogspot.com/2024/03/881.html): the smallest `HEM_FLAG_FILEMASK` of SDK 0.50 stands for all executables | Covered by `supports_file_kind` in the same file ([#651](https://github.com/stokaro/hiewbie/issues/651)). Only the complete old mask covers TE and TE64. |
| [SDK 0.54](https://eugenys.blogspot.com/2025/04/886-hemsdk-054.html): `HIEWGATE_GETDATA.filenameW` | Covered ([#650](https://github.com/stokaro/hiewbie/issues/650), [ADR 0012](adr/0012-windows-hem-helper.md)). The name does not go through an ANSI code page, and a cut never splits a surrogate pair. The host still reports SDK 0.52 and HIEW 8.63. |
| [Hiewix 1.00](https://eugenys.blogspot.com/2026/05/hiewix-100.html): `InterHiewix GetBlock` | Not adopted. To take a block of another file, F2 `PrevBlk` in Read block has the block of the previous file, and F2 `PutBlk` with Ctrl+F2 `GetBlk` works between two copies. |
| [Hiewix 1.10](https://eugenys.blogspot.com/2026/07/hiewix-110.html): `InterHiewix FileHistory` | Copies with one [state file](settings.md#per-document-state) keep the files of each other in History ([#1682](https://github.com/stokaro/hiewbie/issues/1682)). Nothing is exchanged while they run. |
| Hiewix 1.10: `InterHiewix Keys` | Not adopted. A copy that takes keys from another process would run any command without the user, and a save is one of them. |

The announcements give only the three names of InterHiewix. They do not say what the copies exchange, in
which direction or on which key, and the author answered no question about it. Hiewbie does not claim to match
them, and a later description can change these decisions. There is no new protocol between
processes, no new way to run a DLL and no window outside the terminal.

## Implementation and qualification

The initial code implementation is commit
[`eb44ddf9b9e93b92e987e901371268f6321cf3d5`](https://github.com/stokaro/hiewbie/commit/eb44ddf9b9e93b92e987e901371268f6321cf3d5)
and the Strings Goto prompt correction is commit
[`c199447c84d97ec72cd7d55f376c9e81598b653c`](https://github.com/stokaro/hiewbie/commit/c199447c84d97ec72cd7d55f376c9e81598b653c)
in [PR #663](https://github.com/stokaro/hiewbie/pull/663), merged as
[`03b9c8777c6d169336410684aa560c18f148958c`](https://github.com/stokaro/hiewbie/commit/03b9c8777c6d169336410684aa560c18f148958c).
Focused regressions include
`copied_addresses_keep_mapped_and_based_forms_without_leading_space`,
`code_address_copy_uses_the_rendered_instruction_start`,
`grouped_high_address_copies_and_goto_remain_exact`,
`a_calculator_result_in_goto_uses_the_address_domains`,
`dollar_in_assembly_is_the_current_instruction_address`,
`later_big_endian_aliases_reuse_signed_typed_reads`,
`a_dollar_sign_in_goto_enters_the_last_calculator_result`,
`address_copy_uses_the_mapped_label_and_exposes_clipboard_failure`,
`goto_paste_normalizes_only_hex_prefix_and_keeps_dotted_addresses`,
`strings_f5_goto_keeps_the_list_for_return_and_rejects_bad_addresses`, and
`strings_f5_requires_an_explicit_target_and_respects_display_base`.

On the initial code commit, `CARGO_INCREMENTAL=0 cargo xtask check` passed on native
macOS ARM64, including format, Clippy, 2,692 workspace tests and deterministic
fuzz replay. The native macOS PTY Strings F5 replay passed, including return
and unchanged source bytes. `python3 scripts/build_web.py` produced an archive
labeled with the same commit, and the full Chromium web smoke run passed 196
scenarios, including F5 Goto and address copy. The `c199447c` correction also
passed its native unit and PTY replay; a Chromium archive labeled with that
commit passed all 196 smoke scenarios, including the empty Strings Goto field.
On PR head `4281ca9157ca3371a51a117440c48b12ee4e06f3`, whose tree was
merged unchanged, exact-head CI passed eight of nine repository workflows,
including native macOS x64/ARM64, Linux x64/ARM64, Windows ARM64, browser,
FreeBSD x64/ARM64 guest qualification, and RISC-V. Rust's Windows x64 job failed
only at the unchanged HEM best-effort probe in `hem_cli.rs:461`; the same
failure occurred on [base main](https://github.com/stokaro/hiewbie/actions/runs/49503072361).
The [exact-head Rust run](https://github.com/stokaro/hiewbie/actions/runs/49538157718)
and [PR evidence](https://github.com/stokaro/hiewbie/pull/663) retain the full
job results. The local native and browser results above are distinct from CI.
HIEW 8.63 remains the permanent baseline; matching a later original runtime
is not an acceptance gate. Neither #1 nor #98 is closed by this work.
