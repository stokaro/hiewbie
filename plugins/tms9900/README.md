# TMS9900 and TMS9995 instructions

[tms9900.hxe](tms9900.hxe) decodes code of the Texas Instruments TMS9900 and TMS9995
in hiewbie, for example of the TI-99/4A and the Geneve 9640. HIEW 8.63 has no decoder
for them. Copy the package into the
[extension directory](../../docs/commands.md#installed-extensions) or load it with
**F11 → F2**.

The plugin reads no file header, so choose the decoder yourself:

1. Open the file and press **Ctrl+A** in Hex or Code.
2. Move to `tms9900.9900`. **C** changes the processor.
3. Press **F4**, type the address of the first byte and press **Enter**. A cartridge
   of the TI-99/4A is at `6000`, and its console ROM at `0`.
4. Press **Enter** to open Code.

| Profile | Processor |
| --- | --- |
| `9900` (default) | TMS9900 and TMS9980 |
| `9995` | TMS9995, which adds `MPYS`, `DIVS`, `LST` and `LWP` |

In the browser, load the package with **Extensions → Load extension**, set the base
with `analysis.set-raw-base` in **Commands → Advanced commands** and choose the
decoder in **Headers** on the toolbar. Without a terminal:

```sh
hiewbie --run-extension plugins/tms9900/tms9900.hxe --contribution decoder \
  --base 6000 --arch tms9900.9900 cartridge.bin
hiewbie --run-extension plugins/tms9900/tms9900.hxe --contribution decoder \
  --base 6000 --cpu tms9900.9900.9995 cartridge.bin
```

## Rows

The text is that of the assembler of Texas Instruments: `>1234` is a hexadecimal
number, `@>8300` a place in memory, `@>0002(R1)` one behind a register, `*R1` a pointer
and `*R1+` a pointer that moves on. Counts and the distances of `SBO`, `SBZ` and `TB` are
decimal.

- `B`, `BL` and the jumps have a target. Its key follows the target in Code. `BLWP`
  reads two words, the workspace and the program counter, and its key opens them in Hex.
- An operand such as `@>8300` has a key for the word there. An instruction with two of
  them has two keys. The [reference search](../../docs/commands.md#reference-search)
  finds these rows too.
- `RT` is `B *R11`, and `NOP` is a jump to the next word.
- A shift without a count takes it from `R0`, as in `SRL R1,R0`.
- The TMS9900 ignores the bits that an instruction does not use. The TMS9995 has an
  interrupt for such a word, and its row is `#UD`. An instruction of the TMS9995 is
  `#UNK` in the profile of the TMS9900.

The plugin does not assemble text. It does not read GPL code of a GROM, and it does not
read TIFILES or V9T9 disk files.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/tms9900/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/tms9900/tms9900.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_tms9900.wasm \
  --output plugins/tms9900/tms9900.hxe --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change, or run
`sh plugins/build.sh tms9900`. The tests run the packed module.
[`tms9900-decode.tsv`](../../tests/fixtures/tms9900-decode.tsv) has 2,698 rows for both
processors with their text and targets. They come from `unidasm` of MAME 0.276 by
[`generate_tms9900_vectors.py`](../../scripts/generate_tms9900_vectors.py), which also
compares the illegal words with the list in the TMS9995 data manual. The decoder is
original code, written from the data manuals of the TMS9900 (May 1976) and the TMS9995,
and the [`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
