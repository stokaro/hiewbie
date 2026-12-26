# Microcode

[microcode.hxe](microcode.hxe) decodes the control words of a microprogram in hiewbie,
as rows of Decode or as a listing in a window of its own.
A profile file says how many bytes a word has and what its bits mean, so one plugin
serves any machine with words of a fixed size. HIEW 8.63 has nothing like it.

Copy the package into the
[extension directory](../../docs/commands.md#installed-extensions) or load it with
**F11 → F2**. Open the file with the control words, press **F4**, then **F2** for Hex, and
move the cursor to the first word, for example behind a header. The word at the cursor is
record 0. In Text the cursor stays at the start of the page.

## Decode

1. Press **Ctrl+A** and choose `microcode.microcode`. Its CPU row says `needs a file`.
2. Press **Enter** and enter the path of the profile, or select it with **F9**.
3. Press **Enter**. Decode shows one row for each word.

```text
00000000: 789016       SIGMA -> tmpB | CY 8
00000003: 8F880E       M -> tmpC | UNC 15
```

If the profile knows where a jump leads, the row has a jump key, and the comment
has the logical address of the word if the profile knows it. **C** in the Decoder
window enters another profile and makes the word at the cursor record 0 again. A
wrong profile changes nothing, and the window says what is wrong. The browser asks
for the profile when you choose the decoder in **Headers** on the toolbar.

Without a terminal, record 0 is at `--offset`:

```sh
hiewbie --run-extension plugins/microcode/microcode.hxe --contribution decoder \
  --extension-argument profile=plugins/microcode/profiles/intel-8086.ucode.json \
  plugins/microcode/profiles/intel-8086.bin
```

## List

1. Press **F11** and choose **Microcode**, or `extension.microcode.inspect` under **F1**, **/**.
2. Choose the profile file and run the command.

The listing has a row for each record: its file offset, its number, its address if the
profile knows it, its bytes and the operations that run at the same time.

```text
Intel 8086 (intel-8086 1.0.0)
Record 0 is at offset 0h, 3 bytes each, 21 bits
 0  78 90 16  SIGMA -> tmpB | CY 8
 1  8F 88 0E  M -> tmpC | UNC 15
```

**Enter** goes to the bytes of the row. If the profile knows where a jump leads,
**Left** and **Right** select its target, and **Enter** goes there. The operations
behind the jump belong to the row again. **F5** and **F6** show the next and the
previous 256 records.

| Mark | Meaning |
| --- | --- |
| `#UNK` | No rule of the profile describes the word. The row shows its value |
| `#TRUNC` | The file ends inside the word |
| `cond=0x9?` | The profile has no name for this value of the field `cond` |

A row of the list has at most 120 characters with the number, the address and the bytes,
and the text of a row in Decode has at most 80. A longer row loses its last operations
and flags. The list ends such a row with `...`.

The plugin only reads. It does not change the bytes, the marks or the decoder of the
Code view. Run the command again to read the same bytes with another profile.

Without a terminal, record 0 is at the start of the file, or at the offset of
`--offset`. The output has the first 256 records, and the line `Message: 20 records`
says how many there are:

```sh
hiewbie --run-extension plugins/microcode/microcode.hxe \
  --extension-argument profile=plugins/microcode/profiles/intel-8086.ucode.json \
  plugins/microcode/profiles/intel-8086.bin
```

## Profiles

| Profile | Machine | Example |
| --- | --- | --- |
| [demo-transfer](profiles/demo-transfer.ucode.json) | An invented machine with 8-bit words | [demo-transfer.bin](profiles/demo-transfer.bin) |
| [intel-8086](profiles/intel-8086.ucode.json) | Intel 8086, 21-bit words | [intel-8086.bin](profiles/intel-8086.bin) |

[PROFILES.md](PROFILES.md) describes the format. A new machine needs only a new file.

### Intel 8086

The control store of the 8086 has 512 words of 21 bits. There is no usual file format
for them, so this profile defines one: a word is a number with bit A of the published
listings as bit 20 and bit U as bit 0, stored in **three bytes, the lowest first**.
The upper three bits of the last byte are zero.

For example, the row `SIGMA -> tmpB`, `CY 8` of a listing has these fields:

| Field | Bits of the word, the highest first | Value |
| --- | --- | --- |
| Source | 15, 14, 12, 11, 13 | 20, `SIGMA` |
| Destination | 16, 17, 18, 19, 20 | 13, `tmpB` |
| Flags, `F` | 10 | 0 |
| Type | 9, 8 | 0, a short jump |
| Condition | 7, 6, 5, 4 | 7, `CY` |
| Target | 3, 2, 1, 0 | 8 |

The word is `169078h` and the bytes are `78 90 16`.

A row has the transfer, the operation of the type and `[F]` if the word updates the
flags:

| Type | Operation | Example |
| --- | --- | --- |
| 0 | Short jump inside a block of 16 words | `CY 8` |
| 1 | Setup of the ALU, with `NX` for the last word but one | `SUBT tmpA` |
| 4 | Two control signals | `FLUSH`, `RNI` |
| 5 | Long jump | `JUMP UNC, EAOFFSET` |
| 6 | Bus cycle with the segment and the change of the pointer | `R DD, P2` |
| 7 | Long call | `CALL UNC, CORD` |

The number of a record is not the 13-bit address of the 8086, which includes the
opcode of the machine instruction. The profile has no addresses, so a jump shows its
selector and has no link. The names of long jumps and calls are the entries of the
translation ROM.

The bit positions come from Andrew Jenner's reconstruction of the chip, and the
meaning of the types from Ken Shirriff and from US patent 4363091. The listings use
other names for a few items: `Σ` is `SIGMA`, and `CR` is the low part of the address
of the word. `limitations` in the profile lists what is not certain. The 8088 has
different microcode and is not covered.

This directory has no part of the microcode. The example words are made from the bit
positions, one for each kind of word.

## Rebuild and verify

```sh
sh plugins/build.sh microcode --check
cargo test --locked -p hiewbie-strict-json -p hiewbie-microcode-profile
cargo test --locked -p hiewbie-plugin --lib tests::microcode
```

Leave out `--check` after a source change. The first test runs the decoder and the
second one the packed module, both with the same [vectors](vectors).
