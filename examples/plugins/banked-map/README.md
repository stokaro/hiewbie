# Banked cartridge map

`banked-map` maps the CPU addresses of a small cartridge to the bytes of the
file. It is the example of the `address-map` contribution point of
[ADR 0015](../../../docs/adr/0015-extension-contribution-points.md): the
plugin declares an address space in its manifest and answers with ranges,
a switchable slot, its banks, a mirror and the vectors. The editor uses the
map for Goto with a leading dot, Entry, the branch targets of Code and the
history. The plugin never draws and never changes the file. It also
contributes the `extension.banked-map.layout` command, which lists the same
map as rows.

The cartridge format, BNK1, is made up for this example. No real system uses
it:

| File offset | Length | What | CPU addresses |
| --- | --- | --- | --- |
| 0 | 4 | `BNK1` | |
| 4 | 1 | number of switchable banks, 1 to 16 | |
| 5 | 11 | reserved | |
| 10h | 4 KiB | the fixed bank | F000-FFFF, and again at E000-EFFF |
| 1010h | 4 KiB each | the switchable banks | one at a time at 8000-8FFF |

The CPU also has 2 KiB of RAM at 0000-07FF, which has no file bytes. The last
six bytes of the fixed bank are the NMI, RESET and IRQ vectors, little endian,
as on a 6502. RESET is the entry.

## Native demonstration

![Banked cartridge map in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

The recording loads the plugin and the [NES plugin](../../../plugins/nes-cartridge/README.md),
which has the 2A03 decoder, goes to `.F000`, decodes the code as 2A03,
follows the `JSR` into bank 0, shows bank 1 with Shift+F8, returns with
Backspace, goes to the RESET vector and shows the mirror at `.E000`. The GIF
adds reading time between the captured actions.

## Get the plugin

Download [banked-map.hxe](banked-map.hxe) using **Download raw file** on
GitHub. This one file contains the compiled plugin and its metadata. Rust is
only needed to rebuild it. You can rename the file while keeping the `.hxe`
suffix.

## Make a cartridge

Create `demo.bnk`, 12,304 bytes, with two switchable banks:

```sh
{
  printf 'BNK1\002\000\000\000\000\000\000\000\000\000\000\000'
  printf '\251\001\040\000\200\114\005\360\100'
  head -c 4081 /dev/zero | LC_ALL=C tr '\000' '\352'
  printf '\010\360\000\360\010\360'
  printf '\242\000\140'; head -c 4093 /dev/zero | LC_ALL=C tr '\000' '\352'
  printf '\240\001\352\140'; head -c 4092 /dev/zero | LC_ALL=C tr '\000' '\352'
} > demo.bnk
```

The fixed bank starts with `LDA #1; JSR $8000; JMP $F005; RTI` and pads with
`NOP` up to the vectors, which point to F008, F000 and F008. Bank 0 starts with
`LDX #0; RTS` and bank 1 with `LDY #1; NOP; RTS`.

## Use it in the native editor

1. Copy `banked-map.hxe` into the
   [extension directory](../../../docs/commands.md#installed-extensions) once.
   The map has no decoder of its own, so copy
   [nes-cartridge.hxe](../../../plugins/nes-cartridge/nes-cartridge.hxe) as well
   for its 2A03.
2. Open `demo.bnk`, press F11 and select *Banked cartridge map*. The line below
   the list says *maps addresses*. Enter lists the ranges, banks and vectors.
   Press Esc twice.
3. Press F5 and enter `.F000`. The cursor is on the first byte of the fixed
   bank, file offset 10h, and Hex shows the addresses `.0000F000` and on.
4. Press Ctrl+A, then 7 for `nes-cartridge.2a03`, then Enter. Code shows the 6502 code with
   the cartridge's addresses. The header bytes are data rows that say they are
   not in the address map.
5. Press 1, the jump-table key of `JSR $8000`. The cursor goes to bank 0:
   `LDX #$00`.
6. Press Shift+F8. The list shows slot 0 with its two banks, a `*` at the one
   at 8000, and the vectors. Move to bank 1 and press Enter: 8000 now shows
   `LDY #$01`. The bytes of bank 0, at 1010h in the file, are now data rows
   with the reason *Switchable bank 0 is not selected*.
7. Press Backspace. The history returns to bank 0 at 8000.
8. Press Shift+F8, move to RESET and press Enter to go to the entry.
9. Press F5 and enter `.E000`. The cursor stays on the same file byte, but the
   addresses are those of the mirror. Backspace keeps F000 and E000 as
   separate places.

`.4000` says that the address is not in the map, and `.0100` that it has no
file bytes. Shift+F8 is unbound when no extension map applies, as in HIEW
8.63. Unloading the plugin from F11 with F9 removes the map; the file is a raw
file again. The commands `analysis.select-bank` and `analysis.set-address-map`
do the same as the list and choose another map or none; see
[the command guide](../../../docs/commands.md).

## Use it in the browser

1. Open `demo.bnk` in [online.hiewbie.com](https://online.hiewbie.com/).
2. Choose **Extensions → Load extension**, select `banked-map.hxe` and wait for
   *Extension registered*. Load `nes-cartridge.hxe` the same way for the 2A03.
3. Click **F5 Goto** and enter `.8000`. The cursor goes to bank 0.
4. Open **Commands → Advanced commands**, select `analysis.select-bank` and
   run it with `{"slot":0,"bank":1}`. The cursor stays at 8000 and now shows
   the bytes of bank 1.
5. Click **Headers** on the toolbar, choose `nes-cartridge.2a03` in **Decode architecture**
   and close the panel with **Esc**. Switch to **Code** with **F4 Mode** and double-click a
   row to follow it.
6. For the layout rows, select `extension.banked-map.layout` in **Advanced
   commands** and click **Run**. Double-click a row to go to its bytes; **Esc**
   closes the results.

The browser has no bank list yet: `analysis.select-bank` is its way to switch
banks. The plugin belongs to the open file. For another file, and after you
reload the page, the map does not apply until you load the plugin again.

## Command line

```sh
hiewbie --run-extension banked-map.hxe --json demo.bnk
```

prints the layout rows:

```text
Header      BNK1, 2 switchable banks
0000-07FF   RAM, no file bytes
8000-8FFF   Switchable bank 0
8000-8FFF   Switchable bank 1
E000-EFFF   Mirror of F000-FFFF
F000-FFFF   Fixed bank
Vector      NMI F008
Vector      RESET F000
Vector      IRQ F008
```

The map itself runs as a
[contribution](../../../docs/commands.md#contribution-points-on-the-command-line).
`--bank` selects a bank first, `--address` looks up an address and `--offset`
a file offset:

```sh
hiewbie --run-extension banked-map.hxe --contribution address-map \
  --bank 0:1 --address 8000 --offset 1010 demo.bnk
```

ends with:

```text
Address 8000: FO 0000000000002010
FO 0000000000001010: Switchable bank 0 is not selected
```

## How it works

`banked-map.manifest` has:

```text
input=document
format=0:424E4B31
contributes=address-map@2
address-space=cpu:BNK1 CPU:16
```

The `format=` signature makes the map apply on its own to a file that starts
with `BNK1` and that no built-in format claims. `analysis.set-address-map`
with `banked-map.cpu` applies it to any file, and `none` turns it off.

The editor calls `hiewbie_map(length)` once per document revision and bank
selection. The module reads the header and the vectors with `hiewbie.read`,
asks `hiewbie.context(16)` for the bank selected in slot 0, and replies:

```text
R 0 2047 - - rw
R 32768 36863 0 4112 rx
R 61440 65535 - 16 rx
S 0 Switchable 2
B 0 0 4112 4096 Bank 0
B 0 1 8208 4096 Bank 1
M 57344 61439 61440
E 61448 NMI
E 61440 RESET entry
E 61448 IRQ
```

The editor checks the reply. If the file is not a complete cartridge the
module replies with nothing. The file then has no addresses, and a Goto to one
says `the map of banked-map has no range for this file`. After an edit the
editor asks the module again.

## Limits

The module maps one slot. It does not model bank switching by writes to the
cartridge, which a real mapper would do; the user selects the bank. The access
flags (`rw`, `rx`) are checked and shown but do not restrict anything.

## Build

`examples/plugins/build.sh` rebuilds the module and packs it with
`banked-map.manifest` into `banked-map.hxe`.
