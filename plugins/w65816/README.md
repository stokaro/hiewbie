# 65C816 and SPC700 instructions

[w65816.hxe](w65816.hxe) decodes code of the WDC 65C816 and of the Sony SPC700 in
hiewbie: the main processor and the sound processor of the Super Nintendo, and
the processor of the Apple IIGS. HIEW 8.63 has no decoder for them. Copy the
package into the [extension directory](../../docs/commands.md#installed-extensions) or
load it with **F11 → F2**.

The plugin reads no file header, so choose the decoder yourself:

1. Open the file and press **Ctrl+A** in Hex or Code.
2. Move to `w65816.w65816` or `w65816.spc700`. **C** changes the profile of the
   65C816.
3. Press **F4**, type the address of the first byte and press **Enter**. The
   addresses of the 65C816 have a bank and an offset, for example `18000` for
   8000h in bank 1.
4. Press **Enter** to open Code.

The whole file gets one range of addresses. A cartridge of the Super Nintendo has
32 KiB or 64 KiB of the file in each bank, so set the base for the part that you
read. The plugin does not know the mappings LoROM and HiROM.

In the browser, load the package with **Extensions → Load extension**, set the base
with `analysis.set-raw-base` in **Commands → Advanced commands** and choose the
decoder in **Headers** on the toolbar. Without a terminal:

```sh
hiewbie --run-extension plugins/w65816/w65816.hxe --contribution decoder \
  --base 8000 --arch w65816.w65816 code.bin
hiewbie --run-extension plugins/w65816/w65816.hxe --contribution decoder \
  --base 200 --arch w65816.spc700 sound.bin
```

## Widths of the 65C816

The flags M and X make the accumulator and the index registers 8 or 16 bits wide.
An immediate operand has the same width, and the bytes of the instruction do not
say which: `A9 34 12` is `LDA #$1234`, or `LDA #$34` and the first byte of the next
instruction. The profile has the widths that the decoder assumes:

| Profile | Accumulator | Index registers |
| --- | --- | --- |
| `m8x8` (default) | 8 bits | 8 bits, as after a reset |
| `m8x16` | 8 bits | 16 bits |
| `m16x8` | 16 bits | 8 bits |
| `m16x16` | 16 bits | 16 bits |

`REP` and `SEP` set the flags, and the decoder follows them in a straight run of
code. Each row with such an operand has a comment with the width and its source:

```text
REP #$20
LDA #$1234 ; M16 by REP
LDX #$05 ; X8
```

`X8` without `by` is the width of the profile.

- A run ends at a jump, `BRA`, `BRL`, a return or `STP`, because the code behind it is
  reached from elsewhere. Conditional branches and calls do not end it. The decoder
  assumes that a routine returns with the same flags.
- `PLP` takes the flags from the stack, so the profile counts behind it.
- A run is followed for 512 bytes.
- Code that is reached with other flags needs another profile. A routine without
  `REP` or `SEP` shows the widths of the profile and not those of its caller.

A row is the same whether you scroll to it, follow a branch or start a listing
there. The decoder therefore has to find the instructions in front of the row in
the bytes alone, also behind a table. It takes the sequence that looks most like
code: `REP` and `SEP` with `#$10`, `#$20` or `#$30` count most, then the instructions
that programs use a lot. `BRK`, `COP`, `WDM` and addressing modes that programs hardly
ever use count against a sequence, and all other instructions change nothing. Where no
`REP` or `SEP` has set the flag of an immediate operand, both widths are tried.

It can be wrong in the first few instructions behind a jump or a table. An operand with
the bytes `C2 20` looks like `REP #$20` there, and a `REP` can be taken for data.

The choice of these instructions was checked with the test programs of
[PeterLemon/SNES](https://github.com/PeterLemon/SNES/tree/350b394e86ec5d62f600b5cbf64cdce3721bb6ef).
A trace from the entry points of the 164 program files gave 3,735 different immediate
operands with their `REP` or `SEP` in the same run, and the decoder found the same flags
for all of them. The programs are not in this repository.

## Rows

The 65C816 has the syntax of its data sheet and of the ca65 assembler: `LDA [$12],Y`,
`LDA ($12,S),Y`, `JML [$1234]`, `MVN #$7E,#$7F` with the source bank first. `BRK`,
`COP` and `WDM` have two bytes. The SPC700 has the syntax of Sony with the destination
first: `MOV A,!$1234+X`, `OR1 C,/$1234.5`.

- `JSL`, `JML $123456`, `JSR $1234`, `JMP $1234`, `BRL` and the branches have a target.
  Its key follows the target in Code. An address of 16 bits is in the bank of the
  instruction, and a branch wraps at the end of the bank as the program counter does.
- `LDA $7E2000` and the other instructions with a long address have a key that opens
  the byte in Hex. `LDA $2000` has none, because the data bank is in a register.
- Indirect jumps and addresses with an index have no key.
- `CALL`, `PCALL`, `JMP !$1234` and the branches of the SPC700 have a target. The key of
  `TCALL 0` opens the word at FFDEh with the address of the routine and has the mark
  `*`. An address such as `!$1234` has a key that opens the byte in Hex.
- A place in the direct page has no key. Its page is in a register, or in the flag P of
  the SPC700.

A target outside the file has no key. The
[reference search](../../docs/commands.md#reference-search) finds the calls, branches
and addresses with a key.

The plugin does not assemble text. It does not read cartridge headers, `.spc` sound
files or the OMF files of the Apple IIGS.

## Rebuild and verify

```sh
sh plugins/build.sh w65816 --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
cargo test --locked -p hiewbie-fuzz-replay w65816
```

Leave out `--check` after a source change. The tests run the packed module.
[`w65816-decode.tsv`](../../tests/fixtures/w65816-decode.tsv) has 3,290 rows with every
opcode of each profile and of the SPC700. The text of the 65C816 comes from `da65` of
cc65. No disassembler of cc65 or GNU binutils knows the SPC700, so its text comes from a
published list of instructions.
[`generate_w65816_vectors.py`](../../scripts/generate_w65816_vectors.py) makes the table
and assembles each row again with `ca65` and with WLA DX. It stops when a byte differs.

The decoders are original code. The 180 opcodes that the 65C816 shares with the 65C02
come from the [tables of the `mos6502` plugin](../mos6502-decoder/src/table.rs). The
[`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers both decoders.
