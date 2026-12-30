# References and source reuse

The [CUDA fatbin plugin](../plugins/fatbin/README.md) is an original MIT
reader of [generated records](../tests/fixtures/gpu/README.md#cuda-fat-binaries)
from our own PTX and CUDA sources. We used nvcc, fatbinary and cuobjdump
offline to compare the record layout, membership and extracted bytes.
The plugin embeds the [MIT notices](../plugins/fatbin/THIRD_PARTY.txt)
for its [Rust codecs](dependencies.md#cuda-fatbin-compression).

The [CUBIN plugin](../plugins/cubin/README.md) is original MIT Rust.
It joins the editor's ELF section ranges with fields observed on our
[generated CUDA objects](../tests/fixtures/gpu/README.md). The fixture
notes record compiler versions, reproduction commands and independent
checks with cuobjdump and readelf. No CUDA code or tools are linked into
the editor or the plugin. The [sm_90 listing study](evidence/sm90-listing.md)
records the limits of these observations. Its MIT fixtures are compiler
outputs of our own PTX. The [SASS plugin](../plugins/sass/README.md)
uses fields measured on those kernels, seven generated loops, the CUBIN
index sample and six more kernels from `arrays.ptx` and `lanes.ptx`.
The offline replay checks the raw reference identities, all 1,072 compiled
slots and 1,545 additional operand combinations. The plugin links only the
local decoder guest crate. No vendor executable, listing or imported opcode
table is distributed.

The [PTX index](../plugins/ptx/README.md) follows the module directives,
function declarations and branch syntax of the
[NVIDIA PTX ISA](https://docs.nvidia.com/cuda/parallel-thread-execution/).
The parser, shared HXE document view and
[source fixture](../tests/fixtures/gpu/source.ptx) are original MIT code.
The fixture exercises indexing and includes unresolved declarations. It
does not need a compiler or GPU.

The [NES cartridge plugin](../plugins/nes-cartridge/README.md) uses the public
[NESdev iNES](https://www.nesdev.org/wiki/INES),
[NES 2.0](https://www.nesdev.org/wiki/NES_2.0),
[NROM](https://www.nesdev.org/wiki/NROM),
[UxROM](https://www.nesdev.org/wiki/UxROM),
[CNROM](https://www.nesdev.org/wiki/CNROM), and
[nametable](https://www.nesdev.org/wiki/PPU_nametables) descriptions as
format references. It is independently written MIT Rust. The generated
[fixture](../tests/fixtures/nes_images.rs) contains no proprietary ROM bytes.
The original [decoder of the 6502 family](../plugins/mos6502-decoder/src/table.rs)
uses opcode facts from the [NESdev instruction reference](https://www.nesdev.org/wiki/Instruction_reference)
and [standard opcode matrix](https://www.masswerk.at/6502/instruction-tables/).
The sources of its undocumented opcodes are in the
[CPU catalog](cpu-encodings.md#ricoh-2a03-and-2a07-undocumented-opcodes).
`da65` of cc65 2.19 was a comparison tool for their text only.
No third-party decoder code or dependency is included. Cartridge and
graphics details follow the NESdev [CPU vectors](https://www.nesdev.org/wiki/CPU_ALL),
[PPU memory](https://www.nesdev.org/wiki/PPU_memory_map),
[pattern tables](https://www.nesdev.org/wiki/PPU_pattern_tables),
[attributes](https://www.nesdev.org/wiki/PPU_attribute_tables), and
[palette](https://www.nesdev.org/wiki/PPU_palettes) descriptions.

The [Intel 8086 profile](../plugins/microcode/profiles/intel-8086.ucode.json) of the
[microcode plugin](../plugins/microcode/README.md) uses facts from three sources:

- Andrew Jenner's [reconstruction](https://www.reenigne.org/blog/8086-microcode-disassembled/)
  from die photographs, and its
  [field interpretation](https://github.com/reenigne/reenigne/blob/474aced6e6decd8149972fa517e0e732841f94f8/8088/8086_microcode/8086_microcode.cpp#L423-L521),
  for the bit positions, the codes and most names;
- Ken Shirriff's [description of the microcode engine](https://www.righto.com/2022/11/how-8086-processors-microcode-engine.html)
  for the meaning of the six types;
- [US patent 4363091](https://patents.google.com/patent/US4363091A/en) for the mnemonics.
  Its listings have the same six types. It counts the bits from 1 in the order of the
  listing, which is not the order on the chip.

The plugin, the profile and the test words are original. No code, listing or dump of a
control store is included.

The [walkthrough](assets/nes-void-lancer-demo.mp4) uses a local build of
[VOID LANCER at f936b33](https://github.com/Riyoway/void-lancer-nes/tree/f936b33073cb40915e3195a653710d6f3ec767b5)
under the [accompanying MIT notice](assets/nes-void-lancer-LICENSE.txt).
The [analyst profile](../plugins/nes-cartridge/profiles/void-lancer.json)
records independently checked offsets, the identifying text, six screen
relationships, and display-only RGB swatches. The
[profile guide](nes-cartridges.md#profiles-and-provenance) links the source
locations. The ROM and upstream toolchain remain outside the repository.

Baseline research snapshot: 2026-11-27; analysis, symbol, and structure-record
readers updated 2026-11-28.
These sources describe upstream behavior or inform
implementation choices; they are not evidence that hiewbie already implements it.

## HIEW behavior references

- [Supplied Hiew 8.63 distribution audit](reference/hiew-8.63.md): versioned
  author-documentation evidence, source inventory, known implementation differences,
  25 reference scenarios, and a later Windows observation of selected workflows.
  The original distribution and raw captures remain outside the repository.
- [Paired HEM oracle runner](../scripts/hem_oracle_pair.py): on the owner's
  interactive Windows 10 desktop, runs named generated-input scenarios against
  a privately supplied registered HIEW 8.63 and a candidate hiewbie. The
  private executable, key, configuration text and values, paths, binary
  identity, and raw ConPTY frames never enter the repository or CI. Retained
  evidence is limited to generated-input byte results and independently named
  semantic screen states. CI uses the generated `fake` pair to check the same
  reducer and mandatory byte-oracle failure rule without HIEW.
- [Official HIEW site](https://www.hiew.ru/): console HIEW VIII is the primary
  product reference. Hiewix is a separate WinAPI presentation.
- [Hiew Documentation Project](https://taviso.github.io/hiewdocs/index.htm):
  community documentation linked from the official site, useful for contextual
  command and key behavior. Verify ambiguities against a named reference version.
- [Official HEM documentation](https://www.hiew.ru/hem.html): extension interface
  and Windows DLL model; not a promise of portable binary ABI compatibility.
- [retrowin32 at `7c92430`](https://github.com/evmar/retrowin32/tree/7c9243072755da54054bcaa9e1351371af638ded):
  Apache-2.0 PE/x86 interpreter used as the external portable-HEM research
  baseline. The checked-in experiment patch is independently reviewable; no
  upstream source or binary is shipped from the experiment.
- [hiewbie-owned retrowin32 fork at `5e63ef66`](https://github.com/stokaro/retrowin32/tree/5e63ef66ca64e60d4c8d13ddc3f8801f1319d050):
  selected source foundation for the isolated `hiewbie-hem-portable` crate and
  the child host in macOS, GNU/Linux and FreeBSD packages. The browser's
  `--legacy-hem` archive uses a separate worker. The Windows ZIPs use the
  native HEM helper. See the
  [dependency record](dependencies.md#selected-portable-hem-dependency)
  for the selected revision and its notices. The fork retains the
  upstream Apache-2.0 history, records hiewbie changes as separate commits, and
  supplies checked execution limits, safe reusable guest-call packets,
  bounded host-to-guest `_cdecl` callbacks including one reentry into the same
  installed host callback, and the
  loader/interpreter corrections reached by invoking the generated HEM fixture,
  including complete `SETcc` and 32-bit `CMOVcc`, plus legacy scalar `MOVSD`
  semantics, exact `NEG` condition flags, the required XMM moves and packed
  integer-to-double conversion and scalar double addition, `LFENCE`, Boolean,
  comparison, and shuffle operations, checked external-PE preflight (including
  images whose declared header span exceeds EOF while all actual records are
  file-backed), an
  internal fibers API-set redirect, bounded DLL process-detach lifecycle, and
  bounded Win32 shim dispatch that rejects services outside hiewbie's generic
  restricted policy before entering a handler. Artifact identity does not
  select an allowlist: every validated PE32 x86 HEM image gets the same checked
  HEM gateway, safe Win32 shim union, resource ceilings, and host-authority
  denials. Exact identities separately carry qualification evidence as listed
  in [ADR 0011](adr/0011-portable-hem-runtime.md); other validated images are
  explicitly best effort.
  The fork also exposes bounded guest clipboard allocations to the
  child host without granting the guest access to the native clipboard, and
  records live guest-heap allocations so exhaustion and invalid frees return
  Win32 failure values without panicking or trusting guest header bytes. Its
  runtime-wide bulk-memory counter also bounds every byte touched by x86 string
  operations across guest threads.
  The selected revision also supplies checked CNG MD5, SHA-1, and SHA-256
  hashing, CRC-32, and thread completion waits for modules such as Hashes 2.00.
  The interpreter also limits decoded x86 basic blocks to 256 instructions,
  allowing machine budgets to interrupt a long run of zero-filled code.
  The selected fork also accepts checked unaligned output pointers for
  `GetFileSize`, `ReadFile`, and `WriteFile`, enabling the LOCATE saved-address
  workflow without module-specific shims. Guest stdcall callbacks and
  rectangular console output remain generic interpreter features.
  The current pin also accepts the documented `FILE_ATTRIBUTE_ARCHIVE` flag
  used by legacy file-output modules and returns a checked invalid-parameter
  error for unsupported `CreateFile` combinations instead of panicking.
  The updated `SetFilePointer` shim reads and writes a possibly unaligned
  32-bit guest high-distance pointer through checked guest-memory access.
  It exports `LoadLibraryExA` through the same bounded module loader as the
  other loader entry points, validates isolated-process `LockFile` and
  `UnlockFile` handles, and returns `ERROR_INVALID_PARAMETER` for a zero-size
  `VirtualAlloc` probe. These are the non-GUI services reached while the
  PECompact-packed PE-Hints module initializes; `MessageBoxA` remains denied.
  [ADR 0011](adr/0011-portable-hem-runtime.md)
  keeps file-level provenance, notices, packaging, and platform qualification
  as delivery gates.
- [Unicorn 2.1.4](https://github.com/unicorn-engine/unicorn/tree/2.1.4):
  GPLv2 CPU engine used only as an external development oracle. Its wrapper
  license does not replace the engine license, and it is not selected for an
  MIT hiewbie release.
- [ARET at `0708c37`](https://github.com/aciderix/Automatic-reverse-engineering-toolkit/tree/0708c37f65bdf6f0dc5a92e9bdf6398fd6169792)
  and [Theseus at `33ca29d`](https://github.com/evmar/theseus/tree/33ca29dc44cb914f7443aa5df90e8081820d1f67):
  external static-translation research inputs. Their executable outcomes and
  dependency limits are evidence, not copied implementation or selected
  runtime dependencies.
- [HEM SDK 0.54](https://www.hiew.ru/files/HemSdk054.zip) (SHA-256
  `749900ef350477d444a5afb47e576570d7e5e2478cabc8a0798f60465cc113bc`): the header, the
  gateway source and the interface text describe the structure layouts, service
  numbers, status codes and function-key rows. The `hiewbie-hem` crate defines
  them independently from those facts; no SDK text or code is copied. Public
  modules tested with the Windows helper stay outside the repository; their
  SHA-256 hashes appear in the `--run-hem` report.
- [7ingsong/hiew](https://github.com/7ingsong/hiew): a separate MIT-licensed Python
  implementation to examine as a secondary behavior and implementation reference.
  It is not the authoritative definition of original HIEW behavior.

Use observed behavior and independently written specifications. Do not copy the
proprietary application, assets, or manual text into this repository. Fixtures
must be generated or redistributable, with documented provenance.

## ArtCraft references

The relevant reference is the [ArtCraft application suite](https://getartcraft.com/apps)
under the `storytold` organization. GridCraft supplies a concrete inspected
example of the portable Rust workspace and release coverage.

| Reference | Inspected revision | Purpose |
| --- | --- | --- |
| [storytold/gridcraft](https://github.com/storytold/gridcraft/tree/97f2754c1ddf4caddff865015563d7f342b34c52) | `97f2754c1ddf4caddff865015563d7f342b34c52` | App workspace, local packaging, license, release caller |
| [storytold/craft-common-actions](https://github.com/storytold/craft-common-actions/tree/3fe7aa009c15e57932497b5e6d00bf20f781e5ec) | `3fe7aa009c15e57932497b5e6d00bf20f781e5ec` | Observed platform matrix and build constraints |
| [GridCraft v0.19.1](https://github.com/storytold/gridcraft/releases/tag/v0.19.1) | Published 2026-11-12 | Evidence of actual release artifacts |

GridCraft's [workspace manifest](https://github.com/storytold/gridcraft/blob/97f2754c1ddf4caddff865015563d7f342b34c52/Cargo.toml)
declares `MIT OR Apache-2.0`. Its [MIT license](https://github.com/storytold/gridcraft/blob/97f2754c1ddf4caddff865015563d7f342b34c52/LICENSE-MIT)
provides an MIT reuse option with the upstream copyright and permission notice.
Inspect file-specific notices before copying or substantially adapting a file.
No GridCraft file has been copied or adapted. Before adapting one, record its
path, the revision above, the retained notice, and the local changes here.

The inspected shared `craft-common-actions` repository had no root license file
and its GitHub license metadata was `null`. Its workflow source is used here as
evidence of platform coverage, not as code authorized for copying into this MIT
project. Write independent workflows or use clearly licensed app-local material.
Re-evaluate if upstream later adds a license.

Useful app-local examples:

- [macOS packaging](https://github.com/storytold/gridcraft/blob/97f2754c1ddf4caddff865015563d7f342b34c52/packaging/macos/package.sh), including universal CLI distribution.
- [Linux packaging](https://github.com/storytold/gridcraft/blob/97f2754c1ddf4caddff865015563d7f342b34c52/packaging/linux/package.sh).
- [Windows packaging](https://github.com/storytold/gridcraft/blob/97f2754c1ddf4caddff865015563d7f342b34c52/packaging/windows/package.ps1).
- [FreeBSD packaging](https://github.com/storytold/gridcraft/blob/97f2754c1ddf4caddff865015563d7f342b34c52/packaging/freebsd/package.sh).
- [Web packaging](https://github.com/storytold/gridcraft/blob/97f2754c1ddf4caddff865015563d7f342b34c52/packaging/web/package.sh).

The shared ArtCraft workflow also includes suite-specific services, assets,
signing, and paid-runner assumptions. Platform coverage is the requirement;
those operational dependencies are not hiewbie requirements.

## CPU interpretation evidence

The [x87 catalog](cpu-encodings.md#evidence-and-matching-rules) cites the
Intel opcode map, compatibility section and processor specification update
by revision. The matcher and generated byte cases are original MIT code.
No external source code, fixtures or new libraries were imported.

The [deferred CPU examples](cpu-encodings.md#candidate-profiles-without-a-decoder)
use the RISC-V specifications, the SiFive U74-MC manual, published Linux
workaround criteria, RFC 9669, MIPS and microMIPS manuals, the R4000 errata,
Power ISA, MPC755 and e500 manuals, processor revision tables, ABI documents,
and Linux and LLVM documentation. The catalog
records specific editions and source links. The tests construct original
instruction samples from field definitions. No third-party implementation,
binary fixture or tool is packaged. LLVM MC was used only as a local check.

The [raw code detection](commands.md#raw-code-detection) matches encodings from
the [Arm Architecture Reference Manual](https://developer.arm.com/documentation/ddi0487/latest)
and the [RISC-V ISA manual](https://github.com/riscv/riscv-isa-manual). Its
frequency lists were counted in code that LLVM compiled. The
[fixtures](../tests/fixtures/raw_code) are the `.text` bytes of
[an original MIT-licensed C file](../tests/fixtures/raw_code/sample.c), which
[build.sh](../tests/fixtures/raw_code/build.sh) compiles with LLVM 23.1. They
contain no library or startup code. The Debian packages and the macOS files
that measured the rules are not part of the repository.

[`decode_pages/random.bin`](../tests/fixtures/decode_pages/random.bin) checks the
pages of Decode against HIEW 8.63. It holds the first 600h bytes that Python's
`random.Random(1479).randrange(256)` gives.

## Dependency research references

Dependencies must be evaluated at a pinned revision before inclusion. A Rust
wrapper's license does not replace the native engine's license. The selected
portable decoders and bounded format readers are documented in
[ADR 0004](adr/0004-analysis-backends.md), including primary PE/ELF/Mach-O
specifications, exact source commits, feature choices, and known limitations.
The independently written, on-demand symbol readers and their separate resource
budgets are documented in [ADR 0005](adr/0005-symbol-navigation.md). They add no
parser dependency or bundled upstream implementation.
Mach-O inline data uses the published Apple record layout and the linked and
object-file offset conventions checked with LLVM MC 23.1.6 and LLD 22.1.8.
[Mach-O data records](format-records.md#mach-o32-mach-o64-and-universal-members)
The [capability contract](capabilities.md) records a finite evaluation of optional
ISAs and formats with exact candidate versions, license constraints and deferred
experiments. It does not promote an upstream architecture list into product
support. The [fuzzing guide](fuzzing.md) records the separate development engine,
generated corpus provenance and bounded reproduction commands.

- [Ratatui](https://github.com/ratatui/ratatui) and [Crossterm](https://github.com/crossterm-rs/crossterm): selected terminal components.
- [iced-x86](https://github.com/icedland/iced) and its [CodeAssembler API](https://docs.rs/iced-x86/1.22.0/iced_x86/code_asm/index.html): selected x86 decoder; the production assembler API is disabled and does not itself parse user-entered assembly text. The independently locked probe in ADR 0006 evaluates an in-tree parser and encoder path.
- [yaxpeax-arm](https://github.com/iximeow/yaxpeax-arm) and [yaxpeax-arch](https://github.com/iximeow/yaxpeax-arch): selected portable ARM/Thumb/AArch64 decoder and shared types, both declared 0BSD. Exact inspected revisions and notices are in [dependencies.md](dependencies.md).
- [Capstone](https://www.capstone-engine.org/) and [distribution/license guidance](https://www.capstone-engine.org/download): multi-architecture decoding and native-build considerations.
- [Goblin](https://github.com/m4b/goblin): executable format parsing candidate.
- [object security scope](https://github.com/gimli-rs/object#security): review its documented trusted-input assumptions before selecting it for arbitrary binary files.
- [Keystone](https://github.com/keystone-engine/keystone) and its [FOSS exception](https://github.com/keystone-engine/keystone/blob/master/EXCEPTIONS-CLIENT): GPLv2 plus exception, not MIT; MIT is listed in the exception, but all applicable conditions and distribution requirements need evaluation.
- [LLVM MC](https://llvm.org/docs/CommandGuide/llvm-mc.html) and [LLVM licensing policy](https://llvm.org/docs/DeveloperPolicy.html): independent encoding oracle in the [text assembler decision](adr/0006-text-assembler-selection.md).
- [Wasmi](https://github.com/wasmi-labs/wasmi/tree/73043945031ca07ab283bcad9d0d45c0c01cb4c7): selected WebAssembly interpreter for analysis plugins, dual MIT/Apache-2.0. The runtime boundary, enabled features and limits are in [ADR 0008](adr/0008-wasm-plugin-runtime.md#production-analysis-abi); exact revisions and notice copies are in [dependencies.md](dependencies.md#webassembly-plugin-runtime).
- [ureq](https://github.com/algesten/ureq/tree/3334a22684b9fef6e84753523322886c5bb5b538) with [rustls](https://github.com/rustls/rustls/tree/caa8b108a545eebbb9e7425a501660f464389a82) and [ring](https://github.com/briansmith/ring/tree/2723abbca9e83347d82b056d5b239c6604f786df): selected for the HTTP requests of extensions in the native editor. ring and two smaller packages have no MIT option; see [dependencies.md](dependencies.md#http-requests-of-extensions).
- [hashlookup of CIRCL](https://www.circl.lu/services/hashlookup/): the public service that the known-file example asks. The example uses its documented `/lookup/sha256/` address and includes no data of it.
- [Kitty keyboard protocol](https://sw.kovidgoyal.net/kitty/keyboard-protocol/): optional richer key-event negotiation, with legacy fallback.

## ELF compressed streams

The logical section reader implements the public ELF compression headers and
uses independently licensed Rust stream decoders. The compact stored-block
fixtures are generated from the published formats. Python's zlib and the
Zstandard CLI create separate compressed-byte and checksum oracles. Exact
runtime features, source revisions and licenses are recorded in the dependency
inventory. [ELF sections](https://gabi.xinuos.com/elf/03-sheader.html)
[GNU objcopy compression options](https://sourceware.org/binutils/docs/binutils/objcopy.html)
[RFC 1950](https://www.rfc-editor.org/rfc/rfc1950.html)
[RFC 8878](https://www.rfc-editor.org/rfc/rfc8878.html)
[Decoder inventory](dependencies.md#portable-elf-compression)

## Instruction set plugins

The decoders in `plugins/` are original MIT-licensed code, written from the
manual of each architecture, or from the sources that the table names. Their known-answer vectors are generated words with
the text that GNU objdump prints for them;
[`generate_isa_vectors.py`](../scripts/generate_isa_vectors.py) makes them again.
No binutils, cc65, Capstone, MAME, MSPDebug, gputils, WLA DX, SIMH, BKBTL or UKNCBTL code
or table is included.

| Plugin | Manual | Vectors |
| --- | --- | --- |
| [`alpha`](../plugins/alpha/README.md) | [Alpha Architecture Reference Manual](https://download.majix.org/dec/alpha_arch_ref.pdf), fourth edition; its instruction summary gave the operation codes, functions and extensions | [`alpha-decode.tsv`](../tests/fixtures/alpha-decode.tsv), GNU objdump and GNU as 2.44 |
| [`avr`](../plugins/avr/README.md) | No manual: the AVR instruction set manual of Microchip could not be reached. The encodings and names come from GNU `avr-objdump` and `avr-as` and from `llvm-mc`, run as programs, and the vector names from the ATmega328P header of avr-libc. No code of these tools is included | [`avr-decode.tsv`](../tests/fixtures/avr-decode.tsv), [`avr-assemble.tsv`](../tests/fixtures/avr-assemble.tsv) and [`avr-mnemonics.tsv`](../tests/fixtures/avr-mnemonics.tsv), GNU binutils 2.26.20160125 for AVR (package `binutils-avr` 2.26.20160125+Atmel3.7.0-2), checked with `llvm-mc` 18.1.3, by [`generate_avr_vectors.py`](../scripts/generate_avr_vectors.py). `llvm-mc` reads the reserved words `1001 000d dddd 1000` and `1001 001r rrrr 1000` as `ld Rd,Y` and `st Y,Rr`; the plugin keeps them reserved, as `avr-objdump` does. `avr-as` and `avr-objdump` 2.26 accept `spm Z+` for the ATmega328P and `llvm-mc` 18.1.3 refuses it; the profile `atmega328p` of the plugin follows `llvm-mc`. No datasheet or Microchip manual was checked |
| [`ebc`](../plugins/ebc/README.md) | [UEFI Specification](https://uefi.org/specs/UEFI/2.11/22_EFI_Byte_Code_Virtual_Machine.html) 2.11, chapter 22, and its index and instruction tables | [`ebc-decode.tsv`](../tests/fixtures/ebc-decode.tsv), see below |
| [`ebpf`](../plugins/ebpf/README.md) | [RFC 9669](https://www.rfc-editor.org/rfc/rfc9669.html), BPF Instruction Set Architecture; `callx`, `may_goto` and `addr_space_cast` follow the output of llvm-objdump | [`ebpf-decode.tsv`](../tests/fixtures/ebpf-decode.tsv), llvm-objdump 19.1.7 |
| [`gameboy`](../plugins/gameboy/README.md) | [Pan Docs](https://gbdev.io/pandocs/): the CPU instruction set, the cartridge header, the memory map and the MBC chapters | [`sm83-decode.tsv`](../tests/fixtures/sm83-decode.tsv), GNU objdump 2.38 with the machine `gbz80`, by [`generate_sm83_vectors.py`](../scripts/generate_sm83_vectors.py). The second byte of `STOP` follows Pan Docs |
| [`gba`](../plugins/gba/README.md) | ARM7TDMI Technical Reference Manual (ARM DDI 0210) and ARM Architecture Reference Manual (ARM DDI 0100) for the instructions; [GBATEK](https://problemkaputt.de/gbatek.htm) for the cartridge header, the multiboot entries and the memory map | [`armv4t-decode.tsv`](../tests/fixtures/armv4t-decode.tsv), GNU objdump and GNU as 2.42, by [`generate_armv4t_vectors.py`](../scripts/generate_armv4t_vectors.py). GNU as refuses the instructions of later versions for `armv4t` |
| [`huc6280`](../plugins/huc6280/README.md) | The [WDC W65C02S](https://www.westerndesigncenter.com/wdc/documentation/w65c02s.pdf) data sheet for the 65C02 part. The HuC6280 additions follow public descriptions of Hudson Soft's manuals, such as the [list of Archaic Pixels](https://archaicpixels.com/HuC6280_Instruction_Set), read as search summaries only; the two tools confirm each opcode, length and operand | [`huc6280-decode.tsv`](../tests/fixtures/huc6280-decode.tsv), `da65` of cc65 2.19 and the debugger of MAME 0.264, which have to agree, by [`generate_huc6280_vectors.py`](../scripts/generate_huc6280_vectors.py). Its `65c02` profile reads the `65c02` vectors of `mos6502` |
| [`ia64`](../plugins/ia64/README.md) | Intel Itanium Architecture Software Developer's Manual, volume 3, revision 2.3 (document 323207), and its Specification Update (document 248699-014) with the additions of the Itanium 9500; their format tables gave the operation codes and fields | [`ia64-decode.tsv`](../tests/fixtures/ia64-decode.tsv), GNU objdump 2.40, by [`generate_ia64_vectors.py`](../scripts/generate_ia64_vectors.py) |
| [`loongarch`](../plugins/loongarch/README.md) | [LoongArch Reference Manual](https://github.com/loongson/LoongArch-Documentation), Volume 1: Basic Architecture, v1.10; its table of instruction encodings gave the bit patterns | [`loongarch-decode.tsv`](../tests/fixtures/loongarch-decode.tsv), GNU objdump 2.44 |
| [`m68k`](../plugins/m68k/README.md) | Motorola M68000 Family Programmer's Reference Manual, M68000PM/AD Rev. 1, the CPU32 Reference Manual, CPU32RM/AD, and the ColdFire Family Programmer's Reference Manual, CFPRM Rev. 3 (03/2005). NXP no longer has them at their addresses under `nxp.com/docs/en/reference-manual`, and the Internet Archive keeps them. The code of the 68000 family was written before they were at hand and compared with them later: the addressing modes of all instructions and the fields of the MMU instructions agree. Nothing of the manuals is in the repository. `M68K_THREAD_STATE_REGS` and the relocations of Mach-O files are from `mach/m68k/thread_status.h` and `ld/generic_reloc.c` of [cctools](https://github.com/apple-oss-distributions/cctools) at `e0d56624` (read only) | [`m68k-decode.tsv`](../tests/fixtures/m68k-decode.tsv), GNU objdump 2.42 with its syntax changed to that of Motorola, by [`generate_m68k_vectors.py`](../scripts/generate_m68k_vectors.py), and [`coldfire-decode.tsv`](../tests/fixtures/coldfire-decode.tsv), GNU objdump 2.44, by [`generate_coldfire_vectors.py`](../scripts/generate_coldfire_vectors.py). GNU as 2.42, Capstone 5.0.7 and `m68kdasm.cpp` of MAME at commit `6065dea60b64442a9a64076c61c2093893e6d400` (BSD-3-Clause) check the rows; the script compiles the unchanged file of MAME outside the repository. Where binutils is wrong, a row follows the manual, and the script names each reason |
| [`mcs51`](../plugins/mcs51/README.md) | Intel MCS-51 Microcontroller Family User's Manual | [`mcs51-decode.tsv`](../tests/fixtures/mcs51-decode.tsv), the disassembler `mcs51dasm.cpp` of MAME 0.264 (BSD-3-Clause), which uCsim 0.6.4 (GPL) confirms row by row, by [`generate_mcs51_vectors.py`](../scripts/generate_mcs51_vectors.py). The script compiles the unchanged file of MAME outside the repository |
| [`chip8`](../plugins/chip8/README.md) | Cowgod's [Chip-8 Technical Reference](http://devernay.free.fr/hacks/chip8/C8TECH10.HTM) 1.0 for the mnemonics, and `SuperChip.md` and `XO-ChipSpecification.md` of [Octo](https://github.com/JohnEarnest/Octo) at `76f816c8` | [`chip8-decode.tsv`](../tests/fixtures/chip8-decode.tsv), the statements of `decompiler.js` of Octo at `76f816c8` (MIT, run as a tool only), by [`generate_chip8_vectors.py`](../scripts/generate_chip8_vectors.py), which turns them into the mnemonics |
| [`cosmac`](../plugins/cosmac/README.md) | RCA User Manual for the CDP1802 COSMAC Microprocessor, MPM-201A (1976), and the data sheet of the CDP1805AC and CDP1806AC (March 1997) | [`cosmac-decode.tsv`](../tests/fixtures/cosmac-decode.tsv), `unidasm` of MAME 0.276 (run as a tool only), by [`generate_cosmac_vectors.py`](../scripts/generate_cosmac_vectors.py), which takes `DBNZ` from the data sheet |
| [`tms9900`](../plugins/tms9900/README.md) | Texas Instruments TMS 9900 Microprocessor Data Manual (May 1976) and TMS9995 data manual, whose list of illegal opcodes (section 4.5.15) agrees with the decoder | [`tms9900-decode.tsv`](../tests/fixtures/tms9900-decode.tsv), `unidasm` of MAME 0.276 (run as a tool only), by [`generate_tms9900_vectors.py`](../scripts/generate_tms9900_vectors.py) |
| [`m6809`](../plugins/m6809/README.md) | Motorola MC6809-MC6809E Programming Manual, M6809PM/AD (1981), whose appendix D gives the opcodes, and the HD63B09EP Technical Reference Guide of Simpson and DeKok (1994). Read only; nothing of them is in the repository | [`m6809-decode.tsv`](../tests/fixtures/m6809-decode.tsv), `unidasm` of MAME 0.276 (run as a tool only), by [`generate_m6809_vectors.py`](../scripts/generate_m6809_vectors.py), which lists where it departs from `unidasm` |
| [`mos6502`](../plugins/mos6502/README.md) | MOS MCS6500 Microcomputer Family Programming Manual; the Rockwell R65C02 and the [WDC W65C02S](https://www.westerndesigncenter.com/wdc/documentation/w65c02s.pdf) data sheets. Table 7-1 of the last one gave the lengths of the reserved opcodes | [`mos6502-decode.tsv`](../tests/fixtures/mos6502-decode.tsv), `da65` of cc65 2.19, which names itself V2.18, by [`generate_mos6502_vectors.py`](../scripts/generate_mos6502_vectors.py) |
| [`mips`](../plugins/mips/README.md) | MIPS IV Instruction Set, Revision 3.2; MIPS Architecture for Programmers, volumes II-A (MIPS32 and MIPS64), II-B (microMIPS) and IV-a (MIPS16e) | [`mips-decode.tsv`](../tests/fixtures/mips-decode.tsv), GNU objdump 2.44 |
| [`msp430`](../plugins/msp430/README.md) | [MSP430x5xx and MSP430x6xx Family User's Guide](https://www.ti.com/lit/pdf/slau208), SLAU208, chapter CPUX, read in quotes of a web search only. They agree with the decoder on the fields of the extension words, the symbolic mode, the emulated instructions and the instructions that take no immediate. The text and lengths of the valid rows follow the two tools in the next column, with the named rules of the generator; the reserved encodings are not compared with the tools | [`msp430-decode.tsv`](../tests/fixtures/msp430-decode.tsv), GNU objdump 2.40.50 and MSPDebug 0.22, by [`generate_msp430_vectors.py`](../scripts/generate_msp430_vectors.py) |
| [`ppc`](../plugins/ppc/README.md) | [Power ISA](https://openpowerfoundation.org/specifications/isa/), Version 3.1; PowerPC Microprocessor Family: The Programming Environments for 32-Bit Microprocessors | [`ppc-decode.tsv`](../tests/fixtures/ppc-decode.tsv), GNU objdump 2.44 |
| [`riscv`](../plugins/riscv/README.md) | [RISC-V Instruction Set Manual](https://github.com/riscv/riscv-isa-manual), volumes I and II | [`riscv-decode.tsv`](../tests/fixtures/riscv-decode.tsv), GNU objdump 2.44 |
| [`s390`](../plugins/s390/README.md) | [z/Architecture Principles of Operation](https://www.vm.ibm.com/library/other/22783214.pdf), SA22-7832-14; its lists of instructions gave the operation codes, formats and facilities. The README names the few instructions that it leaves to other manuals | [`s390-decode.tsv`](../tests/fixtures/s390-decode.tsv), GNU objdump and GNU as 2.44 |
| [`sparc`](../plugins/sparc/README.md) | [The SPARC Architecture Manual](https://sparc.org/technical-documents/), versions 8 and 9 | [`sparc-decode.tsv`](../tests/fixtures/sparc-decode.tsv), GNU objdump 2.44 |
| [`superh`](../plugins/superh/README.md) | Renesas software manuals: [SH-4A](https://www.renesas.com/en/document/mas/sh-4a-software-manual), [SH-2A](https://www.renesas.com/en/document/mah/sh-2a-sh2a-fpu-software-manual), [SH-3, SH-3E and SH3-DSP](https://www.renesas.com/en/document/mah/sh-3sh-3esh3-dsp-software-manual); their instruction lists gave the operation codes | [`superh-decode.tsv`](../tests/fixtures/superh-decode.tsv), GNU objdump and GNU as 2.44 |
| [`pdp11`](../plugins/pdp11/README.md) | No DEC manual was read: the PDP-11 Processor Handbook and the MACRO-11 manual are known from search excerpts only, and the DEC opcodes and names are checked against GNU objdump and SIMH. For the K1801, facts only, with no code or table copied: the PLA (`vm1_plm.v`, `vm2_plm.v`) and the test program `vm2/tst/pcbug.mac` of [1801BM1/cpu11](https://github.com/1801BM1/cpu11) at `e0576637a35f0378f85673213a808098b9535526` (CC-BY 3.0), and the emulators [UKNCBTL](https://github.com/nzeemin/ukncbtl) at `0c3e44a468a32be0dab6ac83dc2599c51e978a3b` and [BKBTL](https://github.com/nzeemin/bkbtl) at `b04df93f3db875d23e0a9aa7d0cbf084d655ab0e` (both LGPL-3.0-or-later) | [`pdp11-decode.tsv`](../tests/fixtures/pdp11-decode.tsv), GNU objdump 2.42 and SIMH 3.8.1, by [`generate_pdp11_vectors.py`](../scripts/generate_pdp11_vectors.py). No tool checks the HALT mode instructions of the K1801 |
| [`pic`](../plugins/pic/README.md) | Instruction set summaries of the Microchip data sheets of the [PIC10F200](https://www.microchip.com/en-us/product/PIC10F200), [PIC16F877A](https://www.microchip.com/en-us/product/PIC16F877A), [PIC16F1937](https://www.microchip.com/en-us/product/PIC16F1937) and [PIC18F4520](https://www.microchip.com/en-us/product/PIC18F4520): DS40001239F, DS39582C, DS41364E and DS39631E. Also DS41213D (PIC16F59), DS40001652D (PIC16F527), DS40001684F (PIC16F570) and DS40001866A (PIC16F15376). Read for the rules only; nothing of them is in the repository | [`pic-decode.tsv`](../tests/fixtures/pic-decode.tsv) and [`pic-digests.tsv`](../tests/fixtures/pic-digests.tsv), the output of `gpdasm` of gputils 1.4.0 (GPL-2.0-or-later, run as a tool only), by [`generate_pic_vectors.py`](../scripts/generate_pic_vectors.py), which lists where it departs from `gpdasm`, with the number of the sheet; the 6-bit `MOVLB` of the 64-bank parts follows `gpdasm` of gputils 1.5.2 for the PIC16F15376 |
| [`w65816`](../plugins/w65816/README.md) | [WDC W65C816S data sheet](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf), 13 March 2024; the [list of SPC700 instructions](https://snes.nesdev.org/wiki/SPC-700_instruction_set) of the SNESdev Wiki. The [cc65](https://github.com/cc65/cc65) and [WLA DX](https://github.com/vhelin/wla-dx) tools ran outside the repository. The test programs of [PeterLemon/SNES](https://github.com/PeterLemon/SNES) helped to choose the frequent opcodes, and none of them is included | [`w65816-decode.tsv`](../tests/fixtures/w65816-decode.tsv), by [`generate_w65816_vectors.py`](../scripts/generate_w65816_vectors.py): the text of `da65` (commit 568b49d) for the 65C816 and of the SNESdev list for the SPC700. `ca65` and `wla-spc700` 10.9a (commit a8880e7) assemble the rows to the same bytes. `BRK`, `COP` and `WDM` follow the data sheet |
| [`xtensa`](../plugins/xtensa/README.md) | Cadence Xtensa Instruction Set Architecture Reference Manual, and the ESP32-S3 Technical Reference Manual for the vector instructions. Neither was at hand while the decoder was written, and the encodings are not checked against them: every word was compared with the tool in the next column, and its answers to words that differ in one bit gave the encodings of the vector instructions. The chapter [Firmware Image Format](https://docs.espressif.com/projects/esptool/en/latest/esp32/advanced-topics/firmware-image-format.html) of the esptool documentation (commit `0c7cc45f`) gave the image header, and `esp_app_format.h` and the boot loader of [ESP-IDF](https://github.com/espressif/esp-idf) (commit `be3962c1`) the chip numbers, the flash modes and the limits of the segments. The number and the addresses of the ESP32-E22 are those of esptool. For the ESP32, ESP32-S2 and ESP32-S3, its `core-isa.h`, `tie.h` and `soc.h` gave the options, instruction lengths and memory ranges. For the ESP8266, the tool gave the options, and the linker scripts of the [Arduino core](https://github.com/esp8266/Arduino) (commit `7d5a4cec`) the memory ranges | [`xtensa-decode.tsv`](../tests/fixtures/xtensa-decode.tsv) and [`xtensa-digests.tsv`](../tests/fixtures/xtensa-digests.tsv), GNU objdump 2.45 of Espressif's [toolchain](https://github.com/espressif/crosstool-NG) esp-15.2.0_20251204 (GPL-3.0-or-later, run as a tool only), by [`generate_xtensa_vectors.py`](../scripts/generate_xtensa_vectors.py). Capstone 6.0.0a11 (BSD-3-Clause) has to agree on the instructions that it knows, but for returns whose unused field is not 0; only objdump says which ones a chip lacks |
| [`z80`](../plugins/z80/README.md) | [Z80 CPU User Manual](https://www.zilog.com/docs/z80/um0080.pdf), UM0080; Intel 8080/8085 Assembly Language Programming Manual. The [catalog](cpu-encodings.md#z80-8080-and-8085-undocumented-opcodes) has the sources of the undocumented instructions | [`z80-decode.tsv`](../tests/fixtures/z80-decode.tsv), GNU objdump 2.44 and `unidasm` of MAME 0.276, by [`generate_z80_vectors.py`](../scripts/generate_z80_vectors.py) |

No binutils or LLVM tool reads EFI Byte Code, so
[`generate_ebc_vectors.py`](../scripts/generate_ebc_vectors.py) makes the `ebc`
vectors from two other sources. 493 of them are known answers from
`src/tests/mod.rs` of the disassembler
[Spore](https://crates.io/crates/spore-disassembler/0.1.1) 0.1.1, Copyright (C)
2021 Samuel Wilder, under the zlib License. The script changes their text to the
syntax of the specification, and
[THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md) has the license. No Spore
code is included, and it was not run. The other vectors are instructions that
the script assembles from the specification. The
[EDK II interpreter](https://github.com/tianocore/edk2/tree/0b56aac07454bc79a4ae8363af2306b0b539cb2c/MdeModulePkg/Universal/EbcDxe),
BSD-2-Clause-Patent, was read to decide where the specification and Spore
differ. No code comes from it.

## HIEW save-state import

Field locations and view codes for HIEW 8.63 state format 4 came from
black-box observation on Windows x64. Ctrl+F10 saved independently generated
Text, Hex and Decode sessions, including two documents visited in sequence.
Tests generate the observed layout and compress it with the independently
licensed codec listed in [the inventory](dependencies.md#hiew-state-import).
The test fixtures contain synthetic document paths and coordinates.

## Symbol-table format references and fixture provenance

The symbol-reader work uses published layout facts from these primary sources:

| Source | Inspected scope |
| --- | --- |
| Microsoft [PE/COFF specification](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format) | Ordinary import descriptors, lookup/IAT metadata, name/ordinal imports, export aliases and forwarders, delay descriptors, and 18-byte COFF symbol/string records. For object files: machine types, section flags, extended relocation counts, and the relocation types of branches for x86, x64, ARM and ARM64 |
| LLVM 23.1.7 [COFF.h](https://github.com/llvm/llvm-project/blob/llvmorg-23.1.7/llvm/include/llvm/BinaryFormat/COFF.h) | The layout and the class identifier of the `/bigobj` header and its 20-byte symbols. `llvm-mc`, `llvm-objdump`, `llvm-readobj` and GNU binutils 2.44 gave the expected sections, symbols and branch targets; no output of these tools is stored |
| LLVM 20.1.8 [CVDebugRecord.h](https://github.com/llvm/llvm-project/blob/llvmorg-20.1.8/llvm/include/llvm/Object/CVDebugRecord.h) and [COFF.h](https://github.com/llvm/llvm-project/blob/llvmorg-20.1.8/llvm/include/llvm/BinaryFormat/COFF.h) | CodeView RSDS/NB10 identities and COFF layout facts. The PE loader fixtures are independently generated |
| System V gABI 4.2 [sections](https://gabi.xinuos.com/v42/elf/03-sheader.html), [string tables](https://gabi.xinuos.com/v42/elf/04-strtab.html), and [symbol tables](https://gabi.xinuos.com/v42/elf/05-symtab.html) | ELF32/64 section-backed symbol records, links, bindings, visibility, values, and string boundaries |
| System V gABI [dynamic linking](https://gabi.xinuos.com/elf/08-dynamic.html), the GNU [dynamic linking supplement](https://sourceware.org/gnu-gabi/program-loading-and-dynamic-linking.txt), and the LSB [symbol versioning ABI](https://refspecs.linuxfoundation.org/LSB_3.1.1/LSB-Core-generic/LSB-Core-generic/symversion.html) | Dynamic tags, System V and GNU hash geometry, and version indices/records. The loader fixtures use generated integer fields and original names. |
| Arm [ELF32 symbol values](https://github.com/ARM-software/abi-aa/blob/main/aaelf32/aaelf32.rst#553symbol-values), consulted 2026-11-28 | ARM/Thumb instruction-state encoding in function symbol values |
| Apple XNU [loader.h](https://github.com/apple-oss-distributions/xnu/blob/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/EXTERNAL_HEADERS/mach-o/loader.h) and [nlist.h](https://github.com/apple-oss-distributions/xnu/blob/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/EXTERNAL_HEADERS/mach-o/nlist.h) at `43a90889846e00bfb5cf1d255cdc0a701a1e05a4` | Mach-O sections, nlist, library ordinals, indirect tables, bind/rebase opcodes and export-trie flags |
| Apple dyld [fixup-chains.h](https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/include/mach-o/fixup-chains.h) and [MachOFile.cpp](https://github.com/apple-oss-distributions/dyld/blob/fd8d0c4d52320ebf64db34f3cb280310d905c5ae/common/MachOFile.cpp) | Chained table geometry, word layouts, addends and page start indexing |

The [readers](../crates/hiewbie-core/src/symbols.rs), their per-format tests, and
the shared [symbol fixtures](../tests/fixtures/symbol_images.rs),
[PE loader fixtures](../tests/fixtures/pe_loader.rs) and
[PE summary tables](../tests/fixtures/pe_directories.rs) are original
hiewbie code. Tests construct byte arrays or sparse byte sources from documented
integer fields; no upstream header text, binary samples, proprietary HIEW code,
or manual text is copied. This work introduces no new dependency or third-party
source distribution. The existing MIT licensing of hiewbie's original code
continues to apply.

Fixture coverage establishes the implemented table subset and failure handling.
It does not establish a complete PE loader inventory, sectionless ELF dynamic
symbol runtime resolution, all dyld encoding variants, native-platform execution,
or original-HIEW runtime parity. Those limitations and the distinction between
metadata records and navigable targets are explicit in ADR 0005.

### Language metadata in Decode

The Go table reader follows the Go 1.18 and 1.20+ layouts in the
[Go `debug/gosym` reader](https://go.dev/src/debug/gosym/pclntab.go) and
[linker](https://go.dev/src/cmd/link/internal/ld/pcln.go). The implementation
uses checked Go records and the existing file mappings. The Go compiler is
used only to generate local fixtures. Known ELF and Mach-O sections locate
the table directly. PE requires the Go build-info signature and a unique
checked table header in read-only data. The lookup caps table bytes, retained
names, function ranges and read work.

The linked Mach-O reader follows the documented Objective-C 2 class and
relative method list layout from [Apple objc4](https://github.com/apple-oss-distributions/objc4/tree/objc4-841.13/runtime).
The implementation uses only checked 64-bit, little-endian Mach-O ranges.
Fixture source declares an original class, methods, and a category and is
compiled by Clang. No Objective-C runtime code is reused.

## Structure-record format references and provenance

The [bounded structure-record contract](format-records.md) adds DOS MZ, NE, NetWare/x86, TE firmware,
Mach-O commands/sections/thread states, and selected relocation/debug metadata.
These primary specifications and published source layouts establish field
meanings and implementation decisions. The runtime evidence and loader coverage
are recorded separately.

| Primary source and inspected revision | Facts used |
| --- | --- |
| Microsoft Press [MS-DOS Encyclopedia, Section II](https://www.pcjs.org/documents/books/mspl13/msdos/encyclopedia/section2/) | DOS page/paragraph units, register origins, and complete relocation target words. The DOS reader and generated fixture are original Rust. |
| Microsoft Press [MS-DOS Encyclopedia, Appendix K](https://msarchive.pcjs.org/mspl13/msdos/encyclopedia/appendix-k/) | NE fixed header, segment ordinals and lengths, entry bundles, names, module references, shifted Win16 resource offsets and lengths, and chained versus additive relocation records. The reader and fixtures are independently written. |
| Microsoft Press [MS-DOS Encyclopedia, Appendix K](https://msarchive.pcjs.org/mspl13/msdos/encyclopedia/appendix-k/) and [Wine 11.0 NE loader](https://github.com/wine-mirror/wine/blob/wine-11.0/dlls/krnl386.exe16/ne_segment.c) | NE iteration record layout, packed stream bounds, fixup placement after the stored stream, and chain links in expanded bytes. Only format facts were used. |
| Microsoft [Windows 3.1 SDK Programmer’s Reference, Vol. 4, §§6.2.7 and 6.3](https://www.bitsavers.org/pdf/microsoft/windows_3.1/Windows_3.1_Programmers_Reference_Volume_4_Resources_1992.pdf#page=90) and Microsoft [KB Q59916](https://www.betaarchive.com/wiki/index.php/Microsoft_KB_Archive/59916) | Win16 constant entries and relocation source widths, and OS/2 numeric resource records mapped to the trailing segment-table entries. Only format facts were used. |
| [Wine developer analysis of early NE headers](https://list.winehq.org/hyperkitty/list/wine-gitlab%40list.winehq.org/thread/F23ULGUX2QGQWCGFMRU5QQFI3BVQJAOT/) [Wine loader development notes](https://www.winehq.org/pipermail/wine-devel/2017-December/120594.html), and [Matt Pietrek, Windows Internals, p. 37](https://www.bitsavers.org/pdf/microsoft/windows_3.1/Pietrek_-_Windows_Internals_1993.pdf#page=37) | Early field extent, default 512-byte segment alignment, and the `KERNEL` module clue for early Windows targets. The implementation uses bounded records and separately measured HIEW fixtures. |
| Microsoft [Windows 3.1 SDK Programmer’s Reference, Vol. 4, §6.3](https://bitsavers.trailing-edge.com/pdf/microsoft/windows_3.1/Microsoft_Windows_3.1_SDK_1992/PC30211-0492_Programmers_Reference_Volume_4_199204.pdf#page=92) and Microsoft [New Executable Format, Per Segment Data](https://github.com/qb40/exe-format) | Win16 floating-point fixup target kind, six subtype words, and reserved field. The reader and fixtures are independently written. |
| Microsoft [Windows 3.1 SDK Programmer’s Reference, Vol. 1, §24.2](https://bitsavers.trailing-edge.com/pdf/microsoft/windows_3.1/Microsoft_Windows_3.1_SDK_1992/PC28915-0492_Programmers_Reference_Volume_1_199204.pdf#page=450) and [Wine 11.0 Win16 segment reader](https://github.com/wine-mirror/wine/blob/wine-11.0/dlls/krnl386.exe16/ne_segment.c#L64-L78) | Win16 self-load flag and six far pointer slots. The Wine reader records ASCII A0 (3041h) as the marker, corroborated by the registered HIEW replay. Only format facts were used. |
| Novell [NLM Types](https://www.novell.com/documentation/developer/libc/libc_vol1/data/amipyr6.html) and [Loading and Unloading NLMs](https://www.novell.com/documentation/developer/clib/ndev_enu/data/huiw0a08.html) | Generic, LAN and disk module type values, separately allocated code and data, and loader-resolved externals |
| GNU binutils BFD [i386 fixed header](https://gnu.googlesource.com/binutils-gdb/+/37f7f684de0e53c8add5ff43d73082bf98985321/include/nlm/i386-ext.h), [internal header](https://gnu.googlesource.com/binutils-gdb/+/37f7f684de0e53c8add5ff43d73082bf98985321/include/nlm/internal.h), [header constants](https://gnu.googlesource.com/binutils-gdb/+/37f7f684de0e53c8add5ff43d73082bf98985321/include/nlm/common.h), and [i386 target](https://gnu.googlesource.com/binutils-gdb/+/37f7f684de0e53c8add5ff43d73082bf98985321/bfd/nlm32-i386.c) at `37f7f684de0e53c8add5ff43d73082bf98985321` | NetWare/x86 signature, header field order and size, relative entry conventions, and the two i386 relocation flags. Files are GPLv2 or later. Only format facts were used. The Rust reader and fixtures are independently written. |
| GNU binutils BFD [NLM symbol records](https://gnu.googlesource.com/binutils-gdb/+/a1bf24956370142803e3204fb64f5cbd5c69c750/bfd/nlmcode.h) | Counted public and debug records, section-relative values, and absolute debug values. Only format facts were used. |
| GNU binutils BFD [auxiliary header layouts](https://gnu.googlesource.com/binutils-gdb/+/37f7f684de0e53c8add5ff43d73082bf98985321/include/nlm/external.h) and [NLM header reader](https://gnu.googlesource.com/binutils-gdb/+/37f7f684de0e53c8add5ff43d73082bf98985321/bfd/nlmcode.h) | Version and extended field widths, copyright count and terminator, and the length convention for vendor headers. Only format facts were used. |
| radare2 [iterated page addressing](https://github.com/radareorg/radare2/blob/d7318e7b3ffdd88633887294593767ea1fbee991/libr/bin/format/le/le.c#L188-L194) and RetroLinker [physical LE page reading](https://github.com/BinaryMelodies/RetroLinker/blob/1f649fa369d55ee7ae2dc45937fceafa169b6bbc/src/format/leexe.cc#L1449-L1467) | The readers illustrate two LE layouts. Hiewbie uses a byte displacement when the file declares a separate iterated-data map and a physical page number when that field is zero. Only format facts were used. |
| IBM [LX format revision 10](https://openwatcom.org/ftp/devel/docs/lxomf.pdf#page=75), the later [OS/2 Toolkit 4.5 LX reference](https://komh.github.io/os2books/os2tk45/lxref.htm#25-object-page-table), and Open Watcom [`exeflat.h`](https://github.com/open-watcom/open-watcom-v2/blob/96b007f094bb21c6108b2793706fa298da59fc5e/bld/watcom/h/exeflat.h#L239-L244) at `96b007f094bb21c6108b2793706fa298da59fc5e` | Revision 10 names page kind 4 as a range and kind 5 as compressed without defining a range record; the later toolkit marks kind 4 unused. Open Watcom gives the shared LE/LX kind 4 a name but no count or extent layout. Hiewbie therefore keeps LE kind 4 and 5 and LX kind 4 as distinct raw descriptors instead of inventing a mapping. Only format facts were used. |
| Open Watcom [NetWare linker output](https://github.com/open-watcom/open-watcom-v2/blob/6f4e733423f4bbd59761a756d7bc3b8b35bbab30/bld/wl/c/loadnov.c) | Length-prefixed autoload names and their header count. Only format facts were used. |
| UEFI PI 1.8A [TE header](https://uefi.org/specs/PI/1.8A/V1_TE_Image.html), [creation](https://uefi.org/specs/PI/1.8A/V1_TE_Image_Creation.html), and [loading](https://uefi.org/specs/PI/1.8A/V1_TE_Image_Loading.html), chapter 17 | One 40-byte header, original PE values, stripped-header bias, the two directories, and the nonzero-RVA/zero-size position-independent convention |
| UEFI 2.10 [Overview §2.1.1](https://uefi.org/specs/UEFI/2.10/02_Overview.html) | Firmware machine tags, particularly `0x01C2` as ARMTHUMB_MIXED rather than a mandatory Thumb-only entry |
| Microsoft [PE/COFF specification](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format) | Section headers, machine values, data-directory address domains, .rsrc hierarchy and UTF-16 names, relocation blocks, HIGHADJ pairs, ARM/Thumb MOVW/MOVT widths, debug-directory records, and certificate alignment. The [PE fixture](../tests/fixtures/pe_directories.rs) is independently generated. |
| Microsoft Windows SDK [`winnt.h`](https://github.com/microsoft/win32metadata/blob/d31cac6680cadbaf39045301128048baccec92d2/generation/WinSDK/RecompiledIdlHeaders/um/winnt.h#L22057-L22161) at `d31cac6680cadbaf39045301128048baccec92d2`, [PE32 type documentation](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-image_load_config_directory32), and Microsoft's [CFG](https://learn.microsoft.com/en-us/windows/win32/secbp/pe-metadata) and [EH continuation](https://learn.microsoft.com/en-us/cpp/build/reference/guard-enable-eh-continuation-metadata?view=msvc-170) documentation | Size-versioned field offsets and widths, PE32 process flags and mask order, preferred VA descriptors, long-jump record stride and reserved fields, and EH continuation RVAs. [LLVM lld's COFF writer](https://llvm.googlesource.com/llvm-project/+/cf2e828925dc8c9656e800387820b49be03109d6/lld/COFF/Writer.cpp) cross-checks the RVA list. Only format facts were used. |
| EDK2 [`PeImage.h`](https://github.com/tianocore/edk2/blob/cd6f70671097dcccc9b70a4dfcd2d037a51f453c/MdePkg/Include/IndustryStandard/PeImage.h), [`BasePeCoff.c`](https://github.com/tianocore/edk2/blob/cd6f70671097dcccc9b70a4dfcd2d037a51f453c/MdePkg/Library/BasePeCoffLib/BasePeCoff.c), and [`GenFw.c`](https://github.com/tianocore/edk2/blob/cd6f70671097dcccc9b70a4dfcd2d037a51f453c/BaseTools/Source/C/GenFw/GenFw.c), `cd6f70671097dcccc9b70a4dfcd2d037a51f453c` | Retained section headers, unchanged original RVAs, loaded header base, full retained header prefix, adjusted raw/debug pointers, and loader-specific restrictions |
| EDK2 `edk2-stable202402` [`Elf32Convert.c`](https://github.com/tianocore/edk2/blob/edk2-stable202402/BaseTools/Source/C/GenFw/Elf32Convert.c) and [`GenFw.c`](https://github.com/tianocore/edk2/blob/edk2-stable202402/BaseTools/Source/C/GenFw/GenFw.c) | ARM ELF conversion preserves the entry state bit, emits ARMTHUMB_MIXED, and copies the entry into TE |
| LLVM `llvmorg-20.1.8` [`CVDebugRecord.h`](https://github.com/llvm/llvm-project/blob/llvmorg-20.1.8/llvm/include/llvm/Object/CVDebugRecord.h) | RSDS/PDB70 and NB10/PDB20 fixed-header field order and age/signature layout |
| Apple XNU `43a90889846e00bfb5cf1d255cdc0a701a1e05a4`, [`loader.h`](https://github.com/apple-oss-distributions/xnu/blob/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/EXTERNAL_HEADERS/mach-o/loader.h), [`reloc.h`](https://github.com/apple-oss-distributions/xnu/blob/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/EXTERNAL_HEADERS/mach-o/reloc.h), [`x86_64/reloc.h`](https://github.com/apple-oss-distributions/xnu/blob/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/EXTERNAL_HEADERS/mach-o/x86_64/reloc.h), [`arm/reloc.h`](https://github.com/apple-oss-distributions/xnu/blob/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/EXTERNAL_HEADERS/mach-o/arm/reloc.h), and [`arm64/reloc.h`](https://github.com/apple-oss-distributions/xnu/blob/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/EXTERNAL_HEADERS/mach-o/arm64/reloc.h) | Load-command/section layouts, SG_HIGHVM, ordinary/scattered relocations, PAIR/SUBTRACTOR rules, and ARM HALF length-bit meanings |
| Apple XNU `f6217f891ac0bb64f3d375211650a4c1ff8ca1ea`, [`i386/thread_status.h`](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/mach/i386/thread_status.h), [`i386/_structs.h`](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/mach/i386/_structs.h), [`arm/thread_status.h`](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/mach/arm/thread_status.h), and [`arm/_structs.h`](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/osfmk/mach/arm/_structs.h) | Explicit x86/x64/ARM/ARM64 thread flavors, 32-bit-word counts, PC offsets, and ARM CPSR state; cross-checked against the earlier XNU layout reference |
| Apple cctools [`arm64/reloc.h`](https://github.com/apple-oss-distributions/cctools/blob/e0d56624eca2a76c2ace4c21850df9e666de4ca5/include/mach-o/arm64/reloc.h), `e0d56624eca2a76c2ace4c21850df9e666de4ca5` | Updated ARM64 ADDEND description and examples, including BRANCH26 as well as PAGE21/PAGEOFF12 |
| Apple ld64 [`macho_relocatable_file.cpp`](https://github.com/apple-oss-distributions/ld64/blob/f60a74eaa2c99585de1dc0f2820e7a9f8aaf522c/src/ld/parsers/macho_relocatable_file.cpp), `f60a74eaa2c99585de1dc0f2820e7a9f8aaf522c` | Independent confirmation of relocation pair constraints and signed addend interpretation |

The inspected EDK2 files carry BSD-2-Clause-Patent identifiers. LLVM's CodeView
header carries Apache-2.0 with the LLVM exception. The Apple loader, relocation,
and thread headers and the inspected cctools/ld64 files carry APSL 2.0 notices.
File-specific additional notices matter: XNU's generic `reloc.h` also contains
Christopher G. Demetriou's three-clause BSD notice, while
`i386/thread_status.h` additionally carries OSF/Carnegie Mellon notices and the
Carnegie Mellon permission/retention terms. These source notices were reviewed
as part of source selection; they are not relabelled as the project's MIT
license. No upstream header text, implementation, or binary was copied or
substantially adapted into hiewbie by this work, so it introduces no new
third-party source distribution or runtime dependency.

The new [TE reader](../crates/hiewbie-core/src/formats/te.rs),
[Mach-O helpers](../crates/hiewbie-core/src/formats/macho/), shared record model,
and [TE](../tests/fixtures/te_images.rs),
[Mach-O image](../tests/fixtures/macho_images.rs), and
[Mach-O record](../tests/fixtures/macho_records.rs) fixture generators are
independently written MIT project code. Fixtures construct original byte arrays
from published integer fields and instruction encodings. They contain no
redistributed firmware, proprietary HIEW content, third-party executable, or PDB.

The [TEST-006 generator](../build/host_inspection.py) builds three original
MIT fixtures from integer fields and instruction bytes. The
[expected CLI report](../build/host-inspection.txt) records hiewbie's own
output on the tree of `1087555e`. LLVM 23.1.7 `llvm-readobj` independently
identified the three architectures and the PE and ELF entry fields.
`llvm-objdump --macho --private-headers` confirmed the ARM64 segment base
of 100000000h, its file offset of zero and the LC_MAIN entry offset of
100h. The [input checks](../build/test_release_host_inspection.py) pin the
complete images and entry bytes. No external executable is distributed.

The [P0 recordings](../scripts/p0_replay.py) reuse that generated PE32,
derive PE32+ by setting the AMD64 machine, optional header size, image base
and 64-bit fields, and retain the same entry offset. The raw byte strings
and [search pairs](../tests/fixtures/p0_search.json) are original MIT
test data. All adapters compare against independently specified results.

The official [HIEW format list](https://www.hiew.ru/) establishes that TE/TE64 and
Mach-O are advertised formats. It does not establish precise TE/TE64 label
semantics or the added T/R structure controls. Hiewbie's documented common-header
and machine-width interpretation is specification-based. The generated tests
establish its own metadata subset and byte-preservation behavior; firmware
loadability, complete dyld/fixup resolution, the complete host matrix, and
original-HIEW runtime equivalence remain distinct evidence requirements.

## Text code-page data

The portable Unicode-to-byte converter uses the
[ICU Windows UCM tables](https://github.com/unicode-org/icu-data/tree/6eac2f4d349d9f4a0825103bb41845d8e5ab7add/charset/data/ucm)
at revision `6eac2f4d349d9f4a0825103bb41845d8e5ab7add`. The imported
`windows-<number>-<version>.ucm` files carry IBM and contributor copyright
notices. The [upstream license](https://github.com/unicode-org/icu-data/blob/6eac2f4d349d9f4a0825103bb41845d8e5ab7add/LICENSE)
and [mapping format](https://unicode-org.github.io/icu/userguide/conversion/data.html)
allow the sorted Unicode-to-byte records and substitutions to be packaged
with the [retained notices](../THIRD_PARTY_NOTICES.md).

Run `python3 scripts/generate_code_pages.py SOURCE/charset/data/ucm
crates/hiewbie-core/src/codepage/windows.bin` from the workspace root with
that exact upstream checkout. The blob contains 117 pages and its SHA-256
is `a52920d2bd1f98bc56e9fd3bdd7e1278c5cb197ab83ede759afbb9110506a198`.
The generator includes single-scalar round-trip and forward-fallback
records. Stateful output, multi-scalar mappings, and later Windows
conversion changes remain outside this verification. The Rust converter,
terminal workflow, and test fixtures are independent project code.
The native Windows adapter obtains the system alias identifiers through
[GetACP](https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-getacp)
and [GetOEMCP](https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-getoemcp).
The adapter still uses the bundled tables for conversion and single-byte
glyph decoding. It does not use Win32 best-fit conversions for source edits.

## Archives

[ArcForge](https://github.com/stokaro/arcforge) reads the archives. It is a
dependency, and no code of it is copied. Its packages and licenses are in the
[inventory](dependencies.md#archive-members).

[`tests/fixtures/archives`](../tests/fixtures/archives) holds eight small archives.
[`build.sh`](../tests/fixtures/archives/build.sh) makes them with Info-ZIP 3.0,
7-Zip 26.06, GNU tar 1.35 and Apple gzip 487, which share no code with ArcForge.
The members are the generated program
[`pe.bin`](../tests/fixtures/hiew_names) and short texts written for the test.

## File type rules

`hiewbie --identify` uses the magic database of
[`file` 5.48](https://github.com/file/file/tree/eb754ace19fed5481d8142426543100a2d6bae4e),
commit `eb754ace19fed5481d8142426543100a2d6bae4e`, reviewed on 2026-12-23. The
license of the project, BSD-2-Clause, is in
[`data/magic/COPYING`](../data/magic/COPYING). Of its 357 rule files, `os9` has its
own BSD-2-Clause notice, `compress` and `diff` contain parts with a free-use
notice, and `biosig` and `r` name another author. These notices stay in
[`magic.txt`](../data/magic/magic.txt) and are repeated in the
[third-party notices](../THIRD_PARTY_NOTICES.md#rules-of-the-file1-magic-database).

[`data/magic/README.md`](../data/magic/README.md) has the update steps and what the
import leaves out. The interpreter is hiewbie code. It was written from the
`magic(5)` manual and by reading the control flow of `softmagic.c`,
`apprentice.c`, `ascmagic.c`, `encoding.c`, `is_tar.c`, `is_json.c`, `is_csv.c` and
`der.c` at that commit, and follows the order of their tests. The end of an ELF line
follows the wording and the version arithmetic of `readelf.c`. The test files of
`file` are not copied, because their origin is mixed.

## ELF section and relocation references

The [ELF structure implementation](elf-structures.md) and
[`elf_structures.rs`](../tests/fixtures/elf_structures.rs) fixtures are original
MIT-licensed code generated from integer fields and independently fixed expected
offsets. The PTY fixture is independently assembled in Python. No executable
sample, decompressor, foreign parser implementation or new dependency is added.
The following primary references were consulted on **2026-11-29** for format
facts, not copied source or manual text.

| Reference | Facts used |
| --- | --- |
| Current System V gABI 4.3 DRAFT: [section headers](https://gabi.xinuos.com/elf/03-sheader.html), [string tables](https://gabi.xinuos.com/elf/04-strtab.html), [symbols](https://gabi.xinuos.com/elf/05-symtab.html), [relocations](https://gabi.xinuos.com/elf/06-reloc.html) | Extended counts/indices; type-dependent links; NOBITS/TLS/compression; empty string tables; REL/RELA and RELR. The current compression rule permits SHF_ALLOC + SHF_COMPRESSED for ET_REL; the older 4.2 text is not used for that rule. |
| Intel386 ABI 1.0, 2015-02-03, [§3.3.1/Table 3.6](https://www.uclibc.org/docs/psABI-i386.pdf) | i386 data-field relocation codes, widths and formulas |
| AMD64 ABI Draft 1.0, 2018-01-28, [§4.4.1/Table 4.9](https://raw.githubusercontent.com/wiki/hjl-tools/x86-psabi/x86-64-psABI-1.0.pdf) | x86-64 scalar fields, wordclass versus fixed widths, and LP64-only PC64 |
| Arm ABI 2026Q3 (2026-11-03), revision `9f9e067e6c6a5d3c5c8326756500cdbd940b8ff7`: [aaelf32](https://github.com/ARM-software/abi-aa/blob/9f9e067e6c6a5d3c5c8326756500cdbd940b8ff7/aaelf32/aaelf32.rst), [aaelf64](https://github.com/ARM-software/abi-aa/blob/9f9e067e6c6a5d3c5c8326756500cdbd940b8ff7/aaelf64/aaelf64.rst) | ARM/AArch64 scalar codes, widths, implicit addends, PREL31 and dynamic-field constraints. Both documents declare CC-BY-SA-4.0 AND Apache-Patent-License; their text is not relabelled MIT or copied into the implementation. |
| Ulrich Drepper, [ELF TLS handling §2](https://www.akkadia.org/drepper/tls.pdf) | TLS symbol values differ from process VAs; stored TLS initialization templates can themselves contain relocations |
| GNU [objcopy compression options](https://sourceware.org/binutils/docs/binutils/objcopy.html) and [ld](https://sourceware.org/binutils/docs/ld.html) | GNU `.zdebug` naming versus gABI flags and the need to decompress before interpreting logical content |
| LLVM [D52917, revision 168480](https://reviews.llvm.org/D52917?id=168480) | Legacy ZLIB + big-endian u64 compression-header geometry, independent of ELF class and data order; format facts only, no implementation reuse |

Compressed bytes remain directly inspectable but are not decompressed in this
change. Required [#148](https://github.com/stokaro/hiewbie/issues/148) owns bounded
decoding, a logical address domain, decompressor selection/license review and
cross-target tests. Unsupported machine-specific relocation layouts and
instruction sequences remain explicit rather than inheriting an unqualified
generic interpretation.

## Provenance policy

No upstream ArtCraft or HIEW implementation code or build scripts were copied.
The original specifications, editor, and build orchestration are independently
written. Selected Cargo dependency versions and license review are recorded in
[dependencies.md](dependencies.md); optional development-skill adaptations retain
their separate [provenance and notices](../THIRD_PARTY_NOTICES.md).

For future copied or substantially adapted material, record the source repository,
file, exact commit, original license, retained notice, destination file, and local
changes. Include required notices in source and release artifacts. Keep hiewbie's
original code MIT-licensed and describe third-party licenses accurately.

Hex byte display uses characters defined by the PC glyph and encoding
standards. The editor keeps byte values authoritative across rendering and
editing. [IBM PC display glyph mapping](https://www.unicode.org/Public/MAPPINGS/VENDORS/MISC/IBMGRAPH.TXT)
and [Microsoft CP437 mapping](https://www.unicode.org/Public/MAPPINGS/VENDORS/MICSFT/PC/CP437.TXT).

## HEM corpus extraction tool

The offline HEM corpus preparation described in [hem-corpus.md](hem-corpus.md)
uses ArcForge's `arcforge-cli` only to extract the pinned RAR 2.0 archives.
Revision [`4e613aa0eeb97e415788cbb81ccbdaa89e76f446`](https://github.com/stokaro/arcforge/tree/4e613aa0eeb97e415788cbb81ccbdaa89e76f446)
was reviewed on **2026-12-13**. ArcForge is MIT-licensed. hiewbie copies no
ArcForge source, does not link to it, and does not include it in release
archives. The corpus script verifies every archive before extraction and every
resulting path, size and SHA-256 against its committed manifest.

### LX page expansion

The independently implemented LX decoder uses the iteration record layout in
[IBM's LX specification §2.17](https://komh.github.io/os2books/os2tk45/lxref.htm)
and the token fields published by [Wynn and Wu, §3.2](https://cis-linux1.temple.edu/~jiewu/research/publications/Publication_files/The%20Effect%20of%20Compression%20on%20Performance%20in%20a%20Demand%20Paging%20System.pdf#page=9).
[OS2BITS `lxunpack.h` at `7e0ee9f`](https://github.com/lightelf76/OS2BITS/blob/7e0ee9fe0fd72d0e59e28c58d2e7b20ee3a5e31e/lxunpack.h)
clarifies the long reference length and the zero terminator. The Rust decoder
and generated fixtures use these format facts. They distribute no upstream
source, binaries, or third-party compression dependency.
