# MSP430 instructions

[msp430.hxe](msp430.hxe) decodes code of the TI MSP430 and MSP430X in hiewbie,
for example of LaunchPad boards, sensors and other low-power devices. HIEW 8.63
has no decoder for them. Copy the package into the
[extension directory](../../docs/commands.md#opening-a-format) or load it with
**F11 → F2**.

| Profile | Processor |
| --- | --- |
| `msp430` (default) | MSP430, with 16-bit addresses |
| `msp430x` | MSP430X, with 20-bit addresses, the address instructions and the extension words |

## ELF files

An ELF file with the machine 105 chooses the decoder by itself. The low byte of
the flags in its header chooses the profile: 45, 46, 47 and 54 give `msp430x`,
and any other value gives `msp430`. GNU as 2.40 writes 45 for an MSP430X.

clang 18 writes 0 there. For code of an MSP430X in such a file, press **Ctrl+A** in Hex or Code,
press **C** until the CPU row shows `MSP430X` and press **Enter**.

## Raw files

No header names the processor, so choose the decoder yourself:

1. Open the file and press **Ctrl+A** in Hex or Code.
2. Move to `msp430.msp430`. **C** changes the processor.
3. Press **F4**, type the address of the first byte, for example `C000`, and
   press **Enter**.
4. Press **Enter** to open Code.

In the browser, load the package with **Extensions → Load extension**, set the base
with `analysis.set-raw-base` in **Commands → Advanced commands** and choose the
decoder and the processor in **F8 Header**. An ELF file chooses the decoder there
too.

Without a terminal:

```sh
hiewbie --run-extension plugins/msp430/msp430.hxe --contribution decoder \
  --entry firmware.elf
hiewbie --run-extension plugins/msp430/msp430.hxe --contribution decoder \
  --base C000 --cpu msp430.msp430.msp430x firmware.bin
```

## Rows

The text has the syntax of TI, as in the CPU and CPUX chapters of the MSP430x5xx
and MSP430x6xx Family User's Guide (SLAU208). The guide was not at hand while the
plugin was written: the encodings are as GNU objdump and MSPDebug read them, the
syntax and the reasons for `#UD` are not checked against the guide, and no code
ran on hardware.

- `.B` names a byte and `.A` 20 bits. A word has no suffix, and neither have
  `MOVA`, `CMPA`, `ADDA`, `SUBA`, `CALLA` and the instructions made of them.
- The registers are `PC`, `SP`, `SR`, `R3` and `R4` to `R15`.
- A number has four hexadecimal digits, five above 0FFFFh, and `h`, with a `0` in
  front of a letter: `#0C000h`, `&0200h`, `0002h(R4)`.
- The values of the constant generators are `#0`, `#1`, `#2`, `#4`, `#8` and
  `#-1`.
- An index is unsigned. One from 0FF00h to 0FFFFh, or with an extension word from
  0FFF00h to 0FFFFFh, is shown as negative, as in `-0002h(R4)`.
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
  `CLRA`, `TSTA`, `INCDA` and `DECDA` have their number in words of their own.

An extension word can repeat an instruction on registers, as in `RPT #4 { RRAX R5`
or `RPT R6 { RLAX.A R5`. `RPTZ` means that the instruction takes the carry as 0,
and a rotate with such a carry is `RRUX`. `#0` can take the place of a register
there. The processor does not repeat an instruction with another constant, so the
same extension word in front of `ADD #1,R5` shows as `INCX R5`. The immediate of a
`.B` or `.W` instruction with an extension word has 16 bits; the four bits above
them are not shown.

Jumps, `CALL`, `BR`, `CALLA` and `BRA` with a number have a target. Its key
follows the target in Code, and **Backspace** returns. A target outside the file
has no key. The program counter is even, so the target of an odd number has bit 0
cleared, while the text keeps the number.

The address in `&0200h` or of a symbolic operand has a key that opens the byte in
Hex, and the [reference search](../../docs/commands.md#reference-search) finds
these rows. A call or branch through such an address, as in `CALL &0FFE0h`, has
the key of the word with the destination, with the mark `*`. An operand with a
register has no key.

A word that is no instruction shows as `#UD` with the reason and takes 2 bytes. In
the profile `msp430` an instruction of the MSP430X is `#UNK ; MSP430X` with its
full length. Addresses and targets wrap at 64 KiB in `msp430` and at 1 MiB in
`msp430x`. In `msp430x`, a symbolic operand of an instruction on words or bytes
without an extension word, in code below 64 KiB, stays below 64 KiB. `MOVA`,
`BRA` and `CALLA` add their signed index over all 20 bits.

## Differences from GNU objdump

`msp430-objdump` 2.40.50 writes other numbers and lower case. These rows also
differ in what they say:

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
- `RPTZ` stays `RPTZ`, where objdump prints `rpt`.
- An instruction with `#1`, `#2`, `#4`, `#8` or `#-1` has no `RPT`, where objdump
  prints `rpt #4 { incx.w r5`. These constants are not in register mode, so the
  bits are no repetition. MSPDebug reads them in the same way, and an MSP430F5359
  ran such an instruction
  [once](https://e2e.ti.com/support/microcontrollers/msp-low-power-microcontrollers-group/msp430/f/msp-low-power-microcontroller-forum/758996/msp430f5359-are-constant-generator-accesses-really-not-register-mode-operands).
- The reserved word 1304h, and `RETI` behind an extension word, are `#UD`. objdump
  prints `reti` and `retix`.
- `PUSHM` and `POPM` that reach past R0 or R15 are `#UD ; register range`, where
  objdump prints a register.
- `RRC`, `RRA`, `SWPB` and `SXT` with a constant or an immediate are
  `#UD ; constant operand`, where objdump prints the instruction. They would
  write their result over a constant.
- `MOV.B` to `PC` stays `MOV.B`, where objdump prints `br`, and `MOV` of 0 to
  `PC` is `BR #0`, where objdump prints `clr`.
- `BRA`, `CLRA`, `TSTA`, `INCDA` and `DECDA` are shown for every source that
  makes them. objdump keeps `mova`, `cmpa`, `adda` or `suba` for some.
- A symbolic `CALLA` shows the target from the 20 bits of its distance, where
  objdump takes the sign from the low word.
- With an extension word there is no `NOPX`, `RETX`, `BRX` or `CLRCX`: the rows
  are `CLRX R3`, `POPX PC`, `MOVX R5,PC` and `BICX #1,SR`. The other names of
  the status bits are shown in the same way, with `BICX` or `BISX`.
- `ADDC.B #1,0006h(R3)` takes 4 bytes, where objdump takes 6.

A one-operand instruction with an extension word, such as `PUSHX`, has bits 19-16
of its operand in bits 3-0 of that word, and the decoder reads them there, as
objdump does. It ignores bits 10-7. GNU as 2.40 puts the bits there, and the
simulator of GDB reads them there, so for the `PUSHX.A #12345h` of GNU as the row
is `PUSHX.A #2345h`.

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
6,147 rows for the two profiles. The text comes from GNU objdump 2.40.50, and
MSPDebug 0.22 reads the same bytes and has to agree.
[`generate_msp430_vectors.py`](../../scripts/generate_msp430_vectors.py) writes the
file without the decoder, and names each rule that changes the text of a tool. The
decoder is original code, no binutils or MSPDebug code is included, and the
[`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
