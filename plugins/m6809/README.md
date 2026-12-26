# Motorola 6809 and Hitachi 6309 instructions

[m6809.hxe](m6809.hxe) decodes code of the Motorola 6809 and the Hitachi 6309 in
hiewbie, for example of the TRS-80 Color Computer, the Dragon 32 and 64, the Vectrex,
arcade boards of Williams and OS-9. HIEW 8.63 has no decoder for them. Copy the package
into the [extension directory](../../docs/commands.md#installed-extensions) or load it
with **F11 → F2**.

The plugin reads no file header, so choose the decoder yourself:

1. Open the file and press **Ctrl+A** in Hex or Code.
2. Move to `m6809.6809`. **C** changes the processor.
3. Press **F4**, type the address of the first byte and press **Enter**. A cartridge of
   the Color Computer is at `C000`, and one of the Vectrex at `0`.
4. Press **Enter** to open Code.

| Profile | Processor |
| --- | --- |
| `6809` (default) | Motorola 6809 |
| `6309` | Hitachi 6309, with its registers `E`, `F`, `W`, `Q` and `V` |

In the browser, load the package with **Extensions → Load extension**, set the base
with `analysis.set-raw-base` in **Commands → Advanced commands** and choose the
decoder in **Headers** on the toolbar. Without a terminal:

```sh
hiewbie --run-extension plugins/m6809/m6809.hxe --contribution decoder \
  --base C000 --arch m6809.6809 cartridge.rom
hiewbie --run-extension plugins/m6809/m6809.hxe --contribution decoder \
  --base C000 --cpu m6809.6809.6309 cartridge.rom
```

## Rows

The text is that of the Motorola manual with the numbers of the other plugins: all digits
and `h`, and a `0` in front of a letter, as in `LDX #0C000h`. A place in the direct page
has two digits, as in `LDA 05h`, and an address four.

- Branches, `JMP` and `JSR` with an address have a target. Its key follows the target in
  Code.
- `LEAX 0C00Fh,PCR` shows the address that the program counter and the distance make, and
  it has a key. In `JMP [0FFFEh]` the key opens the pointer in Hex.
- An operand in the direct page has no key, because its page is in the register `DP`.
  Neither has an operand with another index register.
- A distance of 16 bits has no sign, as in `LDA 0C123h,X`, because it is often the
  address of a table.
- `PSHS` lists the registers in the order of the push, and `PULS` in that of the pull.
  `D` stands for `A` and `B`.
- An instruction, an indexed mode or a register that only the 6309 has is `#UNK` in the
  profile of the 6809. The 6809 also runs opcodes that its manual does not list, such as
  `01` as `NEG`. They are `#UNK` or `#UD`.

The plugin does not assemble text, and it does not read cassette files, OS-9 modules or
the header of a Vectrex cartridge.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/m6809/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/m6809/m6809.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_m6809.wasm \
  --output plugins/m6809/m6809.hxe --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change, or run
`sh plugins/build.sh m6809`. The tests run the packed module.
[`m6809-decode.tsv`](../../tests/fixtures/m6809-decode.tsv) has 8,232 rows for both
processors with their text and targets. They come from `unidasm` of MAME 0.276 by
[`generate_m6809_vectors.py`](../../scripts/generate_m6809_vectors.py), which names each
place where `unidasm` and the manuals differ. The decoder is original code, written from
the MC6809 programming manual (M6809PM/AD, 1981) and the HD63B09EP Technical Reference
Guide, and the [`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
