# ADR 0004: select bounded executable readers and portable instruction decoders

Status: accepted for the first M2 analysis slice, 2026-11-28. This decision
covers the initial readers and decoders. [ADR 0006](0006-text-assembler-selection.md)
records the text assembly path.

## Constraints

The complete [format and instruction contract](../compatibility.md) and
[host matrix](../build-and-release.md) remain required. A backend's advertised
instruction coverage is not equivalent to a hiewbie capability. Decoding,
textual assembly, address mapping, branch/reference analysis, and browser
availability have separate acceptance criteria.

The editor inspects arbitrary bytes, including incomplete files and pending
edits. Analysis must use bounded reads, preserve raw editing after errors, and
keep file offsets distinct from addresses in the inspected program. Neither the
host architecture nor the host byte order selects the program interpretation.

## Decision

Keep executable metadata, address mapping, decoder adapters, and analysis
commands in `hiewbie-core`, shared by terminal and headless callers. The format
readers are independently written Rust code with no additional parser dependency.
Instruction decoding uses three exact-pinned Rust packages:

| Package | Version | Selected role | License |
| --- | --- | --- | --- |
| `iced-x86` | `=1.23.0` | x86 16/32/64-bit decode, Intel formatting, and direct near-branch metadata | MIT |
| `yaxpeax-arm` | `=0.5.0` | ARM, Thumb, and AArch64 decode and formatting | 0BSD |
| `yaxpeax-arch` | `=0.3.4` | Decoder traits, byte reader, and instruction lengths | 0BSD |

Defaults are disabled for all three packages. The initial decode-only slice
selected `std`, `decoder`, `intel`, and `instr_info` for iced-x86, `std`, `fmt`,
and `non-exhaustive-enums` for yaxpeax-arm, and `std` for yaxpeax-arch. The
current workspace also enables iced-x86 `encoder` and `op_code_info` for the
reviewed textual assembly in [ADR 0006](0006-text-assembler-selection.md).
The [dependency inventory](../dependencies.md) records the current features,
source commits, archive provenance, transitive packages, and license files.
The engines are used through their pinned packages.

### Executable readers and address domains

Focused readers establish the minimum metadata needed for headers, mapped
addresses, entry navigation, and code interpretation:

This table describes the eager `formats` layer selected by this decision.
[ADR 0005](0005-symbol-navigation.md) subsequently adds separate, lazy
symbol/import/export readers. [Format records](../format-records.md) subsequently
adds bounded eager Mach-O/TE structure and relocation metadata. Full symbol-table
enumeration stays on demand; relocation references read only the bounded names
and records they require. Malformed lazy symbol metadata does not discard usable
header mappings.

| Container | Implemented scope | Remaining limits |
| --- | --- | --- |
| PE32 / PE32+ | DOS and PE identification, COFF and optional headers, section descriptors, preferred image base, entry RVA, and file-backed mappings | Data-directory bounds are checked, but imports, exports, relocations, and other directory contents are not interpreted. DOS MZ, NE, LE, and LX remain outside this reader's supported scope |
| ELF32 / ELF64 | Both byte orders, extended counts/indices, program/section records, `PT_LOAD` mappings, entry, REL/RELA scalar relocations and section-backed RELR | [ELF coverage](../elf-structures.md) separates raw, symbol-record and affected-byte destinations. Compressed payload decoding and sectionless dynamic loader metadata remain open. On-demand symbol coverage is in [ADR 0005](0005-symbol-navigation.md). |
| Thin Mach-O32 / Mach-O64 | Little- and big-endian headers, every bounded raw load-command record with status, sections/flags, `LC_MAIN` and baseline `LC_UNIXTHREAD`, `SG_HIGHVM`, object section mappings and relocation records | Unknown commands/types remain explicit; loader-dependent dynamic relocation destinations and dyld bindings/chained fixups are not resolved; relocations are never applied |
| Universal Mach-O | 32- and 64-bit fat descriptors, slice validation, selection, and translation to global file offsets | Only a selected thin Mach-O member is parsed. Nested fat containers and non-Mach-O members are unsupported |
| TE / TE64 | Common 40-byte header, explicit recognized machine width, checked stripped-prefix bias, entry/sections, relocation/debug records and complete target spans | Unknown machines/types remain visible; CodeView fixed headers do not load PDBs; no PE reconstruction, symbol tables or relocation application |

Universal files default to slice index zero, in file-table order. The selected
slice and available descriptors remain visible, and callers can select another
index. This result is deterministic across hosts; it does not prefer the machine
running hiewbie.

`FileOffset`, `VirtualAddress`, `Rva`, and `SliceOffset` are separate types.
Translation uses checked arithmetic and explicit errors for unmapped, zero-fill,
ambiguous, or out-of-range addresses. Overlays and raw alignment padding do not
acquire invented virtual addresses. Metadata retains the backing byte ranges of
displayed fields so navigation lands on actual file bytes. The generated fixture
suite covers both widths, both relevant data byte orders, malformed extents,
overlapping mappings, fat selection, truncations, and a sparse terabyte source.

Metadata is derived from the current logical document, including pending edits,
and guarded by its generation. Editing, undoing, or discarding bytes invalidates
stale interpretation. The parsed machine is separate from an explicit decoder
override. PE Thumb/ARMNT machine values infer Thumb directly; generic ARM metadata
can use an odd entry address to indicate Thumb. Automatic ARM ELF32 Decode
loads the existing bounded symbol reader on demand. A checked section becomes
half-open spans from its local `$a`, `$t`, and `$d` symbols. Decode switches mode
at those boundaries and displays `$d` bytes as data. A manual mode uses the
chosen decoder throughout. A stripped or unqualified section falls back to
its other mode hints. See [Arm ELF ABI](https://github.com/ARM-software/abi-aa/blob/main/aaelf32/aaelf32.rst#mapping-symbols).

### Decoder contract and progress

`decode_one` takes bytes, a typed virtual address, an explicit `DecodeMode`, and
instruction endianness. Supported mode names are `x86-16`, `x86-32`, `x86-64`,
`arm`, `thumb`, and `aarch64`. Its result contains the consumed raw bytes,
instruction length, bounded text, status, and an optional direct target with its
destination mode.

An empty input returns no row. Every nonempty input makes positive progress,
including a truncated tail or an encoding the backend rejects. Fallback consumes
one byte for x86, up to two for Thumb, and up to four for ARM/AArch64, limited by
the available input. Status distinguishes `Decoded`, `Unknown`, `Truncated`, and
`Unsupported`. A checked `$d` region yields `Data` with its raw bytes.
`Unknown` means unknown or rejected by the selected backend; it
does not prove that the bytes are invalid for every CPU revision.

ARM and Thumb accept little-endian and BE32 instruction storage. The adapter
normalizes BE32 by swapping each A32 word or each Thumb halfword for the backend.
Decode rows and fallback diagnostics retain the stored bytes. Automatic ARM
ELF32 selection uses little-endian instruction storage when a linked image has
`EF_ARM_BE8`. Its headers and data still use the ELF byte order. An explicit
instruction order overrides metadata. A64 automatically selects little-endian
instructions with either container data order. An explicit big-endian override
for x86 or A64 produces `Unsupported` rows with the stored bytes.
[Arm ELF ABI](https://github.com/ARM-software/abi-aa/blob/main/aaelf32/aaelf32.rst)
[AArch64 Decode coverage](../aarch64-decode-coverage.md)

Decoding may start at an unaligned byte address for deliberate resynchronization
while inspecting a file. A recognized row does not assert CPU executability at
the supplied address. Thumb Decode carries IT conditions across instruction
rows and suppresses implicit flag-setting suffixes on the affected 16-bit
forms. Its shared analysis can recover state by decoding up to 18 contiguous
bytes from a known instruction start, including a declared Thumb entry or the
start of a checked `$t` span.
Without that evidence the first row reports unknown context. Changes to bytes,
interpretation, or synchronization clear retained boundaries. An ARM-to-Thumb
mode exchange starts with inactive IT state.

[Arm conditional execution](https://support.arm.com/documentation/den0013/0400/ARM-Thumb-Unified-Assembly-Language-Instructions/Instruction-set-basics/Conditional-execution)

### Direct targets and navigation

x86 direct near targets retain the decoder's architectural 16/32/64-bit address
semantics. DOS immediate far branches can use an unambiguous load relocation
and a file-backed destination. Other selectors and register-indirect targets
still need runtime state. The ARM/Thumb
adapter independently extracts direct-branch fields from the original bytes,
applies the ARM PC+8 or Thumb PC+4 bias, handles Thumb BLX PC alignment, and records
mode exchange. This avoids relying on inconsistent relative-operand biases in
the upstream formatter. The formulas were reviewed against LLVM's ARM
disassembler; no LLVM implementation was copied.

ARM/Thumb architectural PC arithmetic wraps modulo 2^32 when the supplied
starting address fits that address space. An out-of-domain starting address does
not produce an invented target. AArch64 target arithmetic uses checked signed
offsets in the `u64` address domain. ADR and literal references use the
instruction VA, and ADRP uses its 4 KiB page. File offsets and mappings
always use checked arithmetic.

Code rows stop at a mapping discontinuity. Branch following redecodes the current
logical bytes, resolves the target through the selected mapping, and then changes
location. Unmapped, ambiguous, and zero-fill targets cannot silently become file
positions. Return history restores both the prior file position and its
interpretation. These operations are shared application commands, independent
of terminal layout.

### Resource limits

| Resource | Limit |
| --- | --- |
| Bytes read during one format inspection | 1 MiB by default; ELF program tables above 4,096 entries have an 8 MiB phase limit, with a 16 MiB cumulative ceiling for extended program/section inspection |
| Entries in a format table | 4,096 by default, up to 65,535 DOS MZ relocations and 131,072 ELF header entries per table |
| Recorded numeric header fields | 32,768 by default, 41,014 for PE, up to 73,751 for ELF, up to 82,450 per thin Mach-O, plus up to 386 universal directory fields |
| Recorded Mach-O name fields | 12,288 in a separate budget, derived from the command and section limits |
| Eagerly formatted structure records / inspection notes | 4,096 / 256 |
| Record name, detail, or note text | 1,024 UTF-8 bytes per string |
| Load regions, including split zero-fill/header mappings | 4,096 |
| Universal Mach-O slices | 64 |
| Code rows requested from shared analysis | 256 |
| Input passed to a decoder for one row | 15 bytes maximum; 4 for ARM/Thumb/AArch64 |
| Formatted instruction text | 256 UTF-8 bytes |
| Return history and instruction-step history | 256 locations each |
| Headless disassembly output | 32 instructions |
| Headless header output | 64 items per category |
| Headless structure output | 64 records per explicit page, all notes |

PE reserves ten fields for each accepted section and a bounded allowance for
the fixed headers. The header mapping occupies one of the 4,096 load regions.

Mach-O reserves the numeric fields of its fixed header and each retained
command and section. Its auxiliary allowance covers thread states and
relocation words. Inline previews have a separate allowance of 32,768 fields
and up to 128 KiB of the remaining read budget.

ELF's escaped counts and section-name index are read from section zero, and
the resulting numeric fields link to the bytes that supplied their values.
Large program tables are read in bounded blocks, including padding. Their
unused `PT_NULL` entries consume read and entry budgets without creating
individual display rows. Extended section tables use the same batching policy;
inactive SHT_NULL entries preserve the high-index allowance without consuming
one display record each. Retained records and relocation scanning/RELR expansion
have independent limits and explicit omission notes. The numeric field budget
covers up to ten fields per retained record, plus the eight fields of a
validated PT_LOAD kept independently of the records. The load-region limit
bounds these additional headers.

These are application limits, not assertions about the largest valid executable
or every backend's complete internal implementation. Exceeding a reader limit
produces an explicit analysis error while raw file access remains available.

## Evidence behind the selection

The version-selection experiments ran with Rust 1.90.0 on Linux x86_64. Native
fixtures exercised x86 widths, AVX decoding, relative branches, the 4 GiB address
boundary, ARM/Thumb lengths and mode exchange, and AArch64 scalar/direct branches.
The same exact dependency graph compiled for `wasm32-unknown-unknown`. This is
compilation evidence; there is no browser frontend or browser execution result.
The complete native target and runtime gates remain those in
[build and release](../build-and-release.md).

iced-x86 1.22.0 includes an upstream Rust decoder fix for integer underflow when
crossing a 4 GiB boundary. A dedicated adapter regression keeps that behavior
covered; the [release notes](https://github.com/icedland/iced/releases/tag/v1.22.0)
record the upstream fix.

The initial yaxpeax ARM probe found a deterministic panic on word `0x4120ffd2`
(bytes `d2 ff 20 41`): permissive decoding constructed an out-of-range paired
register. Source inspection showed that the supported
`.allow_nonconforming(false)` setting validates those operands before register
construction. Production ARM and Thumb adapters require that strict setting.
Repeating the same 65,536 generated words and their short input tails passed;
the exact failing word is retained as a regression. No panic recovery or local
upstream patch is used as an input-validation mechanism.

Reproducible coverage is committed in
[format tests](../../crates/hiewbie-core/src/formats/tests.rs),
[instruction tests](../../crates/hiewbie-core/src/instructions/tests.rs), and
[shared analysis tests](../../crates/hiewbie-core/src/analysis_tests.rs).
Fixtures are generated or independently written; no proprietary executable
samples are required. Bounded corpus success is useful regression evidence,
not an exhaustive proof of decoder safety or ISA coverage.

## Capability gaps and alternatives

The selected yaxpeax-arm release does not enforce its revision selectors.
The adapter provides [nine architecture versions](../arm-revision-coverage.md)
from ARMv4T to ARMv8 with a table of the version of each encoding.
Unrestricted decoding remains the default. Generated fixtures verify integer,
media, hint, system, floating-point, SIMD, and branch-exchange instructions.
The supplements handle the known decoder gaps: A32 multiply, saturation, pack,
select, parallel arithmetic, endianness and processor state, preload, barriers
and divide, all scalar floating point, and the Armv8 SIMD classes. AArch64
SVE/SVE2 coverage remains a gap. Broader segmented x86 address resolution,
indirect targets, complete cross references, and the unimplemented executable
structures remain explicit work in the compatibility ledger. This selection
does not remove them from the baseline.

Capstone was considered using the Rust wrapper at commit
`f4ae71a22d2a159238e4cafc7762a32be9b17a93`. Its `capstone-sys` build script compiles
the C engine through `cc::Build`; the wrapper's MIT declaration does not replace
the engine's BSD and additional source notices. That route needs separate C
cross-compiler, sysroot, and WebAssembly packaging experiments. Its `arch_wasm`
feature names an inspected instruction architecture, not browser-host support.
It is not selected in this slice.

Goblin and other general executable parsers remain possible future choices if
broader structure support justifies a change. The initial mapping surface uses
focused readers with explicit budgets instead. The `object` crate's documented
trusted-input scope still requires an arbitrary-input assessment before adoption.

### Textual assembly

[ADR 0006](0006-text-assembler-selection.md) chooses a bounded, in-tree parser
with separate x86 and AArch64 encoders. Production encoding and integration
remain implementation work.

## Primary references

Format layouts and address rules were checked against:

- Microsoft's [PE format specification](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format)
  and [image machine constants](https://learn.microsoft.com/en-us/windows/win32/sysinfo/image-file-machine-constants).
- System V gABI 4.2 [ELF headers](https://gabi.xinuos.com/v42/elf/02-eheader.html)
  and [program headers](https://gabi.xinuos.com/v42/elf/07-pheader.html).
  Oracle's [Solaris Linkers and Libraries Guide](https://docs.oracle.com/cd/E53394_01/html/E54813/man-s.html)
  documents the section-zero extended numbering fields, including `PN_XNUM`.
- Apple XNU at `43a90889846e00bfb5cf1d255cdc0a701a1e05a4`:
  [loader.h](https://github.com/apple-oss-distributions/xnu/blob/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/EXTERNAL_HEADERS/mach-o/loader.h)
  and [fat.h](https://github.com/apple-oss-distributions/xnu/blob/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/EXTERNAL_HEADERS/mach-o/fat.h).
- LLVM at `24a30daaa559829ad079f2ff7f73eb4e18095f88`:
  [MachO.h](https://github.com/llvm/llvm-project/blob/24a30daaa559829ad079f2ff7f73eb4e18095f88/llvm/include/llvm/BinaryFormat/MachO.h)
  for the 64-bit fat descriptor layout.

Decoder selection and limits were checked against:

- iced-x86's [1.23.0 release](https://github.com/icedland/iced/releases/tag/v1.23.0)
  and [pinned manifest](https://github.com/icedland/iced/blob/78ec34b1cc57494c68291e357982378bf62e0e37/src/rust/iced-x86/Cargo.toml).
- yaxpeax-arm's pinned [README](https://github.com/iximeow/yaxpeax-arm/blob/a2723ae2043777472dd373feef4b9c40d52569bb/README.md)
  and [ARM implementation](https://github.com/iximeow/yaxpeax-arm/blob/a2723ae2043777472dd373feef4b9c40d52569bb/src/armv7.rs).
- LLVM 21.1.0's [ARM disassembler](https://github.com/llvm/llvm-project/blob/llvmorg-21.1.0/llvm/lib/Target/ARM/Disassembler/ARMDisassembler.cpp)
  for branch displacement, PC bias, and Thumb BLX alignment.
- The pinned Capstone Rust wrapper's [build script](https://github.com/capstone-rust/capstone-rs/blob/f4ae71a22d2a159238e4cafc7762a32be9b17a93/capstone-sys/build.rs)
  and [engine license](https://github.com/capstone-rust/capstone-rs/blob/f4ae71a22d2a159238e4cafc7762a32be9b17a93/capstone-sys/capstone/LICENSE.TXT).

Earlier candidate constraints and the reuse policy remain in
[references and reuse](../references-and-reuse.md).
