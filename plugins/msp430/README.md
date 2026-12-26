# MSP430 instructions

[msp430.hxe](msp430.hxe) decodes code of the TI MSP430 and MSP430X in hiewbie,
for example of LaunchPad boards, sensors and other low-power devices. HIEW 8.63
has no decoder for them. Copy the package into the
[extension directory](../../docs/commands.md#installed-extensions) or load it with
**F11 → F2**.

| Profile | Processor |
| --- | --- |
| `msp430` (default) | MSP430, with 16-bit addresses |
| `msp430x` | MSP430X, with 20-bit addresses, the address instructions and the extension words |

## ELF files

An ELF file with the machine 105 chooses the decoder by itself, and the flags of
its header choose the profile:

| Flags | Profile |
| --- | --- |
| 45 in the low byte, from GNU as and ld for an MSP430X | `msp430x` |
| 26, 46, 47 or 54 in the low byte, which GNU binutils has for families with an MSP430X | `msp430x` |
| 10000001h, from mspgcc for an MSP430X | `msp430x` |
| 0, from the compiler of TI and from clang | `msp430x` |
| Any other value, such as 11 or 14 from GNU tools and 10000000h from mspgcc | `msp430` |

The flags 0 name no processor. An MSP430X runs the code of both, so such a file
opens as one. In a file for the 16-bit CPU, only words that are no code have
other rows then. To choose the processor yourself, press **Ctrl+A** in Hex or
Code, press **C** until the CPU row shows it and press **Enter**.

## Raw files

No header names the processor, so choose the decoder yourself:

1. Open the file and press **Ctrl+A** in Hex or Code.
2. Move to `msp430.msp430`. **C** changes the processor.
3. Press **F4**, type the address of the first byte, for example `C000`, and
   press **Enter**.
4. Press **Enter** to open Code.

In the browser, open the file, switch to **Hex** and load the package with
**Extensions → Load extension**. Each file needs it again. An ELF file then chooses
the decoder itself. For a raw file, run `analysis.set-raw-base` with
`{"address":"0xC000"}` in **Commands → Advanced commands**; a number without `0x` is
decimal. Choose the decoder and the processor in **Headers** on the toolbar and switch to
**Code**.

Without a terminal:

```sh
hiewbie --run-extension plugins/msp430/msp430.hxe --contribution decoder \
  --entry firmware.elf
hiewbie --run-extension plugins/msp430/msp430.hxe --contribution decoder \
  --base C000 --cpu msp430.msp430.msp430x firmware.bin
```

## Rows

The text has the syntax of TI, as in the chapter CPUX of the MSP430x5xx and
MSP430x6xx Family User's Guide (SLAU208). The encodings are as GNU objdump and
MSPDebug read them. The guides of TI could only be read in quotes of a web search.
These agree with the plugin on the fields of the extension words, the symbolic
mode, the names of the emulated instructions and the instructions that take no
immediate. No code ran on hardware for this plugin; where the tools differ, the
links below lead to tests of others.

- `.B` names a byte and `.A` 20 bits. A word has no suffix, and neither have
  `MOVA`, `CMPA`, `ADDA`, `SUBA`, `CALLA` and the instructions made of them.
- The registers are `PC`, `SP`, `SR`, `R3` and `R4` to `R15`.
- A number has four hexadecimal digits, five above 0FFFFh, and `h`, with a `0` in
  front of a letter: `#0C000h`, `&0200h`, `0002h(R4)`.
- The values of the constant generators are `#0`, `#1`, `#2`, `#4`, `#8` and
  `#-1`.
- An index is written without a sign, as TI does in `MOVA 8002h(R5),R6`. One from
  0FF00h to 0FFFFh, or with an extension word from 0FFF00h to 0FFFFFh, is shown as
  negative, as in `-0002h(R4)`.
- A symbolic operand and a jump show the address that they reach.
- `PUSHM`, `POPM`, `RRCM`, `RRAM`, `RLAM` and `RRUM` show their count, as in
  `PUSHM.A #3,R15`. `POPM` names the highest register, as `PUSHM` does.

An instruction that the guide calls emulated is shown by its name:

- `NOP`, `RET`, `BR`, `POP`, `CLR`, `INC`, `INCD`, `DEC`, `DECD`, `ADC`, `SBC`,
  `DADC`, `TST`, `INV`, `RLA`, `RLC`, `CLRC`, `CLRN`, `CLRZ`, `SETC`, `SETN`,
  `SETZ`, `DINT` and `EINT`. A constant that the name hides has to come from a
  constant generator: `ADD` with the number 1 in a word of its own stays
  `ADD #0001h,R5`. `RLA` and `RLC` stand for `ADD` and `ADDC` of an operand to
  itself, except `@Rn+`.
- With an extension word: `ADCX`, `DADCX`, `SBCX`, `CLRX`, `TSTX`, `INCX`,
  `INCDX`, `DECX`, `DECDX`, `INVX`, `RLAX`, `RLCX` and `POPX`.
- Of the address instructions: `BRA`, `RETA`, `CLRA`, `TSTA`, `INCDA` and `DECDA`.
  The number of the last four is in a word of its own, or it is R3. R3 stands for 2
  in `ADDA` and `SUBA`, and for 0 in `MOVA` and `CMPA`. The compiler of TI writes
  `INCDA R15` so, as the one word 03EFh.

An extension word can repeat an instruction on registers, as in `RPT #4 { RRAX R5`
or `RPT R6 { RLAX.A R5`. The brace is the notation of GNU as; TI writes
`RPT #4 || RRAX.W R5`. `RPTZ`, a name of this plugin, means that the instruction
takes the carry as 0. A rotate with such a carry is `RRUX`. `#0` can take the place
of a register there. The processor does not repeat an instruction with another
constant, `@Rn` or `@Rn+`, so the same extension word in front of `ADD #1,R5` shows
as `INCX R5`.

The immediate of a `.B` or `.W` instruction with an extension word has 16 bits; the
four bits above them are not shown.

Jumps, `CALL`, `BR`, `CALLA` and `BRA` with a number have a target. Its key
follows the target in Code, and **Backspace** returns. A target outside the file
has no key. The program counter is even, so the target of an odd number has bit 0
cleared, while the text keeps the number.

An address in the file, as in `&0200h` or of a symbolic operand, has a key that
opens the byte in Hex. A row with two of them has two keys. The
[reference search](../../docs/commands.md#reference-search) finds these rows. A call or branch through such an address, as in `CALL &0FFE0h`, has
the key of the word with the destination, with the mark `*`. An operand with a
register has no key.

A word that is no instruction shows as `#UD` with the reason and takes 2 bytes. In
the profile `msp430` an instruction of the MSP430X is `#UNK ; MSP430X` with its
full length. Addresses and targets wrap at 64 KiB in `msp430` and at 1 MiB in
`msp430x`. In `msp430x`, a symbolic operand of an instruction on words or bytes
without an extension word, in code below 64 KiB, stays below 64 KiB. `MOVA`,
`BRA` and `CALLA` add their index with its sign over all 20 bits: `0FE00h(R5)` is
200h below the address in R5.

## Differences from GNU objdump

`msp430-objdump` 2.40.50 writes other numbers and lower case. These are the main
other differences:

- A symbolic operand shows its address, where objdump shows the index and puts
  the address in a comment.
- `CMP` with the constant 0 is `TST`, `MOV` of 0 to memory is `CLR`, and `XOR`
  of -1 to memory or with `.B` is `INV`. objdump keeps `cmp`, `mov` and `xor`.
- `ADD` between two places in memory keeps both, as `ADD 0002h(R5),0004h(R5)`,
  where objdump prints `rla 2(r5)`.
- With an extension word, a destination keeps its bits 19-16: `18000h(R5)`, where
  objdump prints `-32768(r5)`.
- The word 0000h is `BRA @PC`, where objdump prints `beq`, and a jump with the
  offset -512 is a jump, where objdump prints `.word`.
- `MOV R5,R3` is a row. objdump stops there without an error.
- `RPTZ` stays `RPTZ`, where objdump prints `rpt`. A count in R0 is `RPT PC`, where
  objdump prints none.
- An instruction with `@Rn`, `@Rn+` or a constant other than `#0` has no `RPT`, where
  objdump prints `rpt #4 { incx.w r5`. It is not in register mode, so the bits are
  no repetition. MSPDebug reads them in the same way, and an MSP430F5359 ran such an
  instruction [once](https://e2e.ti.com/support/microcontrollers/msp-low-power-microcontrollers-group/msp430/f/msp-low-power-microcontroller-forum/758996/msp430f5359-are-constant-generator-accesses-really-not-register-mode-operands).
- `RRCX @R5` with the bit of the carry stays `RRCX`, where objdump prints `rrux`.
- The reserved word 1304h is `#UD`, where objdump prints `reti`.
- An extension word with reserved bits, or in front of an instruction that it cannot
  extend, is `#UD ; extension word` and takes 2 bytes. objdump prints names such as
  `movx.?`, `callx`, `jmpx`, `movax` and `retix`.
- Above 64 KiB a symbolic operand has its 20-bit address, where objdump prints 16
  bits of it.
- `PUSHM` and `POPM` that reach past R0 or R15 are `#UD ; register range`, where
  objdump prints a register.
- `RRC`, `RRA`, `SWPB` and `SXT` with a constant or an immediate are
  `#UD ; constant operand`, where objdump prints the instruction. They would
  write their result over a constant.
- `MOV.B` to `PC` stays `MOV.B`, where objdump prints `br`, and `MOV` of 0 to
  `PC` is `BR #0`, where objdump prints `clr`.
- `BRA`, `CLRA`, `TSTA`, `INCDA` and `DECDA` are shown for every source that
  makes them. objdump keeps `mova`, `cmpa`, `adda` or `suba` for some, as in
  `adda r3, r4` for `INCDA R4`. An MSP430FR5969
  [adds 2](https://e2e.ti.com/support/microcontrollers/msp-low-power-microcontrollers-group/msp430/f/msp-low-power-microcontroller-forum/1489338/msp430fr5969-addressing-mode-of-cg-r3-for-adda-and-suba-instructions)
  there. `ADDA SR,R4` keeps the register, as in the listing of TI, and adds 4.
- A symbolic `CALLA` shows the target from the 20 bits of its distance, where
  objdump takes the sign from the low word.
- With an extension word there is no `NOPX`, `RETX`, `BRX` or `CLRCX`: the rows
  are `CLRX R3`, `POPX PC`, `MOVX R5,PC` and `BICX #1,SR`. The other names of
  the status bits are shown in the same way, with `BICX` or `BISX`.
- `ADDC.B #1,0006h(R3)` takes 4 bytes, where objdump takes 6.

A one-operand instruction with an extension word, such as `PUSHX`, has bits 19-16
of its operand in bits 3-0 of that word, and the decoder reads them there, as
objdump, MSPDebug and Ghidra do. It ignores bits 10-7. GNU as 2.40 puts the bits
there, and the simulator of GDB reads them there, so for the `PUSHX.A #12345h` of
GNU as the row is `PUSHX.A #2345h`. An MSP430FR5969 also
[pushes 0](https://e2e.ti.com/support/microcontrollers/msp-low-power-microcontrollers-group/msp430/f/msp-low-power-microcontroller-forum/1423662/msp430fr5969-pushx-a-imm20-fails)
in bits 19-16 then. GNU as does the same with the emulated instructions of one
operand, such as `TSTX` and `CLRX`.

The plugin does not assemble text and does not read TI-TXT or Intel HEX files.
Relocations of object files are not applied.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/msp430/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/msp430/msp430.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_msp430.wasm \
  --output plugins/msp430/msp430.hxe --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change. The tests run the
packed module. [`msp430-decode.tsv`](../../tests/fixtures/msp430-decode.tsv) has
6,147 rows for the two profiles. The text of 5,933 rows comes from GNU objdump
2.40.50, and MSPDebug 0.22 reads the same bytes and has to agree. The mark `?` is on
49 instructions of the MSP430X in the profile `msp430`, whose length is compared, and
on 165 reserved encodings, which are not compared.
[`generate_msp430_vectors.py`](../../scripts/generate_msp430_vectors.py) writes the
file without the decoder, and names each rule that changes the text of a tool. The
decoder is original code, no binutils or MSPDebug code is included, and the
[`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
