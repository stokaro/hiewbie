# RCA COSMAC 1802 instructions

[cosmac.hxe](cosmac.hxe) decodes code of the RCA CDP1802 and of its successors in
hiewbie, for example of the COSMAC ELF, the COSMAC VIP, the RCA Studio II, the Comx-35
and the Membership Card. HIEW 8.63 has no decoder for them. Copy the package into the
[extension directory](../../docs/commands.md#installed-extensions) or load it with
**F11 → F2**.

The plugin reads no file header, so choose the decoder yourself:

1. Open the file and press **Ctrl+A** in Hex or Code.
2. Move to `cosmac.1802`. **C** changes the processor.
3. Press **F4**, type the address of the first byte and press **Enter**. The processor
   starts at `0` after a reset.
4. Press **Enter** to open Code.

| Profile | Processor |
| --- | --- |
| `1802` (default) | CDP1802 |
| `1805` | CDP1804, CDP1805 and CDP1806, with the instructions behind the byte `68` |

In the browser, load the package with **Extensions → Load extension**, set the base
with `analysis.set-raw-base` in **Commands → Advanced commands** and choose the
decoder in **Headers** on the toolbar. Without a terminal:

```sh
hiewbie --run-extension plugins/cosmac/cosmac.hxe --contribution decoder \
  --base 0 --arch cosmac.1802 rom.bin
hiewbie --run-extension plugins/cosmac/cosmac.hxe --contribution decoder \
  --base 0 --cpu cosmac.1802.1805 rom.bin
```

## Rows

The mnemonics are those of the RCA manual, as in `LBR 1234h`, `LDI 0FFh` and `SEP R3`.
The registers are `R0` to `RF`, the digits of the opcode.

- Branches and `SCAL` have a target. Its key follows the target in Code. A short branch
  changes the low byte of the program counter, so it stays in the page of its second
  byte. `SEP` makes another register the program counter and has no target.
- `SKP`, `LSKP` and the conditional long skips have a key for the instruction behind
  the skipped bytes. The text has no address, as in the manual.
- `68` is `#UNK` for the CDP1802. In the profile `1805` an opcode behind it that the
  data sheet does not have is `#UD`.
- An opcode with two names has the first one of the manual: `BDF` is also `BPZ` and
  `BGE`, `SKP` is also `NBR`, `SHRC` is also `RSHR`.

The plugin does not assemble text, and it does not read tapes or cartridge files.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/cosmac/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/cosmac/cosmac.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_cosmac.wasm \
  --output plugins/cosmac/cosmac.hxe --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change, or run
`sh plugins/build.sh cosmac`. The tests run the packed module.
[`cosmac-decode.tsv`](../../tests/fixtures/cosmac-decode.tsv) has each opcode with two
operands for both profiles, with its text and target. They come from `unidasm` of MAME
0.276 by [`generate_cosmac_vectors.py`](../../scripts/generate_cosmac_vectors.py).
`DBNZ` comes from the data sheet, because `unidasm` reads it with an address of one
byte. The decoder is original code, written from the RCA User Manual for the CDP1802
(MPM-201A) and the data sheet of the CDP1805AC and CDP1806AC, and the
[`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
