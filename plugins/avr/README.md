# AVR plugin

[avr.hxe](avr.hxe) decodes and assembles AVR code in hiewbie, for example the
firmware of the ATmega328P on the Arduino Uno. The editor itself contains no AVR
code: without this file a firmware image opens as ordinary bytes. HIEW 8.63 has no
decoder or assembler for this processor.

The plugin supplies four contribution points of
[ADR 0015](../../docs/adr/0015-extension-contribution-points.md):

| Part | What it does |
| --- | --- |
| `decoder@2` | Decodes AVR for Code, as `avr.avr`, with the profiles `atmega328p` and `full` |
| `assembler@1` | Turns one typed instruction into bytes in the assembler of the editor |
| `address-map@2` | Flash byte addresses and the 26 vectors of the ATmega328P, as `avr.flash` |
| `format-view@2` | The F8 table of those vectors |

## Use it

Copy the package into the
[extension directory](../../docs/commands.md#installed-extensions) or load it with
**F11 → F2**. In the [browser](https://online.hiewbie.com/) choose **Extensions →
Load extension**.

A raw image that starts with `jmp` (bytes `0C 94`), as a program built with
avr-gcc does, needs nothing else:

1. Open the file. The terminal editor opens it in Text, as every file: press
   **Enter** for Hex, which shows Flash byte addresses, or start with `--mode hex`.
   The browser opens it in Hex.
2. Press **F8** for the vectors. **Enter** opens Code at the selected one, **F4**
   shows its bytes in Hex, **F5** goes to the reset vector and **Esc** closes the
   table.
3. In Code press the key at the right of a jump, call or branch, for example **1**,
   to go to its target, and **Backspace** to return.
4. To change an instruction, press **F3** and then **F2**. The field has the
   instruction of the row. Type the new one, press **Ctrl+P** to compare the bytes
   and **Enter** to apply it. The field moves to the next instruction, and **Esc**
   closes it. **F9** saves the file.

**Enter** on text that you did not change keeps the stored bytes. An instruction
that is longer than the old one also takes bytes of the next one, so the editor
asks `Overwrite the next 2 bytes ?` first. The `hiew-8.63` key profile does not
ask. An instruction that does not fit in the file is refused. **Alt+F2** while
editing writes `nop` over the instruction, and **Ctrl+Z** takes a change back.

Steps 2 and 3 use the vectors of the ATmega328P, two words each. For a chip with
one-word `rjmp` vectors, such as the ATtiny85 or ATmega8, the names and addresses
of the vectors are wrong; use only **Ctrl+A** with `avr.avr`.

The addresses, the decoder and the F8 table stay while the file is open, also
when you change the first two bytes, by which the plugin knows it. A later
opening looks at the bytes as they are then: open a file without them as another
raw image.

Another raw image, for example one that starts with `rjmp`, opens as ordinary
bytes. Its map and F8 table also assume the two-word vectors of the ATmega328P:

1. Press **Ctrl+A** in Hex or Code and move to `avr.avr`. **C** changes the
   profile. **Enter** opens Code.
2. For the vectors, press **F1** and **/** and run `analysis.set-address-map` with
   `{"map":"avr.flash"}`.
3. For the F8 table, run `analysis.set-format-view` with `{"view":"avr"}` in the
   same way.

The map and the F8 table always place the first byte of the file at Flash address
0. For an image that starts elsewhere, for example a bootloader, give the address
of its first byte with `--base 7E00`, or with **F4** in the **Ctrl+A** window, and
choose `avr.avr` in that window. With a base the map and the F8 table do not open
by themselves. `jmp` and `call` name an absolute Flash address, and `rjmp`,
`rcall` and the branches count from their own address.

## Profiles

| Profile | Instructions |
| --- | --- |
| `avr.avr.atmega328p` (default) | The instructions of the ATmega328P, with 32 KiB of Flash |
| `avr.avr.full` | All instructions of the classic AVR cores, with 8 MiB of Flash |

The first profile shows `elpm`, `eijmp`, `eicall`, `des`, `xch`, `las`, `lac`,
`lat` and `spm Z+` as `#UD ; not in ATmega328P`, and a `jmp` or `call` above 32 KiB
as `#UD ; the target is beyond the 32 KiB flash`. The assembler refuses both. The
vectors and the F8 table are those of the ATmega328P with either profile.

An ELF file for AVR (machine 83) selects its decoder and profile from the header:
the architecture `avr5` selects `atmega328p`, and every other one `full`. A chip
of the `avr5` family with more than 32 KiB, such as the ATmega644, needs
`avr.avr.full`. The vectors and the F8 table of the plugin are for raw images, so
**F8** shows the ELF header of the editor. avr-gcc writes the entry 0, which the
editor reads as no entry. Press **F5**, type `.0` and press **Enter** to reach the
start of the code.

The plugin does not read Intel HEX. Convert it first:

```sh
avr-objcopy -I ihex -O binary firmware.hex firmware.bin
```

## Addresses

| Address | Meaning | Where it appears |
| --- | --- | --- |
| File offset | The place of a byte in the file. In a raw image at base 0 it equals the Flash address | `--offset`, and the rows, targets and plain targets typed in Edit |
| Flash byte address | Two bytes for each word of the program | Code and Hex in view mode with the map, targets, `.`, `VA` and `$` in input |
| Word address | Half of the Flash byte address, as the program counter counts | Comment `; word 0x34` |
| Data address | The place in the data space, with the registers and I/O | `lds`, `sts`, comment `; data 0x24` |
| I/O address | The data address minus 20h | `in`, `out`, `sbi`, `cbi`, `sbic`, `sbis` |

## Rows and input

Code writes the instructions with the names of `avr-objdump`, addresses and values
with `0x`. A target is a Flash byte address, as in `rjmp .000000068 ; word 0x34`,
and in Edit it is the file offset of that byte, as for every architecture. Aliases such as
`clr` and `lsl` show under their base instruction, here `eor` and `add`. A word
that is not an instruction is `#UD` with its reason: `reserved`,
`not in ATmega328P`, `the result is undefined` or
`the target is beyond the 32 KiB flash`.

The assembler takes one instruction, in any letter case, with an optional comment
after `;`. It reads the text of a row back to the bytes of the row.

- A number is hexadecimal with or without `0x` or `h`, as everywhere in hiewbie,
  and `t` marks a decimal one: `ldi r16,10` loads 16, and `ldi r16,10t` loads 10.
  `0b1` without `h` is refused, because `avr-as` reads it as binary.
- Registers are `r0` to `r31` and `XL`, `XH`, `YL`, `YH`, `ZL`, `ZH`. `movw`,
  `adiw` and `sbiw` also take a pair as `r25:r24`, or `X`, `Y` or `Z`.
- Pointers are `X`, `Y` and `Z` with `-` in front or `+` behind, and `Y+q` or `Z+q`
  in `ldd` and `std`, with `q` up to 3Fh.
- A plain number as a target means what it means in the rows
  ([numbers in the assembler](../../docs/commands.md#numbers-in-the-assembler)):
  in Edit it is a file offset. `.` or `VA` in front makes it a Flash byte address,
  and `$` is this instruction, with `+n` or `-n`. The address must be even. `.+n`
  is refused. In a raw image at the address 0 both numbers are the same; they
  differ in an ELF file and with `--base`.
- `rjmp` and `rcall` reach 4 KiB in each direction, and a branch reaches 128 bytes.
- The aliases `clr`, `tst`, `lsl`, `rol`, `sbr`, `cbr`, `ser`, `brlo`, `brsh`,
  `brbs`, `brbc`, `bset` and `bclr` are accepted.

A wrong instruction changes nothing and says why, for example
`ldi needs a register from r16 to r31`, `Branch target is out of range` or
`spm Z+ is not in ATmega328P`.

## Without a terminal

```sh
hiewbie --run-extension plugins/avr/avr.hxe --contribution decoder firmware.bin
hiewbie --run-extension plugins/avr/avr.hxe --contribution decoder --address 68 firmware.bin
hiewbie --run-extension plugins/avr/avr.hxe --contribution decoder --address 0 firmware.elf
hiewbie --run-extension plugins/avr/avr.hxe --contribution assembler \
  --offset 74 --assemble "ldi r16,0x2b" firmware.bin
hiewbie --run-extension plugins/avr/avr.hxe --contribution address-map firmware.bin
hiewbie --run-extension plugins/avr/avr.hxe --contribution format-view firmware.bin
```

`assembler` prints the bytes, here `0B E2`, and writes nothing. It does not check
whether they fit at that place.

## Gaps

- One vector layout, that of the ATmega328P, and no bootloader vector table.
- Only a raw image that starts with `jmp` is recognized. Its two-byte signature can
  also match an unrelated file. `analysis.set-address-map` and
  `analysis.set-format-view`, each with `none`, turn the map and the F8 table off.
- No AVRrc (ATtiny4, 5, 9, 10, 20 and 40) encodings.
- One instruction at a time: no labels, symbols, expressions, `lo8`, `hi8` or
  `.+n`.
- No instruction search, no names of I/O registers, and data in the Flash decodes
  as code.
- `--replay-commands` loads no plugin.

The names and encodings come from GNU `avr-as` and `avr-objdump` and from
`llvm-mc`, and the names of the vectors from avr-libc. No Microchip manual was
checked. The tools disagree about `spm Z+` on the ATmega328P: `avr-as` and
`avr-objdump` 2.26 accept it, and `llvm-mc` 18.1.3 refuses it. The plugin follows
`llvm-mc` for the profile `atmega328p`; no datasheet was checked.

## Rebuild and verify

```sh
cargo test --locked --manifest-path plugins/avr/Cargo.toml
sh plugins/build.sh avr --check
cargo test --locked -p hiewbie-plugin --lib avr
cargo test --locked -p hiewbie --test avr_cli
cargo test --locked -p hiewbie --bin hiewbie avr_tests
```

Run `sh plugins/build.sh avr` without `--check` after a source change. The tests of
`hiewbie-plugin` run the packed module against
[`avr-decode.tsv`](../../tests/fixtures/avr-decode.tsv) and
[`avr-assemble.tsv`](../../tests/fixtures/avr-assemble.tsv). The tests of the plugin
also compare the mnemonic of every first word with
[`avr-mnemonics.tsv`](../../tests/fixtures/avr-mnemonics.tsv).
[`generate_avr_vectors.py`](../../scripts/generate_avr_vectors.py) makes the three
tables.
