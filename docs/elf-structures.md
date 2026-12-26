# ELF sections and relocation records

The portable ELF reader exposes program headers, section headers, ordinary
REL/RELA records, section-backed RELR, and dynamic tags in ELF32/ELF64
and both data byte orders. The native header **T** dialog and `--structures` consume the same
bounded records from the current logical document. This implements the section
and relocation scope of [#62](https://github.com/stokaro/hiewbie/issues/62).
The [FMT-004 ledger](compatibility-status.md#fmt) tracks the implemented
scope. The tables below distinguish decoded relocations from raw records.

```sh
hiewbie --headers program.elf
hiewbie --structures object.o
hiewbie --structures --structure-page 1 program.elf
```

In the native structure dialog, **Enter** follows the selected target and **R**
follows its metadata bytes. An unavailable target fails without changing the
cursor or interpretation context. The controls, paging and stale-selection
rules are defined in the shared [structure-record contract](format-records.md).
They are additive hiewbie behavior, not a claim of original HIEW screen parity.

## Header and section interpretation

The class and byte order determine the layout. Unusual `EI_VERSION` and
`e_version` values remain visible in the header and add coverage notes.
They do not disable otherwise valid mappings, tables, symbols or header
editing. Unknown classes and byte orders still fail the checked parse.

The program and section table entry sizes are 32 and 40 bytes for ELF32,
56 and 64 bytes for ELF64. A zero size is also normal for an empty table.
Other sizes appear in red in the header. Each note names the field, its
stored size and the expected size. After HIEW's
[open alerts](ux-deviations.md#hdr-22), the status row explains the
affected field. A larger entry retains its stored stride. An undersized
entry cannot supply a row in a nonempty table. A bad program table
requires the tolerant header view. A bad section table leaves the checked
program mappings available.

The existing checked ELF layout resolves extended program and section counts,
the section-name table index, and `SHN_XINDEX` symbol dependencies. Escaped header
counts and the section-name index retain their exact source fields in section
header zero. The corresponding `Encoded` rows link to the original two-byte
fields in the ELF header. Symbol XINDEX values come from the linked
SHT_SYMTAB_SHNDX table. A resolved large section index is an ordinary index even
when its numeric value overlaps the 16-bit reserved range. Invalid strides, arithmetic overflow and table extents cannot create
out-of-file reads.

| Group | Common fields and raw limits |
| --- | --- |
| ELF identification | `Magic`, `Class`, `Data`, `IdentificationVersion`, `OsAbi`, `AbiVersion`, and `IdentificationPadding`. Magic and padding display bytes in file order. ABI selectors and padding are shown as stored values. |
| ELF file header | `Type`, `Machine`, `HeaderVersion`, `Entry`, `Flags`, `HeaderSize`, both table offsets, entry sizes and counts, and `SectionNameIndex`. Every machine reports the stored flags. ARM BE8 keeps its linked ELF32 interpretation. Sizes and strides are checked before traversal. |
| Program header | `Type`, `Flags`, `Offset`, `VirtualAddress`, `PhysicalAddress`, `FileSize`, `MemorySize`, `Alignment`. `PT_LOAD` supplies mappings. Other program types retain checked payload ranges where available. |
| Section header | `Name` index, `Type`, `Flags`, `Address`, `Offset`, `Size`, `Link`, `Info`, `Alignment`, `EntrySize`. Vendor-specific flag bits and unknown section types retain their stored values. |

The native Alt+F4 Fields list and paged `--headers` output share these values and
file spans. The header's F4 PrgTbl and F6 SecTbl show the same stored values in
HIEW 8.63's columns, including inactive `SHT_NULL` entries after the first. The field budget covers every retained program and section record.
All eight fields of a checked PT_LOAD remain available even if the structure
list fills before that program header. At the record limit, omitted non-load
headers and damaged load headers remain in the raw table. The inspection
reports incomplete coverage.
[System V ELF header layout](https://gabi.xinuos.com/v42/elf/02-eheader.html) ·
[Program header layout](https://gabi.xinuos.com/elf/07-pheader.html#program-header-entry) ·
[Section header layout](https://gabi.xinuos.com/elf/03-sheader.html).

A malformed section-table stride, extent, or zero entry leaves program records,
checked load mappings and the entry point available. `ELF.SectionTable` shows
the reason and links to the stored `e_shoff` field without offering a table
target. A malformed section-name index leaves the section payloads available
and exposes the index bytes as `ELF.SectionNameTable`. Loader-backed symbols
can still come from a valid PT_DYNAMIC table. If the ELF header uses extended
program numbering, section zero must be readable and valid because it supplies
the program count.

Program records retain their type, flags, addresses, sizes and exact header
range. PT_LOAD supplies linked virtual-address translation. Other types
expose checked stored payloads in the file address domain.

A damaged PT_LOAD retains its header record and stored fields within the
record budget. File or virtual claims connected to the damage through
overlapping load ranges cannot supply a VA translation or a structure
destination. The raw header remains reachable with **R**. Any declared bytes
still inside the file appear as declared file data in the range map unless
another checked claim gives them a more specific classification. Independent
entry, load, section, and dynamic records remain inspectable. A reference scan
can return checked hits and report that the image coverage is incomplete.

Section records retain names, numeric type and flags, address, offset, size,
link, info, alignment and entry size. Link and info meanings depend on section
type. Names have their own bound and malformed optional names/links produce
local diagnostics without erasing unrelated header records.

| Section state | Meaning of navigation |
| --- | --- |
| Ordinary stored section | Its complete checked raw file span |
| ET_REL section | Raw section bytes; `sh_addr` does not supply a linked VA |
| SHT_NULL or an empty section | Section zero retains numbering metadata; other inactive NULL entries may be omitted. No fabricated payload |
| SHT_NOBITS | Declared memory/zero-fill; no initialized file bytes |
| SHF_TLS with stored bytes | Raw TLS initialization template; no process-specific TLS address |
| SHF_COMPRESSED or GNU `.zdebug` | Header and raw compressed payload through a separate `.Compressed` record, plus an optional read-only logical destination |
| Unknown section type | Numeric type, flags, exact header and checked declared raw span; payload semantics remain unsupported |

## Three distinct relocation destinations

For a relocation in section 3 at index 0, the result can expose the following
records. Values are independent of display order or filtering of named symbols.

| Record and action | Destination |
| --- | --- |
| `Relocation[3:0]`, R | Exact `Elf32/64_Rel` or `Elf32/64_Rela` source bytes |
| `Relocation[3:0]`, Enter | Complete checked field affected by the qualified relocation type |
| `Relocation[3:0].Symbol`, Enter | Exact raw `Elf32/64_Sym` entry identified by `r_info`; this is not the symbol's definition or eventual runtime address |
| `Relocation[3:0].Symbol`, R | The relocation record that contains that dependency |

The detail retains `r_offset`, raw `r_info`, qualified type, raw symbol index,
affected width and addend interpretation. RELA has an explicit signed addend.
REL reads the stored field after checking the complete affected span and
retains its raw bits and signed interpretation. ARM PREL31 uses its 31-bit
signed field. Dynamic types report addends that are ignored or fixed. A relocation with no write, such as NONE, has no affected-byte
target but may retain its raw symbol dependency.

ABS, COMMON, undefined and TLS symbols remain distinguishable in the detail.
They do not acquire a load address through symbol navigation. A relocation
*into* stored TLS initialization bytes can still have a checked raw target;
this is separate from interpreting a TLS symbol value. Unnamed symbol entries
and symbol zero use their original table indices. XINDEX lookup uses the
correct linked SHT_SYMTAB_SHNDX table, including high indices.

### Loader metadata

The structure list records the exact tag and value bytes through the first
`DT_NULL` in `PT_DYNAMIC`. Unknown tags and the raw records preceding an
invalid terminator remain inspectable. Tag values can be counts, offsets, or
addresses. Follow the tag's raw record with **R**. Use `--imports` for
interpreted symbol destinations.

Header **F7** opens the [Need library list](commands.md). It starts with
the interpreter path, bounded by the stored `PT_INTERP` range and the
symbol name limit. The list preserves `DT_NEEDED` order and each readable
name even if another string index is bad. Without `PT_DYNAMIC`, it can
read an uncompressed, terminated `SHT_DYNAMIC` for display. An index or
bad-pointer label never supplies a dependency or a navigation target.

The symbol reader validates dynamic metadata through unique file-backed
`PT_LOAD` ranges and separates ordered `DT_NEEDED` declarations, GNU version
records, declared symbol definitions, and relocation pointer slots. The symbol
row reports the relocation source range for supported slots. This path
qualifies `GLOB_DAT` and `JUMP_SLOT` for i386, x86-64, ARM ELF32, and AArch64
ELF32 and ELF64, plus `JUMP_SLOT` for RISC-V. AArch64 ELF32 uses P32
relocation types 181 and 182 and requires a complete four-byte slot aligned
to four bytes in a unique mapping. If two symbols claim the same slot,
Imports leaves both destinations unavailable and reports each symbol record and
its checked relocation source. A section-backed P32 `JUMP_SLOT` record
preserves the stored resolver value and reports a zero implicit addend for
REL. For RELA the record preserves its explicit addend and notes the
platform-defined use. A slot's contents can change at runtime. IFUNC
results, interposition, and loader bias remain unresolved.
[Arm ELF ABI dynamic relocations](https://github.com/ARM-software/abi-aa/blob/2025Q1/aaelf64/aaelf64.rst#dynamic-relocations)

Inspection checks at most 512 dynamic tags, 524,288 symbol records, 2,097,152
hash buckets or bloom words per table, 2,097,152 relocation records, and 4,096
version records and auxiliaries combined. Symbol inspection has a 128 MiB
read budget, a 128 MiB retained-text budget, and a separate bound of 2,097,152
dynamic mapping comparisons. Overlapping or zero-fill mappings cannot supply
file spans. Explicit compression and recognizable GNU legacy markers exclude
their stored bytes from interpreted targets. Independent loader tables remain
available when only optional section-name metadata is unavailable.

The generated [width/order matrix](../crates/hiewbie-core/src/symbols/elf_dynamic_tests.rs)
asserts paired inventories, exact source and target offsets, both P32 byte orders and addend layouts, corrupt hashes,
terminators and versions, stale model rejection, and bounded reads with
metadata above 4 GiB. The [CLI fixture](../crates/hiewbie/tests/symbol_cli.rs)
also checks the same slot and raw-region distinctions through normal commands.

### Address domains

For **ET_REL**, `sh_info` identifies the affected section and `r_offset` is an
offset in that section. The complete field must fit its checked stored span.
The symbol's value and the section's `sh_addr` do not determine this location.

For **ET_EXEC and ET_DYN**, `r_offset` is a link-time VA. The full affected field
must map uniquely through stored PT_LOAD bytes. If the relocation also names a
target section, that section and the load mapping must agree. Zero-fill,
ambiguous mappings, overflows and compressed logical offsets have no physical
destination. No runtime load bias, symbol resolution or relocation application
is performed.
Without an affected-section link, mapped targets follow PT_LOAD backing;
an explicit compressed target uses the checked decoded section and its logical offset.

Following an A32 or Thumb-2 literal branch checks the full slot against the
linked image's dynamic relocation tables on demand. A symbol-zero
R_ARM_RELATIVE uses the preferred address in the REL word or the RELA addend.
RELR uses the stored word. The least significant bit selects Thumb state.
The destination must back a complete minimum instruction span and agree
with any applicable mapping symbol. ARM FDPIC may have different load
adjustments per segment and requires runtime segment state.
[Arm ELF32 dynamic relocation rules](https://github.com/ARM-software/abi-aa/blob/main/aaelf32/aaelf32.rst#dynamic-relocations)

The reference scan checks the same dynamic write widths when it combines
section-backed and loader-sourced pointers. A known write can rule out a
pointer even when only the intersecting part of the write has file bytes.
An unknown write width rules out candidates whose ranges extend past the
write address. Unaffected results keep their exact bytes and record
provenance. A malformed loader table with no established write bounds can
make the whole relocation inventory unavailable. In both cases the scanner
can still find instruction references and reports incomplete metadata.
[ELF gABI relocation rules](https://gabi.xinuos.com/elf/06-reloc.html)

### Qualified scalar types

The following table covers scalar data-field relocations. Unqualified types
retain their raw records and report the unsupported interpretation. COPY's
symbol-sized writes, TLS descriptors, and other loader-specific effects require
their own width and address checks.

| Machine | Scalar families |
| --- | --- |
| i386 | NONE; 32/PC32; 16/PC16; 8/PC8; GLOB_DAT, JMP_SLOT, RELATIVE |
| x86-64 | NONE; 64/PC64; 32/32S/PC32; 16/PC16; 8/PC8; GLOB_DAT, JUMP_SLOT, RELATIVE |
| ARM ELF32 | NONE; ABS32, REL32, ABS16, ABS8, PREL31; GLOB_DAT, JUMP_SLOT, RELATIVE |
| AArch64 ELF64 | Both NONE encodings; ABS64/32/16 and PREL64/32/16; GLOB_DAT, JUMP_SLOT, RELATIVE |

The exact table is in
[`relocations.rs`](../crates/hiewbie-core/src/formats/elf/relocations.rs).

For x32 (ELF32 with EM_X86_64), dynamic wordclass fields use four bytes,
R_X86_64_64 still uses eight, and the LP64-only R_X86_64_PC64 is unsupported.
Data byte order follows EI_DATA. Qualifying a scalar field does not establish
instruction decoding for every class/order combination. Unknown machine
layouts retain raw `r_info` rather than inventing a symbol index; MIPS64's
special encoding is not treated as the generic ELF64 layout.

### AArch64 instruction relocations

The ELF64 structure list recognizes `LD_PREL_LO19`, `ADR_PREL_LO21`,
`ADR_PREL_PG_HI21`, `ADR_PREL_PG_HI21_NC`, `TSTBR14`, `CONDBR19`,
`JUMP26`, and `CALL26`. It also recognizes the low-12 relocations for
ADD and 8-, 16-, 32-, 64-, and 128-bit loads and stores, plus the GOT
page and 64-bit GOT load relocations. Each row checks the aligned
four-byte place and the instruction family. Load and store checks use
the memory operand width, including sign-extending integer loads and
SIMD transfers. Enter follows the validated instruction and **R** follows the exact
relocation entry. The symbol dependency remains separately selectable. A
mismatched opcode, truncated place, or ambiguous mapping leaves the raw
entry available and reports why instruction navigation is unavailable.

AArch64 ILP32 uses ELF32 and its separate `R_AARCH64_P32_*` type numbers.
The structure list checks the PC-relative literal, address, and branch
families, ADD and the five scaled low-12 storage widths, and the GOT page
and 32-bit GOT load relocations. The latter requires an unsigned-offset
`LDR W` instruction. Raw ELF32 relocation and symbol records keep their
class-specific widths. Runtime ILP32 loader binding remains outside this
instruction inventory.

ELF fields and explicit RELA addends follow the file's declared byte order.
Instructions are read as little-endian in either order. REL derives the
signed addend from the encoded immediate and applies its scale where required.
For ADRP, the 21-bit field remains unscaled, as specified by AAELF64. These
records expose link-time patch locations in relocatable objects and in linked
images with retained relocation sections. Symbol resolution, veneers, and loader
writes belong to separate analysis.
[Arm ELF64 relocation and addend rules](https://github.com/ARM-software/abi-aa/blob/2025Q1/aaelf64/aaelf64.rst#572-addends-and-pc-bias)

### RELR

SHT_RELR is interpreted for ET_EXEC/ET_DYN only. Each direct address and each
set bitmap bit has a separate affected-byte record whose source is the exact
encoded word. Direct addresses must be even; they need not be pointer-aligned
or monotonically increasing. An empty bitmap advances the cursor without
inventing a patch. A bitmap preceding an address, arithmetic overflow or an
unbacked destination remains diagnosable without losing raw provenance.

RELR is section-backed here. Discovery through dynamic tags without section
headers belongs to [#63](https://github.com/stokaro/hiewbie/issues/63).

## Compressed sections

ELF32 and ELF64 use the declared byte order for the gABI compression header.
GNU legacy `.zdebug` uses a 12-byte header with a fixed big-endian length.
Explicit `SHF_COMPRESSED` selects the gABI header when both markers appear.
Eligible allocated sections in ET_REL may be compressed. Linked allocated
sections and SHT_NOBITS cannot supply a decoded view.

Use **D** in the structure or symbol list to open the read-only logical view
at the checked destination. **Shift+D** opens the logical source when both are
available. **R** follows physical provenance, including the compression header
when the selected row came from decoded metadata. The logical view shows the
section header, compression header, and stored payload file ranges separately
from its `L+` offsets. Use Up/Down, PgUp/PgDn, Home/End, and Esc to return to the
original selection. The headless equivalent is
`hiewbie --elf-section INDEX --section-page PAGE file.o`; both numbers are
decimal and pages contain up to 256 bytes.

The portable core consumes one zlib stream or Zstandard frame. It verifies
declared length, exact stored extent, and checksums when the format supplies
them. Trailing bytes, concatenation, unknown algorithms, invalid headers and
truncated streams produce explicit errors. Dictionary-based and skippable
Zstandard frames are outside this profile. A section decode accepts up to
8 MiB of stored bytes and 8 MiB of decoded bytes with an 8 MiB Zstandard window
limit. The job uses at most 16,384 steps. Each step reads up to 64 KiB, processes
a bounded zlib input/output chunk, or advances one Zstandard block and drains up
to 64 KiB. Esc drops the pending job and the terminal publishes bytes only after
validation. File edits and save/reopen invalidate older jobs and views.

Section names, symbol strings and records, extended symbol indices, and
relocation records use the same checked decoder for compressed metadata.
A format or symbol inspection separately limits related metadata to 16 decoded
sections, 2 MiB in each direction, and 16,384 decode steps in total. Malformed,
short-read, or over-budget optional metadata leaves the raw source and
independent valid tables available with a precise unavailable-data note.
ET_REL relocation fields inside compressed sections remain section-relative
logical locations. An implicit addend can be read from its validated decoded
field. Raw file navigation, patch, and save use only original document positions.
Decoded contents have no edit or recompression command.

Native executable and symbol inspection run outside the input loop. An
inspection that takes more than 150 milliseconds shows a window with `Esc` in its
border, and only then Esc cancels it. Esc is
checked before and after each bounded compressed-metadata operation and again
during the terminal's final event drain. The decoder publishes only a complete
uncanceled result whose document revision, selected member, and interpretation
still match. Cancellation or an intervening edit, Undo, file switch, or
interpretation change preserves the previous analysis, cursor, marked range,
pending bytes, and history. Retry starts from the source bytes and can publish
normally. Headless `--structures` and `--symbols` use the same readers and
budgets on the same generated input.

The generated fixtures cover both ELF widths and byte orders, gABI zlib and
zstd, and GNU legacy. Python's zlib and the Zstandard CLI supply independent
compressed-stream oracles. The portable fuzz replay includes decoded metadata
and verifies that inspection preserves the stored file bytes.
[Core regressions](../crates/hiewbie-core/src/compressed_section_tests.rs)
[CLI tests](../crates/hiewbie/tests/elf_logical_cli.rs)
[Terminal tests](../crates/hiewbie/src/terminal/logical_section_tests.rs)

## Bounds and failure behavior

The layout allows at most 131,072 entries in each extended header table.
Inactive NULL entries do not exhaust the structure list merely to reach a
valid high index. Retained output is independently capped at 4,096 structure
records, 73,751 numeric fields, 4,096 regions, 256 notes and 1,024 bytes per
record/detail string. Section-name input is capped at 256 bytes. Record and
numeric-field caps preserve already retained metadata and add omission notes
while note capacity remains; diagnostics themselves are capped. Exceeding the
load-region cap fails format interpretation and leaves raw document access
available.

Ordinary format inspection retains the 1 MiB cumulative read limit. Large
program tables retain their 8 MiB phase limit; combined extended program/section
inspection has a 16 MiB cumulative ceiling. Batched large-table reads include
declared padding in their cost. Relocation scanning/RELR expansion has an
independent 4,096-unit work limit. These bounds apply even with short reads,
sparse virtual files and malformed counts. Extended-symbol lookups are indexed
instead of rescanning the full section inventory for every relocation.

Optional metadata failures leave unrelated headers, raw document access and
ordinary symbol inspection available. All records are tied to the document
generation and selected image; byte changes, undo/redo, discard and image
changes invalidate old selections. Following a record alone changes no bytes.

## Verification

- [Generated fixtures](../tests/fixtures/elf_structures.rs) have fixed independent
  offsets in both classes/orders, true high section indices, REL/RELA, RELR,
  explicit symbol categories and both compression-header conventions.
- [Parser regressions](../crates/hiewbie-core/src/formats/elf_structure_tests.rs)
  cover qualified types, malformed metadata and bounded work.
- [Shared navigation regressions](../crates/hiewbie-core/src/elf_structure_navigation_tests.rs)
  distinguish source/target/symbol bytes, ET_REL/EXEC/DYN, unavailable targets,
  TLS templates and stale selections.
- [Native CLI and persistence tests](../crates/hiewbie/tests/elf_structures_cli.rs)
  check inspection, exact patch/undo/redo/save/reopen and untouched bytes.
- The real [PTY scenario](../scripts/pty_smoke.py), recorded in
  [elf-structures.cast](evidence/elf-structures.cast), checks rejected navigation
  without cursor movement and exact full-file comparisons after four saves.
- The cancellation replay (`scripts/pty_smoke.py --only-elf-metadata-cancel`)
  cancels the first inspection of a file with 131,000 section headers and the symbol
  inspection of a file with 400,000 symbols, each in its window, and repeats both. It
  also compares a file with compressed metadata with its headless structures and symbols,
  and verifies unchanged bytes and modification times. The
  [recording](evidence/elf-metadata-cancel.cast) shows the first inspection.
- [Portable fuzz replay](fuzzing.md) checks actual reads, retained limits, spans
  and raw-byte identity for valid and malformed compact seeds in native/WASM
  handlers. Large extended fixtures are ordinary regression tests, not falsely
  labelled compact fuzz seeds.

All fixtures and implementation are original MIT-licensed code. Primary
specifications and consulted source licenses are recorded in
[References and reuse](references-and-reuse.md#elf-section-and-relocation-references).
