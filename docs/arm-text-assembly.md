# ARM and Thumb text assembly

The assembler takes the text that Decode shows for A32 and Thumb and returns
its encodings. HIEW 8.63 has no ARM assembler, so this is an addition of
hiewbie. The same core serves the [Decode assembler](commands.md#decode-assembler),
`--assemble`, the fill and XOR patterns, and the instruction search.

An encoding is offered only if Decode reads it back as the same instruction in
the selected version. The [tables](../crates/hiewbie-core/src/assembly/arm.rs)
are original Rust code, and no assembler or library is called.

## Input

- Enter one ASCII instruction of up to 256 bytes. Names of instructions,
  registers and fixed operands are case-insensitive. A semicolon starts a
  comment. Directives, labels, macros and several lines are not accepted.
- Numbers are hexadecimal. `0x` and `h` say the same, and `t` marks a decimal
  number. `lsl r0, r1, 10` shifts by 16. Decode shows some fields in decimal,
  and the input that it fills in has the `t`: `lsl r0, r1, 16t`. A `#` before
  a number is optional. Floating-point constants such as `#1.5` are decimal.
- Branches, ADR, literal loads and `cbz` take an absolute address:
  `b 1010`, `ldr r0, 2000`. A literal load also takes the brackets that Decode
  shows, `ldr r0, [2000]`. The same is true for the other instructions with an
  offset from PC: LDRD, VLDR, PLD, PLI, LDC and LDC2, and in ARM code STR, STRB,
  STRH, STRD, VSTR, STC and STC2. Thumb code has no stores relative to PC. `VA` or a dot before the number marks a virtual
  address. The editor gives a plain number the
  [meaning of the rows](commands.md#numbers-in-the-assembler), which is a file
  offset in Edit. A symbol name works in the same place, and `@name`
  forces the lookup of a name that looks like a number. `$` is the address of
  the instruction, and `$1` to `$8` are the
  [bookmarks](commands.md#bookmarks-in-the-assembler). `ldr r0, [pc, 10]` gives
  the offset itself.
- `r0` to `r15` and `sb`, `sl`, `fp`, `ip`, `sp`, `lr`, `pc` name the
  registers. `r13_usr` and the other banked registers work in MRS and MSR.
- Conditions follow the name: `addne`, `addsne`, `vaddne.f32`. `cs` and `cc`
  are `hs` and `lo`.
- `add r0, r1` is short for `add r0, r0, r1`. The three-register SIMD
  instructions need all three registers.

A constant that does not fit is tried with the opposite instruction, as other
assemblers do: `add r0, r1, -1` becomes SUB, `mov r0, -1` becomes MVN,
`cmp` becomes CMN, and `and` becomes BIC. ADC and SBC change in the same way.
If a value has several rotations, the smallest one is used.

## Length and order of encodings

A32 instructions have four bytes. Thumb instructions have two or four, and
the shorter encoding comes first. `.n` and `.w` request one of them. The
candidate list of the assembler has at most one encoding of each length.

Several words can have the same text, for example `nop` with ignored bits.
Text that is not changed keeps the bytes of the row.

The byte order is that of the instructions: little-endian, or big-endian for
BE32 and raw files with that setting. A linked BE8 image has little-endian
instructions.

## Architecture versions

The [selected version](arm-revision-coverage.md) limits the input. The message
names the version that is missing, `Requires ARMv6T2`, or says that the
selected one has dropped the instruction, `Not in ARMv8`. Without a selected
version all instructions of ARMv4T to ARMv8 are accepted.

`nop` is the hint of ARMv6K and ARMv6T2. In an older version it is refused,
and the commands that fill with NOPs write `mov r0, r0` in ARM and `mov r8, r8`
in Thumb.

## IT blocks

Assemble looks at the instructions before the address, as Decode does.

- After `it ne`, an instruction needs the condition `ne`. Another condition is
  refused, and so is a condition without an IT instruction before it.
- `adds r0, r1, r2` has two bytes outside a block and four inside.
  `addne r0, r1, r2` has two bytes inside.
- Only the row at the cursor changes. A new IT instruction gives the rows
  after it another meaning, and Decode shows it at once.
- If the state before the address is unknown, the instruction is treated as
  one outside a block. This also applies to patterns and searches. The search
  for `adds r0, r1, r2` compares bytes, so it also finds `addne r0, r1, r2`.

## Search

An instruction with an address operand is encoded again at each address, in
the same way as for x86 and AArch64. In an ELF image with mapping symbols, an
ARM search skips the Thumb and data regions, and a Thumb search skips the ARM
and data regions.

An [instruction mask](commands.md#search) such as `push*` is compared with the
text of Decode. In an IT block the text has the condition, so `movne*` finds
`movne r0, 0x1` and `movs*` does not. Braces are a set in a mask: write `?` for
the brace of a register list, as in `push ?r4*`.

A backward search by command does not stop at the second half of a 32-bit Thumb
instruction. The halfwords in front of the candidate tell which half it is. A
constant in front of the code can look like the first half. Search by byte then
finds the instruction.

## Coverage

| Group | Instructions |
| --- | --- |
| Data processing | All A32 and Thumb arithmetic, logical, move, compare, shift, multiply, divide, bit-field, extend, saturate, parallel and CRC32 instructions |
| Memory | Single, dual, multiple, exclusive, acquire and release, unprivileged and literal transfers, PLD, PLDW, PLI, SWP |
| Control flow | B, BL, BLX, BX, BXJ, CBZ, CBNZ, TBB, TBH, SVC, BKPT, UDF, HLT, returns from exceptions |
| System | MRS and MSR with fields and banked registers, CPS, SETEND, SRS, RFE, SMC, HVC, hints, barriers, coprocessor transfers |
| Floating point | VFP in half, single and double precision, with fused multiply, conversions, VSEL, VRINT, VMAXNM and transfers |
| Advanced SIMD | Integer and floating-point arithmetic, shifts, conversions, permutes, tables, constants, lanes and structure loads, with the cryptographic, dot product, BFloat16 and matrix instructions that Decode knows |

No text gives an encoding that the architecture leaves undefined or
unpredictable, for example a writeback register that is also loaded. Decode
shows such words as invalid, and they can be entered as bytes in Hex.

## Verification

The [assembler tests](../crates/hiewbie-core/src/assembly/arm/tests.rs)
assemble the text of generated words in every version and in IT blocks and
compare the meaning of all returned encodings. They also put PC, SP and other
registers in each register position. The words of the
[LLVM MC fixtures](arm-revision-coverage.md) for VFP and Advanced SIMD return
from their Decode text. Fixed examples check the choice of encodings, the
refusals for each version, and the messages. The
[command tests](../crates/hiewbie-core/src/command/arm_assembly_tests.rs)
check patches, NOP padding, replay, patterns and searches in both byte orders.
