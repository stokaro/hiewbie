# AArch64 Decode coverage

AArch64 is a first-class hiewbie extension. The same portable core serves Code
view and `--disassemble` independently of the host CPU. The primary decoder is
yaxpeax-arm 0.5.0, with in-tree decoding for the explicitly listed supplemental
forms. Arm's A64 guide describes the architecture's instruction and operand
conventions. For decoding and navigation, see its sections on
[registers and PC-relative operands](https://documentation-service.arm.com/static/6ac515b0f59e042617c7679c#page=13),
[load and store addressing](https://documentation-service.arm.com/static/6ac515b0f59e042617c7679c#page=33),
and [branch instructions](https://documentation-service.arm.com/static/6ac515b0f59e042617c7679c#page=43).
The sections below link the encoding references for each subset.
[Arm A64 Instruction Set Architecture Guide, version 1.4](https://support.arm.com/documentation/102374/0104?lang=en) ·
[Official PDF, issue 0104-01](https://documentation-service.arm.com/static/6ac515b0f59e042617c7679c) ·
[Coverage issue #73](https://github.com/stokaro/hiewbie/issues/73).

In the licensed HIEW 8.63 Windows x64 console, generated ELF64 and Mach-O
executables produced an unsupported-machine notice for `EM_AARCH64` and
`CPU_TYPE_ARM64`. A64 expected results use the linked Arm architecture
references and independently assembled LLVM vectors.

## Instruction and data byte order

A64 encodes fixed four-byte, little-endian instructions. Automatic
interpretation chooses that instruction order for raw A64, Mach-O, and both
ELF data orders. The executable retains its declared order for metadata and
data. The CLI prints the image data byte order separately when it differs
from the selected instruction order. An explicit big-endian instruction
override yields raw `Unsupported` rows. [Arm instruction endianness](https://support.arm.com/documentation/ddi0487/mb/-Part-B-The-AArch64-Application-Level-Architecture/-Chapter-B2-The-AArch64-Application-Level-Memory-Model/-B2-9-Endian-support/-B2-9-2-Instruction-endianness)

## Checked addresses

| Encoding | PC base and target | Code view |
| --- | --- | --- |
| B, BL, B.cond, BC.cond, CBZ/CBNZ, TBZ/TBNZ | Current instruction VA plus the signed byte displacement | Direct branch stays in Code |
| CB, CBB, and CBH with FEAT_CMPBR | Current instruction VA plus a signed nine-bit displacement scaled by four | Decode and F6 use the same direct branch target |
| ADR | Current instruction VA plus the signed byte displacement | A backed address opens Hex |
| ADRP | Page containing the instruction VA plus the signed page displacement. The architectural page is 4 KiB | A backed page start opens Hex |
| LDR and LDRSW literal, PRFM literal | Current instruction VA plus signed, scaled literal displacement | A backed address opens Hex |
| AUTIASPPC, AUTIBSPPC, RETAASPPC, RETABSPPC | Current instruction VA minus the unsigned signing-site displacement scaled by four | Display the modifier address. Returns require runtime state |

The result retains a checked virtual address for valid arithmetic, including
targets in zero-fill regions. A direct branch requires a four-byte-aligned
destination with all four bytes mapped contiguously and unambiguously to the
file. The same byte count applies to raw files. Data operand navigation opens
the backed target byte in Hex. A computed target outside the 64-bit domain is
rendered as `<address out of range>`. A complete source word crossing the top
of that domain keeps its four file bytes and supplies no target. Bytes whose
raw base and file offset have no representable virtual address remain visible
at their file offsets as data. Aligned and bytewise F6 scans check only source
spans within the raw address domain, including opt-in raw pointer candidates.
Returning from Hex restores the Code location. Re-decoding after edits uses
the logical bytes. Unaligned resynchronization within the address domain
remains available for inspection.
[Arm ISA overview](https://developer.arm.com/-/media/Files/pdf/graphics-and-multimedia/ARMv8_InstructionSetOverview.pdf) ·
[Arm instruction fetch alignment](https://developer.arm.com/-/media/Files/pdf/graphics-and-multimedia/ARMv8_Overview.pdf#page=26)

## ELF code and data boundaries

Automatic AArch64 ELF Decode uses local `$x` and `$d` mapping symbols,
including suffixed names, to keep instructions and embedded data in separate
ranges. It keeps A64 instruction bytes little-endian for either ELF data
order. Numbered branches require a complete instruction destination outside
marked data. A PC-relative data operand can still follow its checked file
offset in Hex.

Both F6 scan strides exclude marked data as an instruction source. A valid
relocation in that data remains a separate hit. Image, region, and selection
queries report the source profile and the mapping limits for their scope.
If mapping metadata is damaged, a scan uses verified instruction ranges and
backed relocations and reports incomplete coverage. Stripped images use
default instruction boundaries. An explicit Decode profile bypasses the
mapping annotations.
[AAELF64 mapping symbols](https://github.com/ARM-software/abi-aa/blob/2025Q1/aaelf64/aaelf64.rst#565-mapping-symbols).

## Versioned coverage

The corpus qualifies concrete forms and operand variations. Expanded
upstream feature tables, general references, loader-resolved addresses,
and architecture-revision filtering remain separate work. The mandatory
Armv8.0-A baseline is frozen by the class inventory below. Every optional
extension admitted to the versioned profile has an explicit row in this
table; any other backend or future encoding remains an additive portable
form without a qualification claim.

| Family | Checked coverage | Current limits |
| --- | --- | --- |
| Armv8-A scalar baseline | Logical immediates and shifted registers, move-wide instructions, bitfield and extract operations, shifted and extended register arithmetic, carry, conditional compare and select, integer divide and multiply, stack pairs and immediate-offset memory operations, system registers and PSTATE, barriers, direct branches, and PC-relative address/literal forms | The mandatory baseline classes are qualified by the frozen inventory below. Later system-register names remain optional and retain numeric operands until separately qualified. |
| Register-offset memory and prefetch hints | Integer and SIMD&FP loads and stores preserve W/X index widths, extensions, and the encoded scale, including byte forms with `#0`. PRFM and PRFUM recognize FEAT_PRFMSLC cache hints. Unsigned immediate PRFM also recognizes FEAT_PCDPHINT `ir` | Register-based addresses and prefetch execution behavior depend on processor state. Literal PRFM reports its checked PC-relative address |
| System hints, FEAT_WFxT, and FEAT_XS | All 128 HINT selectors, WFET and WFIT with all X registers, and four DSB nXS domains | HINT selectors without a named entry retain their numeric operand. CPU feature and register state are outside static inspection |
| PSTATE immediate, FlagM, and streaming-mode controls | All 1,024 selectors in the pinned allocation, including ALLINT, PM, the flag operations, and six SME aliases | The PSTATE selector table follows Arm DDI0602 2025-03. Execution availability depends on processor features |
| Single-register system instructions | All 237 named SYS selectors in Arm DDI0602 2025-03, including cache operations, address translation, TLB invalidation and nXS forms, and BRB, GCS, prediction, APAS, and TRCIT aliases | Numeric SYS retains unlisted selectors and non-default registers in forms with no register operand. Newer TLBID register operands stay numeric. |
| FEAT_SYSREG128 | MRRS and MSRR, even register pairs through `x30, xzr`, 10 named register IDs, and numeric operands | Numeric IDs preserve encoding fields. Register availability and access permissions remain outside this coverage |
| FEAT_SYSINSTR128 | SYSP and all 120 TLBIP aliases in Arm DDI0602 2025-03, including nXS. Numeric SYSP retains unlisted selectors | Decode does not qualify execution, access permissions, or target feature availability |
| FEAT_HBC | All condition selectors for BC.cond, displacement limits, checked targets, and F6 navigation | Flag values and whether the branch will be taken depend on runtime state |
| Floating point and Advanced SIMD | Scalar unary, binary, and fused arithmetic, compare and conditional select, immediate moves, scalar fixed-point conversions, and SIMD register-offset loads and stores. The three-same, three-different, two-register miscellaneous, indexed-element, modified-immediate, and immediate-shift groups have arrangement and operand checks. Structure transfers cover vector lists, lane transfers, and replicate loads | Other arithmetic and memory encoding groups and optional revisions need qualification |
| FEAT_BF16 and FEAT_FRINTTS | Scalar BFCVT, vector BFCVTN and BFCVTN2, and scalar and vector FRINT32Z/X and FRINT64Z/X in S and D precision | The instruction text does not imply the execution feature is available |
| Advanced SIMD indexed multiply and dot products | FMLAL/FMLSL and their second-half forms, I8MM SUDOT and USDOT, FP16/FP8 FDOT, BFDOT and BFMLALB/T, and FP8 FMLALB/T and FMLALL half selectors | Processor feature and floating-point mode state remain separate |
| Advanced SIMD vector products | FMLAL/FMLSL and their second-half forms (FEAT_FHM), USDOT (FEAT_I8MM), BFDOT and BFMLALB/T (FEAT_BF16), FP8 FDOT, FMLALB/T, FMLALL half selectors and FSCALE, all with vectors | The forms with an element are in the row above. FDOT from FP16 with vectors is open |
| FEAT_LS64, FEAT_THE, FEAT_GCS, and FEAT_TME | LD64B, ST64B, ST64BV, and ST64BV0 with their register limits. RCWCAS, RCWCLR, RCWSET, RCWSWP, their pair and state-checking forms, and every ordering. GCSSTR, GCSSTTR, and TCANCEL | Execution depends on the processor and the exception level |
| Advanced SIMD FEAT_FAMINMAX | FAMAX and FAMIN in each FP16, FP32, and FP64 vector arrangement | Merging SVE forms use the separate floating-point operand corpus. SME forms need qualification |
| FEAT_FPRCVT | Twelve mixed-width scalar integer and floating-point conversion mnemonics that use SIMD&FP registers for both operands | Other forms of the extension remain unqualified |
| Advanced SIMD crypto and CRC32 | AES, polynomial multiplication, SHA1, SHA256, SHA512, SHA3, SM3, SM4, and all eight CRC32/CRC32C forms | The instructions' availability depends on the processor feature set |
| FEAT_RPRFM | Range-prefetch operations, including the numeric six-bit operation field and X/SP register distinctions | Runtime addresses and cache behavior depend on processor state |
| LSE and LSE128 | CAS/CASP, SWP, the eight atomic load/update families and their store aliases, and all LDCLRP/LDSETP/SWPP ordering variants | FEAT_THE and unrelated optional atomic families remain unqualified |
| FEAT_MOPS memory copy and set | All 120 CPY, CPYF, SET, and tagged SETG variants in Arm DDI0602 2025-03, including the prologue, main and epilogue forms | Execution state, grouping and processor feature checks remain outside static Decode. |
| RCpc memory | Representative RCpc and RCpc2 forms. RCpc3 integer pair and single-register writeback, SIMD&FP unscaled offsets, and SIMD lane loads and stores | Instruction decoding does not infer the inspected processor's RCpc revision |
| Armv8.3-A PAuth and BTI | Register and hint signing and authentication, generic authentication code generation, authenticated loads, branches and returns, and all four BTI hints | Authenticated operands and return destinations require runtime state |
| Armv9.5-A PAuth_LR | PACM, PC-diversified signing, immediate and register authentication and return forms | Execution feature and control-register state are outside static decoding |
| FEAT_CSSC | Scalar CTZ, CNT, ABS, and signed and unsigned minimum and maximum with register or immediate operands | Requires CSSC on the executing processor |
| FEAT_CPA | ADDPT and SUBPT with the full shift field and SP operands, plus MADDPT and MSUBPT | Inspection provides the register operands. The result depends on runtime state |
| FEAT_CMPBR (Armv9.6-A) | All register and immediate CB conditions at W and X widths, plus byte and halfword comparisons in W registers | Registers determine whether the branch is taken. Execution requires FEAT_CMPBR |
| FEAT_LSUI | GPR and SIMD&FP unprivileged pairs, compare-and-swap, swap, atomic add/clear/set and store aliases, and exclusive register loads and stores | Addresses, memory effects and exclusive-monitor results depend on runtime state |
| MTE and MTE2 | Tag and pointer arithmetic, single- and double-granule tag transfers, tagged pair stores, and bulk tag transfers | Inspection does not execute tag checks or resolve register-based addresses |
| SVE | Predicate initialization, logic, test and count, signed and unsigned increasing scalar comparisons, vector ADD/SUB, 45 merging-predicate arithmetic, logic and multiply-add mnemonics, and contiguous scalar-address loads and stores, including `LD2/3/4` and `ST2/3/4` across all SVE element widths, plus single-element and 128-bit block replication and SVE1 gather loads, scatter stores, whole-register transfers, prefetch, indexed floating-point multiply and accumulate, and vector and predicate permutations | Other arithmetic and predicate forms remain open |
| SVE floating-point arithmetic and conversions | Unpredicated and merging arithmetic, immediate constants, reciprocal estimates, trigonometric coefficients, rounding, precision and integer conversions, BF16 arithmetic and conversions, and predicated `FABS` and `FNEG`. SVE2.2 coverage includes zeroing rounding, conversion, and sign operations | Other floating-point operations remain separate |
| FEAT_FP8 conversions | All 36 Advanced SIMD, SVE2, and SME2 forms in Arm DDI0602 2025-03. Decode retains SIMD lane widths, selected halves, and aligned groups of two or four scalable vectors | FPMR state, execution requirements, and FP8 compute extensions are tracked independently |
| SVE comparisons and reductions | Integer vector and immediate comparisons, floating-point vector and zero comparisons, scalar integer and floating-point reductions, SVE2 `MATCH`, `NMATCH`, `HISTCNT`, and `HISTSEG`, and the SVE2.1/SME2.1 integer quadword reductions | The instruction text does not establish hardware feature availability or predicate state |
| SVE predicate partitions and first-fault register | `BRKA`, `BRKB`, `BRKN`, `BRKPA`, `BRKPB` and their flag-setting variants. `SETFFR`, `WRFFR`, `RDFFR`, and `RDFFRS` | Runtime predicates, first-fault state, and feature availability remain processor-dependent |
| SVE2.1 and SME predicate selection and iteration | `PSEL` with SME or SVE2.1. Predicate pairs and predicate-as-counter `WHILE`, `PTRUE`, `CNTP`, and `PEXT` with SME2 or SVE2.1 | Runtime vector length, scalar values, and predicate contents determine the results |
| SVE move prefixes and SVE/SME vector lengths | Unpredicated, zeroing, and merging MOVPRFX. ADDVL, ADDPL, RDVL and streaming ADDSVL, ADDSPL, RDSVL | Pair compatibility and runtime vector length are outside stateless decoding |
| SVE index generation and scalar transfers | All INDEX forms, scalar and indexed DUP, register and immediate CPY, floating-point immediate FDUP/FCPY, INSR, and LASTA/B and CLASTA/B extracts | The encoded lane index is independent of the runtime vector length |
| SVE element and predicate count arithmetic | CNTB/H/W/D and scalar or vector INC/DEC, SQINC/SQDEC, and UQINC/UQDEC using element patterns or predicate registers | Runtime vector length and predicate contents determine the count |
| SVE unpredicated logical operations and address generation | Immediate AND, EOR, ORR and DUPM, register AND, BIC, EOR and ORR, and all four vector ADR forms | Vector ADR depends on register contents |
| SVE bitwise shifts | Predicated and unpredicated immediate and register forms, wide register counts, reversed same-width shifts, and SVE2 immediate rounding and saturation | Runtime register counts and predicate contents are outside static decoding |
| SVE immediate arithmetic and SVE2 complex add | Unpredicated ADD, SUB, SUBR, signed and unsigned saturating add and subtract, min/max, multiply, and CADD and SQCADD | Shifted byte arithmetic encodings are reserved. Complex addition depends on the processor feature and runtime operand values. |
| SVE2 and SVE2.1 FP16 vector arithmetic | Widening FMLALB/T and FMLSLB/T plus two-way FDOT with half-precision inputs | FDOT requires SVE2.1 or SME2. The widening multiply forms require SVE2 or SME. |
| SVE2 and streaming SVE FP8 dot and multiply-add | Two- and four-way FDOT, half-precision FMLALB/T, and all four single-precision FMLALL vector forms | Decode preserves operand arrangements. FPMR and the corresponding FP8DOT2, FP8DOT4, FP8FMA or streaming-only feature control execution. |
| SVE vector multiply and dot products | Unpredicated integer and polynomial multiply, complex multiply and dot products, two- and four-way integer dot products, mixed-signed I8MM dot products, and BF16 dot and widening accumulate forms | Indexed and predicated forms are tracked separately. Static Decode does not detect a processor's execution features. |
| F32MM and F64MM | Single- and double-precision SVE `FMMLA`, plus `LD1RO` and quadword `ZIP1/2`, `UZP1/2`, and `TRN1/2` for F64MM | Double-precision matrix multiply requires an effective SVE vector length of at least 256 bits |
| I8MM and BF16 matrix multiply-accumulate | SVE and Advanced SIMD `SMMLA`, `UMMLA`, `USMMLA`, and `BFMMLA` with their integer or BF16 source arrangements | Processor features, streaming mode, and floating-point state are outside static Decode |
| SVE2 | Scalar decreasing and pointer-overlap predicate ranges, ternary logic, XAR, interleaved exclusive OR, baseline PMULLB/PMULLT and signed, unsigned, and signed-to-unsigned saturating narrowing, vector-base non-temporal gather and scatter, indexed integer and complex arithmetic, vector widening integer and high-half narrowing operations, immediate shifts and carry operations, and constructive `EXT` and `SPLICE`, two-register `TBL`, and `TBX` | Other SVE2 families remain open |
| SVE AES, SHA3, SM4, and AES2 | Single-vector AES and SM4, RAX1, and multi-vector AES encrypt/decrypt rounds, PMULL and PMLAL | Streaming SVE execution availability is separate |
| SVE BitPerm and PMULL128 | BDEP, BEXT, and BGRP across all element widths, plus PMULLB and PMULLT with quadword destinations | These forms have separate hardware feature requirements |
| SVE2.1 and optional BF16 and I8MM | Indexed dot products, BF16 widening and non-widening multiply and accumulate, and mixed-signedness integer dot products | The [table of regular forms](#regular-sve-forms) has the other SVE2.1 families |
| SVE2.2 | Byte and halfword `COMPACT`, and zeroing bit and element reversal | Other SVE2.2 forms are newer than the reference of the full comparison |
| SME | SMSTART/SMSTOP, streaming-length arithmetic, predicated matrix outer products and tile additions, ZA zeroing, moves, and memory transfers | F64F64 and I16I64 are separate execution features |
| SME2 and SME2.1 | Predicated binary and halfword-widening integer outer products, selected FP16/BF16/FP8 outer products, single-slice MOVAZ, and the [multi-vector instructions](#multi-vector-sme2-instructions) | Quarter-tile products, sparse outer products, and the multi-vector forms of SME2.2 remain open |
| SME2, SME2.1, and SME_LUTv2 lookup tables | `LUTI2` and `LUTI4` using ZT0, including consecutive and strided destinations, plus `LDR`, `STR`, `MOVT`, and `ZERO` for ZT0 | Execution depends on streaming, ZA, and debug state |
| FEAT_LUT vector lookup tables | Advanced SIMD and SVE `LUTI2` and `LUTI4` using one or two vector table registers | SVE availability depends on the processor feature set and selected execution mode. The halfword `LUTI4` single-table form additionally needs a vector length of at least 256 bits |

Unknown/reserved words preserve bytes and advance by four. Code shows a word as
`#UD` with the reason when a rule of hiewbie names the reserved field: for example
the MOPS operand size, the operands of LSE128 and the LSUI compare-and-swap
instructions, the condition of a compare-and-branch, bit 21 of a multiple-structure
transfer, and the register field of the PAuth_LR instructions. Every other word is
`#UNK`, also for an encoding class that the backend does not implement, because
the backend does not tell a reserved word from one that it lacks. Incomplete
words preserve one to three bytes and show `#TRUNC`. The existing repository decoder and the in-tree paths
each have bounded output.

## Armv8.0-A baseline inventory

The table follows the original A64 instruction encoding classes in Arm
DDI 0487A.e C4.1. It maps the checked baseline families to their evidence.
Feature-specific coverage follows the versioned table above.
[Arm A64 main encoding table](https://kib.kiev.ua/x86docs/ARM/ARMARMv8/DDI0487A_e_armv8_arm.pdf#page=180).

| Encoding class | Checked families and evidence | Acceptance disposition |
| --- | --- | --- |
| Immediate data processing | [Baseline fields](#baseline-operand-fields) cover add/subtract, logical immediates, move-wide, bitfields, and extract. [Checked addresses](#checked-addresses) cover ADR and ADRP. | Complete for the baseline. The 83,904-word independent comparison covers aliases, operand fields, and reserved neighbors. |
| Register data processing | [Scalar register operations](#scalar-register-operations-cssc-and-cpa) cover shifted and extended arithmetic, logical register forms, carry, conditional compare and select, integer divide and multiply, and the one-source bit and byte operations in the register fixture. [CRC32 controls](#advanced-simd-and-sve-cryptographic-instructions) use their own feature scope. | Complete for the baseline. The scalar register corpus fixes widths and aliases; CRC and optional CSSC/CPA forms retain separate feature dispositions. |
| Branch, exception, and system | [Checked addresses](#checked-addresses) and [system controls](#system-registers-and-scalar-range-prefetch) cover direct and register branches, returns, exception immediates, hints, barriers, PSTATE, and named system operands. | Complete for the baseline. Direction-specific register names, negative directions, Generic Timer, PMUv3, and GICv3 use frozen fixtures; later names stay numeric and optional. |
| Loads and stores | [Baseline fields](#baseline-operand-fields), [register-offset forms](#register-offset-loads-stores-and-prefetch), [ordered memory](#ordered-memory-and-atomics), and [structure transfers](#advanced-simd-structure-transfers) cover immediate and register offsets, literals, pairs, exclusive and ordered memory, and SIMD structure operands. | Complete for the baseline. Immediate, literal, pair, exclusive, register-offset, and SIMD structure fixtures include allocation, alias, overlap, and truncation controls. |
| Scalar FP and Advanced SIMD data processing | [Scalar FP](#scalar-floating-point-fields), [arrangements](#advanced-simd-data-processing-arrangements), [indexed and widening forms](#advanced-simd-widening-and-indexed-operands), and [copy and permutations](#advanced-simd-copy-and-permutations) cover arithmetic, conversion, immediate, indexed, copy, and permutation selectors. | Complete for the baseline. Optional crypto, BF16, FP8, matrix, SVE, and SME families remain separately versioned above. |
| Unallocated words and truncated input | The [control fixture](../tests/fixtures/aarch64-control-fields.tsv) includes UDF and reserved neighbors. The native and WASM replay exercises complete words and one- to three-byte tails. | Complete for the baseline: rejected words preserve all four bytes and publish no references; one- to three-byte tails remain bounded and raw. |

This inventory closes the mandatory AArch64 Decode scope of
[#211](https://github.com/stokaro/hiewbie/issues/211). It does not turn the
broader whole-ISA or every optional-extension row into a completeness claim.
The same generated expectations run in native tests and the WebAssembly
replay, while packaged Chromium checks Decode, Follow, F6, edit, and raw-byte
preservation at the frontend boundary.

## Baseline operand fields

The [operand-field fixture](../tests/fixtures/aarch64-baseline-fields.tsv)
contains 126 recognized encodings and 39 reserved neighbors. Assemble the positive rows
with LLVM MC 23.1.6 using `-triple=aarch64-unknown-linux-gnu -mattr=+v8a,+fullfp16`
and `-show-encoding`. The shared native and WASM fixture checks full instructions
and each one- to three-byte truncation.

The adapter checks logical-immediate element sizes and all-ones elements,
move-wide operation and halfword selectors, extended arithmetic shifts,
SIMD register-offset extensions, and scalar fixed-point rounding and scale
fields. The same checks run before decoding reference candidates.
For `ADD`, `ADDS`, `SUB`, `SUBS`, and their aliases, the operand text keeps
`uxtw` or `uxtx` when `lsl` would select a different form or register width.
[Arm extended-register arithmetic](https://documentation-service.arm.com/static/6245c734b059dc5ff9a8bdab#page=672) ·
[Arm move-wide fields](https://support.arm.com/documentation/ddi0602/2023-06/Base-Instructions/MOVZ--Move-wide-with-zero-) ·
[Arm fixed-point conversion](https://support.arm.com/documentation/ddi0602/2025-03/SIMD-FP-Instructions/UCVTF--scalar--fixed-point---Unsigned-fixed-point-convert-to-floating-point--scalar--?lang=en)

An 83,904-word LLVM objdump comparison varied operands across logical
immediates, bitfields, extract, move-wide, load/store register offsets,
load/store pairs and immediate offsets, extended arithmetic, and scalar
floating-point conversions. With `+v9.7a,+fullfp16,+mte` enabled, the previous
adapter accepted 20,380 words that LLVM left undecoded. The updated adapter
accepted zero of those words and matched all sampled extended-arithmetic
operand forms. The separate LSUI and FPRCVT sweeps below qualify their own
encoding groups.

## Register-offset loads, stores, and prefetch

The register-offset formatter preserves the `S` bit even for byte transfers,
where `#0` selects a distinct encoding. Unscaled signed extensions omit the
amount. A 512-word LLVM objdump 23.1.6 matrix covers all size, operation,
extend, and scale selectors with integer and SIMD&FP transfers.
[Arm load/store addressing modes](https://support.arm.com/documentation/ddi0487/mb/-Part-C-The-AArch64-Instruction-Set/-Chapter-C1-The-A64-Instruction-Set/-C1-3-Address-generation/-C1-3-3-Load-store-addressing-modes)

The prefetch matrix covers all 32 hint values in unsigned immediate,
unscaled immediate, register-offset, and literal forms. FEAT_PCDPHINT `ir`
applies to unsigned immediate PRFM. RPRFM retains its own register-offset
allocation. Literal PRFM preserves its checked data address for every hint,
round-trips through the literal assembler, and reports the original bytes
in aligned F6 results.
[Arm PRFM immediate and IR](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=703) ·
[Arm PRFM literal and numeric hints](https://developer.arm.com/documentation/ddi0602/2026-03/Base-Instructions/PRFM--literal---Prefetch-memory--literal--?lang=en) ·
[Arm PRFUM SLC update](https://documentation-service.arm.com/static/685eb2963cb5b729562b96df#page=6).

## Scalar register operations, CSSC, and CPA

The [scalar register corpus](../tests/fixtures/aarch64-register-fields.tsv)
contains 396 LLVM-assembled instructions and 74 negative controls. It
covers W and X register widths, zero-register operands, all conditional
compare and select conditions, carry, multiply and divide, and shifted
register arithmetic. The fixture checks the complete text, four original
bytes, absent navigation targets, and all one- to three-byte truncations.

The decoder rejects 32-bit logical shifts with amounts from 32 to 63.
It renders explicit `#0` for LSR, ASR, and ROR when the shift kind is
encoded. CSSC minimum and maximum immediates use the signed or unsigned
eight-bit interpretation of their mnemonic. CPA add and subtract allow
SP in the destination and first source. The shifted source and all
multiply-accumulate operands use the zero register when encoded as 31.
[Arm A64 scalar operations](https://developer.arm.com/-/media/Files/pdf/graphics-and-multimedia/ARMv8_InstructionSetOverview.pdf#page=20)
[LLVM AArch64 instruction definitions](https://github.com/llvm/llvm-project/blob/main/llvm/lib/Target/AArch64/AArch64InstrInfo.td)

A separate comparison against LLVM objdump 23.1.6 varied 105,600 words
across these register groups and every CSSC immediate. The prior decoder
accepted 5,120 reserved words and missed 10,420 valid words. The updated
decoder agreed with LLVM on which words decode and on instruction text
after normalizing immediate radix, with two `IRG` rows displaying the
optional `xzr` operand explicitly.

## Scalar floating-point fields

The [scalar floating-point corpus](../tests/fixtures/aarch64-fp-fields.tsv)
checks 391 recognized words, 89 reserved control words, and every one- to
three-byte truncation. It includes all condition selectors and NZCV literals,
scalar FP16, FP32, and FP64 operations, the scalar BFCVT encoding, FRINT32/64
in both supported precisions, and the 48 mixed-width scalar FPRCVT forms.
The adapter checks the three fixed low bits in FCMP and FCMPE. The forms
that compare against zero ignore the encoded Rm field. The suite also checks
that these rows expose neither a direct branch nor a data target.
[LLVM comparison and conversion field definitions](https://github.com/llvm/llvm-project/blob/main/llvm/lib/Target/AArch64/AArch64InstrFormats.td)
[LLVM scalar floating-point instruction definitions](https://github.com/llvm/llvm-project/blob/main/llvm/lib/Target/AArch64/AArch64InstrInfo.td)

LLVM MC and objdump 23.1.6 used the AArch64 Linux target and
`+v9.7a,+fullfp16,+fptoint,+fprcvt`. The updated decoder matched LLVM on
recognition and normalized instruction text across 83,904 words in the
arithmetic, compare, conditional, and immediate groups and 3,072 words in
the unscaled conversion group. The previous decoder accepted 1,033 reserved
words and missed five BFCVT words and 288 mixed-width conversion words in
those sweeps. The 288 words include different register combinations for the
same instruction forms.

## Advanced SIMD data processing arrangements

The [arrangement corpus](../tests/fixtures/aarch64-advsimd-arrangements.tsv)
checks 862 allocated words and 191 unallocated controls in the scalar and
vector three-same and two-register miscellaneous groups. It includes the
neighboring FP16 vector three-same group. LLVM MC 23.1.6 reassembled every
positive row to the same word. Native and WASM replay check exact text,
retained bytes, absence of static navigation targets, and all one- to
three-byte truncations.

The checks distinguish byte-only PMUL, H or S saturating doubling multiply
high, D-only scalar comparisons and shifts, and floating-point arrangements
that require two D lanes. The adapter supplies the BF16 narrow conversions and
the vector FRINT32X and FRINT64X variants. FAMAX and FAMIN select the FP16,
FP32, or FP64 arrangement encoded by the instruction.
[Arm Advanced SIMD encoding tables](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_A64_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/encodingindex.html)
[Arm FAMAX arrangements](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_A64_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/famax_advsimd.html)

The comparison against LLVM objdump 23.1.6 used 8,000 words and varied
each selector for sampled register combinations. The prior decoder
accepted 945 reserved words and missed 90 allocated words. The revised
decoder agrees on recognition and operands for the sweep after integer
immediate spelling is normalized.

## Advanced SIMD modified immediates and widening shifts

The [immediate corpus](../tests/fixtures/aarch64-advsimd-immediates.tsv)
checks 251 recognized encodings and 253 unallocated controls. LLVM MC 23.1.6
reassembled every recognized row to the same word. Native and WASM replay
check exact text, retained bytes, and all one- to three-byte truncations.

The modified-immediate group allocates `o2=1` to FP16 FMOV with
`op=0, cmode=1111`. The FP64 form requires two lanes. SSHLL and USHLL
widen B, H, or S elements in either half of the source vector. The
corresponding 64-bit input element field is unallocated.
[Arm Advanced SIMD encoding tables](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_A64_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/encodingindex.html)
[Arm SSHLL and SSHLL2 constraints](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_A64_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/sshll_advsimd.html)

The comparison against LLVM objdump 23.1.6 varied 281,600 words, including
all 256 modified immediates, all immediate shift fields, and five sampled
register combinations. The updated decoder rejects the 78,720 words
incorrectly accepted by the prior decoder and agrees with LLVM on
recognition and normalized operands throughout the sweep.

## Advanced SIMD widening and indexed operands

The [multiply corpus](../tests/fixtures/aarch64-advsimd-multiply.tsv)
checks 1,434 allocated words and 122 unallocated controls in the scalar and
vector three-different and indexed-element groups. LLVM MC 23.1.6
reassembled every allocated input to its original word. The shared tests
check operands, the four input bytes, and all one- to three-byte truncations.

The lane form determines whether the M bit and Rm bit 3 extend the lane
or the register. The FP16 FMLAL/FMLSL variants use equal lane counts for
destination and first source, with distinct lower and upper mnemonics.
The guards reject unsupported size combinations for saturating doubling
multiplies, reserved complex-pair indices, and single-lane FP64 FMULX.
[Arm FMLAL2 operands](https://documentation-service.arm.com/static/6245c734b059dc5ff9a8bdab#page=1163)
[Arm complex multiply encoding](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_A64_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/fcmla_advsimd_elt.html)
[Arm FP8 FMLALL index fields](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=1419)

The comparison against LLVM objdump 23.1.6 found 1,730 disagreements in an
initial 17,280-word sample. The revised decoder agrees on recognition and
normalized operands for those inputs and a 61,440-word sweep varying all
encoded Rm, H, L, and M values in the indexed group and each Rm value in the
three-different group.

## Advanced SIMD copy and permutations

The [copy replay](../tests/fixtures/aarch64_decode_conformance.rs) exercises
all 3,072 Advanced SIMD copy selector combinations with two register
assignments. It checks scalar and vector `DUP`, transfers to and from
vector elements, and the preferred `MOV` aliases. The 738 allocated
combinations per assignment preserve the source lane and destination
width. The decoder keeps all four stored bytes when a narrow vector
`INS` from a general register or one-lane doubleword `DUP` from an
element uses a reserved width. Adjacent allocated rows decode at their
original offsets. Follow and F6 reach the same neighboring branch and
preserve its stored source bytes.
[Arm INS from a general register](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=1542) ·
[Arm DUP from a vector element](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=1165).

The LLVM objdump 23.1.6 comparison matched allocation and operands across
6,144 copy words, including 1,476 allocated words and 4,668 rejected words.
A separate 768-word sweep covers `EXT`, `TBL`, `TBX`, `UZP1/2`,
`TRN1/2`, and `ZIP1/2` and their reserved or extension neighbors.
The Armv8-A target identifies 246 baseline forms. Enabling FEAT_LUT
identifies 54 additional vector-lookup rows. The [assembly fixture](../tests/fixtures/aarch64-assembly.tsv)
checks exact words for the permutation controls, including register
lists across V31 and V0 and both vector widths.

## Unprivileged pair transfers

The [LSUI pair corpus](../tests/fixtures/aarch64-lsui-pairs.tsv) checks
`LDTP`, `STTP`, `LDTNP`, and `STTNP` with X and Q registers, including
non-temporal modes and both writeback forms. Its 108 words cover signed
displacement limits, register 31, overlapping operands, neighboring
baseline and MTE forms, and unrecognized words. Each row also checks
one- to three-byte truncations and the absence of static navigation targets.
The decoder identifies constrained-unpredictable pairs for duplicated
load destinations and GPR writeback overlaps. SP and XZR are distinct.
The Q data registers are independent of the GPR address base.
[Arm Load Pair architectural constraints](https://support.arm.com/documentation/ddi0487/maa/-Part-C-The-AArch64-Instruction-Set/-Chapter-C3-A64-Instruction-Set-Overview/-C3-2-Loads-and-stores/-C3-2-3-Load-store-pair)
[Arm Load Non-temporal Pair architectural constraints](https://support.arm.com/documentation/ddi0487/mb/-Part-C-The-AArch64-Instruction-Set/-Chapter-C3-A64-Instruction-Set-Overview/-C3-2-Loads-and-stores/-C3-2-5-Load-store-non-temporal-pair)
[LLVM AArch64 LSUI definitions](https://github.com/llvm/llvm-project/blob/main/llvm/lib/Target/AArch64/AArch64InstrInfo.td)

LLVM MC and objdump 23.1.6 used the AArch64 Linux target with
`+v9.7a,+lsui,+mte`. A separate 40,960-word comparison varied every immediate
and addressing mode for selected register combinations, including neighboring
pair encodings. The prior decoder missed 10,240 LSUI words. The new decoder
agrees on recognition and operands for the sweep, with the overlap diagnostic
checked separately by the corpus.

## Unprivileged atomics and exclusive transfers

The [LSUI atomic corpus](../tests/fixtures/aarch64-lsui-atomics.tsv) checks
124 LSUI words, 32 unallocated controls, and 11 neighboring instructions.
It covers `CAST` and `CASPT`, their acquire and release forms, and the 32-
and 64-bit `SWPT`, `LDTADD`, `LDTCLR`, and `LDTSET` families. The release
and unordered add, clear, and set forms use their store aliases when the
result register is WZR or XZR. `CASPT` keeps both registers of each consecutive
pair and rejects an odd first register.

`STTXR` and `STLTXR` keep the W status register and diagnose
constrained-unpredictable overlaps with the data register or a GPR base.
`LDTXR` and `LDATXR` keep the data width and omit ignored register fields.
All rows retain the original bytes and report no static navigation target.
The native and WASM replay check every one- to three-byte truncation.
[Arm load/store allocation tables](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_A64_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/encodingindex.html)
[Arm store-exclusive constraints](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_A64_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/sttxr.html)

The comparison against LLVM objdump 23.1.6 varied 43,520 words across
the atomic, exclusive and neighboring groups. Hiewbie agreed on recognition
and operands for 39,248 words and followed the Arm allocation tables for
4,216 unallocated words. The latter include 1,240 compare-and-swap words
that LLVM displayed despite their fixed `Rt2` field. The sweep also kept
56 separately identified FEAT_THE encodings outside LSUI handling.

## System registers and scalar range prefetch

The [system-control fixture](../tests/fixtures/aarch64-control-fields.tsv)
checks 242 complete encodings and every one- to three-byte truncation.
LLVM MC and objdump 23.1.6 used `+v9.7a,+pauth-lr,+gcs,+spe,+trbe,+ssbs,+mte`.
HINT uses the entire seven-bit selector. For example, `HINT #0x40` keeps
its immediate instead of being mistaken for `NOP`, which uses selector zero.
WFET and WFIT preserve all five timeout-register bits. The four DSB nXS
forms retain their shareability domains. These instructions produce no
static branch or data targets. DRPS restores the PC from debug state and is
classified as an indirect return.
[Arm HINT](https://support.arm.com/documentation/111108/2026-09/Base-Instructions/HINT--Hint-instruction-?lang=en) ·
[Arm DSB](https://support.arm.com/documentation/ddi0602/2022-06/Base-Instructions/DSB--Data-Synchronization-Barrier-) ·
[Arm debug state](https://support.arm.com/documentation/102196/0100/Debug-state)

The exception-generation controls cover `SVC`, `HVC`, `SMC`, `BRK`,
`HLT` and `DCPS1`–`DCPS3`. A 256-word comparison against LLVM MC 23.1.6
varied their operation and low five bits, with matching allocation and
mnemonics for the Armv8-A baseline. `UDF` preserves its unsigned immediate.
Its upper halfword must be zero. The 21 tested neighbors with nonzero fixed
bits retain the four raw bytes and an unknown status. None of these
instructions produces a static branch or data target.
[Arm A64 UDF](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=1059) ·
[Arm exception generation](https://developer.arm.com/-/media/Arm%20Developer%20Community/PDF/Learn%20the%20Architecture/Armv8-A%20Instruction%20Set%20Architecture.pdf?revision=818c7869-3849-4e5d-bde2-710e69defb57#page=36).

The [PC-relative fixture](../tests/fixtures/aarch64-pc-relative.tsv) includes
32 additional branch cases for BC.cond, BL, CBZ/CBNZ, and TBZ/TBNZ. It exercises
all BC.cond condition selectors, both displacement limits, and checked
addition at zero and the highest aligned 64-bit address. Packaged Chromium
follows `BC.NE` to its target and finds the source again with F6.
An independent 263,118-word sweep covered branch, exception, and system
encoding fields. The 2,190 direct branch probes matched independently computed
targets, and the 128,000 register branch probes matched LLVM's classification
and operand text after normalizing immediate radix.
[Arm branch encoding index](https://support.arm.com/documentation/ddi0602/2023-12/Index-by-Encoding)

Single-register transfers preserve all five bits of the general-purpose
register field in both directions. Register 31 renders as `xzr`. The decoder
names selected system registers and uses the architectural
`s<op0>_<op1>_c<CRn>_c<CRm>_<op2>` form when the selector has no qualified
name in the encoded direction. The single-register table has 357 names
across 356 selectors. The same selector names `DBGDTRRX_EL0` for MRS and
`DBGDTRTX_EL0` for MSR. Assembly checks named directions, including the
write-only `OSLAR_EL1`; numeric input preserves the raw encoding.

The [system fixture](../tests/fixtures/aarch64-system.tsv) adds 358 exact
words across 179 selectors for processor identification, EL1–EL3 exception
state, address translation, virtualization, and Debug. It includes all 16
indexes of each of the four breakpoint and watchpoint register families,
as well as negative direction controls. The case words were assembled and
disassembled by LLVM 23.1.6 with `+v8a` and cross-checked against the access
encodings in Arm AARCHMRS BSD 2024-12. The CLI decoded and reassembled all
358 words. Native macOS Decode displayed 25 representative rows, including
the split debug names and the numeric form of an unavailable direction.
Exception levels, debug resources, and feature availability depend on the
inspected CPU. Later feature-specific register names remain open.
[Arm AARCHMRS BSD 2024-12](https://kernel.googlesource.com/pub/scm/linux/kernel/git/maz/AARCHMRS/+/9ac81f76ee8753a82022707fe66584a6dadd03e8) ·
[Arm A64 register transfers](https://documentation-service.arm.com/static/674d8b61c7fc0d1f211dc776#page=15).

The Generic Timer cases cover 18 Armv8-A registers. The physical and virtual
EL1 timers, the non-secure EL2 physical timer, and the EL3 physical timer
each have control, comparator, and timer-value entries. The remaining cases
cover the frequency, physical and virtual counters, the virtual offset, and
the EL1 and EL2 timer controls. LLVM MC and LLVM objdump 23.1.6 agree with the
36 words in the [system fixture](../tests/fixtures/aarch64-system.tsv) using
`+v8a`. Native macOS Decode displayed each expected row. The CLI decoded and
reassembled all 36 words without changing the source file. Native tests and
WebAssembly replay consume the same fixture. Raw writes to `CNTPCT_EL0`
and `CNTVCT_EL0` keep their numeric names. Exception-level and
security-state access checks belong to the CPU.
Later VHE and ECV timer aliases are outside this baseline.
[Arm Generic Timer programmer's guide](https://developer.arm.com/-/media/Arm%20Developer%20Community/PDF/Learn%20the%20Architecture/Generic%20Timer.pdf?revision=c710e7a7-9f52-4901-8c9d-91b19f44f9c7#page=8).

The [PMUv3 and GICv3 fixture](../tests/fixtures/aarch64-pmu-gic.tsv) checks
282 transfers. PMUv3 covers the 31 event counters, 31 event type registers,
and 16 controls, status registers, and selected-event or cycle registers.
GICv3 covers 60 CPU-interface and EL2 virtualization registers, including
the four indices of each active-priority group and all 16 list-register
selectors. The shared Decode and assembly tests preserve all fields and
check raw access in unavailable directions. Truncated words retain their
available bytes. Neither family supplies a static reference target. The native
CLI decoded and reassembled all 282 words. A macOS PTY displayed 22
representative rows, including the numeric selectors, with the input intact.

Arm AARCHMRS BSD 2024-12 provides the access selectors. LLVM MC and
LLVM objdump 23.1.6 using `+v8a` confirmed the words and the 138 baseline
names. LLVM also names a read of `PMMIR_EL1`; hiewbie leaves that selector
numeric as a later PMUv3p4 addition. The GICv3 encodings use the canonical
`ICC_*` names. Routing to a physical or virtual CPU interface and access
permissions depend on runtime state. GIC support for non-maskable
interrupts and later PMU additions remain outside these families.
[Arm PMU controls](https://support.arm.com/documentation/ddi0601/2021-06/AArch64-Registers/PMUSERENR-EL0--Performance-Monitors-User-Enable-Register) ·
[Arm GIC architecture specification](https://documentation-service.arm.com/static/67eaa4d098aa3c3b6eea7351#page=191).

The [PSTATE fixture](../tests/fixtures/aarch64-pstate.tsv) covers all 186
allocated words. The shared regression also checks the other 838 selectors
against the reserved classifications in Arm DDI0602. LLVM objdump 23.1.6
confirms the allocated mnemonics and operands and uses generic `MSR S0` text
for the reserved selectors. The fixture varies the ignored `CRm` bits on
CFINV, XAFLAG, and AXFLAG, the immediate on eight PSTATE fields, and the
selectors for ALLINT, PM, and the six SMSTART and SMSTOP aliases.
[Arm MSR immediate](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=662) ·
[Arm CFINV](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=151)

The [paired-transfer fixture](../tests/fixtures/aarch64-sysreg128.tsv) covers
88 complete MRRS and MSRR transfers and 32 odd-first-register controls in
both directions. LLVM MC 23.1.6 assembled the valid words using
`+v9.7a,+d128,+the`. The second register follows the first numerically,
including `xzr` after `x30`. Unknown register names use the numeric operand
form. Both the allocated PSTATE words and the paired-transfer fixture cover
all one- to three-byte truncations and have no static reference operand.
[Arm MRRS](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=657) ·
[Arm MSRR](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=665) ·
[Arm numeric system register syntax](https://support.arm.com/documentation/101754/0624/armclang-Reference/armclang-inline-assembler/Access-CPU-specific-System-registers-using-instructions-that-support-the-numeric-syntax)

The [SYS fixture](../tests/fixtures/aarch64-sys.tsv) records all 237 aliases in
Arm DDI0602 2025-03. LLVM MC 23.1.6 confirms each selector with X0, X17, and
XZR using `+v9.7a,+rme,+mec,+mte,+brbe,+gcs,+ete,+occmo,+pops,+ite,+tlbiw,-tlbid`.
The shared fixture checks all 32 register values and every one- to three-byte
truncation. A non-default Rt on an alias with no register operand keeps its
numeric SYS spelling, including the encoded register. SYSL stays a separate
instruction. Four physical-address TLB operations have no nXS selector in
this revision. Neither named nor numeric SYS supplies a static reference.
The F6 fixture finds the branch after both single and paired system operations.
[Arm SYS](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=1028) ·
[Arm AT](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=56) ·
[Arm DC](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=390) ·
[Arm IC](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=434) ·
[Arm TLBI](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=1036)

The [paired-instruction fixture](../tests/fixtures/aarch64-sysinstr128.tsv)
checks the 120 TLBIP selectors against Arm DDI0602 2025-03 and LLVM MC 23.1.6.
It also checks generic numeric SYSP, adjacent MRRS and MSRR encodings, the
unrecognized `L=1` neighbor, all first-register values on representative named
and numeric operations, and truncated words.
`x30` pairs with `xzr`. Register field 31 represents `xzr, xzr` and omits the
register operands in numeric SYSP syntax. Reserved odd first registers retain
the entire four-byte instruction. The F6 regression keeps both paired system
instructions out of static reference results and finds the following branch.
[Arm SYSP](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=1031) ·
[Arm TLBIP](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=1041)

Optional `RPRFM` occupies a neighboring scalar `PRFM` register encoding space.
The decoder distinguishes the two and reconstructs the six-bit operation from
its split fields. Range prefetch uses an X register for the range and allows
SP as the base. These register operands provide no static file references.
[Arm system register transfers](https://developer.arm.com/-/media/Arm%20Developer%20Community/PDF/Learn%20the%20Architecture/Armv8-A%20Instruction%20Set%20Architecture.pdf#page=12) ·
[Arm FEAT_RPRFM](https://documentation-service.arm.com/static/668bf39069e89f01e39c46dd#page=104)

The [system and prefetch corpus](../tests/fixtures/aarch64-system.tsv)
checks 238 system encodings, 128 range-prefetch encodings and six neighbors.
It covers all 32 general-purpose registers for reads and writes, all six-bit
range-prefetch operations, adjacent ordinary prefetch and system instructions,
and every truncated tail. The fixture records assembly inputs and expected
spellings checked with LLVM MC 23.1.6.
[LLVM instruction definitions](https://github.com/llvm/llvm-project/blob/main/llvm/lib/Target/AArch64/AArch64InstrInfo.td)

## Compare and branch

The [FEAT_CMPBR fixture](../tests/fixtures/aarch64-cmpbr.tsv) contains 108
instructions assembled by LLVM MC 23.1.6 with `-triple=aarch64 -mattr=+cmpbr`
and 12 reserved condition encodings checked with LLVM objdump. It covers
each allocated condition and operand form, including zero registers,
immediates 0 and 63, and displacements −1024 and +1020. Native and WASM
tests also check truncated instructions and underflow and overflow of the
virtual address. Decode follow and F6 match independently assembled branch
sources and exclude the reserved condition in between.
An independent 26,368-word comparison varied all 512 displacements in
each condition and operand form, plus adjacent fixed-bit patterns. It
matched LLVM on all 18,432 decoded and 7,936 undecoded words, including
operands and target addresses for the decoded words.
Linked AArch64 ELF64 and arm64 Mach-O probes also confirm the virtual
destination, its mapped file offset, and the two exact reference sources.
[Arm CB immediate encoding](https://documentation-service.arm.com/static/68da52dfbd7cab51328c0622#page=91) ·
[Arm CB register encoding](https://documentation-service.arm.com/static/68da52dfbd7cab51328c0622#page=93) ·
[Arm CBB encoding](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=119).

## Advanced SIMD structure transfers

The [structure-transfer corpus](../tests/fixtures/aarch64-advsimd-structures.tsv)
checks 318 vector-list transfers, 720 single-lane transfers, and 96 replicate
loads. It covers each permitted arrangement, lane index, and register count,
with no offset, immediate post-index, and register post-index forms. The
fixtures include register-list wrap from V31 to V0, SP as a base, and the same
register in the base and index positions.

The decoder checks the fixed zero bit in the multiple-structure class and
rejects the reserved `.1d` arrangement for interleaved two-, three-, and
four-element structures. `LD1` and `ST1` allow `.1d` with any of their four
register counts. Reserved words retain four bytes and contribute no static
addresses. The corpus checks 42 of these words and six unallocated neighbors,
with truncated tails for each boundary word. Reassemble the positive source
column with LLVM MC 23.1.6 using `-triple=aarch64 -mattr=+neon -show-encoding`.
[Arm LD2 encoding and arrangements](https://support.arm.com/documentation/ddi0602/2021-12/SIMD-FP-Instructions/LD2--multiple-structures---Load-multiple-2-element-structures-to-two-registers-)

## Fixed fields and unallocated words

The [fixed-field corpus](../tests/fixtures/aarch64-fixed-fields.tsv) has 881 words
from LLVM MC 19.1.7. The
[generator](../scripts/generate_a64_fixed_fields.py) puts an allocated word of each
class beside a neighbor with one fixed bit changed, and stops if LLVM takes the
neighbor. The checked bits are bit 21 in the register data-processing classes, bit
31 in the vector structure transfers, bits 23 to 21 in the vector copy class, the
sizes of SDOT, UDOT, FCMLA, and FCADD, bit 22 of the half-precision pairwise and
across-lanes forms, and the unused register of LDAPR. The corpus also has the
vector products and the memory instructions of FEAT_LS64, FEAT_THE, and FEAT_GCS
with their reserved registers.

A comparison went through all 4,194,304 values of bits 31 to 10, with random
values in the lowest ten bits. Decode agrees with LLVM MC 19.1.7 on
which words are instructions, and on their text. Outside SVE and SME it agrees with
objdump 2.44 too.
These differences remain, and Decode follows the Arm description in them:

- LSUI, FEAT_CMPBR, FEAT_FPRCVT, PAuth_LR, and FDOT from FP16 are newer than one or
  both references.
- An exclusive or ordered transfer and SMULH ignore their unused register fields.
  The manual asks for ones there. LLVM warns, and objdump refuses some of them.
- MRS, MSR, MRRS, and MSRR have the number 2 or 3 as their first field. The
  references also print 0 and 1.
- objdump prints LDIAPP, STILP, FMLAL, and FMLSL with sizes that are not allocated,
  and the LSE128 and RCW pairs with XZR, which the manual reserves.

## Regular SVE forms

[One table](../crates/hiewbie-core/src/instructions/arm/a64_sve_forms.rs) has the SVE
and SVE2 forms whose operands follow from the size field: the unary operations such
as `ABS`, `CNT`, `NOT`, and `SXTB`, the predicated saturating, rounding, halving, and
pairwise operations of SVE2, the vector `SQADD` and its relatives, `FTSSEL`, and the
clamps and quadword permutations of SVE2.1. The same file decodes `FCMLA`, `FCADD`,
`FEXPA`, `CTERMEQ`, `CTERMNE`, the conversions between sizes such as `FCVTLT`,
`DUPQ`, `EXTQ`, `PMOV`, the narrowing of two registers, FP8 products with an element,
`BFMLA`, `BFMLS`, and the quadword loads and stores.

The [corpus](../tests/fixtures/aarch64-sve-forms.tsv) has 945 words of 118 mnemonics
from LLVM MC 19.1.7. The [generator](../scripts/generate_a64_sve_forms.py) fills the
free bits of each class at random and keeps two words of every element size and
shape, and two words that are not allocated. Two comparisons with all values of bits
31 to 10 found no SVE instruction of LLVM that Decode does not have, and no other
text. The zeroing forms of SVE2.2 and the multi-vector AES forms that Decode also has
are newer than that LLVM.

## Multi-vector SME2 instructions

[One module](../crates/hiewbie-core/src/instructions/arm/a64_sme_groups.rs) decodes the
instructions on groups of two or four vectors and on slices of ZA:

- The loads and stores with a predicate as counter, for consecutive and strided
  registers, with a register or a multiple of the vector length.
- `MOV`, `MOVAZ` and `ZERO` for several slices of a tile or of the array.
- The operations on ZA with a vector, a group, two groups, or one element: `FMLA`,
  `FMLAL`, `FMLALL`, `SMLAL`, `SMLALL`, the dot products, the vertical dot products,
  `ADD`, `SUB` and their relatives.
- The operations on groups alone: `SEL`, the clamps, `ZIP`, `UZP`, the minimum and
  maximum operations, the rounding and narrowing shifts, `SQDMULH`, `FSCALE`,
  `FAMAX`, `FAMIN`, the conversions, and `SUNPK` and `UUNPK`.

A group with a fixed start shows its registers in ascending order. The first group of
an operation with one more vector can start at each register and goes on at Z0.

The [corpus](../tests/fixtures/aarch64-sme-groups.tsv) has 1,153 words of 110 mnemonics
from LLVM MC 19.1.7, and its [generator](../scripts/generate_a64_sme_groups.py) works
like the one for SVE. Three comparisons found the same instructions and the same text:
all values of bits 31 to 10, 4,194,304 random words of the SME classes, and every word
of the 80 rarely used values of bits 31 to 16 from `C004` to `C0DF`.

## Memory copy and set

Decode reads the CPY/CPYF and SET/SETG phase, privilege and non-temporal
fields, and the encoded X register operands and writeback markers. The copy
source is a writeback address. The set source supplies the fill value and
can be XZR. Overlapping operands and restricted uses of register 31 retain
their names with a constrained-unpredictable note. Reserved sizes and set
selectors retain their four bytes with an invalid-encoding diagnostic.

The [MOPS fixture](../tests/fixtures/aarch64-mops.tsv) covers all 120 variants
from the pinned Arm table using LLVM MC 23.1.6 with `+mops,+mte,-mops-go`.
The shared test covers 512 allocation combinations, written register fields,
truncation, and an adjacent LSUI atomic. F6 preserves alignment across both
valid and reserved MOPS words. Their register operands produce no static
file targets. Decode interprets each word independently. Properties of the
instruction group and the granule-only extension are outside this coverage.
[Arm MOPS opcode allocation](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=5163) ·
[Arm copy register constraints](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=5498) ·
[Arm set register constraints](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=5499)

## Ordered memory and atomics

The [baseline memory constraints corpus](../tests/fixtures/aarch64-memory-constraints.tsv)
checks 253 words. Decode annotates 79 constrained-unpredictable operand
combinations, including exclusive-store status overlap, duplicate load-pair
destinations, and general-purpose register writeback overlap. It preserves
the mnemonic, operands, and four encoded bytes. SP and the zero register
remain distinct. An SIMD register with the same number as the general-purpose
base does not cause a writeback overlap. The corpus also checks ordinary
acquire/release and the Armv8.1-A limited-ordering forms at every data width.
[Arm store-exclusive constraints](https://support.arm.com/documentation/111108/2026-03/Base-Instructions/STXP--Store-exclusive-pair-of-registers-) ·
[Arm load-exclusive constraints](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=619) ·
[Arm load-pair constraints](https://support.arm.com/documentation/111108/2026-03/Base-Instructions/LDP--Load-pair-of-registers-) ·
[Arm limited ordering regions](https://support.arm.com/documentation/102336/0101/Load-Acquire-and-Store-Release-instructions)

A separate 16,128-word exclusive and ordered-memory sweep matched LLVM
objdump 23.1.6 on allocation and operands. The 948 overlap comments in
that sweep agreed with the Arm constraints.

The [ordered-memory corpus](../tests/fixtures/aarch64-ordered-memory.tsv)
contains 522 independently assembled forms and 14 boundary cases. The LSE
matrix varies every scalar size and acquire/release combination. It checks
the CASP register pairs and the `ST<OP>` aliases. LSE128 covers both operand
positions and each ordering of `LDCLRP`, `LDSETP`, and `SWPP`. Its data fields
require ordinary X registers, and `SP` remains available as the memory base.

RCpc3 covers 32- and 64-bit `LDIAPP`/`STILP` with and without writeback and
the indexed `LDAPR`/`STLR` forms. SIMD fixtures cover the unscaled signed
offset endpoints for every width and both D lanes of `LDAP1`/`STL1`. These
instructions use runtime addresses. Reference scans retain their width and
status without producing a static destination. Allocated encodings with
constrained-unpredictable register overlap keep their mnemonic and show a
short comment. Unallocated operands keep the original bytes with a diagnostic.
[Arm LSE and LSE128](https://documentation-service.arm.com/static/68c223238a337a2bc6645c0a#page=9) ·
[Arm LSE128 encodings](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=484) ·
[Arm RCpc3](https://documentation-service.arm.com/static/668bf39069e89f01e39c46dd#page=97)

## Apple arm64e and enhanced return authentication

Apple clang 21.0.0 compiled and linked a generated indirect callback for
`arm64e-apple-macos14.0`. LLVM objdump and the native CLI agreed on
`PACIBSP`, `BLRAAZ X8`, and `RETAB` in the Mach-O function. The automated
Mach-O test uses these three words with the `ARM64E` CPU subtype and adds
explicit PAuth_LR encodings. [Clang arm64e ABI](https://clang.llvm.org/docs/PointerAuthentication.html#language-abi)

The [pointer-authentication fixture](../tests/fixtures/aarch64-pauth.tsv)
contains 80 assembled register, hint, branch, and load forms and four
reserved encodings. The [PC-relative fixture](../tests/fixtures/aarch64-pc-relative.tsv)
adds eleven PAuth_LR cases for zero and maximal displacements, checked
underflow, and the upper address boundary. The signing site is shown
as an operand. It provides neither a backing-memory reference nor a
return destination. Direct reference scans therefore emit no hit for
that operand. Code view reports that authenticated returns require
runtime register state.
[Arm AUTIBSPPC](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=67) ·
[Arm RETAASPPC and RETABSPPC](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=757)

A comparison against LLVM objdump 23.1.6 matched 8,341 authentication
instructions in a sweep of 11,776 instruction words. It varied
operation and register selectors, reserved low bits, and offsets.
The portable corpus runs in native and Node WASM tests, and Chromium
exercises the Decode viewport. Recognition does not imply execution
support or that the selected CPU enables the extension.

For Mach-O reference search, authenticated arm64e chained local rebases
use the preferred target offset after verifying the file mapping. The hit
keeps the original eight-byte slot and its physical chained record.
Apple Clang 21.0.0 emitted a userland24 Mach-O with a local authenticated
rebase and a separate authenticated external bind. The native reference
replay found the local slot reported by Apple's `dyld_info`. The external
bind retained its own slot without a resolved target. Synthetic fixtures
also cover the other supported arm64e pointer layouts and edit/undo.
[Apple chained fixup layout](https://github.com/apple-oss-distributions/dyld/blob/main/include/mach-o/fixup-chains.h)

## SVE move prefixes and vector lengths

The [SVE control corpus](../tests/fixtures/aarch64-sve-control.tsv) checks
452 words assembled by LLVM MC 23.1.6 and 28 reserved selectors from Arm's
encoding tables. It covers both predication qualifiers with every T and Pg
value, all 64 signed immediates for each length mnemonic, and the distinction
between SP in the add forms and XZR in the read forms. The shared tests
check exact instruction text and bytes, absent static targets, and all
one- to three-byte truncations.

Decode renders MOVPRFX and the next instruction as separate four-byte rows.
Arm constrains the following instruction and its operands. The row alone
cannot establish that the pair satisfies those constraints. Length arithmetic
reports the encoded multiplier and leaves the runtime vector length unresolved.
[Arm predicated MOVPRFX](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_A64_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/movprfx_z_p_z.html) ·
[Arm unpredicated MOVPRFX](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_A64_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/movprfx_z_z.html) ·
[Arm SVE Stack Allocation encodings](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_A64_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/encodingindex.html)

## SVE index generation and scalar transfers

The [SVE data movement corpus](../tests/fixtures/aarch64-sve-data-movement.tsv)
checks 1,848 words assembled by LLVM MC 23.1.6 and 12 reserved controls.
It covers all four INDEX forms, each indexed DUP lane from byte through
quadword, ordinary and SIMD scalar transfers, signed immediate copies,
floating-point constants, and conditional and unconditional extraction.
The tests check exact operands and bytes, all truncated tails, and the absence
of static code or data targets.

An INDEX operand is either a signed five-bit immediate or a W/X register
including the zero register. Scalar DUP and CPY can name SP or WSP. INSR and
the general-register extract forms use XZR or WZR for register 31. Immediate
copies preserve zeroing versus merging, and CLASTA/B repeat their fallback
operand in the displayed instruction. The preferred MOV aliases distinguish
indexed DUP at lane zero from a nonzero lane. Reserved width and opcode
fields consume one A64 word and carry no navigation metadata.
[Arm SVE encoding tables](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_A64_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/encodingindex.html) ·
[Arm indexed DUP](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_A64_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/dup_z_zi.html) ·
[Arm general-register CPY](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_A64_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/cpy_z_p_r.html)

A 66,672-word comparison against LLVM MC 23.1.6 varied instruction selectors,
element widths, register and predicate fields, lane indices, and immediates.
Recognition and operands agreed across the sweep, which included 29,200
reserved words.

## SVE element and predicate count arithmetic

The [SVE count corpus](../tests/fixtures/aarch64-sve-count.tsv) covers
1,552 words assembled by LLVM MC 23.1.6 and 165 unallocated controls.
The element-count group includes CNTB/H/W/D and the wrapping, signed
saturating, and unsigned saturating adjustments. It covers every
five-bit pattern value and multiplier from 1 through 16. The predicate-count
adjustments cover all sixteen predicate registers and each allocated
scalar or vector destination form. Shared tests check exact operands,
four-byte row boundaries, and all truncated tails.

The renderer omits the default `all, mul #1` and preserves the numeric
pattern for unspecified constraints. Those constraints count zero.
An unallocated opcode or byte-vector adjustment gets a raw invalid row.
The 32-bit signed saturating forms show both the W input and X destination,
while the unsigned forms write W. Operand order follows the element-count
and predicate-count syntax for each variant.
[Arm SVE predicate operations](https://support.arm.com/documentation/ddi0487/mb/-Part-C-The-AArch64-Instruction-Set/-Chapter-C3-A64-Instruction-Set-Overview/-C3-9-Data-processing---SVE/-C3-9-6-Predicate-operations?lang=en) ·
[Arm signed element-count operand forms](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=3511) ·
[Arm signed predicate-count operand forms](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=3521)

Recognition and operands agreed with LLVM MC 23.1.6 across a 69,632-word
sweep of both instruction groups. The sweep included 36,960 unallocated
words and varied every pattern, multiplier, predicate, and opcode selector.

## SVE logical masks and vector address generation

The [SVE logical and address corpus](../tests/fixtures/aarch64-sve-logical-address.tsv)
checks 1,036 allocated encodings and 88 unallocated controls against
LLVM MC 23.1.6. Logical immediates display the rotated bit pattern in the
encoded byte, halfword, word, or doubleword arrangement. Masks with a
two-bit or four-bit period are expanded to the displayed byte. DUPM
uses the preferred MOV alias when the same mask has no signed-byte DUP
immediate spelling, including the shifted form. The renderer uses
hexadecimal for all logical masks, including MOV aliases. Register ORR
with equal sources also uses MOV.

Vector ADR supports packed S and D offsets and both signed and unsigned
extension of unpacked 32-bit offsets. All forms show the encoded shift
where required. They carry no static operand address because both inputs
are vector registers. Shared tests preserve the four input bytes, cover
each truncated tail, and check the absence of static navigation metadata.
[Arm DUPM and its alias](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=2437) ·
[Arm SVE vector ADR](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=2199)

A 151,616-word sweep included every mask encoding under each opcode and
the complete index, base-register, and shift fields of vector ADR.
Recognition and operands agreed with LLVM MC after normalizing mask
notation. The sweep included 100,416 unallocated encodings.

## SVE bitwise shifts

Unpredicated ASR, LSL and LSR accept immediate amounts or a doubleword
count vector for narrower data elements. The merging predicated forms
also accept same-width vector counts, including the reversed ASRR, LSLR
and LSRR forms. The predicated immediate group includes ASRD and the
SVE2 rounding and saturating shifts. Immediate left shifts cover zero
through one less than the lane width. Immediate right shifts cover one
through the full lane width.

The [SVE shift fixture](../tests/fixtures/aarch64-sve-shift.tsv) checks
528 allocated encodings and 472 unallocated controls, including
reserved direction selectors, reversed wide forms, and invalid wide
lane and immediate width fields. The shared corpus verifies file bytes,
truncated endings, and the absence of static address metadata. A
114,688-word sweep matched LLVM MC 23.1.6 with SVE2 and SME enabled.
It varied all immediate and operation selectors, lane widths, and
register and predicate fields and included 50,944 unallocated words.
[Arm SVE immediate ASR](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=2231) ·
[Arm SVE predicated wide ASR](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=2235) ·
[Arm SVE reversed ASR](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=2241)

## SVE contiguous scalar-address memory

`LD1` and `ST1` support a scalar base or SP, a signed vector-length
immediate, and a scalar index scaled by the memory element width. Loads
include zero-extension and sign-extension to wider lanes. Stores accept
wider lanes and write the selected narrow memory element width. `LDFF1`
uses a scalar index or a base-only address, `LDNF1` uses a vector-length
immediate, and `LDNT1` and `STNT1` support both scalar address forms with
matching lane and memory widths. Address operands are register-dependent.
[Arm scalar-index LD1B](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=2788) ·
[Arm scalar-index LDFF1B](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=2982) ·
[Arm scalar-index STNT1B](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=3747)

The [contiguous memory fixture](../tests/fixtures/aarch64-sve-contiguous.tsv)
has 116 positive encodings, including SP, high registers, signed-immediate
endpoints, and the base-only first-fault alias. Assemble column 3 with
`llvm-mc -triple=aarch64-none-elf -mattr=+sve -show-encoding`.
Six reserved neighbors were checked with LLVM objdump. A separate
comparison swept all 4,096 opcode-group, dtype, and index combinations
with SP, Z31, and P7 held fixed. The 2,366 single-vector transfers in
scope matched LLVM 23.1.6. Native tests and Node WASM replay run the
fixture with the earlier decoder and PC-relative corpora, including
byte preservation on truncation.

## SVE structures and replication

`LD2/3/4` and `ST2/3/4` use a consecutive list of two to four vector
registers, wrapping from Z31 to Z0. The signed `MUL VL` index is scaled
by register count. The scalar-index form scales by the memory element
width. [Arm LD3W](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=2958)

`LD1R` broadcasts one element, including signed and unsigned widening
forms, and scales its unsigned immediate by memory element width.
`LD1RQ` and `LD1RO` replicate a contiguous 16- or 32-byte block.
Both accept scalar indexing or signed byte displacements scaled by block
size. `LD1RO` belongs to F64MM. [Arm LD1RSB](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=2867) ·
[Arm LD1ROD](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=2841)

The [structure and replicate fixture](../tests/fixtures/aarch64-sve-structure-replicate.tsv)
has 160 positive encodings and eight reserved words. Assemble column 3 with
`llvm-mc -triple=aarch64-none-elf -mattr=+sve,+f64mm -show-encoding`.
The corpus covers wrapped and unwrapped lists, immediate endpoints, SP and
high registers, and reserved scalar-index and block-size fields. A sweep
of 6,144 selector combinations across the contiguous and replicate groups
matched all 4,894 in-scope instructions against LLVM 23.1.6.

## SVE1 gather and scatter memory

`LD1`, `LDFF1`, and `ST1` use a scalar base or SP plus a vector index,
or a vector base plus an unsigned displacement. The scalar-base forms
accept `UXTW` and `SXTW` for packed or unpacked 32-bit indices and accept
64-bit indices in doubleword lanes. Index and immediate scales follow the
memory element width. The loads include sign-extension to wider lanes
and zero inactive lanes. These addresses depend on runtime registers.
[Arm gather loads and scatter stores](https://developer.arm.com/-/media/Arm%20Developer%20Community/PDF/SVE%20programmers%20guide/102476_0001_00_en_introduction-to-sve.pdf#page=16)

The [gather and scatter fixture](../tests/fixtures/aarch64-sve-gather-scatter.tsv)
has 170 assembled forms and eight reserved words. Assemble column 3 with
`llvm-mc -triple=aarch64-none-elf -mattr=+sve -show-encoding`.
A comparison against LLVM objdump 23.1.6 matched all 996 in-scope words
in a sweep of 2,304 words across the gather and scatter opcode spaces.
The sweep varied memory size, addressing selectors, and six sets of
register operands.

## SVE prefetch, whole-register transfers, and SVE2 non-temporal memory

`PRFB/H/W/D` cover contiguous scalar addressing with vector-length
immediates or scalar indices, and gather addressing with vector indices
or vector bases. The named prefetch operations show cache level, access
type, and retention. Unnamed four-bit hints render as numbers.
[Arm scalar-plus-immediate PRFB](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=3250) ·
[Arm scalar-plus-vector PRFB](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=3254)

Whole-register `LDR` and `STR` accept vector Z or predicate P registers.
The split signed displacement covers −256 through 255 in the size of the
selected register. SVE2 vector-base `LDNT1` and `STNT1` use an unscaled
scalar offset, with base-only spelling for XZR. The signed loads widen
to the selected vector lanes. The memory addresses depend on runtime
registers.
[Arm vector-plus-scalar LDNT1B](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=3066)

The [prefetch and non-temporal fixture](../tests/fixtures/aarch64-sve-prefetch-non-temporal.tsv)
contains 122 assembled forms and ten reserved encodings. Assemble column 3
with `llvm-mc -triple=aarch64-none-elf -mattr=+sve2 -show-encoding`.
A comparison against LLVM objdump 23.1.6 matched all 8,878 instructions in
a sweep of 16,032 distinct words spanning these opcode spaces, including
the whole-register displacement range and all scalar-immediate prefetch
displacements.

## SVE and SVE2 predicates

The SVE supplement decodes PTRUE and PTRUES patterns, PFALSE, PFIRST,
PNEXT, PTEST, and CNTP. Predicate AND, BIC, EOR, NAND, NOR, ORN, and ORR
preserve the governing predicate and the flag-setting variants. The
decoder displays the preferred MOV, MOVS, NOT, and NOTS aliases when the
encoded register fields agree. SEL retains its separate merge operand or
uses MOV with a merging governor when the destination equals that operand.

Scalar WHILELT, WHILELE, WHILELO, and WHILELS accept either W or X sources.
SVE2 adds scalar WHILEGT, WHILEGE, WHILEHI, WHILEHS, WHILEWR, and WHILERW.
The pointer-overlap forms take X sources. Register 31 in these scalar
operands displays the zero register. These are predicate values, so the
decoder emits no branch or address reference for them.

The [predicate corpus](../tests/fixtures/aarch64-sve-predicate.tsv) contains
391 distinct encodings and seven fixed-bit rejection cases. Assemble the
source column with LLVM MC 23.1.6 using
`-triple=aarch64 -mattr=+sve2p1 -show-encoding`. Pass the little-endian bytes
to the same tool with `-disassemble` to reproduce its preferred spellings
or rejected input. The fixtures vary element size, predicate registers,
governors, alias conditions, pattern values, and W/X sources. Native and
WASM replay also check every truncated tail in this corpus.
[Arm predicate operations](https://support.arm.com/documentation/ddi0487/mb/-Part-C-The-AArch64-Instruction-Set/-Chapter-C3-A64-Instruction-Set-Overview/-C3-9-Data-processing---SVE/-C3-9-6-Predicate-operations?lang=en)

The [predicate flow corpus](../tests/fixtures/aarch64-sve-predicate-flow.tsv)
checks 705 allocated encodings and seven reserved neighbors with the same LLVM
command. It covers both merging and zeroing forms of `BRKA` and `BRKB`, their
zeroing flag-setting forms, and partition propagation through `BRKN`, `BRKPA`,
and `BRKPB`. It also covers all first-fault register operations. SVE2.1 and
SME coverage includes every `PSEL` element/index combination, all eight
`WHILE` relations in predicate-pair and counter form, and counter initialization,
counting, and extraction. Counter `CNTP` uses all sixteen PN registers.
Counter `WHILE`, `PTRUE`, and `PEXT` use PN8–PN15. `WHILE` pairs start at
even registers. `PEXT` can
extract to a pair starting at any predicate register, including `p15, p0`.
The fixture checks every one- to three-byte truncation and the absence of
static branch and address operands.
An independent sweep of 196,608 neighboring words matched LLVM on 24,561
allocated forms and 968 reserved operands in these groups.
[Arm SVE partition examples](https://documentation-service.arm.com/static/6659c722876c8d213b7870d3#page=31) ·
[Arm first-fault encoding](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=3305) ·
[Arm SME predicate counters](https://learn.arm.com/insights/sme/).

## SVE comparisons and reductions

The [comparison and reduction corpus](../tests/fixtures/aarch64-sve-compare-reduce.tsv)
checks 836 allocated words and 142 unallocated controls. LLVM MC 23.1.6
reassembled every allocated input to its original word. The shared tests
check decoded text, exact bytes, all one- to three-byte truncations, and
the absence of navigation targets.

Integer comparisons distinguish same-width operands from a wide second
operand, and sign-extend the five-bit immediate independently of the
seven-bit unsigned immediate. Floating-point comparisons cover unordered
and absolute comparisons, FP16/FP32/FP64 elements, and literal zero. Scalar
widening sums use D registers. SVE2.1/SME2.1 quadword reductions use fixed
128-bit vector arrangements, and FADDA carries the same scalar register
as both its first operand and the initial accumulator.
[Arm SVE instruction encodings](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_A64_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/encodingindex.html)
[Arm SVE reduction examples](https://documentation-service.arm.com/static/6659c722876c8d213b7870d3#page=35)

The first 12,416-word comparison found 11,976 missing decoded rows. A
100,352-word sweep varied the governing and destination predicates, vector
and scalar operands, selectors, element sizes, and immediate fields. The
revised decoder matched LLVM objdump 23.1.6 on recognition and operands
throughout the sweep.

## SVE vector floating-point arithmetic and conversions

The [floating-point vector corpus](../tests/fixtures/aarch64-sve-float.tsv)
checks 912 allocated encodings and 316 unallocated controls. LLVM MC 23.1.6
reassembled each allocated row to the same word with
`-triple=aarch64-unknown-linux-gnu` and
`-mattr=+v9.7a,+sve2p2,+sme2p2,+fullfp16,+sve-b16b16,+faminmax,+sve-bfscale`.
The shared tests check file-order bytes, exact operands and status, every
truncated tail, and the absence of static navigation metadata.

Three-register arithmetic has separate FP16, FP32, FP64, and allocated BF16
forms. Merging arithmetic with an immediate selects the constant from the
opcode and selector bit. FTMAD repeats its destination as the first source
and accepts all eight coefficient indices. Conversion output distinguishes
source precision from destination precision, and the governing predicate
carries the encoded merging or zeroing suffix. Reserved sizes and fixed-bit
fields preserve raw bytes and consume a single A64 word.
[Arm SVE instruction encodings](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_A64_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/encodingindex.html)

`FABS` and `FNEG` accept H, S, and D elements with merging and zeroing
predication. The zeroing encodings require SVE2.2 or SME2.2 for execution.
The byte-element size is reserved for both mnemonics and both forms.
[Arm FABS](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=2473) ·
[Arm FNEG](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=2691)

A 131,072-word sweep of both sign operations varied the full element-size,
predication, governing-predicate, source, and destination fields. LLVM objdump
23.1.6 matched recognition and text for every word, including rejection of
32,768 reserved words.

A 19,328-word sweep varied vector registers, governing predicates, element
sizes, operation selectors, and fixed-bit fields. The baseline lacked 8,352
allocated decodings. The revised decoder agreed with LLVM objdump 23.1.6 on
recognition and operands for all swept words.

## FP8 conversions

Advanced SIMD widening selects the low or high half of a byte vector.
Narrowing from FP32 selects the low or high destination half, while
narrowing from FP16 selects either an 8-byte or 16-byte result. SVE2 narrowing
uses an even-aligned source pair. SME2 widening names an even-aligned
destination pair and distinguishes in-order and deinterleaved results.
SME2 narrowing takes an aligned pair of halfword vectors or an aligned
group of four single-precision vectors. Decode preserves the encoded register
groups and supplies no static references for these operands.

The [FP8 conversion corpus](../tests/fixtures/aarch64-fp8-conversions.tsv)
adds 108 assembled encodings and 16 reserved controls. LLVM MC and objdump
23.1.6 use `aarch64-unknown-linux-gnu` with `+fp8,+sve2,+sme2`.
An exhaustive sweep of the conversion encoding fields and the adjacent
unallocated SVE selector matched LLVM across 293,888 words, including 138,752
reserved words. The shared tests verify exact bytes, all short tails, and
the following branch's boundary in Decode and both reference scan modes.
[Arm Advanced SIMD encoding table](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=5129) ·
[Arm SVE2 encoding table](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=5061) ·
[Arm SME2 encoding table](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=4997)

## SVE vector and predicate permutations

The SVE supplement decodes `ZIP1/2`, `UZP1/2`, `TRN1/2`, and `REV`
for both Z and P registers. It also covers signed and unsigned vector
unpacking, predicate unpacking, single-register `TBL`, destructive `EXT`
and `SPLICE`, merging bit and element reversal, and `COMPACT` for word
and doubleword elements. `SEL` uses the merging `MOV` alias when its
second source equals the destination. F64MM adds quadword `ZIP1/2`,
`UZP1/2`, and `TRN1/2`.

SVE2 adds constructive `EXT` and `SPLICE`, two-register `TBL`, and
`TBX`. An adjacent Z register list can wrap from `z31` to `z0`.
Both forms of `EXT` reconstruct the unsigned eight-bit offset from two
fields. SVE2.2 adds byte and halfword `COMPACT` and the zeroing
`RBIT`, `REVB`, `REVH`, `REVW`, and `REVD` forms. Displaying an
instruction does not establish that the inspected processor implements
the extension.

The [permutation fixture](../tests/fixtures/aarch64-sve-permute.tsv) has
268 assembled examples and 14 fixed-bit and width boundary cases. Its
group headers record the feature flags for LLVM MC 23.1.6. Use
`-triple=aarch64-none-elf -mattr=FLAGS -show-encoding` for the source
column and `-disassemble` with the same target and feature flags for the
stored bytes. Native and WASM replay check exact text, byte preservation,
reference absence, and every truncated tail. An independent sweep varied bits
23 through 10 over four low-register patterns. LLVM MC matched all 17,516
outputs from this supplement among the 65,536 sampled words.
[LLVM encoding definitions](https://github.com/llvm/llvm-project/blob/main/llvm/lib/Target/AArch64/SVEInstrFormats.td)

## SVE2 bitwise and saturating narrow operations

The [bitwise and narrow corpus](../tests/fixtures/aarch64-sve2-bitwise.tsv)
records 252 LLVM MC 23.1.6 encodings and 12 unallocated fields. It covers the
six ternary bitwise operations, every XAR rotation for byte, halfword, word,
and doubleword elements, and both interleaved XOR forms. BDEP, BEXT, and BGRP
use the separate BitPerm feature. PMULLB and PMULLT cover byte and word inputs
in SVE2 and doubleword inputs with a quadword destination in PMULL128.
SQXTNB/T, UQXTNB/T, and SQXTUNB/T preserve the two operand widths. The shared
native and WASM fixture checks exact text and bytes, absent branch and reference
metadata, and truncation at each short length.
[Arm SVE2 overview](https://developer.arm.com/-/media/Arm%20Developer%20Community/PDF/102340_0001_02_en_introduction-to-sve2.pdf)
[Arm XAR](https://developer.arm.com/documentation/ddi0602/2022-12/SVE-Instructions/XAR--Bitwise-exclusive-OR-and-rotate-right-by-immediate-?lang=en)
[Arm BEXT](https://developer.arm.com/documentation/ddi0602/2025-12/SVE-Instructions/BEXT--Gather-lower-bits-from-positions-selected-by-bitmask-?lang=en)

## SVE2 integer widening, narrowing, and shifts

The [integer corpus](../tests/fixtures/aarch64-sve2-widening.tsv) covers
87 mnemonics. Its 2,383 LLVM MC 23.1.6 encodings include vector add,
subtract, absolute difference, multiply and accumulate with widened
results, high-half narrowing arithmetic, and add/subtract with carry.
It checks all immediate values for widening left shifts, plain and
saturating narrowing right shifts, and equal-width shift-and-insert
and shift-and-accumulate operations. LLVM MC separately rejects all
283 reserved controls in this corpus. They retain their raw four-byte
rows. The shared native and WASM fixture also checks the one-, two-,
and three-byte tails and the absence of branch and reference metadata.
[Arm SVE2 widening and narrowing overview](https://developer.arm.com/-/media/Arm%20Developer%20Community/PDF/102340_0001_01_en_introduction-to-sve2.pdf#page=18)

## SVE indexed arithmetic

Indexed floating-point, integer, and complex multiply and accumulate forms
render the vector element or group selected within each 128-bit segment.
The register and index fields share bits. In non-widening halfword forms
the highest index bit shares the size selector. Widening forms use separate
destination and source widths and take the lowest index bit from the opcode
field. Complex forms display the rotation and dot products retain the input
lane width alongside the wider accumulator. These encodings have no static
branch or address operands.
[Arm FMLA](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=2616) ·
[Arm FCMLA](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=2508) ·
[Arm SQRDMULH](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=3545) ·
[Arm FDOT](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=2555)

The [indexed arithmetic fixture](../tests/fixtures/aarch64-sve-indexed.tsv)
contains 238 assembled examples and nine reserved width selectors. It covers
zero and maximum lane indices, restricted indexed register ranges, all four
rotations, and exact byte preservation for incomplete words. The fixture
header gives the LLVM MC 23.1.6 assembly flags for column 3. A sweep of 98,304
words through the native CLI matched all 16,896 in-scope indexed decodes
against LLVM objdump 23.1.6. The sweep varied all opcode and indexed-operand
fields in the two major groups and used three pairs of vector registers.
The shared portable replay exercises the fixture and the browser viewport
checks representative floating-point, complex, widening, BF16, and dot
product instructions.

## SVE immediate arithmetic and complex addition

ADD, SUB, SUBR, and saturating add and subtract use an unsigned byte and
allow a shift by eight for halfword and wider elements. A shifted immediate
of zero keeps the explicit `lsl #8` so it can be reassembled to the same
word. The shift is reserved for byte elements. MUL, SMAX, and SMIN sign
extend the immediate. UMAX and UMIN retain the unsigned value. CADD and
SQCADD repeat the destination register as the first source and display
either a 90- or 270-degree rotation.
[Arm ADD immediate](https://www.scs.stanford.edu/~zyedidia/arm64/add_z_zi.html) ·
[Arm MUL immediate](https://www.scs.stanford.edu/~zyedidia/arm64/mul_z_zi.html) ·
[Arm CADD](https://www.scs.stanford.edu/~zyedidia/arm64/cadd_z_zz.html) ·
[Arm SQCADD](https://www.scs.stanford.edu/~zyedidia/arm64/sqcadd_z_zz.html)

The [immediate fixture](../tests/fixtures/aarch64-sve-immediate-arithmetic.tsv)
checks 552 LLVM MC 23.1.6 encodings and 54 reserved selectors. The
[complex addition fixture](../tests/fixtures/aarch64-sve-complex-add.tsv)
checks 48 encodings and 41 neighboring words. Native and WASM replay check
truncation and the aligned and bytewise reference boundaries. LLVM objdump
agrees on all 565,248 immediate operand combinations and 16,384 complex-add
register and rotation combinations after normalizing number spelling.

## SVE unpredicated vector multiply and dot products

Integer multiply and multiply-high instructions retain the element width.
`PMUL` uses byte elements. `CMLA`, `CDOT`, and `SQRDCMLAH` display the
encoded rotation. Four-way integer dot products use byte inputs with
word accumulators or halfword inputs with doubleword accumulators.
Two-way integer and BF16 dot products use halfword inputs and word
accumulators. `USDOT` takes unsigned and signed byte inputs. The BF16
widening multiply-add and multiply-subtract forms distinguish the bottom
and top elements. These instructions carry no static address operands.
[Arm PMUL](https://www.scs.stanford.edu/~zyedidia/arm64/pmul_z_zz.html) ·
[Arm CMLA](https://www.scs.stanford.edu/~zyedidia/arm64/cmla_z_zzz.html) ·
[Arm CDOT](https://www.scs.stanford.edu/~zyedidia/arm64/cdot_z_zzz.html) ·
[Arm SVE instruction index](https://www.scs.stanford.edu/~zyedidia/arm64/sveindex.html)

The [vector arithmetic fixture](../tests/fixtures/aarch64-sve-vector-multiply.tsv)
checks 243 LLVM MC 23.1.6 encodings across 81 opcode, width, and rotation
combinations and 12 unallocated neighbors. The native and WASM replay
checks exact instruction text, one- to three-byte truncation, and aligned
and bytewise reference scanning past the arithmetic instructions. The
fixture header records the LLVM feature flags. LLVM objdump matched all
2,654,208 register tuples across those combinations. A separate 4,608-word
selector sweep confirmed that adjacent words retain their previous Decode
output.

The [floating-point vector fixture](../tests/fixtures/aarch64-sve-fp-vector-multiply.tsv)
adds 39 FP16 and FP8 encodings and 21 unallocated neighbors. It checks the
half- and single-precision FDOT accumulators, the even and odd source elements
for FMLALB/T and FMLSLB/T, and all four element selections for FMLALL.
LLVM objdump agrees on all 425,984 register combinations. These forms
preserve the encoded operands independently of execution mode.
[Arm FP16 FDOT](https://www.scs.stanford.edu/~zyedidia/arm64/fdot_z_zzz.html) ·
[Arm FP8 FDOT](https://www.scs.stanford.edu/~zyedidia/arm64/fdot_z_zz8z8.html) ·
[Arm FP8 FMLALLBB](https://www.scs.stanford.edu/~zyedidia/arm64/fmlallbb_z32_z8z8z8.html)

## SVE and Advanced SIMD matrix multiply-accumulate

`FMMLA` uses identical source and destination element sizes in the two SVE
forms. The integer matrix instructions widen byte inputs to 32-bit results.
`BFMMLA` takes BF16 sources and accumulates into 32-bit floating-point
elements. SVE uses scalable Z registers. The Advanced SIMD encodings use
128-bit V registers with fixed arrangements. None of these instructions
has a static branch or address operand.
[Arm FMMLA](https://support.arm.com/documentation/ddi0596/2021-03/SVE-Instructions/FMMLA--Floating-point-matrix-multiply-accumulate-) ·
[Arm A-profile architecture feature names](https://documentation-service.arm.com/static/68da532186b96e39e38c318c#page=43)

The [matrix fixture](../tests/fixtures/aarch64-matrix-multiply.tsv) checks 50
LLVM MC 23.1.6 encodings across the ten forms and 22 neighboring words that
LLVM objdump does not recognize. Assemble the source column with
`-triple=aarch64-none-elf -mattr=+sve,+f32mm,+f64mm,+i8mm,+bf16 -show-encoding`.
The shared native and WASM replay checks exact text, each one- to three-byte
truncation, and F6 alignment past valid and undecoded extension words.
An independent LLVM objdump comparison checked all 327,680 register tuples.
A separate sweep varied the surrounding selector bits over 24,576 words
and matched LLVM on matrix instruction recognition and exact operand text.

## SME matrix and streaming-length instructions

The predicated outer products display the tile width, both source-vector
widths, and both predicates independently. The decoded forms include
floating-point, BF16, binary, signed, unsigned, and mixed-signedness
arithmetic. The decoder rejects unallocated tile numbers and FP8 subtract
selectors. `ADDHA` and `ADDVA` name the row or column direction and retain
both predicates. [Arm SME instruction guide](https://developer.arm.com/community/arm-community-blogs/b/architectures-and-processors-blog/posts/arm-scalable-matrix-extension-introduction-p2)

Tile moves and predicated loads and stores show the horizontal or vertical
slice, W12–W15 selector, and immediate element from byte through quadword.
`LDR` and `STR` show the ZA array-vector number and its vector-length-scaled
memory displacement. All these memory operands depend on runtime state.
`ZERO` uses the architectural tile aliases. `RDSVL`, `ADDSVL`, and
`ADDSPL` retain the signed six-bit multiplier and distinguish SP from
the zero-register encoding.

The [matrix fixture](../tests/fixtures/aarch64-sme.tsv) contains 216
LLVM MC 23.1.6 encodings and 12 reserved words. Its header records the
assembly flags. The shared corpus verifies the instruction bytes,
decoded operands, and truncation at each short length. A sweep of 107,456
words through the native CLI matched 21,938 in-scope instructions against
LLVM objdump with the same flags. It covers all ZERO masks and varies
tile numbers, reserved selectors, predicates, sizes, and register indices.

### ZT0 lookup and transfers

`LUTI2` and `LUTI4` retain the encoded segment index and one-, two-, or
four-vector destination. The SME2.1 strided forms enumerate registers at
intervals of eight for a pair or four for a quad and preserve the encoded
bank. SME_LUTv2 adds four byte destinations with an aligned source pair and
`MOVT` from a vector register with a vector-length-scaled segment. `LDR` and
`STR` retain the X or SP base. The two debug-only scalar `MOVT` forms retain
the byte offset and XZR.
These instructions do not yield static memory or branch targets.
[Arm SME instruction descriptions](https://documentation-service.arm.com/static/6526e1bd9e189a266cef8412#page=301) ·
[Arm SME2.1 strided groups](https://learn.arm.com/learning-paths/mobile-graphics-and-gaming/luti/08_additional_luti_features/) ·
[Arm FEAT_SME_LUTv2](https://documentation-service.arm.com/static/668bf39069e89f01e39c46dd#page=136).

The [lookup fixture](../tests/fixtures/aarch64-sme-lookup.tsv) includes 213
LLVM MC 23.1.6 encodings and 19 reserved words confirmed by LLVM objdump.
It checks exact instruction text, preserved bytes, absence of false address
metadata, and truncation at each short length in native and WASM replay.
A 48,140-word sweep varied the operand and reserved fields and matched all
18,112 in-scope LLVM lookup and transfer rows.

### Vector tables, matches, and histograms

The FEAT_LUT forms name their SIMD or SVE table registers and the encoded
segment of the index vector. A two-register halfword table starts at any
register and wraps from 31 to 0. The SVE single-table halfword `LUTI4` has a
distinct encoding and requires a vector length of at least 256 bits at runtime.
[Arm Advanced SIMD LUTI2](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=1637) ·
[Arm Advanced SIMD LUTI4](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=1639) ·
[Arm SVE LUTI2](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=3132) ·
[Arm SVE LUTI4](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=3134).

The neighboring SVE2 families retain distinct operand shapes. `MATCH` and
`NMATCH` take byte or halfword vectors and write a predicate. `HISTCNT`
writes a predicated word or doubleword vector. `HISTSEG` writes an
unpredicated byte vector. The decoder diagnoses reserved selectors only
inside the confirmed instruction families.
[Arm SVE2 match encodings](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=3197) ·
[Arm SVE2 histogram encodings](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=2746).

The [vector table and match fixture](../tests/fixtures/aarch64-vector-lookup-and-match.tsv)
contains 256 LLVM MC 23.1.6 encodings across the lookup, match, and histogram
forms and one adjacent `SDOT`, plus 17 LLVM objdump-verified reserved words.
The shared tests check bytes, text, truncation, and the absence of static
reference metadata. A 61,823-word sweep matched all 10,152 in-scope LLVM
instructions. It also checked 5,860 newly identified reserved encodings and
45,811 unchanged neighbors.

## Memory tagging

The [memory-tagging corpus](../tests/fixtures/aarch64-mte.tsv) covers 70
LLVM MC encodings for MTE and MTE2. It checks ADDG, SUBG, IRG, GMI, SUBP,
SUBPS and its CMPP spelling, LDG, STG, ST2G, STZG, STZ2G, STGP, LDGM,
STGM, and STZGM. It distinguishes SP from XZR in their separate operand
roles and checks the scaled displacements and writeback modes at both
ends of their ranges. Code mode preserves four-byte alignment and
carries no static address or branch target for these forms. Every row
also checks the original bytes and each truncated instruction length.
[Arm Memory Tagging Extension whitepaper](https://developer.arm.com/-/media/Arm%20Developer%20Community/PDF/Arm_Memory_Tagging_Extension_Whitepaper.pdf?la=en&revision=ef3521b9-322c-4536-a800-5ee35a0e7665)

## Advanced SIMD and SVE cryptographic instructions

The [cryptographic corpus](../tests/fixtures/aarch64-crypto.tsv) checks
285 positive encodings and 36 neighboring negative controls. Advanced
SIMD SHA3 includes all 64 XAR rotation immediates, and SM3 exercises all
four vector-lane indices. CRC32 and CRC32C check byte, halfword, word, and
doubleword input, with W-register accumulator and destination throughout.
[Arm A64 instruction set overview](https://developer.arm.com/-/media/Files/pdf/graphics-and-multimedia/ARMv8_InstructionSetOverview.pdf#page=44)

The SVE fixture checks the destructive registers on AESE, AESD, AESMC,
AESIMC, and SM4E, the three registers on SM4EKEY and RAX1, and the separate
SVE_AES2 variants. The latter cover two- and four-register AES groups and
every indexed key lane, plus two-register wide polynomial multiply and
multiply-accumulate results. Register-group alignment and fixed encoding
bits prevent neighboring words from appearing as valid operations.
A native CLI sweep compared 18,432 words from the Advanced SIMD crypto
and SVE crypto encoding spaces with LLVM objdump 23.1.6. All 6,088 rows
recognized as a covered mnemonic by either decoder matched after
normalizing immediate radix. The shared fixtures check bytes, operands,
and truncation at each short length. These instructions create no static
branch or memory references.
[Arm SVE2 introduction](https://developer.arm.com/-/media/Arm%20Developer%20Community/PDF/102340_0001_02_en_introduction-to-sve2.pdf?revision=b208e56b-6569-4ae2-b6f3-cd7d5d1ecac3#page=17)

## Reproduce the corpus

The [baseline and extension fixture](../tests/fixtures/aarch64-decode.tsv)
contains family, bytes in file order, LLVM source, and exact expected
hiewbie text. Assemble column 3 with LLVM MC 23.1.6, target
`aarch64-unknown-linux-gnu`, options `-show-encoding` and
`-mattr=+v8.6a,+aes,+sha2,+crc,+lse,+pauth,+bti,+mte,+sve2,+sme`.
The [PC-relative fixture](../tests/fixtures/aarch64-pc-relative.tsv) uses
column 5 as LLVM source, the same target, and `-show-encoding`. Enable
`+pauth-lr` for the signing-site rows. Its independent
PC and expected target columns exercise branch limits, page transitions,
literal load sizes, unaligned inspection, and checked 64-bit boundaries.
The [generated ELF fixture](../tests/fixtures/aarch64_images.rs) reuses the
same architectural byte order in both ELF variants and encodes a zero-fill
target separately from a backed target. The shared native and WASM branch
fixture covers truncated raw destinations, a misaligned address, the last
aligned word in the 64-bit address space, and ELF64 zero-fill, split and
overlapping mappings in both data byte orders. Mach-O and packaged Chromium
regressions exercise separate file-backed and raw paths.

The supplemental encodings were independently checked using Arm instruction
semantics and LLVM MC output across operands, widths, patterns, signed
displacements and reserved neighbors. No external decoder or ISA table was
incorporated. The reviewed disarm64 0.2.0 release points to generated input
from a binutils-derived extractor. Provenance of the generated production
tables requires resolution before adoption for wider coverage.
[Arm SVE guide](https://developer.arm.com/-/media/Arm%20Developer%20Community/PDF/SVE%20programmers%20guide/102476_0001_00_en_introduction-to-sve.pdf)
[disarm64 0.2.0](https://docs.rs/crate/disarm64/0.2.0)
[Extractor](https://github.com/kromych/opcodes-lab)
