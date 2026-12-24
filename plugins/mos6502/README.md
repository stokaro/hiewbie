# 6502 and 65C02 instructions

[mos6502.hxe](mos6502.hxe) decodes code of the 6502 family in hiewbie, for
example of the Apple II, Commodore 64, Atari 2600, BBC Micro and many arcade
boards. HIEW 8.63 has no decoder for it. Copy the package into the
[extension directory](../../docs/commands.md#opening-a-format) or load it with
**F11 → F2**.

No file header names these processors, so choose the decoder yourself:

1. Open the file and press **Ctrl+A** in Hex or Code.
2. Move to `mos6502.mos6502`. **C** changes the processor.
3. Press **F4**, type the address of the first byte, for example `800`, and
   press **Enter**.
4. Press **Enter** to open Code.

| Profile | Processor |
| --- | --- |
| `6502` (default) | NMOS 6502, 6507 and 6510 with the 151 documented opcodes |
| `6502x` | The same processors with the undocumented opcodes that do the same on each chip |
| `65c02` | The instructions that every 65C02 has. The 65SC02 has only these |
| `r65c02` | Rockwell R65C02, with `BBR`, `BBS`, `RMB` and `SMB` |
| `w65c02s` | WDC W65C02S, which also has `WAI` and `STP` |

The 2A03 of the NES belongs to the
[NES plugin](../nes-cartridge/README.md), which also knows the banks of a
cartridge. Both use the same [decoder](../mos6502-decoder/src/lib.rs).

Without a terminal:

```sh
hiewbie --run-extension plugins/mos6502/mos6502.hxe --contribution decoder \
  --base 800 --cpu mos6502.mos6502.65c02 program.bin
```

## Rows

The text follows the manuals and the ca65 assembler: `LDA #$7F`, `STA ($12),Y`,
`BBR0 $12,$0808`. Addresses have 16 bits, and a branch wraps at 64 KiB as the
program counter does.

- `JSR`, `JMP $1234`, the branches, `BRA`, `BBR` and `BBS` have a target. Its key
  follows the target in Code. A target outside the file has no key.
- An absolute address of data, as in `LDA $0812`, has a key that opens the byte
  in Hex. An address with an index register has none, because the register is not
  known. The [reference search](../../docs/commands.md#reference-search) finds
  both kinds.
- `JMP ($0812)` has the key of the word with the destination, with the mark `*`.
  `JMP ($0812,X)` has none.
- An opcode without an instruction shows as `#UD` with the reason: `undocumented`
  or `unstable opcode` for the NMOS processors, `reserved NOP` for the 65C02. A
  reserved opcode of the 65C02 takes the 1 to 3 bytes that the processor skips.
- `BRK` has one byte, as in the manual and in da65. The byte behind it, which the
  processor skips on return, is a row of its own.

In the profile `6502x` a comment names the operation, for example
`LAX $12 ; LDA+TAX`. The [catalog](../../docs/cpu-encodings.md#ricoh-2a03-and-2a07-undocumented-opcodes)
has the sources of these opcodes. Seven of them have a result that depends on the
chip and stay undefined.

The plugin does not assemble text and does not read the containers of these
machines, such as `.prg` or disk images. Their first bytes are a header: for a
`.prg` file with the load address 0801h, set the base to 07FFh.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/mos6502/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/mos6502/mos6502.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_mos6502.wasm \
  --output plugins/mos6502/mos6502.hxe --check
cargo test --locked -p hiewbie-mos6502-decoder
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change. The tests run the
packed module. [`mos6502-decode.tsv`](../../tests/fixtures/mos6502-decode.tsv) has
2,998 instructions, with every opcode of each profile, and the text of `da65` from
cc65. [`generate_mos6502_vectors.py`](../../scripts/generate_mos6502_vectors.py)
writes the file without the decoder. The decoder is original code, and the
[`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
