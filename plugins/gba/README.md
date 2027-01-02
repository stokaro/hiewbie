# Game Boy Advance plugin

[gba.hxe](gba.hxe) opens Game Boy Advance cartridges and multiboot images with their
ARM and Thumb code, addresses and header. The editor itself knows no such file:
without this package a `.gba` file opens as ordinary bytes. HIEW 8.63 decodes ARM, but
it has no reader for this header and shows file offsets.

The plugin supplies two contribution points of
[ADR 0015](../../docs/adr/0015-extension-contribution-points.md):

| Part | What it does |
| --- | --- |
| `address-map@2` | Maps the cartridge at 08000000h with its mirrors, or a multiboot image at 02000000h, as `gba.bus`. Code uses the editor's own ARM decoder with ARMv4T |
| `format-view@2` | The F8 screens: the cartridge header with its checksum and the list of the load addresses |

## Use it

1. Copy the package into the [extension directory](../../docs/commands.md#installed-extensions)
   or open **F11 → F2 Load** and select the file. In the
   [browser](https://online.hiewbie.com/) choose **Extensions → Load extension**.
2. Open a ROM. Hex shows the first byte at `.08000000`. **Enter** decodes the entry
   branch, and its key at the right, **1**, leads behind the header, usually to
   080000C0h. **Backspace** returns.
3. **F8** shows the header. **F5** goes to the entry.
4. For a multiboot image press **F8 → F6**, move to `02000000  Multiboot` and press
   **Enter**. **Shift+F8** has the same list with the vectors, and so has the command
   `analysis.select-bank 0 1`.
5. The start of a cartridge is ARM code. For Thumb code press **Ctrl+A**, move to
   `Thumb` and press **Enter**.

A dump without a cartridge header, such as a part of the work RAM, gives no addresses.
Choose `ARM` or `Thumb` in Ctrl+A, press **F5** until the version is `armv4t`, press **F4** and type the
address of the first byte, for example `3000000`.

The same file runs without a terminal:

```sh
hiewbie --run-extension plugins/gba/gba.hxe --contribution address-map --entry --count 16 game.gba
hiewbie --run-extension plugins/gba/gba.hxe --contribution address-map --address 80002d4 --count 16 game.gba
hiewbie --run-extension plugins/gba/gba.hxe --contribution address-map --bank 0:1 --entry --count 16 demo.mb
hiewbie --run-extension plugins/gba/gba.hxe --contribution format-view game.gba
hiewbie --disassemble --arch thumb --arm-revision armv4t --base 3000000 iwram.bin
```

## Code

The code of the ARM7TDMI is [ARMv4T](../../docs/arm-revision-coverage.md), and the map of the plugin names this version of the
editor's decoder. Ctrl+A shows `auto, armv4t`. So the rows, keys and colors are those of other ARM
files, and F2 assembles ARMv4T.

- An instruction that a later version added, such as `BLX`, `CLZ`, `BKPT` or `LDRD`,
  says `unsupported: requires ARMv5T`, with the first version that has it.
- `B` and `BL` have a target. `BX PC` leads from Thumb to ARM code, and the key changes
  the decoder with it. **Backspace** restores it. `BX` with another register has no
  key, because the register is not known.
- `ldr r1,[008000104] ;=080000FD` shows the address and the loaded value, with a key for each.

## Header and addresses

F8 shows the entry branch, the title, game code, maker code, unit code and version, and
the checksum at 0BDh over the bytes 0A0h to 0BCh. A `!` marks a wrong checksum with the
value that the bytes give, and a wrong fixed value at 0B2h. None of this blocks Code.
The screen does not show or check the logo at 004h to 09Fh.

| Load address | Where the file is | Entry |
| --- | --- | --- |
| Cartridge | 08000000h, up to 32 MiB. The mirrors at 0A000000h and 0C000000h show the same bytes | 08000000h |
| Multiboot | 02000000h, for a file of at most 256 KiB | 020000C0h, and 020000E0h for a program from a GameCube |

The header does not tell a multiboot image from a cartridge, so the plugin does not
guess: a file is a cartridge until the user selects the other address. The work RAM,
the registers, the video memory and the save memory have addresses without file bytes,
and a target there has no key.

The plugin recognizes a file by the ten bytes at 0B2h: the fixed value 96h, the unit
code, the device type and the reserved bytes, which are 0. For another file
`analysis.set-address-map gba.bus` and `analysis.set-format-view gba` apply the map
and the screens by name.

Save types, the functions of the BIOS and files of
the Nintendo DS are outside its scope. The manifest declares `input=document` and no
capability, so the module reads the open file and cannot propose a change.

## Rebuild and verify

Use the repository toolchain with the `wasm32-unknown-unknown` target. The guest has a
separate lockfile.

```sh
cargo test --locked --manifest-path plugins/gba/Cargo.toml
sh plugins/build.sh gba --check
cargo test --locked -p hiewbie --bin hiewbie gba_
cargo test --locked -p hiewbie --test extension_cli gba
cargo test --locked -p hiewbie-plugin --lib armv4t
```

Without `--check` the script writes the package again, after a source change.
[`armv4t-decode.tsv`](../../tests/fixtures/armv4t-decode.tsv) has every instruction of ARMv4T with
each of its operand forms and the text of GNU objdump.
[`generate_armv4t_vectors.py`](../../scripts/generate_armv4t_vectors.py) writes the file
without the decoder and lists the changes of notation. The editor's decoder is tested with it. The
[fixture](../../tests/fixtures/gba_images.rs) generates its cartridge with placeholder
bytes in place of the logo.
