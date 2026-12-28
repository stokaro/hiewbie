# CHIP-8 decoder

`chip8-decoder` adds the CHIP-8 instruction set to Code view. It is the
example of the `decoder` contribution point of
[ADR 0015](../../../docs/adr/0015-extension-contribution-points.md): the
plugin declares the architecture in its manifest, and the editor asks it to
decode the bytes it shows. The plugin never draws and never changes the file.
It also contributes the `extension.chip8-decoder.listing` command, which lists
the instructions of a marked block.

This example also implements the optional `hiewbie_describe` export for the
wide Decode Inspector. At `00E0` it shows `Clears the display.` The host calls
it only while the Inspector can show the current description. The same HXE
file works in the native editor and browser.

## Native demonstration

![CHIP-8 decoder in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

The recording loads the plugin, chooses its architecture with Ctrl+A, sets
the raw base to 200h, follows the `LD I` target and switches the profile.
The GIF adds reading time between the captured actions.

## Get the plugin

Download [chip8-decoder.hxe](chip8-decoder.hxe) using **Download raw file** on
GitHub. This one file contains the compiled plugin and its metadata. Rust is
only needed to rebuild it. You can rename the file while keeping the `.hxe`
suffix.

## Try a small program

Create `demo.ch8`. It clears the screen, draws the font digit 0 from its own
data and loops:

```sh
printf '\000\340\242\014\140\014\141\010\320\025\022\012\360\220\220\220\360' > demo.ch8
```

CHIP-8 loads a program at address 200h, so set the raw base to 200 to see the
addresses of the program. With architecture `chip8-decoder.chip8` and the
COSMAC VIP profile, Code shows:

| Address | Bytes | Instruction |
| --- | --- | --- |
| 200 | `00E0` | `CLS` |
| 202 | `A20C` | `LD I, #20C` |
| 204 | `600C` | `LD V0, #0C` |
| 206 | `6108` | `LD V1, #08` |
| 208 | `D015` | `DRW V0, V1, #5` |
| 20A | `120A` | `JP #20A` |
| 20C | `F090` | `#UNK` |
| 20E | `9090` | `SNE V0, V9` |
| 210 | `F0` | `#TRUNC` |

The native editor puts the operands in a column, as for x86 and ARM. The last
five bytes are the sprite, so their rows are not real instructions.
The row of `LD I, #20C` gets jump-table key 1 and the row of `JP #20A` gets
key 2. Key 1 opens the sprite bytes in Hex, because an `LD I` target is data.
Key 2 goes to the loop. Backspace returns. The skip at 20Eh has no key: its
target, 212h, is past the end of the file.

## Use it in the browser

1. Open `demo.ch8` in [online.hiewbie.com](https://online.hiewbie.com/).
2. Choose **Extensions → Load extension**, select `chip8-decoder.hxe` and wait for
   *Extension registered*.
3. Open **Commands → Advanced commands**, select `analysis.set-raw-base` and
   run it with `{"address":"0x200"}`.
4. Click **Headers** on the toolbar. The **Decode architecture** list now ends with an
   *Extensions* group that has `CHIP-8 (chip8-decoder.chip8)`, and the **CPU**
   list has its two profiles. Choose the architecture and close the
   panel with **Esc**.
5. Switch to **Code** with **F4 Mode**. The rows show the CHIP-8
   instructions. Press the jump-table key at the right of a row, such as **1**
   on `LD I, #20C`, to go to its target. **Backspace** returns.
6. For the listing, mark the program with `*` at its first and last bytes, open
   **Commands → Advanced commands**, select `extension.chip8-decoder.listing`
   and click **Run**. Double-click a row to go to its bytes; **Esc** closes the
   results.

The plugin belongs to the open file. For another file, and after you reload the
page, the architecture is not in the list until you load the plugin again, and the
command `analysis.set-architecture` refuses its name.

## Use it in the native editor

1. Run `hiewbie demo.ch8`.
2. Install the plugin once with **F11** or **Ctrl+N**, then **F2**. Enter the
   path to `chip8-decoder.hxe`, press **Enter**, and return to the editor with
   **Esc**.
3. Press **Ctrl+A** or **Shift+F1**. The Decoder window now lists
   `chip8-decoder.chip8 CHIP-8` after the built-in architectures, as entry 7.
   Press **7** to select it, press **V** or **F4**, enter `200` as the raw base
   and press **Enter**, then press **Enter** again to open Code.
4. In the same window, with entry 7 selected, **C** or **F6** cycles the
   profile shown in the CPU row: COSMAC VIP, SUPER-CHIP 1.1, then off (the
   default, COSMAC VIP). The command
   `analysis.set-cpu-profile` with `chip8-decoder.chip8.schip` does the same.
5. Press the jump-table key at the right of a `JP`, `CALL`, skip or `LD I`
   row to go to its target. A `JP`, `CALL` or skip target stays in Code; an
   `LD I` target opens the data in Hex. **Backspace** returns.
6. For the listing, mark the program with `*`, press **F1**, then **/**, type
   `extension.chip8-decoder.listing`, and press **Enter**. Enter on a result
   row goes to its bytes.

When you unload the plugin with **F9** in the F11 catalog, its architecture
leaves the list. If Code was using it, Code shows the bytes as data rows with
the reason `no loaded extension decodes chip8-decoder.chip8` until you choose
another architecture or load the plugin again. If the plugin fails, for
example with an invalid reply, Code shows data rows with the reason and the
plugin stays stopped for this document; Hex and the file bytes are not
affected.

## What it decodes

Every instruction has two bytes, high byte first, and starts at an even
address. The text uses the common assembler notation: `V0` to `VF` for the
registers and `#` before a hexadecimal number.

| Profile | Instructions |
| --- | --- |
| COSMAC VIP CHIP-8 (`cosmac-vip`, the default) | The 35 instructions of the original interpreter. `0nnn` is `SYS`, a call into the machine code of the host computer, so it has no target |
| SUPER-CHIP 1.1 (`schip`) | Adds `SCD`, `SCR`, `SCL`, `EXIT`, `LOW`, `HIGH`, `LD HF, Vx`, `LD R, Vx` and `LD Vx, R`. `SHR` and `SHL` shift `Vx` in place, and `Bxnn` jumps to `xnn + Vx`, so the text shows `Vx` instead of `V0` |

Targets that the editor can follow:

| Instruction | Target |
| --- | --- |
| `JP nnn` | jump to `nnn` |
| `CALL nnn` | call of `nnn` |
| `SE`, `SNE`, `SKP`, `SKNP` | branch to the instruction after the next one, the address plus 4 |
| `LD I, nnn` | read of the data at `nnn` |

`JP V0, nnn` depends on a register, so it has no static target. A target
beyond FFFh, such as a skip at FFCh, is left out. A two-byte word that is not
in the table is shown as unknown, and a last single byte as truncated.

## Run from the command line

From the repository root, to list the 17 bytes of the example:

```sh
hiewbie --run-extension examples/plugins/chip8-decoder/chip8-decoder.hxe \
  --extension-block 0:11 demo.ch8
```

Block offsets are hexadecimal; the end is excluded. The report has one row per
instruction and the message `9 CHIP-8 instructions`. Add `--json` for a
structured report.

The decoder itself runs without a terminal as a
[contribution](../../../docs/commands.md#contribution-points-on-the-command-line),
with the same windows and checks as Code:

```sh
hiewbie --run-extension examples/plugins/chip8-decoder/chip8-decoder.hxe \
  --contribution decoder --base 200 --count 3 demo.ch8
```

```text
Extension: CHIP-8 decoder 1.0.0 (chip8-decoder)
Decoder: CHIP-8 (chip8-decoder.chip8), 12-bit addresses
Profile: the decoder's default
FO 0000000000000000 200  00E0  CLS
FO 0000000000000002 202  A20C  LD I, #20C  -> read 20C
FO 0000000000000004 204  600C  LD V0, #0C
End: the count of instructions
```

`--cpu chip8-decoder.chip8.schip` selects the SUPER-CHIP profile, and
`--address 20A` starts at that address. `--json` adds the operand spans.

## Limits

- The listing always uses the COSMAC VIP profile and gives addresses from 200h,
  as if the block started at the first byte of the program. It lists at most
  2,048 instructions, which covers the 4 KiB CHIP-8 address space.
- The decoder knows only the instruction table. It does not follow the program
  to tell code from data, so sprite bytes decode as instructions.
- XO-CHIP and other later extensions are not decoded.

See the [source](src/lib.rs), [plugin index](../README.md), and
[build instructions](../README.md#build).
