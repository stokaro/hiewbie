# Intel 8051 instructions

[mcs51.hxe](mcs51.hxe) decodes code of the Intel 8051 (MCS-51) family in hiewbie,
for example of keyboards, USB and card reader controllers, cheap gadgets and many
embedded boards. HIEW 8.63 has no decoder for it. Copy the package into the
[extension directory](../../docs/commands.md#installed-extensions) or load it with
**F11 → F2**.

The plugin reads no file header, so choose the decoder yourself:

1. Open a raw binary image and press **Ctrl+A** in Hex or Code.
2. Move to `mcs51.8051`. **C** changes the processor.
3. Press **F4**, type the address of the first byte and press **Enter**. A firmware
   image usually starts at `0`, the reset vector.
4. Press **Enter** to open Code.

| Profile | Processor |
| --- | --- |
| `8051` (default) | 8051 and its relatives without Timer 2, such as the 8031 and the 8751 |
| `8052` | 8052 and 8032, with the Timer 2 registers |

In the browser, load the package with **Extensions → Load extension**, set the base
with `analysis.set-raw-base` in **Commands → Advanced commands** and choose the
decoder in **F8 Header**. There `analysis.set-cpu-profile` with
`mcs51.8051.8052` selects the 8052. Without a terminal:

```sh
hiewbie --run-extension plugins/mcs51/mcs51.hxe --contribution decoder \
  --base 0 firmware.bin
hiewbie --run-extension plugins/mcs51/mcs51.hxe --contribution decoder \
  --base 0 --cpu mcs51.8051.8052 firmware.bin
```

## Rows

Code memory is a space of its own with 64 KiB. Instructions have 1 to 3 bytes, and
16-bit operands have the high byte first. Numbers have all their digits and `h`,
and a `0` in front of a letter, as the Intel manual writes them: `LCALL 0030h`,
`MOV A,#0FFh`.

- A special function register has its name, as in `PUSH ACC` and `MOV PSW,#18h`.
  An address of the internal RAM or an address without a register is a number.
- A bit with a name of its own has it: `SETB TR0`, `CLR EA`, `JB RI,0100h`. The
  other bits have the register and the number, as in `SETB P1.0` and `ACC.7`. The
  bits of the RAM are `20h.0` to `2Fh.7`. The pins of the ports keep their port
  number, so `P1.0` is not `T2`. `CPRL2` and `CT2` are the manual's `CP/RL2` and
  `C/T2`, because `/` in an operand is the complement of a bit.
- `LJMP`, `LCALL`, `AJMP`, `ACALL`, `SJMP` and the conditional jumps have a
  target. Its key follows the target in Code. A target outside the file has no key,
  and neither has `JMP @A+DPTR`.
- `AJMP` and `ACALL` take the upper five bits of their target from the address of
  the next instruction, so they stay in its 2 KiB block: at 0100h, `31 23` is
  `ACALL 0123h` and `11 23` is `ACALL 0023h`.
- A direct address is in the internal RAM or a register, not in the code, so it has
  no key. `MOVC` reads of code memory are not resolved.
- `A5` is the one reserved opcode and shows as `#UD ; reserved`.

The plugin does not assemble text, does not read Intel HEX files and does not
switch code banks. Registers of derivatives, such as the Dallas, Silicon Labs and
Nuvoton parts, show as numbers.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/mcs51/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/mcs51/mcs51.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_mcs51.wasm \
  --output plugins/mcs51/mcs51.hxe --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change. The tests run the
packed module. [`mcs51-decode.tsv`](../../tests/fixtures/mcs51-decode.tsv) has every
opcode, direct address and bit address of both profiles, about 2,000 rows. The text
comes from the disassembler of MAME, and uCsim has to agree on each row.
[`generate_mcs51_vectors.py`](../../scripts/generate_mcs51_vectors.py) writes the
table. The decoder is original code, and the
[`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
