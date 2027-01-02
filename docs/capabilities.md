# Compiled capabilities and the finite extension roadmap

This is the contract for [#81](https://github.com/stokaro/hiewbie/issues/81).
The native report and portable query describe what the current build implements.
The roadmap records evaluated possibilities. A candidate's upstream architecture
list does not enable a hiewbie operation.

## Query the current build

```sh
hiewbie --capabilities
hiewbie --capabilities --json
```

Neither command opens a file or initializes a terminal. Files and inspection
options are rejected instead of being silently ignored. `--json` is scoped to
`--capabilities`. The native CLI starts with the full portable catalog from
[`hiewbie_core::capabilities::current()`](../crates/hiewbie-core/src/capabilities.rs)
and registers the native adapter entries. `raw.native-save` reports compiled replacement,
timestamp, and host metadata policy. On Linux, macOS, Windows, and FreeBSD,
`devices.raw` describes the native adapter and its in-place write limits. The
portable catalog remains available to headless and browser adapters.

The same ordinary Rust API is available when the core is compiled for WASM.
The initial [browser editor](../web/README.md) is verified through a separate
real-browser acceptance workflow. Its coverage remains narrower than the
portable capability inventory.
The browser worker reads the command catalog from the loaded WebAssembly
module. The catalog includes availability and overrides for the browser
adapter. Further coverage and release qualification are tracked in
[#96](https://github.com/stokaro/hiewbie/issues/96).

### Schema 1

| Field | Meaning |
| --- | --- |
| `schema_version` | Integer contract version; currently 1 |
| `version` | Compiled hiewbie package version |
| `scope` | Explicit distinction between implementation availability and target runtime evidence |
| `capabilities[].id` | Stable, case-sensitive identifier for one operation |
| `category` | `raw`, `decode`, `assembly`, `references`, `symbols`, `format`, `extensions`, or `devices` |
| `status` | `available`, `limited`, or `unavailable` |
| `backend` | Loaded implementation's name and version, or null |
| `modes`, `byte_orders` | Implemented interpretation scope; empty for unavailable operations |
| `limitations` | Concrete incomplete coverage or the reason the operation is unavailable |
| `evidence` | Repository test/contract paths or tracked implementation issue links |

`available` means the named operation is implemented. `limited` means its
listed subset is usable, with the recorded gaps. Neither means every instruction,
format variant, operating system or release artifact is verified.
`unavailable` means the current product has no loaded implementation for that
operation. Research-only assemblers remain unavailable.

Unknown IDs are distinct from known unavailable IDs. `report.get(id)` returns
`None` only for an absent ID. `report.require(id)` returns
`LookupError::Absent` or `LookupError::Unavailable` as appropriate;
`Status::is_usable()` accepts Available and Limited. A caller must also honor
the selected mode, byte order and limitations; a usable little-endian decoder
does not make a big-endian request valid.

New IDs and evidence details may be added within schema 1. Removing/renaming an
ID or changing its meaning requires a schema migration. Consumers must tolerate
additional IDs and fields while rejecting unknown required schema versions.

### Independent production operations

| Operation | Compiled implementation | Present scope | Separate missing work |
| --- | --- | --- | --- |
| Raw read and overwrite | hiewbie-core | Bounded logical bytes, pending overwrite, undo/redo | Device persistence |
| [Settings profiles](settings.md) | Native terminal | Versioned local preferences, alias and palette profiles, selected INI import, and independent session-state persistence | The profile schema and state files apply to the native terminal. |
| [Crypt transforms](crypt.md) | hiewbie-core, native terminal, and browser | Bounded register and immediate programs, block and value previews, shared settings, transactional Apply, and separate output export | Native output uses a destination path. Browser program and preview outputs are local downloads. |
| Native regular-file save | hiewbie native adapter | Same-directory replacement, small edits written into large files, Save Copy As, supported host metadata, and view Esc/F10 modification-time choices | Host and filesystem limits are listed by `raw.native-save`. Power-loss qualification is pending. |
| Native annotations | hiewbie native adapter | Revision-bound names, comments, color ranges, and opt-in per-view bookmarks | `raw.native-annotations` describes the [native sidecar](annotations.md). |
| Archive members | ArcForge behind the native adapter | Members of [archives](commands.md#archives) as read-only documents, also in nested archives | `format.archive` lists the formats and limits. The browser build has no archive reader. |
| HIEW Names and linker maps | hiewbie portable grammar and native adapter | HIEW 8.63 binary Names, CP437 NAMET, checked PE COFF public symbols, GNU ld PE MAP and LLD `/LLDMAP` import/export | `symbols.hiew-binary-names`, `symbols.hiew-namet`, `symbols.coff-map`, `symbols.gnu-pe-map`, and `symbols.lld-map` describe the [format inventory and reference evidence](annotations.md#hiew-names-text-transfer). |
| Borland Names transfer | hiewbie portable grammar and native adapter | x86 PE32 ILINK32 5.00 public symbols with checked logical segments and explicit alias selection | `symbols.borland-map` describes the [format and its limits](annotations.md#hiew-names-text-transfer). |
| DeDe Names transfer | hiewbie portable grammar and native adapter | x86 PE32 ASCII IDA MAP with separate handler names and reference comments | `symbols.dede-map` describes the [source-qualified dialect, installed exporter replay, and independent reader evidence](annotations.md#hiew-names-text-transfer). |
| x86-16/32/64 decoding | iced-x86 1.23.0 | Little-endian bounded decoding | Exhaustive versioned extension qualification |
| NES 2A03 decoding | [NES plugin](nes-cartridges.md), not the editor | All 151 official NMOS opcodes through qualified CPU-to-PRG mappings in the ordinary Code view and `--contribution decoder`, while the plugin is loaded. A CPU profile adds the 98 stable [undocumented opcodes](cpu-encodings.md#ricoh-2a03-and-2a07-undocumented-opcodes) | Unstable opcodes, assembly, mapper execution, and code/data inference |
| Game Boy SM83 decoding | [Game Boy plugin](../plugins/gameboy/README.md), not the editor | All 500 documented opcodes, in cartridges through bank 0 and the selected bank of an MBC1, MBC2, MBC3 or MBC5, and in raw dumps with a base address, in the ordinary Code view and `--contribution decoder`, while the plugin is loaded. F8 shows the cartridge header and checks both checksums | Banks of other cartridge chips, bank 20h, 40h or 60h of an MBC1 at 0000h, assembly, and execution |
| Game Boy Advance ARMv4T decoding | [Game Boy Advance plugin](../plugins/gba/README.md), not the editor | All A32 and Thumb instructions of ARMv4T, in cartridges at 08000000h with their mirrors, in multiboot images at 02000000h and in raw dumps with a base address, in the ordinary Code view and `--contribution decoder`, while the plugin is loaded. `BX PC` changes between Thumb and ARM code. F8 shows the cartridge header and checks its checksum | Targets of `BX` with another register, loaded literal values, assembly, save types, BIOS calls and Nintendo DS files. The built-in ARM and Thumb decoders have the [same version](arm-revision-coverage.md) without the plugin |
| ATmega328P device description | [AVR plugin](../plugins/avr/README.md), not the editor | 32 KiB of Flash for the default profile, the 26 interrupt vectors with their names on F8 and Shift+F8, and the data address of an I/O operand as a comment | Other devices and their vector layouts, bootloader vector tables, names of I/O registers, and a check against a Microchip manual |
| AVR firmware images | [AVR plugin](../plugins/avr/README.md), not the editor | Raw Flash images with Flash byte addresses, opened by themselves when they start with `jmp`, and ELF files of machine 83 with the profile of their header | Intel HEX, other raw images without a choice of the map and view, and EEPROM and fuse images |
| AVR decoding | [AVR plugin](../plugins/avr/README.md), not the editor | The instructions of the classic AVR cores or of the ATmega328P, in the ordinary Code view and `--contribution decoder`, while the plugin is loaded | AVRrc encodings, execution, and code/data inference |
| AVR assembly | [AVR plugin](../plugins/avr/README.md), not the editor | One instruction at a time in Decode edit and with `--contribution assembler`, checked by reading it back with the decoder of the plugin | Symbols, labels, expressions, `.+n` and instruction search |
| Xtensa decoding for ESP8266 and ESP32 | [Xtensa plugin](../plugins/xtensa/README.md), not the editor | The instructions of the ESP8266 (LX106), ESP32 (LX6), ESP32-S2 and ESP32-S3 (LX7), with a profile for the options of each chip, in ESP application images at the addresses of their segments, in ELF files and in raw dumps with a base address, in the ordinary Code view and `--contribution decoder`, while the plugin is loaded. F8 shows the image header, checks its checksum and lists the segments and the images of a file | Targets of `JX` and `CALLX`, loaded literal values, assembly, partition tables, the SHA-256 digest and images that start with EAh. ESP chips with a RISC-V processor use the `riscv` plugin |
| ARM and Thumb decoding | yaxpeax-arm 0.5.0 and hiewbie-core | Little-endian and BE32 instructions, linked ELF32 BE8, ELF32 ARM/Thumb/data mapping symbols, selected direct branches, bounded Thumb IT state, [same-length Advanced SIMD operations](arm-revision-coverage.md#advanced-simd-with-three-registers-of-the-same-length), [miscellaneous two-register operations](arm-revision-coverage.md#miscellaneous-two-register-advanced-simd-operations), [modified immediates and shifts](arm-revision-coverage.md#advanced-simd-modified-immediates-and-shifts), [mixed widths, lanes, and permutations](arm-revision-coverage.md#advanced-simd-mixed-widths-lanes-and-permutations), and [element and structure transfers](arm-revision-coverage.md#advanced-simd-element-and-structure-transfers), and [core-register transfers](arm-revision-coverage.md#core-register-transfers-for-advanced-simd-and-vfp) | Nine [architecture versions](arm-revision-coverage.md) from ARMv4T to ARMv8, or every known encoding by default. Text assembly for A32 and Thumb is open ([#1236](https://github.com/stokaro/hiewbie/issues/1236)). Jumps without a known Thumb boundary report unknown IT context. |
| AArch64 decoding | yaxpeax-arm 0.5.0 and hiewbie-core | Little-endian A64 instructions in either container data order, checked PC-relative operands, and [versioned scalar and extension families](aarch64-decode-coverage.md) including SVE predicate operations, transfers and prefetch, SVE2 scalar-range predicates and vector-base non-temporal transfers, and versioned SVE permutations | Wider scalable-vector, matrix and other extension coverage |
| x86 textual assembly | iced-x86 1.23.0 and hiewbie-core | Little-endian x86-16/32/64 core API and [native Decode assembler](commands.md#decode-assembler) | Full HIEW grammar |
| ARM and Thumb textual assembly | hiewbie-core | [The text that Decode shows](arm-text-assembly.md) in both byte orders, limited by the selected architecture version, with IT blocks and native patch review | Instruction masks in Search |
| AArch64 textual assembly | hiewbie-core | [One checked little-endian A64 word](aarch64-text-assembly.md) with explicit scalar and extension forms and native patch review | Wider ISA coverage |
| x86 reference search | iced-x86 and hiewbie-core | Bounded branches, indirect slots, selected mapped operands and supported relocation records. Address literals and opt-in raw pointers are labeled candidates | General control-flow and runtime loader resolution |
| ARM and Thumb reference search | hiewbie-core | Bounded direct branches, PC-relative operands, and supported file-backed relocations in little-endian and BE32 streams. Automatic linked ELF BE8 uses little-endian instructions. Aligned Thumb scans use bounded IT context | Arbitrary computed targets and unknown loader state |
| AArch64 reference search | hiewbie-core | Bounded direct branches, PC-relative operands, and supported file-backed relocations with little-endian instructions in either image data order | Runtime registers and authenticated branch targets |
| PE structures | hiewbie-core | Headers, load mappings, directory inventory with checked GlobalPtr positions, resource trees, base relocation blocks, debug records with CodeView references, certificate headers, TLS metadata, AMD64/AArch64 runtime functions, and the Load Configuration prefix with SafeSEH/CFG tables | Other exception layouts, unwind operations and language-specific data, later configuration fields and unparsed payloads; no relocation application or signing |
| ELF structures | hiewbie-core | Extended numbering; bounded program/section and dynamic-tag records, REL/RELA scalar relocations and section-backed RELR; read-only decoded zlib/zstd/GNU sections with raw provenance ([scope](elf-structures.md)) | Recompression and unqualified relocation encodings |
| Mach-O structures | hiewbie-core | Load-command records/status, sections, old thread entries, high-VM mappings, section relocations, raw dyld descriptors, selected fat slices, and exact records for supported classic, threaded, chained, firmware, shared-cache, and kernel-cache fixups | Runtime destinations and unknown optional pointer or command types remain unavailable |
| NetWare structures | hiewbie-core and native | Version 4 x86 NLM/LAN/DSK headers, procedure targets, autoload dependencies, symbols, and fixup records. Bounded auxiliary headers and SHARELIB code, data, procedures, and loader tables. Native summary, flags, library list, and revision-bound fixed or present optional numeric field edits. Host code references include unchanged near branches and checked code-base fixups. Host data and SHARELIB support checked local fixup queries by file offset. The observed packed version-4 marker remains an explicit opaque raw container. | Additional packed and vendor payload layouts remain open. External references stay unresolved. |
| DOS MZ structures | hiewbie-core and native | Declared load and overlay ranges, contiguous overlay headers, initial registers, bounded relocation records, load-relative addressing, and revision-bound numeric field edits for the selected root or overlay header | Relocation application and runtime segments remain outside the mapping |
| DOS COM interpretation | hiewbie-core | [Explicit x86-16 program mapping](format-records.md#headerless-dos-com) at offset 0100h, checked entry, region, short and near branch navigation, and branch reference scans | Segment registers and unbacked PSP and stack bytes are unavailable |
| LE/LX structures | hiewbie-core | Separate checked [object and page mappings](format-records.md#linear-executables-le-and-lx), entry bundles, names, imports, resources, read-only fixup records, read-only iterated LE pages and EXEPACK:1, EXEPACK:2, and OS/4 SixPack LX pages with checked chain links, checked cross-page read-only ranges, and native summary, Flags, object table, import modules, filtered exports, and checked DOS stub panel | Source-undefined LE kinds 4 and 5 and reserved LX kind 4 remain distinct raw descriptors; remaining original dialogs stay open |
| NE structures | hiewbie-core | Header fields, segment records, entry, and x86-16 near branches. Conventional Win16 and OS/2 entry bundles, export names, module references, resources, segment fixups, and named or ordinal import references. Bounded read-only expansion of iterated segments with raw provenance and checked logical fixup sites. Compact LINK 1-4 headers keep checked flags and independent loader records with a 512-byte-sector fallback. Win16 ASCII A0 self-loader records show six exact slots and checked local procedure targets. Six Win16 OS fixup subtypes retain exact source records. Native header controls include F2 Flags, F6 SegTbl, F7 ModRef, F8 OldHdr, F9 Export, and F10 SelfLd with chained callback navigation | Other header and OS fixup variants and private loader algorithms remain open |
| TE/TE64 structures | hiewbie-core | Common header, machine width, stripped-header mapping, section/entry and relocation/debug records | Unknown types remain raw; no PE reconstruction, PDB loading or relocation application |
| COFF objects | hiewbie-core | Header, section table, relocation ranges and symbols of relocatable objects, also in the `/bigobj` form. Branches of x86, ARM and ARM64 follow their relocations | At most 4,095 sections are listed. Other operands keep the stored values, and members of `.lib` archives are unavailable |
| PE symbols | hiewbie-core | Ordinary and delay PE imports, exports, bound DLL and forwarder descriptors, checked raw records for malformed ordinary DLL descriptors, and embedded COFF symbols with documented auxiliary layouts and checked raw spans for incomplete groups | Runtime bindings, external PDB loading, and interpretation of unknown COFF auxiliary layouts |
| ELF symbols | hiewbie-core | Section-backed and sectionless dynamic symbols with versions, qualified slots, and source records for conflicting slot claims | Runtime bindings and unsupported relocation families |
| Mach-O symbols | hiewbie-core | Nlist, export tries, classic dyld streams, legacy ARM64e threaded binding, indirect symbols, and supported chained fixups including 32-bit firmware and four-byte-stride ARM64e layouts, with bounded zlib name inspection and checked shared-cache and kernel-cache slots. Firmware sections support file and virtual offsets | Cache destinations require external bases. Unknown pointer or name encodings remain raw. The pinned Apple loader rejects the zlib marker |
| Portable extensions | hiewbie-core, hiewbie-plugin and the native/browser catalogs | Single binary `.hxe` files embed schema 4 metadata for built-in operations, key maps and [WebAssembly plugins](adr/0008-wasm-plugin-runtime.md), with consent for protected effects | Section addresses, names from a module, richer views, network and other host services in #82; see [extension coverage](extension-coverage.md) |
| Original Windows HEM binaries | hiewbie-hem, hiewbie-hem-host | Windows x64 and ARM64 | F11 lists the `Hem` folder next to `hiewbie.exe` and runs a module after a grant for its SHA-256. `--run-hem` runs one without a terminal. Both archives carry the 32-bit helper. The [ARM64 package replay](adr/0012-windows-hem-helper.md#packaged-windows-arm64-replay) checks the generated fixture, XorBlock 1.00 and PeEntryPointHere 1.05 through F11 and the CLI. |
| Raw devices | Native Linux, macOS, Windows, and FreeBSD adapters | Explicit read-only inspection and reviewed, same-length in-place writes on supported devices | Access depends on the platform and device class. FreeBSD write access is advisory and limited to DISK, MD, and PART providers. [Device workflow](commands.md#native-devices) · [Storage contract](architecture.md#4-persistence-and-editing) |

[PE/COFF and ELF loader inspection evidence](evidence/pe-elf-loader-acceptance.md)
records checked navigation, backing bytes, and replay coverage.
The [Code, assembly, patch, and instruction-search acceptance](evidence/code-assembly-search-acceptance.md)
records the finite #210 boundary across native, headless, browser, PTY, and
ConPTY adapters. The separate missing-work column above remains authoritative
for wider grammar and ISA coverage.

The authoritative per-build entries are the report; this table explains their
separation. Backend names/versions are checked against the actual decoder API.
Generated decoder fixtures cover little-endian cases, ARM/Thumb BE32 and linked
ELF32 BE8, and explicit big-endian rejection for x86 and A64. An unknown machine can still retain parsed
headers and raw bytes. Unavailable optional decoding does not disable raw
overwrite, undo or the existing image reader.

`format.macho.executable`, `format.macho.object` and `format.macho.core` distinguish
entry navigation, link-time section/relocation inspection and core segment/state
inspection. They remain Limited; recognizing `MH_CORE` does not establish process
restoration, and object metadata does not establish linking. `format.te` likewise
describes the implemented firmware metadata scope independently of an instruction
decoder. See [format records](format-records.md) for exact source/target semantics,
supported entry layouts and the remaining format-specific limits.

The [target manifest](../build/targets.json) and
[build contract](build-and-release.md) record host triples and evidence separately.
A RISC-V Linux host does not provide inspected RISC-V decoding. A WASM core build
does not provide WebAssembly module inspection. The complete required host
matrix remains unchanged.

## Registration contract for future extensions

`Registry` is a bounded collection of host-supplied descriptors, not an extension
loader. A host first validates and loads an implementation, then registers only
the operations it can dispatch. A registry is independent of `current()`;
registration never alters the built-in catalog or an open document.

The contract is deliberately small:

1. One stable ID names one operation. Decode, assembly, references, symbols and
   format support are registered independently. New extension-owned IDs should
   include a provider prefix after the category.
2. A maximum of 128 entries bounds storage. IDs are at most 96 ASCII bytes;
   metadata fields are at most 512 bytes and reject control characters.
   Each detail list has at most 16 items. Descriptors borrow backend-owned
   metadata rather than accepting executable bytes or filesystem paths.
3. Duplicate IDs are rejected. Failed registration preserves every prior entry.
   Registry output is ordered by ID, independent of loading order.
4. Usable entries require a backend name/version and evidence. Limited and
   unavailable entries require an explicit limitation. An unavailable entry
   cannot advertise implemented modes or byte orders.
5. Unknown IDs and known unavailable implementations produce different lookup
   errors. Neither authorizes an implicit substitute, network service or host
   architecture fallback.
6. A descriptor is serializable for reporting, but it is not deserializable as
   a trusted registration request. Text in a third-party manifest is not proof
   of a loaded implementation or a grant of file/device access.

[#82](https://github.com/stokaro/hiewbie/issues/82) tracks the portable API,
version negotiation, command dispatch, resource enforcement, and security
boundaries beyond the initial manifests. The live extension catalog has a
separate discovery and invocation contract under
[#83](https://github.com/stokaro/hiewbie/issues/83).

## Evaluated extension decisions

Evaluation date: 2026-11-28. These are finite tracked extensions under ISA-005
through ISA-008 and FMT-010. **All rows below are deferred for production
implementation.** None is promoted to a mandatory delivery gate or counted as
usable by the compiled catalog.

The existing mandatory x86/ARM/AArch64 work and DOS MZ, NE, LE/LX, TE/TE64 and
NetWare stories remain unchanged. Closing this roadmap does not complete
[#66](https://github.com/stokaro/hiewbie/issues/66) through
[#70](https://github.com/stokaro/hiewbie/issues/70).

### Named ISA rows

| Inspected ISA and use case | Decoder evaluation | Text assembler evaluation | Mode/byte-order boundary to qualify | References / branch analysis | Symbols | Format-machine integration |
| --- | --- | --- | --- | --- | --- | --- |
| MIPS32: legacy router/embedded firmware | Decoded by the optional [`mips` plugin](../plugins/mips/README.md): MIPS I and II, MIPS32 up to Release 6, MIPS16e and microMIPS, original Rust (#965) | LLVM 20.1.8 has MIPS32 BE/LE target registrations [L-MIPS]; asm-rs 0.2.0 has no MIPS feature [A] | Separate classic MIPS32, revision and microMIPS; qualify BE/LE independently | Direct jumps and branches of the plugin are targets of the reference search, and delay slots are marked; no register tracking | The MIPS16 and microMIPS marks of `st_other` select the instruction mode; other MIPS ABI symbol data is unqualified | The plugin claims ELF machines 8 and 10 and seven PE machines; the ELF flags select its profile |
| MIPS64: older 64-bit appliances and Unix binaries | Decoded by the optional [`mips` plugin](../plugins/mips/README.md): MIPS III to V and MIPS64 up to Release 6 (#965) | LLVM's MIPS64 BE/LE registrations are candidates [L-MIPS] | 64-bit registers/addresses must not inherit MIPS32 assumptions; BE/LE and revision are separate | As for MIPS32 | MIPS64 ABI symbol handling is unqualified | ELF64 uses the same claims; the class and the n32 flag separate the register names |
| PowerPC32: older Mac and embedded firmware | Decoded by the optional [`ppc` plugin](../plugins/ppc/README.md): 601 to 750 and G4 with AltiVec, original Rust (#966). Book E, SPE and VLE are not | LLVM registers PPC32 and PPC32LE [L-PPC]; asm-rs has no PPC feature [A] | Qualify 32-bit BE first; LE, BookE and SPE are separate decisions | Direct and conditional branches of the plugin are targets of the reference search; no register tracking | PPC relocation interpretation is unqualified | ELF, PE and Mach-O files of PowerPC select the plugin and its profile |
| PowerPC64: server and appliance binaries | Decoded by the optional [`ppc` plugin](../plugins/ppc/README.md): 970 and Power ISA 2.07, 3.0 and 3.1 with prefixed instructions (#966) | LLVM registers PPC64 and PPC64LE [L-PPC] | BE/LE, instruction families and ABI version must be explicit | As for PowerPC32 | Function descriptors of ELFv1 are data, and the symbol details name the local entry points of ELFv2; relocations are unqualified | ELF64 and Mach-O files of PowerPC64 select the plugin and its profile |
| RISC-V32: embedded firmware | Decoded by the optional [`riscv` plugin](../plugins/riscv/README.md): RV32GC, original Rust (#967) | asm-rs has a RISC-V feature; LLVM registers a separate RISCV32 target [A, L-RV] | Start with a finite RV32I subset; C/F/D/V and privilege revisions need separate capability rows | No RISC-V reference model; AUIPC pairs and compressed instruction boundaries need independent work | RISC-V symbol relocations and ABI interpretation are unqualified | ELF class, ISA flags and machine mapping are not established by host RISC-V builds |
| RISC-V64: newer Linux/firmware binaries | Decoded by the optional [`riscv` plugin](../plugins/riscv/README.md): RV64GC (#967) | asm-rs and LLVM are candidates, not selected production implementations [A, L-RV] | RV64I and RV32-invalid instructions must be tested separately; no unqualified extension list | No qualified RV64 references or relaxation analysis | No ABI-aware RISC-V64 symbol resolution is qualified | ELF64 mapping and relocation semantics require their own tests |

These are source-level candidate evaluations. Upstream mode names do not prove
hiewbie adapter semantics. Decoding of DEC Alpha, eBPF, EFI Byte Code,
IA-64, LoongArch, MIPS, MSP430, PowerPC, RISC-V, S/390, SPARC, SuperH, Xtensa, the SM83, the 65C816, the SPC700, the ARM7TDMI of the Game Boy Advance, AVR, the HuC6280, the PDP-11 and K1801, the 68000, 6502, Z80, 8080 and 8051 families, the Microchip PIC, the RCA 1802, the TMS9900, the 6809 and 6309, and CHIP-8 is delivered as plugins of
[ADR 0015](adr/0015-extension-contribution-points.md), which need no backend in
the executable. No other candidate from this table is accepted for delivery. Reconsideration
requires an implementation issue with a bounded ISA family list, licensing and
target plan before the status can become Planned for delivery.

### Smallest validating experiments before selection

Each experiment must use generated bytes and an independent known-answer oracle.
It must run in a standalone crate/tool, leave the production manifest unchanged,
and record the exact backend revision. Syntax/encoding failures must return no
patch bytes. A positive single instruction is not a full ISA claim.

| Row | Smallest decision experiment | Failure/boundary case required for the decision |
| --- | --- | --- |
| MIPS32 | Decode one immediate arithmetic instruction and a direct branch in both byte orders; assemble the equivalent bounded text at two PCs using LLVM MC | Truncated word; unsupported microMIPS/revision selection; branch delay semantics and out-of-range destination |
| MIPS64 | Decode/assemble one 64-bit-only arithmetic instruction plus a branch near a 32-bit address boundary | Reject the 64-bit instruction in a 32-bit profile; preserve 64-bit target arithmetic without wrapping file offsets |
| PowerPC32 | Decode/assemble `addi`, a conditional branch and `blr` in the selected 32-bit profile | Truncation; conditional/link metadata; unresolved indirect target; no fabricated host-endian default |
| PowerPC64 | Add a 64-bit load and branch in BE and LE at two PCs | 32-bit profile rejection where defined; ELF function-descriptor target must remain distinguishable from code |
| RISC-V32 | Decode/assemble integer immediate, direct branch and compressed NOP with C enabled/disabled | Reject a 64-bit-only load; distinguish 2/4-byte and truncated lengths; unresolved relocations cannot become raw patch bytes |
| RISC-V64 | Decode/assemble a 64-bit load, JAL and AUIPC pair at two PCs | RV32 mismatch, range/alignment failure and unsupported extension; no claim that AUIPC alone resolves a destination |
| ARM A32 text | Normalize one HIEW-style immediate and branch through the in-tree grammar; compare asm-rs and LLVM results | Revision mismatch, actual-PC branch bias, unresolved symbol and out-of-range branch; no document mutation |
| Thumb text | Compare one 16-bit and one 32-bit instruction plus a branch through the same bounded grammar | Explicit width/range, alignment, IT-state dependence and mode exchange; reject unsupported byte-order policy |

Before selecting a native C/C++ backend, link and run the smallest relevant
probe on native macOS/Windows/Linux x64 and ARM64, check the remaining required
cross targets, and demonstrate a WASM route or record a concrete alternative.
Cross compilation is not runtime evidence. A future browser candidate needs
browser execution evidence, not just a successful native probe.

### Additional finite candidates

| Candidate and use case | Evaluation and explicit decision | Smallest future experiment |
| --- | --- | --- |
| DEC Alpha: Windows NT, Linux and BSD binaries | Decoded by the optional [`alpha` plugin](../plugins/alpha/README.md): the 21064 to the 21264A with BWX, MVI, FIX and CIX, original Rust (#972). The instructions of PALcode show their number | Relocations and text assembly are separate decisions |
| EFI Byte Code: UEFI drivers in option ROMs, PE and TE images | Decoded by the optional [`ebc` plugin](../plugins/ebc/README.md): all instructions of the virtual machine 1.0, original Rust (#974). Nothing runs in a virtual machine | Relocations and text assembly are separate decisions |
| eBPF: kernel and XDP programs in BPF object files | Decoded by the optional [`ebpf` plugin](../plugins/ebpf/README.md): versions 1 to 4 of the instruction set, original Rust (#971). Classic BPF is not decoded, and nothing runs in a kernel | Relocations and text assembly are separate decisions |
| IA-64: Windows, Linux and HP-UX binaries for Itanium | Decoded by the optional [`ia64` plugin](../plugins/ia64/README.md): all instructions of the architecture with a row for each slot and a bracket around each bundle, original Rust (#914, #1250) | Relocations and text assembly are separate decisions |
| LoongArch: Linux binaries and UEFI firmware of Loongson machines | Decoded by the optional [`loongarch` plugin](../plugins/loongarch/README.md): LA64 and LA32 with the integer, floating-point and privileged instructions, original Rust (#968). LSX, LASX, LBT and LVZ are not | Relocations and text assembly are separate decisions |
| S/390: Linux binaries of IBM mainframes | Decoded by the optional [`s390` plugin](../plugins/s390/README.md): ESA/390 and z/Architecture from the z900 to the z17, original Rust (#970) | Relocations and text assembly are separate decisions |
| SPARC: Solaris and older Unix binaries, NeXTSTEP and LEON firmware | Decoded by the optional [`sparc` plugin](../plugins/sparc/README.md): V8, V8+ and V9, original Rust (#969). VIS and the later processor extensions are not | Relocations and text assembly are separate decisions |
| SuperH: Windows CE devices, Dreamcast and Saturn software, firmware | Decoded by the optional [`superh` plugin](../plugins/superh/README.md): SH-1 to SH-4A, SH-2A and the SH-DSP and SH3-DSP, original Rust (#973). SH-5 files show raw bytes | The extensions of the SH4AL-DSP, relocations and text assembly are separate decisions |
| Motorola 68000 family: Amiga, Atari ST, Sega Mega Drive and Genesis, Neo Geo, classic Macintosh and arcade software | Decoded by the optional [`m68k` plugin](../plugins/m68k/README.md): the instructions of the 68000 and 68008, 68010, 68020 and 68030 with the 68881 and 68882 FPU and the MMU, 68040 and CPU32, and ColdFire ISA_A, ISA_A+, ISA_B and ISA_C with the MAC or the EMAC and the FPU, in Motorola syntax, with a profile for each, original Rust (#985, #1350). ELF and Mach-O files select it; raw images need a base address from the user | Text assembly and the containers of these machines, such as Amiga hunk files, Atari ST `.PRG`, Mega Drive headers and Mac resource forks, are separate decisions |
| 6502 and 65C02: Apple II, Commodore 64, Atari, BBC Micro and arcade software | Decoded by the optional [`mos6502` plugin](../plugins/mos6502/README.md): the documented NMOS opcodes, the stable undocumented ones, the common 65C02, the R65C02 and the W65C02S, original Rust (#977). Raw images need a base address from the user | Text assembly and the containers of these machines are separate decisions |
| HuC6280: PC Engine and TurboGrafx-16 software | Decoded by the optional [`huc6280` plugin](../plugins/huc6280/README.md): all documented opcodes, with the source and the destination of a block transfer as data targets, and a 65C02 profile, original Rust (#979). Raw images need a base address from the user | The `MPR` banks of a HuCard, HuCard and CD-ROM formats and text assembly are separate decisions |
| Z80, 8080 and 8085: ZX Spectrum, MSX, CP/M, Altair 8800 and Radio-86RK software | Decoded by the optional [`z80` plugin](../plugins/z80/README.md): all documented instructions in the syntax of Zilog and of Intel, the undocumented ones in profiles of their own, original Rust (#873, #982). Raw images need a base address from the user | Text assembly and the containers of these machines are separate decisions |
| Microchip PIC10, PIC12, PIC16 and PIC18: firmware of hobby and commercial devices | Decoded by the optional [`pic` plugin](../plugins/pic/README.md): the baseline, mid-range, enhanced mid-range and PIC18 instruction sets, with the extended set as a profile, original Rust (#990). Code shows word addresses. Raw images need a base address from the user | Text assembly, Intel HEX input, configuration words and the names of the registers of each device are separate decisions |
| Intel 8051 (MCS-51): keyboard, USB and card reader controllers and embedded boards | Decoded by the optional [`mcs51` plugin](../plugins/mcs51/README.md): all instructions of the 8051 and 8052 in the syntax of Intel with the names of their registers and bits, original Rust (#983). Raw images need a base address from the user | Text assembly, Intel HEX input, code banking and the registers of derivatives are separate decisions |
| CHIP-8, SUPER-CHIP and XO-CHIP: games of the COSMAC VIP and the HP 48, and new ones for Octo | Decoded by the optional [`chip8` plugin](../plugins/chip8/README.md): all instructions of the three dialects with the mnemonics of Cowgod, original Rust (#984). Raw images need a base address from the user, usually `200` | Text assembly and the source language of Octo are separate decisions |
| RCA COSMAC 1802: COSMAC ELF, RCA Studio II, Comx-35 and hobby computers | Decoded by the optional [`cosmac` plugin](../plugins/cosmac/README.md): all instructions of the CDP1802, and those behind `68h` of the CDP1804, CDP1805 and CDP1806 in a profile, original Rust (#988). Raw images need a base address from the user | Text assembly, cassette and cartridge formats are separate decisions |
| TMS9900: TI-99/4A and Geneve 9640 software | Decoded by the optional [`tms9900` plugin](../plugins/tms9900/README.md): all instructions of the TMS9900, and those that the TMS9995 adds in a profile, in the syntax of Texas Instruments, original Rust (#987). Raw images need a base address from the user | Text assembly, GPL code of a GROM and disk files are separate decisions |
| Motorola 6809 and Hitachi 6309: TRS-80 Color Computer, Dragon, Vectrex, arcade boards and OS-9 | Decoded by the optional [`m6809` plugin](../plugins/m6809/README.md): all documented instructions and indexed modes of both, with a profile for each, original Rust (#980). Raw images need a base address from the user | Text assembly, cassette files, OS-9 modules and Vectrex headers are separate decisions |
| AVR: firmware of Arduino boards and other 8-bit microcontrollers | Decoded and assembled one instruction at a time by the optional [`avr` plugin](../plugins/avr/README.md): the classic AVR instructions, with the ATmega328P as the default, in raw Flash images and ELF files, original Rust (#836). The vector table and map are those of the ATmega328P, of a raw image. Nothing runs on a simulator | The vector table on F8, the vector map on Shift+F8 and F5 Entry for ELF files (avr-gcc writes the entry 0, which reads as no entry; go to `.0` instead) are missing. AVRrc encodings, Intel HEX, symbols and assembly of whole sources are separate decisions |
| 65C816 and SPC700: Super Nintendo and Apple IIGS software | Decoded by the optional [`w65816` plugin](../plugins/w65816/README.md): all 256 opcodes of each, original Rust (#978). A profile has the widths of the flags M and X, and `REP` and `SEP` change them in a straight run of code. Raw images need a base address from the user | Cartridge headers and the mappings LoROM and HiROM, `.spc` and OMF files and text assembly are separate decisions |
| PDP-11 and K1801: BK-0010, DVK, UKNC and software of RT-11 and UNIX | Decoded by the optional [`pdp11` plugin](../plugins/pdp11/README.md): the instructions of the DEC processors with EIS, FIS and FP11, and the K1801VM1 and VM2, in MACRO-11 syntax with octal or hexadecimal numbers, original Rust (#986). CIS, `MED` and `XFC` of the 11/60 and the FP11 maintenance instructions show as `#UNK`. Raw images need a base address from the user | Text assembly, a.out files, the loader format of DEC and tape images are separate decisions |
| MSP430 and MSP430X: LaunchPad boards, sensors and low-power devices | Decoded by the optional [`msp430` plugin](../plugins/msp430/README.md): the instructions of the CPU and of the CPUX with its extension words, in the syntax of TI, original Rust (#991). ELF files choose it; raw images need a base address from the user | Text assembly, TI-TXT and Intel HEX input and the relocations of object files are not part of it |
| Microcode: control words of a fixed size | Decoded in Code and listed by the optional [`microcode` plugin](../plugins/microcode/README.md) from a profile that the user chooses, original Rust (#742, #745). Profiles exist for the Intel 8086 and an invented machine | Words that share a byte, vendor update files and assembly are not planned |
| SM83: Game Boy and Game Boy Color cartridges | Decoded by the optional [`gameboy` plugin](../plugins/gameboy/README.md): all documented opcodes, with the banks of MBC1, MBC2, MBC3 and MBC5 and the cartridge header, original Rust (#981) | Text assembly, sound files, Super Game Boy packets and save files are outside its scope |
| ARM7TDMI: Game Boy Advance cartridges and multiboot images | Decoded by the optional [`gba` plugin](../plugins/gba/README.md): A32 and Thumb of ARMv4T, with the cartridge header, the ROM mirrors and the multiboot address, original Rust (#992) | Text assembly, save types, BIOS calls and Nintendo DS files are outside its scope |
| Xtensa: firmware of ESP8266 and ESP32 boards | Decoded by the optional [`xtensa` plugin](../plugins/xtensa/README.md): the LX106, the LX6 and the LX7 as Espressif configured them, with the vector instructions of the ESP32-S3, original Rust (#989). ESP application images give the addresses and the entry point, and their header tells the chip | Text assembly, partition tables, images that start with EAh and the relocations of object files are not part of it |
| WebAssembly module inspection for browser artifacts | Deferred. A bounded module/container reader would be separate from a WASM host build and from an opcode backend | Generated module with one function, bounded LEB128 sizes, unknown section and malformed/truncated section; preserve exact byte offsets |
| ar archive-member inspection for static libraries | Deferred. Start with ordinary archive members; thin-archive external paths require a separate policy | Generated two-member archive, odd-byte padding, long-name table and malformed size; never follow external member paths implicitly |

The [RISC-V, eBPF, MIPS and PowerPC catalog examples](cpu-encodings.md#candidate-profiles-without-a-decoder)
cover profile matching, instruction boundaries and negative cases in tests.
All four families still report `unavailable`. These examples leave decoder
selection, assembly and frontend qualification open.

For the two format candidates, the prospective implementation is an original
MIT-licensed bounded reader in portable Rust. No third-party parser source,
crate or license is selected for reuse. Each reader would need the full native
host matrix and WASM compilation/runtime qualification before selection for
delivery; neither requires executing the inspected module or archive member.
The primary format references are the [WebAssembly binary specification][WASM],
FreeBSD's [BSD and SVR4/GNU archive-format description][AR], and GNU binutils'
[thin-archive behavior][AR-THIN]. The ar variants must be identified explicitly;
the format description does not establish a single universal archive standard.

This is the full evaluated optional list for this story. Other architectures
and formats require a new finite decision; the extension API is not a promise
to support every upstream architecture.

## Candidate license and target constraints

| Candidate | Exact source reviewed | License and integration constraint | Decision |
| --- | --- | --- | --- |
| Capstone 5.0.6 | [`accf4df62f1fba6f92cae692985d27063552601c`][C] | Root license has BSD 3-clause redistribution conditions [C-LICENSE]. Native C code and architecture feature switches require explicit builds; the supplied MSVC instructions describe Win32/Win64 and do not establish ARM64 or WASM coverage [C-WIN]. Inspect selected source-file notices and wrapper terms before any redistribution | Source-reviewed decoder candidate only; not linked or distributed |
| LLVM 20.1.8 | [`87f0227cb60147a26a1eeb4fb06e3b505e9c7261`][L-LICENSE] | Apache-2.0 with LLVM exceptions; identified third-party portions have separate terms. Target registration is not proof of a bounded HIEW text adapter. Object/relocation handling, native C++ build footprint and a browser route remain separate requirements | Independent assembler/oracle candidate; no production dependency added |
| asm-rs 0.2.0 | [`8dfe5d86db18d3d861b53e6db1be0816a177715a`][A] | MIT OR Apache-2.0 as reviewed in ADR 0006; pure Rust, optional ARM/RISC-V features, no native engine. Its parser/macros/directives must be bounded behind the chosen HIEW grammar. ARM/Thumb/RISC-V are not enabled by the existing AArch64 experiment | Optional modes deferred; existing x86/AArch64 research decision is unchanged |

The asm-rs repository now resolves as `hupe1980/asm-kit`; the reviewed source
commit and crate version remain explicit. No candidate source or binary is
copied by this capability work. Existing dependency notices remain applicable
to the production decoders and shared serialization crates.

The already accepted x86 and AArch64 research paths have runnable encodings,
PC-relative checks and a WASM probe in
[ADR 0006](adr/0006-text-assembler-selection.md) and
[experiments/assembler](../experiments/assembler/README.md).
Their production implementation issues are
[#76](https://github.com/stokaro/hiewbie/issues/76),
[#77](https://github.com/stokaro/hiewbie/issues/77) and
[#78](https://github.com/stokaro/hiewbie/issues/78).
The report exposes the compiled x86 and AArch64 assembly subsets. The native
[Decode assembler](commands.md#decode-assembler) uses their shared patch API.

## Extension capabilities

Four extension tracks are reported and delivered separately: hiewbie's own
WebAssembly plugins, the native Windows HEM helper, a portable runtime for
original HEM modules, and a source-compatible API for rebuilding them.

`extensions.portable` reports limited support in the shared editor. Every
extension is one `.hxe` Core Wasm file with schema 4 metadata in its
`hiewbie.manifest` custom section. Data-only kinds select bounded operations or
key maps. Plugin artifacts run WebAssembly with plugin ABI 1 or 2 and a
host-computed whole-artifact SHA-256 identity. It analyzes the document, shows findings, marks and
its own view, opens matching formats from F8, can read names and image sections,
keep private data, derive output, use services of other modules, ask for values,
and propose edits or resizes that need consent. The same schema adds
namespaced commands to the Advanced commands index, and plugin ABI 2 adds
resident views that update with the editor
([ADR 0013](adr/0013-integrated-plugin-workflows.md)). F11 or Ctrl+N in the
native editor and Hem in the browser open the catalog, and `--run-extension`
runs one module without a terminal. The report keeps the real limits: each run
has bounded memory, fuel and time, marks are never saved, and the browser runs
no other programs. A test checks that the entry names the single-file format
and both plugin ABIs that the editor accepts.
[Manifest format and limits](commands.md#portable-extensions)

`extensions.hem` describes original HEM DLLs. The shared core starts with an
unavailable entry; each native frontend replaces it with the backend that it
can actually start. The Windows build uses its native helper: F11 runs a module
from the `Hem` folder next to `hiewbie.exe`, and
[`--run-hem`](commands.md#original-hem-modules) runs one without a
terminal, both through the 32-bit helper that the x64 and ARM64 archives carry
([ADR 0012](adr/0012-windows-hem-helper.md)). The Windows entry tells four
things apart. Compiled support is the entry itself. The helper's presence sets
its status: `limited` when `hiewbie-hem-host.exe` is next to `hiewbie.exe` (or
`HIEWBIE_HEM_HOST` names one), `unavailable` with the reason otherwise.
Execution needs a grant for each module's SHA-256, and the native code then
runs with the user's rights outside any sandbox. Coverage distinguishes
the [packaged ARM64 replay](adr/0012-windows-hem-helper.md#packaged-windows-arm64-replay)
from the [interactive Windows desktop](evidence/hem/windows-qualification/README.md).
Only the named workflows on the recorded hosts are verified. The macOS, GNU/Linux,
and FreeBSD packages carry a same-target `hiewbie-hem-portable-host` next to
the editor. Its presence likewise changes the entry to `limited`. Its
qualification registry lists
[70 profiles covering 37 artifacts](evidence/hem/portable-qualified-traces.json).
They cover PeEntryPointHere
1.05, XorBlock 1.00, SubBlock 1.00, AddBlock 1.00, FileWalker 1.12,
mbytes2csrc 1.00, CheckSumAdjust 1.33, LibView 1.01, ElTorito 1.00, 19 dosprog
modules including BASE64, Kiewtai 0.5, the SDK Sample1
1.20/Sample2 1.01 pair, Merces CopyAs 2.00 and Hashes 2.00, the SVD CopyAs,
Hashes, and Keyhelp releases, and Taviso hiewkey. The [qualification record](evidence/hem/portable-qualified-traces.json)
binds each artifact to a SHA-256, reached calls, and a resource profile. F11 and
`--run-hem` offer other validated PE32 x86 HEM images as **Best effort**,
with no parity or support claim. Qualification status never
widens or narrows the generic checked gateway, safe Win32 shim union, resource
limits, or host-authority denials. All 34 included public-corpus variants pass end to end
in the [macOS arm64](evidence/hem/corpus-results/macos-arm64.json) run and the
[x86-64 Rosetta 2](evidence/hem/corpus-results/macos-x86_64.json) run on Apple
silicon. The GNU/Linux and
FreeBSD release guests qualify the package, helper architecture and typed child
protocol with an unqualified generated module; they do not qualify a public
module workflow. Those per-module rows remain untested. The browser
keeps the unavailable entry when built without `--legacy-hem`. An opt-in
archive built with `scripts/build_web.py --legacy-hem` includes a separate
portable worker. Its packaged Chrome replay runs exact PeEntryPointHere 1.05
and XorBlock 1.00 artifacts against generated inputs, confirms reviewed
Undo/Redo edits, and verifies that the source files remain unchanged. This is
browser evidence for those two scenarios, not a release qualification. Other
validated modules can be attempted as best effort under the same restricted
policy, with no parity claim. Native settings can
raise or lower the portable child's per-file, aggregate, module-count, and
guest-memory budgets within the documented engine ranges. F11 and `--run-hem`
use one immutable policy; exact artifact overrides do not change admission.
CI separately replays each exact qualified artifact and compares deterministic
HEM/Win32 traces whenever the interpreter pin changes. A new safe call is
evidence drift to review, not a runtime denial for users.
The native Windows helper does not use those interpreter limits.

| Direction | Intended outcome and current boundary |
| --- | --- |
| Windows HEM binary compatibility | Windows x64 and ARM64 builds run the generated fixture through F11 and `--run-hem` with a 32-bit helper ([ADR 0012](adr/0012-windows-hem-helper.md)). [#572](https://github.com/stokaro/hiewbie/issues/572) verified the original XorBlock and PeEntryPointHere modules on Windows ARM64. [#574](https://github.com/stokaro/hiewbie/issues/574) verified [EntropyAnalyzer](evidence/hem/windows-qualification/entropy-analyzer/README.md) and [PInvoker](evidence/hem/windows-qualification/pinvoke-viewer/README.md) on an interactive x64 desktop. |
| Portable HEM runtime | Run original PE32 x86 modules on other hosts and in the browser through a restricted interpreter ([ADR 0011](adr/0011-portable-hem-runtime.md)). The macOS, GNU/Linux, and FreeBSD packages ship a same-target child host and integrate it with F11 and `--run-hem`. One identity-independent bounded policy admits validated images; 37 exact artifacts have separate qualification evidence across 70 scenarios. F11 and headless execution label other validated artifacts as best effort. All 31 included public-corpus variants pass end to end on macOS arm64 and with x86-64 binaries under Rosetta 2 on Apple silicon; SECTOR is excluded and Intel Mac hardware remains untested. GNU/Linux and FreeBSD package rows currently qualify only child startup and the typed protocol. [#516](https://github.com/stokaro/hiewbie/issues/516) delivered the restricted runtime and packaging boundary; [#517](https://github.com/stokaro/hiewbie/issues/517) owns the remaining browser and frontend qualification. |
| HEM source/API compatibility | A module can be built from source for the system of the editor with a [header that follows HEM SDK 0.54](../crates/hiewbie-native-plugin/include/hem.h). F11 and `--run-hem` run it in a process of the editor with the user's rights. The unchanged source of XorBlock 1.00 builds and changes the same bytes. Hem2Hem is not available, and a module that calls Windows itself needs [changes](../examples/hem-modules/README.md#change-the-source-of-a-module). |
| hiewbie's own cross-platform plugin system | Support new commands, analysis, views, and formats. Delivered in the native editor and the browser: schema 4 single-file HXE operations and key maps, WebAssembly plugins with formats, findings kept as names, private data and services, and commands with ABI 2 resident views. Remaining capability and platform rows are tracked by EXT-001, EXT-003 and EXT-004 in the [ledger](compatibility-status.md#ext). |

See the [extension decision and ABI matrix](adr/0007-extension-boundary.md)
and the [compatibility ledger](compatibility-status.md#ext).

## Automated evidence

- [Core capability tests](../crates/hiewbie-core/src/capabilities_tests.rs):
  unique/sorted bounded registration, absent/unavailable distinctions,
  actual decoder/backend/order checks, invalid descriptor/duplicate/capacity
  failures and raw editing of an image with an unsupported machine.
- [Machine-readable cases](../tests/fixtures/capabilities.json) and
  [CLI integration tests](../crates/hiewbie/tests/capabilities_cli.rs):
  schema 1, independent operation categories, unavailable research paths,
  text/JSON consistency, option errors and no terminal escapes.
- [Native writer test](../crates/hiewbie/src/capability_output.rs):
  I/O failure propagation including JSON BrokenPipe, and the portable
  extension entry naming exactly the manifest versions and plugin ABIs that the
  parser and runtime accept.
- [HEM entry test](../crates/hiewbie/tests/capabilities_cli.rs): on every native
  host the status follows the helper that F11 would start; the backend name and
  coverage distinguish the native Windows helper from the restricted portable
  child.
- Target build/runtime evidence remains in the target manifest and identified
  CI run. Packaged browser behavior is covered by its separate Chromium
  workflow. Optional ISAs and research assemblers require their own production
  implementation and evidence.

[C]: https://github.com/capstone-engine/capstone/blob/accf4df62f1fba6f92cae692985d27063552601c/include/capstone/capstone.h
[C-LICENSE]: https://github.com/capstone-engine/capstone/blob/accf4df62f1fba6f92cae692985d27063552601c/LICENSE.TXT
[C-WIN]: https://github.com/capstone-engine/capstone/blob/accf4df62f1fba6f92cae692985d27063552601c/COMPILE_MSVC.TXT
[A]: https://github.com/hupe1980/asm-kit/blob/8dfe5d86db18d3d861b53e6db1be0816a177715a/crates/asm-rs/Cargo.toml
[L-LICENSE]: https://github.com/llvm/llvm-project/blob/87f0227cb60147a26a1eeb4fb06e3b505e9c7261/llvm/LICENSE.TXT
[L-MIPS]: https://github.com/llvm/llvm-project/blob/87f0227cb60147a26a1eeb4fb06e3b505e9c7261/llvm/lib/Target/Mips/TargetInfo/MipsTargetInfo.cpp
[L-PPC]: https://github.com/llvm/llvm-project/blob/87f0227cb60147a26a1eeb4fb06e3b505e9c7261/llvm/lib/Target/PowerPC/TargetInfo/PowerPCTargetInfo.cpp
[L-RV]: https://github.com/llvm/llvm-project/blob/87f0227cb60147a26a1eeb4fb06e3b505e9c7261/llvm/lib/Target/RISCV/TargetInfo/RISCVTargetInfo.cpp
[L-ARM]: https://github.com/llvm/llvm-project/blob/87f0227cb60147a26a1eeb4fb06e3b505e9c7261/llvm/lib/Target/ARM/TargetInfo/ARMTargetInfo.cpp
[WASM]: https://webassembly.github.io/spec/core/binary/index.html
[AR]: https://github.com/freebsd/freebsd-src/blob/fa9896e082a1046ff4fbc75fcba4d18d1f2efc19/share/man/man5/ar.5
[AR-THIN]: https://sourceware.org/binutils/docs/binutils/ar.html
