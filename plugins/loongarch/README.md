# LoongArch instructions

[loongarch.hxe](loongarch.hxe) decodes LoongArch code in hiewbie. HIEW 8.63 has
no LoongArch decoder. Copy the package into the
[extension directory](../../docs/commands.md#installed-extensions) or load it with
**F11 → F2**, then open the file.

| File | Chosen profile |
| --- | --- |
| ELF with machine 258 | `la64` or `la32`, from the class |
| PE and TE with machine 6264h | `la64` |
| PE and TE with machine 6232h | `la32` |

For other files choose `loongarch.loongarch` with **Ctrl+A**. **C** in that
window changes the profile:

| Profile | Instructions |
| --- | --- |
| `la64` | All instructions of volume 1 of the reference manual: integer, floating-point, atomic and privileged |
| `la32` | Those that the manual lists for LA32, with 32-bit addresses. The others are unknown |

The vector instructions of LSX and LASX, binary translation (LBT) and
virtualization (LVZ) are unknown instructions.

The text follows GNU objdump: ABI register names with `$`, and short forms such
as `li.w`, `move`, `jr` and `ret`. Like the other rows of hiewbie, it has no
space after a comma. `b`, `bl` and the conditional branches show the address
of their target, where objdump shows the distance and adds the address as a
comment. `jirl` has no target, and a `pcaddu12i` pair is not resolved.

objdump does not separate the word sizes: it writes LA64 instructions in a
32-bit file too.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/loongarch/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/loongarch/loongarch.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_loongarch.wasm \
  --output plugins/loongarch/loongarch.hxe --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change. The tests run the
packed module. [`loongarch-decode.tsv`](../../tests/fixtures/loongarch-decode.tsv)
has about 2,000 instructions with the text of GNU objdump.
[`generate_isa_vectors.py`](../../scripts/generate_isa_vectors.py) writes it
from generated words, without the decoder, and marks the instructions that LA32
does not have. The decoder is original code, and the
[`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
