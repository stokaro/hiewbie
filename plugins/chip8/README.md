# CHIP-8, SUPER-CHIP and XO-CHIP instructions

[chip8.hxe](chip8.hxe) decodes CHIP-8 programs in hiewbie, for example the games of
the COSMAC VIP and of the HP 48 calculators and the entries of the Octojam. HIEW 8.63
has no decoder for them. Copy the package into the
[extension directory](../../docs/commands.md#installed-extensions) or load it with
**F11 → F2**.

A program has no header, so choose the decoder yourself:

1. Open the file and press **Ctrl+A** in Hex or Code.
2. Move to `chip8.chip8`. **C** changes the dialect.
3. Press **F4**, type `200` and press **Enter**. Almost every program starts there.
4. Press **Enter** to open Code.

| Profile | Dialect |
| --- | --- |
| `chip8` (default) | CHIP-8 of the COSMAC VIP |
| `schip` | SUPER-CHIP 1.1 of the HP 48 |
| `xochip` | XO-CHIP of Octo |

In the browser, load the package with **Extensions → Load extension**, set the base
with `analysis.set-raw-base` in **Commands → Advanced commands** and choose the
decoder in **Headers** on the toolbar. Without a terminal:

```sh
hiewbie --run-extension plugins/chip8/chip8.hxe --contribution decoder \
  --base 200 --arch chip8.chip8 game.ch8
hiewbie --run-extension plugins/chip8/chip8.hxe --contribution decoder \
  --base 200 --cpu chip8.chip8.xochip game.ch8
```

## Rows

The mnemonics are those of Cowgod's Chip-8 Technical Reference, as in `LD V1,05h`,
`JP 206h` and `DRW V1,V2,5`. An address has three digits, and four in the long load of
XO-CHIP. A number that starts with a letter has a `0` in front.

- `JP` and `CALL` have a target. Its key follows the target in Code. `JP V0,300h` adds
  a register, so it has no target.
- `SE`, `SNE`, `SKP` and `SKNP` have a key for the instruction behind the skipped one.
  XO-CHIP also passes over an instruction of four bytes.
- The address in `LD I,20Ch` has a key that opens the byte in Hex. The
  [reference search](../../docs/commands.md#reference-search) finds these rows too.
- `F000 1234` is one row in XO-CHIP, `LD I,1234h`. The other dialects do not have
  it: `F000` is `#UNK` there, and the next word is a row of its own.
- SUPER-CHIP shifts a register in place, as in `SHR V1`. The other dialects shift the
  second register into the first one, as in `SHR V1,V2`. In SUPER-CHIP `B345` adds
  `V3`, and its row is `JP V3,345h`.
- XO-CHIP has no mnemonics in the style of Cowgod. The plugin writes `SCU 4`,
  `PLANE 3`, `AUDIO`, `PITCH V1`, and `LD [I],V1-V4` and `LD V1-V4,[I]` for a range of
  registers.
- `SYS 123h` calls machine code of the host computer. The decoder does not follow it.
- A word that another dialect has is `#UNK`, and one that none has is `#UD`.

Code and pictures are mixed in a program. An instruction can start at an odd address,
so move by one byte to read the code behind a picture.

The plugin does not assemble text, and it does not read the source language of Octo.
The example [`chip8-decoder`](../../examples/plugins/chip8-decoder/README.md) shows how
to write such a plugin and has two dialects.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/chip8/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/chip8/chip8.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_chip8.wasm \
  --output plugins/chip8/chip8.hxe --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change, or run
`sh plugins/build.sh chip8`. The tests run the packed module.
[`chip8-decode.tsv`](../../tests/fixtures/chip8-decode.tsv) has 342 words for each
dialect with their text and targets. They come from the decompiler of Octo at commit
`76f816c8` (MIT), whose statements
[`generate_chip8_vectors.py`](../../scripts/generate_chip8_vectors.py) turns into the
mnemonics. The decoder is original code, and the
[`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
