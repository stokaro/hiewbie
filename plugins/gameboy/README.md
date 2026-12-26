# Game Boy plugin

[gameboy.hxe](gameboy.hxe) opens Game Boy and Game Boy Color cartridges with their
SM83 code, CPU addresses, banks and header. The editor itself contains no Game Boy
code: without this file a `.gb` file opens as ordinary bytes. HIEW 8.63 has no
decoder for this processor.

The plugin supplies three contribution points of
[ADR 0015](../../docs/adr/0015-extension-contribution-points.md):

| Part | What it does |
| --- | --- |
| `decoder@1` | Decodes the Sharp SM83 for Code, as `gameboy.sm83` |
| `address-map@2` | Maps bank 0 at 0000h, the selected bank at 4000h, the entry and the interrupt vectors, as `gameboy.cpu` |
| `format-view@2` | The F8 screens: the cartridge header with its checksums and the table of the banks |

## Use it

1. Copy the package into the [extension directory](../../docs/commands.md#installed-extensions)
   or open **F11 → F2 Load** and select the file. In the
   [browser](https://online.hiewbie.com/) choose **Extensions → Load extension**.
2. Open a ROM and press **F8** in Hex. **F5** goes to the entry at 0100h, and
   **Enter** decodes it.
3. In Code press the key at the right of a jump or call, for example **1**, to go to
   its target, and **Backspace** to return.
4. **F8 → F6** lists the banks. **Enter** shows the selected one at 4000h.
   **Shift+F8** has the same banks with the vectors, and the command
   `analysis.select-bank` selects one by number.

A dump without a cartridge header, such as a single bank or the boot ROM, gives no
addresses. Press **Ctrl+A**, move to `gameboy.sm83`, press **F4** and type the address
of the first byte, for example `4000`.

The same file runs without a terminal:

```sh
hiewbie --run-extension plugins/gameboy/gameboy.hxe --contribution decoder --entry game.gb
hiewbie --run-extension plugins/gameboy/gameboy.hxe --contribution decoder \
  --bank 0:3 --address 4000 game.gb
hiewbie --run-extension plugins/gameboy/gameboy.hxe --contribution decoder --base 4000 bank3.bin
hiewbie --run-extension plugins/gameboy/gameboy.hxe --contribution format-view game.gb
```

## Code

The text follows Pan Docs, with parentheses for memory: `LDH ($FF44),A`,
`LD (HL+),A`, `LD HL,SP+$05`. The two consoles have the same instructions, so the
decoder has no CPU profiles.

- `JP`, `JR`, `CALL` and `RST` have a target. `JP (HL)` has none, because the register
  is not known. A target outside the file, for example in work RAM, has no key.
- A target at 4000h to 7FFFh has a key only while a bank is selected there. The plugin
  does not guess the bank.
- An address in `LD A,($4000)` or `LDH` is a reference to data. Its key opens the byte
  in Hex when the file has it.
- `STOP` takes two bytes. The second one is 0 in ordinary code, and another value
  follows the name, as in `STOP $34`.
- The eleven opcodes without an instruction show as `#UD ; stops the CPU`.

## Header and banks

F8 shows the fields at 0100h to 014Fh. A `!` marks a checksum that does not match the
bytes, with the value that they give, and a file whose size differs from the header.
None of this blocks Code. The global checksum is the sum of the whole file.

| Cartridge | Bank at 4000h |
| --- | --- |
| ROM only | Bank 1, always |
| MBC1 | 128 banks. With more than 16 (256 KiB) the chip cannot show 0, 20h, 40h and 60h there |
| MBC2 | 16 banks. With more than 8 (128 KiB) it cannot show 0 |
| MBC3, MBC30 | 256 banks. With more than 64 (1 MiB) it cannot show 0 |
| MBC5 | 512 banks |

The first three chips read a bank number of 0 as 1, but they compare the whole
register, and a small ROM uses only its lower bits. A program can therefore select
bank 0 on it with another value, for example 10h on an MBC1 with 256 KiB.

The number of banks comes from the size of the file. A bank that a chip cannot show
stays in the list with the text `never here`. The map always has bank 0 at 0000h: an
MBC1 in its second mode can show 20h, 40h or 60h there, which the plugin does not
model. For MMM01, MBC6, MBC7, HuC1, HuC3, TAMA5 and the Pocket Camera only bank 0 has
addresses, and the rest of the file stays available by offset.

The plugin recognizes a cartridge by the first eight bytes of the logo at 0104h. For a
file without them, `analysis.set-address-map gameboy.cpu` and
`analysis.set-format-view gameboy` apply the map and the screens by name.

The plugin does not assemble text. Sound files (`.gbs`), Super Game Boy packets and
save files are outside its scope. The manifest declares `input=document` and no
capability, so the module reads the open file and cannot propose a change.

## Rebuild and verify

Use the repository toolchain with the `wasm32-unknown-unknown` target. The guest has a
separate lockfile.

```sh
cargo test --locked --manifest-path plugins/gameboy/Cargo.toml
sh plugins/build.sh gameboy --check
cargo test --locked -p hiewbie --bin hiewbie gameboy_
cargo test --locked -p hiewbie --test extension_cli game_boy
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Without `--check` the script writes the package again, after a source change.
[`sm83-decode.tsv`](../../tests/fixtures/sm83-decode.tsv) has every opcode, also behind
the prefix CB, with the text of GNU objdump.
[`generate_sm83_vectors.py`](../../scripts/generate_sm83_vectors.py) writes the file
without the decoder and lists the changes of notation. The
[fixture](../../tests/fixtures/gameboy_images.rs) generates its cartridges. The decoder
is original code, and the [`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers
it.
