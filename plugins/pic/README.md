# Microchip PIC instructions

[pic.hxe](pic.hxe) decodes firmware of the Microchip PIC10, PIC12, PIC16 and
PIC18 in hiewbie, with the word addresses of program memory. HIEW 8.63 has no
decoder for them. Copy the package into the
[extension directory](../../docs/commands.md#installed-extensions) or load it with
**F11 → F2**.

The plugin reads no file header, so choose the decoder yourself. ELF has one machine
number for the 8-bit PIC and does not name the family:

1. Open a binary dump of program memory and press **Ctrl+A** in Hex or Code.
2. Move to `pic.p16` or `pic.p18`. **C** changes the family or the extended
   instruction set.
3. Press **F4**, type the word address of the first byte and press **Enter**. A
   dump of the whole program memory starts at `0`.
4. Press **Enter** to open Code.

| Decoder | Profile | Processors |
| --- | --- | --- |
| `pic.p16` | `midrange` (default) | Mid-range with 14-bit words, such as the PIC16F877A |
| `pic.p16` | `baseline` | Baseline with 12-bit words, such as the PIC10F200, PIC16F57 and PIC16F527 |
| `pic.p16` | `enhanced` | Enhanced mid-range with 14-bit words, such as the PIC16F1937 |
| `pic.p18` | `standard` (default) | PIC18, such as the PIC18F4520 |
| `pic.p18` | `extended` | PIC18 with the extended instruction set, which the `XINST` configuration bit turns on |

In the browser, load the package with **Extensions → Load extension**, set the base
with `analysis.set-raw-base` in **Commands → Advanced commands** and choose the
decoder in **Headers** on the toolbar. Without a terminal:

```sh
hiewbie --run-extension plugins/pic/pic.hxe --contribution decoder \
  --base 0 --arch pic.p16 firmware.bin
hiewbie --run-extension plugins/pic/pic.hxe --contribution decoder \
  --base 0 --cpu pic.p18.extended firmware.bin
```

## Word addresses

Program memory has words, and a dump has two bytes for each word, the low byte
first. Code, Goto `.ADDR`, the raw base and the headless report count words: the
word at file offset 8 is at `4`. File offsets and Hex stay bytes. In Hex and Text
of an executable, which show byte addresses, Goto `.ADDR` takes bytes. The data
sheets of the PIC18 and the tools of Microchip and gputils write PIC18 addresses
in bytes, which are twice the addresses of this plugin.

## Rows

Numbers below 10 are written as they are, and larger ones in hexadecimal with `h`
and a `0` in front of a letter, as in the data sheets: `MOVLW 55h`, `CALL 123h`,
`BSF 3,5`. File registers stay numbers.

- `TRIS` takes the registers 5 to 7, and 5 to 9 in the baseline profile, because the
  PIC16F59 has the ports D and E at `08h` and `09h`.
- A PIC16 row names the destination as `W` or `F`, as in `ADDWF 20h,F`. A PIC18
  row has `W` or `F` and `ACCESS` or `BANKED`, as in `ADDWF 20h,W,BANKED`. In the
  extended set, a register of the access bank below `60h` shows as `[k]`, the
  offset from `FSR2`.
- `GOTO` and `CALL` of one word reach only their page. The target is in the page of
  the instruction, and the comment names the register that selects the page at run
  time: `;PCLATH`, or `;STATUS` for the baseline parts.
- `BRA`, `RCALL`, the conditional branches and the two-word `GOTO` and `CALL` of the
  PIC18 have full targets. A target outside the file has no key.
- An instruction that skips has a key for the instruction behind the skipped one. A
  skip of a two-word instruction goes over both words.
- A two-word PIC18 instruction is one row. When its second word is not in the file,
  the row is `#TRUNC`. A second word that does not fit the first one makes the first
  word a row of its own, `#UNK`, and the second word is decoded on its own. A word
  that starts with four one bits is `NOP` there, as the data sheets say.
- A word without an instruction is `#UNK`, and so is a position at an odd file
  offset, which is inside a word.

The reference search finds calls and jumps to a word, and pointers in data. In
`pic.p16` such a pointer holds the word address. In `pic.p18` it holds the byte
address, which `TBLPTR` and `TBLRD` use, although the rows show words. **F6** in Names takes the distance in words while the list
shows word addresses.

The plugin does not assemble text, does not read Intel HEX files and does not
decode configuration words. The names of the registers of each device are not
included. The newer PIC18 families with 64 banks, such as the K42 and Q43, add
instructions such as `MOVFFL` and wider forms of `MOVLB` and `LFSR`, which the
plugin does not decode.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/pic/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/pic/pic.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_pic.wasm \
  --output plugins/pic/pic.hxe --check
cargo test --locked -p hiewbie-plugin --lib pic
```

Use `--force` in place of `--check` after a source change.
[`pic-decode.tsv`](../../tests/fixtures/pic-decode.tsv) has about 1,700 rows with
the smallest, a middle and the largest value of the fields of each instruction,
and [`pic-digests.tsv`](../../tests/fixtures/pic-digests.tsv) has a digest of
each 256 words of every word of each profile. The text comes from `gpdasm` of
gputils; [`generate_pic_vectors.py`](../../scripts/generate_pic_vectors.py) makes
both files and lists where it departs from `gpdasm`.
