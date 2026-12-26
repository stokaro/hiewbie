# Z80, 8080 and 8085 instructions

[z80.hxe](z80.hxe) decodes code of the Zilog Z80 and of the Intel 8080 and 8085
in hiewbie, for example of the ZX Spectrum, MSX, CP/M machines, the Altair 8800
and the Radio-86RK. HIEW 8.63 has no decoder for them. Copy the package into the
[extension directory](../../docs/commands.md#installed-extensions) or load it with
**F11 → F2**.

The plugin reads no file header, so choose the decoder yourself:

1. Open the file and press **Ctrl+A** in Hex or Code.
2. Move to `z80.z80` or `z80.8080`. **C** changes the processor.
3. Press **F4**, type the address of the first byte and press **Enter**. A ROM
   usually starts at `0`, and a CP/M `.COM` program at `100`.
4. Press **Enter** to open Code.

| Decoder | Profile | Processor |
| --- | --- | --- |
| `z80.z80` | `z80` (default) | Z80 with the instructions of the Zilog manual |
| `z80.z80` | `z80x` | The same with the undocumented instructions |
| `z80.8080` | `8080` (default) | 8080 and its clone KR580VM80A |
| `z80.8080` | `8080x` | The same with the undocumented opcodes, which repeat other instructions |
| `z80.8080` | `8085` | 8085, which adds `RIM` and `SIM` |
| `z80.8080` | `8085x` | The same with its ten undocumented instructions |

The 8080 decoder uses the names of Intel, as in `LDA 2000h`. The Z80 runs almost
all 8080 code, so the Z80 decoder shows the same bytes with the names of Zilog, as
in `LD A,(2000h)`.

In the browser, load the package with **Extensions → Load extension**, set the base
with `analysis.set-raw-base` in **Commands → Advanced commands** and choose the
decoder in **Headers** on the toolbar. Without a terminal:

```sh
hiewbie --run-extension plugins/z80/z80.hxe --contribution decoder \
  --base 100 --arch z80.z80 program.com
hiewbie --run-extension plugins/z80/z80.hxe --contribution decoder \
  --base 0 --cpu z80.8080.8085 rom.bin
```

## Rows

Numbers have all their digits and `h`, and a `0` in front of a letter, as both
manuals write them: `CALL 1234h`, `JP 0C005h`, `LD A,(IX-05h)`. Addresses have 16
bits, and a relative jump wraps at 64 KiB as the program counter does.

- `JP`, `JR`, `DJNZ`, `CALL` and `RST`, and `JMP`, `CALL`, the conditional forms and
  `RST` of the 8080, have a target. Its key follows the target in Code. A target
  outside the file has no key, and neither have `JP (HL)`, `JP (IX)`, `JP (IY)` and
  `PCHL`.
- The address in `LD A,(2000h)` or `LDA 2000h` has a key that opens the byte in Hex.
  The [reference search](../../docs/commands.md#reference-search) finds these rows
  too.
- An undocumented instruction shows as `#UD ; undocumented` with its full length in
  the profiles of the manuals. The profiles with `x` show it with the comment
  `undocumented`. The comment of `8085x` also says what the instruction does, as in
  `DSUB ; undocumented, HL=HL-BC` or `JNK 0100h ; undocumented, if K=0`. `n` is the
  byte of the instruction, `CY:DE` the carry with `DE`, and `K` and `V` are flags
  that the manual leaves out.
- `DD` or `FD` in front of an instruction that does not use `HL` is a row of one byte,
  `#UD ; prefix without effect`. The instruction follows in the next row.
- The other opcodes behind `ED` are `#UD ; acts as two NOPs`.

Some undocumented instructions have several names. The plugin uses `SLL`, also
known as `SLI` and `SL1`; `RLC (IX+05h),B` for a result that also goes to a
register; and `JNK` and `JK` for the 8085, also known as `JNX5` and `JX5` or `JNUI`
and `JUI`. The
[catalog](../../docs/cpu-encodings.md#z80-8080-and-8085-undocumented-opcodes) lists
them with their sources.

The plugin does not assemble text and does not read containers such as `.sna`,
`.tap` or disk images.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/z80/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/z80/z80.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_z80.wasm \
  --output plugins/z80/z80.hxe --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change. The tests run the
packed module. [`z80-decode.tsv`](../../tests/fixtures/z80-decode.tsv) has 8,900
rows with every opcode of each prefix and profile. The text comes from GNU objdump
and from `unidasm` of MAME.
[`generate_z80_vectors.py`](../../scripts/generate_z80_vectors.py) makes the table
and stops when the two disagree about a Z80 instruction.
