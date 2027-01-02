# Game Boy Advance plugin

[gba.hxe](gba.hxe) opens Game Boy Advance cartridges and multiboot images with their
ARM and Thumb code, addresses and header. The editor itself knows no such file:
without this package a `.gba` file opens as ordinary bytes. HIEW 8.63 decodes ARM, but
it has no reader for this header and shows file offsets.

The plugin supplies three contribution points of
[ADR 0015](../../docs/adr/0015-extension-contribution-points.md):

| Part | What it does |
| --- | --- |
| `decoder@2` | Decodes A32 and Thumb of the ARM7TDMI for Code, as `gba.arm` and `gba.thumb` |
| `address-map@2` | Maps the cartridge at 08000000h with its mirrors, or a multiboot image at 02000000h, as `gba.bus` |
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
   `gba.thumb` and press **Enter**.

A dump without a cartridge header, such as a part of the work RAM, gives no addresses.
Choose `gba.arm` or `gba.thumb` in Ctrl+A, press **F4** and type the address of the
first byte, for example `3000000`.

The same file runs without a terminal. The module has two decoders, so the command
names one:

```sh
hiewbie --run-extension plugins/gba/gba.hxe --contribution decoder:arm --entry game.gba
hiewbie --run-extension plugins/gba/gba.hxe --contribution decoder:thumb \
  --address 80002d4 game.gba
hiewbie --run-extension plugins/gba/gba.hxe --contribution decoder:arm \
  --bank 0:1 --entry demo.mb
hiewbie --run-extension plugins/gba/gba.hxe --contribution decoder:thumb --base 3000000 iwram.bin
hiewbie --run-extension plugins/gba/gba.hxe --contribution format-view game.gba
```

## Code

The decoders know ARMv4T, the version of the ARM7TDMI. The rows read like those of the
editor's own ARM and Thumb decoder with
[ARMv4T](../../docs/arm-revision-coverage.md) selected, with HIEW's numbers:
`ldrh r0,[r1,#4]`, `str r0,[r0,#0208]`, `push {r4-r7,lr}`, `svc 5`. The processor has
one version, so there are no CPU profiles.

- An instruction that a later version added, such as `BLX`, `CLZ`, `BKPT` or `LDRD`,
  shows as `#UD ; requires ARMv5T`, with the first version that has it.
- `B` and `BL` have a target. `BX PC` leads from Thumb to ARM code, and the key changes
  the decoder with it. **Backspace** restores it. `BX` with another register has no
  key, because the register is not known.
- `ldr r1,[008000104]` and `adr r2,0080000FD` show the address of an operand at a
  distance from PC. Its key opens the byte in Hex when the file has it.
- Half of a Thumb `BL` alone shows as `#UNK` with the reason.
- A row with wrong should-be bits ends in `UNPREDICTABLE`. Registers for which the
  manual gives no result, such as PC as a factor, are `#UD ; unpredictable operands`.

The plugin has decoders of its own, because an address map can only name a decoder of
its module. [A test](../../crates/hiewbie/src/terminal/gba_tests.rs) compares the rows
of every instruction with the built-in decoder, and
[another one](../../crates/hiewbie-plugin/src/tests/isa.rs) what both accept. A plugin
cannot read the word that a literal load finds, so its rows leave out the loaded value,
`;=080000FD`, and the key behind it. F2 assembles text only for the built-in `ARM` and
`Thumb`. Select them in Ctrl+A, with ARMv4T under F5, to use both with the addresses of
the plugin.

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

The plugin does not assemble text. Save types, the functions of the BIOS and files of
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
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Without `--check` the script writes the package again, after a source change.
[`armv4t-decode.tsv`](../../tests/fixtures/armv4t-decode.tsv) has every instruction with
each of its operand forms and the text of GNU objdump.
[`generate_armv4t_vectors.py`](../../scripts/generate_armv4t_vectors.py) writes the file
without the decoder and lists the changes of notation. The
[fixture](../../tests/fixtures/gba_images.rs) generates its cartridge with placeholder
bytes in place of the logo. The decoders are original code, and the
[`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers them.
