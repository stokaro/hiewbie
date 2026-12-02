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
Primary specifications, inspected source revisions, and fixture provenance are
listed in [References and source reuse](references-and-reuse.md#structure-record-format-references-and-provenance).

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
An unsupported payload still has a raw metadata record. A record with no target
explains that limitation; Enter fails without moving the cursor, while R can
still follow its record. The same distinction applies to zero-fill memory,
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
padding, a declared DOS overlay, and bytes outside the load map. The outside
category can include headers, metadata, or unclaimed data. Declared zero-fill
rows follow the physical rows and report a virtual address and region index.

For PE32 and PE32+, the stored image extent reaches the end of the last
file-backed header or section, including section padding. The map shows
checked file-only certificate and debug spans, COFF symbols, and the COFF
string table as **PE file metadata**. A malformed COFF string length leaves
the available size field inspectable. Intersections between file-only metadata
and stored sections show as overlapping file ranges. Unclaimed intervals
after the stored image extent show as **PE overlay (unclaimed)**. They can
include payloads whose format or ownership is unknown. A signature inside an
overlay leaves the bytes in the original PE's file address domain.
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

Select a physical row and press **Enter** to move to its first byte, or **B**
to mark the entire range for the existing block export command. Zero-fill has
no file destination. An edit or change of image interpretation invalidates
the open map. Reopen it from the header overview to refresh the ranges.

Headless headers, structures, and ranges use zero-based pages of 64 items.
Headers page fields, regions, and member lists independently at the same page
index. Range pages follow the terminal row order. The next-page arguments
retain the selected Mach-O member. The structure dialog's command hint uses
the same member and record page.

```sh
hiewbie --headers --header-page 1 image.bin
hiewbie --ranges --range-page 0 --slice 1 universal.bin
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
uses the same validation before moving the cursor and switching to Decode. A byte
edit or slice change therefore invalidates an old selection, even when the same array index exists in the new result. The
exhausted generation value is also rejected. Empty, missing, stale, overflowing,
or out-of-document destinations fail before cursor and decoder-context changes.

Successful navigation clears any previous symbol-derived decoder hint and moves
to the chosen span. It does not edit bytes, apply relocations, repair headers,
load an image, or save the document. Entry navigation retains its separate
checked VA translation; an unbacked declared entry remains visible as metadata
without acquiring a file destination.

## ELF32 and ELF64

[ELF structure inspection](elf-structures.md) documents program and section
records, extended numbering, REL/RELA scalar relocation coverage, section-backed
RELR, and the distinction between a relocation's source bytes, affected bytes
and raw symbol record. Both byte orders use the shared structure dialog and
paged headless output. Compressed sections retain their exact stored range;
decoded content and navigation require the bounded logical-view work in
[#148](https://github.com/stokaro/hiewbie/issues/148).
Invalid optional section geometry and section-name indices retain a diagnostic
record linked to the exact header field. Independent program mappings stay
available when the program count can be validated.

## PE32 and PE32+

The common field view exposes the PE signature and `DOS.e_lfanew`, plus the
stored fields below. The section list shows the decoded eight-byte section
name and its source header. The DOS stub remains available as raw bytes.

| Group | Stored fields |
| --- | --- |
| COFF header | `Machine`, `NumberOfSections`, `TimeDateStamp`, `PointerToSymbolTable`, `NumberOfSymbols`, `SizeOfOptionalHeader`, `Characteristics` |
| Optional header | `Magic`, `MajorLinkerVersion`, `MinorLinkerVersion`, `SizeOfCode`, `SizeOfInitializedData`, `SizeOfUninitializedData`, `AddressOfEntryPoint`, `BaseOfCode`, PE32-only `BaseOfData`, `ImageBase`, `SectionAlignment`, `FileAlignment`, `MajorOperatingSystemVersion`, `MinorOperatingSystemVersion`, `MajorImageVersion`, `MinorImageVersion`, `MajorSubsystemVersion`, `MinorSubsystemVersion`, `Win32VersionValue`, `SizeOfImage`, `SizeOfHeaders`, `CheckSum`, `Subsystem`, `DllCharacteristics`, `SizeOfStackReserve`, `SizeOfStackCommit`, `SizeOfHeapReserve`, `SizeOfHeapCommit`, `LoaderFlags`, `NumberOfRvaAndSizes` |
| Section header | `Name`, `VirtualSize`, `VirtualAddress`, `SizeOfRawData`, `PointerToRawData`, `PointerToRelocations`, `PointerToLinenumbers`, `NumberOfRelocations`, `NumberOfLinenumbers`, `Characteristics` |

The reserved `Win32VersionValue` and `LoaderFlags` and the four section
relocation and line-number fields retain their stored values. COFF object
relocation and line-number payloads stay raw in PE images. At the header-field
limit, mapping fields are retained for every
section and the view reports the omitted optional fields. PE base relocations
use their distinct data directory. Extra optional-header bytes outside the
declared directory list remain available as raw header bytes.

In the PE header overview, F10 opens the directory inventory, F11 goes to the
first stored TLS callback when it has checked file backing, and F12 lists
resource data entries. An absent or unmappable first callback leaves the
header and cursor in place. T opens the complete structure list, including
each TLS callback record and its checked target. F8
returns to the header overview; Enter and R follow the selected content and
metadata respectively.

The optional header supplies a directory inventory. Each descriptor exposes its
exact eight bytes and a complete checked destination, where available. Absent
entries, unknown indices, conflicting or incomplete extents, and unparsed
payloads receive distinct explanations. The Global Pointer entry can declare an
RVA without a span.

| Directory | Interpretation |
| --- | --- |
| Resource | Type/name/language paths with ordinal or length-prefixed UTF-16 names, 16-byte leaf data entries, code pages, and checked RVA payloads |
| Base relocation | Page and block size, exact TypeOffset words, HIGHADJ's paired word, padding, machine-specific widths, and validated affected bytes |
| Security | File-offset descriptor, aligned certificate headers, declared payload bytes, and revision/type; signing and signature validation remain separate |
| Debug | 28-byte descriptors and checked raw or file-backed payloads. CodeView RSDS/NB10 show the external PDB path and identity. Unknown signatures remain raw |
| Export and Import | Raw directory ranges here and ordinary symbol records in their dedicated views |
| Delay Import and Bound Import | Checked directory ranges. Imports shows delay name/ordinal entries, file slots, and bound DLL dependencies. Symbols includes the delay and bound descriptors and forwarder records |
| COFF Symbol Table | Exact pointer/count descriptor, bounded symbol range, and separate size-prefixed string table record. Symbols shows short/long names and checked section-relative definitions |
| TLS | Preferred VA fields, file-backed template, zero-fill size, loader-written index, and bounded stored callback records |
| Exception | AMD64 runtime-function ranges and v1/v2 unwind record spans with checked handler/chained references. AArch64 packed entries, v0 xdata extents, checked handler RVAs, and direct pdata parent links. Other machine layouts, unwind operations, and language-specific data retain raw inspection |
| Load Configuration | Size-versioned PE32 and PE32+ fields through GuardLongJumpTargetCount. Checked cookie and CFG pointer storage. Bounded x86 SafeSEH, Guard CF function, and address-taken IAT records |
| Remaining declared indices | Raw descriptor and checked bytes; payload interpretation is unavailable |

Resource names and child offsets are relative to the resource root. Leaf
payloads use the image RVA domain and may be outside the resource directory.
Repeated identifiers retain individual records, including separate paths to a
shared subtree. Active ancestors detect cycles. The reader caps the conventional
hierarchy at three levels and names at 64 UTF-16 code units. It rejects malformed
UTF-16 and incomplete metadata. Already checked rows and the raw directory
remain available if traversal stops on malformed content or a resource limit.

Alt+F6 opens the PE string-table list. It keeps numeric IDs in decimal and
language IDs in four-digit hexadecimal and skips empty slots. F9 opens a
case-sensitive substring filter. Enter keeps the list open and Esc returns to
the PE header. J follows the selected UTF-16 value and R follows its length
word. The list preview follows the observed Western Windows character
repertoire. The generic structure browser and headless output retain decoded
Unicode values, empty slots, and unsupported entries.

Each numeric RT_STRING block contributes up to 16 length-prefixed UTF-16LE
slots. A checked slot's source covers the length word and its stored value.
Only a nonempty decoded value has a value target. A malformed block keeps its
raw F12 payload and reports the cause there. A malformed value with a known
extent keeps its raw record, and parsing continues with the next slot.
The parser caps string inspection at 64 KiB of cumulative payload and 512
slots. Longer decoded values use the existing structure text limit.
[Microsoft resource types](https://learn.microsoft.com/en-us/windows/win32/menurc/resource-types).
[Microsoft LoadStringW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-loadstringw).

A mapped range must fit entirely in one nonoverlapping file-backed region. A
partial overlap, cross-region extent, zero-fill, or disk padding yields no
fabricated target. Security and file-only debug data use raw file offsets.
CodeView paths are bounded to 512 stored bytes and describe an external
dependency. Enter opens the in-file debug payload and R opens its descriptor.
The reported path is display data. Hiewbie does not open or download it.

The Load Configuration view uses preferred image VAs for its pointer
fields and RVAs for table entries. Cookie and CFG pointers lead to file-backed
storage, never to inferred runtime contents. Guard CF and address-taken IAT
entries preserve their declared stride including extra metadata bytes.
Tables above 256 entries keep a checked raw target. Long-jump table contents,
partial fields, later revisions, and bytes beyond the embedded size stay raw.
[PE field layouts](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format),
[Guard CF metadata](https://learn.microsoft.com/en-us/windows/win32/secbp/pe-metadata),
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
Structured header editing and nested overlay-header navigation remain open.

### Headerless DOS COM

The explicit COM interpretation maps file offset zero at offset 0100h
relative to the program segment prefix. The synthetic segment number is
0000. Only its stored program bytes map to addresses, up to 0FFFFh. The
PSP, stack, and bytes beyond the segment have no mapped file backing.
The load region can be followed, and a nonempty file has entry 0000:0100.
There are no stored header or relocation records. Near branch navigation and
branch reference scans use the mapped bytes and checked instruction
boundaries. Indirect destinations that need runtime segments remain
unresolved. Bytes past the mapped prefix remain accessible by file offset.

The registered HIEW 8.63 run opened the generated `.com` as ordinary raw
bytes. Base `100` shifted displayed addresses and Goto but kept the active
bitness. Hiewbie also provides an explicit program mapping through
`--dos-com` and `analysis.set-dos-com`.
[Windows observations](evidence/hiew-8.63-windows-com.json) ·
[Microsoft DOS COM convention](https://devblogs.microsoft.com/oldnewthing/20200309-00/?p=103547%2F)

## NE

The DOS extension pointer locates the fixed NE header. Each segment has an
eight-byte table record. Its sector value and the header's alignment shift
determine its file start. The reader handles zero-encoded lengths and minimum
allocations of 64 KiB. A zero sector denotes allocation without file bytes.
The difference between the file length and a larger allocation is zero-fill.
Iterated payloads remain explicitly unsupported. Truncated metadata, overlapping
backed segments, and out-of-file ranges produce diagnostics while retaining
valid DOS stub metadata and raw access.

NE addresses use a one-based segment-table ordinal and a 16-bit offset.
The shared address carrier packs them as `segment << 16 | offset`.
F5 accepts a packed dotted address such as `.10004` or a pair such as
`0001:0004`. A dotted value below 0x10000 uses the cursor's mapped segment.
An unresolved or unbacked address leaves the cursor in place. The x86-16
decoder follows near branches within that segment, including IP wraparound.
Neither this address nor a segment's permissions predict a runtime selector.

F8 shows the two-column header. F4 GoHdr and Ctrl+F2 follow the exact header
and segment table bytes. F5 Entry follows the initial CS:IP. F6 SegTbl opens
the cyan segment list over the summary. It selects the segment containing
the cursor when a mapped byte exists and shows `Offset out` otherwise.
The area column shows declared segment placement. Enter follows checked
stored bytes and closes both panels. R follows the exact record. Escape
returns to the summary. F2 expands the program, application, and additional
flags. F7 lists checked imported module names and returns to the header on
Enter or Escape. F8 OldHdr opens a checked DOS stub when present. Its load,
overlay, entry, and new-header jumps use the DOS stub's file ranges while
Hex and Decode retain the NE interpretation. F9 lists named entries with
resident or nonresident origin. Hex shows file offsets and Decode shows
packed NE addresses. Sorts and case-insensitive masks keep the selected
record when it remains visible. Enter follows a checked file-backed entry in
Decode. T shows the complete record list. `--headers`,
`--structures`, and `--disassemble --entry` share the same metadata.

| On-disk variant | Loader record coverage |
| --- | --- |
| Win16, target OS 2 | Fixed and movable entries, skipped ordinals, constant exports, resident/nonresident names, module references, resource groups with numeric or named identifiers, and stored-segment fixups |
| OS/2, target OS 1 | Fixed and movable entries, skipped ordinals, resident/nonresident names, module references, and numeric resource records associated with the final segment-table entries, and stored-segment fixups |
| Other target OS values | Fixed header and segment metadata with an explicit unsupported loader-table note |

A movable entry includes a checked `CD 3F` marker and a segment ordinal. Name
records link to the checked file byte reached by the export ordinal. The
module-reference target contains the imported string's length byte and text.
Windows resource offsets and lengths use the resource table's alignment shift.
OS/2 resource records use the backing span of each associated segment, with
allocation-only and iterated segments identified separately. Invalid target
addresses and identifiers never supply a jump. Table bounds failures preserve
usable segment mappings and other independently valid tables.

A stored segment marked for relocation has a two-byte count after its file
payload, followed by eight-byte records. The next declared backing region
bounds the table. The structure list keeps each fixup record and its checked
source sites separate. Additive records have one file-backed source. Other
records follow segment-relative word links to `FFFFh`, with explicit overlap,
cycle, work, record-count, and backing checks. Source types cover the low
byte, 16-bit selector and offset, 16:16 and 16:32 far pointer, and 32-bit
offset. Local segment or entry-ordinal targets link to a stored byte when
available. External references report the module plus name or ordinal, with
no runtime target. A named import has its own exact counted-string record.
A malformed chain or unavailable destination preserves the raw record. Edits
invalidate selections and never apply relocations.

Generated fixtures cover both variants and source/target navigation. A native
macOS PTY run used an independently linked Win16 fixture to exercise F6, T,
and the checked entry and module-string jumps. The inspected file remained
byte-identical. OS-specific fixups, iterated segments, self-loading, and short
early NE headers remain open. The paired
Windows runs matched 48,312 glyph and color cells in the header and nested
segment table, including selected rows, reopening, and Escape. A follow-up
matched 11,164 cells across the Flags, ModRef, and OldHdr inner frames.
The paired export replay matched 99,944 cells and 26 filter caret positions.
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
invalid page has no file mapping. Object records identify their first
backed page and retain the independent object-table source range.

The entry field is navigable only when the declared object and entry offset
select an executable, unambiguous file byte. A resource range must fit the
object and have contiguous raw backing throughout. Entry bundles, resident
and nonresident names, module and procedure import names, and resource
descriptors remain visible with their source ranges. A forwarder exposes
the external module ordinal and the ordinal or name offset. Damage in one
optional table is reported without removing the checked page map.

The fixup page records link each logical page to its fixup stream. A relocation
row retains the complete record and can follow a local object or entry target.
External modules and procedures remain unresolved. Source rows retain the
encoded offset and navigate when the entire slot has contiguous backing or
fits in a single decoded LX page. Signed source offsets describe slots crossing
a page boundary. An internal
chain also shows the exact stored word for each link and the checked local
target it describes. Malformed chains, unsupported source types, and exceeded
budgets leave the underlying bytes and other format metadata available.
Inspection never applies a fixup or resolves an external through the loader.

F8 opens the two-column summary. F6 opens the object table with page indices,
sizes, bases, and flags. Enter follows the selected object's checked stored
page. Esc returns to the summary. The [paired Windows capture](evidence/hiew-8.63-windows-linear-headers.json)
records the summary and object frames at 80×25 and 100×35. Use F8 then T or `--structures` for all
records. The preferred linear
addresses work with dotted Goto. `--headers` shows the exact header fields
and `--disassemble --entry` follows a checked file-backed entry. For an LX
page, **D** opens read-only EXEPACK:1 or EXEPACK:2 output. The view separates
object and page-map records, stored bytes, and decoded page-relative offsets.
`--lx-page N --section-page P` exposes the same view using a one-based LX
page number and zero-based output page index. Entry, name, resource, and
fixup rows can link to a range within one decoded page. The stored page bytes
and numeric header remain independently inspectable. Decode holds one page,
validates token and output bounds, and invalidates previews after changes.

LE packed variants retain their page-table records. Multi-page logical spans,
chains stored in packed pages, and the Flags, OldHdr, and EntDDB surfaces
remain open under
[#68](https://github.com/stokaro/hiewbie/issues/68).
[IBM LX specification](https://komh.github.io/os2books/os2tk45/lxref.htm).
[EXEPACK2 format by Wynn and Wu](https://cis-linux1.temple.edu/~jiewu/research/publications/Publication_files/The%20Effect%20of%20Compression%20on%20Performance%20in%20a%20Demand%20Paging%20System.pdf#page=9).
[Open Watcom LE page mapping](https://github.com/open-watcom/open-watcom-v2/blob/master/bld/exedump/c/os2exe.c).

## NetWare/x86 NLM, LAN, and DSK

The version 4 reader uses the complete NetWare/x86 signature and the
on-disk module type. Type 0 identifies a generic NLM, 1 identifies LAN and 2
identifies DSK. Files can have any filename. The fixed header and required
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

Packed modules, other fixed header versions and module types, and auxiliary
headers are outside this baseline.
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

| Group | Common fields and raw limits |
| --- | --- |
| Thin header | `CpuType`, `CpuSubtype`, `FileType`, `CommandCount`, `CommandBytes`, `Flags`. Magic chooses width and byte order. The Mach-O64 reserved word stays raw. |
| Universal header and member descriptors | `SliceCount`, `CpuType`, `CpuSubtype`, `Offset`, `Size`. The alignment exponent is validated. Fat64's reserved word stays raw. Nested fat members are unsupported. |
| Load commands | `Type` and `Size` for every bounded command. Command-specific interpretation is listed below. |
| Segments | Name, `VirtualAddress`, `MemorySize`, `FileOffset`, `FileSize`, `MaxProtection`, `InitialProtection`, `SectionCount`, `Flags`. |
| Sections | Section and segment names, `Address`, `Size`, `FileOffset`, `Alignment`, `RelocationOffset`, `RelocationCount`, `Flags`, `Reserved1`, `Reserved2`, and Mach-O64's `Reserved3`. Reserved values retain their stored bytes when section-specific interpretation is unavailable. |

| Structure | Implemented inspection | Explicit limits |
| --- | --- | --- |
| Every load command | Original type, size, and complete bounded raw command range | Unknown commands remain unsupported, including commands marked required by dyld; inspection does not establish loadability |
| `LC_SEGMENT`, `LC_SEGMENT_64` | Segment fields, protection, flags, full section headers, known section types and instruction flags | Unknown section backing or unavailable section mappings retain a raw record without invented target bytes |
| `SG_HIGHVM` | Zero-fill prefix and file-backed suffix | The prefix has no file target |
| `MH_OBJECT` sections | Section-specific file/VA mappings and relocation value locations | Compact object sections need not share the aggregate segment displacement |
| `LC_MAIN` | `EntryOffset` and `StackSize` fields and a checked entry within the stored `__TEXT` bytes | Nonzero `__TEXT` file offsets, ambiguous mappings, and unavailable entries retain raw command bytes and an explanation. |
| `LC_UNIXTHREAD` | Supported PC state selects the entry when `LC_MAIN` is absent | Unknown flavors and malformed state tables retain raw command bytes. Duplicate declarations leave the process entry unavailable. |
| `LC_THREAD` | Supported PC/state fields and checked PC target for thread context | A malformed state table retains the raw command and preserves independent records and mappings. |
| `LC_SYMTAB` | Descriptor and checked table ranges, referenced nlist metadata | Wrong-size and duplicate descriptors retain raw command bytes. Malformed table ranges remain a local diagnostic. Other image mappings remain available. |
| `LC_DYSYMTAB` | Descriptor fields and external/local relocation words. Symbols exposes indirect indices and checked slot/stub targets | Wrong-size and duplicate descriptors retain raw command bytes. Loader-dependent dynamic patch bases and module/TOC tables remain raw. |
| `LC_DYLD_INFO(_ONLY)`, `LC_DYLD_EXPORTS_TRIE`, `LC_DYLD_CHAINED_FIXUPS` | Exact offset/length fields and target payload ranges. Symbols lazily reads supported dyld records | A malformed payload descriptor keeps its raw command and field bytes. Unsupported pointer encodings and runtime values remain unavailable |
| `LC_CODE_SIGNATURE` | Checked signature blob and contiguous declared code coverage when a supported CodeDirectory supplies it | Cryptographic validity is unavailable. Invalid or duplicate declarations retain a diagnostic. |
| `LC_NOTE`, `LC_SYMSEG`, `LC_TWOLEVEL_HINTS`, `LC_SEGMENT_SPLIT_INFO`, `LC_ENCRYPTION_INFO(_64)`, `LC_FUNCTION_STARTS`, `LC_DATA_IN_CODE`, `LC_DYLIB_CODE_SIGN_DRS`, `LC_LINKER_OPTIMIZATION_HINT` | Checked raw file payload spans and exact load-command provenance | Payload interpretation is unsupported. `LC_FILESET_ENTRY` retains raw command bytes, and the range inventory is marked incomplete. |

Supported thread states use fixed counts of 32-bit words, including for 64-bit
machines: x86 state32 flavor 1/count 16, x86 state64 flavor 4/count 42, ARM
state32 flavor 1 or 9/count 17, and ARM64 state64 flavor 6/count 68. ARM CPSR's
state bit supplies the entry ARM/Thumb hint. Duplicate supported PC states and
malformed flavor/count spans leave the command's raw bytes and its diagnostic.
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
| Retained numeric header fields | 32,768 |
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
  coverage. They verify that malformed thread states preserve sibling commands
  and that ambiguous or out-of-range entry declarations leave the entry
  unavailable while preserving the mappings. Fixtures are constructed in
  [macho_images.rs](../tests/fixtures/macho_images.rs)
  and [macho_records.rs](../tests/fixtures/macho_records.rs).
- [Sparse universal tests](../crates/hiewbie-core/src/formats/tests.rs) use a
  synthetic byte source to place both fat64 members beyond 4 GiB. They check
  default selection, global offsets, slice switching, and stale records after
  inserting or deleting bytes before the selected member and updating its
  descriptor. Undo restores the original mapping without reusing old records.
- [Shared command tests](../crates/hiewbie-core/src/structure_navigation_tests.rs):
  source/target separation, rejected target preservation, stale generation and
  slice selection, unbacked entries, and mixed ARM/Thumb entry behavior.
- [Assembly symbol tests](../crates/hiewbie-core/src/symbol_navigation_tests.rs):
  object-file cursor and symbol addresses must round-trip to their unique file
  offsets before encoding; automatic and explicit raw address modes remain usable.
- [Terminal tests](../crates/hiewbie/src/terminal/structure_tests.rs): keys,
  long-list/detail navigation, tiny screens, raw fallback, and rejection of
  stale field, region, structure, and symbol rows after save.
- [Native CLI tests](../crates/hiewbie/tests/structures_cli.rs): all output pages,
  selected-member global offsets, seven TE machine/entry cases, exact native
  save/reopen bytes, all baseline Mach-O thread modes in both byte orders,
  relocation-record save/reopen, malformed thread records alongside a checked
  entry, malformed fallback, and unknown-machine overrides.
  ELF32 and ELF64 tests in both byte orders insert and delete before the symbol
  table, verify section and referenced symbol offsets after undo and discard,
  and reopen the saved file to verify the exact bytes and tail range.
- [PTY scenarios](../scripts/pty_smoke.py) and
  [terminal recording](evidence/format-structures.cast): TE entry/target/record
  navigation, unsupported relocation refusal, and fat-member record navigation,
  with exact saved bytes and terminal restoration assertions.

These tests establish the implemented metadata and editing subset. They do not
demonstrate execution of the fixtures by firmware or a platform loader, the
complete required host matrix, or original HIEW runtime equivalence. Per-commit
validation and remaining requirements stay in the PR and
[compatibility status](compatibility-status.md).
