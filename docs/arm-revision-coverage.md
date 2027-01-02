# ARM and Thumb architecture versions

Decode reads A32 and T32 as one AArch32 architecture version. The default is
`any`: every encoding that hiewbie knows, with the ARMv7 meaning where versions
differ. `--arm-revision`, F5 in the decoder window (Ctrl+A), the browser
selector **ARM revision** and the command `analysis.set-arm-revision` select one
of nine versions. The title of Decode shows the selected one.

A version includes the versions above it, except that ARMv6K and ARMv6T2
extend ARMv6 separately and ARMv7 includes both.

| Version | Title | Adds to Decode |
| --- | --- | --- |
| `armv4t` | `ARMv4T`, `THM v4T` | A32 and 16-bit Thumb with `BX`. Condition field 1111 is unpredictable and has no instruction. |
| `armv5t` | `ARMv5T`, `THM v5T` | `BLX`, `BKPT`, `CLZ`, `CDP2`, `LDC2`, `MCR2` and their pairs |
| `armv5te` | `ARMv5TE`, `THM v5TE` | `LDRD`, `STRD`, `PLD`, `MCRR`, the `QADD` and `SMLAxy` groups, and VFPv2 with registers `d0` to `d15` |
| `armv5tej` | `ARMv5TEJ`, `THMv5TEJ` | `BXJ` |
| `armv6` | `ARMv6`, `THM v6` | Media instructions, `LDREX`, `STREX`, `CPS`, `SETEND`, `SRS`, `RFE`, `MCRR2`, and the Thumb forms of `REV` and `SXTB` |
| `armv6k` | `ARMv6K`, `THM v6K` | `CLREX`, byte, halfword and doubleword exclusives, the named A32 hints, `SMC` and Monitor mode |
| `armv6t2` | `ARMv6T2`, `THM v6T2` | 32-bit Thumb, IT blocks, `CBZ`, `MOVW`, `MOVT`, bit fields, `MLS`, `RBIT` and `LDRHT` |
| `armv7` | `ARMv7`, `THM v7` | `DMB`, `DSB`, `ISB`, `PLI`, `PLDW`, `SDIV`, `UDIV`, `HVC`, `ERET`, banked registers, VFPv4 and Advanced SIMD |
| `armv8` | `ARMv8`, `THM v8` | `HLT`, `SEVL`, `ESB`, `CSDB`, `SB`, `SETPAN`, `CRC32`, `LDA`, `STL`, half-precision arithmetic, `VSEL`, `VMAXNM`, `VRINT`, AES, SHA, dot product, complex and matrix SIMD, and SP in more Thumb operands |

Optional extensions belong to the version that introduced them, for example
VFPv2 to ARMv5TE and `SMC` to ARMv6K. A selected version says what the
architecture allows. It does not describe a processor. The version facts come
from Arm DDI 0100I, DDI 0406C.d (appendices D12 and D15) and DDI 0487.

An instruction that the version lacks keeps its bytes, has no target and names
the version that has it, as in `unsupported: requires ARMv7`. ARMv8 also
removes instructions: `SWP`, `SWPB` and the generic coprocessor instructions
other than the CP14 and CP15 transfers read `unsupported: not in ARMv8`.

Some words change their meaning with the version:

| Words | Before | From |
| --- | --- | --- |
| A32 hints, `E320F000` | `msr cpsr, 0x0`, an MSR without fields | ARMv6K and ARMv6T2: `nop` |
| `YIELD`, `WFE`, `WFI`, `SEV` | `msr` | ARMv6K: the hint. ARMv6T2: `nop` |
| `DBG` | `msr`, then `nop` in ARMv6K and ARMv6T2 | ARMv7: `dbg` |
| CP10 and CP11 | `cdp p10`, `ldc p11` and so on | ARMv5TE: VFP |
| CP8, CP9, CP12, CP13 | Generic coprocessor instructions | ARMv8: half precision and the newer SIMD classes |
| `4600` with two low registers in Thumb | Unsupported | ARMv6: `mov` |
| `LDM` with writeback and a listed base | The load | ARMv7: invalid |
| A32 data processing that writes PC | A branch within A32 | ARMv7: bit 0 of the result selects Thumb |

Before ARMv6 a word with wrong should-be-zero or should-be-one bits decodes as
the instruction that the other bits select, and the row carries the comment
`UNPREDICTABLE` ([entry A32-SBZ](cpu-encodings.md#should-be-bits-before-armv6)).
From ARMv6 on, and with `any`, such a word is an invalid encoding. The older
manuals define the result as UNPREDICTABLE, and HIEW 8.63 also shows the
instruction ([ARM-06](ux-deviations.md#arm-06)).

The version works with raw input, an explicit architecture, and ELF entry or
mapping hints. It does not depend on the byte order of the instructions, and
it stays selected after a branch that exchanges ARM and Thumb.

The address map of a plugin can name the version of a file. The
[`gba` plugin](../plugins/gba/README.md) does so with `armv4t` for Game Boy Advance files.
Ctrl+A then shows `auto, armv4t`, and a version that the user chooses wins.

The [version table](../tests/fixtures/arm-profiles.tsv) gives the expected row
of ARM-06 and of one instruction per feature in each of the nine versions and
with `any`. The [floating-point and system vectors](../tests/fixtures/arm-vfp-and-system.tsv)
hold 507 words with the text of LLVM MC 23.1.7 and the first version of each.
The [shared replay](../tests/fixtures/arm_profile_conformance.rs) runs both in
both byte orders, in A32 and T32, natively and in WASM, and checks truncated
words, IT blocks and literal addresses. The [83 assembled A32
examples](../tests/fixtures/armv6-a32.tsv) check ARMv6 and ARMv6T2.

[Arm build attributes](https://github.com/ARM-software/abi-aa/blob/main/addenda32/addenda32.rst#the-target-related-attributes)
record the file producer's intended target and ISA permissions. The profile is
a user selection. ELF mapping symbols choose ARM, Thumb, or data, according to
their section-relative scope. In relocatable ELF32 objects, following an ARM
function symbol selects its instruction mode and opens its section-relative
file byte. For Thumb, the low bit of the symbol value encodes the mode.
In relocatable Mach-O, the Thumb definition flag supplies the mode and the
declared section supplies the file byte. A verified Thumb symbol start can
anchor IT recovery when the address or a Thumb mapping span establishes
instruction alignment. A manual Decode mode takes precedence over symbol
mode hints.
[ELF for the Arm architecture](https://github.com/ARM-software/abi-aa/blob/main/aaelf32/aaelf32.rst#symbol-values) ·
[Mach-O nlist flags](https://github.com/apple-oss-distributions/xnu/blob/main/EXTERNAL_HEADERS/mach-o/nlist.h)

The [instruction tests](../crates/hiewbie-core/src/instructions/tests.rs) use
LLVM MC 23.1.6 with `-triple=armv6-none-eabi`, `-triple=armv6t2-none-eabi`, and
`-triple=armv7a-none-eabi`. For example, assemble `rev r0, r1`, `movt r0,
#0x1234`, or `dmb sy` after `.syntax unified` and `.arm` with `-show-encoding`.
Selecting `.thumb` lets the same tool verify the Thumb-2 `it ne` and `movw`
forms. The tests check both storage orders and the consumed opcode spans.

Thumb IT validates the condition and mask when decoding a single instruction
or resynchronizing at a byte offset. Invalid encodings retain their original
two bytes and leave the following IT context unknown. The tests cover all
nonzero masks with every initial condition in both storage orders. For valid
Thumb-2 blocks they also check the condition at each slot and the end of the
block. [Arm IT encoding](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=391).

## ARMv6 baseline inventory

The baseline follows DDI 0100I Chapters A3–A5 for A32 and A6–A7 for classic
Thumb. D12 in DDI 0406C.d identifies changes in later revisions. The shared
Decode and aligned F6 paths consume the same rows. The table identifies the
scope of current verification for each family.
[A32 allocation](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=110) ·
[Classic Thumb allocation](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=502) ·
[Revision differences](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=2497)

| Family | Decoder path and evidence |
| --- | --- |
| A32 data processing, shifts, and address generation | Backend and `a32_data_processing` validate register roles and fixed fields. [Shared replay](../tests/fixtures/a32_data_processing_conformance.rs) covers all 16 ALU operations, immediate and register shifts, ADR, and PC writes. |
| A32 multiply and multiply-accumulate | `a32_multiply`, `armv6_media`, and the backend cover scalar, long, halfword, DSP, and unsigned sum-of-differences forms. [LLVM controls](../tests/fixtures/a32-multiply.tsv) and the [shared replay](../tests/fixtures/a32_multiply_conformance.rs) check conditions, operands, reserved fields, revision limits, and raw bytes. |
| A32 parallel arithmetic, extend, pack, saturate, reversal, selection, and count-leading-zero | The backend and `armv6_media` enforce the allocated selectors, fixed fields, and register constraints. The [shared media replay](../tests/fixtures/arm_media_conformance.rs) covers scalar `CLZ` and saturating arithmetic, every parallel and packing selector, the ARMv6T2 boundary for `RBIT`, and the corresponding scalar Thumb-2 forms. |
| A32 single, extra, and multiple transfers | `a32_single_transfer_problem` and `a32_extra_transfer_problem` check PC roles, writeback, and data-register pairs. `arm32_operand_problem` checks multiple-transfer registers and writeback by revision. [Literal replay](../tests/fixtures/arm_literal_conformance.rs), [multiple-transfer replay](../tests/fixtures/arm_system_conformance.rs), and [system vectors](../tests/fixtures/arm-system-revision.tsv) cover stored bytes, conditions, and checked addresses. |
| A32 swap and A32/T32 exclusive transfers | `a32_swap_problem` validates `SWP` and `SWPB`. `arm_exclusive` validates size, fixed fields, register pairs, storage order, and revision before formatting `LDREX`, `STREX`, and the Armv8 acquire and release families. [System vectors](../tests/fixtures/arm-system-revision.tsv) check their exact bytes and operands. [Register matrix](../tests/fixtures/arm_system_conformance.rs) covers register overlaps and field mutations in A32 and T32. |
| A32 branches and instruction-state exchange | `arm_branch` supplies statically known `B`, `BL`, immediate `BLX`, and `BX PC` destinations with A32 bias and wrap. `a32_register_branch_problem` checks the fixed bits and the PC operand of `BX`, register `BLX`, and `BXJ`. [Linked-image replay](../tests/fixtures/arm_mode_navigation_conformance.rs) and [PC write replay](../tests/fixtures/arm_pc_write_conformance.rs) check source bytes, register constraints, and Follow and Return. |
| A32 status registers, exception state, traps, and preload | `armv6_system`, `a32_preload`, the backend, and the revision filter handle `MRS`, `MSR`, `SRS`, `RFE`, `CPS`, `SETEND`, `PLD`, `BKPT`, `SVC`, and `UDF`. [System replay](../tests/fixtures/arm_system_conformance.rs) checks all A32 `MSR` immediates, `SRS` mode fields and fixed bits, and the preload encoding and profile boundaries. The [linked ELF32 replay](../tests/fixtures/arm_mode_navigation_conformance.rs) exercises Decode and F6 for literal preload. |
| A32 generic coprocessor interface | `coprocessor` validates `CDP`, core-register transfers, and memory transfers, including CP14/CP15. [System vectors](../tests/fixtures/arm-system-revision.tsv) and the [reference replay](../tests/fixtures/arm_system_conformance.rs) verify operands, byte order, and F6. VFP, SIMD, and CPU-specific coprocessor operations have separate scope. |
| Classic Thumb low-register ALU, shifts, immediate, SP and PC address forms | Backend and `arm32_address_operand` handle the encoded widths and relative operands. [ARM/Thumb instruction tests](../crates/hiewbie-core/src/instructions/tests.rs) and the [classic allocation replay](../tests/fixtures/thumb_integer_conformance.rs) cover valid and raw-only halfwords. |
| Classic Thumb high registers and register exchange | `special_data_problem` applies the classic operand rules before backend decoding. [Special-register vectors](../tests/fixtures/thumb-special.tsv) check all 1,024 encodings, exact operands, and revision outcomes, including the legacy PC forms. |
| Classic Thumb memory, multiple transfers, and stack | Backend and `arm32_operand_problem` cover the single transfers, literals, `LDMIA`/`STMIA`, `PUSH`, and `POP`, including empty-list rejection. [Multiple and system vectors](../tests/fixtures/thumb-multiple-system.tsv) and the allocation replay check accepted and rejected rows. |
| Classic Thumb system, media, and traps | `arm32_operand_problem`, the backend, and `armv6_system` cover `CPS`, `SETEND`, byte reversal, sign and zero extension, `BKPT`, `SVC`, and `UDF`. [System vectors](../tests/fixtures/arm-system-revision.tsv) and the allocation replay cover fixed bits, revision limits, and raw bytes. |
| Classic Thumb branches and split calls | `thumb_branch` and `decode_legacy_thumb_link` distinguish narrow `B`, paired `BL`/`BLX`, detached halves, and truncated pairs. The [linked-image replay](../tests/fixtures/arm_mode_navigation_conformance.rs) and [call replay](../tests/fixtures/thumb_integer_conformance.rs) cover PC bias, alignment, mode, and F6. |

The classic allocation replay checks every standalone halfword in both
instruction byte orders. Each storage order has 56,909 decoded rows out of
65,536. The remainder retain their stored bytes and emit no target. The
separate split-call replay establishes the width and destination of valid
pairs. ARMv6T2 admits IT, CBZ/CBNZ and the documented wide encodings. The
[version table](#arm-and-thumb-architecture-versions) and the per-family
sections below record the later versions and the optional extensions.

### Extension boundaries

| Group | ARMv6 and ARMv6T2 | Unrestricted Decode |
| --- | --- | --- |
| ARMv6K synchronization | The A32 byte, halfword, and doubleword exclusive operations and `CLREX` are outside both versions. | [Exclusive replay](#exclusive-and-acquirerelease-transfers) covers these A32 encodings and distinguishes the later T32 forms. |
| Armv7 and Armv8-A additions | Direct barrier encodings, the later T32 exclusive forms, and Armv8-A CRC and acquire/release forms are outside both versions. | [System vectors](../tests/fixtures/arm-system-revision.tsv), [CRC checks](#thumb-2-register-data-processing-and-crc), and the [exclusive replay](#exclusive-and-acquirerelease-transfers) document the verified classes. |
| Optional coprocessors | Decode checks the generic instruction fields. The selected processor determines the presence and register-level behavior of optional units. | The generic interface retains the same CP15 whole-operation limits. Debug, system-register, and vendor-specific selector qualification is tracked separately from instruction family allocation. |
| VFP and Advanced SIMD | VFPv2 decodes. The later VFP versions and Advanced SIMD are outside both versions. | The sections below document the [floating-point instructions](#scalar-floating-point), the [extension-register transfers](#core-register-transfers-for-advanced-simd-and-vfp) and the [Advanced SIMD operand families](#advanced-simd-with-three-registers-of-the-same-length). |

## Thumb-2 modified immediates

Decode and F6 check the allocated operation selectors and register operands
before using the backend. A destination of PC selects TST, TEQ, CMN, or CMP
only for the corresponding flag-setting encoding. A source of PC selects MOV
or MVN only in the ORR or ORN encoding. Invalid PC operands and replicated
zero-byte immediates keep the original four-byte span and create no target.
ARMv6T2 supports the forms based on SP for ADD and SUB as well as comparison
with SP. The other SP operands are available in unrestricted A-profile Decode.
[Arm modified-immediate allocation](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=229) ·
[Arm immediate expansion](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=231)

The [shared fixtures](../tests/fixtures/thumb-modified-immediate.tsv) check
revision limits, invalid registers, and selector boundaries. The native and
WASM replay check all 4,096 immediate encodings in both instruction byte orders.
They also check IT context recovery and F6's exact source bytes for a branch
after a rejected row. In an independent 14,496-word Armv8-A comparison, LLVM
MC 23.1.6 decoded and reassembled 7,613 words to their original bytes.
Hiewbie recognized the same words with matching mnemonics and operands.

## Thumb-2 data processing with shifted registers

Decode and aligned F6 share the checks for reserved operation selectors, fixed
bits, and PC operands. The test/compare and move aliases keep their normal
operands. `PKHBT` and `PKHTB` use the allocated shift types and reject reserved
flag and shift bits. An invalid row keeps all four bytes and supplies no target.

ARMv6T2 permits SP-based ADD and SUB with LSL through 3 when the destination is
SP. It also permits their compare aliases with SP as the base, and an unshifted
MOV with one SP operand and flags clear. The other SP forms require Armv8-A.
[Armv6T2 allocation and operands](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=241) ·
[Arm A-profile allocation](https://documentation-service.arm.com/static/6581e8f6b52744113be5f471#page=1374)

The [shared fixture](../tests/fixtures/thumb-shifted-register.tsv) covers both
instruction byte orders, revision boundaries, IT context and the exact start of
the next F6 hit. A separate 36,000-word comparison used 12,624 exact LLVM MC
23.1.6 round trips and 432 ADD/SUB words whose SP destination is valid in the
Armv8-A tables but still rejected by LLVM's assembler. Hiewbie agreed on all
13,056 accepted words and their operands.

## Thumb-2 plain binary immediates

The allocation covers wide ADD, SUB, ADR, MOVW, MOVT, saturating operations, and
bit fields. Decode and F6 reject reserved selectors, invalid PC operands, and
out-of-field saturation values with the original four-byte span. ADD and SUB
can read and write SP in ARMv6T2. The remaining affected SP operands are
available in unrestricted A-profile Decode and reported as unsupported
in the versions before ARMv8. An ADR into SP supplies
the same aligned PC-relative data address as an ADR into a general register.
[Armv7-A/R encoding allocation](https://www.macs.hw.ac.uk/~hwloidl/Courses/F28HS/Docu/DDI0406C_C_arm_architecture_reference_manual.pdf#page=234) ·
[Arm A-profile ADD operand constraints](https://support.arm.com/documentation/ddi0597/2024-12/Base-Instructions/ADD--ADDS--immediate---Add--immediate--)

The [shared fixtures](../tests/fixtures/thumb-integer.tsv) use LLVM MC 23.1.6
with the `thumbv6t2-none-eabi` and `thumbv8-none-eabi` targets. The native
and WASM replay test both instruction storage orders, exact consumed bytes,
legacy revision rejection, and ADR reference candidates. An independent
17,600-word comparison varied all 32 operation selectors, the high immediate
bit, the operands R0, R1, SP, LR and PC, and 11 immediate-field patterns.
Exactly 2,648 rows decoded and reassembled to their original bytes under
LLVM's Armv8-A target. Hiewbie decoded those same rows and rejected all
14,952 other words in the sample.

## Advanced SIMD with three registers of the same length

Unrestricted ARM and Thumb Decode recognize integer, polynomial, and
floating-point operations in the three-register, same-length encoding class.
This includes FP16, SHA-1 and SHA-256 rounds, Armv8.1 rounding multiply,
and floating-point numeric minimum and maximum. The decoder checks register
width and element size, formats the `VMOV` alias for identical `VORR`
sources, and consumes one IT slot per permitted T32 operation. SHA rounds,
FP16 arithmetic, rounding multiply-accumulate, and numeric floating-point
minimum and maximum are invalid inside Thumb IT.
The versions before ARMv7 report known encodings in this class as unsupported
and retain the full four-byte instruction. These register-only operations produce no
branch or memory reference.
[Arm same-length SIMD encodings](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=260) ·
[Armv8.1 rounding multiply](https://support.arm.com/documentation/ddi0487/mc/-Part-A-Arm-Architecture-Introduction-and-Overview/-Chapter-A2-A-profile-Architecture-Extensions/-A2-2-Armv8-A-architecture-extensions/-A2-2-2-The-Armv8-1-architecture-extension?lang=en)

The [selector matrix](../tests/fixtures/arm-neon-three-same.tsv) varies
all values of the A, B, U, C, and Q fields over both encodings and checks
extra register boundaries and aliases. The 388 allocated selector
combinations per mode were independently assembled and decoded with
LLVM MC 23.1.6 targeting `armv8.6a-none-eabi` and `thumbv8.6a-none-eabi`
with `+neon,+fullfp16,+sha2,+dotprod,+bf16,+i8mm`. The native and WASM replay
check both byte orders, truncated tails, and Thumb IT polarity.

## Miscellaneous two-register Advanced SIMD operations

The A32 and T32 miscellaneous class covers register shuffles, reversal,
leading-bit counts, tests against zero, widening and narrowing, estimates,
rounding and conversions, and AES and SHA operations. The decoder uses
separate D/Q widths for narrowing, widening, and FP16/BF16 conversions. It
retains the mnemonic with a diagnostic when identical shuffle operands give an
unpredictable result. Raw bytes remain visible for invalid Q register fields
and reserved sizes. T32 accepts an IT condition on permitted operations,
and reports a four-byte invalid row when AES, SHA, unpredicable rounding, or
FP16 arithmetic and integer-conversion forms occur inside IT. FP16/FP32
format conversions keep their conditions.
[Arm two-register allocation](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=265) ·
[Arm A32/T32 SIMD and floating-point instructions](https://support.arm.com/documentation/ddi0597/latest/SIMD-FP-Instructions)

The [two-register matrix](../tests/fixtures/arm-neon-misc.tsv) enumerates 512
group, operation, and size combinations in each mode. LLVM MC 23.1.6 targeting
`armv8.6a-none-eabi` and `thumbv8.6a-none-eabi` with
`+neon,+fullfp16,+aes,+sha2,+bf16` decoded and exactly reassembled 261 allocated
combinations per mode. The shared native and WASM replay check both storage
orders, loss of IT context after invalid rows, profile rejection,
and the additional register-limit cases.

## Advanced SIMD modified immediates and shifts

The A32 and T32 encodings cover the modified-immediate forms of
`VMOV`, `VMVN`, `VORR`, and `VBIC`. Decode expands the encoded element
constant, including I64 byte masks and FP32 constants. Immediate shifts
include accumulating, rounding, saturation, insertion, narrowing, and
widening. A widening shift by zero renders as `VMOVL`. Fixed-point `VCVT`
allows 1 to 16 fractional bits for FP16 and 1 to 32 for FP32. An invalid
FP16 count or odd encoded Q register retains its four bytes with a
diagnostic.
[Arm shifts and immediate generation](https://support.arm.com/documentation/ddi0487/mc/-Part-F-The-AArch32-Instruction-Sets/-Chapter-F4-A32-Instruction-Set-Encoding/-F4-1-A32-instruction-set-encoding/-F4-1-22-Advanced-SIMD-shifts-and-immediate-generation) ·
[Arm fixed-point conversion](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_AArch32_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/vcvt_xs.html)

The [immediate matrix](../tests/fixtures/arm-neon-immediates.tsv) checks
1,372 patterns per mode. It crosses every shift opcode and selector
with element-width and fraction-count boundaries, and covers all
256 FP32 constants. LLVM MC 23.1.6 targeting Armv8.6-A with
`+neon,+fullfp16` independently decodes the allocated forms. Equivalent
modified-immediate encodings can reassemble to the same canonical bytes.
For FP16 counts above 16, the matrix follows the architecture
constraint. Native and WASM replay check both storage orders, rejection
in the versions without them, exact byte spans, and T32 IT
conditions.

## Advanced SIMD mixed widths, lanes, and permutations

The mixed-width forms cover widening and narrowing add and subtract,
absolute differences, multiply and accumulate, saturation, and polynomial
multiplication. The lane forms distinguish 16-bit lanes of D0 through D7
from 32-bit lanes of D0 through D15. The decoder checks Q register pairs in
each operand and handles FP16, 64-bit polynomial multiply, and rounding
doubling multiply-accumulate as invalid inside Thumb IT.

`VEXT` shows the encoded byte displacement in the largest equivalent
element width. `VTBL` and `VTBX` display the table registers explicitly and
diagnose a list that crosses D31. Lane `VDUP` shows the element width and
index encoded by the selector.
[Arm Advanced SIMD data processing](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=260) ·
[Arm polynomial multiply](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_AArch32_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/vmull_i.html)

The [mixed-width and permutation matrix](../tests/fixtures/arm-neon-mixed-and-permute.tsv)
checks 427 patterns per mode. LLVM MC 23.1.6 targeting Armv8.6-A decoded and
exactly reassembled 308 patterns in each mode. Native and WASM replay cover
both storage orders, truncation, integer-profile rejection, and conditional
lane and permutation forms. Forbidden Thumb IT encodings retain their four
bytes and give the following row unknown IT state.

## Advanced SIMD element and structure transfers

Unrestricted A32 and T32 Decode render `VLD1`–`VLD4` and
`VST1`–`VST4` for whole-register lists, one lane per register, and
loads replicated across lanes. The renderer shows the encoded register
spacing, alignment, and address update. Reserved sizes and alignments
produce four-byte diagnostics. A PC base or a list that runs past D31
is reported as unpredictable. The underlying addresses depend on
runtime registers, so these encodings contribute no static reference.
The versions before ARMv7 report the supported transfer forms as
unsupported with their original four bytes.
[Arm transfer classes and addressing modes](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=273)

The [transfer matrix](../tests/fixtures/arm-neon-structures.tsv) enumerates
all 1,024 allocation and operand-field combinations in each mode. LLVM MC
23.1.6 targeting `armv7a-none-eabi` and `thumbv7a-none-eabi` with `+neon`
decoded and reassembled 510 allocated combinations per mode. Additional
cases check register-list boundaries, alignment, and writeback. The native
and WASM replay check both storage orders, the versions, and the
conditions of T32 lane and replicate transfers inside IT.

## Core-register transfers for Advanced SIMD and VFP

Unrestricted A32 and T32 Decode show VMOV lane insertions and signed,
unsigned, and word extractions, and VDUP broadcasts from a core register
into D or Q vectors. VFP moves cover one S register, a pair of consecutive
S registers, or one D register. Moving an FP16 value to or from a core
register requires the optional FP16 extension. VMRS and VMSR name FPSCR and selected system
registers. Reading FPSCR flags into APSR is distinct from a PC write.
Runtime access controls and processor-specific system registers remain
outside the decoder's scope.

The decoder retains encoded A32 conditions and permitted Thumb IT
conditions. Conditional A32 FP16 moves and FP16 moves inside Thumb IT
carry a diagnostic. Armv8-A operand constraints cover PC operands,
repeated core destinations in a pair, out-of-bank S pairs, and reserved
lane and duplicate selectors. A version
without the extension reads the generic coprocessor transfer or reports the
version that has the instruction.

The [register-transfer matrix](../tests/fixtures/arm-neon-register-transfers.tsv)
checks 668 allocated words and 564 boundary cases in each mode in both
storage orders. All allocated rows reassembled to their original bytes
with LLVM MC 23.1.6 targeting Armv8.6-A. A 135,552-word sweep varied the
opcode, lane, vector and core-register fields across both modes and
agreed with LLVM MC and the Arm operand constraints. It included 33,820
rejected words. Aligned reference search skips the complete T32
transfer and finds the following branch.

On the licensed Windows HIEW 8.63 console, the sampled A32 transfers
appeared as generic coprocessor operations. Its 16-bit decoder reported
the T32 leading halfwords as undefined and displayed the second
halfwords separately. Hiewbie uses the Arm architectural names and
keeps four-byte T32 spans.
[Arm SIMD and VFP register transfers](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=276) ·
[Arm A32 transfer allocations and FP16](https://kib.kiev.ua/x86docs/ARM/XML/2026-09/ISA_AArch32_xml_A_profile_2025-09_96-2025-09_ASL1/xhtml/a32_encindex.html)

## Scalar floating point

A32 and T32 decode the CP9, CP10 and CP11 data-processing instructions, the
conversions, and the load and store forms: `VLDR`, `VSTR`, `VLDM`, `VSTM`,
`VPUSH`, `VPOP`, `FLDMX` and `FSTMX`. The versions are VFPv2 for ARMv5TE,
VFPv3 and VFPv4 for ARMv7 (immediate `VMOV`, fixed-point `VCVT`, `VCVTB` and
`VCVTT`, fused multiply-accumulate, and registers `d16` to `d31`), and ARMv8
for `VSEL`, `VMAXNM`, `VMINNM`, `VRINT`, the directed conversions, `VJCVT` and
half precision.

The decoder rejects a fixed-point conversion with a negative number of
fraction bits, a register list that is empty or passes the last register, PC as
the base of a list with writeback, and PC as the base of a Thumb `VSTR`. A
`VLDR` literal names its slot and takes part in F6, as an integer load does.
In a Thumb IT block the ARMv5TE to ARMv7 forms take the condition. Half
precision, `VSEL`, `VMAXNM`, `VMINNM`, `VRINTA` to `VRINTM` and the directed
conversions are invalid there.
[Arm floating-point data processing](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=270) ·
[Arm A32/T32 SIMD and floating-point instructions](https://support.arm.com/documentation/ddi0597/latest/SIMD-FP-Instructions)

## Armv8 SIMD extensions

`VCADD`, `VCMLA`, `VFMAL`, `VFMSL`, `VUDOT`, `VSDOT`, `VUSDOT`, `VSUDOT`,
`VDOT`, `VMMLA`, `VSMMLA`, `VUMMLA`, `VUSMMLA`, `VFMAB` and `VFMAT` decode with
vector and by-element operands in ARMv8 and in unrestricted Decode. They use
CP8, CP12 and CP13, so an older version shows the generic coprocessor
instruction of the same word. None is permitted in a Thumb IT block.

A comparison with LLVM MC 23.1.7 ran each version on 90,112 A32 words, each
T32 version on 98,304 wide words, and every 16-bit Thumb halfword in all
versions. The remaining differences are operand constraints that LLVM does
not check, the should-be bits before ARMv6, and instructions that LLVM accepts
before their version, such as `LDRHT` in ARMv4T.

## A32 media and Thumb-2 scalar arithmetic

A32 `CLZ` checks both fixed register fields and rejects PC in either
operand. A32 `QADD`, `QSUB`, `QDADD`, and `QDSUB` check their fixed
zero field and reject PC in all three operands. These A32 forms retain
SP as an operand. The parallel arithmetic group checks all 64 group and
lane pairs and its fixed field. Packing, extension, saturation, selection,
and reversal check all 64 selectors and the fixed fields of the allocated
forms. `RBIT` starts with ARMv6T2. Malformed words retain all four
stored bytes and carry no decoded target.

The [media replay](../tests/fixtures/arm_media_conformance.rs) checks
independently assembled LLVM MC 23.1.6 controls, both storage orders, and
the neighboring invalid fields. Thumb-2 `CLZ` checks both copies of its
source register. The scalar Thumb-2 forms allow SP in unrestricted
Armv8-A Decode, with the older ARMv6T2 profile reporting those encodings
as unsupported. The replay verifies valid IT slots and the explicit
unknown-state marker after a malformed instruction in an IT block.
[Linked ELF32 replay](../tests/fixtures/arm_mode_navigation_conformance.rs)
verifies a malformed A32 `CLZ` beside marked data and a valid branch in
LE, BE32, and BE8, with exact F6 source bytes, Follow, Return, edit, and Undo.
[Arm A32 media allocation](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=207) ·
[Arm Thumb-2 data-processing allocation](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=246)

The paired Windows x64 console comparison used licensed HIEW 8.63 and
hiewbie `03c1946` at 80×25 and 100×30. Both programs display the sampled
`CLZ`, `QADD`, `QSUB`, `QDADD`, `QDSUB`, `SADD8`, and `SEL` with
the same operands. HIEW reports `#UD` for `RBIT`, the malformed `CLZ`,
and the parallel arithmetic word with an invalid fixed field. It
displays `QSUB` for the register field set to PC. Hiewbie decodes the
allocated `RBIT` and keeps the original bytes with a diagnostic for
all three malformed words. Both programs decode the following `MOV`.

## A32 integer multiply

`MUL`, `SMUL`, and `SMULW` check their fixed zero field. All active
register fields reject PC. Long forms check that the two destinations are
distinct and allow either destination to also be a factor. Halfword forms
retain the encoded top and bottom selection for each operand. `SMULW`
has three operands, while `SMLAW` takes an accumulator. Media forms retain
their encoded accumulator aliases. `UMAAL` is available in ARMv6 and
`MLS` starts with ARMv6T2.

The [multiply corpus](../tests/fixtures/a32-multiply.tsv) covers 50 allocated
forms assembled by LLVM MC 23.1.6. Shared replay checks all conditional
suffixes, operand fields, reserved neighbors, truncation, and original bytes
in both instruction byte orders. A [linked ELF32 replay](../tests/fixtures/arm_mode_navigation_conformance.rs)
exercises LE, BE32, and BE8. It verifies the first branch after a rejected
multiply, excludes a marked data word during F6, and checks Follow, Return,
edit, and Undo.
[Arm multiply selectors](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=200) ·
[Arm halfword multiply selectors](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=201)

The paired Windows x64 console comparison used licensed HIEW 8.63 and
hiewbie `1677c398` at 80×25 and 100×30. Both programs display the sampled
`MUL`, `UMULL`, `SMULBT`, `SMLALBT`, and `SMLAWT` operands. HIEW
spells the flag-setting conditional form `mulnes`, names the sampled
`SMULWT` as `SMULWB`, and shows `#UD` for `MLS`. Hiewbie uses the
Arm and LLVM spelling and operand selectors. HIEW displays instructions
for the PC destination, repeated long destination, and nonzero fixed
`MUL` field. Hiewbie keeps the raw bytes with a diagnostic in all three
cases. Both programs decode the following `MOV`.

## System instruction revision boundaries

The [system fixture](../tests/fixtures/arm-system-revision.tsv) uses LLVM MC
23.1.6 encodings across ARM and Thumb, with a few field mutations. The
unrestricted view retains supported named hints and decodes the allocated
exclusive forms. ARMv6T2 renders the reserved narrow hints and the 256
canonical wide hint encodings as `nop` or `nop.w`, retaining the
condition and original bytes. The A32 `YIELD`, `WFE`, `WFI`, `SEV` and `DBG`
encodings also read as `nop` with their condition, because ARMv6T2 executes
them as NOP ([A8-378](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=378),
[A8-607](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=607),
[A8-1105 to A8-1109](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=1105)). The byte, halfword,
and doubleword exclusive encodings and `CLREX` belong to ARMv6K in A32 and
ARMv7 in T32. They are outside ARMv6 and ARMv6T2.
[A32 revision differences](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=2497) ·
[T32 revision differences](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=2498) ·
[Arm A32 and T32 hints](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=1107)

A32 and wide Thumb `CPS` check their fixed fields, interrupt masks, and
encoded destination modes. Monitor needs ARMv6K and Hyp needs ARMv7. Reserved modes and invalid mask or mode
combinations keep their complete raw bytes. The shared tests cover the
full field matrix, adjacent Thumb branches and hints, and both storage
orders. The active processor mode remains runtime state.

A32 `BKPT` requires the AL condition. Narrow Thumb `BKPT` keeps its
original spelling in IT and consumes the slot. The next instruction
retains its IT condition. Thumb `CPS` forms are invalid in IT and
leave subsequent context unknown. [System replay](../tests/fixtures/arm_system_conformance.rs) ·
[Arm Thumb CPS](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=1964) ·
[Arm A32 CPS](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=1966) ·
[Arm BKPT](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=344).

The licensed Windows HIEW 8.63 comparison used 80×25 and 100×30 consoles.
The legal A32 controls agree on the `CPS` operands, breakpoint value, and
`SETEND` byte order. HIEW prints `cps #0` for the reserved destination,
displays the Monitor operand, and shows an unknown operand for the
empty interrupt mask. It reports `#UD` for the fixed-field mutation and
conditional breakpoint. Hiewbie `b359c53d` preserves the complete
diagnostic rows and excludes Monitor from the selected ARMv6T2 profile.
In the tested HIEW Thumb mode, each wide control is split into an
undefined first halfword and a separately decoded second halfword.
Both programs display the narrow `BKPT` control.

Packaged Chromium replay checks both Thumb storage orders. It verifies
raw bytes for a rejected mode, the unknown IT context after a rejected
CPS, an unconditional breakpoint in IT, and the wide NOP hint.

A32 `SWP` and `SWPB` reject PC operands and base-register overlap. Sharing
the source and destination is valid. The generated system vectors verify
these operands and retain all four bytes for rejected words.
[Arm classic synchronization forms](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=136).

### Secure Monitor Call and Hypervisor Call

Unrestricted Decode accepts canonical A32 and T32 `SMC` and `HVC` with
their four-bit and sixteen-bit immediates. A32 `SMC` uses its encoded
condition. A32 `HVC` requires AL. Both encodings of `SMC` check their
reserved bits before decoding. A32 `SMC` belongs to the Security
Extensions, while the T32 encoding is outside ARMv6K. `HVC` requires
the Armv7 Virtualization Extensions or later. Canonical words retain
their full width with an unsupported diagnostic in ARMv6 and
ARMv6T2, subject to classic Thumb halfword rules in `armv6`.

In Thumb, `SMC` is permitted in the final IT slot and inherits its
condition. `HVC` is prohibited throughout an IT block. A rejected row
keeps its bytes, clears the known IT condition, and emits no static target.
A valid exception call also has no static destination. The runtime
exception level and vector configuration determine where execution goes.
[Arm SMC](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=1988) ·
[Arm HVC](https://documentation-service.arm.com/static/5e7b6a6216d2907d594035c4#page=167).

The shared [system replay](../tests/fixtures/arm_system_conformance.rs)
checks the full A32 condition and `SMC` immediate matrix, representative
`HVC` immediate boundaries, every reserved `SMC` bit, and Thumb IT
recovery in both instruction byte orders. LLVM MC 23.1.6 with
`+trustzone,+virtualization` assembled 249 A32 and 25 T32 controls.
The native CLI matched the bytes and operands on all 274 instructions.
The linked ELF32 tests verify
the original source bytes of a branch after rejected A32 `SMC`, its F6 hit,
Return, and an edit followed by Undo in LE, BE32, and BE8.
[Linked ELF replay](../tests/fixtures/arm_mode_navigation_conformance.rs).

At 80×25 and 100×30, licensed Windows HIEW 8.63 kept the sampled A32
`SMC` and `HVC` words as four-byte `#UD` rows. It used A32 Decode for
the generated Thumb ELF, so those rows provide evidence of its selected
mode. Hiewbie selected Thumb from the ELF and enforced the IT rules above.

### Exclusive and acquire/release transfers

A32 and T32 `LDREX` and `STREX` validate fixed bits, PC operands, data
pairs, and store status overlaps. An A32 doubleword starts at an even
register and takes the next register as its second operand. A T32 load
requires two distinct destination registers. A T32 store may use the same
source register twice. The status register must differ from the base and
both sources. Valid T32 word transfers keep their scaled immediate and
the IT condition. Rejected transfers retain four stored bytes and carry
no static address or branch target.

The byte, halfword, and doubleword forms require ARMv6K in A32 and ARMv7
in T32. ARMv6 and ARMv6T2 in A32 and ARMv6T2 in Thumb mark
those forms unsupported. Classic Thumb retains its halfword boundaries.
Unrestricted Decode permits SP in a T32 data or status field under the
Armv8-A register rules. SP as the base remains valid in older profiles.
The adjacent Armv8 `LDA`/`STL` and `LDAEX`/`STLEX` families
decode with their own operands in ARMv8 and in unrestricted mode. The other
versions report that they require ARMv8. The adjacent `TBB` and
`TBH` use their independent decoder.

The [LLVM controls](../tests/fixtures/arm-system-revision.tsv) cover all
allocated acquire/release variants, scaled offsets, and operand display.
The shared portable register matrix checks the A32 and T32 word and
doubleword register roles, adjacent selector and fixed-field cases, and
IT recovery in both byte orders. The browser replay exercises both byte
orders and the transition between ARMv6T2 and unrestricted Decode.
[Arm A32 synchronization encodings](https://support.arm.com/documentation/ddi0597/2026-06/A32-Instructions-by-Encoding/Data-processing-and-miscellaneous-instructions) ·
[Arm A32 and T32 base instructions](https://support.arm.com/documentation/ddi0597/2025-12/Base-Instructions).

The Windows x64 console comparison used licensed HIEW 8.63 and hiewbie
`e98b09d7` at 80×25 and 100×30. Both programs display the A32 word
`LDREX` and `STREX` controls with the same registers. HIEW uses
`#UD` for the sampled A32 byte and doubleword exclusives and the
Armv8 acquire and release forms. It also shows `#UD` for the damaged
A32 encoding and the forbidden PC and status operands. The sampled
wide Thumb forms appear as two halfwords in HIEW's Thumb view. Hiewbie
preserves the full words in A32 and T32 and retains the Thumb IT
conditions. The Thumb fixture includes a valid neighboring table branch.

Native macOS PTY replay used the same candidate revision and generated
Thumb bytes in unrestricted and ARMv6T2 Decode. The checked frames show
the two IT conditions, all four stored bytes of the rejected word, and
the following narrow instruction. Unrestricted Decode shows the
`LDAEXB` operands. ARMv6T2 shows the revision diagnostic. Both runs
preserved the input bytes and modification time and restored termios.

Baseline `MRS` and `MSR` enforce their fixed fields and reject PC
as the transferred register. A zero `MSR` field mask is rejected for
register writes and immediate writes to SPSR. The zero-mask CPSR immediate
selector belongs to the hint space. A32 immediate writes display the rotated
value, with all 4,096 immediate fields checked for both PSRs and both storage
orders. The sampled T32 forms preserve active IT conditions and the
ARMv6T2 SP restriction. The unrestricted profile retains Armv8-A SP operands.
These transfers carry no static address operand.
[Arm ARMv6 MRS](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=224) ·
[Arm ARMv6 MSR](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=226) ·
[Arm A32 and T32 system instructions](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=1976)

The Windows x64 console comparison used licensed HIEW 8.63 and hiewbie
`240e4a9c` at 80×25 and 100×30. A generated ARM ELF32 contained 12 A32 words
at file offset `0x100`, including the current and saved PSR reads, register
writes, rotated immediates, and four rejected operands. Both programs display
the immediate values `0x80000000` and `0x02000000`. HIEW uses `cs`,
`CPSR_f`, and `SPSR_cxsf` where hiewbie uses `hs`, `apsr_nzcvq`,
and `spsr_fsxc`. HIEW displays mnemonics for the PC and zero-mask SPSR
cases and marks the damaged fixed-field word `#UD`. Hiewbie displays
the four stored bytes with an encoding diagnostic in all four cases.
The T32 checks use the Arm encoding rules and shared replay.

Unrestricted A32 and T32 decode the ARMv7VE banked-register transfers using
the five-bit selector and the separate saved-status bit. A32 `e1000200`
selects `r8_usr` and `e1000300` selects `lr_irq`. Both instruction sets use
the same banked names, including `elr_hyp`. Shared replay checks all 64
selector and saved-status combinations in both directions, every general
register value, both byte orders, fixed-bit violations, truncated words,
and active Thumb IT state. Unallocated selectors retain their raw bytes
with a diagnostic. The versions before ARMv7 exclude banked transfers.
Aligned F6 steps over a wide banked row without generating a target.
Execution-mode and privilege restrictions require runtime state.
[Arm banked register allocation](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=1961) ·
[Arm banked MRS and MSR encoding](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=1978)

LLVM MC 23.1.6 independently assembled reads and writes for all 33 named
banked registers in A32 and T32. Hiewbie `b1c55eb8` matched all 132
encodings and operands in both storage orders. A paired Windows x64 console
run at 80×25 and 100×30 used a generated ELF32 with eight allocated A32
transfers, three invalid operands, and a following `mov`. Licensed HIEW
8.63 showed `#UD` for all 11 transfer words. Hiewbie decoded the eight
allocated transfers, kept each invalid word as four raw bytes with a
diagnostic, and decoded the same following `mov`.

Generic coprocessor instructions retain the selected register numbers, both
opcode fields where present, and the original instruction width. This covers
CP14 and CP15 transfers, including CP15 barrier and wait operands. An `MRC`
with the encoded flag destination displays `apsr_nzcv` and supplies no branch
target. The paired forms check register roles and report identical `MCRR`
inputs as invalid before ARMv7. The memory forms check
the reserved selector and PC writeback, and preserve the signed displacement,
long spelling, and unscaled unindexed option. CP15 retains the primary
`MCR`, `MRC`, `MCRR`, and `MRRC` forms. CP15 memory operations, `CDP`, and
second-space forms retain four bytes with an undefined-operation diagnostic
and no address or target. This applies in A32 and wide T32. Individual system
registers and operations, such as ARMv6 cache range transfers, have narrower
revision and CPU availability. The p10/p11 space retains its separate
SIMD and floating-point treatment.
[Arm ARMv6 coprocessor instructions and addressing modes](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=138) ·
[Arm ARMv6 CP15 access rules](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=685) ·
[Arm T32 coprocessor allocation](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=249) ·
[Arm ARMv7 CP15 rules](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=1442)

Unrestricted Decode follows the Armv8-A SP operand rule for primary T32
CP14 and CP15 `MCR`, `MRC`, `MCRR`, and `MRRC`. The ARMv6T2 profile
retains the earlier register restriction and keeps each rejected word as
four raw bytes. The legacy generic and second-space register forms retain
their SP restriction. The `MRC` flag destination and the distinct
destinations of `MRRC` continue to follow their separate encoding rules.
[Arm DDI 0487B.a, MCR and MCRR](https://cs140e.sergio.bz/docs/ARMv8-Reference-Manual.pdf#page=3249) ·
[Arm DDI 0487B.a, MRC and MRRC](https://cs140e.sergio.bz/docs/ARMv8-Reference-Manual.pdf#page=3271)

LLVM MC 23.1.6 targeting `thumbv8a-none-eabi` assembled CP14 and CP15
controls for all four forms, including SP in either paired-register slot.
The [system fixture](../tests/fixtures/arm-system-revision.tsv) checks
classic Thumb boundaries, exact operands, truncation, and rejected field
mutations. The [stateful replay](../tests/fixtures/arm_system_conformance.rs)
changes the profile with a previous F6 hit, checks both IT slots, and
verifies Follow, Return, and the original source bytes of the next branch
in both instruction byte orders.

Native and WASM replay check the assembled operands and reserved cases in
little-endian and BE32 storage. Classic Thumb keeps its two-byte boundary
for detached call suffixes. ARMv6T2 consumes four bytes and one IT slot
for a coprocessor operation inside an IT block. A valid PC-relative `LDC`
contributes its first memory address to aligned F6. Generated cases assert
A32 PC+8, aligned Thumb PC+4, 32-bit wrapping, exact stored source bytes,
Follow and Return, and removal and restoration of the operand after an
invalid edit and Undo. The coprocessor determines the transfer length at
runtime. [Linked ELF32 replay](../tests/fixtures/arm_mode_navigation_conformance.rs)
checks that changing the coprocessor field to CP15 suppresses the literal
reference and keeps the following row available. Undo restores the original
bytes and reference. The same replay checks LE, BE32, and BE8.

On generated ELF32 input in Windows at 80×25 and 100×30, both viewers kept
the 12 A32 instruction boundaries and decoded the four primary CP15 controls.
HIEW 8.63 displayed generic mnemonics for five undefined CP15 words. Hiewbie
kept those words as diagnostic rows and displayed the neighboring CP6 and CP9
literals. HIEW interpreted the generated Thumb ELF32 rows as A32. Hiewbie
decoded the T32 `MCR` with the preceding IT condition and kept each undefined
T32 word as four bytes at both sizes. The Chromium replay checks the signed
CP6 literal and the single valid aligned F6 source beside a CP15 word.

Decode names the permanently undefined `UDF` encodings and shows their
unsigned immediate. A32 `UDF` is unconditional. Narrow Thumb `UDF` works in
every version. Wide `UDF.W` occupies four bytes in ARMv6T2 and unrestricted
Thumb. ARMv6 treats its prefix as an unmatched halfword and inspects the
following halfword independently. Inside a Thumb IT block, either width
inherits the slot condition and consumes one slot. Arm deprecates this use.
The system fixture checks both storage orders, immediate limits, nearby
opcodes, and truncated input. In ARMv6T2 aligned F6 skips the interior of the
wide form even if its second halfword resembles a narrow reference.
[Arm UDF encodings](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=759).

A paired Windows x64 console run opened generated ARM ELF32 files with code
at file offset `0x100`. HIEW 8.63 displayed `#UD` for the three A32 `UDF`
controls. Its 16-bit ARM view displayed all three narrow `UDF` controls as
branches and decoded the second halfword of `UDF.W` as an independent
instruction. Hiewbie displays the named trap and immediate for each width
in every version that has it. The Windows run also confirmed the
condition suffixes and four-byte boundary inside the Thumb IT example.

## PC writes and Thumb IT

Decode treats register branches, register-list loads into PC, data-processing
writes to PC, exception returns, and table branches as control flow. A
destination that depends on runtime state remains unresolved. Reference
analysis uses the same instruction boundaries and IT rules.

An otherwise permitted Thumb instruction that writes PC belongs in the final IT slot.
`CPS` and `SETEND` are prohibited in every slot. A rejected row keeps its
original bytes, emits no destination, and clears the known condition for the
next row. The TBB and TBH checks enforce the Armv7 fixed bits and register
constraints. The table index still requires a runtime register value when
the base is PC.
[Armv7 ITSTATE](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=52) ·
[Armv7 TBB and TBH](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=737) ·
[Armv7 CPS](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=1964) ·
[Armv7 SETEND](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=605)

The [PC-write fixture](../tests/fixtures/arm-pc-write.tsv) includes LLVM MC
encodings, ordinary instructions that read PC, and reserved table-branch
neighbors. Native and WASM replay exercise little-endian and BE32 storage,
both IT positions, and failed branch navigation with an unchanged cursor
and history.

## Thumb-2 integer operands and instruction boundaries

The [Thumb-2 integer fixture](../tests/fixtures/thumb-integer.tsv) verifies
bit-field insert, clear and extract, `USAD8` and `USADA8`, immediate `LSR` and
`ASR`, and both `SRS` address forms. `BFI` and `BFC` show the field width,
and `SRS` shows all five bits of its destination mode. The LLVM-assembled
examples run in unrestricted Decode and in ARMv6 and ARMv6T2. ARMv6 reads those same inputs using classic halfword boundaries.
The tests also cover mutated fixed bits and invalid registers or ranges,
truncated rows, the condition on `USADA8` in an IT block, and both
little-endian and BE32 storage.

Unrestricted Thumb and `armv6t2` retain all four bytes when the first halfword
identifies an unknown 32-bit encoding. A truncated 32-bit row retains the
available bytes. Decode and instruction-aligned reference scanning resume at
the following instruction. Byte-stepping can still investigate the second
halfword as a separate candidate.
[Arm Thumb encoding](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=232) ·
[Arm USADA8](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=795) ·
[Arm SRS](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=1990)


## Thumb-2 multiply and divide

The [multiply fixture](../tests/fixtures/thumb-multiply.tsv) covers all 512
opcode, selector, and auxiliary-field combinations for a fixed register set.
It also covers PC operands, paired result registers, SP forms, and truncated
tails. Replay checks preserve the full four-byte span and withhold references
for rejected words. Exchange and rounding suffixes distinguish the actual
operation. The instruction condition follows the variant suffix inside Thumb IT.

ARMv6T2 accepts the assembled multiply forms with ordinary operands. The
unrestricted profile also decodes the tested SP forms permitted by Armv8-A
and both hardware divide instructions. ARMv6T2 reports those encodings as
outside its revision. An independent 1,024-word LLVM MC 23.1.6 sweep compared
allocation and operands across four register tuples. Exact reassembly with
hardware divide enabled confirmed 93 words. The assembler rejected PC
operands and equal paired destinations that LLVM's disassembler alone accepts. All 1,024 results agreed with those expectations after normalizing
register aliases and width suffixes.
[Arm Thumb multiply allocation](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=247) ·
[Arm Thumb long multiply and divide allocation](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=248) ·
[Arm A32/T32 instruction constraints](https://documentation-service.arm.com/static/6581e8f6b52744113be5f471#page=421)


## Thumb-2 register data processing and CRC

The [register conformance corpus](../tests/fixtures/thumb-register.tsv) varies
both selectors across four register and fixed-field combinations, with additional
SP and PC cases. It covers register shifts, extend and rotate, signed and unsigned
parallel arithmetic, saturation, reversal, selection, and count leading zeros.
The adapter checks the fixed second-halfword nibble, the extension rotation
encoding, and the repeated source in the reverse and count encodings.
Invalid words retain the complete row and do not produce reference metadata.
ARMv6T2 excludes SP operands that Armv8-A permits in these instruction groups.

A separate 3,072-word sweep with LLVM MC 23.1.6 used isolated disassembly and
exact reassembly under `thumbv8a-none-eabi`. The 518 expected valid words exclude
four `SEL` forms with PC, which the Arm instruction constraints mark
unpredictable. The decoder agrees on allocation, operands, and mnemonics after
normalizing numeric syntax and width suffixes. Aligned reference replay skips
the entire invalid row even when its second halfword resembles a branch.
[Arm register data-processing allocation](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=243) ·
[Arm miscellaneous operations](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=246) ·
[Arm SEL operands](https://documentation-service.arm.com/static/6581e8f6b52744113be5f471#page=392)

ARMv8 and unrestricted Decode recognize all six A32 and T32 CRC32 and CRC32C
mnemonics. The other versions retain the bytes and report these instructions
as unsupported. Reserved widths, PC operands, A32
conditions other than AL, and CRCs within a known Thumb IT block are rejected.
Tests use LLVM MC with `armv8a-none-eabi` and `+crc` and replay both
instruction byte orders. The Armv8.1-M PACG, AUTG, and BXAUT encodings that
overlap the multiply groups retain raw bytes and report their M-profile
requirement.
[Arm CRC32 and CRC32C encodings](https://documentation-service.arm.com/static/6581e8f6b52744113be5f471#page=95) ·
[Armv8.1-M PACBTI instruction families](https://documentation-service.arm.com/static/65f03302e1542617e2aa538a#page=13)


## 16-bit special register operations and static BX

The [special-register corpus](../tests/fixtures/thumb-special.tsv) checks all
1,024 encodings in the 16-bit special data and exchange group. Both supported
instruction byte orders run under the unrestricted, ARMv6, and ARMv6T2
profiles. LLVM MC 23.1.6 isolated disassembly and exact reassembly supply
the expected mnemonics. Arm operand rules refine the assembler results for
PC operands and the Armv8-M Security Extension. ARMv6 rejects the special
low-register `ADD` form. High-format `CMP` requires a high register.
Classic ARMv6 permits PC as the second operand of `CMP` and permits
`ADD PC, PC`. ARMv6T2 and unrestricted Decode apply the later PC restrictions.
Altered `BX` and `BLX` fixed bits do not create A-profile
branches. Recognized `BXNS` and `BLXNS` words retain their bytes and report the
M-profile extension. Ordinary register destinations require runtime state.
[Classic Thumb ADD](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=525) ·
[Classic Thumb CMP](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=554) ·
[Arm special data allocation](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=224) ·
[Later Thumb CMP](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=370) ·
[Armv8-M register exchange](https://documentation-service.arm.com/static/66b9cafa32f35b31ceb30a11#page=584)

Word-aligned A-profile `BX PC` has a static ARM destination at source VA + 8
in A32 and source VA + 4 in Thumb, modulo the 32-bit address space. A
halfword-only aligned Thumb source is invalid. The Thumb form can occupy the
final IT slot and contributes a branch reference. Follow checks the entire
minimum instruction span and any automatic mapping-symbol boundary before
recording history. Return restores the source interpretation.
[Arm BX with PC](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=351)

Thumb `MOV PC, PC` uses source VA + 4, wraps at 32 bits, and remains in
Thumb state. Its branch label and F6 reference use the same checked target.
The final IT slot retains the condition in the instruction text. Earlier
slots reject the write without a source reference.
[Arm Thumb MOV](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=487).

Classic Thumb `ADD PC, PC` doubles source VA + 4 modulo 32 bits and stays
in Thumb state. A byte-detached row has no static destination. The linked
ELF32 replay covers little-endian, BE32, and BE8, including a Thumb mapping,
the exact F6 source, Follow and Return across the mapped section, and reference
invalidation after selecting ARMv6T2. The following `CMP R0, PC` retains
its two stored bytes and supplies no branch destination.

In ARMv6 Thumb, a classic immediate call spans four bytes only for a valid
prefix and matching `BL` or `BLX` suffix. An unmatched prefix consumes two
bytes, and a detached suffix explains the missing runtime link register.
The reserved low bit of a classic `BLX` suffix is invalid. The rest of the
stream remains independently decodable, so F6 can find the following
narrow branch. A prefix at a truncated input boundary reports truncation.
`BL` stays in Thumb and `BLX` aligns the PC base to a word and enters ARM.
The [shared replay](../tests/fixtures/thumb_integer_conformance.rs) checks
LLVM MC 23.1.6 encodings in both instruction byte orders, Follow and Return,
exact F6 source bytes, and the 32-bit PC wrap.
[Arm classic Thumb calls](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=2490).

Changing the explicit architecture, ARM revision, instruction byte order,
raw mode, or raw base invalidates the branch labels, reference results, and
branch, operand, and F6 reference return positions derived from the previous
analysis context. A branch-driven mode exchange keeps its return position,
and ordinary Goto and byte search retain their history. The reference-list
query position remains available under the new interpretation.
The [shared BX replay](../tests/fixtures/arm_pc_write_conformance.rs)
checks both return keys before and after an instruction byte-order change.

## Multiple transfers and narrow system instructions

A32 and narrow Thumb multiple transfers require a nonempty register list.
Wide Thumb transfers require at least two registers and validate the base,
writeback, and reserved list bits. The wide forms reject simultaneous LR
and PC loads. A valid PC load remains an indirect transfer. A32 user-bank
transfers preserve the `^` suffix and reject a writeback bit. A32 displays
increment-before as `LDMIB` or `STMIB`, including conditional user-bank
forms and exception returns. Unrestricted Decode applies the Armv7 and
later constraint against loading the listed base with writeback, including
exception returns. ARMv6 and ARMv6T2 retain the encoding with an unknown
base value after writeback. Ordinary A32 stores permit a listed base.
With writeback, the stored base value is unknown when a lower register
precedes it. Rejected rows keep all four bytes and provide no target.
The [multiple-transfer replay](../tests/fixtures/arm_system_conformance.rs)
checks all four addressing modes, valid and reserved lists, both
instruction byte orders, and the three revision selections.

Narrow Thumb `SETEND` and `CPS` check the fixed fields and the nonempty
interrupt mask for `CPS`. In ARMv6T2, reserved narrow hints consume their IT
slot as a NOP while retaining the original bytes. The
[Thumb fixture](../tests/fixtures/thumb-multiple-system.tsv) and the
[A32 cases](../tests/fixtures/arm-system-revision.tsv) exercise the accepted
forms and rejected neighbors in both instruction byte orders.
An allocation comparison with LLVM objdump 23.1.6 covered all 59,392 narrow
halfwords from `0000` through `E7FF` in each revision. The remaining 275
ARMv6 and 237 ARMv6T2 differences are LLVM-accepted words that hit the
documented constraints on special register operations, profile-specific
branch exchange forms, empty CPS masks, or IT conditions.
[Arm narrow miscellaneous encodings](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=226) ·
[Arm Thumb LDM encodings](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=397) ·
[Arm A32 LDMIB](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=405) ·
[Arm A32 STMIB](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=671) ·
[Arm A32 user registers and exception return](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=1972).

LLVM MC 23.1.6 produced matching bytes and operands for 240 legal
A32 controls in both instruction byte orders. A generated ELF32 with
12 controls ran in licensed Windows HIEW 8.63 and hiewbie `2a7f4ecb`
at 80×25 and 100×30. Both preserved the complete stored rows. HIEW
displayed both overlapping loads and used conditional spellings such
as `stmneib`. Hiewbie displays the overlapping loads under ARMv6 with
unified syntax such as `stmibne`. Unrestricted Decode reports the two
overlaps as invalid. The same candidate verified both versions and
terminal restoration in a macOS PTY. Packaged Chromium found only the
subsequent checked direct branch when scanning across those rows.

## A32 integer data processing and PC writes

The immediate, immediate-shift and register-shifted forms of the 16
classic data-processing operations share the instruction allocation and
operand checks in Decode and aligned F6. Test and compare check their
reserved destination field. Move and bitwise NOT check their reserved first
operand field. Register-controlled shifts reject a PC operand in any
applicable register field. Adjacent multiply, extra transfer, system,
MOVW/MOVT, and unconditional encodings keep their own decoding paths.
[Arm A32 data-processing allocation](https://support.arm.com/documentation/ddi0597/2023-06/A32-Instructions-by-Encoding/Data-processing-and-miscellaneous-instructions) ·
[Arm A32 register-controlled ADD operands](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=312).

A32 ADR displays the checked address produced by adding or subtracting a
rotated immediate from the architectural PC. Flag-setting ADD and SUB retain
their arithmetic spellings. When a data-processing instruction writes PC and
the input comes solely from the instruction and its address, Decode and F6
can identify a code destination. The ARMv6 and ARMv6T2 profiles preserve ARM
state and align the result to four bytes. In the unrestricted profile, only
a result whose two low bits are clear gives the same answer across revisions.
Other results explain that the processor revision determines alignment or
mode. Branches depending on registers, carry, or saved processor state remain
unresolved. Wrapped 32-bit address arithmetic and checked file backing are
independent. [Arm ADR](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=320) ·
[Arm ALUWritePC](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=48).

The [shared fixture](../tests/fixtures/a32_data_processing_conformance.rs)
checks both instruction byte orders, all 48 positive operation/form pairs
assembled by LLVM MC 23.1.6 for ARMv6, and the neighboring operand failures.
It also checks numerical branch targets, source bytes, address-space
boundaries, reference hits, and return navigation.

### A32 bit fields and wide moves

ARMv6T2 and unrestricted Decode recognize `BFC`, `BFI`, `SBFX`, and `UBFX`.
The insert encoding with source field 15 selects `BFC`. Insert and clear
require `msb >= lsb`. Signed and unsigned extraction require `lsb + width`
to fit in 32 bits. `MOVW` distinguishes the wide encoding from the classic
modified immediate `MOV`. The wide move forms preserve the condition and
the full 16-bit immediate. Bit fields and wide moves reject PC as the
destination. Extract also rejects PC as a source. Rejected rows keep all
four bytes and supply no control-flow or memory operand. ARMv6 reports
these instruction families as outside its selected profile.
[Arm BFC and BFI](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=334) ·
[Arm SBFX](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=599) ·
[Arm UBFX](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=757) ·
[Arm MOV immediate and MOVT](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=485)

The [shared replay](../tests/fixtures/arm_media_conformance.rs) checks
every pair of five-bit range fields for each bit-field operation in both
instruction byte orders. LLVM MC 23.1.6 assembled the six controls with
`-triple=armv6t2-none-eabi` and independently matched 2,472 words across
all valid bit-field ranges, the fifteen conditions, and wide-move
immediates and destinations. Mutations cover PC operands and truncation.
The [linked ELF32 replay](../tests/fixtures/arm_mode_navigation_conformance.rs)
checks rejected `BFI` and `MOVW` words beside marked data and a real
branch. It verifies the exact F6 source, Follow, Return, edit, and Undo in
LE, BE32, and BE8.

On the same generated ARM ELF32, licensed Windows HIEW 8.63 and hiewbie
kept all 12 row boundaries at 80×25 and 100×30. HIEW displayed `#UD` for
the four valid bit-field controls and rendered valid wide moves as
`TST` or `CMP`. Hiewbie displays the instructions and operands specified
by Arm, including `MOVW` into SP. The invalid destination and range words
retain their four stored bytes with diagnostics. Both viewers display the
following classic `MOV`. Packaged Chromium also checks the exact F6
source after a rejected wide move and Return to the destination.

## A32 single-register transfers

A32 word and byte transfers check the operand roles for immediate and shifted
register offsets, including pre-indexed, post-indexed, and unprivileged forms.
PC is invalid as the offset register, as the transfer register for byte
operations and `LDRT`, and as the base with writeback. Writeback also rejects a
base equal to the transfer register. Rejected rows keep their four source bytes
in Decode and aligned F6. The checks leave the adjacent media and unconditional
preload encodings available.

Aligned, immediate `STR` and `STRB` using PC as the base and no writeback
expose their wrapped 32-bit memory address in Decode and F6. The
[shared fixture](../tests/fixtures/arm_literal_conformance.rs) checks the source
bytes, exact reference offsets, and navigation in both storage orders.
[Arm LDR register](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=415) ·
[Arm LDRT](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=467) ·
[Arm STR immediate](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=675).

Decode preserves subtraction of zero as `-0x0` in A32 and T32 transfers,
including pre-indexed writeback, PC-relative literals, and coprocessor
memory operands. Positive zero in an ordinary offset can use the omitted
offset spelling. The shared fixture uses LLVM MC 23.1.6 words and checks
instruction bytes, ARMv6 and ARMv6T2 boundaries, and the same aligned F6
destination in both storage orders. [Arm LDR literal subtraction zero](https://support.arm.com/documentation/ddi0597/2021-03/Base-Instructions/LDR--literal---Load-Register--literal--).

On generated ELF32 input at 80×25 and 100×30, both Windows viewers kept
the 12 A32 instruction boundaries. Licensed HIEW 8.63 omitted subtraction
of zero in register-based operands and displayed the computed addresses of
PC literals. Hiewbie shows the stored subtraction sign, including in the
post-indexed control. HIEW decoded the generated Thumb ELF32 as A32. Hiewbie
rendered the T32 transfers and carried the IT condition onto the single
writeback row at both sizes.

## A32 halfword, signed, and dual-register transfers

Halfword and signed transfers check the transfer register, the fixed bits and
register used for a register offset, and the base used with writeback. Dual
transfers require an even first register with a second register below PC. Dual
loads also reject an offset register that overlaps either destination. Valid
unprivileged `LDRHT`, `STRHT`, `LDRSBT`, and `LDRSHT` require ARMv6T2.
The checks leave multiply, SWP, and exclusive transfers in their own allocations.
[Arm extra load/store encoding](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=201) ·
[Arm unprivileged instruction allocation](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=202) ·
[Arm LDRD register constraints](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=431).

Aligned, immediate `STRH` and `STRD` with PC as the base and no writeback
expose their wrapped 32-bit memory address in Decode and aligned F6. The
[shared fixture](../tests/fixtures/arm_literal_conformance.rs) checks
instruction boundaries, both storage orders, and the exact source bytes for
each load or store referencing a shared address.
[Arm STRD immediate](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=687) ·
[Arm STRH immediate](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=701).

A separate check against the Arm operand rules covered 884,736 words across
all addressing selectors and all base, transfer, and offset registers. It
varied four immediate displacements, a reserved register-offset bit, and the
AL and NE condition codes. The sweep compared recognition,
four-byte row spans, and static memory operands.

The licensed HIEW 8.63 Decode view on Windows x64 ConPTY retained the same
four-byte row boundaries across 16 generated ARM ELF32 instructions. It
displayed mnemonics for four malformed words with a PC data register, a
load/offset register overlap, a PC offset, or a PC base with writeback.
Hiewbie keeps the same spans and reports the Arm operand diagnostics. Valid
dual transfers show both data registers.

## Thumb-2 single-item transfers

Wide byte, halfword, signed, and word transfers validate register offsets,
immediate forms, pre- and post-indexing, unprivileged aliases, and literal
addresses. Rejected rows keep all four bytes and supply no operand or branch
metadata. Register-offset PC, a store with a PC base, and writeback that
overlaps the transfer register are rejected in every version. Some SP data
and offset register forms require ARMv8 or unrestricted Decode.

The memory-hint slots distinguish PLD, PLDW, PLI, and reserved hints with NOP
behavior. ARMv6T2 treats the later PLDW slots as NOP and reports PLI as an
ARMv7 instruction. PC-relative PLD and PLI provide their checked address to
Decode and F6. Reserved hints provide no reference. LDR PC retains its
indirect target and may occur only in the last slot of a known IT block.
Display keeps the sign of a negative zero offset.

The [fixture](../tests/fixtures/thumb-single-transfer.tsv) uses LLVM MC 23.1.6
and hand-encoded boundary cases derived from Arm's allocation and operand
rules. Shared tests cover both instruction orders, exact rejected spans,
truncation, IT, PC wrapping, and the original source bytes in F6.
[Armv7 load and store allocation](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=237) ·
[Armv8-A T32 single transfers](https://documentation-service.arm.com/static/61c04ba12183326f217711e0#page=1384).

## Thumb-2 dual-register transfers

T32 `LDRD` and `STRD` distinguish immediate offset, pre-indexed
writeback, and post-indexed writeback. They preserve the encoded sign
of zero, including the PC-relative load. Writeback rejects a base
that overlaps either data register. `LDRD` requires distinct
destinations. `STRD` can read the same source twice. A store cannot
use PC as the base, and neither instruction can put PC in the data
pair. Unrestricted Decode permits SP in the data pair under the
Armv8-A rules. ARMv6T2 permits SP as the base and reports the later
data-register use as unsupported. Rejected rows keep all four bytes
and provide no static address or branch destination.

The allocation leaves the adjacent exclusive, acquire/release, and
table-branch forms with their own decoders. The [shared register
matrix](../tests/fixtures/arm_literal_conformance.rs) covers every
register combination, both signed offsets and storage orders, IT
conditions, and every literal displacement. PC-relative loads use the
same aligned and wrapped address in Decode and F6. [Linked ELF32
replay](../tests/fixtures/arm_mode_navigation_conformance.rs) checks
LE, BE32, and BE8, exact reference source bytes, Follow and return,
edit and Undo, and retirement of the hit in classic ARMv6 Thumb.
The browser checks that a damaged literal load producing the same
encoded address adds no F6 hit.
[Arm LDRD immediate](https://documentation-service.arm.com/static/668bf4af69e89f01e39c4cd2#page=182) ·
[Arm LDRD literal](https://documentation-service.arm.com/static/668bf4af69e89f01e39c4cd2#page=185) ·
[Arm A32 and T32 base instructions](https://support.arm.com/documentation/ddi0597/2025-12/Base-Instructions).

LLVM MC 23.1.6 produced matching bytes and operands for 7,168 legal
load and store controls covering the displacement range in both
instruction byte orders. A licensed Windows HIEW 8.63 comparison with
hiewbie `ee28d0fd` used a generated fixture at 80×25 and 100×30. HIEW
marked the first halfword of the ten wide controls undefined and
processed the second as a separate instruction. Both editors retained
the two narrow MOV controls. Hiewbie kept the full widths, checked the
register pairs, and preserved negative zero. A macOS PTY on the same
revision followed the checked literal at file offset `0x70`, found its
source at `0x20` with F6, preserved the damaged row at `0x28`, and
restored terminal settings with the fixture bytes and timestamp intact.

## Literal-pool loads and references

ARMv6 Decode recognizes A32 `LDRB`, `LDRH`, `LDRSB`, `LDRSH`, and `LDRD`
literal loads. Their wide Thumb counterparts require Thumb-2. The A32 dual load
deduces the second register from the encoded even register. T32 defines each
register independently and scales the displacement by four. Rejected register
pairs retain their full four-byte spans. The ARMv6T2 profile also rejects the
later T32 forms using SP as a destination.

The [shared tests](../tests/fixtures/arm_literal_conformance.rs) use LLVM MC
23.1.6 `armv6-none-eabi` and `thumbv6t2-none-eabi` encodings. They verify the
original bytes, conditions, and memory addresses in both storage orders,
including truncated rows, wrapped 32-bit addresses, and a Thumb IT block.
Aligned F6 finds the literal load's original source bytes as a PC-relative
reference. [Arm literal load encodings](https://documentation-service.arm.com/static/61c04ba12183326f217711e0#page=187).

The [ARM Mach-O32 fixture](../tests/fixtures/macho_dyld.rs) checks
`LDR PC` navigation in both directions. The loader rebase supplies the
stored state bit. Tests check the separate Hex slot, the original viewport
on return, a runtime bind, and an incomplete or misaligned destination.
In an independent armv7 dylib linked by Apple ld, `dyld_info` reported a
rebase at `0x8000` to `0x7005`. Decode followed the `LDR PC` at `0x7000`
to Thumb code at `0x7004`. The reference list reported the four original
bytes at `0x8000` and the rebase opcode's file offset `0xC003`. The linker
ended the opcode stream at the declared length.
On that same dylib in the registered Windows HIEW 8.63 console, automatic
Decode displayed x86 instructions around `0x7000`. Pressing `1` at `0x7000`
left the cursor there.

## Return-state stores and Jazelle branch exchange

A32 RFE accepts all four addressing forms, and T32 RFE accepts the two
Thumb-2 forms. Both reject PC as the base and retain the four original
bytes when fixed fields are malformed. Thumb permits RFE and the
exception-return form of SUBS only outside IT or in the final IT slot.

The ARMv6T2 profile renders the zero-immediate T32 exception return as
`subs.w pc, lr, 0x0`. Unrestricted Thumb Decode uses the later `eret.w`
alias. A32 ERET is outside both explicit ARMv6 profiles. These returns
require runtime state to resolve a target, so they have no static branch
label. The [exception-return fixture](../tests/fixtures/arm-exception-return.tsv)
pairs 439 LLVM-assembled encodings with 104 malformed encodings and checks
both storage orders.
[Arm RFE](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=1986) ·
[Arm ERET](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=1968) ·
[Arm SUBS exception return](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=1996).

A32 SRS uses all four addressing forms, and T32 SRS uses two. Both check
the fixed fields, retain the five-bit processor-mode operand, and reject
unallocated destinations and the Hyp stack. Monitor requires the
Security Extensions, which start with ARMv6K here. Current
privilege and security state depend on runtime context. Thumb SRS may
carry an IT condition. The [system replay](../tests/fixtures/arm_system_conformance.rs)
checks all 32 destination values, every fixed bit inside the allocated
forms, writeback, truncation, and valid and damaged IT blocks.

On the licensed Windows HIEW 8.63 reference at 80×25 and 100×30, the
four sampled valid A32 forms show `#UD`, while the word with a reserved
destination of zero shows `srsdb`. In the reference's Thumb mode, the
sampled wide instructions show an undefined first halfword and a
separately decoded second halfword. Hiewbie `8e56d54` uses the Arm
instruction forms and retains all four stored bytes in the rejected
SRS rows.

A32 and T32 BXJ display the source register while leaving the destination
unset. Following the branch reports that runtime register state is required.
The shared branch tests check both storage orders, reserved operands, and
the last-slot restriction in Thumb IT.
[Arm SRS reference](https://documentation-service.arm.com/static/6245c734b059dc5ff9a8bdab#page=342) ·
[Arm BXJ reference](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=352).

## A32 preload

A32 recognizes the immediate and shifted-register forms of `PLD`, `PLDW`,
and `PLI`. `PLD` starts with ARMv5TE. `PLI`, `PLDW` and the reserved NOP slots
start with ARMv7, and the older versions keep these slots raw.
Fixed bits and forbidden PC operand roles are checked before the version. Disallowed words retain four original bytes and
have no address or branch target.
[Arm A32 allocation](https://support.arm.com/documentation/ddi0597/2025-09/A32-Instructions-by-Encoding/Unconditional-instructions) ·
[Arm assembly guide](https://documentation-service.arm.com/static/5e7b6a6216d2907d594035c4#page=220).

`PLD` and `PLI` with an immediate PC base provide the encoded address to
Decode and aligned F6. The address uses the A32 PC bias of eight bytes and
wraps at 32 bits. Detached unaligned rows have no static operand. Register
offsets and non-PC bases depend on runtime state. The [system replay](../tests/fixtures/arm_system_conformance.rs)
checks all 4,096 displacements for each mnemonic in both directions and
storage orders. LLVM MC controls cover the later shifted-register and
immediate forms. The [linked ELF32 replay](../tests/fixtures/arm_mode_navigation_conformance.rs)
checks LE, BE32, and BE8, exact F6 source bytes, Follow and return, the
mapping-symbol data boundary, a virtual-only destination, and invalidation
after edits, Undo, and profile changes. The packaged browser replay checks
that the ARMv6 and ARMv6T2 profiles omit the `PLI` hit while retaining the
adjacent load.
[Arm PLD literal](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=527) ·
[Arm PLI literal](https://documentation-service.arm.com/static/5f8daeb7f86e16515cdb8c4e#page=531).

The earlier paired Windows console replay displays the three `PLD` literal forms in both programs. HIEW prints their computed addresses and
reuses the destination number for two instructions that address the
same byte. Hiewbie prints the relative operand, including negative
zero, and gives each row a number. The arrow for the instruction that
addresses its own byte also differs. Both show a register operand for
the sampled PC-plus-register form.

On the linked ELF32 control, native macOS PTY runs with the ARMv6 and
ARMv6T2 profiles selected the preload with F6 and the next load with
Ctrl+F6. Both left the source bytes and modification time intact and
restored the terminal. The headless replay reports the two checked
source offsets and their exact four-byte instructions.

A separate licensed HIEW 8.63 and hiewbie `ccde5c81` replay used a
generated 12-word ARM ELF32 fixture at 80×25 and 100×30. Both programs
kept the same four-byte boundaries for all 12 words. HIEW decoded the
literal `PLD` and final `MOV` controls and displayed `#UD` for the
two `PLDW` forms, the four `PLI` forms, the reserved hint, and the
three invalid encodings. Hiewbie rendered the six named ARMv7 forms
and the reserved NOP slot according to the Arm tables. It kept the
bad PC base, bad PC index, and damaged fixed field as four-byte
diagnostic rows. The comparison measures Decode cells and widths at
the two console sizes.

Native macOS PTY replay of the same candidate revision opened a generated
raw file at the shared target. F6 selected the literal `PLI` at file
offset `0x40`, and Ctrl+F6 selected the adjacent load at `0x54`. F6
selected the load directly under ARMv6 and ARMv6T2. All three runs
preserved the input bytes and modification time and restored termios.

## Register branch exchange

A32 `BX`, register `BLX`, and `BXJ` require all twelve bits in their
fixed field. In the conditional instruction space, `BX PC` can expose the
aligned A32 PC+8 target. A32 `BLX PC` and `BXJ PC` keep their four source
bytes with an invalid-operand diagnostic. Other register destinations
require runtime state. Immediate `BLX` keeps its own unconditional
encoding and checked Thumb destination.
[Arm BLX register encoding](https://support.arm.com/documentation/ddi0406/c/Application-Level-Architecture/Instruction-Details/Alphabetical-list-of-instructions/BLX--register-) ·
[Arm BX and BXJ encodings](https://cpen432.github.io/resources/arm_arch_ref.pdf#page=352).

T32 `BXJ` qualifies in ARMv6T2 with an ordinary source register and can
appear only outside IT or in the final slot. The unrestricted profile also
accepts the Armv8-A SP operand. PC remains invalid. In classic ARMv6 Thumb,
the same input retains its two independent halfwords and supplies no target
for the unmatched link prefix.
[Arm A-profile BXJ encoding](https://support.arm.com/documentation/ddi0597/2023-12/Base-Instructions/BXJ--Branch-and-Exchange--previously-Branch-and-Exchange-Jazelle-).

The [register branch matrix](../tests/fixtures/arm_pc_write_conformance.rs)
checks each malformed A32 fixed field and each condition and register
combination in both storage orders. [Linked ELF32 replay](../tests/fixtures/arm_mode_navigation_conformance.rs)
checks four-byte recovery, a following F6 hit, edit, and Undo in LE, BE32,
and BE8. LLVM MC 23.1.6 independently assembled the conditional A32 controls
and T32 BXJ with ordinary registers.

On generated ELF32 input at 80×25 and 100×30, licensed HIEW 8.63 showed
`#UD` for the three damaged A32 fixed fields. It displayed `BLX PC` and
`BXJ PC` as instructions. Hiewbie rejects the PC operands according to
the Arm encoding constraints. HIEW interpreted the generated Thumb ELF32
rows as A32, so the Thumb results use Arm and LLVM evidence.

## Profile and navigation verification

The [ARM/Thumb profile story](https://github.com/stokaro/hiewbie/issues/72)
has the following coverage.

| Behavior | Verification |
| --- | --- |
| ARMv6 baseline and mode exchange | [Instruction tests](../crates/hiewbie-core/src/instructions/tests.rs) check independently assembled ARM and Thumb code, the original opcode span, PC bias, alignment, and address wrapping. |
| IT state and manual resynchronization | The instruction tests cover every condition and nonzero mask in both storage orders. [Analysis tests](../crates/hiewbie-core/src/analysis_tests.rs) cover mixed-width rows, retained boundaries, bounded recovery, malformed blocks, and unknown state. The [CLI tests](../crates/hiewbie/tests/analysis_cli.rs) exercise invalid encodings at aligned and odd offsets. The [browser smoke test](../scripts/web_smoke.mjs) repeats the odd-offset case with both byte orders. |
| Entry hints, overrides, and storage order | The [mixed ELF source](../tests/fixtures/arm-mapping.s), analysis tests, and CLI tests verify BE32, linked BE8, entry and mapping-symbol modes, explicit overrides, and retained raw bytes. |
| Checked destinations and context changes | The analysis tests and [shared BX replay](../tests/fixtures/arm_pc_write_conformance.rs) check complete mapped destinations, source-mode restoration, and stale results after byte, mode, revision, or storage-order changes. |
| Branches beyond an ELF mapping section | [Shared navigation replay](../tests/fixtures/arm_mode_navigation_conformance.rs) checks Thumb B and A32 BLX to the same unmarked executable bytes in linked little-endian, BE32, and BE8 ELF32. Follow keeps the statically determined Thumb mode. F6 finds the original stored branch bytes, and Return restores the selected row. |
| Thumb reference history | The same replay cycles between two distant IT blocks. The aligned scan restores each condition in both storage orders. The bytewise scan leaves the context unknown, and editing or undoing retires the saved hits. |
| Malformed input | The instruction tests retain the upstream strict-mode panic regression. The [portable corpus](fuzzing.md) verifies bounded progress for native and WASM decoding. |

The consolidated ARMv6 acceptance in
[#217](https://github.com/stokaro/hiewbie/issues/217) has no remaining mandatory
baseline case. The family inventory above maps every ARMv6 A32 and classic
Thumb allocation to its decoder path and fixture, while the extension table
and the version table give ARMv6K, Armv7, Armv8-A, optional coprocessor, VFP,
and Advanced SIMD forms an explicit disposition. The shared fixtures run through native and
WASM replay. Chromium additionally checks the changed system-transfer,
revision, IT-state, reference, and stored-byte behavior. Exact tested revisions
and platform runs remain attached to the finishing pull request and CI rather
than being inferred from cross-compilation.
