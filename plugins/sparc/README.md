# SPARC instructions

[sparc.hxe](sparc.hxe) decodes SPARC code in hiewbie. HIEW 8.63 has no SPARC
decoder. Copy the package into the
[extension directory](../../docs/commands.md#installed-extensions) or load it with
**F11 → F2**, then open the file.

| File | Chosen profile |
| --- | --- |
| ELF with machine 2 | `v8` |
| ELF with machine 18 | `v8plus` |
| ELF with machine 43 | `v9` |
| Mach-O with CPU type 14 (NeXTSTEP) | `v8` |

For other files choose `sparc.sparc` with **Ctrl+A**. **C** in that window
changes the profile:

| Profile | Instructions |
| --- | --- |
| `v8` | Version 8 with its coprocessor instructions, and `umac`, `smac`, `casa` and `pwr` of the LEON processors |
| `v8plus` | Version 9 with 32-bit addresses |
| `v9` | Version 9 |

VIS and the other instructions of UltraSPARC and later processors are unknown
instructions. Instructions are big-endian in every file.

The text follows GNU objdump with its synthetic instructions, such as `mov`,
`cmp`, `clr`, `ret`, `retl` and `nop`. Like the other rows of hiewbie, it has
no space after a comma. `call` and the branches show the address of their
target. `jmpl`, `ret` and `retl` have none, and a `sethi` pair is not resolved.

Code marks the delay slot of a call, a jump and a branch. A branch with the
annul bit (`,a`) that is always or never taken, such as `ba,a`, does not
execute the next instruction, so that instruction has no mark. The slot of a
conditional branch with the annul bit runs only when the branch is taken, and
Code shows it as `; delay slot (conditional)`.

The text differs from objdump in these places:

- A reserved field that is not zero makes the instruction unknown. objdump
  ignores some of them.
- A register number that a double or quad operand cannot have makes the
  instruction unknown.
- The constant of `unimp` and `illtrap` has no sign.
- `jmpl` with a result register other than `%g0` keeps its name, where objdump
  writes `ret` or `retl`.
- In a trap instruction with `%xcc` the number does not contain the condition
  codes.
- The coprocessor branches exist in `v8` only.
- The address spaces and prefetch functions that only some processors have are
  numbers. V9 names 14 address spaces and five functions, V8 none.
- A `stqa` instruction with an address space, which objdump does not know, is
  decoded.

## Rebuild and verify

```sh
cargo build --manifest-path plugins/sparc/Cargo.toml --release --locked \
  --target wasm32-unknown-unknown --target-dir target/isa-plugins
cargo xtask extension pack --manifest plugins/sparc/sparc.manifest \
  --module target/isa-plugins/wasm32-unknown-unknown/release/hiewbie_sparc.wasm \
  --output plugins/sparc/sparc.hxe --check
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Use `--force` in place of `--check` after a source change. The tests run the
packed module. [`sparc-decode.tsv`](../../tests/fixtures/sparc-decode.tsv) has
about 4,500 instructions with the text of GNU objdump.
[`generate_isa_vectors.py`](../../scripts/generate_isa_vectors.py) writes it
from generated words, without the decoder, and leaves out the differences
listed above. The decoder is original code, and the
[`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
