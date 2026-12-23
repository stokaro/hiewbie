# Bounded executable structure records

The portable format reader exposes navigable ELF sections and relocations, PE directories, DOS relocations, NE segments and loader records,
NetWare header and loader records, TE firmware records, and selected Mach-O load
commands, sections, thread states, and relocations. The native terminal and
`--structures` use the same result from the current logical document,
including pending byte edits. The common PE, ELF, and Mach-O browsing scope in
[#59](https://github.com/stokaro/hiewbie/issues/59) covers physical ranges,
decoded fields, raw records, and checked navigation. Format-specific loader
semantics and HIEW visual parity have their own acceptance criteria.

The implementation is independent MIT-licensed Rust and adds no parser dependency.

The additive [NES cartridge reader](nes-cartridges.md) also uses these records
for header, section, physical bank, and vector provenance. CPU and PPU
addresses remain separate from this file-range contract. Switchable mappings
require an explicit analyst bank selection.
Primary specifications, inspected source revisions, and fixture provenance are
listed in [References and source reuse](references-and-reuse.md#structure-record-format-references-and-provenance).

## NES cartridge records

`Editor::nes_snapshot()` and `--nes-cartridge --nes-json` expose schema 1.
The envelope carries the cartridge, its document generation, the selected
PRG and CHR banks and their context revision, CPU and PPU windows, any
accepted profile, diagnostics, and typed records. A record's stable ID names
a header field, section, bank, vector, resource, attribute table, or pointer.
Examples include `nes.header.6`, `nes.prg.bank.0`, `nes.vector.reset` and
`nes.resource.Title`. IDs are local to the cartridge and profile.

A source has a logical file offset and length in bytes. Its raw offset exists
only for a contiguous source range. The modified flag covers overwritten or
inserted data and discontinuities. Bank records retain declared and available
sizes and all qualified CPU or PPU aliases. Individual records cover at most
256 banks per domain, with a diagnostic for larger declarations. Missing
bytes have no source. A vector or pointer stores its own source separately
from its target mapping and status.

`CartridgeSnapshot::resolve` checks the live document revision, bank context,
profile and destination range. A numeric generation alone cannot authorize
navigation on a replacement document. The in-process revision token stays
private. Consumers must request a fresh snapshot after edits, undo, redo,
profile or bank changes. The host checks a selected source again on use.

For `reads=image` the host adds these decimal records to the existing text
import. `-` means unavailable. The ID or profile occupies the rest of the line.
The view lists only complete lines and reports omissions before the 128 KiB
guest buffer fills. `MODIFIED` is 0 or 1.

```text
nes SCHEMA GENERATION REVISION MAPPER|- PROFILE
nes-window cpu|ppu ADDRESS BANK|- OFFSET|- STATUS
nes-source OFFSET|- LEN RAW|- MODIFIED ID
nes-target cpu ADDRESS BANK|- OFFSET|- STATUS ID
nes-more OMITTED
```

The [NES index](../plugins/nes-cartridge/README.md) consumes these lines.
The core model also works without the plugin host or an MCP server.

## Executable-loader acceptance evidence

The consolidated acceptance in [#214](https://github.com/stokaro/hiewbie/issues/214)
uses generated or source-built fixtures and keeps unsupported optional variants
raw. The table names the regression that owns each required boundary; the
format-specific sections below record the exact primary-source revisions and
the intentional differences from measured HIEW 8.63 behavior.

| Acceptance row | Fixture and regression evidence | Accepted boundary |
| --- | --- | --- |
| Image range inventories | [Generated format images](../tests/fixtures) and `legacy_ranges_*`, `macho_range_output_*`, and `file_layout_rejects_virtual_only_rows_and_stale_file_selections` in the [headless](../crates/hiewbie/tests/structures_cli.rs) and [native](../crates/hiewbie/src/terminal/structure_tests.rs) suites | Exact exported bytes, overlap, padding, unclaimed tails, honest incomplete inventories, virtual-only refusal, and stale selection after edits, Undo, and member changes |
| Mach-O dyld metadata | [Shared dyld fixture](../tests/fixtures/macho_dyld.rs), [portable conformance replay](../tests/fixtures/macho_dyld_conformance.rs), [core symbol regressions](../crates/hiewbie-core/src/symbols/macho_tests.rs), and [headless replay](../crates/hiewbie/tests/macho_dyld_cli.rs) | Thin and sparse fat64 provenance, threaded binds, bounded zlib names, every pinned pointer family, malformed and partial metadata, and independent raw records |
| Compact early NE | [Generated LINK 1-4 images](../tests/fixtures/ne_images.rs), [core format regressions](../crates/hiewbie-core/src/formats/ne_tests.rs), and [headless save replay](../crates/hiewbie/tests/structures_cli.rs) | Checked flag, entry, segment, module, and loader records; absent fields remain absent; 512-byte-sector fallback; exact edited and untouched bytes |
| LE/LX page variants | [Generated linear images](../tests/fixtures/linear_images.rs), [core page regressions](../crates/hiewbie-core/src/formats/linear_tests.rs), and [portable replay seeds](../fuzz/replay/src/corpus.rs) | Stored, expanded, zero-fill, malformed, and over-budget pages; source-undefined LE kinds 4 and 5 and reserved LX kind 4 stay distinct raw records without invented targets |
| NetWare shared loader metadata | [Generated NetWare images](../tests/fixtures/netware_images.rs), [portable SHARELIB replay](../tests/fixtures/netware_shared_conformance.rs), [core format regressions](../crates/hiewbie-core/src/formats/netware_tests.rs), and [headless replay](../crates/hiewbie/tests/structures_cli.rs) | Linked NLM/LAN/DSK baseline, embedded and headerless SHARELIB layouts, exact table provenance, invalid and overlapping extents, opaque packed marker, and unresolved external targets |
| Follow and F6 integration | The format regressions above plus [headless command replay](../crates/hiewbie/tests/command_replay.rs) and [native command regressions](../crates/hiewbie/src/terminal/tests.rs) | Distinct instruction, loader record, stored slot, and destination provenance; byte and instruction strides; cancel and repeat; edits and Undo; cursor and history preservation on refusal |

## Inspecting and following records

Open executable headers in the native terminal, then press **T** to display
structure records. T is an additive hiewbie control. It is not an original-HIEW
runtime observation.

| Control in the structure dialog | Action |
| --- | --- |
| Up/Down, PgUp/PgDn, Home/End | Select a record, including records beyond the visible rows |
| Enter | Follow the selected record's checked target bytes |
| R | Follow the selected metadata record's own bytes |
| Left/Right | Scroll the selected detail text |
| F8 | Return to the header overview |
| Esc | Close the dialog |

Names, status, source range, optional target range, and details remain separate.
An unsupported payload still has a raw metadata record. Enter on a record
without a target displays the stored diagnostic and leaves the cursor in
place. R can still follow its metadata bytes. The same distinction applies to zero-fill memory,
unresolved references, padding relocations, and uninterpreted loader metadata.

Headless output prints complete details for at most 64 records per page:

```sh
hiewbie --structures firmware.te
hiewbie --structures object.o
hiewbie --structures --structure-page 1 image.bin
hiewbie --structures --slice 1 universal.bin
```

Pages are zero-based. Each page reports the total record count, page count,
coverage notes, and the next-page command when applicable. Every retained record
can be reached by paging. A missing or overflowing page is an error;
`--structure-page` requires `--structures`. A valid image whose format exposes no
structure records has an empty page 0. A failed format interpretation explains
the error and leaves `--dump` available for raw bytes. Displayed metadata is
escaped in both terminal and headless output.

The terminal binds field, region, structure, symbol, and slice rows to the
document generation and selected image used to display the list. When an edit,
undo, discard, save, or slice change invalidates that image, reopen the list
before following a row. A rejected selection preserves the cursor and adds no
return point.

## Inspecting file and virtual ranges

From the native executable header overview, press **G** to open the image
range map. Physical rows partition the selected image using complete-file
offsets. They distinguish load-backed bytes, overlapping file claims, stored
padding, declared file data, overlays, and bytes outside the load map. The
outside category can include metadata whose extent is unknown. Rows for
allocations with no stored bytes follow the physical rows. They use the
address domain of the allocation.

For PE32 and PE32+, the stored image extent reaches the end of the last
file-backed header or section, including section padding. The map shows
checked file-only certificate and debug spans, COFF symbols and strings,
and bounded section auxiliary tables as **PE file metadata**. A malformed COFF string length leaves
the available size field inspectable. Intersections between file-only metadata
and stored sections show as overlapping file ranges. When those file claims
are complete, unclaimed intervals after the stored image extent show as
**PE overlay (unclaimed)**. An invalid certificate span, debug directory or
payload location, or COFF table extent makes the inventory incomplete.
An extended COFF relocation count in an executable image leaves that table
unclassified with its descriptor still available.
Verified ranges remain visible and unclassified bytes appear as
**Outside load map**. A signature inside an overlay leaves the bytes in the
original PE's file address domain.
[Microsoft PE/COFF file layout](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#section-data).

ELF counts checked header tables, file-backed sections, and non-load program
payloads as declared file data. Stored compressed bytes retain their physical
span, and `SHT_NOBITS` contributes no file claim. Mach-O counts checked headers,
load commands, stored segments, symbol and string tables, relocation arrays,
and the supported file payload descriptors listed below. Existing load-backed
rows take precedence over declarations inside the same stored span. Unclaimed
bytes after the last stored span appear as **Unclaimed image tail**. Earlier
gaps remain outside the load map. A malformed span, unrecognized load command,
unsupported nested Mach-O fileset, or exhausted inventory budget leaves
unclassified bytes raw and displays an incomplete-inventory notice. Each
parser retains up to 16,384 claims. Thin Mach-O file offsets remain inside the
selected universal member. [ELF file layout](https://gabi.xinuos.com/v42/elf/03-sheader.html)
and [Apple Mach-O load commands](https://github.com/apple-oss-distributions/xnu/blob/main/EXTERNAL_HEADERS/mach-o/loader.h).
A damaged ELF load and any connected conflicting mapping leave their checked
stored bytes available for physical export. The affected program headers
explain the missing address mapping. Disjoint load segments remain navigable.

The legacy and firmware formats use these declarations:

| Format | Checked storage | Allocation with no file bytes |
| --- | --- | --- |
| DOS MZ/ZM | Declared header, load module, and overlay | The minimum extra paragraph count begins at the load module size rounded up to a 16-byte boundary. The row uses a load-relative offset. [Microsoft MINALLOC description](https://www.betaarchive.com/wiki/index.php/Microsoft_KB_Archive/12262) |
| NE | Validated DOS stub, actual compact or full NE header, segment table, checked load and iterated streams, entries, names, module references, resources, and fixup tables | Allocation-only segments and the zero-fill suffix of an ordinary stored segment use packed segment:offset addresses. Iterated streams retain their raw span and open separately in the logical view. |
| LE/LX | Validated DOS stub, fixed header, declared loader and fixup sections, checked nonresident-name and debug extents, stored pages and page padding, and known iterated or compressed payload spans | Checked zero-fill pages, short-page suffixes, and implicit object tails use preferred linear addresses. Unsupported page kinds can make the storage inventory incomplete. |
| NetWare NLM/LAN/DSK | Fixed and checked auxiliary headers, code, initialized data, checked custom and message/help/RPC payloads, and proven loader and shared-module spans. [GNU NLM file-offset and length fields](https://gnu.googlesource.com/binutils-gdb/+/ee3a7b7f0d021019dd51b6c86375aaa399f63f13/bfd/nlmcode.h) | The uninitialized-data size starts at the end of initialized data in the module's data-relative address domain. |
| TE/TE64 | Retained header, translated file-backed sections, checked relocation and debug directories, and checked debug payloads | Section memory beyond stored bytes uses the original-RVA-derived virtual address. [UEFI PI TE layout](https://uefi.org/specs/PI/1.8A/V1_TE_Image.html) |

Independent stored declarations that intersect show an **Overlapping file
ranges** row for the intersection. Tables and payloads that annotate bytes
already covered by a load region can retain the load-backed classification.
The map uses **Unclaimed image tail** only when the checked inventory reaches
a known end of stored data. A damaged optional descriptor can leave other
checkable ranges available and suppress that tail classification.

For universal Mach-O, the selected image rows are followed by physical rows
for the container directory, gaps before and between members, and any
unclaimed tail after the last member. The member descriptors are considered
in file order to find the gaps. The architecture picker keeps the original
directory order. These container rows do not belong to a member and supply
no member-relative or virtual address. They can be followed or marked for
raw export even when the surrounding bytes are nonzero or sparse.
[Apple universal file layout](https://raw.githubusercontent.com/apple-oss-distributions/xnu/main/EXTERNAL_HEADERS/mach-o/fat.h)

After a size-changing edit, the editor rechecks the explicitly selected
member using its directory ordinal. If its stored offset no longer identifies
a valid member, its old mappings become unavailable until the descriptor is
repaired. If the ordinal itself is removed and the replacement file can be
parsed, the editor displays the automatic selection. It keeps the preferred
ordinal during pending edits so Undo or Discard can restore that choice.
Saving the replacement makes the new automatic selection permanent for the
open document. An explicit headless `--slice` request still requires that
ordinal to exist.

Select a physical row and press **Enter** to move to its first byte, or **B**
to mark the entire range for the existing block export command. The map
refuses byte navigation and export for memory-only allocations. Edits, Undo,
and changes of image interpretation invalidate an open map. Reopen it from
the header overview to refresh the ranges.

Headless headers, structures, and ranges use zero-based pages of 64 items.
Headers page fields, regions, and member lists independently at the same page
index. Range pages follow the terminal row order. The next-page arguments
retain the selected Mach-O member. The structure dialog's command hint uses
the same member and record page.

Use the printed row index with `--range-bytes N` to stream that physical span
to standard output. Keep the same `--slice` or `--dos-com` selection used to
list the ranges. An index on any page works directly. Memory-only allocations
and missing rows produce a diagnostic and no output bytes. The native range dialog and
the CLI resolve the row against the current document revision and image
selection before using its file offset.

```sh
hiewbie --headers --header-page 1 image.bin
hiewbie --ranges --range-page 0 --slice 1 universal.bin
hiewbie --range-bytes 3 --slice 1 universal.bin > range.bin
```

## Shared record and navigation contract

[`StructureRecord`](../crates/hiewbie-core/src/formats.rs) owns the following
information:

| Member | Meaning |
| --- | --- |
| `name`, `kind` | Display label and load-command, segment, section, relocation, debug-directory, debug-data, or entry-point category |
| `record` | Exact range of metadata bytes used for this record |
| `target` | Optional validated range of destination bytes; its meaning is stated in the detail |
| `status` | Interpreted metadata or an explicitly unsupported interpretation |
| `detail` | Bounded explanation of values, references, pairing, and coverage limitations |

Ranges use complete-file offsets, including a selected universal Mach-O member's
prefix. Source and destination spans must lie entirely inside that selected
image. A numeric header field retains its original on-disk value and backing
range; a derived destination does not replace that value. A relocation may have
one record for its stored value and another for its reference, with different
destinations. For example, a reference can target an nlist record rather than the
symbol's eventual runtime address.

`Executable::structure_ref(index)` returns a `StructureRef` containing the
document generation, selected image range, selected fat-member index, and record
index. `GotoStructure` (`navigate.structure-target`) and `GotoStructureRecord`
(`navigate.structure-record`) refresh analysis and validate all those identifiers
before using the selection. `GotoStructureInCode` (`navigate.structure-decode`)
and `GotoStructureInHex` (`navigate.structure-hex`) apply the same validation
when they change the view and cursor together. A byte edit or slice change
invalidates an old selection even when the same array index exists in the new
result. The exhausted generation value is also rejected. Empty, missing, stale,
overflowing, or out-of-document destinations fail before cursor and decoder-context changes.

Successful navigation clears any previous symbol-derived decoder hint and moves
to the chosen span. It does not edit bytes, apply relocations, repair headers,
load an image, or save the document. Entry navigation checks the address
mapping in both directions. An unbacked or ambiguous entry can remain visible
as declared metadata. Its navigation leaves the cursor and history in place.

## ELF32 and ELF64

[ELF structure inspection](elf-structures.md) documents program and section
records, extended numbering, REL/RELA scalar relocation coverage, section-backed
RELR, and the distinction between a relocation's source bytes, affected bytes
and raw symbol record. Both byte orders use the shared structure dialog and
paged headless output. Compressed sections retain their exact stored range.
The [bounded, read-only logical view](elf-structures.md#compressed-sections)
opens checked decoded destinations with **D** and logical sources with
**Shift+D**. **R** follows the physical provenance.
Invalid optional section geometry and section-name indices retain a diagnostic
record linked to the exact header field. Independent program mappings stay
available when the program count can be validated.

## PE32 and PE32+

The common field view exposes the PE signature and `DOS.e_lfanew`, plus the
stored fields below. The section list shows the decoded section name. The
field view shows all eight name bytes in file order and follows their exact
span, including padding. The DOS stub remains available as raw bytes.

| Group | Stored fields |
| --- | --- |
| COFF header | `Machine`, `NumberOfSections`, `TimeDateStamp`, `PointerToSymbolTable`, `NumberOfSymbols`, `SizeOfOptionalHeader`, `Characteristics` |
| Optional header | `Magic`, `MajorLinkerVersion`, `MinorLinkerVersion`, `SizeOfCode`, `SizeOfInitializedData`, `SizeOfUninitializedData`, `AddressOfEntryPoint`, `BaseOfCode`, PE32-only `BaseOfData`, `ImageBase`, `SectionAlignment`, `FileAlignment`, `MajorOperatingSystemVersion`, `MinorOperatingSystemVersion`, `MajorImageVersion`, `MinorImageVersion`, `MajorSubsystemVersion`, `MinorSubsystemVersion`, `Win32VersionValue`, `SizeOfImage`, `SizeOfHeaders`, `CheckSum`, `Subsystem`, `DllCharacteristics`, `SizeOfStackReserve`, `SizeOfStackCommit`, `SizeOfHeapReserve`, `SizeOfHeapCommit`, `LoaderFlags`, `NumberOfRvaAndSizes` |
| Section header | `Name`, `VirtualSize`, `VirtualAddress`, `SizeOfRawData`, `PointerToRawData`, `PointerToRelocations`, `PointerToLinenumbers`, `NumberOfRelocations`, `NumberOfLinenumbers`, `Characteristics` |

The reserved `Win32VersionValue` and `LoaderFlags` and the four section
relocation and line-number fields retain their stored values. A nonzero
section COFF relocation or line-number descriptor gets a structure row with
its pointer field and any complete checked raw payload. The inspector keeps
these file-only declarations separate from virtual mappings and PE base
relocations. A partial descriptor or unsupported extended relocation count
keeps the raw pointer field and leaves other tables available. Fields and
`--headers --header-page N` retain all ten stored fields for every accepted
section, up to 4,095 sections within the load-region limit.
[Microsoft PE section table](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#section-table-section-headers). PE base relocations
use their distinct data directory. Extra optional-header bytes outside the
declared directory list remain available as raw header bytes.

When a complete section descriptor declares a span outside the file or
declared image, the PE Object table keeps its original row number, name, and
stored values. An exclamation mark identifies the unavailable mapping. Enter
explains the problem and leaves the cursor and navigation history in place.
The header fields and the structure record retain the checked header bytes.
R in the structure list goes to that record. Mappings that overlap the
damaged section in file or virtual addresses, directly or through another
overlapping mapping, are unavailable. Independent mappings and raw file
access remain available. The file range view marks the inventory incomplete
and lets you export the remaining physical bytes.

On Windows x64 at 100×25, registered HIEW 8.63 and hiewbie showed the same
section numbers and stored values and followed the same destination in the
complete generated PE32 and PE32+ cases. For the matching truncated files,
HIEW followed the section start while hiewbie reported the incomplete raw
span and stayed in the Object table. The surviving bytes remain available
through direct file offsets.

In the PE header overview, F10 opens the data directories in stored order and
shows their addresses and sizes. Security displays a file offset. F5 or Enter
opens a checked payload in Hex, R opens the descriptor bytes, and Esc returns
to the header. An absent or unmappable payload leaves the selection and editor
position in place. COFF tables remain browsable through T and N.

F11 goes to the first stored TLS callback when it has checked file backing.
An absent or unmappable callback leaves the header and cursor in place. F12
lists the resource data entries. T opens the complete structure list, including
each TLS callback record and its checked target. In T, Enter follows the selected
content and R follows the metadata. F8 returns to the header overview.

The optional header supplies a directory inventory. Each descriptor exposes its
exact eight bytes and a complete checked destination, where available. Absent
entries, unknown indices, conflicting or incomplete extents, and unparsed
payloads receive distinct explanations. The Global Pointer entry can declare an
RVA without a span. Its descriptor size must be zero. A uniquely mapped,
stored byte at that RVA establishes a checked navigation position. The record
remains an address-only target and exposes no payload. Virtual zero-fill,
unmapped bytes, overlapping mappings, and a nonzero size leave the descriptor
available for raw inspection and disable the jump.

If an export's forwarder string is empty or lacks a terminator within the
checked export directory, the Exports list keeps its ordinal, stored RVA,
and four-byte address-table record. Enter reports the unavailable target
without moving the cursor or selection. R opens the checked record, and
other exports, imports, and COFF symbols remain available.
[Microsoft export address table](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#export-address-table).

If the directory count exceeds the space declared by the COFF optional-header
size, the count field and any partial descriptor stay browsable as raw records.
Only whole descriptors within the optional header are interpreted. The section
table still starts at the end of that header, and valid sections, entry points,
stored directories, and COFF symbols remain available. Missing import and base
relocation descriptors limit indirect branch resolution. The range inventory
keeps unclassified bytes raw when the declared table is incomplete.

Standard directory records and their payloads are inspected before unknown
indices consume the remaining record and read budgets. Unknown descriptors that
fit appear in the paged list. The coverage note gives the exact raw span for any
omitted suffix, with a followable source row when one record slot is available.
[Microsoft PE/COFF format](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#optional-header-image-only)

| Index | Directory | Interpretation |
| --- | --- | --- |
| 0 | Export | Checked raw directory range and parsed definitions, ordinal and name entries, and forwarder strings in Exports |
| 1 | Import | Checked raw directory range and parsed ordinary imports and slots in Imports |
| 2 | Resource | Type/name/language paths, ordinal or length-prefixed UTF-16 names, 16-byte leaf data entries, code pages, and checked RVA payloads |
| 3 | Exception | AMD64 runtime-function ranges and v1/v2 unwind record spans with checked handler and chained references. AArch64 packed entries, v0 xdata, handler RVAs, and direct pdata parent links. Other layouts, unwind operations, and language-specific data retain raw inspection |
| 4 | Security | File-offset descriptor, aligned certificate headers, declared payload bytes, and revision/type. Signing and signature validation are separate |
| 5 | Base relocation | Page and block size, exact TypeOffset words, HIGHADJ's paired word, padding, machine-specific widths, and validated affected bytes |
| 6 | Debug | 28-byte descriptors and checked raw or file-backed payloads. CodeView RSDS/NB10 show the external PDB path and identity. Unknown signatures remain raw |
| 7 | Architecture | Raw descriptor and checked payload bytes |
| 8 | Global Pointer | Checked file position without a payload when the stored size is zero and the RVA has unique backing |
| 9 | TLS | Preferred VA fields, file-backed template, zero-fill size, loader-written index, and bounded stored callback records |
| 10 | Load Configuration | Size-versioned PE32 and PE32+ fields through `UmaFunctionPointers`, checked storage and routine locations, and bounded x86 SafeSEH, Guard CF function, address-taken IAT, long-jump, and EH continuation records |
| 11 | Bound Import | Checked range, bound dependencies, descriptors, and forwarder records |
| 12 | Import Address | Raw directory payload. Imports exposes individual slots proven through its import descriptors |
| 13 | Delay Import | Checked range, delay-load name and ordinal entries, file slots, and raw descriptors |
| 14 | CLR | Raw descriptor and checked payload bytes |
| 15 | Reserved | Raw descriptor and checked payload bytes when present |
| 16 onward | Additional declared indices | Raw descriptors and checked bytes within the record budget. An omitted suffix retains its exact file range |

The separate COFF symbol table is available in T and N. It exposes the checked
pointer/count descriptor and bounded symbol and string table ranges. Symbols
shows checked section-relative definitions and individual auxiliary records
under their primary owners. A malformed owner with a checked next-record
boundary retains its own raw record and the auxiliary spans. Other symbols
remain available with their checked definition targets. If the last owner
declares more auxiliaries than fit, the list still shows its checked
definition and marks the auxiliary group incomplete. Whole slots within
the declared symbol table remain browsable as raw records. The following
string table still resolves valid long names and never supplies auxiliary
bytes. The [PE32 and PE32+ fixtures](../tests/fixtures/pe_coff_auxiliary.rs)
cover zero and two stored auxiliaries. The latter case places the owner at
`A0Eh`, the auxiliary records at `A20h` and `A32h`, the string table at
`A44h`, and the definition at `280h`.

Native Windows x64 checks of both widths at 80×25 and 100×35 used a
malformed name in the primary record at file offset `96Ch`. Enter kept
the selected row and the document position. A opened the raw auxiliary
entry at `97Eh` with its exact 18-byte span, and Enter followed its file
offset. The generated inputs were unchanged. Native macOS PTY checks
saved a one-byte change at `97Eh` in each width and compared the rest
of the file byte for byte. Independently, LLVM recognized associated
section 2 and selection 5 in the section record at `95Ah`.
[Generated PE32 and PE32+ cases](../tests/fixtures/pe_coff_auxiliary.rs) ·
[Core checks](../crates/hiewbie-core/src/symbols/pe_tests.rs)

Resource names and child offsets are relative to the resource root. Leaf
payloads use the image RVA domain and may be outside the resource directory.
Repeated identifiers retain individual records, including separate paths to a
shared subtree. Active ancestors detect cycles. The reader caps the conventional
hierarchy at three levels and names at 64 UTF-16 code units. It rejects malformed
UTF-16 and incomplete metadata. Already checked rows and the raw directory
remain available if traversal stops on malformed content or a resource limit.

Each PE resource also exposes its typed type, name, and language keys and
its stored payload size through the shared format model. Its row points to
the backing resource data entry. Separate paths to the same entry remain
separate rows. The native F12 list sorts these rows and uses the checked
payload extent for Store. An unavailable payload retains its metadata and
raw data entry, with Store disabled.

Alt+F6 opens the PE string-table list. It keeps numeric IDs in decimal and
language IDs in four-digit hexadecimal and skips empty slots. F9 applies a
case-insensitive mask to the complete decoded value. An empty mask restores
the list. `?` matches one UTF-16 code unit. `*` matches zero or more.
`{ABC}` and `{A-C}` match sets and ranges. `{!ABC}` excludes units from a set
and a leading `!` excludes matching values. Enter keeps the list open and Esc
returns to the PE header. J follows the selected UTF-16 value and R follows its
length word. The list preview follows the observed Western Windows character
repertoire. The generic structure browser and headless output retain decoded
Unicode values, empty slots, and unsupported entries.

Each numeric RT_STRING block contributes up to 16 length-prefixed UTF-16LE
slots. A checked slot's source covers the length word and its stored value.
Only a nonempty decoded value has a value target. A malformed block keeps its
raw F12 payload and reports the cause there. A malformed value with a known
extent keeps its raw record, and parsing continues with the next slot.
The parser caps string inspection at 64 KiB of cumulative payload and 512
slots. Longer decoded values use the existing structure text limit.
The [raw save regression](../crates/hiewbie/tests/structures_cli.rs)
edits one UTF-16 byte in PE32 and PE32+, verifies the complete saved file
byte for byte, and reopens it with the malformed neighboring language
payload still accessible as raw data.
[Microsoft resource types](https://learn.microsoft.com/en-us/windows/win32/menurc/resource-types).
[Microsoft LoadStringW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-loadstringw).

A mapped range must fit entirely in one nonoverlapping file-backed region. A
partial overlap, cross-region extent, zero-fill, or disk padding yields no
fabricated target. Security and file-only debug data use raw file offsets.
CodeView paths are bounded to 512 stored bytes and describe an external
dependency. Enter opens the in-file debug payload and R opens its descriptor.
The reported path is display data. Hiewbie does not open or download it.

The Load Configuration view follows the Windows SDK layouts through
`UmaFunctionPointers` (196 bytes in PE32 and 328 bytes in PE32+). PE32 places
`ProcessHeapFlags` at offset 44 and `ProcessAffinityMask` at 48. PE32+ places
the eight-byte mask at 64 and the four-byte flags at 72. The field-specific
SDK definition gives the PE32 order. Each field occupies its original span.
Only complete fields within the embedded size are interpreted. A partial
field, a later revision's bytes, and bytes beyond the embedded size remain
independently browsable as raw data. [Windows SDK field layouts](https://github.com/microsoft/win32metadata/blob/d31cac6680cadbaf39045301128048baccec92d2/generation/WinSDK/RecompiledIdlHeaders/um/winnt.h#L22057-L22161).

| Later fields | Inspection and navigation |
| --- | --- |
| `DynamicValueRelocTable`, `CHPEMetadataPointer`, `EnclaveConfigurationPointer`, `VolatileMetadataPointer`, `CastGuardOsDeterminedFailureMode`, `UmaFunctionPointers` | Preferred-VA values and exact source ranges. Their payload layouts remain unavailable in this view |
| `GuardRFFailureRoutine` | Preferred VA of a declared routine, with a target if the address identifies checked executable bytes |
| `GuardRFFailureRoutineFunctionPointer`, `GuardRFVerifyStackPointerFunctionPointer`, `GuardXFGCheckFunctionPointer`, `GuardXFGDispatchFunctionPointer`, `GuardXFGTableDispatchFunctionPointer`, `GuardMemcpyFunctionPointer` | Preferred VAs of pointer storage. A complete, uniquely backed storage cell can be opened in Hex |
| `DynamicValueRelocTableOffset`, `DynamicValueRelocTableSection`, `HotPatchTableOffset`, `Reserved2`, `Reserved3` | Stored scalar values with exact two- or four-byte sources |
| `GuardLongJumpTargetTable`, `GuardLongJumpTargetCount`, `GuardEHContinuationTable`, `GuardEHContinuationCount` | Checked table spans, exact entry sources, and checked executable bytes for available entry RVAs |

The directory uses preferred image VAs for its pointer fields and RVAs for
table entries. Cookie and function pointers report file-backed storage. The
loader's runtime values are unavailable. Guard CF, address-taken IAT, and
long-jump entries preserve the declared GuardFlags stride. EH continuation
records are four-byte RVAs. The view distinguishes a declared empty table
from an absent declaration. Long-jump entries with nonzero reserved bytes and
long-jump or EH continuation entries with unordered RVAs or unbacked
destinations retain their raw records and diagnostic. Table spans with a
physical alias are unavailable even when the overlapping section has a
different RVA. Tables above 256 entries retain the checked raw extent.
[Guard CF metadata](https://learn.microsoft.com/en-us/windows/win32/secbp/pe-metadata) ·
[EH continuation metadata](https://learn.microsoft.com/en-us/cpp/build/reference/guard-enable-eh-continuation-metadata?view=msvc-170) ·
[AArch64 unwind layout](https://learn.microsoft.com/en-us/cpp/build/arm64-exception-handling).

Certificate records describe a table's presence. Editing resource, relocation,
or loader data as raw bytes saves exactly the pending byte changes. The editor
preserves certificate and overlay bytes and makes no signature-validity claim
after an edit. Signature impact and checksum repair are tracked in #80.

[Generated fixtures](../tests/fixtures/pe_directories.rs) cover duplicate named and
ordinal paths, cyclic metadata, machine-specific relocation types, overlapping
spans, malformed sizes, file-only certificates, TLS callbacks, and versioned
configuration. Core tests cover AMD64 and AArch64 exception layouts and
bounded PE32/PE32+ reads on a synthetic 1 TiB source. The native integration
test verifies paged record output and exact file bytes after raw writes.
[Native terminal replay](evidence/pe-directories.cast) follows both descriptor and
payload targets and verifies the saved bytes and untouched overlay.

## DOS MZ

The fixed 28-byte header supplies the page count, last-page byte count, header
paragraphs, registers, relocation count and table offset, and overlay number.
Each field retains its exact two-byte backing. The declared size includes
the header. A last-page count of zero means a full 512-byte page. The
load module begins at the header paragraph count multiplied by 16 and ends at
the declared size. Any remaining file bytes form a raw overlay.

The initial CS:IP and SS:SP are displayed in their on-disk forms. Goto accepts
two hexadecimal words separated by a colon. Each query translates
`16 * segment + offset` within the unrelocated load module. The DOS header,
overlay and stack allocation have no invented mapped bytes. Code selects
x86-16 automatically. Where the cursor is in the initial CS range, a near
branch uses that CS and wraps its 16-bit IP within it. Beyond that range,
the decoder still displays instructions and omits segment-dependent
navigation. Data references and the textual assembler require a segment-aware
model and are unavailable in automatic DOS interpretation.

A relocation identifies a complete stored word using its relative segment
and offset. The structure list exposes the four-byte record independently of
the checked target word. It retains up to 4,096 entries and displays the
full declared count when capped. Save follows the ordinary byte-edit
transaction and preserves unrelated bytes, including the overlay.

A recognized PE, NE, LE, or LX signature selects its parser first. A rejected newer
header retains valid DOS metadata and reports the diagnostic. The newer parser
shares the format read budget with the DOS parser and leaves room for the
bounded relocation list when the DOS ranges are valid. F6 can still follow
the raw signature of a rejected newer header.
Short DOS headers and relocation tables that occupy the extension field
cannot accidentally promote load or relocation bytes into a newer-header
pointer.

Generated [DOS fixtures](../tests/fixtures/dos_images.rs), [core tests](../crates/hiewbie-core/src/formats/dos_tests.rs),
[native CLI tests](../crates/hiewbie/tests/structures_cli.rs), and a
[terminal recording](evidence/native-dos.cast) cover the inspection and edit
flow. F8 opens the DOS summary from the document. F2 follows the stored overlay,
F4 follows the load module, F5 follows a backed entry, and F10 returns to the
DOS header bytes. The [paired Windows observation](evidence/hiew-8.63-windows-dos-mz.json)
covers the plain-MZ summary and Hex jump positions.
F11 and F12 browse up to 64 contiguous MZ or ZM overlay headers. Each
next header must start at the preceding image's declared end. Padding or
a malformed or truncated header ends the chain. F2 still follows the
first raw byte beyond the selected image. F8 chooses the last checked
image at or before the cursor, including when the cursor is in an
unparsed tail. The panel shows the entry relative to that header. File
jumps use the checked absolute offset. Overlay fields and structure
records expose exact source spans. The root image retains the segmented
address and relocation mapping. The [paired nested-overlay replay](evidence/hiew-8.63-windows-dos-mz.json)
matched the DOS dialog cells in 30 Windows frames at 80×25 and 100×35.
The native macOS replay verified the same navigation and C-n Prev.
F3 Edit opens HIEW's DOS header list for the selected root or overlay
header, and F9 Update stages its words. F3 in the H field list opens the
reviewed prompt of one numeric field. Each target retains its exact two-byte span, expected value, byte order, and
document generation. The first Enter previews a fixed-width hexadecimal value;
the second stages one ordinary overwrite. Escape, invalid values, read-only
mode, stale rows, and forged targets preserve every byte and the navigation
history. Successful edits refresh Image, Entry, and GoOvr targets. An edit that
invalidates the signature retains raw access, and Undo restores structured
inspection. The [licensed HIEW comparison](evidence/hiew-8.63-windows-header-editing.json)
records the root and overlay F3/F9 workflow at 80×25 and 100×35, and the
[header list evidence](evidence/hiew-8.63-windows-header-lists.json) the
list cells.

### Headerless DOS COM

The explicit COM interpretation maps file offset zero at offset 0100h
relative to the program segment prefix. The synthetic segment number is
0000. Only its stored program bytes map to addresses, up to 0FFFFh. The
PSP, stack, and bytes beyond the segment have no mapped file backing.
The F8 COM window ([COM-01](ux-deviations.md#com-01)) shows these limits:
mapped bytes, bytes past the segment and PSP-relative addresses, with
`none` for an empty program.
The load region can be followed, and a nonempty file has entry 0000:0100.
There are no stored header or relocation records. In x86-16, absolute
CS-relative CALL and JMP open a complete backed pointer in Hex. A near
pointer can also resolve to a stored byte in the same segment. F6 finds both
the pointer access and the checked near destination. A far selector requires
runtime state. Bytes past the mapped prefix remain accessible by file offset.

The registered HIEW 8.63 run opened the generated `.com` as ordinary raw
bytes. Base `100` shifted displayed addresses and Goto but kept the active
bitness. Hiewbie also provides an explicit program mapping through
`--dos-com` and `analysis.set-dos-com`.
A native Apple Silicon PTY check at `9f8f32e` opened the generated
`COM_SAMPLE` at file offset zero in ordinary Hex and at program offset
`0100h` in explicit COM Hex and Code. F8 showed the COM entry, F5 followed
it, and segment-relative Goto reached `0000:0104`. All three sessions
preserved the file bytes and modification time and restored the terminal.
[Windows observations](evidence/hiew-8.63-windows-com.json) ·
[Microsoft DOS COM convention](https://devblogs.microsoft.com/oldnewthing/20200309-00/?p=103547%2F)

## NE

The DOS extension pointer locates the NE header. For early linker versions
and a nonempty segment table, the fixed header ends at the checked boundary
below. Bytes between the prefix and the segment table are padding.

| Linker major | Relative segment table | Fixed header length | Segment alignment |
| --- | --- | --- | --- |
| 1 through 3 | `30h` through `33h` | `30h` | 512 bytes, displayed as shift `9 def.` |
| 1 through 4 | `34h` through `3Fh` | `34h` | Recorded shift, with zero meaning 512 bytes |
| Other supported layouts | `40h` or later | `40h` | Recorded shift, with zero meaning 512 bytes |

Microsoft's [Appendix K of The MS-DOS Encyclopedia](https://msarchive.pcjs.org/mspl13/msdos/encyclopedia/appendix-k/)
lists the word at `32h` as "Alignment shift count (0 is equivalent to 9)" and
shifts each segment's sector value left by it. Microsoft KB
[Q65122](https://jeffpar.github.io/kbarchive/kb/065/Q65122/) for the Windows
SDK 3.0 and 3.1 calls it the log2 of the segment sector size, "default 9".
A shift of 9 is 512 bytes. Neither source describes a header that ends before
`32h`. For those LINK 1 through 3 headers, applying the same default is a
hiewbie decision ([H21-02](ux-deviations.md#h21-02)), not a documented rule.

The panel displays `Not recorded` for the absent target OS and `--` for
other absent fields. The numeric field inventory exposes only stored words.
Each segment has an
eight-byte table record. Its sector value and the header's alignment shift
determine its file start. The reader handles zero-encoded lengths and minimum
allocations of 64 KiB. A zero sector denotes allocation without file bytes.
The difference between the file length and a larger allocation is zero-fill.
Iterated segments hold little-endian 16-bit repeat counts and pattern lengths,
followed by the stored patterns. The checked stream has a separate read-only
expanded view. The expansion is bounded by the segment length and allocation
fields, with a 64 KiB ceiling. Truncated metadata, overlapping backed segments,
and out-of-file ranges produce diagnostics while retaining valid DOS stub
metadata and raw access.

NE addresses use a one-based segment-table ordinal and a 16-bit offset.
The shared address carrier packs them as `segment << 16 | offset`.
F5 accepts a packed dotted address such as `.10004` or a pair such as
`0001:0004`. A dotted value below 0x10000 uses the cursor's mapped segment.
An unresolved or unbacked address leaves the cursor in place. The x86-16
decoder follows near branches within that segment, including IP wraparound.
Neither this address nor a segment's permissions predict a runtime selector.
Hex titles and rows show checked packed addresses for mapped bytes.
Unmapped bytes and the explicit physical-offset view use file offsets.

F8 shows the two-column header. F4 GoHdr and Ctrl+F2 follow the exact header
and segment table bytes. F5 Entry follows the initial CS:IP. F6 SegTbl opens
the cyan segment list over the summary. It selects the segment containing
the cursor when a mapped byte exists and shows `Offset out` otherwise.
The area column shows declared segment placement. Enter follows checked
stored bytes and closes both panels. R follows the exact record. Escape
returns to the summary. F2 expands the program, application, and additional
flags. F7 lists checked imported module names and returns to the header on
Enter or Escape. F8 OldHdr opens a checked DOS stub when present. Its load,
overlay, entry, and new-header jumps follow the offsets that the stored DOS
words name, when those lie in the file, while Hex and Decode retain the NE
interpretation. F9 lists named entries with
resident or nonresident origin. Hex shows file offsets and Decode shows
packed NE addresses. Sorts and case-insensitive masks keep the selected
record when it remains visible. Enter follows a checked file-backed entry in
Decode. T shows the complete record list. `--headers`,
`--structures`, and `--disassemble --entry` share the same metadata.

An external ordinal fixup qualifies for a Decode label when one non-additive
16:16 or 16:32 source site covers the complete immediate far operand and no
other fixup touches the instruction. The label carries the module and ordinal.
Reference search and Follow cannot resolve it to file-backed code.

Enter in the segment table follows an iterated segment's packed bytes. In
Hex, F5 Entry follows the stored position when the entry offset fits both
the packed and expanded extents. The Hex row labels show the segment ordinal
and offset in the packed stream. D on the segment row opens the expanded
view with its physical provenance. The decoded coordinates do not resolve
through ordinary file-offset jumps. Use `--ne-segment N --section-page P`
for a one-based segment ordinal and a zero-based output page.

| On-disk variant | Loader record coverage |
| --- | --- |
| Win16, target OS 2 | Fixed and movable entries, skipped ordinals, constant exports, resident/nonresident names, module references, resource groups with numeric or named identifiers, and stored-segment fixups |
| OS/2, target OS 1 | Fixed and movable entries, skipped ordinals, resident/nonresident names, module references, and numeric resource records associated with the final segment-table entries, and stored-segment fixups |
| Linker 1 through 4 without a target OS, or with target OS 0 | Checked common entry, name, module, and segment fixup records. A checked `KERNEL` module reference qualifies the Windows resource layout. An ambiguous resource layout produces a diagnostic. |
| Other target OS values | Fixed header and segment metadata with an explicit unsupported loader-table note |

A movable entry includes a checked `CD 3F` marker and a segment ordinal. Name
records link the export ordinal to checked file bytes or a logical target
in an iterated segment. The
module-reference target contains the imported string's length byte and text.
An invalid module-name offset keeps its two-byte source record and ordinal.
Later entries keep their original ordinals for fixups and can still qualify
the early Windows resource layout through a checked `KERNEL` entry. A fixup
that names an unavailable module keeps its own raw record.
Windows resource offsets and lengths use the resource table's alignment shift.
OS/2 resource records use the backing span of each associated segment, with
allocation-only and iterated segments identified separately. Invalid target
addresses and identifiers never supply a jump. Table bounds failures preserve
usable segment mappings and other independently valid tables.

A stored segment marked for relocation has a two-byte count after its file
payload, followed by eight-byte records. The next declared backing region
bounds the table. The structure list keeps each fixup record and its checked
source sites separate. Additive records have one checked source site. Other
records follow segment-relative word links to `FFFFh`, with explicit overlap,
cycle, work, record-count, and backing checks. Source types cover the low
byte, 16-bit selector and offset, 16:16 and 16:32 far pointer, and 32-bit
offset. For iterated segments, source offsets and chain links refer to the
expanded view. The raw source row points to the packed stream and Shift+D
opens the precise logical source. Local segment or entry-ordinal targets
link to a stored byte or a checked logical location. External references report the module plus name or ordinal, with
no runtime target. A named import has its own exact counted-string record.
For an explicit Win16 target, the six documented floating-point OS fixup
subtypes expose their exact source sites and runtime symbol names. The
runtime supplies the destination. Unknown subtypes and nonzero reserved
words retain the raw record. A malformed chain or unavailable destination preserves the raw record. Edits
invalidate selections and never apply relocations.

A checked 16:16 or 16:32 internal fixup supplies a code destination for an
absolute CS-relative far CALL or JMP. An unchanged offset or a complete
non-additive same-segment offset fixup supplies the destination for a near
CALL or JMP. The instruction must be free of loader writes and the entire
pointer must be backed within its source segment. The
[NE slot tests](../tests/fixtures/ne_far_slot_conformance.rs) check separate
navigation to the slot and target, and F6 hits for the instruction, pointer
operand, and relocation source. [Intel CALL encodings](https://cdrdv2-public.intel.com/868140/253666-089-sdm-vol-2a.pdf#page=240) ·
[Microsoft NE relocation records](https://msarchive.pcjs.org/mspl13/msdos/encyclopedia/appendix-k/).

For Win16 modules flagged as self-loading, the reader recognizes the
ASCII `A0` marker (`3041h` as a little-endian word) at the start of the first
stored code segment. Its six far
pointer slots have exact numeric fields and structure records. BootApp,
LoadAppSeg, and ExitProc have a navigable target when one checked 16:16
internal fixup identifies code beyond the table in the same segment.
Additive records qualify with a zero stored addend. Ambiguous fixups and
kernel-supplied slots expose their stored words and raw spans. Unknown
versions and truncated tables retain their bounded record. Inspection
leaves private loader code and data untouched.

F10 SelfLd opens the nested loader panel for the checked ASCII marker.
F2 ReLoad, F5 Start, and F6 Exit follow the checked chained procedure
targets and close the panels. The shared structure list also exposes a
checked zero-addend target. Escape from the panel restores the NE summary.

Generated fixtures cover both variants and source/target navigation. A native
macOS PTY run used an independently linked Win16 fixture to exercise F6, T,
and the checked entry and module-string jumps. The inspected file remained
byte-identical. Unmeasured early layouts, other OS-specific loaders,
and private loader algorithms remain open. The paired
Windows runs matched 48,312 glyph and color cells in the header and nested
segment table, including selected rows, reopening, and Escape. A follow-up
matched 11,164 cells across the Flags, ModRef, and OldHdr inner frames.
The paired export replay matched 99,944 cells and 26 filter caret positions.
The paired iterated-segment replay matched 17,680 segment-table cells and all
eight measured raw Hex jumps at 80×25 and 100×35 on generated Win16 and OS/2
fixtures. The read-only expanded view has separate hiewbie regression coverage.
The LINK 4 replay matched 7,354 of 7,458 measured Windows panel cells and
all three F5 entry jumps. The 104 differing cells mark missing fields in
the two compact headers. The full-header panel interiors and all three
segment lists matched.
A separate LINK 3 replay reached the expected entry on all four hiewbie
fixtures. The registered original reached it with the recorded alignment
word present. On the `30h` and `32h` short headers it used a word from the
segment table and jumped to raw offsets `5h` and `6h`. Hiewbie displays
the default alignment and maps the segment to checked 512-byte sectors.
The paired run matched 7,734 of 7,856 measured glyph and color cells.

A follow-up checked 11 pairs of Windows console runs at 80×25 and 100×35.
The generated cases used linker-major values 1 through 4, nonzero program
and application flag bytes, and a checked `KERNEL` import. Both applications
showed the same two flag bytes and import name. With an alignment word
present, both reached the entry at `0001:0004` and the stored data segment at
`0002:0000`. In the four runs without that word, HIEW followed raw file
offsets `5h` or `6h` for the entry and `2h` or `4h` for the data segment.
Hiewbie's 512-byte-sector fallback reached the generated code and data at
`204h` and `400h`. On the two allocation-only probes, HIEW jumped to file
offset zero. Hiewbie kept the selected segment, the prior file position, and
the navigation history. The generated inputs and their modification times
were unchanged. The portable replay repeats all eight header boundaries,
keeps the common `0321h` flag word at its exact two-byte source, and checks
the independent entry, module-reference, imported-name, and segment-table
records. The compact layouts omit the target OS, resource count, expected
version, and additional flags instead of reading those values from padding or
the following segment descriptor. A headless edit changes one common flag
byte and one segment byte, saves the exact result, and leaves the absent-field
set and loader records unchanged. The low linker-major fixtures retain bundled
entry tables.
Period binaries with a different entry layout still require independent
qualification. [Compact header navigation measurements](evidence/hiew-8.63-windows-ne-headers.json) · [Microsoft entry table description](https://msarchive.pcjs.org/mspl13/msdos/encyclopedia/appendix-k/).

[Generated fixtures](../tests/fixtures/ne_images.rs) ·
[Native loader record replay](evidence/native-ne-loader.cast) ·
[Native segment and save replay](evidence/native-ne.cast) ·
[Paired NE Windows measurements](evidence/hiew-8.63-windows-ne-headers.json)

The linked check used Open Watcom 2.0 beta, November 27, 2026. The test
procedure `probe_entry` makes two far calls to external `probe_import` and
ends with `retf`. Build the OMF object with the assembler in 286 small-model
mode and use the same object in both linker invocations.

```text
wasm -q -fo=probe.obj probe.asm
wlink format windows option nodefaultlibs,quiet file probe.obj name probe-windows.exe export Probe.4=probe_entry resident import probe_import PROBELIB.Foreign
wlink format os2 option nodefaultlibs,quiet file probe.obj name probe-os2.exe export Probe.4=probe_entry resident import probe_import PROBELIB.Foreign
```

`wdump -f` and hiewbie displayed the `Probe` export ordinal and `PROBELIB`
module in both images. An independent byte check confirmed the entry record
at `E4h` and the module reference at `CCh`, which points to `D7h`. The entry
byte is at `FEh` in Win16 and `FAh` in OS/2. Resource coverage uses the
independent synthetic fixtures above. `wdump -f` and hiewbie independently
reported two `PROBELIB.Foreign` far-pointer fixups in each image at segment
positions `0001h` and `0006h`. The Win16 raw records are at `10Ch` and `114h`
with sources at `FFh` and `104h`. The OS/2 records are at `108h` and `110h`
with sources at `FBh` and `100h`. Both point to the counted name at `CFh` in
metadata and leave the external destination unresolved.
[Win16 header and table formats](https://msarchive.pcjs.org/mspl13/msdos/encyclopedia/appendix-k/) ·
[Win16 constant entries and relocation formats](https://www.bitsavers.org/pdf/microsoft/windows_3.1/Windows_3.1_Programmers_Reference_Volume_4_Resources_1992.pdf#page=90) ·
[OS/2 resource layout](https://www.betaarchive.com/wiki/index.php/Microsoft_KB_Archive/59916)

## Linear executables (LE and LX)

An MZ chain with a supported little-endian LE or LX header exposes the
numeric header, object and page records, and checked preferred linear
addresses. LE resolves one-based physical page numbers, including a short
last physical page. LX resolves shifted offsets with an explicit stored
length. A file-backed page may have a zero-filled virtual suffix. An
invalid page has no file mapping. A malformed page ordinal, stored extent,
or packed-page pointer retains its exact descriptor and diagnostic. Other
checked pages, entry points, and loader table records remain available.
R follows the raw descriptor even when the target is unavailable. Invalid
shared header or table geometry can still reject the newer header. Object
records identify their first backed page and retain the independent
object-table source range. A checked final page descriptor can establish an
implicit zero-filled object tail. Invalid, reserved, and unsupported final
descriptors, including packed descriptors with no checked payload span, leave
the remaining addresses unmapped and out of the zero-fill inventory.

The entry field follows a checked executable file byte or exposes its
logical location in a packed page. A resource range must fit within one
object. Contiguous stored bytes are directly navigable. A range that spans
pages can instead open a read-only logical view. Entry bundles, resident
and nonresident names, module and procedure import names, and resource
descriptors remain visible with their source ranges. A forwarder exposes
the external module ordinal and the ordinal or name offset. Damage in one
optional table is reported without removing the checked page map.

The fixup page records link each logical page to its fixup stream. A relocation
row retains the complete record and can follow a local object or entry target.
External modules and procedures remain unresolved. Source rows retain the
encoded offset and navigate when the entire slot has contiguous backing or
a checked logical location. A slot spanning a page boundary can be opened
from either fixup row, including a negative source offset on the following
page. For an internal chain in a stored page, each link shows its
exact file word and checked local target. For an EXEPACK:1, EXEPACK:2, or
OS/4 SixPack page, the link has a page-relative source and an independent
file or logical target.
R follows the packed span. D opens the logical target and Shift+D opens the
logical source. Chains share one expansion per source page and a cumulative
decoded-byte budget. Cycles, overlapping links, unsupported source types, and exceeded
budgets leave the underlying bytes and other format metadata available.
Inspection never applies a fixup or resolves an external through the loader.

In stored LE/LX pages, F6 finds complete four-byte sources of checked local
32-bit offset and self-relative fixups, including stored internal chains.
Each hit retains the original bytes and the emitting fixup record. In
x86-32, Follow and F6 use a self-relative fixup only when it covers the
entire trailing rel32 branch operand, the rest of the instruction is
untouched, and the target has executable file backing. A checked 32-bit
offset fixup can identify an absolute indirect slot even when the stored
displacement is zero. Opening the slot shows its original bytes in Hex.
Following the indirect branch requires a separate checked slot fixup.

A cross-page field with contiguous file and virtual backing can resolve
when the origin record and the following page's negative-offset record
describe the same write. Both records are inspectable. F6 shows one hit
with the origin record. Missing or conflicting pairs, overlaps, external
targets, additive writes, and packed or zero-fill destinations do not
supply checked branch targets. With partial backing, the stored fragments
still suppress overlapping instruction hits. A malformed fixup stream can
suppress instruction references while retaining independent checked
relocation hits.
[IBM LX fixup records](https://komh.github.io/os2books/os2tk45/lxref.htm).

F8 opens the two-column summary. F2 Flags reads the CPU and target OS,
byte and word order, format level, version, checksums, and module flags.
Enter or Esc returns to the summary. F6 opens the object table with page
indices, sizes, bases, and flags. Enter follows the selected object's
checked stored page. Decode starts at that page's first byte. Esc returns
to the summary. F7 Import lists the
referenced module names in import-table order. Enter or Esc closes the
list, and R follows a module's original counted name. T still exposes the
procedure names and relocation records. F9 Export lists one row per
displayed ordinal and prefers the first resident name when aliases exist.
It sorts and filters the list while retaining the selected record when visible.
Escape cancels changes to the filter. Submitting an empty filter restores the
`*` mask and the full list. Enter
follows the checked entry or opens a packed page read-only. For a uniquely
mapped named export, Decode displays the name in the row's address column.
The Hex and Decode titles identify the format and show the numeric position.
A dot marks a checked linear address at the cursor or the start of a row.
Unmapped bytes use their physical offsets. Edit and file-offset views show
physical offsets, and Base can apply a display displacement to those offsets.
R follows the original entry-table row. An entry without checked backing
preserves the position and return history when Enter cannot follow it.
An unresolved ordinal forwarder shows the observed encoded value in the address
column. Its module and procedure remain
external metadata. T includes by-name forwarders and all name records.
F8 OldHdr opens the validated DOS stub. F8 NewHdr restores the LE/LX summary,
and Esc returns to the document. Image, Entry, and NewExe in the DOS panel follow checked
file bytes without replacing the active LE/LX mapping. In x86 LE/LX Decode,
a checked DOS stub selects automatic 16-bit decoding from the MZ header up to
the LE or LX signature, including any intervening gap. Instructions end at the
signature boundary and use physical offsets throughout the prefix. From the
signature onward, Decode uses the image's 32-bit default. An explicit
instruction mode applies across the file. The
[paired Windows capture](evidence/hiew-8.63-windows-linear-headers.json)
records the header panels at 80×25 and 100×35. Use F8 then T or
`--structures` for all records. The preferred linear
addresses work with dotted Goto. `--headers` shows the exact header fields
and `--disassemble --entry` follows a checked file-backed entry. On an
iterated LE page or an EXEPACK:1, EXEPACK:2, or OS/4 SixPack LX page,
**D** opens a read-only logical view. The view separates object and page-map records,
stored bytes, and decoded page-relative offsets. Use `--le-page N` or
`--lx-page N` with a one-based image page number and optionally
`--section-page P` with a zero-based output page index. For a resource or fixup source
spanning pages, D opens the selected logical range as consecutive bytes.
The view shows page-map records beside the corresponding stored spans,
packed payloads, and zero-filled fragments. An implicit zero-filled object
tail carries the object record and offset. A range containing an invalid
or unavailable page retains its raw metadata and has no decoded view.
Use `--linear-range N --section-page P` with the zero-based structure
record number and output page index. `--linear-source-range N` prefers a
logical source when the record has both a source and a target. R continues
to follow the exact raw metadata record.

Logical reads advance one bounded chunk or one packed page at a time.
The selected range is capped at 8 MiB. Escape discards a pending read, and a
document change invalidates both unfinished and displayed results.

On the generated `cross_page_ranges` fixtures, native Apple Silicon PTY
checks of `c2387d0` opened a resource spanning three pages in both LE and LX.
They verified the first and last byte rows, the stored span at file offset
`400h`, Escape back to the selected record, and R to metadata at `260h`.
Both sessions preserved the original bytes and modification time and
restored the terminal. The regression fixture distinguishes a short stored
page and zero-fill in LE from two packed encodings in LX.

On the generated `lx_with_packed_chain` fixtures, native Apple Silicon PTY
checks at `9f8f32e` followed the second link to logical target `14h`, its
logical source word at `28h`, and the packed span at file offset `1400h`.
The terminal showed the aligned rows at `10h` and `20h` in the logical
view. Both encoding variants preserved the source bytes and modification
time and restored the terminal. The native CLI regression edits one byte
in the packed stream, saves, and confirms that reopening changes the
decoded target from `14h` to `15h` while preserving all other file bytes.

For iterated LE pages, a nonzero iterated-data map uses the file-relative
base and the unscaled 24-bit displacement from the page row. With no
map, the page number identifies the physical slot. The loader, declared
fixup extent, neighboring map entries, stored-page bounds, and trailing
metadata limit the checked input. The read-only view exposes the packed
record span and expands at most one declared page. Malformed iteration
records retain their page-table row, and packed bytes never supply a
linear address mapping for the expanded page. LE kind 4 retains its raw
descriptor. The pinned Open Watcom header names the shared kind 4 as a
range page but provides no LE count or extent layout. IBM LX revision 10
uses the same name without defining a range record, while the later OS/2
Toolkit LX specification marks kind 4 unused. These sources establish a
safe format boundary, not a decodable baseline: LE kind 4 and LX kind 4
retain distinct diagnostics and neither acquires a file or logical target.
LX kind 5 identifies EXEPACK2. LE kind 5 remains a separately diagnosed raw
descriptor because no reviewed LE source defines its payload. The DOS/32A SUNSYS
compressor converts LE or LX into a separate LC executable format.
On the measured LE fixtures, HIEW followed the same physical bytes for kind 4, invalid,
zero-filled, and other kinds. The LX range and EXEPACK:2 probes likewise
showed the original physical bytes. Those jumps establish the reference
display on these fixtures. Hiewbie uses checked mappings and exposes the
verified packed LX pages through the read-only logical view.

OS/4 LX kind 8 uses SixPack. The shifted page displacement is relative to
the iterated-data map. A zero map field uses the preload data base. The
decoder reads the adaptive Huffman stream from little-endian 32-bit words,
uses a bounded history for matches, and stops at the stream terminator. It
zero-fills the remainder of the declared page. The stored extent and the
object's logical range stay separate. Oversized, truncated, and malformed
streams retain the available raw records. A format reader that only supports
IBM's baseline page kinds can treat kind 8 as an extension.

The [lxLite page mapping](https://github.com/bitwiseworks/lxlite/blob/6bd7943113a58567da7b10447030067ca797cb35/src/os2exe.pas#L1063-L1088)
and [OS/4 bitstream implementation](https://github.com/bitwiseworks/lxlite/blob/6bd7943113a58567da7b10447030067ca797cb35/src/pack2.pas#L738-L795)
document the consumed format. Fixtures use an independent [Gage SixPack encoder](https://github.com/70MM13/Step5Archive/blob/228a402b89742c677e4fd86280c6841edc805095/resources/sixpack/sixpack.c)
with the OS/4 distance classes. Its generated bitstream is zero-padded and
serialized as little-endian 32-bit words. The Rust decoder is original and
neither reference program is shipped.

The [registered Windows replay](evidence/hiew-8.63-windows-le-iterated.json)
records the physical bytes HIEW displayed at the entry and first object in
two modified Open Watcom-linked LE fixtures. The logical view in hiewbie
is an additional inspection action. EntDDB leaves the summary visible in
the measured ordinary, synthetic, and Open Watcom-linked VxD cases. On the
linked VxD fixture, the original's Export list exposes the device
descriptor as ordinal 1. Hiewbie's structure records also verify the
exported target and the control procedure's separate fixup.

[Source revisions and the intentional raw-only boundary](references-and-reuse.md)
are recorded separately.
[IBM LX revision 8](https://archive.decromancer.ca/bitsavers.org/pdf/ibm/pc/os2/OS2_OMF_and_LX_Object_Formats_Revision_8_199406.pdf#page=74).
[IBM LX revision 10](https://openwatcom.org/ftp/devel/docs/lxomf.pdf#page=75).
[EXEPACK2 format by Wynn and Wu](https://cis-linux1.temple.edu/~jiewu/research/publications/Publication_files/The%20Effect%20of%20Compression%20on%20Performance%20in%20a%20Demand%20Paging%20System.pdf#page=9).
[Open Watcom LE page mapping](https://github.com/open-watcom/open-watcom-v2/blob/master/bld/exedump/c/os2exe.c).
[DOS/32A source release notes](https://github.com/amindlost/dos32a/blob/main/readme.txt).

## NetWare/x86 NLM, LAN, and DSK

The version 4 reader uses the complete NetWare/x86 signature and the
on-disk module type. Type 0 identifies a generic NLM, 1 identifies LAN and 2
identifies DSK. `--capabilities` lists each type under `format.netware`.
Files can have any filename. The fixed header and required
description, stack size and name fields are bounded before following code,
initialized data or custom bytes. Empty payloads and uninitialized data have
metadata records with no file destination. Overlapping and out-of-file
payloads fail parsing and leave raw bytes available.

Entry, exit and check-unload offsets are relative to the start of the code
payload. The decoder and dotted Goto use this code-relative address domain,
shown as `CO` in the CLI. Near branches follow the relative operands stored
in the file. The native Hex view displays separate relative offsets for code
and initialized data. Physical Goto remains available for both.

The bounded autoload, public, debug, import, and local fixup tables use
independent ranges. Symbols and imports keep their exact raw record spans.
Backed code and data symbols have checked file targets. An external name
has no local destination, even when its four-byte patch sites are backed.
A local fixup has a separate row for its backed patch site and, when the
stored value identifies an in-file byte, a row that follows that destination.
An invalid optional table is reported while independent tables and raw bytes
remain available. Inspection does not load modules, claim device privileges,
resolve external addresses, or apply fixups.

F8 opens the header. F2 shows flags, F4 follows Unload, F5 follows Entry,
F6 follows Exit, and F7 browses autoload libraries. Ctrl+F2, Ctrl+F9 and
Ctrl+F10 follow Custom, Code, and Data respectively. H opens numeric fields
and T opens shared structure records. Enter follows a checked target and
R follows its source record. The symbol views and CLI `--symbols`,
`--imports`, and `--exports` use the same validated names and targets.
The [generated fixtures](../tests/fixtures/netware_images.rs) and
[NetWare tests](../crates/hiewbie-core/src/formats/netware_tests.rs) cover
these tables, mutations and navigation. The [native replay](evidence/native-netware.cast)
covers the basic navigation and byte save.

F3 Edit opens HIEW's NetWare header list of the 23 fixed fields, and F9
Update stages it. F3 in the H field list opens the reviewed prompt of one
checked NetWare numeric field. Fixed-header and present optional-version
fields use their exact one-, two-, four-, or
eight-byte backing and little-endian order. Preview and confirmation stage one
ordinary overwrite, refresh the summary and procedure targets, and remain
reversible with Undo and Redo. Absent or clipped optional metadata is not
invented. Truncated records, unsupported versions, and the opaque packed marker
remain raw. The same generated NLM, LAN, and DSK controls back the
[licensed HIEW comparison](evidence/hiew-8.63-windows-header-editing.json).

After the variable header, the reader checks up to 32 adjacent version,
copyright, extended, and vendor records. The first declared payload or
counted loader table bounds the header area. An unknown marker stops
inspection. A malformed record retains the checked marker span and a
diagnostic while other tables remain available. Offset and count words
in the extended and vendor records are visible as metadata.

The `MeSsAgEs` SHARELIB descriptors provide file-absolute starts, byte
lengths for code and initialized data, and entry counts for fixups,
imports, publics, and debug symbols. The structure list follows each
checked extent separately. The shared initialization and exit offsets
are relative to shared code. Local fixups expose both the stored record
and its affected bytes, with a separate target row when its stored
offset identifies a backed destination. External references expose the
stored name and backed sites. Shared symbols use file offsets, and F5
continues to follow the host entry.

Open Watcom appends the full subordinate file. In the 8 KiB preceding
the first checked shared payload, a single matching embedded fixed
header can be opened as its own record. GNU `nlmconv` can omit the
subordinate header when copying its payload. The same checked descriptors
work in both layouts. Invalid extents, conflicting headers, overlapping
ranges, and unsupported embedded versions withhold the affected
destinations. An in-file shared payload that overlaps another extent still
bounds loader tables. A table cannot start in or cross the rejected payload
range. Independent checked records stay available. Packed payloads and the
remaining vendor payload layouts stay outside this inspection. The observed
packed version-4 container stores `84h` in the fixed version word while its
ordinary payload offsets describe the expanded image past the stored file.
Hiewbie identifies that exact marker, reports the payload as opaque, and keeps
raw access instead of treating compressed bytes as code or loader tables. Other
undocumented version values retain the generic unsupported-version diagnostic.
[Novell NDK on NLMPACK](https://www.novell.com/documentation/developer/clib/pdfdoc/ndev_enu/ndev_enu.pdf#page=93) ·
[Public packed NLM observation](https://github.com/NCommander/dos_rpl_boot/blob/3769d98a6869cc0313d896c0211e7bb5345e3116/nw312_patch/odi33g/server/33spec/41x/nbi.nlm) ·
[Open Watcom SHARELIB writer](https://github.com/open-watcom/open-watcom-v2/blob/1092722bef724c5c55169e6bce55f18409c4eca7/bld/wl/c/loadnov.c#L319-L358) ·
[GNU nlmconv SHARELIB writer](https://gnu.googlesource.com/binutils-gdb/+/0fda6bd286fe931a998c4d5322ad12a4ed610f87/binutils/nlmconv.c).

F8 shows the optional Version row directly below Thread name when the
whole version marker falls inside the first `C2h` bytes. The display
zero-fills numeric bytes outside that prefix, uses the observed revision
character, and shows day zero. H and `--headers` retain the actual numeric
revision and date. T and `--structures` show the auxiliary records with
checked source spans.
The linked Open Watcom NLM, LAN, and DSK fixtures independently confirm those
three type values, exact entry and exit offsets, and a code-to-data fixup.
The registered Windows replay matches all measured Entry and Exit jumps.
The version marker at `C1h` falls outside the summary's visible prefix.
The native PTY checks save one byte in each linked data range and verify
the rest of the file byte for byte.

F6 searches for a backed host code offset in version 4 NLM, LAN, and DSK
modules. It lists unchanged near branches and individual local fixups
whose stored four-byte section offset resolves to that code byte. The
fixup site can be in code or initialized data. A hit opens the stored
bytes in Hex. The result gives separate file offsets for the stored word
and its loader record. Instruction and byte stepping use the same
fixup inventory. Follow and F6 reject a stored branch when any checked
loader write overlaps it. Incomplete host fixup or import tables leave
affected targets unavailable. Overlapping writes with a known extent
leave disjoint references available and mark the results incomplete.
F6 on backed host data or either backed SHARELIB payload queries the
physical file offset. It finds local section-base fixups in the same
module and opens the stored four-byte sites in Hex. The result list keeps
the source word, loader record, and file destination distinct. File-offset
queries read the checked fixup index in both stepping modes. The loader's
runtime base and external import targets remain unresolved. Overlapping
or partially backed writes withhold the affected sites. An incomplete
fixup or import table withholds that module's local targets and preserves
the other module's valid records. Malformed structures remain available
through their checked raw records.
[GNU i386 NLM layout](https://gnu.googlesource.com/binutils-gdb/+/37f7f684de0e53c8add5ff43d73082bf98985321/bfd/nlm32-i386.c#82).

Open Watcom linked one near call, one code immediate, and one data word
to host code offset `0Fh` in each of NLM, LAN, and DSK. WDump and the
stored headers give code at `15Dh`, initialized data at `16Dh`, and the
local fixup table at `171h`. The two four-byte sites at `163h` and
`16Dh` retain the value `0Fh` and have respective records at `175h`
and `171h`. Registered HIEW 8.63 at 100×30 followed the near call at
`15Dh` with F6 and reported no additional target on Ctrl+F6. Hiewbie
also offers the two local fixups. Generated regression cases exercise a
loader-written branch operand, conflicts, truncation, cancellation, and
changes to the stored word followed by Undo.
[Generated fixtures](../tests/fixtures/netware_images.rs) ·
[Reference regressions](../crates/hiewbie-core/src/formats/netware_tests.rs).

Changing only the fixed version word on linked examples produced
raw views in registered HIEW for NLM versions 0, 2, 3, and 5, and for LAN
and DSK version 3. The version 4 control opened the summary and followed
the code entry. A linked `SHARELIB` host used the same reference header and
entry workflow. On a regenerated host, WDump and `--structures` agree on
shared code at `2D6h+Ah`, initialized data at `2E0h+4`, and the fixup record
at `2E4h+4`. The embedded module starts at `173h`. Hiewbie follows the
fixup site at `2D7h` and its checked destination at `2E0h`.
In Windows x64 at 80×25 and 100×30, registered HIEW 8.63 reported
`Target not found` after F6 from `2E0h`. Hiewbie opened the stored word at
`2D7h`, identified its loader record at `2E4h`, and returned to `2E0h`
with Backspace. The packaged Chromium fixture verifies both shared code
and data targets, exact stored bytes, and Return to the reference list.
The macOS PTY replay kept the linked file and its modification time intact.
The headless replay identified the same four-byte source, loader record,
and file target.
The portable [SHARELIB replay](../tests/fixtures/netware_shared_conformance.rs)
checks both embedded and headerless layouts, bytewise and aligned requests,
unresolved external writes, raw record access, Find and Repeat, cancellation,
and invalidation after edits and Undo.
[Windows NetWare observations](evidence/hiew-8.63-windows-netware-headers.json)

## TE and TE64

### Header layout and machine interpretation

TE uses the UEFI PI 40-byte header beginning with `VZ`. Its `ImageBase` field is
64 bits for every machine. There is no second invented TE64 header layout.
Hiewbie uses TE and TE64 as machine-width labels according to the following
mapping. This interpretation comes from primary format specifications; the
official HIEW format list alone does not establish the details of HIEW's labels.

| On-disk machine | Family | Width/label | Initial decoder interpretation |
| --- | --- | --- | --- |
| `0x014C` | x86 | 32 / TE | x86-32 |
| `0x8664` | x86-64 | 64 / TE64 | x86-64 |
| `0x01C0` | ARM | 32 / TE | ARM, with the entry state bit respected |
| `0x01C2` | UEFI ARMTHUMB_MIXED | 32 / TE | ARM or Thumb from the entry low bit |
| `0x01C4` | ARMNT / Thumb-2 | 32 / TE | Thumb |
| `0xAA64` | AArch64 | 64 / TE64 | AArch64 |
| Other values | Preserved numeric machine | Unknown width | No host-derived decoder; explicit override remains available |

The title shows these labels before the address. Registered HIEW 8.63
recognizes only the i386 machine and labels it `TE`. It shows no label for the
x86-64, ARM, AArch64, and unknown-machine files of the
[paired header replay](evidence/hiew-8.63-windows-header-workflows.json) and
reads their `VZ` header as DOS MZ fields. `TE64` and `TE?` are therefore
hiewbie's own labels, not reference behavior.

UEFI assigns `0x01C2` to a mixed ARM/Thumb image. Its relocation instruction
type is independent of the entry's execution state. The original entry RVA and
machine field remain unchanged in metadata. Entry navigation removes the ARM
state bit only when translating that entry to instruction bytes; arbitrary VA
navigation does not silently clear address bits.

### Stripped-header addressing

Let `bias = StrippedSize - 40`. A retained section's original raw pointer becomes
`TE file offset = PointerToRawData - bias`; its linked address stays
`VA = ImageBase + original RVA`. The retained header begins at
`ImageBase + bias`. Subtracting bias again from the section VA would be wrong.
HIEW 8.63 instead maps the header at `ImageBase` while applying the bias to the
sections, so the two editors show different addresses for the header bytes
and the same addresses for section bytes.

The retained header prefix extends to `BaseOfCode - bias`, including padding.
That range must contain the complete TE and section headers and fit the file.
Explicit sections take precedence over the prefix's padding mappings: their
virtual extents and full raw-file spans are excluded from those mappings. This
allows data before code without duplicate translations and prevents section
zero-fill or raw padding from acquiring invented header backing. The EDK2 loader
has stricter acceptance rules for sections before code; successful metadata
inspection is not a claim that a particular firmware loader accepts the image.

For the generated fixture, `StrippedSize = 0x120`, `bias = 0xF8`, and
`ImageBase = 0x400000`:

| Location | Original value | TE file position | VA |
| --- | --- | --- | --- |
| TE header | Replaces the stripped prefix | `0` | `0x4000F8` |
| Retained header padding | Offset within the new header prefix | `0x400` | `0x4004F8` |
| `.text` section | RVA/raw pointer `0x1000` | `0xF08` | `0x401000` |
| Entry | RVA `0x1010` | `0xF18` | `0x401010` |
| Relocation target | RVA `0x1020` | `0xF28` | `0x401020` |

`StrippedSize == 40` is accepted as zero bias when the remaining layout is valid.
Smaller values, truncated header/table ranges, raw-pointer underflow, and address
overflow fail before navigation or mutation. Empty sections do not subtract a
bias from a nonexistent raw pointer. RVA targets use the validated image mappings;
matching section/file alignment does not justify treating every RVA as a file
offset. A complete target span must fit one unique file-backed mapping, including
any conflicting mapping in the middle of the span.

### Relocation and debug metadata

The two TE data directories retain their original PE RVAs and sizes. A relocation
RVA that is nonzero with size zero denotes a position-independent image. It
produces a PIC note without reading a target, including when that RVA is smaller
than the stripped bias. Both fields zero mean no relocation table. A nonzero
size with zero RVA is invalid.

Relocation blocks and their original type/offset words have exact record ranges.
The reader recognizes ABSOLUTE padding, HIGH, LOW, HIGHLOW, HIGHADJ, ARM_MOV32,
THUMB_MOV32, and DIR64. HIGHADJ consumes two words as one four-byte record with
a two-byte target. Its second word is adjustment data, not another relocation.
ARM/Thumb MOV32 targets span the eight-byte MOVW/MOVT pair. Numeric relocation
types shared by other machines are not assigned ARM semantics. Unsupported
types remain visible without a fabricated target width. No fixup is evaluated
or applied.

Debug directory records expose their timestamps, versions, type, data size, RVA,
and original raw pointer. A raw pointer subtracts the stripped bias. Data whose
RVA is zero can remain a checked raw-file overlay outside section mappings. When
both a mapped RVA and raw pointer are present, their complete ranges must agree.
RSDS and NB10 CodeView fixed headers expose signature, age, and GUID words or
offset/timestamp fields. PDB filenames and remaining payload bytes stay raw;
external PDBs are not opened. Other debug types and unrecognized CodeView
signatures are explicit unsupported payloads with raw records available. TE
symbol/import/export reconstruction remains outside this reader.

## Mach-O32, Mach-O64, and universal members

The selected thin image's metadata is interpreted in its declared data byte
order and width. AArch64 instruction fetches remain little-endian in either
container data order, independently of the format records.
Fat32/fat64 descriptors retain explicit member selection and global file ranges;
the host CPU does not choose a different member or thread-state layout.
After validating the entire directory, automatic selection uses the first
inspectable thin member in directory order. Coverage notes identify malformed
or unsupported members skipped before the selection, within the inspection
note limit. Explicit selection reports the requested member's error and keeps
the current selection and navigation history. All selection attempts share one
inspection budget, and read failures or exhausted limits stop inspection.

| Group | Common fields and raw limits |
| --- | --- |
| Thin header | `Magic`, `CpuType`, `CpuSubtype`, `FileType`, `CommandCount`, `CommandBytes`, `Flags`, and Mach-O64's `Reserved`. Magic chooses width and byte order, and the reserved word is displayed as a stored value. |
| Universal header and member descriptors | `Magic`, `SliceCount`, `CpuType`, `CpuSubtype`, `Offset`, `Size`, and the validated `Alignment` exponent. Fat64's `Reserved` word is displayed as a raw numeric field. Nested fat members are unsupported. |
| Load commands | `Type` and `Size` for every bounded command. Command-specific interpretation is listed below. |
| Segments | `Name`, `VirtualAddress`, `MemorySize`, `FileOffset`, `FileSize`, `MaxProtection`, `InitialProtection`, `SectionCount`, `Flags`. |
| Sections | `Name`, `SegmentName`, `Address`, `Size`, `FileOffset`, `Alignment`, `RelocationOffset`, `RelocationCount`, `Flags`, `Reserved1`, `Reserved2`, and Mach-O64's `Reserved3`. Reserved values retain their stored bytes when section-specific interpretation is unavailable. |

The Fields list and paged `--headers` output show container and member offsets
in the complete file. `Fat.Magic` points to the container header, while
`MachO.Magic` and `MachO.Reserved` point inside the selected member.
The universal directory has its own field allowance. Wrapping a thin image
that fills its structure record budget preserves the member fields and adds the
container fields at their original offsets.
The member's numeric field budget keeps the full headers of all retained
commands, segments, and sections. Auxiliary relocation and thread fields have
their own bounded allowances. Inline previews are processed afterward with
independent field and read limits. A capped preview keeps the raw command
available.
The name fields follow the numeric rows. Each name shows all 16 stored bytes
in file order, including NULs and any bytes that follow them. Enter follows
the start of that exact span, even when the section has no valid data target.
[Apple Mach-O header layouts](https://github.com/apple-oss-distributions/xnu/blob/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/EXTERNAL_HEADERS/mach-o/loader.h)
and [universal header layouts](https://github.com/apple-oss-distributions/xnu/blob/main/EXTERNAL_HEADERS/mach-o/fat.h).

| Structure | Implemented inspection | Explicit limits |
| --- | --- | --- |
| Every load command | Original type, size, and complete bounded raw command range | Unknown commands remain unsupported, including commands marked required by dyld; inspection does not establish loadability |
| `LC_SEGMENT`, `LC_SEGMENT_64` | Segment fields, protection, flags, full section headers, known section types and instruction flags | Invalid segment extents retain the raw command and its numeric and name fields. Checked mappings disjoint from the invalid claims remain available. |
| `SG_HIGHVM` | Zero-fill prefix and file-backed suffix | The prefix has no file target |
| `MH_OBJECT` sections | Section-specific file/VA mappings and relocation value locations | Compact object sections need not share the aggregate segment displacement |
| `LC_MAIN` | `EntryOffset` and `StackSize` fields and a checked entry within the stored `__TEXT` bytes | Nonzero `__TEXT` file offsets, ambiguous mappings, and unavailable entries retain raw command bytes and an explanation. |
| `LC_UNIXTHREAD` | Supported PC state selects the entry when `LC_MAIN` is absent | Unknown flavors and malformed state tables retain raw command bytes. Duplicate declarations leave the process entry unavailable. |
| `LC_THREAD` | Supported PC/state fields and checked PC target for thread context | A malformed state table retains the raw command and preserves independent records and mappings. |
| `LC_SYMTAB` | Descriptor and checked table ranges, referenced nlist metadata | Wrong-size and duplicate descriptors retain raw command bytes. Malformed table ranges remain a local diagnostic. Other image mappings remain available. |
| `LC_DYSYMTAB` | Descriptor fields, six checked raw table ranges, decoded 32/64-bit module rows, table-of-contents links, external-reference words, and external and local relocation words. Module rows expose the checked name, symbol/reference/relocation ranges, init/term fields, and Objective-C metadata. Symbols exposes indirect indices and checked slot/stub targets. | Wrong-size and duplicate declarations retain raw command bytes. Invalid semantic links retain their exact entry and diagnostic without suppressing independent links. Dynamic relocation bases require loader state. |
| `LC_DYLD_INFO(_ONLY)`, `LC_DYLD_EXPORTS_TRIE`, `LC_DYLD_CHAINED_FIXUPS` | Exact offset/length fields and target payload ranges. Symbols lazily reads supported dyld records | A malformed payload descriptor keeps its raw command and field bytes. Unsupported pointer encodings and runtime values remain unavailable |
| Firmware `__TEXT,__chain_starts` | The section descriptor retains the raw table. Symbols exposes the format/count header, checked start offsets, and exact stored rebase words. `Reserved1` selects the file or virtual offset domain relative to `__TEXT`. | Supports formats 5, 6, and 7. A virtual chain stays within its segment. Unsupported or malformed chains retain raw bytes and withhold affected reference results. |
| `LC_CODE_SIGNATURE` | Stored file offset and size, checked signature blob, and contiguous declared code coverage when a supported CodeDirectory supplies it | Cryptographic validity is unavailable. Invalid or duplicate declarations retain a diagnostic. |
| `LC_RPATH`, `LC_LOAD_DYLINKER`, `LC_ID_DYLINKER`, `LC_DYLD_ENVIRONMENT`, `LC_SUB_FRAMEWORK`, `LC_SUB_UMBRELLA`, `LC_SUB_CLIENT`, `LC_SUB_LIBRARY` | Command-relative string offset and exact NUL-terminated string span | Values are displayed as stored metadata. The inspector does not expand paths, open libraries, or apply environment settings. |
| `LC_LOAD_DYLIB`, `LC_ID_DYLIB`, `LC_LOAD_WEAK_DYLIB`, `LC_LAZY_LOAD_DYLIB`, `LC_REEXPORT_DYLIB`, `LC_LOAD_UPWARD_DYLIB` | String offset, timestamp, current and compatibility versions, and the exact install-name span. Alternate dylib-use descriptors expose the marker and flags. | The name and flags describe the stored dependency. Resolution and binding are separate. |
| `LC_UUID`, `LC_SOURCE_VERSION`, `LC_VERSION_MIN_*` | Exact raw UUID, packed source version, and minimum OS and SDK values | UUID byte order is independent of the command's integer order. |
| `LC_BUILD_VERSION` | Platform, minimum OS, SDK, and tool count, with a checked tool array. The first 16 entries expose numeric tool and version fields. | Unknown identifiers retain their numeric values. The complete checked tool span remains followable when the preview is capped. With no tools the target is the fixed metadata payload. |
| `LC_DATA_IN_CODE` | Table offset and byte count. Each entry shows its stored offset, length, kind, exact metadata bytes, and checked inline data range. | Entries with unknown kinds, invalid backing, or overlapping claims remain available as raw records. Duplicate commands and exhausted budgets leave the reference inventory incomplete. |
| `LC_NOTE`, `LC_SYMSEG`, `LC_TWOLEVEL_HINTS`, `LC_SEGMENT_SPLIT_INFO`, `LC_ENCRYPTION_INFO(_64)`, `LC_FUNCTION_STARTS`, `LC_DYLIB_CODE_SIGN_DRS`, `LC_LINKER_OPTIMIZATION_HINT` | Stored descriptor fields and checked raw file payload spans | Payload interpretation is unsupported. `LC_FILESET_ENTRY` retains raw command bytes, and the range inventory is marked incomplete. |

The signature and raw payload descriptors expose their stored file offsets and
sizes in Fields and `--headers`. `LC_TWOLEVEL_HINTS` shows the stored `HintCount` and
uses four bytes per hint for its target range. `LC_NOTE` uses 64-bit offset and
size fields in either image width and retains all 16 owner bytes. The encryption
descriptors also expose `EncryptionId` and the 64-bit command's `Padding` word.
A readable descriptor remains browsable when its declared target is unavailable.
Offsets in the descriptor values are relative to the selected member. Field
locations and checked target spans use global file offsets.

For legacy ARM64e, Symbols lists the ordinary `LC_DYLD_INFO_ONLY` bind
table and the checked stored format 1 slots it names. Use the record
action to follow the exact opcode or slot bytes. F6 can find the stored
rebase of a preferred local address, including an authenticated rebase.
An unresolved import exposes its backed slot when available. External
runtime destinations remain unavailable. In fat64 the selected member
determines both the mapping and the file-global record positions.
[Supported layouts and limits](adr/0005-symbol-navigation.md#mach-o32-mach-o64-and-universal-members).

Symbols shows format 1 chained import names from a complete, bounded zlib
stream. The pool row opens the stored compressed bytes. The import row
opens its table record or backed slot, using the decoded name only as a
label. A bad stream or name index leaves those records and independent
rebases available. The pinned Apple dyld rejects this marker in loader
validation. [Compressed names policy](adr/0005-symbol-navigation.md#mach-o32-mach-o64-and-universal-members).

Each fixed-width chained import record retains its original index and
physical extent when a library ordinal is invalid or reserved bits are
nonzero. Symbols shows the raw record and the checked bind slot separately
with a diagnostic. The stored slot still claims an import for reference
analysis. A different import and a local rebase in the same chain remain
available. The shared replay checks import formats 1, 2, and 3, including
Follow and F6 for the local rebase and raw slot access for the invalid import.
[Fixture and replay](../tests/fixtures/macho_dyld_conformance.rs) ·
[Pinned import layouts](https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/include/mach-o/fixup-chains.h#L275-L304).

Each nonempty dynamic symbol table has a row for its checked physical extent.
Enter follows the whole table's start, and R follows its exact eight-byte
offset/count descriptor. The Fields list also retains `LocalSymbolIndex` and
`LocalSymbolCount`, `ExternalSymbolIndex` and `ExternalSymbolCount`, and
`UndefinedSymbolIndex` and `UndefinedSymbolCount`. These index groups
describe entries in `LC_SYMTAB`.

| Raw table row | Stored descriptor fields | Entry size in bytes |
| --- | --- | --- |
| `Dysymtab.TableOfContents` | `TocOffset`, `TocCount` | 8 |
| `Dysymtab.Modules` | `ModuleOffset`, `ModuleCount` | 52 in Mach-O32, 56 in Mach-O64 |
| `Dysymtab.ExternalReferences` | `ExternalReferenceOffset`, `ExternalReferenceCount` | 4 |
| `Dysymtab.IndirectSymbols` | `IndirectSymbolOffset`, `IndirectSymbolCount` | 4 |
| `Dysymtab.ExternalRelocations` | `ExternalRelocationOffset`, `ExternalRelocationCount` | 8 |
| `Dysymtab.LocalRelocations` | `LocalRelocationOffset`, `LocalRelocationCount` | 8 |

A checked module row is named `Dysymtab.Module[n]`. Its record covers the
complete 52- or 56-byte stored layout and its primary target is the bounded
module name in `LC_SYMTAB`. Separate child rows expose the exact two-word
descriptors and checked spans for external definitions, external references,
local symbols, and external relocations. `InitTerm` preserves both packed
indices and counts. `ObjcModuleInfo` follows the complete uniquely file-backed
virtual span; an absent or ambiguous mapping remains explicit.

Each `Dysymtab.Toc[n]` contributes separate symbol and module rows, so one bad
index cannot hide the other destination. Each
`Dysymtab.ExternalReference[n].Symbol` decodes the byte-order-dependent 24-bit
symbol index and 8-bit flags and follows the exact nlist record. A missing or
damaged `LC_SYMTAB`, invalid name, out-of-range index, or unavailable companion
table keeps the stored entry with an unsupported destination and local
diagnostic. Overlapping semantic tables are not decoded, but their raw rows and
independent nonoverlapping tables remain available.

A span over the Mach-O headers or past the selected member's end
keeps its descriptor and an explanation. Other tables and load mappings
remain available. The file range view can export the stored bytes without
giving them virtual addresses. Whole-table rows remain available when the
per-relocation record budget prevents decoding individual entries, subject
to the overall structure record limit. The command carries an omission note
if that limit is reached, and semantic entry decoding reports its own completed
count. All entry and destination ranges use complete-file offsets in a selected
fat member, including sparse fat64 members above 4 GiB.
[Apple dynamic symbol table layout](https://raw.githubusercontent.com/apple-oss-distributions/xnu/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/EXTERNAL_HEADERS/mach-o/loader.h#L863).

Linked data-in-code offsets are relative to the virtual address of the
selected member's Mach-O header. Object-file entries use the sections'
virtual addresses. Each range must lie within one stored instruction section
and map unambiguously to the same bytes in both directions. The row can open
the data in Hex or follow the table entry itself. The Decode and F6 boundaries
follow the verified data ranges. Raw interpretation can decode the same bytes
directly. A malformed entry leaves independent verified ranges available.
[Apple load-command layout](https://github.com/apple-oss-distributions/xnu/blob/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/EXTERNAL_HEADERS/mach-o/loader.h)
and [LLVM link-time offsets](https://github.com/llvm/llvm-project/blob/llvmorg-22.1.8/lld/MachO/SyntheticSections.cpp#L1011-L1024).

A bounded segment command with a short descriptor, conflicting width, or invalid
file or virtual extent remains inspectable. Fields link to complete stored bytes
within the command. Later commands still use their declared boundaries. The
range map and reference scan mark coverage incomplete. A checked mapping is
withheld if it overlaps a complete file or virtual claim from the damaged
descriptor, including through other overlapping mappings. An independent
mapping and its physical records remain available. A damaged descriptor that
can name `__TEXT` prevents `LC_MAIN` from selecting another `__TEXT`.
Entry and thread targets require a unique mapping in both directions. The
declared thread PC remains visible. The separate symbol and loader parser can
report unavailable metadata for a damaged segment table.

A bounded `MH_OBJECT` section table whose count disagrees with its command
size remains available as a raw record. Later commands can still expose
checked physical ranges. Global section ordinals past that table remain
unavailable. The damaged command provides no inferred virtual mappings.
An individual malformed section keeps its descriptor and ordinal. File bytes
inside the Mach-O headers or load commands cannot become a section payload
or a symbol target. When a damaged section's declared virtual range overlaps
a checked mapping, the mapping is omitted and the checked physical records
remain available. Symbol inspection still requires a valid section table
and geometry.

Inline strings are checked within their own load command, including the NUL
terminator, with a 1,024-byte per-string limit and an 80-character preview.
Optional metadata uses up to 128 KiB of the remaining format read budget.
A bad offset, missing terminator, or inconsistent tool count leaves the raw
command available. Later commands and the file range map still show their
independently checked results. A malformed inline field does not imply an
unknown external file span.
[Apple's load-command layouts](https://github.com/apple-oss-distributions/xnu/blob/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/EXTERNAL_HEADERS/mach-o/loader.h) ·
[LLDB's dylib-use format notes](https://llvm.googlesource.com/llvm-project/lldb/+/280899423e23d49bcd7161d194797b74db8c0c76%5E%21/).

A linked section with invalid geometry keeps its original ordinal and
numeric fields. Use **R** to open the descriptor bytes. It supplies neither
a section target nor a patch destination for relocations in that section.
A scattered relocation cannot use its invalid extent to choose a reference
target. The file inventory reports that classification is incomplete.
When a linked segment's section count disagrees with its bounded command
size, the section payload stays raw. A command without section payload
exposes the raw count field instead. The segment map and independently
bounded commands remain available. Sections before the damaged table keep
their image-wide ordinals. Later sections are labeled by command and row.
References that require an unavailable ordinal keep their raw metadata,
and scattered references within an uninspected segment have no inferred
target. Relocatable objects still require a consistent section table.
An invalid command boundary still rejects interpretation.
[Apple Mach-O segment and section layouts](https://raw.githubusercontent.com/apple-oss-distributions/xnu/main/EXTERNAL_HEADERS/mach-o/loader.h)

Supported thread states use fixed counts of 32-bit words, including for 64-bit
machines: x86 state32 flavor 1/count 16, x86 state64 flavor 4/count 42, ARM
state32 flavor 1 or 9/count 17, ARM64 state64 flavor 6/count 68, PowerPC state32
flavor 1/count 40 and state64 flavor 5/count 76, whose program counter is SRR0,
and SPARC registers flavor 1/count 19. ARM CPSR's state bit supplies the entry
ARM/Thumb hint. Duplicate supported PC states and malformed flavor/count spans
leave the command's raw bytes and its diagnostic.
A declared `LC_MAIN` takes precedence even when its entry is unavailable.
A valid thread-state record remains independently navigable. A truncated
load-command envelope still prevents locating later commands.
The raw thread PC is a register value, separate from CPSR state. Misaligned
ARM/Thumb thread PCs retain their raw metadata but cannot be followed; they are
not silently normalized like the tagged ELF/PE/TE entry pointers.

Section relocation inspection retains the original eight-byte words, plain
endianness-dependent bitfields, 32-bit scattered `r_value`, type names, stored
values, and reference provenance. Supported families include generic x86,
x86-64, ARM, and ARM64. Generic/ARM PAIR relationships, ARM HALF's repurposed
length bits, x86-64/ARM64 SUBTRACTOR plus UNSIGNED pairs, and signed ARM64 ADDEND
plus BRANCH26/PAGE21/PAGEOFF12 pairs are described. PAIR and ADDEND payloads do
not acquire independent patch addresses. Orphan or malformed pairs and unknown
types remain explicitly unsupported records without inferred patch targets.

Relocation references distinguish absolute values, section ordinals, nlist
indices, and scattered values. A reference target can be the section header or
the exact nlist record; it is never presented as a resolved external address.
Invalid or unavailable references can produce local unsupported reference rows
while preserving the useful record and mappings. Referenced names are read in a
bounded prefix and may be explicitly abbreviated. Dyld export tries, bindings,
rebases, chained fixups, indirect/stub resolution, relocation application, and
runtime symbol resolution remain separate work.

Malformed section and `LC_DYSYMTAB` relocation tables leave the checked
descriptors, section data, and other tables available. The details report
which table failed. An invalid patch location keeps its raw relocation words
and leaves neighboring relocations available. A table omitted because of a
read, field, or record limit is reported on its descriptor.

## Bounds, failures, and verification

The common format request enforces these independent limits:

| Resource | Limit |
| --- | ---: |
| Cumulative bytes requested, including repeated reads | 1 MiB |
| Table entries per applicable bounded traversal | 4,096 |
| Retained load regions across the image | 4,096 |
| Retained numeric header fields | 32,768 by default, 41,014 for PE, up to 73,751 for ELF, up to 82,450 per thin Mach-O including up to 32,768 inline preview fields, plus up to 386 universal directory fields |
| Retained Mach-O name and owner fields | 12,288. At most one per command and two per section |
| Retained structure records across all kinds | 4,096 |
| Inspection notes | 256 |
| Each structure name, detail, or note | 1,024 UTF-8 bytes |
| Universal Mach-O descriptors | 64 |
| Headless records per page | 64 |

Mach-O sections and relocation entries also have cumulative 4,096-entry bounds.
Reference rows consume the shared structure-record budget, so a file can reach
that limit before exhausting a raw relocation count. These are application
limits, not assertions that larger files violate their format specification.
The limits bound work and retained metadata; they are not a latency guarantee.
The on-demand symbol reader has its own scope and budgets described in
[ADR 0005](adr/0005-symbol-navigation.md).

Mandatory header/mapping failures expose a format error and preserve raw bytes.
Unsupported optional semantics retain explicit raw records when their bounds are
known. Neither outcome modifies the logical document or edit history. Editing,
undo/redo, discard, and persistence continue through the existing document and
native file adapter; no parser silently repairs or reconstructs an executable.

Regression sources are:

- [TE parser tests](../crates/hiewbie-core/src/formats/te_tests.rs): 21 focused
  cases covering machine widths, original address arithmetic, retained header
  padding, data-before-code, BSS, PIC, pair handling, CodeView/unknown records,
  overlays, all fixture truncations, range/budget failures, and exact logical
  patch/reopen bytes.
- [Mach-O parser tests](../crates/hiewbie-core/src/formats/macho_tests.rs):
  generated command, section, thread, relocation, endianness, and fat-member
  coverage. Exact 16-byte name fields retain padding and unprintable bytes in
  both widths and byte orders. A malformed section data pointer leaves its names
  available. Tests also verify that malformed thread states preserve sibling commands
  and that ambiguous or out-of-range entry declarations leave the entry
  unavailable while preserving the mappings. Linked section recovery is
  checked in both widths and byte orders. A mismatched section count tests
  exact raw payload ranges, earlier and later mappings, and relocation
  references with available and unavailable section ordinals. Dynamic symbol
  table tests cover the six distinct ranges; 32/64-bit module, table-of-contents,
  and external-reference entries in both byte orders; exact cross-links;
  sparse fat64 members above 4 GiB; truncated, oversized, overlapping, and
  malformed tables; and retention of checked file ranges under record pressure.
  CLI tests expose the same semantic rows, navigate their exact records and
  destinations, reject unavailable targets without changing cursor or history,
  and invalidate selections after an edit, Undo, and member switch. They also
  export the raw module table in a selected universal member. Fixtures are constructed in
  [macho_images.rs](../tests/fixtures/macho_images.rs)
  and [macho_records.rs](../tests/fixtures/macho_records.rs).
- [Sparse universal tests](../crates/hiewbie-core/src/formats/tests.rs) use a
  synthetic byte source to place both fat64 members beyond 4 GiB. They check
  default selection, global offsets, slice switching, and stale records after
  inserting or deleting bytes before the selected member and updating its
  descriptor through editor commands. Undo restores the original mapping
  without reusing old records.
  Container gaps move with the descriptors and remain outside the selected
  member's address domains.
- [Shared command tests](../crates/hiewbie-core/src/structure_navigation_tests.rs):
  source/target separation, rejected target preservation, stale generation and
  slice selection, unbacked entries, and mixed ARM/Thumb entry behavior.
- [Assembly symbol tests](../crates/hiewbie-core/src/symbol_navigation_tests.rs):
  object-file cursor and symbol addresses must round-trip to their unique file
  offsets before encoding; automatic and explicit raw address modes remain usable.
- [Terminal tests](../crates/hiewbie/src/terminal/structure_tests.rs): keys,
  long-list/detail navigation, tiny screens, raw fallback, and rejection of
  stale field, region, structure, and symbol rows after save. The Fields list
  follows a section's segment name in the selected universal member and returns
  to the original cursor position. Switching members invalidates the displayed
  name row before it can move the cursor or change history.
- [Native CLI tests](../crates/hiewbie/tests/structures_cli.rs): all output pages,
  selected-member global offsets, seven TE machine/entry cases, exact native
  save/reopen bytes, all baseline Mach-O thread modes in both byte orders,
  relocation-record save/reopen, malformed thread records alongside a checked
  entry, malformed fallback, and unknown-machine overrides.
  The last header page of a 4,095-section PE32 or PE32+ image keeps the name
  and COFF relocation and line-number descriptors with exact file spans.
  Damaged-section fixtures verify the original row numbers, checked header
  navigation, independent entry and section addresses, and export of the exact
  raw tail in PE32 and PE32+.
  Raw range output covers section padding, PE metadata and overlays, and Mach-O
  container gaps and tails in either selected member. It checks multi-chunk
  output and empty stdout for rejected virtual and missing rows. The
  [analysis CLI tests](../crates/hiewbie/tests/analysis_cli.rs) export row 64
  directly from the second page and verify its bytes.
  ELF32 and ELF64 tests in both byte orders insert and delete before the symbol
  table, verify section and referenced symbol offsets after undo and discard,
  and reopen the saved file to verify the exact bytes and tail range.
  PE32 and PE32+ tests insert and delete aligned bytes in the DOS stub, then
  explicitly update the stored file offsets. The PE header, section data, and
  COFF symbol records move while the entry RVA stays fixed. The tests reject
  stale selections across undo, redo, discard, and save, compare the reopened
  file byte for byte, and export the exact stored padding and overlay spans.
  The universal Mach-O matrix moves the selected second member in Fat32 and
  Fat64 containers. It verifies source and target navigation through insert,
  delete, Undo, Redo, Discard, and Save, then reopens the exact saved bytes with
  the moved member and verifies the unclaimed container tail.
- [PTY scenarios](../scripts/pty_smoke.py) and
  [terminal recording](evidence/format-structures.cast): TE entry/target/record
  navigation, unsupported relocation refusal, and fat-member record navigation,
  with exact saved bytes and terminal restoration assertions.

These tests establish the implemented metadata and editing subset. They do not
demonstrate execution of the fixtures by firmware or a platform loader, the
complete required host matrix, or original HIEW runtime equivalence. Per-commit
validation and remaining requirements stay in the PR and
[compatibility status](compatibility-status.md).
