# HuC6280 instructions of the PC Engine

[huc6280.hxe](huc6280.hxe) decodes the HuC6280 code of the PC Engine and
TurboGrafx-16 in hiewbie. HIEW 8.63 has no decoder for it. Copy the package into
the [extension directory](../../docs/commands.md#installed-extensions) or load it
with **F11 → F2**.

No file header names this processor, so choose the decoder yourself:

1. Open the file and press **Ctrl+A** in Hex or Code.
2. Move to `huc6280.huc6280`. **C** changes the processor.
3. Press **F4**, type the address of the first byte and press **Enter**.
4. Press **Enter** to open Code.

| Profile | Processor |
| --- | --- |
| `huc6280` (default) | Hudson HuC6280 |
| `65c02` | The instructions that every 65C02 has, as in the [6502 plugin](../mos6502/README.md) |

After reset the first 8 KiB bank of a card is at `E000h`, so `E000` is the base
that shows its reset code. A dump with a 512-byte copier header needs `DE00`
then. Addresses are logical and have 16 bits: the bytes past `FFFFh` show as
bytes and not as code. The plugin does not follow the `MPR` registers, which map
banks into the 64 KiB of the processor.

In the browser, load the package with **Extensions → Load extension**, set the base
with `analysis.set-raw-base` in **Commands → Advanced commands** and choose the
decoder in **Headers** on the toolbar. Without a terminal:

```sh
hiewbie --run-extension plugins/huc6280/huc6280.hxe --contribution decoder \
  --base E000 game.pce
hiewbie --run-extension plugins/huc6280/huc6280.hxe --contribution decoder \
  --base E000 --cpu huc6280.huc6280.65c02 game.pce
```

## Rows

The text is that of the ca65 assembler and its `da65`: `LDA #$7F`, `TAM #$01`,
`TST #$12,$3405,X`, `TII $2000,$3000,$0010`. A 16-bit address always has four
digits. A branch wraps at 64 KiB as the program counter does.

- `JSR`, `BSR`, `JMP $1234`, the branches, `BRA`, `BBR` and `BBS` have a target.
  Its key follows the target in Code. A target outside the file has no key.
- A block transfer (`TII`, `TDD`, `TIN`, `TIA`, `TAI`) is one row of 7 bytes with
  the source, the destination and the length. The source and the destination have
  a key each, which opens the byte in Hex. An address outside the file has none.
  The length is a number: a length of `$0000` moves 65,536 bytes.
- An absolute address of data, as in `LDA $E012` or `TST #$01,$E012`, has a key
  that opens the byte in Hex. An address with an index register has none, because
  the register is not known. The
  [reference search](../../docs/commands.md#reference-search) finds these
  addresses, and both addresses of a block transfer.
- `JMP ($E012)` has the key of the word with the destination, with the mark `*`.
  `JMP ($E012,X)` has none.
- `ST0`, `ST1` and `ST2` write their number to the video controller, and `TAM`
  and `TMA` name the `MPR` registers by the bits of their number.
- A zero page address shows as `$12`. The HuC6280 keeps its zero page at the
  logical address `2000h`, so such an address has no key.
- An opcode without an instruction shows as `#UD ; undocumented` and takes one
  byte.

In the profile `65c02` the HuC6280 opcodes show as that processor reads them, so
`TAM` is a reserved NOP of one byte.

The plugin does not assemble text and does not read HuCard or CD-ROM images as
formats.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/huc6280/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/huc6280/huc6280.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_huc6280.wasm \
  --output plugins/huc6280/huc6280.hxe --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change. The tests run the
packed module. [`huc6280-decode.tsv`](../../tests/fixtures/huc6280-decode.tsv) has
636 instructions, with every opcode, and the text of `da65` from cc65, which the
debugger of MAME agrees with.
[`generate_huc6280_vectors.py`](../../scripts/generate_huc6280_vectors.py) writes
the file without the decoder. The `65c02` profile reads the `65c02` rows of
[`mos6502-decode.tsv`](../../tests/fixtures/mos6502-decode.tsv). The decoder is
original code on the [6502 family decoder](../mos6502-decoder/src/lib.rs), and the
[`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
