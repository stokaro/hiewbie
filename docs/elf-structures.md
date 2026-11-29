# ELF sections and relocation records

The portable ELF reader exposes program headers, section headers, ordinary
REL/RELA records, section-backed RELR, and dynamic tags in ELF32/ELF64
and both data byte orders. The native header **T** dialog and `--structures` consume the same
bounded records from the current logical document. This implements the section
and relocation scope of [#62](https://github.com/stokaro/hiewbie/issues/62).
FMT-004 remains Partial while compressed content decoding and additional
relocation encodings are pending.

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

The existing checked ELF layout resolves extended program and section counts,
the section-name table index, and `SHN_XINDEX` symbol dependencies. Escaped header
counts and the section-name index retain their exact source fields in section
header zero; the original sentinel bytes remain inspectable in the ELF header.
Symbol XINDEX values come from the linked SHT_SYMTAB_SHNDX table. A resolved large section index is
an ordinary index even when its numeric value overlaps the 16-bit reserved
range. Invalid strides, arithmetic overflow and table extents cannot create
out-of-file reads.

Program records retain their type, flags, addresses, sizes and exact header
range. PT_LOAD remains the authority for linked virtual-address translation;
other program-header payloads are raw stored ranges, not extra load mappings.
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
| SHF_COMPRESSED or GNU `.zdebug` | Header and raw compressed payload through a separate `.Compressed` record; no decoded content destination |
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
REL reads the stored field only after the complete affected span is checked;
it retains the raw bits and the applicable scalar interpretation. ARM PREL31
uses its 31-bit signed field. Dynamic types whose formulas ignore or fix the
addend say so. A relocation with no write, such as NONE, has no affected-byte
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
addresses. Follow the tag's raw record with **R**. Use header **F7** or
`--imports` for interpreted symbol destinations.

The symbol reader validates dynamic metadata through unique file-backed
`PT_LOAD` ranges and separates ordered `DT_NEEDED` declarations, GNU version
records, declared symbol definitions, and relocation pointer slots. The symbol
row reports the relocation source range for supported slots. This path
qualifies `GLOB_DAT` and `JUMP_SLOT` for i386, x86-64, ARM ELF32 and AArch64
ELF64, plus `JUMP_SLOT` for RISC-V. A slot's contents can change at runtime.
IFUNC results, interposition, and loader bias remain unresolved.

Inspection checks at most 512 dynamic tags, 16,384 symbol records, 65,536
hash buckets or bloom words per table, 65,536 relocation records, and 4,096
version records and auxiliaries combined. Symbol inspection has an 8 MiB
read budget, a 4 MiB retained-text budget, and a separate bound of 2,097,152
dynamic mapping comparisons. Overlapping or zero-fill mappings cannot supply
file spans. Explicit compression and recognizable GNU legacy markers exclude
their stored bytes from interpreted targets. Independent loader tables remain
available when only optional section-name metadata is unavailable.

The generated [width/order matrix](../crates/hiewbie-core/src/symbols/elf_dynamic_tests.rs)
asserts paired inventories, exact source and target offsets, corrupt hashes,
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
logical or decompressed section destinations are not inferred.

### Qualified scalar types

The implementation qualifies the following data-field families. Type numbers
outside this set remain exact raw records with an unsupported explanation.
Instruction relocation sequences, COPY's symbol-sized writes, TLS descriptors
and other loader-specific effects are not guessed from a pointer width.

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

### RELR

SHT_RELR is interpreted for ET_EXEC/ET_DYN only. Each direct address and each
set bitmap bit has a separate affected-byte record whose source is the exact
encoded word. Direct addresses must be even; they need not be pointer-aligned
or monotonically increasing. An empty bitmap advances the cursor without
inventing a patch. A bitmap preceding an address, arithmetic overflow or an
unbacked destination remains diagnosable without losing raw provenance.

RELR is section-backed here. Discovery through dynamic tags without section
headers belongs to [#63](https://github.com/stokaro/hiewbie/issues/63).

## Compression decision

The reader recognizes gABI compression metadata (ZLIB, ZSTD or unknown numeric
algorithm) and GNU legacy `.zdebug` headers. It exposes the compression header
as the source and the checked compressed payload as the raw target of
`Section[n].Compressed`. Its status explicitly says decompression is unsupported.
A section's logical size or a relocation's decoded offset never becomes an
offset into that payload.

The current gABI permits SHF_COMPRESSED with SHF_ALLOC in ET_REL, while forbidding
that combination in ET_EXEC/ET_DYN and forbidding compressed SHT_NOBITS. GNU
legacy ZLIB headers use a fixed 12-byte header with a big-endian uncompressed
size regardless of ELF class and EI_DATA. Invalid compression headers retain a
local diagnostic and their section-header provenance.

Bounded decoding, logical-view provenance, cache invalidation, zlib/zstd resource
caps and independent decompression oracles are required in
[#148](https://github.com/stokaro/hiewbie/issues/148). This explicit follow-up is
the compression decision allowed by #62; it does not promote FMT-004 to complete.

## Bounds and failure behavior

The layout allows at most 131,072 entries in each extended header table.
Inactive NULL entries do not exhaust the structure list merely to reach a
valid high index. Retained output is independently capped at 4,096 structure
records, 32,768 numeric fields, 4,096 regions, 256 notes and 1,024 bytes per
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
- [Portable fuzz replay](fuzzing.md) checks actual reads, retained limits, spans
  and raw-byte identity for valid and malformed compact seeds in native/WASM
  handlers. Large extended fixtures are ordinary regression tests, not falsely
  labelled compact fuzz seeds.

All fixtures and implementation are original MIT-licensed code. Primary
specifications and consulted source licenses are recorded in
[References and reuse](references-and-reuse.md#elf-section-and-relocation-references).
