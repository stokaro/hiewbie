# RISC-V instructions

[riscv.hxe](riscv.hxe) decodes RISC-V code in hiewbie. HIEW 8.63 has no RISC-V
decoder. Copy the package into the
[extension directory](../../docs/commands.md#installed-extensions) or load it with
**F11 → F2**, then open the file.

| File | Chosen profile |
| --- | --- |
| ELF with machine 243 | From the class and the RVC flag of the header |
| PE and TE with machine 5032h | `rv32gc` |
| PE and TE with machine 5064h | `rv64gc` |
| Raw bytes that the [detector](../../docs/commands.md#raw-code-detection) recognizes | `rv32gc` or `rv64gc` |

Machine 5128h (RV128) is not decoded. For other files choose `riscv.riscv`
with **Ctrl+A**. **C** in that window changes the profile:

| Profile | Instructions |
| --- | --- |
| `rv64gc`, `rv32gc` | I, M, A, F, D, C, Zicsr, Zifencei and the privileged returns, `wfi` and `sfence.vma` |
| `rv64g`, `rv32g` | The same without C. A 16-bit encoding is unknown |

V, Zb*, Zk*, H and vendor extensions are unknown instructions. An encoding of
48 bits or more is one unknown instruction with the length that the encoding
scheme gives. The float ABI in the ELF flags does not change the profile: it
says how functions pass arguments, and code for a soft-float ABI can use F and
D.

The text follows GNU objdump: ABI register names, pseudo-instructions such as
`li`, `mv`, `ret` and `beqz`, and decimal immediates. `jal` and the conditional
branches have a target. `jalr` and an `auipc` pair have none.

## Differences from GNU objdump 2.44

Four groups of encodings follow the RISC-V manual instead:

- `c.addi16sp` with 0 and RV32 shifts by 32 or more are reserved, so they are
  unknown. objdump writes them as instructions.
- `fcvt.d.s`, `fcvt.d.w` and `fcvt.d.wu` are exact and valid with any rounding
  mode. objdump knows only the mode `rne`; the plugin adds the mode to the
  text.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/riscv/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/riscv/riscv.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_riscv.wasm \
  --output plugins/riscv/riscv.hxe --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change. The tests run the
packed module. [`riscv-decode.tsv`](../../tests/fixtures/riscv-decode.tsv) has
about 2,650 instructions with the text of GNU objdump.
[`generate_isa_vectors.py`](../../scripts/generate_isa_vectors.py) writes it
from generated words, without the decoder. The decoder is original code, and
the [`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
