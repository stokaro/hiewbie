# AArch64 text assembly

The portable [assembly API](../crates/hiewbie-core/src/assembly.rs) takes a
source line, instruction mode, instruction byte order, actual instruction
address, and symbol resolver. For AArch64 it returns a single candidate of
four bytes in little-endian A64 instruction order. The address must be a
multiple of four. In an object file the distance from the start of the section
must be one. An explicit big-endian instruction profile is unsupported.
An ELF image may store its headers and data in either byte order.
See section B2.9.2 of the [Arm Architecture Reference Manual](https://developer.arm.com/documentation/ddi0487/latest).

The editor core obtains the current address from a file-backed image mapping
or from the checked raw base plus file offset. Executable symbols are resolved
on demand and refer to the inspected image. Obtaining candidate bytes leaves
the cursor, document bytes, pending patches, generation, and undo and redo
history intact. The native [Decode assembler](commands.md#decode-assembler)
uses the same core for review and application.

## Input

- Enter one ASCII instruction of up to 256 bytes. Mnemonics, registers, and
  fixed operand names are case-insensitive. A semicolon introduces a trailing
  comment. Directives, local label definitions, macros, and multiple source
  lines are unsupported.
- Use hexadecimal numbers by default. The `0x` prefix and `h` suffix also
  select hexadecimal. Use `t` for decimal. A number may include the HIEW
  backtick separator, as in ``00000001`40002028``. Use a leading `#` for ordinary
  immediate operands.
- Use an absolute address for a direct branch, ADR or ADRP, or a literal load.
  For example, `b 140002028` at `140001ff8` emits `0C 00 00 14`. An optional
  `#` leaves its meaning unchanged. `VA` or a dot marks a virtual address. The
  editor gives a plain number the [meaning of the rows](commands.md#numbers-in-the-assembler),
  which is a file offset in Edit. PC-relative
  displacements use the current instruction address. ADRP uses the difference
  between the target and instruction 4 KiB pages.
- Use the symbol name directly or prefix it with `@` to force name lookup,
  even for a name that looks like a hexadecimal number. Symbol spelling is
  case-sensitive. An expression may add or subtract numeric terms, as in
  `ldr q9, @Table-4`. `$` is the address of the instruction, and `$1` to `$8`
  are the [bookmarks](commands.md#bookmarks-in-the-assembler). Unknown names, overflow, misalignment, and values beyond
  the selected field range return errors.
- Register choices include `w0`–`w30` and `x0`–`x30`, `wsp` and `sp`
  for stack pointer forms, `wzr` and `xzr` for zero register forms, and
  `fp` and `lr` as aliases for `x29` and `x30`. Memory operands use
  brackets, optional `!` for pre-index writeback, and a trailing immediate
  for post-index writeback. Vector operands require their element suffix
  where applicable.

## Supported families

| Family | Encoded forms |
| --- | --- |
| A64 control flow and literal addresses | B, BL, B.cond, CBZ/CBNZ, TBZ/TBNZ, BR/BLR/RET, ADR/ADRP, literal LDR to W/X/S/D/Q, literal LDRSW, literal PRFM with a named cache operation or a five-bit `#` immediate |
| A64 integer arithmetic | MOV and MOVZ/MOVN/MOVK, ADD/SUB and their flag-setting forms, CMP/CMN, NEG/NEGS, MUL/MADD/MSUB/MNEG, SDIV/UDIV, and signed and unsigned long and high multiply |
| A64 bit operations | AND/ANDS/ORR/EOR/TST, BIC/BICS/ORN/EON/MVN, immediate and register LSL/LSR/ASR/ROR, explicit LSLV/LSRV/ASRV/RORV, RBIT, REV/REV16/REV32/REV64, CLZ, and CLS |
| Integer extensions | FEAT_CRC32 CRC32 and CRC32C with B/H/W/X inputs. FEAT_CSSC ABS, CTZ, CNT, and SMAX/SMIN/UMAX/UMIN with register or immediate operands |
| Carry and conditional operations | ADC/ADCS, SBC/SBCS, NGC/NGCS, conditional selects CSEL/CSINC/CSINV/CSNEG, aliases CINC/CINV/CNEG/CSET/CSETM, and CCMP/CCMN with a register or five-bit immediate and a four-bit NZCV immediate |
| Bitfields and extract | BFM/SBFM/UBFM, BFC/BFI/BFXIL, SBFIZ/UBFIZ/SBFX/UBFX, sign and zero extension aliases SXTB/SXTH/SXTW and UXTB/UXTH/UXTW, and EXTR |
| A64 integer and FP/Advanced SIMD memory | LDR/STR and LDUR/STUR with W/X and SIMD&FP B/H/S/D/Q, integer byte and halfword transfers, LDRSB/SH/SW and corresponding unscaled forms, unprivileged LDTR/STTR including byte and halfword transfers and LDTRSB/SH/SW, LDP/STP, LDPSW, and LDNP/STNP |
| Address-based prefetch | PRFM with a scaled immediate or register offset, PRFUM with a signed byte displacement, and FEAT_RPRFM RPRFM with an X range register and a base register |
| Armv8-A synchronization | LDAR/STLR, LDXR/LDAXR, and STXR/STLXR in byte, halfword, word, and doubleword widths. LDXP/LDAXP and STXP/STLXP for pairs of words or doublewords. CLREX, WFE, WFI, SEV, SEVL, and YIELD |
| A64 system and exception | Named and numeric MRS/MSR and MRRS/MSRR, immediate MSR and PSTATE aliases, numeric SYS/SYSL/SYSP, the pinned SYS and TLBIP aliases, HINT and its named forms, WFET/WFIT, DMB/DSB/ISB, DSB nXS, SB/SSBB/PSSBB, BRK/SVC/HVC/SMC/HLT, DCPS1/2/3, UDF, ERET, and DRPS |
| Scalar FP | FMOV from a matching H/S/D register or an encodable decimal constant, FABS/FNEG/FSQRT, FRINTN/P/M/Z/A/X/I, FADD/FSUB/FMUL/FDIV/FMAX/FMIN/FMAXNM/FMINNM/FNMUL, FMADD/FMSUB/FNMADD/FNMSUB, FCMP/FCMPE, FCCMP/FCCMPE, FCSEL, and FCVT between distinct H/S/D widths |
| Scalar FP and integer conversion | SCVTF/UCVTF, FCVTNS/NU/PS/PU/MS/MU/AS/AU/ZS/ZU, scaled SCVTF/UCVTF/FCVTZS/FCVTZU, FEAT_JSCVT FJCVTZS, and bitwise FMOV transfers between general and FP registers or an upper D lane |
| Advanced SIMD integer arithmetic | Same-width integer register arithmetic, register shifts, signed and unsigned comparisons and comparison with zero, saturation, doubling multiply high, polynomial byte multiply, pairwise add/min/max, widening pairwise add and accumulate, reductions across lanes, and the 2S/4S URECPE and URSQRTE estimates |
| Advanced SIMD floating-point | FP16, FP32, and FP64 same-width arithmetic, fused multiply-add/subtract, reciprocal and square-root operations, comparisons with a register or zero, rounding, pairwise add/min/max, min/max across lanes, and vector FMOV immediates. Includes the H/S/D scalar SIMD forms and the S/D FEAT_FRINTTS forms listed in the fixtures, and vector FEAT_FAMINMAX |
| Advanced SIMD conversions | FCVTN/FCVTN2 and FCVTL/FCVTL2 between FP16/FP32 or FP32/FP64, FCVTXN and FCVTXN2 from FP64 to FP32, FEAT_BF16 BFCVT and BFCVTN/BFCVTN2, H/S/D vector integer conversions with the scalar rounding choices, and the Advanced SIMD FEAT_FP8 widening and narrowing forms |
| Advanced SIMD integer modified immediates | MOVI, MVNI, ORR, and BIC with allowed byte values, lane shifts, and D/2D MOVI byte masks |
| Advanced SIMD indexed arithmetic | Integer multiply, widening and saturating multiply/accumulate, scalar and vector floating-point multiply/accumulate, FP16 widening, complex FCMLA, and indexed integer, BF16, and FP8 dot and multiply-accumulate forms |
| Advanced SIMD integer width changes and immediate shifts | ADDL/ADDW, SUBL/SUBW, ABAL/ABDL, widening multiply and accumulate, PMULL, ADDHN/SUBHN and rounding variants, XTN and saturating narrows, signed/unsigned widening shift and extend aliases, narrowing right shifts, and same-width immediate shifts and inserts |
| Advanced SIMD transfers and permutes | DUP, INS, UMOV, SMOV, and MOV aliases, vector AND/BIC/ORR/ORN/EOR/BSL/BIT/BIF/NOT/MVN, byte CNT and RBIT, EXT, TBL/TBX, ZIP1/2, UZP1/2, TRN1/2, and REV16/32/64 |
| Advanced SIMD structure memory | LD1–LD4 and ST1–ST4 for full vectors and individual lanes, and LD1R–LD4R replicate loads |
| Atomic memory operations | FEAT_LSE CAS, CASP, SWP and all eight load/update and store-only operations, FEAT_LSE128 LDCLRP/LDSETP/SWPP, and the FEAT_LSUI unprivileged compare-and-swap, swap, add/clear/set and exclusive operations |
| Armv8 and later extensions | Pointer Authentication stack hints and authenticated branch/return/load forms, BTI, MTE IRG/STG, and HBC BC.cond |
| SVE | PTRUE, WHILELO/WHILELT, unpredicated vector ADD/SUB, and same-size single-register contiguous LD1B/H/W/D and ST1B/H/W/D with signed MUL VL offsets |
| Cryptographic and polynomial operations | Advanced SIMD AES, SHA-1, SHA-256, SHA-512, SHA-3, SM3 and SM4. SVE AES and SM4, RAX1, PMUL, PMULLB/PMULLT, and FEAT_SVE_AES2 grouped AES and PMULL/PMLAL |
| Matrix multiply-accumulate | Advanced SIMD and SVE SMMLA, UMMLA, USMMLA and BFMMLA, plus SVE FMMLA for .S and .D |
| SVE2 bitwise and narrowing | EOR3, BCAX, BSL, BSL1N, BSL2N, NBSL, XAR, EORBT/EORTB, BEXT/BDEP/BGRP, and signed, unsigned and signed-to-unsigned SQXTN/UQXTN/SQXTUN bottom and top forms |
| SME | SMSTART/SMSTOP with optional SM or ZA selector |

The SVE AES and SM4 destructive forms require the destination as the first
source. FEAT_SVE_AES2 grouped AES accepts a braced list or range of two or
four consecutive Z registers aligned to its group size. The first source
must be the same group, and the key uses a Q lane index from 0 to 3. SVE
multi-vector PMULL and PMLAL use an aligned pair of Q destinations and
two D sources. SVE XAR uses matching element widths and the same register
as destination and first source. Its bare rotation count is decimal, from
one through the element width, as shown in Decode.
[Arm cryptographic instructions](https://support.arm.com/documentation/100076/0100/A64-Instruction-Set-Reference/A64-Cryptographic-Algorithms/A64-Cryptographic-instructions)

The forms above have fixed explicit operands. MOV chooses one legal
MOVZ, MOVN, or ORR immediate form. An address too far for ADR returns an error.
Conditional-select aliases invert the supplied condition and reject AL and NV.
Bitfield aliases require a nonempty field wholly within the register width.
Extension aliases accept the canonical W source and the destination width
specified for the instruction. These aliases emit one word. See the
[Arm A64 general instruction reference](https://support.arm.com/documentation/100076/0100/A64-Instruction-Set-Reference/A64-General-Instructions?lang=en).

Long multiplies take W inputs and an X result and accumulator. High
multiplies take X inputs. CRC variants use W for the result and accumulator
and select the last register width from the mnemonic suffix. Explicit
variable shifts take a register as the shift amount. BIC, BICS, ORN, and EON
accept either a shifted register or an immediate whose complement encodes as
a logical bitmask. For CSSC immediate minimum and maximum, signed operands
use the range −128 to 127 and unsigned operands use 0 to 255. See the [A64
register data-processing encodings](https://support.arm.com/documentation/ddi0602/2025-09/Index-by-Encoding/Data-Processing----Register)
and [Arm CSSC immediate bounds](https://support.arm.com/documentation/ddi0487/maa/-Part-C-The-AArch64-Instruction-Set/-Chapter-C3-A64-Instruction-Set-Overview/-C3-5-Data-processing---immediate/-C3-5-2-Integer-minimum-and-maximum--immediate-).

Scalar floating-point arithmetic takes matching H, S, or D registers.
Half-precision arithmetic requires FEAT_FP16. FCVT supports all six
cross-precision pairs, including the base half-precision conversion forms.
FCMP and FCMPE accept a matching register or `#0.0`. FCCMP and FCCMPE
accept a four-bit NZCV immediate and a condition. FMOV's modified immediate
accepts decimal floating-point values such as `#0.125` and `#-31.0` when
they fit the encoded exponent and four fraction bits.
[Arm scalar FP instructions](https://support.arm.com/documentation/ddi0602/2021-06/SIMD-FP-Instructions)

Scalar integer/FP conversions accept W/X and H/S/D with the integer and FP
operands in the order defined by the mnemonic. They also accept two scalar
SIMD&FP registers of matching width. FEAT_FPRCVT adds unscaled conversions
with different widths and an S or D integer operand. Half-precision forms
follow their documented feature requirements. The optional fixed-point
`#fbits` operand is available for SCVTF, UCVTF, FCVTZS, and FCVTZU and
must be between one and the integer operand width, inclusive. For example,
`fcvtzu x11, h19, #64t` encodes 64 fractional bits. FJCVTZS takes W and D.
Bitwise FMOV accepts W with S, X with D, W or X with H, and X with
`Vn.D[1]`, in either direction.
[Arm fixed-point conversion syntax](https://support.arm.com/documentation/dui0801/l/A64-Floating-point-Instructions/SCVTF--scalar--fixed-point---A64-) ·
[Arm FEAT_FPRCVT](https://support.arm.com/documentation/ddi0487/maa/-Part-A-Arm-Architecture-Introduction-and-Overview/-Chapter-A2-A-profile-Architecture-Extensions/-A2-3-Armv9-A-architecture-extensions/-A2-3-7-The-Armv9-6-architecture-extension)

Advanced SIMD transfers use register arrangements such as `V0.8H` and
zero-based decimal lane selectors such as `V1.B[15]`. DUP broadcasts a
general register or selected element. INS replaces one selected lane.
General inputs use W for B/H/S elements and X for D. UMOV reads a lane
without sign extension. SMOV requires a wider general destination. The
vector MOV alias copies the whole 64-bit or 128-bit register arrangement.
An EXT index follows the normal integer immediate syntax. TBL and TBX
accept one to four consecutive `.16B` table registers, as a braced list or
range, with V0 following V31. The bitwise forms, CNT, RBIT, and EXT take
matching byte arrangements. Reverse groups must contain at least two
elements.
[Arm Advanced SIMD and floating-point instruction descriptions](https://support.arm.com/documentation/ddi0487/mb/-Part-C-The-AArch64-Instruction-Set/-Chapter-C7-A64-Advanced-SIMD-and-Floating-point-Instruction-Descriptions)

Precision-changing Advanced SIMD conversions require a full 128-bit wide
register and the selected 64-bit half of the narrow register. For example,
`fcvtl2 v0.4s, v17.8h` reads the upper four H lanes and
`fcvtn2 v0.8h, v17.4s` writes the upper four H lanes. Scalar FCVTXN requires
S from D, and scalar BFCVT requires H from S. The vector SCVTF, UCVTF, FCVTZS,
and FCVTZU scaled forms take matching arrangements and one through the element
width fractional bits, using the normal HIEW integer notation. Advanced SIMD
FP8 narrowing consumes two matching source arrangements. The FP16 forms
write an 8B or 16B destination with FCVTN, and the FP32 forms use FCVTN for
8B and FCVTN2 for 16B. FP8 widening takes an 8B or 16B source according to
the lower or upper mnemonic and produces an 8H destination.
[Arm fixed-point conversion](https://documentation-service.arm.com/static/6245c734b059dc5ff9a8bdab#page=1413) ·
[Arm A64 SIMD and floating-point instructions](https://support.arm.com/documentation/ddi0602/2021-06/SIMD-FP-Instructions)

MOVI, MVNI, ORR, and BIC take an eight-bit modified immediate where the
arrangement permits it. MOVI accepts byte arrangements and 64-bit masks in
D or 2D with each byte equal to 0x00 or 0xff. Halfword and word forms accept
LSL by an allowed byte multiple. Word MOVI and MVNI also accept MSL by 8 or
16. Bare LSL and MSL counts in this instruction class are decimal, matching
Decode output. An explicit radix is also accepted.
[Arm MOVI encoding](https://documentation-service.arm.com/static/5f3fa899428f7a6b3328fd44#page=935)

Indexed forms accept a decimal lane index, as in `fmla h3, h29, v9.h[7]`,
or a group for the applicable dot product, as in
`fdot v3.2s, v29.4h, v9.2h[3]`. Some encodings use part of the source
register field for the lane. For example, FP16 FMLA indices address V0
through V15, while FP32 FMLA can use all 32 vector registers. Indexed
FCMLA uses the index of a complex pair and accepts rotations of 0, 90, 180,
or 270 degrees. Other indexed forms use the arrangement, field widths,
and source half required by the instruction.
[Arm FMUL by element](https://www.scs.stanford.edu/~zyedidia/arm64/fmul_advsimd_elt.html)

Advanced SIMD integer arithmetic requires matching register arrangements for
same-width operands. Scalar forms take B, H, S, or D where the operation
defines that width. Signed and unsigned comparison aliases such as CMLT
and CMLO exchange the input registers when the third operand is a register.
The comparison-with-zero forms require `#0`. Scalar ADDP takes D and
`.2D`. ADDV and the min/max reductions return one element of the source
width. SADDLV/UADDLV return an element twice as wide. These reductions
accept B and H vectors and `.4S`. Pairwise widening preserves the vector
width, halves the lane count, and doubles the element width, including
`.2S` to `.1D`.
[Arm SIMD instruction index](https://support.arm.com/documentation/ddi0602/2021-06/SIMD-FP-Instructions)

Widening operations produce elements of twice the source width. The
suffix `2` selects the upper source half for long operations and the upper
destination half for narrowing operations. ADDW/SUBW take one input
already at the result width. Saturating scalar multiply-long takes H or S
sources. PMULL takes byte vectors or D elements. The D forms use a
`.1Q` result and require the PMULL feature.
[Arm long polynomial multiply](https://support.arm.com/documentation/ddi0596/2020-12/SIMD-FP-Instructions/PMULL--PMULL2--Polynomial-Multiply-Long-?lang=en)

A left shift accepts zero through one less than the lane width. A right
shift accepts one through the lane width. Widening left shifts use the
source width and narrowing right shifts use the destination width.
SHLL/SHLL2 shift by exactly one source element width. SXTL/SXTL2 and
UXTL/UXTL2 are zero-shift aliases of SSHLL/SSHLL2 and USHLL/USHLL2.
[Arm narrowing right shifts](https://www.scs.stanford.edu/~zyedidia/arm64/shrn_advsimd.html)
[Arm widening left shifts](https://www.scs.stanford.edu/~zyedidia/arm64/sshll_advsimd.html)

A structure transfer accepts a braced list or range of consecutive V
registers. Lists wrap from V31 to V0 and all registers use the same
element suffix. A decimal lane index follows the braces for single-lane
forms, as in `ld3 {v30.b-v0.b}[15], [sp], #3`. Use a bracketed X or SP
base, optionally followed by an X register or the exact post-index byte
count. For full-vector forms the count covers all vector bytes. For
single-lane and replicate transfers it covers one element per register.
[Arm multiple-structure loads](https://www.scs.stanford.edu/~zyedidia/arm64/ld1_advsimd_mult.html)
[Arm single-lane loads](https://www.scs.stanford.edu/~zyedidia/arm64/ld2_advsimd_sngl.html)

Scale follows the memory element width. For example, LDPSW takes two X
destinations but scales its displacement by four. LDTR/STTR use a signed
unscaled byte displacement. LDNP/STNP use a signed scaled displacement.
Those forms use offset addressing without writeback. Sign-extending byte
and halfword loads accept W or X destinations, while sign-extending word
loads require X. [Arm A64 data transfer instructions](https://support.arm.com/documentation/100076/0100/A64-Instruction-Set-Reference/A64-Data-Transfer-Instructions?lang=en)

Single-register LDR and STR support the B and H views of SIMD&FP
registers in immediate and register-offset forms. An unsigned immediate
uses a scale of one byte for B or two bytes for H. Signed unscaled,
pre-indexed, and post-indexed displacements count bytes. In a B
register-offset form, explicitly writing `#0` preserves the shift bit
that is clear when the amount is omitted. For H, the scaled index uses
`#1`. The SIMD&FP pair and literal forms use S, D, or Q registers.
[Arm immediate SIMD&FP transfers](https://www.scs.stanford.edu/~zyedidia/arm64/ldr_imm_fpsimd.html)
[Arm register-offset SIMD&FP transfers](https://www.scs.stanford.edu/~zyedidia/arm64/ldr_reg_fpsimd.html)

Address-based PRFM and PRFUM accept cache-hint names and five-bit numeric
hints. An immediate PRFM operand outside the scaled form can use the
unscaled PRFUM encoding when it fits. The name IR selects hint 24 in
unsigned immediate PRFM. RPRFM occupies register-offset PRFM selectors
24 through 31 and has its own six-bit operation field. Use the RPRFM
mnemonic for those encodings. [Arm PRFM and IR](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=703) ·
[Arm FEAT_RPRFM](https://documentation-service.arm.com/static/668bf39069e89f01e39c46dd#page=104)

Exclusive and ordered transfers accept an X register or SP as the address,
with an optional explicit `#0` offset. Byte and halfword transfers use W
registers. Store-exclusive status is a W register whose register number
must differ from each data register and any numbered base register. Exclusive
pair loads require distinct destinations of the same width. Register 31
can denote WZR for the status and SP for the address in the same instruction.
CLREX defaults to `#0xf` and accepts a four-bit immediate. See
[Arm synchronization and semaphores](https://support.arm.com/documentation/ddi0487/maa/-Part-B-The-AArch64-Application-Level-Architecture/-Chapter-B2-The-AArch64-Application-Level-Memory-Model/-B2-12-Synchronization-and-semaphores)
and the [A64 instruction index](https://support.arm.com/documentation/111108/2025-12/Base-Instructions?lang=en).

LSE read-modify-write instructions take a base register or SP without
displacement or writeback. The ordering suffix is empty, A, L, or AL
and precedes a B or H size suffix. Store-only aliases accept relaxed
or release ordering. CASP and unprivileged CASPT require two consecutive
register pairs with even first registers. Quadword LDCLRP, LDSETP, and
SWPP require two distinct numbered X registers. Unprivileged CAST and
CASPT use X register operands. The unprivileged exclusive store status
uses the same overlap checks as the base exclusive store.
[Arm FEAT_LSE](https://support.arm.com/documentation/ddi0487/mc/-Part-A-Arm-Architecture-Introduction-and-Overview/-Chapter-A2-A-profile-Architecture-Extensions/-A2-2-Armv8-A-architecture-extensions/-A2-2-2-The-Armv8-1-architecture-extension?lang=en) ·
[Arm atomic instructions](https://support.arm.com/documentation/ddi0487/mb/-Part-C-The-AArch64-Instruction-Set/-Chapter-C3-A64-Instruction-Set-Overview/-C3-2-Loads-and-stores/-C3-2-17-Atomic-instructions?lang=en)

System-register operands accept the names in the [shared register table](../crates/hiewbie-core/src/aarch64_system.rs) or
`S<op0>_<op1>_C<CRn>_C<CRm>_<op2>` with `op0` equal to 2 or 3.
Read-only named registers such as MIDR_EL1 and CNTVCT_EL0 reject named writes.
The PMUv3 and GICv3 table also checks access directions, including read-only
PMCEID and ICC_IAR registers and write-only PMSWINC and ICC_EOIR registers.
CNTFRQ_EL0 and TPIDRRO_EL0 accept architecturally encoded privileged writes.
Numeric register operands preserve explicit field values. MRRS and MSRR
require an even X register and its successor. SYSP and TLBIP also accept
`xzr, xzr`. Numeric SYSP defaults to that zero pair when the pair is
omitted. SYS, SYSL, and SYSP use decimal C-register numbers and bounded
op1 and op2 fields. Assembly shares the 237 SYS aliases and 120 TLBIP
selectors with Decode. Named PSTATE and HINT aliases produce their
canonical words. Use the numeric SYS spelling to preserve an explicit
non-default register field in a registerless alias.
[Arm numeric system register syntax](https://support.arm.com/documentation/101754/0624/armclang-Reference/armclang-inline-assembler/Access-CPU-specific-System-registers-using-instructions-that-support-the-numeric-syntax) ·
[Arm SYS and aliases](https://documentation-service.arm.com/static/67e40f3398aa3c3b6eea6a85#page=1028)

Additional named system registers, other processor extensions, full SVE/SVE2
and SME matrix instruction coverage, relocations, and program-level assembly
remain outside the current scope. Availability of a candidate does not
establish that a particular physical CPU implements the selected extension.

## Validation and provenance

[The fixture](../tests/fixtures/aarch64-assembly.tsv) records the hexadecimal
PC, four expected bytes in file order, Hiewbie input, and independent LLVM MC
source. In the LLVM column, PC-relative operands use decimal displacements.
To reproduce the expected bytes, feed that column to LLVM MC 23.1.6 with
`-triple=aarch64-unknown-linux-gnu -show-encoding` and the `-mattr` field
in the fixture header. LLVM is a validation tool. The production encoder uses
in-tree Rust compiled with the same core on native and WASM targets.

The [shared corpus test](../tests/fixtures/aarch64_decode_conformance.rs)
checks each four-byte result, mapped and raw PCs, and explicit rejections in
[native and WASM replay](evidence/arm-profile-acceptance.md#isa-004).
[Encoder tests](../crates/hiewbie-core/src/assembly/aarch64_tests.rs) also
check operand diagnostics and the same symbol at distinct instruction addresses. The [LSE corpus](../tests/fixtures/aarch64-ordered-memory.tsv)
and [LSUI corpus](../tests/fixtures/aarch64-lsui-atomics.tsv) supply additional
LLVM-assembled atomic operands and their expected Decode spellings.
The [editor tests](../crates/hiewbie-core/src/analysis_tests.rs)
exercise mapped and raw addresses, both ELF data byte orders, and preservation
of edit state. The [headless assembly tests](../crates/hiewbie/tests/analysis_cli.rs)
verify exact branch, literal, page-relative, and conditional encodings.
[ADR 0006](adr/0006-text-assembler-selection.md) records the
evaluation and the production encoder decision.
