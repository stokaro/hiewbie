# ADR 0005: add bounded, on-demand symbol and import/export navigation

Status: accepted for the next M2 analysis slice, 2026-11-28. This extends
[ADR 0004](0004-analysis-backends.md) with selected symbol-table readers. Complete
loader analysis, executable reconstruction, and the remaining HIEW baseline
continue to be tracked separately.

## Context and decision

Headers and load mappings can be valid even when a symbol table is malformed,
absent, stripped, or outside the implemented scope. Opening a file and rendering
Code must not require reading every symbol. An import name also does not by
itself identify bytes in the inspected file: a definition, an import pointer
slot, and an unresolved external reference have different navigation semantics.

Add the independent [`symbols` module](../../crates/hiewbie-core/src/symbols.rs)
to the portable core. It reads the current logical document through `ByteSource`
and `Document`, including pending edits, and requires executable metadata from
the same document generation and selected slice. It neither loads external
libraries nor executes inspected code. The implementation and fixtures are
independently written Rust; no parser dependency, upstream source, or bundled
executable sample is added.

`Editor::refresh_symbols` explicitly requests the complete tables. Native PE
Decode loads only ordinary and delay import tables when visible mapped x86
operands can reference an IAT. The cached names share the symbol reader's
limits, exclude ambiguous slots, and have the same document invalidation
rules. Decode leaves exports, COFF symbols, and external files alone.
F8 checks only for [stored import and export rows](../reference/hiew-8.63.md#pe-summary-keys)
to set the header's F7 and F9 keys. The native worker checks cancellation
between reads and before publication. Repainting the summary uses the
cached result. The full parser can show an ordinary import directory
whose size is zero by checking each prefix through the terminator within
its descriptor limit. The strict loader still requires an extent. For an
export directory with no size, the list can show address records, but a
forwarder cannot be distinguished from a target. Only record navigation
is available for those entries.
`Analysis` caches either a table or a separate `symbol_problem` for the current
image. Repainting the same view does not repeat a failed parse. Byte edits,
undo/discard, raw interpretation changes, and slice selection invalidate the
appropriate analysis state; callers cannot retrieve stale symbol results.

Parsing is atomic at the symbol-result boundary: an invalid table or exhausted
budget makes that request unavailable with an error. A partial prefix is not
published as a complete table. The failure leaves header mappings, Code, raw
viewing/editing, logical bytes, and edit history available and unchanged.

The shared commands are `GotoSymbol` (`navigate.symbol`) and `GotoSymbolRecord`
(`navigate.symbol-record`). From executable metadata, the terminal exposes
imports with F7, exports with F9, and all parsed entries with N. Enter follows a
target; R follows its record. The headless `--symbols`, `--imports`, and
`--exports` modes use the same core result. These contextual keys do not replace
view-mode search or edit-mode save. The N/R bindings are additive hiewbie
controls, not a claim about original HIEW interaction.

## Records and targets are separate

PE imports also retain typed ordinary and delay-load DLL descriptors, the
exact descriptor file ranges, and the contiguous symbol rows parsed from each
descriptor. Equal DLL names remain separate groups. A bound-only ordinary
descriptor owns its dependency record because the on-disk lookup names are
unavailable. The separate bound-import directory remains visible in the
unfiltered import view. A rejected optional delay table drops its descriptors
together with its partial symbol rows.

Ordinary import inspection can retain a complete DLL descriptor when its
name or paired thunk tables are malformed. The descriptor owns one raw
metadata row with an unavailable target and a diagnostic. Thunk rows from
that descriptor are discarded. Later descriptors remain independently
inspectable. A damaged directory extent limits the walk to the contiguous
checked prefix of complete descriptors. Code operand labels continue to
require complete import tables. Independent delay, bound, and COFF tables
remain accessible if ordinary descriptor inspection reports a local error.
[PE import directory layout](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#import-directory-table)

PE export rows retain the exact stored RVA, name presence, and optional
forwarder string. The PE export list uses this metadata to sort and filter
its rows while keeping the shared symbol index for navigation. An ordinal
placeholder remains a display label. Forwarder strings describe external
destinations and have independent local byte ranges.

Every displayed `Symbol` owns its name, kind, optional library/ordinal/size,
detail, target, and a nonempty `FileRange` for the actual metadata record decoded.
Records use global file offsets, including within a selected universal Mach-O
member. Array indices are positions in the current parsed table, not persistent
identities across edits. Duplicate names and export aliases retain their records.

| Target | Meaning | Navigation rule |
| --- | --- | --- |
| `Virtual` | Definition at an image virtual address | Translate through the current unambiguous, file-backed mapping |
| `Arm` | ELF ARM-state function established by symbol metadata | Translate the VA and supply an advisory ARM decoder hint |
| `Thumb` | ARM Thumb definition with an instruction-state hint | Remove the state bit for byte translation and supply an advisory Thumb decoder hint |
| `File` | Checked section-relative definition in a relocatable object | Use its global file position within the selected slice |
| `ImportSlot` | PE IAT pointer storage | Follow the slot bytes, without resolving or following the stored external address |
| `PeExportForwarder` | Stored PE export forwarder string and its terminator | Open the checked string in Hex and leave the external definition unresolved |
| `Unavailable` | Unresolved name, alias, absolute value, or another value without an interpreted file target | Reject target navigation; keep record navigation available |

Target validation precedes cursor and decoder-context changes. Unmapped,
ambiguous, zero-fill, or invalid destinations produce an error. Some formats
retain an unmapped virtual value for display while others mark its target
unavailable; neither case creates a file position. Following a record exposes
metadata bytes and performs no structural repair, relocation, checksum update,
or implicit save. Names and details are escaped when displayed by the terminal
or headless output.

Decoder priority is an explicit user profile, then a current symbol-navigation
hint, then the image's inferred mode. Following mixed ARM/Thumb symbols never
converts a hint into a persistent explicit override. Absolute/entry/region/record
navigation, slice changes and logical-generation changes clear the hint;
incremental movement and a move to a row that is on the screen preserve the
selected instruction state. So does an overwrite in the listing, its undo, save
or discard, which leaves the code in place. Failed navigation
preserves the cursor and context. Branch return restores an automatic hint only
for the same logical generation, so edited symbol metadata cannot resurrect an
old inferred mode. Untyped definitions use image inference; relocatable ELF
file targets retain the manual-profile limitation described below.

## Implemented format scope

### PE32 and PE32+

The [PE reader](../../crates/hiewbie-core/src/symbols/pe.rs) reads ordinary import
descriptors, lookup thunks, hint/name strings, ordinal imports, and the export
directory. An absent lookup table can use a structurally valid, unbound IAT.
A bound descriptor without a lookup table retains its DLL name and source
record. Valid named imports target IAT slots. Their records are the lookup
entries, or IAT entries for the unbound fallback.

Exports preserve named aliases and ordinal-only entries. Records identify EAT
entries. Empty unnamed EAT holes are skipped; a named empty entry is displayed
without a target. A forwarder exposes the exact file span of its stored string
and terminator inside the export directory. The string and EAT entry have
separate navigation routes. The external definition remains unresolved.
Other exports retain their VA, with checked file translation when followed.

Delay-load descriptors support RVA fields in PE32 and PE32+ and legacy VA
fields in PE32. Both forms use the checked import name table, including ordinal
entries. Targets are checked delay-IAT slots. Optional bound and unload tables
have independent mapped spans and matching terminators. The bound-import
directory records each DLL, forwarder, and timestamp with exact descriptor
bytes. Bound addresses do not supply symbol names or runtime destinations.

The on-demand COFF reader validates symbols of 18 bytes, or 20 in a `/bigobj`
file, auxiliary counts, the separate string-table extent, and section-relative values. Named local and
external definitions follow uniquely backed bytes. A symbol's section number
refers to the stored PE section order. If a damaged section lacks a mapping, its
symbols retain their metadata without acquiring a destination. Symbols in
independent valid sections still follow their own stored bytes. Undefined,
common, absolute, debug-only and unsupported storage classes remain
inspectable records. Each auxiliary entry has its own 18-byte span under its
primary symbol. The reader interprets file names across all consecutive file
records, function definitions, `.bf` and `.ef`, weak externals, and
section definitions. It shows stored indices and numeric fields without
following them as runtime destinations. Section definitions show the stored
16-bit associated section number and the separate selection byte. An unknown
layout remains a raw row. An invalid name or section ordinal leaves its owner
and auxiliaries available as raw records when the auxiliary count establishes
the next record boundary. Unrelated checked symbols still have their original
targets. An auxiliary count beyond the table stops the COFF walk at that owner
and reports the available prefix.
[Microsoft PE/COFF auxiliary formats](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#auxiliary-symbol-records)

Structures retains the CodeView directory entry and its checked payload. RSDS
exposes GUID, age and the external PDB path. NB10 exposes the offset, timestamp
signature, age, and path. Unknown or damaged payloads retain raw access where
a range is valid. Inspection never opens external symbol files or resolves
process imports. Optional delay, bound and COFF families fail independently.

### ELF32 and ELF64

The [ELF reader](../../crates/hiewbie-core/src/symbols/elf.rs) reads named
section-backed `SHT_SYMTAB` and `SHT_DYNSYM` entries in either data byte order.
It validates table strides, the linked string table, the null entry, local-symbol
partition, name indices, termination, and section references. Declared extended
strides are respected, but record navigation covers only the decoded standard
16/24 bytes; a note identifies uninterpreted trailing bytes.

The reader shares section count and index geometry with the header inspector.
A symbol with `SHN_XINDEX` uses the corresponding word in its uniquely linked
`SHT_SYMTAB_SHNDX` section. The word must identify a real high section index,
and words corresponding to directly encoded symbols must be zero. A number
read from that companion table can coincide with a reserved 16-bit encoding.
Its interpretation still follows the actual section header.

The [native ELF replay](../evidence/elf-extended-symbol.cast) follows a symbol
in section 65,299 through F8, N, and Enter. The input was generated with Apple
Clang 21's assembler targeting `x86_64-linux-gnu`. It contains `0xff10` distinct
allocated sections with one zero byte each, followed by an executable section
with a global function `high_symbol` containing one `ret` instruction. The
result has 65,302 sections and uses an extended symbol section index.

Undefined global/weak entries are imports. Defined global/weak dynamic entries
with default/protected visibility are labelled exports; other named entries
remain ordinary symbols. These labels describe the parsed table and do not
resolve dynamic interposition or runtime providers. Duplicate records remain
distinct. Version metadata appears separately from the original symbol name.

Linked definitions acquire a navigable target only when the section-backed byte
agrees with the unique `PT_LOAD` mapping. `ET_REL` definitions use checked
section-relative file offsets. Linked ARM Thumb functions retain their state
hint, and even ARM function values supply ARM-state hints. For `ET_REL` Thumb symbols the file position excludes the state bit, but
the `File` target does not automatically choose a decoder mode; the detail
identifies Thumb state.

ABS, COMMON, TLS, NOBITS, compressed sections, section-end markers, unresolved
names, and unsupported type/index semantics do not receive invented file
destinations. GNU legacy `.zdebug` definitions are recognized independently of
SHF_COMPRESSED: a cached bounded section-name prefix check suppresses physical
targets into the compressed stream. Unavailable optional section-name metadata
leaves the symbol record inspectable while its target remains unavailable.
Compressed symbol, string, and extended index tables resolve through bounded
read-only section views. A logical record or target retains its section index
and decoded offset. Raw navigation from a decoded symbol record follows the
compression header. [ELF compressed-section contract](../elf-structures.md#compressed-sections)

For linked images, a bounded `PT_DYNAMIC` array supplies loader metadata even
after removing the section table. `DT_STRTAB/DT_STRSZ` delimit names.
`DT_SYMTAB/DT_SYMENT` and validated System V or GNU hash records establish the
extent. A GNU hash with no populated buckets supplies a lower bound, which
checked relocation indices can extend. A separately qualified section-backed
table can still contribute records. Missing or inconsistent evidence produces
coverage notes. Static `SHT_SYMTAB` records remain separate from dynamic names.

`DT_NEEDED` names retain declaration order and the raw tag's file range.
`DT_VERSYM` ties a dynamic symbol to a definition or a requirement. The
requirement filename names the object in the input metadata. Actual runtime
provider selection requires process state. Bounded forward lists enforce
declared counts and last-record terminators. Malformed version or relocation
data preserves independently validated symbol rows.

Undefined symbols can follow a unique, fully file-backed `JUMP_SLOT` or
`GLOB_DAT` relocation slot. The symbol and its relocation have distinct
source records. A symbol with multiple checked slots cannot follow a unique
target. A slot claimed by distinct relocation symbols leaves those imports
without a target. The symbol detail keeps the checked relocation source range
for a rejected slot. The supported machine/class combinations and budgets
are in the [ELF structure contract](../elf-structures.md#loader-metadata). No libraries
or resolver code are loaded or executed. Runtime load bias, interposition,
GNU IFUNC results, unsupported relocation families, and logical compressed
payloads remain outside this inventory.

### Mach-O32, Mach-O64, and universal members

The [Mach-O reader](../../crates/hiewbie-core/src/symbols/macho.rs) reads
`LC_SYMTAB` nlist records and their string table in either data byte order, for
the selected thin image or fat member. Public external definitions are labelled
exports; local/private definitions remain symbols. Undefined/prebound external
names are imports without fabricated binding slots or runtime addresses.

Two-level imports can retain library ordinals and names from ordered normal,
weak, re-exported, upward, and lazy dylib dependencies. Common-symbol size and
alignment fields are not treated as library ordinals. Definitions validate their
section ordinals, section bounds, and backing bytes. Mapped definitions use
checked VAs and ARM Thumb hints; relocatable sections can use their file offsets
when the segment mapping does not agree with the section.

Common, absolute, indirect, TLS, zero-fill, end-of-section, unknown-type, and
unresolved resolver values remain without a navigable definition. Indirect aliases
are displayed without recursively resolving chains. All TLS section types remain
unavailable as process addresses, including file-backed templates and descriptors.
STABS and unnamed records are omitted with explicit notes.

The on-demand dyld inventory reads export tries from both dyld command
families, classic rebase and ordinary/weak/lazy bind streams, indirect-symbol
indices used by pointer and stub sections, and chained fixups. Loader rows
precede ordinary nlist rows so that each source remains available in one
inventory. A reexport retains the destination name and library ordinal. A
resolver export retains its stub and resolver offsets and can follow the
file-backed stub. Only backed pointer slots receive import-slot targets.
An import table entry, a bind opcode, and its file slot have distinct
provenance. Classic repeated operations can share one emitting opcode span.

Chained formats 1, 2, 3, 6, 9, and 12 decode supported plain and authenticated
layouts in little-endian images of the correct width. Format 5 uses a 32-bit
firmware word with an absolute preferred address and a six-bit next delta in
four-byte units. ARM64 formats 7 and 10 use an eight-byte slot with four-byte
alignment and next-delta units. Unauthenticated format 7 rebases store a
preferred-image offset and format 10 rebases store an absolute preferred
address. Both authenticated forms store an image offset. Bind slots retain
their imports, addends, and authentication fields. The shared corpus checks
exact slot bytes and rejects overlapping or out-of-page links. The native
macOS CLI reported record and target offsets for all three formats and a
sparse fat64 member above 4 GiB. F6 and Return in the terminal preserved
the checked bytes and modification time in all four cases.
[Pinned pointer layouts](https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/include/mach-o/fixup-chains.h#L84-L143) ·
[Pinned arm64e semantics](https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/mach_o/ChainedFixups.cpp#L589-L649) ·
[Pinned 32-bit firmware semantics](https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/mach_o/ChainedFixups.cpp#L1007-L1046).

Signed addends, top-byte
tags, and authentication fields remain file facts. Authenticated or tagged
rebases retain their preferred target in the detail without a navigable
runtime value. Format 14 decodes little-endian ARM64 segment-relative
rebases with four-byte next-delta units and eight-byte slots. The encoded
ordinal selects the target segment in load-command order. The preferred
address has a navigation target only when the selected segment backs it
uniquely. Zero-fill and addresses at the end of a segment retain their
stored record without a file target. The test corpus verifies an
authenticated F6 hit, a one-past-end address beside a mapped segment, and
the exact slot offsets in a fat64 member above 4 GiB. Unsupported pointer
layouts retain their segment descriptor.
[Pinned segmented layouts](https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/include/mach-o/fixup-chains.h#L177-L196) ·
[Pinned stride and segment addressing](https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/mach_o/ChainedFixups.cpp#L721-L758).

Shared-cache formats 4 and 13 expose the stored four- and eight-byte slots,
respectively. Format 13 also exposes its high byte or authentication fields.
Kernel-cache formats 8 (ARM64) and 11 (x86-64) expose eight-byte slots and the
encoded cache level. Their next deltas advance in four-byte and one-byte units,
respectively. The stored cache offset requires an external base, so R opens
the stored record and F6 and Follow skip the unresolved destination. The
tests cover unaligned x86-64 slots, overlapping links, and a stored offset that
coincides with a valid local virtual address.
[Pinned cache pointer layouts](https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/include/mach-o/fixup-chains.h#L206-L267).

The firmware `__TEXT,__chain_starts` section holds a pointer format and a
counted array of starts relative to `__TEXT`. The `Reserved1` section field selects file
offsets or virtual offsets. Formats 5, 6, and 7 share the checked rebase
decoder and use four-byte deltas without the page boundaries of linked
dyld metadata. A virtual chain stays within its owning segment. The
section header, individual start, and stored pointer have separate records.
Malformed counts and overlapping, unaligned, or unbacked slots keep raw
access and do not supply a reference. The section provides no import ordinal
table.
[Apple firmware table layout](https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/include/mach-o/fixup-chains.h#L119-L138) ·
[Apple linker offset and delta rules](https://github.com/apple-oss-distributions/ld64/blob/f60a74eaa2c99585de1dc0f2820e7a9f8aaf522c/src/ld/OutputFile.cpp#L3590-L3679).

Apple linker 27106.1 produced synthetic ARMv7, ARM64, and ARM64e images
with formats 5, 6, and 7. A deliberate virtual gap in the 64-bit fixtures
gave distinct file and virtual start offsets. The first stored word was
at file offset `4000h` in both ARM64 offset modes, with start values
`4000h` and `100000h`. Native CLI inspection matched `otool` and `nm`.
Native macOS PTY verified F6 and Backspace on all four thin variants and
a sparse fat64 ARM64e member with a stored word at `100006000h`.

An Apple Clang 21 ARM64 image adapted to format 14 had slots at
`0x4000` and `0x8000`. Both encoded segment ordinal 1 and offset
`0x52C`. Apple's `dyld_info` reported format 14 in the chain header
and passed header validation. Its per-pointer commands terminated
before reporting the words. The known-answer targets follow the
pinned bit layout. Hiewbie `3f4fe4dd` displayed both stored words.
Native F6 withheld the first word while the indirect-symbol table
still claimed that slot as an import. With the slot marked local,
the native PTY found both words by F6 and repeat.

For legacy little-endian ARM64e images, Symbols and F6 read the threaded
ordinal table and the format 1 chain starts in the ordinary
`LC_DYLD_INFO_ONLY` bind stream. The capacity field can exceed the number
of emitted entries, as in historical ld64 output. Each `DO_BIND` table entry
keeps its opcode span. Each slot keeps its own eight stored bytes and the
library, weak flag, table addend, and pointer addend when applicable.
Starts must be in writable, non-executable segments. The walker validates
alignment, unique backing, ordinal bounds, and the historical 4 KiB page
boundary. A malformed chain discards its partial rows and reports the
failure while preserving independent valid pages. An authenticated rebase
can identify a preferred file target for F6. Its runtime pointer remains
unavailable. The generated corpus covers thin and sparse fat64 images and
partial word reads under the reference scan's byte budget.
[Pinned dyld validation and opcodes](https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/common/MachOAnalyzer.cpp#L1900-L2053) ·
[Pinned page geometry](https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/common/MachOAnalyzer.cpp#L2971-L3016) ·
[Historical ld64 output](https://github.com/apple-oss-distributions/ld64/blob/ld64-530/src/ld/LinkEdit.hpp#L743-L746).

Symbols reads format 1 as one RFC 1950 zlib stream at the symbol-pool
offset, within the dyld payload and the 512 KiB expansion limit. The
decoder verifies the checksum and rejects truncated streams and trailing
data. Import name offsets refer to the decoded pool. Symbols shows the
physical range of the compressed pool, the import table record, and any
bind slot separately. Individual decoded names have no physical file
range inside the compressed stream.

When the stream, encoding, or name is unusable, Symbols keeps checked
import entries and bind slots by index with a coverage note. Library,
addends, physical ranges, and independent local rebases remain
available. The reference scanner validates physical slots and conflicts
without inflating the pool. Apple's header describes the zlib marker,
while the pinned dyld accepts only the uncompressed marker in its
loader validation. Reading format 1 in Symbols is an inspection feature.
[Pinned header](https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/include/mach-o/fixup-chains.h#L34-L50) ·
[Pinned loader validation](https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/mach_o/ChainedFixups.cpp#L183-L209) ·
[RFC 1950](https://www.rfc-editor.org/rfc/rfc1950).

Invalid fixed-width import records preserve their table indices, raw
extents, and checked stored bind slots. The invalid library or reserved
field is reported on the affected records. The chain can still qualify
independent rebases and valid imports because the physical slot and next
delta do not depend on resolving the import descriptor.

An Apple Clang 21 ARM64 executable has a `_puts` slot at file offset
`0x4000`, also reported by `dyld_info` at address `0x100004000`. Python's
zlib decoder recovered the original twelve name-pool bytes from the
generated format 1 mutation. The native Symbols view follows the
compressed pool at `0x82EC` and the decoded `_puts` slot at `0x4000`.
The import table record is at `0x82E8`. `dyld_info` rejects the
mutation's format marker. Generated regressions also cover independent
rebases, nonzero and invalid name offsets, checksum failure, truncation,
trailing data, expansion limits, and a fat64 member whose pool and slots
are beyond 4 GiB.

Header inspection reads descriptors and maps raw payload ranges without
decoding streams. A malformed stream or chain segment reports its offset and
leaves independent data visible. Symbol records and navigation use the current
logical generation and selected fat member. Decode treats indirect operands in
a Mach-O with loader pointer metadata as file slots. It does not identify
possible pre-bind stub helpers or encoded pointer bytes as destinations.

## Resource and failure boundaries

Symbol inspection has its own limits, independent of the header-reader budgets
in ADR 0004. Counts and arithmetic are checked before table
allocation. Reads use bounded chunks and do not allocate in proportion to total
file size. Mapped table spans must fit one unambiguous contiguous backed mapping;
strings additionally stop at their declared table/directory or mapping boundary.

| Resource | Limit for one symbol request |
| --- | --- |
| Cumulative bytes requested, including repeated reads | 128 MiB |
| Displayed entries | 524,288 across all kinds |
| Raw bytes in one name | 4,096; a longer name is cut and ends in `...` |
| Retained UTF-8 text | 128 MiB across names, libraries, details, notes, and charged dependency metadata |
| Distinct coverage notes | 32 |
| ELF section headers | 131,072, subject to the cumulative read budget |
| Mach-O load commands/sections | 4,096 per applicable bounded traversal |
| ELF raw symbol records | 524,288 cumulatively across symbol sections |
| Mach-O nlist records and export trie visits | 524,288 each |
| One Mach-O dyld payload | 16 MiB |
| Retained chained import name text of one payload | 512 KiB |
| PE export address/name arrays | 524,288 entries per array; aliases share the output-row budget |
| PE import descriptors / thunks | 524,288 non-null entries per bounded traversal, plus a terminating read |
| Headless displayed rows | 64 after filtering, with the omitted count and coverage notes |

A damaged row does not hide the rows around it
([#1188](https://github.com/stokaro/hiewbie/issues/1188)). An export or an ELF
or Mach-O symbol whose name cannot be read keeps its ordinal, value and target,
and an import keeps its address-table slot. The names HIEW 8.63 shows for them
stand in the row: nothing for an export, `<n/a>` for an import, `*BADPTR*` for
ELF and `nstrx_` with the string index for Mach-O. A coverage note names the
problem. Only read failures, exhausted limits and cancellation end a table.
Whole tables are read through at most 64 file windows of 64 KiB, because a
native source checks the file on every read. The first 256 requests stay
exact, so a small table costs only its own bytes.

These are application limits rather than claims that larger valid files are
malformed. Malformed data, unsupported interpretation, unmapped addresses, and
resource exhaustion retain distinct errors. Name decoding may use replacement
characters for invalid UTF-8 without altering original bytes; retained-text
accounting includes that expansion.

The initial request is synchronous and bounded. Region translation can scan the
bounded mapping list for each definition. The limits establish bounded work and
memory, not a measured latency guarantee. Background progress/cancellation for
larger analysis remains open under IO-006.

## Provenance and verification scope

Format facts come from primary specifications and published layout definitions:

- Microsoft [PE/COFF](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format):
  ordinary import/export directories, lookup/IAT entries, ordinals, and forwarders.
- System V gABI 4.2 [sections](https://gabi.xinuos.com/v42/elf/03-sheader.html),
  [string tables](https://gabi.xinuos.com/v42/elf/04-strtab.html), and
  [symbol tables](https://gabi.xinuos.com/v42/elf/05-symtab.html).
- Arm [ELF32 symbol values](https://github.com/ARM-software/abi-aa/blob/main/aaelf32/aaelf32.rst#553symbol-values),
  consulted 2026-11-28, for the Thumb state bit.
- Apple XNU at `43a90889846e00bfb5cf1d255cdc0a701a1e05a4`:
  [loader.h](https://github.com/apple-oss-distributions/xnu/blob/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/EXTERNAL_HEADERS/mach-o/loader.h)
  and [nlist.h](https://github.com/apple-oss-distributions/xnu/blob/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/EXTERNAL_HEADERS/mach-o/nlist.h).

The source text, upstream implementations, and proprietary HIEW material were
not copied. The [reuse policy](../references-and-reuse.md) and dependency/license
inventory continue to apply; this slice adds no dependency or upstream notice.

Generated [PE](../../crates/hiewbie-core/src/symbols/pe_tests.rs),
[ELF](../../crates/hiewbie-core/src/symbols/elf_tests.rs), and
[Mach-O](../../crates/hiewbie-core/src/symbols/macho_tests.rs) fixtures exercise
the supported widths/orders, aliases and unresolved values, malformed counts,
indices, strings and extents, mapping/overflow rejection, and resource limits.
A sparse fat64 source places its selected member beyond 4 GiB while requiring
only bounded reads. [Shared tests](../../crates/hiewbie-core/src/symbols/tests.rs)
cover reader budgets, generation checks, records, notes, and rejected navigation.
The common [fixture generators](../../tests/fixtures/symbol_images.rs) supply
application/frontend scenarios without distributing foreign executable binaries.
The [shared navigation tests](../../crates/hiewbie-core/src/symbol_navigation_tests.rs)
cover lazy loading, current logical bytes, records, failed destinations and
generation refresh. [CLI](../../crates/hiewbie/tests/symbol_cli.rs) and
[terminal](../../crates/hiewbie/src/terminal/symbol_tests.rs) regressions verify
bounded escaped output and contextual key routing. The generated
[PTY scenario](../../scripts/pty_smoke.py) and
[recording](../evidence/symbol-navigation.cast) follow an IAT slot, a definition
and an unresolved forwarder's record, then verify exact saved bytes and terminal
restoration.

These tests provide generated-fixture and local command evidence. Native runtime
checks, cross-target CI, browser execution, and original-HIEW differential
observations remain separate evidence categories under the
[development workflow](../development-workflow.md) and
[release gates](../build-and-release.md). This decision does not declare those
gates passed or M2 complete.

The affected contracts are FMT-003--006 and FMT-012--018; ADDR-001--006;
IO-001--003; EDIT-001/011--013; and KEY-001/002/006. Existing architecture,
legacy-format, assembly, search, reference-analysis, and host-matrix requirements
remain in force.
